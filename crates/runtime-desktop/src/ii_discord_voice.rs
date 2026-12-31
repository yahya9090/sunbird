//! Isolated Unix-socket bridge for Quickshell/II's `iiDiscordVoice` companion.
//!
//! Connects to `$XDG_RUNTIME_DIR/ii-discord-voice-vencord.sock` in a background
//! thread (no impact on startup when the socket is absent) and forwards
//! mute/deafen commands to [`crate::voice::run`].

use std::{
   io::{
      BufRead,
      BufReader,
      Write,
   },
   os::unix::net::UnixStream,
   path::PathBuf,
   sync::OnceLock,
   time::{
      Duration,
      SystemTime,
      UNIX_EPOCH,
   },
};

use phoenix_runtime::VoiceAction;

static STARTED: OnceLock<()> = OnceLock::new();

fn socket_path() -> PathBuf {
   let dir = std::env::var_os("XDG_RUNTIME_DIR")
      .map(PathBuf::from)
      .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::geteuid() })));
   dir.join("ii-discord-voice-vencord.sock")
}

fn now_ms() -> u128 {
   SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_millis())
      .unwrap_or(0)
}

fn hello_line() -> String {
   format!(
      "{{\"type\":\"state\",\"state\":{{\"version\":1,\"backend\":\"sunbird\",\"timestamp\":{},\"features\":[\"mute\",\"deaf\"],\"user\":null,\"channel\":null,\"users\":[],\"mute\":false,\"deaf\":false,\"inputMode\":\"\"}}}}\n",
      now_ms()
   )
}

fn handle_command(line: &str) {
   let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
      return;
   };
   if val.get("type").and_then(|v| v.as_str()) != Some("command") {
      return;
   }
   if val.get("mute").and_then(serde_json::Value::as_bool).is_some()
      && let Err(err) = crate::voice::run(VoiceAction::ToggleMute)
   {
      log::warn!("ii-discord-voice: toggleMute failed: {err}");
   }
   if val.get("deaf").and_then(serde_json::Value::as_bool).is_some()
      && let Err(err) = crate::voice::run(VoiceAction::ToggleDeafen)
   {
      log::warn!("ii-discord-voice: toggleDeafen failed: {err}");
   }
}

pub fn start() {
   if STARTED.set(()).is_err() {
      return;
   }
   std::thread::Builder::new()
      .name("ii-discord-voice".to_owned())
      .spawn(|| {
         let path = socket_path();
         loop {
            match UnixStream::connect(&path) {
               Ok(mut stream) => {
                  log::info!("ii-discord-voice: connected to {}", path.display());
                  let _ = stream.write_all(hello_line().as_bytes());
                  let Ok(reader) = stream.try_clone() else {
                     std::thread::sleep(Duration::from_secs(3));
                     continue;
                  };
                  for line in BufReader::new(reader).lines() {
                     match line {
                        Ok(text) if !text.is_empty() => handle_command(&text),
                        Ok(_) => {},
                        Err(_) => break,
                     }
                  }
                  log::info!("ii-discord-voice: disconnected");
               },
               Err(_) => {
                  std::thread::sleep(Duration::from_secs(3));
               },
            }
         }
      })
      .ok();
}
