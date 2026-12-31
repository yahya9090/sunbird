//! Lets people in a call play louder than Discord's 200%, a port of
//! VolumeBooster for Vencord.

use std::cell::RefCell;

use sunbird::plugin::{
   log::{
      Level,
      write,
   },
   tweaks::{
      Held,
      take,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "multiplier",
      title = "Loudest",
      description = "How many times louder than normal someone plays with their volume slider at \
                     200%. Up to 100% nothing changes. Someone you already hear changes when you \
                     move their slider",
      default = 4.0,
      min = 2.0,
      max = 10.0,
      step = 0.5
   )]
   multiplier: f64,
}

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

fn apply(multiplier: f64) {
   let percent = (multiplier * 100.0).round().clamp(200.0, 1000.0) as u16;
   match take(&sunbird_sdk::voice_boost(percent)) {
      // The new hold goes in before the old one drops.
      Ok(held) => HELD.set(Some(held)),
      Err(err) => write(Level::Warn, &format!("volume booster: {}", err.name())),
   }
}

struct VolumeBooster;

#[sunbird_sdk::plugin(
   platform: ["linux-x86_64"],
   settings: Options,
   grants: [],
   description: "Turns people and streams in a call up past Discord's 200%",
   version: "1.0.0",
   author: "Nuckyz (Vencord VolumeBooster port)",
   enabled: false,
   min_sunbird: "2026.12.31.1755",
)]
impl Plugin for VolumeBooster {
   async fn init() -> Result<(), String> {
      apply(Options::load().multiplier);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      apply(options.multiplier);
   }
}
