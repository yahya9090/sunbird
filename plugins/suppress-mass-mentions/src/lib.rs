use std::{
   cell::RefCell,
   collections::{
      BTreeMap,
      HashSet,
   },
   fmt::Write as _,
};

use sunbird::plugin::{
   discord::{
      RequestError,
      Response,
   },
   discord_write::{
      Write,
      WriteMethod,
      send,
      send_as,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      sleep,
   },
   json::Value as Json,
   log::{
      Level,
      write as log_write,
   },
   settings::{
      Choice,
      Field,
      FieldKind,
      Kind,
      Multiselect,
      Value as SettingValue,
      define_page,
      get_list,
   },
   storage,
   stores::{
      Cell,
      sql,
   },
   ui::toast,
};
use sunbird_sdk::Event;

const KEY_SCOPE: &str = "scope";
const KEY_SKIP: &str = "skip";
const KEY_APPLY: &str = "apply";
const KEY_UNDO: &str = "undo";
const SNAPSHOTS_PATH: &str = "/users/@me/notification-settings/snapshots";
const SNAPSHOT_LABEL: &str = "suppress-mass-mentions";
const CHUNK_SIZE: usize = 50;
const CHUNK_DELAY_MS: u32 = 1_000;
const MAX_RATE_LIMIT_RETRIES: u8 = 2;
const MAX_RETRY_WAIT_MS: u32 = 15_000;

#[derive(Clone, Copy, Default, PartialEq, Eq, sunbird_sdk::Choice)]
enum Scope {
   #[default]
   #[choice(value = "all", label = "Every server")]
   All,
   #[choice(value = "except", label = "Every server except selected")]
   Except,
}

#[expect(
   clippy::struct_excessive_bools,
   reason = "each switch setting is a bool field"
)]
#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "everyone",
      title = "Suppress @everyone and @here",
      description = "Mute @everyone and @here notifications on Discord's servers",
      default = true
   )]
   everyone:   bool,
   #[setting(
      key = "roles",
      title = "Suppress role mentions",
      description = "Mute @role notifications on Discord's servers",
      default = true
   )]
   roles:      bool,
   #[setting(
      key = "highlights",
      title = "Suppress highlights",
      description = "Disable highlight notifications on Discord's servers",
      default = false
   )]
   highlights: bool,
   #[setting(
      key = "events",
      title = "Mute new events",
      description = "Mute scheduled event notifications on Discord's servers",
      default = false
   )]
   events:     bool,
   #[setting(
      key = "scope",
      title = "Servers",
      description = "Apply to every server or pick servers to skip",
      default = Scope::All
   )]
   scope:      Scope,
}

#[derive(sunbird_sdk::ToJson)]
struct MentionPatch {
   #[json(skip_if_none)]
   suppress_everyone:     Option<bool>,
   #[json(skip_if_none)]
   suppress_roles:        Option<bool>,
   #[json(skip_if_none)]
   notify_highlights:     Option<u8>,
   #[json(skip_if_none)]
   mute_scheduled_events: Option<bool>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ActionState {
   #[default]
   Idle,
   ConfirmApply(usize),
   ConfirmApplyNoUndo(usize),
   ConfirmUndo,
   Running,
}

#[derive(Default)]
struct State {
   action:   ActionState,
   snapshot: Option<u64>,
   scope:    Scope,
   guilds:   BTreeMap<u64, String>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static READY_HOOK: RefCell<Option<Subscription>> = const { RefCell::new(None) };
}

fn storage_key(account: Option<u64>) -> String {
   account.map_or_else(|| "snapshot".to_owned(), |user| format!("snapshot:{user}"))
}

fn load_saved_snapshot(account: Option<u64>) -> Option<u64> {
   Json::parse(&storage::get(&storage_key(account))?).and_then(|value| value.unsigned())
}

fn cell_guild_id(cell: &Cell) -> Option<u64> {
   let raw = match cell {
      Cell::Integer(value) => return u64::try_from(*value).ok().filter(|&id| id != 0),
      Cell::Text(text) => text.as_str(),
      Cell::Blob(bytes) => std::str::from_utf8(bytes).ok()?,
      Cell::Null | Cell::Real(_) => return None,
   };
   let tail = raw.split(':').next_back().unwrap_or(raw);
   (!tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_digit()))
      .then(|| tail.parse::<u64>().ok().filter(|&id| id != 0))
      .flatten()
}

fn plural(count: usize, word: &str) -> String {
   let suffix = if count == 1 { "" } else { "s" };
   format!("{count} {word}{suffix}")
}

fn skipped_note(skipped: usize) -> String {
   if skipped > 0 {
      format!(" ({skipped} skipped)")
   } else {
      String::new()
   }
}

fn bulk_body(guild_ids: &[u64], patch: &str) -> String {
   let mut out = String::from("{\"guilds\":{");
   for (index, id) in guild_ids.iter().enumerate() {
      if index > 0 {
         out.push(',');
      }
      let _ = write!(out, "\"{id}\":{patch}");
   }
   out.push_str("}}");
   out
}

fn parse_plugin_snapshots(body: &str) -> Option<(u64, Vec<u64>)> {
   let mut ids = Json::parse(body)?
      .items()
      .into_iter()
      .filter(|item| item.get("label").and_then(|v| v.text()).as_deref() == Some(SNAPSHOT_LABEL))
      .filter_map(|item| item.get("id").and_then(|v| v.unsigned()))
      .collect::<Vec<_>>();
   ids.sort_unstable();
   ids.dedup();
   let newest = ids.pop()?;
   Some((newest, ids))
}

fn retry_after_ms(body: &str) -> u32 {
   Json::parse(body)
      .and_then(|value| value.get("retry_after"))
      .and_then(|value| value.number())
      .filter(|secs| secs.is_finite() && *secs >= 0.0)
      .and_then(|secs| {
         format!("{:.0}", (secs * 1_000.0).min(f64::from(MAX_RETRY_WAIT_MS)))
            .parse::<u32>()
            .ok()
      })
      .unwrap_or(CHUNK_DELAY_MS)
}

fn read_skipped() -> HashSet<u64> {
   get_list(KEY_SKIP)
      .unwrap_or_default()
      .into_iter()
      .filter_map(|raw| raw.parse::<u64>().ok())
      .collect()
}

fn button(key: &str, title: String, description: &str) -> Field {
   Field {
      key: key.to_owned(),
      title,
      description: Some(description.to_owned()),
      kind: FieldKind::Basic(Kind::Button(None)),
   }
}

fn define_settings(state: &State) {
   let apply_title = match state.action {
      ActionState::ConfirmApply(count) => {
         format!("Press again to apply to {}", plural(count, "server"))
      },
      ActionState::ConfirmApplyNoUndo(count) => {
         format!(
            "Press again to apply to {} without Undo",
            plural(count, "server")
         )
      },
      ActionState::Running => "Working...".to_owned(),
      ActionState::Idle | ActionState::ConfirmUndo => "Apply to servers".to_owned(),
   };
   let mut fields = Options::specs()
      .into_iter()
      .map(|spec| {
         Field {
            key:         spec.key,
            title:       spec.title,
            description: spec.description,
            kind:        FieldKind::Basic(spec.kind),
         }
      })
      .collect::<Vec<_>>();
   if state.scope == Scope::Except {
      let mut sorted = state.guilds.iter().collect::<Vec<_>>();
      sorted.sort_by(|(id_a, name_a), (id_b, name_b)| {
         name_a
            .to_lowercase()
            .cmp(&name_b.to_lowercase())
            .then_with(|| id_a.cmp(id_b))
      });
      let options = sorted
         .into_iter()
         .map(|(id, name)| {
            Choice {
               value: id.to_string(),
               label: name.clone(),
            }
         })
         .collect();
      fields.push(Field {
         key:         KEY_SKIP.to_owned(),
         title:       "Servers to skip".to_owned(),
         description: Some("Selected servers stay untouched when applying".to_owned()),
         kind:        FieldKind::Multiselect(Multiselect {
            options,
            default: Vec::new(),
         }),
      });
   }
   fields.push(button(
      KEY_APPLY,
      apply_title,
      "Applies only the enabled options to non-skipped servers",
   ));
   if state.snapshot.is_some() {
      let title = if state.action == ActionState::ConfirmUndo {
         "Press again to restore all server settings"
      } else {
         "Undo last apply"
      };
      fields.push(button(
         KEY_UNDO,
         title.to_owned(),
         "Restores all server notification settings to before last apply",
      ));
   }
   define_page(&fields);
}

fn redraw() {
   STATE.with_borrow(define_settings);
}

fn set_action(action: ActionState) {
   if STATE.with_borrow_mut(|state| std::mem::replace(&mut state.action, action) != action) {
      redraw();
   }
}

fn set_idle(snapshot: Option<u64>) {
   let changed = STATE.with_borrow_mut(|state| {
      let changed = state.action != ActionState::Idle || state.snapshot != snapshot;
      state.action = ActionState::Idle;
      state.snapshot = snapshot;
      changed
   });
   if changed {
      redraw();
   }
}

async fn send_pinned(
   account: Option<u64>,
   method: WriteMethod,
   path: String,
   body: Option<String>,
) -> Result<Response, RequestError> {
   let active = current_user();
   if active != account {
      return Err(RequestError::NoSessionYet);
   }
   let request = Write { method, path, body };
   match active {
      Some(user) => send_as(user, request).await,
      None => send(request).await,
   }
}

async fn load_guilds() -> Option<BTreeMap<u64, String>> {
   let rows = match sql(
      "SELECT k, json_extract(CAST(v AS TEXT), '$.properties.name') FROM guilds".to_owned(),
      Vec::new(),
   )
   .await
   {
      Ok(rows) => rows,
      Err(err) => {
         log_write(Level::Warn, &format!("could not read guilds cache: {err}"));
         return None;
      },
   };
   Some(
      rows
         .rows
         .iter()
         .filter_map(|row| {
            let id = row.first().and_then(cell_guild_id)?;
            let name = match row.get(1) {
               Some(Cell::Text(text)) => Some(text.trim().to_owned()),
               Some(Cell::Blob(bytes)) => {
                  String::from_utf8(bytes.clone())
                     .ok()
                     .map(|text| text.trim().to_owned())
               },
               _ => None,
            }
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| format!("Server {id}"));
            Some((id, name))
         })
         .collect(),
   )
}

async fn create_snapshot(account: Option<u64>) -> Result<(u64, Vec<u64>), String> {
   let body = Some(format!("{{\"label\":\"{SNAPSHOT_LABEL}\"}}"));
   match send_pinned(account, WriteMethod::Post, SNAPSHOTS_PATH.to_owned(), body).await {
      Ok(res) if (200..300).contains(&res.status) => {
         parse_plugin_snapshots(&res.body).ok_or_else(|| "missing snapshot id".to_owned())
      },
      Ok(res) => Err(format!("HTTP {}", res.status)),
      Err(err) => Err(err.name().to_owned()),
   }
}

async fn delete_snapshot(account: Option<u64>, id: u64) {
   let path = format!("{SNAPSHOTS_PATH}/{id}");
   let detail = match send_pinned(account, WriteMethod::Delete, path, None).await {
      Ok(res) if (200..300).contains(&res.status) || res.status == 404 => return,
      Ok(res) => format!("HTTP {}", res.status),
      Err(err) => err.name().to_owned(),
   };
   log_write(
      Level::Warn,
      &format!("could not delete old snapshot {id}: {detail}"),
   );
}

async fn prepare_snapshot(account: Option<u64>, target_count: usize) -> Option<u64> {
   let previous = STATE.with_borrow(|state| state.snapshot);
   let mut created = create_snapshot(account).await;
   if created.as_ref().err().map(String::as_str) == Some("HTTP 400")
      && let Some(old_id) = previous
   {
      delete_snapshot(account, old_id).await;
      storage::delete(&storage_key(account));
      STATE.with_borrow_mut(|state| state.snapshot = None);
      created = create_snapshot(account).await;
   }
   let (newest, mut stale) = match created {
      Ok(pair) => {
         if let Err(err) = storage::set(&storage_key(account), &format!("\"{}\"", pair.0)) {
            log_write(
               Level::Warn,
               &format!("could not save undo snapshot id: {}", err.name()),
            );
         }
         pair
      },
      Err(detail) => {
         log_write(
            Level::Warn,
            &format!("could not save undo snapshot: {detail}"),
         );
         if current_user() == account {
            let message = if detail == "HTTP 400" {
               "Backup slots full. Press Apply again to apply without Undo".to_owned()
            } else {
               format!(
                  "Couldn't save undo backup ({detail}). Press Apply again to apply without Undo"
               )
            };
            set_action(ActionState::ConfirmApplyNoUndo(target_count));
            toast(&message);
         } else {
            set_idle(load_saved_snapshot(current_user()));
            toast("Account changed before applying");
         }
         return None;
      },
   };
   if current_user() != account {
      set_idle(load_saved_snapshot(current_user()));
      toast("Account changed before applying");
      return None;
   }
   if let Some(old_id) = previous
      && old_id != newest
      && !stale.contains(&old_id)
   {
      stale.push(old_id);
   }
   for old_id in stale {
      delete_snapshot(account, old_id).await;
   }
   Some(newest)
}

async fn apply_chunks(
   account: Option<u64>,
   targets: &[u64],
   patch: &str,
   snapshot: Option<u64>,
) -> Option<usize> {
   let mut updated = 0usize;
   for (index, chunk) in targets.chunks(CHUNK_SIZE).enumerate() {
      if index > 0 {
         sleep(CHUNK_DELAY_MS).await;
      }
      let mut retries = 0u8;
      loop {
         if current_user() != account {
            log_write(
               Level::Warn,
               &format!("stopped updating servers after account switch ({updated} updated)"),
            );
            set_idle(load_saved_snapshot(current_user()));
            toast(&format!(
               "Account changed after updating {}",
               plural(updated, "server")
            ));
            return None;
         }
         let response = send_pinned(
            account,
            WriteMethod::Patch,
            "/users/@me/guilds/settings".to_owned(),
            Some(bulk_body(chunk, patch)),
         )
         .await;
         let err = match response {
            Ok(res) if (200..300).contains(&res.status) => {
               updated += chunk.len();
               break;
            },
            Ok(res) if res.status == 429 && retries < MAX_RATE_LIMIT_RETRIES => {
               retries += 1;
               sleep(retry_after_ms(&res.body)).await;
               continue;
            },
            Ok(res) => format!("HTTP {}", res.status),
            Err(RequestError::NoSessionYet) if updated == 0 => {
               log_write(
                  Level::Warn,
                  "failed to update server settings: no-session-yet",
               );
               set_idle(snapshot);
               toast("Discord isn't connected yet");
               return None;
            },
            Err(err) => err.name().to_owned(),
         };
         log_write(
            Level::Warn,
            &format!("failed to update server settings: {err}"),
         );
         set_idle(snapshot);
         let message = if updated == 0 {
            format!("Couldn't update server settings ({err})")
         } else {
            format!("Updated {}, then failed ({err})", plural(updated, "server"))
         };
         toast(&message);
         return None;
      }
   }
   Some(updated)
}

async fn handle_apply_press() {
   let prior = STATE.with_borrow(|state| state.action);
   if prior == ActionState::Running {
      return;
   }

   let options = Options::load();
   if !options.everyone && !options.roles && !options.highlights && !options.events {
      set_action(ActionState::Idle);
      toast("Enable at least one option first");
      return;
   }

   let skip_backup = matches!(prior, ActionState::ConfirmApplyNoUndo(_));
   let armed = skip_backup || matches!(prior, ActionState::ConfirmApply(_));
   if armed {
      set_action(ActionState::Running);
   }

   let account = current_user();
   let Some(guilds) = load_guilds().await else {
      set_action(ActionState::Idle);
      toast("Couldn't read servers");
      return;
   };
   let guilds_changed = STATE.with_borrow_mut(|state| {
      let changed = state.guilds != guilds;
      state.guilds.clone_from(&guilds);
      changed
   });
   if guilds_changed && options.scope == Scope::Except {
      redraw();
   }

   let skipped_ids = if options.scope == Scope::Except {
      read_skipped()
   } else {
      HashSet::new()
   };
   let targets = guilds
      .keys()
      .copied()
      .filter(|id| !skipped_ids.contains(id))
      .collect::<Vec<_>>();
   let skipped = guilds.len() - targets.len();
   if targets.is_empty() {
      set_action(ActionState::Idle);
      if skipped > 0 {
         toast(&format!("No servers updated{}", skipped_note(skipped)));
      } else {
         toast("No servers found yet");
      }
      return;
   }

   if !armed {
      if STATE.with_borrow(|state| state.action != ActionState::Running)
         && current_user() == account
      {
         set_action(ActionState::ConfirmApply(targets.len()));
      }
      return;
   }

   let snapshot = if skip_backup {
      STATE.with_borrow(|state| state.snapshot)
   } else {
      let Some(id) = prepare_snapshot(account, targets.len()).await else {
         return;
      };
      Some(id)
   };
   let patch = MentionPatch {
      suppress_everyone:     options.everyone.then_some(true),
      suppress_roles:        options.roles.then_some(true),
      notify_highlights:     options.highlights.then_some(1),
      mute_scheduled_events: options.events.then_some(true),
   }
   .to_json();

   if let Some(updated) = apply_chunks(account, &targets, &patch, snapshot).await {
      set_idle(snapshot);
      toast(&format!(
         "Updated {}{}",
         plural(updated, "server"),
         skipped_note(skipped)
      ));
   }
}

async fn handle_undo_press() {
   let (prior, snapshot) = STATE.with_borrow(|state| (state.action, state.snapshot));
   let Some(id) = snapshot else {
      return;
   };
   if prior == ActionState::Running {
      return;
   }
   if prior != ActionState::ConfirmUndo {
      set_action(ActionState::ConfirmUndo);
      return;
   }

   let account = current_user();
   set_action(ActionState::Running);
   let path = format!("{SNAPSHOTS_PATH}/{id}/restore-guilds");
   let detail = match send_pinned(account, WriteMethod::Post, path, None).await {
      Ok(res) if (200..300).contains(&res.status) => {
         delete_snapshot(account, id).await;
         storage::delete(&storage_key(account));
         set_idle(None);
         toast("Restored previous server settings");
         return;
      },
      Ok(res) if res.status == 404 => {
         storage::delete(&storage_key(account));
         set_idle(None);
         toast("Undo backup no longer exists");
         return;
      },
      Ok(res) => format!("HTTP {}", res.status),
      Err(err) => err.name().to_owned(),
   };
   log_write(
      Level::Warn,
      &format!("could not restore snapshot {id}: {detail}"),
   );
   set_idle(Some(id));
   toast(&format!("Couldn't restore backup ({detail})"));
}

struct SuppressMassMentions;

#[sunbird_sdk::plugin(
   grants: [gateway, discord_write],
   description: "Suppresses @everyone, @here, and role mentions across your servers",
   version: "0.1.0",
   min_sunbird: "2026.12.19.2012",
   author: "arprge",
)]
impl Plugin for SuppressMassMentions {
   async fn init() -> Result<(), String> {
      let guilds = load_guilds().await.unwrap_or_default();
      let snapshot = load_saved_snapshot(current_user());
      STATE.with_borrow_mut(|state| {
         state.action = ActionState::Idle;
         state.snapshot = snapshot;
         state.scope = Scope::All;
         state.guilds = guilds;
         define_settings(state);
      });
      let scope = Options::load().scope;
      let ready = subscribe(0, Event::Ready.name(), Filter {
         channel: None,
         guild:   None,
         author:  None,
      })
      .ok();
      READY_HOOK.with_borrow_mut(|slot| *slot = ready);
      if scope != Scope::All {
         STATE.with_borrow_mut(|state| {
            state.scope = scope;
            define_settings(state);
         });
      }
      Ok(())
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      if payload.event() != Event::Ready.name()
         || STATE.with_borrow(|state| state.scope != Scope::Except)
      {
         return;
      }
      if let Some(guilds) = load_guilds().await {
         let changed = STATE.with_borrow_mut(|state| {
            let changed = state.guilds != guilds;
            state.guilds = guilds;
            changed
         });
         if changed {
            redraw();
         }
      }
   }

   async fn setting_changed(key: String, _value: SettingValue) {
      let next_scope = (key == KEY_SCOPE).then(|| Options::load().scope);
      let (reload_guilds, need_redraw) = STATE.with_borrow_mut(|state| {
         let mut dirty = matches!(
            state.action,
            ActionState::ConfirmApply(_)
               | ActionState::ConfirmApplyNoUndo(_)
               | ActionState::ConfirmUndo
         );
         if dirty {
            state.action = ActionState::Idle;
         }
         if let Some(scope) = next_scope
            && state.scope != scope
         {
            state.scope = scope;
            dirty = true;
         }
         (next_scope == Some(Scope::Except), dirty)
      });
      if reload_guilds && let Some(guilds) = load_guilds().await {
         STATE.with_borrow_mut(|state| state.guilds = guilds);
         redraw();
      } else if need_redraw {
         redraw();
      }
   }

   async fn account_switched(user: u64) {
      let guilds = load_guilds().await.unwrap_or_default();
      let snapshot = load_saved_snapshot(Some(user));
      STATE.with_borrow_mut(|state| {
         state.action = ActionState::Idle;
         state.snapshot = snapshot;
         state.guilds = guilds;
      });
      redraw();
   }

   async fn setting_pressed(key: String) {
      match key.as_str() {
         KEY_APPLY => handle_apply_press().await,
         KEY_UNDO => handle_undo_press().await,
         _ => {},
      }
   }
}
