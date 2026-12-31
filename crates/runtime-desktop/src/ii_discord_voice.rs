//! 1:1 Unix-socket bridge for Quickshell/II's `iiDiscordVoice` companion.
//!
//! Speaks the exact `vencord-companion` newline-delimited JSON protocol over
//! `$XDG_RUNTIME_DIR/quickshell-ii-discord-voice.sock` (primary) or
//! `$XDG_RUNTIME_DIR/ii-discord-voice-vencord.sock` (legacy).
//!
//! Subscribes to `READY`, `GUILD_CREATE`, `CHANNEL_CREATE`,
//! `VOICE_STATE_UPDATE`, `VOICE_STATE_UPDATE_BATCH`, and `MESSAGE_CREATE` via
//! `phoenix_runtime::gateway::set_native_tap` so Quickshell receives live
//! voice channel, participant, mute/deaf, and DM/mention notice updates.
//!
//! The input mode, users' volumes and local mutes, and who is speaking come
//! from Discord's own functions ([`crate::voice_settings`]), so what Quickshell
//! shows is what Discord applies. The input mode and volumes have no event, so
//! they are read every [`REFRESH`] while Quickshell is connected.

use std::{
   collections::{
      HashMap,
      HashSet,
   },
   io::{
      BufRead,
      BufReader,
      Write,
   },
   os::unix::net::UnixStream,
   path::PathBuf,
   sync::{
      Mutex,
      OnceLock,
      mpsc,
   },
   time::{
      Duration,
      SystemTime,
      UNIX_EPOCH,
   },
};

use phoenix_runtime::{
   VoiceAction,
   gateway,
};
use serde_json::{
   Value,
   json,
};

const PRIMARY_SOCK: &str = "quickshell-ii-discord-voice.sock";
const LEGACY_SOCK: &str = "ii-discord-voice-vencord.sock";
const PREVIEW_LIMIT: usize = 160;
const EVENTS: &[&str] = &[
   "READY",
   "GUILD_CREATE",
   "CHANNEL_CREATE",
   "VOICE_STATE_UPDATE",
   "VOICE_STATE_UPDATE_BATCH",
   "MESSAGE_CREATE",
];
/// How often settings changed in Discord itself are looked for.
const REFRESH: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
struct UserInfo {
   id:       String,
   username: String,
   nick:     String,
   avatar:   String,
}

#[derive(Clone, Default)]
struct ChannelInfo {
   name:     String,
   guild_id: String,
   kind:     u64,
}

#[derive(Clone, Default)]
struct VoiceEntry {
   user_id:    String,
   guild_id:   String,
   channel_id: String,
   mute:       bool,
   deaf:       bool,
}

#[derive(Default)]
struct VoiceState {
   me:             Option<UserInfo>,
   users:          HashMap<String, UserInfo>,
   channels:       HashMap<String, ChannelInfo>,
   nicks:          HashMap<(String, String), String>, // (guild_id, user_id) -> nick
   voice_by_user:  HashMap<String, VoiceEntry>,
   /// How users sound here, as last read from Discord.
   heard:          HashMap<u64, Heard>,
   speaking:       HashSet<u64>,
   /// Whether push to talk is on, once Discord has said.
   push_to_talk:   Option<bool>,
   current_mute:   bool,
   current_deaf:   bool,
}

#[cfg(x86_desktop)]
use crate::voice_settings::{
   self,
   User as Heard,
};
#[cfg(not(x86_desktop))]
use self::unsupported::{
   self as voice_settings,
   User as Heard,
};

/// Stands in where the voice settings are not located, so the features are not
/// offered.
#[cfg(not(x86_desktop))]
mod unsupported {
   use std::collections::HashMap;

   use phoenix_runtime::discord::DiscordError;

   #[derive(Clone, Copy, Debug, PartialEq)]
   pub struct User {
      pub volume: f64,
      pub muted:  bool,
   }

   impl Default for User {
      fn default() -> Self {
         Self {
            volume: 100.0,
            muted:  false,
         }
      }
   }

   const ERROR: DiscordError = DiscordError::NotInBuild {
      what: "the voice settings",
   };

   pub fn supported() -> bool {
      false
   }

   pub fn push_to_talk() -> Result<bool, DiscordError> {
      Err(ERROR)
   }

   pub fn set_push_to_talk(_: bool) -> Result<(), DiscordError> {
      Err(ERROR)
   }

   pub fn set_user(_: u64, _: u64, _: Option<bool>, _: Option<f64>) -> Result<(), DiscordError> {
      Err(ERROR)
   }

   pub fn users(_: u64) -> Result<HashMap<u64, User>, DiscordError> {
      Err(ERROR)
   }
}

/// Notes that `user` in the call started or stopped speaking.
#[cfg_attr(not(x86_desktop), expect(dead_code, reason = "nothing reports it there"))]
pub fn on_speaking(user: u64, on: bool) {
   let changed = state_lock().lock().is_ok_and(|mut st| {
      if on {
         st.speaking.insert(user)
      } else {
         st.speaking.remove(&user)
      }
   });
   if changed {
      push(Outbound::State);
   }
}

/// Reads the input mode and users' volumes again, and tells Quickshell when
/// one changed.
fn refresh() {
   if !voice_settings::supported() {
      return;
   }
   let own = state_lock()
      .lock()
      .ok()
      .and_then(|st| st.me.as_ref()?.id.parse::<u64>().ok());
   let mode = voice_settings::push_to_talk();
   let heard = own.map(voice_settings::users);
   let changed = state_lock().lock().is_ok_and(|mut st| {
      let mut changed = false;
      if let Ok(on) = mode
         && st.push_to_talk != Some(on)
      {
         st.push_to_talk = Some(on);
         changed = true;
      }
      if let Some(Ok(heard)) = heard
         && st.heard != heard
      {
         st.heard = heard;
         changed = true;
      }
      changed
   });
   if changed {
      push(Outbound::State);
   }
}

enum Outbound {
   State,
   Event(String),
}

static STARTED: OnceLock<()> = OnceLock::new();
static STATE: OnceLock<Mutex<VoiceState>> = OnceLock::new();
static TX: OnceLock<Mutex<Option<mpsc::Sender<Outbound>>>> = OnceLock::new();

fn state_lock() -> &'static Mutex<VoiceState> {
   STATE.get_or_init(|| Mutex::new(VoiceState::default()))
}

fn tx_slot() -> &'static Mutex<Option<mpsc::Sender<Outbound>>> {
   TX.get_or_init(|| Mutex::new(None))
}

fn runtime_dir() -> PathBuf {
   std::env::var_os("XDG_RUNTIME_DIR")
      .map(PathBuf::from)
      .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::geteuid() })))
}

fn connect_socket() -> Option<(UnixStream, PathBuf)> {
   let dir = runtime_dir();
   for name in [PRIMARY_SOCK, LEGACY_SOCK] {
      let path = dir.join(name);
      if let Ok(stream) = UnixStream::connect(&path) {
         return Some((stream, path));
      }
   }
   None
}

fn now_ms() -> u128 {
   SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_millis())
      .unwrap_or(0)
}

fn str_field(v: &Value, key: &str) -> String {
   v.get(key)
      .and_then(Value::as_str)
      .unwrap_or("")
      .to_owned()
}

fn clip_preview(text: &str) -> String {
   let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
   if collapsed.chars().count() <= PREVIEW_LIMIT {
      collapsed
   } else {
      let mut out: String = collapsed.chars().take(PREVIEW_LIMIT - 1).collect();
      out.push('…');
      out
   }
}

fn record_user(st: &mut VoiceState, u: &Value) {
   let id = str_field(u, "id");
   if id.is_empty() {
      return;
   }
   let username = str_field(u, "username");
   let global = str_field(u, "global_name");
   let avatar = str_field(u, "avatar");
   let nick = if !global.is_empty() {
      global
   } else {
      username.clone()
   };
   let entry = st.users.entry(id.clone()).or_default();
   entry.id = id;
   if !username.is_empty() {
      entry.username = username;
   }
   if !nick.is_empty() {
      entry.nick = nick;
   }
   if !avatar.is_empty() {
      entry.avatar = avatar;
   }
}

fn record_channel(st: &mut VoiceState, c: &Value, fallback_guild: &str) {
   let id = str_field(c, "id");
   if id.is_empty() {
      return;
   }
   let name = str_field(c, "name");
   let guild_id = {
      let g = str_field(c, "guild_id");
      if g.is_empty() { fallback_guild.to_owned() } else { g }
   };
   let kind = c.get("type").and_then(Value::as_u64).unwrap_or(0);
   st.channels.insert(
      id,
      ChannelInfo {
         name,
         guild_id,
         kind,
      },
   );
}

fn apply_voice_state(st: &mut VoiceState, vs: &Value, fallback_guild: &str) {
   let user_id = str_field(vs, "user_id");
   if user_id.is_empty() {
      return;
   }
   if let Some(member) = vs.get("member") {
      if let Some(u) = member.get("user") {
         record_user(st, u);
      }
      let g = {
         let g = str_field(vs, "guild_id");
         if g.is_empty() { fallback_guild.to_owned() } else { g }
      };
      let nick = str_field(member, "nick");
      if !g.is_empty() && !nick.is_empty() {
         st.nicks.insert((g, user_id.clone()), nick);
      }
   }

   let channel_id = str_field(vs, "channel_id");
   let mute = vs.get("mute").and_then(Value::as_bool).unwrap_or(false)
      || vs.get("self_mute").and_then(Value::as_bool).unwrap_or(false);
   let deaf = vs.get("deaf").and_then(Value::as_bool).unwrap_or(false)
      || vs.get("self_deaf").and_then(Value::as_bool).unwrap_or(false);
   let guild_id = {
      let g = str_field(vs, "guild_id");
      if g.is_empty() { fallback_guild.to_owned() } else { g }
   };

   // Nobody says that someone who left or moved stopped speaking.
   if st.voice_by_user.get(&user_id).is_some_and(|entry| entry.channel_id != channel_id)
      && let Ok(user) = user_id.parse::<u64>()
   {
      if st.me.as_ref().is_some_and(|me| me.id == user_id) {
         st.speaking.clear();
      } else {
         st.speaking.remove(&user);
      }
   }

   if channel_id.is_empty() {
      st.voice_by_user.remove(&user_id);
   } else {
      st.voice_by_user.insert(
         user_id.clone(),
         VoiceEntry {
            user_id: user_id.clone(),
            guild_id,
            channel_id,
            mute,
            deaf,
         },
      );
   }

   if st.me.as_ref().is_some_and(|m| m.id == user_id) {
      st.current_mute = mute;
      st.current_deaf = deaf;
   }
}

fn push(msg: Outbound) {
   if let Ok(guard) = tx_slot().lock()
      && let Some(tx) = guard.as_ref()
   {
      let _ = tx.send(msg);
   }
}

fn on_gateway_event(name: &str, data: &str) {
   let Ok(v) = serde_json::from_str::<Value>(data) else {
      return;
   };
   let mut notify_state = false;
   let mut notice_json: Option<String> = None;

   {
      let Ok(mut st) = state_lock().lock() else {
         return;
      };
      match name {
         "READY" => {
            if let Some(u) = v.get("user") {
               record_user(&mut st, u);
               let id = str_field(u, "id");
               if !id.is_empty() {
                  st.me = Some(UserInfo {
                     id:       id.clone(),
                     username: str_field(u, "username"),
                     nick:     str_field(u, "global_name"),
                     avatar:   str_field(u, "avatar"),
                  });
               }
            }
            if let Some(chans) = v.get("private_channels").and_then(Value::as_array) {
               for c in chans {
                  record_channel(&mut st, c, "");
               }
            }
            notify_state = true;
         },
         "GUILD_CREATE" => {
            let gid = str_field(&v, "id");
            if let Some(chans) = v.get("channels").and_then(Value::as_array) {
               for c in chans {
                  record_channel(&mut st, c, &gid);
               }
            }
            if let Some(members) = v.get("members").and_then(Value::as_array) {
               for m in members {
                  if let Some(u) = m.get("user") {
                     record_user(&mut st, u);
                     let uid = str_field(u, "id");
                     let nick = str_field(m, "nick");
                     if !gid.is_empty() && !uid.is_empty() && !nick.is_empty() {
                        st.nicks.insert((gid.clone(), uid), nick);
                     }
                  }
               }
            }
            if let Some(states) = v.get("voice_states").and_then(Value::as_array) {
               for vs in states {
                  apply_voice_state(&mut st, vs, &gid);
               }
               notify_state = true;
            }
         },
         "CHANNEL_CREATE" => {
            record_channel(&mut st, &v, "");
         },
         "VOICE_STATE_UPDATE" => {
            apply_voice_state(&mut st, &v, "");
            notify_state = true;
         },
         "VOICE_STATE_UPDATE_BATCH" => {
            if let Some(arr) = v.get("voice_states").and_then(Value::as_array) {
               for vs in arr {
                  apply_voice_state(&mut st, vs, "");
               }
               notify_state = true;
            }
         },
         "MESSAGE_CREATE" => {
            if let Some(author) = v.get("author") {
               record_user(&mut st, author);
               let author_id = str_field(author, "id");
               let my_id = st.me.as_ref().map(|m| m.id.clone()).unwrap_or_default();
               if !my_id.is_empty() && !author_id.is_empty() && author_id != my_id {
                  let ch_id = str_field(&v, "channel_id");
                  let ch = st.channels.get(&ch_id).cloned();
                  let guild_id = {
                     let g = str_field(&v, "guild_id");
                     if g.is_empty() {
                        ch.as_ref().map(|c| c.guild_id.clone()).unwrap_or_default()
                     } else {
                        g
                     }
                  };
                  let ch_type = ch.as_ref().map(|c| c.kind).unwrap_or(0);
                  let is_dm = guild_id.is_empty() || ch_type == 1 || ch_type == 3;
                  let mentioned_me = v
                     .get("mentions")
                     .and_then(Value::as_array)
                     .is_some_and(|arr| arr.iter().any(|u| str_field(u, "id") == my_id))
                     || v.get("mention_everyone")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);

                  if is_dm || mentioned_me {
                     let display_nick = st
                        .nicks
                        .get(&(guild_id.clone(), author_id.clone()))
                        .cloned()
                        .filter(|s| !s.is_empty())
                        .or_else(|| {
                           let g = str_field(author, "global_name");
                           (!g.is_empty()).then_some(g)
                        })
                        .unwrap_or_else(|| str_field(author, "username"));
                     let mut text = clip_preview(&str_field(&v, "content"));
                     if text.is_empty() {
                        if v.get("attachments")
                           .and_then(Value::as_array)
                           .is_some_and(|a| !a.is_empty())
                        {
                           text = "[attachment]".to_owned();
                        } else if v
                           .get("sticker_items")
                           .and_then(Value::as_array)
                           .is_some_and(|a| !a.is_empty())
                        {
                           text = "[sticker]".to_owned();
                        } else if v
                           .get("embeds")
                           .and_then(Value::as_array)
                           .is_some_and(|a| !a.is_empty())
                        {
                           text = "[embed]".to_owned();
                        }
                     }
                     let context = if is_dm {
                        if ch_type == 3 {
                           ch.as_ref()
                              .map(|c| if c.name.is_empty() { "Group DM".to_owned() } else { c.name.clone() })
                              .unwrap_or_else(|| "Group DM".to_owned())
                        } else {
                           String::new()
                        }
                     } else {
                        ch.as_ref()
                           .map(|c| format!("#{}", if c.name.is_empty() { "channel" } else { &c.name }))
                           .unwrap_or_else(|| "#channel".to_owned())
                     };
                     let frame = json!({
                        "type": "event",
                        "event": {
                           "kind": if is_dm { "dm" } else { "mention" },
                           "author": {
                              "id": author_id,
                              "username": str_field(author, "username"),
                              "nick": display_nick,
                              "avatar": str_field(author, "avatar"),
                           },
                           "context": context,
                           "text": text,
                        }
                     });
                     notice_json = Some(format!("{frame}\n"));
                  }
               }
            }
         },
         _ => {},
      }
   }

   if notify_state {
      push(Outbound::State);
   }
   if let Some(ev) = notice_json {
      push(Outbound::Event(ev));
   }
}

fn build_state_line() -> String {
   let Ok(st) = state_lock().lock() else {
      return "{\"type\":\"state\",\"state\":{\"version\":1,\"backend\":\"vencord\",\"timestamp\":0,\"features\":[\"messageNotices\"],\"user\":null,\"channel\":null,\"users\":[],\"mute\":false,\"deaf\":false,\"inputMode\":\"\"}}\n".to_owned();
   };

   let me_id = st.me.as_ref().map(|m| m.id.clone());
   let my_vs = me_id.as_ref().and_then(|id| st.voice_by_user.get(id));

   let (channel_val, users_val) = if let Some(vs) = my_vs {
      let ch_info = st.channels.get(&vs.channel_id);
      let ch_name = ch_info
         .map(|c| c.name.as_str())
         .filter(|s| !s.is_empty())
         .unwrap_or("Voice channel");
      let guild_id = if !vs.guild_id.is_empty() {
         vs.guild_id.as_str()
      } else {
         ch_info.map(|c| c.guild_id.as_str()).unwrap_or("")
      };

      let participants: Vec<Value> = st
         .voice_by_user
         .values()
         .filter(|e| e.channel_id == vs.channel_id)
         .map(|e| {
            let u = st.users.get(&e.user_id);
            let username = u.map(|u| u.username.as_str()).unwrap_or("user");
            let nick = st
               .nicks
               .get(&(guild_id.to_owned(), e.user_id.clone()))
               .map(String::as_str)
               .filter(|s| !s.is_empty())
               .or_else(|| u.map(|u| u.nick.as_str()).filter(|s| !s.is_empty()))
               .unwrap_or(username);
            let avatar = u.map(|u| u.avatar.as_str()).unwrap_or("");
            let id = e.user_id.parse::<u64>().unwrap_or(0);
            let heard = st.heard.get(&id).copied().unwrap_or_default();
            json!({
               "id": e.user_id,
               "username": username,
               "nick": nick,
               "avatar": avatar,
               "mute": e.mute,
               "deaf": e.deaf,
               "speaking": st.speaking.contains(&id),
               "volume": heard.volume.round(),
               "localMute": heard.muted,
            })
         })
         .collect();

      (
         json!({
            "id": vs.channel_id,
            "name": ch_name,
            "guild_id": guild_id,
         }),
         Value::Array(participants),
      )
   } else {
      (Value::Null, Value::Array(Vec::new()))
   };

   let user_val = st.me.as_ref().map(|m| {
      json!({
         "id": m.id,
         "username": m.username,
         "avatar": m.avatar,
      })
   });

   let mut features = vec!["messageNotices"];
   if voice_settings::supported() {
      features.extend(["userVoice", "inputMode"]);
   }
   // Quickshell hides the switch while this is empty.
   let input_mode = match st.push_to_talk {
      Some(true) => "PUSH_TO_TALK",
      Some(false) => "VOICE_ACTIVITY",
      None => "",
   };

   let payload = json!({
      "type": "state",
      "state": {
         "version": 1,
         "backend": "vencord",
         "timestamp": now_ms(),
         "features": features,
         "user": user_val,
         "channel": channel_val,
         "users": users_val,
         "mute": st.current_mute,
         "deaf": st.current_deaf,
         "inputMode": input_mode,
      }
   });
   format!("{payload}\n")
}

fn handle_command(line: &str) {
   let Ok(val) = serde_json::from_str::<Value>(line) else {
      return;
   };
   if val.get("type").and_then(Value::as_str) != Some("command") {
      return;
   }
   let (cur_mute, cur_deaf, own) = state_lock()
      .lock()
      .map(|s| {
         let own = s.me.as_ref().and_then(|me| me.id.parse::<u64>().ok());
         (s.current_mute, s.current_deaf, own)
      })
      .unwrap_or((false, false, None));

   if let Some(want_mute) = val.get("mute").and_then(Value::as_bool)
      && want_mute != cur_mute
      && let Err(err) = crate::voice::run(VoiceAction::ToggleMute)
   {
      log::warn!("ii-discord-voice: toggleMute failed: {err}");
   }
   if let Some(want_deaf) = val.get("deaf").and_then(Value::as_bool)
      && want_deaf != cur_deaf
      && let Err(err) = crate::voice::run(VoiceAction::ToggleDeafen)
   {
      log::warn!("ii-discord-voice: toggleDeafen failed: {err}");
   }
   let mut changed = false;
   if let Some(mode) = val.get("inputMode").and_then(Value::as_str)
      && matches!(mode, "PUSH_TO_TALK" | "VOICE_ACTIVITY")
   {
      match voice_settings::set_push_to_talk(mode == "PUSH_TO_TALK") {
         Ok(()) => changed = true,
         Err(err) => log::warn!("ii-discord-voice: input mode: {err}"),
      }
   }
   if let Some(uv) = val.get("userVoice").and_then(Value::as_object)
      && let Some(user) = uv
         .get("userId")
         .and_then(Value::as_str)
         .and_then(|id| id.parse::<u64>().ok())
      && let Some(own) = own
   {
      let volume = uv.get("volume").and_then(Value::as_f64);
      let muted = uv.get("mute").and_then(Value::as_bool);
      match voice_settings::set_user(own, user, muted, volume) {
         Ok(()) => changed = true,
         Err(err) => log::warn!("ii-discord-voice: user volume: {err}"),
      }
   }
   if changed {
      refresh();
   }
}

pub fn start() {
   if STARTED.set(()).is_err() {
      return;
   }
   gateway::set_native_tap(on_gateway_event, EVENTS);

   std::thread::Builder::new()
      .name("ii-discord-voice-settings".to_owned())
      .spawn(|| {
         loop {
            std::thread::sleep(REFRESH);
            if tx_slot().lock().is_ok_and(|slot| slot.is_some()) {
               refresh();
            }
         }
      })
      .ok();

   std::thread::Builder::new()
      .name("ii-discord-voice".to_owned())
      .spawn(|| {
         loop {
            let Some((mut writer, path)) = connect_socket() else {
               std::thread::sleep(Duration::from_secs(2));
               continue;
            };
            log::info!("ii-discord-voice: connected to {}", path.display());

            let Ok(reader_stream) = writer.try_clone() else {
               std::thread::sleep(Duration::from_secs(2));
               continue;
            };

            let (tx, rx) = mpsc::channel::<Outbound>();
            if let Ok(mut guard) = tx_slot().lock() {
               *guard = Some(tx);
            }

            // Send initial state immediately on connect.
            let _ = writer.write_all(build_state_line().as_bytes());

            // Spawn writer thread so state/event pushes never wait on reader.
            let writer_handle = std::thread::Builder::new()
               .name("ii-discord-voice-tx".to_owned())
               .spawn(move || {
                  for msg in rx {
                     let line = match msg {
                        Outbound::State => build_state_line(),
                        Outbound::Event(s) => s,
                     };
                     if writer.write_all(line.as_bytes()).is_err() {
                        break;
                     }
                  }
               })
               .ok();

            for line in BufReader::new(reader_stream).lines() {
               match line {
                  Ok(text) if !text.is_empty() => handle_command(&text),
                  Ok(_) => {},
                  Err(_) => break,
               }
            }

            if let Ok(mut guard) = tx_slot().lock() {
               *guard = None;
            }
            if let Some(h) = writer_handle {
               let _ = h.join();
            }
            log::info!("ii-discord-voice: disconnected");
            std::thread::sleep(Duration::from_secs(1));
         }
      })
      .ok();
}
