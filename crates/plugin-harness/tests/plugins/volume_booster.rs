use phoenix_runtime::Tweak;
use plugin_harness::scenario;

scenario!(starts_at_four_times, |app| {
   assert_eq!(app.tweaks(), [Tweak::VoiceBoost(400)]);
});

scenario!(follows_the_slider, |app| {
   app.setting("multiplier").number(7.5);
   assert_eq!(app.tweaks(), [Tweak::VoiceBoost(750)]);
   app.restart();
   assert_eq!(app.tweaks(), [Tweak::VoiceBoost(750)]);
});
