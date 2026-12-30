use plugin_harness::{
   Api,
   Method,
   scenario,
};

fn api(method: Method, path: impl Into<String>) -> Api {
   Api::Other {
      method,
      path: path.into(),
   }
}

fn snapshots_api() -> Api {
   api(Method::Post, "/users/@me/notification-settings/snapshots")
}

fn snapshot_delete_api(id: u64) -> Api {
   api(
      Method::Delete,
      format!("/users/@me/notification-settings/snapshots/{id}"),
   )
}

fn restore_api(id: u64) -> Api {
   api(
      Method::Post,
      format!("/users/@me/notification-settings/snapshots/{id}/restore-guilds"),
   )
}

fn bulk_settings() -> Api {
   api(Method::Patch, "/users/@me/guilds/settings")
}

fn snapshot_list(ids: &[u64]) -> serde_json::Value {
   serde_json::Value::Array(
      ids.iter()
         .map(|id| {
            serde_json::json!({
               "id": id.to_string(),
               "label": "suppress-mass-mentions",
            })
         })
         .collect(),
   )
}

fn parse_guilds(body: &[u8]) -> serde_json::Map<String, serde_json::Value> {
   let json: serde_json::Value = serde_json::from_slice(body).expect("bulk payload is valid JSON");
   json["guilds"].as_object().expect("guilds map").clone()
}

fn set_skipped(ids: &[u64]) {
   phoenix_runtime::set_setting(
      "suppress-mass-mentions",
      "skip",
      phoenix_runtime::Chosen::List(ids.iter().map(ToString::to_string).collect()),
   );
}

scenario!(applies_with_snapshot_and_restores_on_undo, |app| {
   let first = app.server();
   let second = app.server();
   app.reply_with(snapshots_api(), 200, &snapshot_list(&[111]));
   app.reply(bulk_settings(), 200);
   app.reply(restore_api(111), 200);
   app.reply(snapshot_delete_api(111), 204);

   // First press arms confirmation without sending requests.
   app.setting("apply").press();
   assert_eq!(app.requests(), []);
   assert_eq!(
      app.setting("apply").title(),
      "Press again to apply to 2 servers"
   );

   // Second press snapshots, applies bulk PATCH, and exposes Undo.
   app.setting("apply").press();
   assert_eq!(app.requests(), [snapshots_api(), bulk_settings()]);
   assert_eq!(app.setting("apply").title(), "Apply to servers");
   assert_eq!(app.setting("undo").title(), "Undo last apply");
   assert_eq!(app.toasts(), ["Updated 2 servers"]);

   let raw = app.raw_requests();
   let guilds = parse_guilds(&raw[1].body);
   assert_eq!(guilds.len(), 2);
   for server in [first, second] {
      assert_eq!(
         guilds[&server.id().to_string()],
         serde_json::json!({
            "suppress_everyone": true,
            "suppress_roles": true,
         })
      );
   }

   // Undo also requires a second tap before restoring and deleting the
   // snapshot.
   app.setting("undo").press();
   assert_eq!(
      app.setting("undo").title(),
      "Press again to restore all server settings"
   );
   assert_eq!(app.requests().len(), 2);

   app.setting("undo").press();
   assert_eq!(app.requests(), [
      snapshots_api(),
      bulk_settings(),
      restore_api(111),
      snapshot_delete_api(111),
   ]);
   assert_eq!(app.toasts(), [
      "Updated 2 servers",
      "Restored previous server settings",
   ]);
});

scenario!(
   respects_individual_switches_and_autocleans_stale_snapshots,
   |app| {
      let server = app.server();
      app.reply_with(snapshots_api(), 200, &snapshot_list(&[100]));
      app.reply(bulk_settings(), 200);

      app.setting("roles").switch(false);
      app.setting("apply").press();
      app.setting("apply").press();

      // Any older snapshots with this plugin's label are cleaned up too.
      app.reply_with(snapshots_api(), 200, &snapshot_list(&[50, 100, 200]));
      app.reply(snapshot_delete_api(50), 204);
      app.reply(snapshot_delete_api(100), 204);
      app.setting("everyone").switch(false);
      app.setting("roles").switch(true);
      app.setting("highlights").switch(true);
      app.setting("events").switch(true);
      app.setting("apply").press();
      app.setting("apply").press();

      assert_eq!(app.requests(), [
         snapshots_api(),
         bulk_settings(),
         snapshots_api(),
         snapshot_delete_api(50),
         snapshot_delete_api(100),
         bulk_settings(),
      ]);

      let raw = app.raw_requests();
      let id = server.id().to_string();
      assert_eq!(
         parse_guilds(&raw[1].body)[&id],
         serde_json::json!({ "suppress_everyone": true })
      );
      assert_eq!(
         parse_guilds(&raw[5].body)[&id],
         serde_json::json!({
            "suppress_roles": true,
            "notify_highlights": 1,
            "mute_scheduled_events": true,
         })
      );
   }
);

scenario!(disarms_confirmation_when_a_setting_changes, |app| {
   let _server = app.server();

   app.setting("apply").press();
   assert_eq!(
      app.setting("apply").title(),
      "Press again to apply to 1 server"
   );

   app.setting("roles").switch(false);
   assert_eq!(app.setting("apply").title(), "Apply to servers");
   assert_eq!(app.requests(), []);
});

scenario!(
   retries_400_after_deleting_old_snapshot_then_offers_no_undo,
   |app| {
      let _server = app.server();
      app.reply_with(snapshots_api(), 200, &snapshot_list(&[100]));
      app.reply(bulk_settings(), 200);

      app.setting("apply").press();
      app.setting("apply").press();

      app.reply(snapshots_api(), 400);
      app.reply(snapshot_delete_api(100), 204);
      app.setting("apply").press();
      app.setting("apply").press();

      assert_eq!(app.requests(), [
         snapshots_api(),
         bulk_settings(),
         snapshots_api(),
         snapshot_delete_api(100),
         snapshots_api(),
      ]);
      assert_eq!(
         app.setting("apply").title(),
         "Press again to apply to 1 server without Undo"
      );
      assert_eq!(app.toasts(), [
         "Updated 1 server",
         "Backup slots full. Press Apply again to apply without Undo",
      ]);

      // Pressing again proceeds without creating a snapshot.
      app.setting("apply").press();
      assert_eq!(app.requests(), [
         snapshots_api(),
         bulk_settings(),
         snapshots_api(),
         snapshot_delete_api(100),
         snapshots_api(),
         bulk_settings(),
      ]);
      assert_eq!(app.setting("apply").title(), "Apply to servers");
      assert_eq!(app.toasts(), [
         "Updated 1 server",
         "Backup slots full. Press Apply again to apply without Undo",
         "Updated 1 server",
      ]);
   }
);

scenario!(sends_nothing_when_all_options_off_or_no_servers, |app| {
   app.setting("apply").press();

   let _server = app.server();
   app.setting("everyone").switch(false);
   app.setting("roles").switch(false);
   app.setting("apply").press();

   assert_eq!(app.requests(), []);
   assert_eq!(app.toasts(), [
      "No servers found yet",
      "Enable at least one option first",
   ]);
});

scenario!(retries_rate_limit_and_keeps_undo_on_error, |app| {
   let _server = app.server();
   app.reply_with(snapshots_api(), 200, &snapshot_list(&[333]));
   app.reply_with(
      bulk_settings(),
      429,
      &serde_json::json!({ "retry_after": 1.5 }),
   );

   app.setting("apply").press();
   app.setting("apply").press();
   app.elapse(std::time::Duration::from_secs(2));
   app.elapse(std::time::Duration::from_secs(2));

   assert_eq!(app.requests(), [
      snapshots_api(),
      bulk_settings(),
      bulk_settings(),
      bulk_settings(),
   ]);
   assert_eq!(app.setting("apply").title(), "Apply to servers");
   assert_eq!(app.setting("undo").title(), "Undo last apply");
   assert_eq!(app.toasts(), ["Couldn't update server settings (HTTP 429)"]);
});

scenario!(skips_selected_servers_when_scope_is_except, |app| {
   let kept = app.server();
   let updated = app.server();
   app.reply_with(snapshots_api(), 200, &snapshot_list(&[444]));
   app.reply(bulk_settings(), 200);

   app.setting("scope").pick("except");
   set_skipped(&[kept.id()]);
   app.restart();

   app.setting("apply").press();
   assert_eq!(
      app.setting("apply").title(),
      "Press again to apply to 1 server"
   );

   app.setting("apply").press();
   assert_eq!(app.requests(), [snapshots_api(), bulk_settings()]);
   let guilds = parse_guilds(&app.raw_requests()[1].body);
   assert_eq!(guilds.len(), 1);
   assert!(guilds.contains_key(&updated.id().to_string()));
   assert!(!guilds.contains_key(&kept.id().to_string()));
   assert_eq!(app.toasts(), ["Updated 1 server (1 skipped)"]);

   set_skipped(&[kept.id(), updated.id()]);
   app.setting("apply").press();
   assert_eq!(app.requests().len(), 2);
   assert_eq!(app.toasts(), [
      "Updated 1 server (1 skipped)",
      "No servers updated (2 skipped)",
   ]);
});
