use phoenix_runtime::Tweak;
use plugin_harness::scenario;

scenario!(trusts_links_and_files_apart, |app| {
   assert_eq!(app.tweaks(), [Tweak::TrustFiles, Tweak::TrustLinks]);
   app.setting("files").switch(false);
   assert_eq!(app.tweaks(), [Tweak::TrustLinks]);
   app.setting("links").switch(false);
   assert!(app.tweaks().is_empty());
});
