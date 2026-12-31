//! People in a call louder than Discord's 200%, for the `voice-boost-<n>`
//! tweak, like Vencord's VolumeBooster.
//!
//! Discord's slider, and the volume it saves and syncs, stay between 0 and
//! 200%. What changes is how loud the part above 100% plays: at 200% the audio
//! library gets `n` percent. It asks through two pointers of its own
//! ([`phoenix_sigs::locate::voice_boost`]), so no code is written.

use std::{
   sync::{
      OnceLock,
      atomic::{
         AtomicBool,
         AtomicU32,
         Ordering,
      },
   },
   thread,
   time::Duration,
};

use phoenix_hook::image::{
   Image,
   swap_words,
};
use phoenix_sigs::locate::voice_boost::voice_boost;

/// `set(source, volume)`.
type SetFn = unsafe extern "C" fn(usize, f32);
/// `start(out, mixer, flag, decoder, source, muted, volume) -> out`.
type StartFn = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, f32) -> usize;

const LIBRARY: &str = "libdiscord_media_core.so";
/// How often to look for the audio library until Discord loads it.
const LOOK: Duration = Duration::from_secs(2);
/// What Discord plays at the end of its slider, in percent.
const STOCK: u32 = 200;

static SET: OnceLock<SetFn> = OnceLock::new();
static START: OnceLock<StartFn> = OnceLock::new();
static LOOKING: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
/// What the end of the slider plays at, in percent.
static LOUDEST: AtomicU32 = AtomicU32::new(STOCK);

/// Whether the tweak can work, as far as is known before the library loads.
pub fn ready() -> bool {
   !FAILED.load(Ordering::Acquire)
}

/// Plays the end of the slider at `percent`, or as Discord does for `None`. A
/// person already heard changes when their slider moves or they rejoin.
pub fn set(percent: Option<u16>) {
   LOUDEST.store(percent.map_or(STOCK, u32::from), Ordering::Release);
   if percent.is_none() || LOOKING.swap(true, Ordering::AcqRel) {
      return;
   }
   let spawned = thread::Builder::new()
      .name("sunbird-boost".to_owned())
      .spawn(look);
   if let Err(err) = spawned {
      log::warn!("voice boost: {err}");
      LOOKING.store(false, Ordering::Release);
   }
}

/// Waits for the audio library, then swaps its pointers.
fn look() {
   loop {
      // SAFETY: the images are dropped before the next look, and only the audio
      // library's code and constants are read, which Discord never unloads.
      let library = unsafe { Image::loaded() }
         .into_iter()
         .find(|image| image.file_name() == LIBRARY);
      if let Some(library) = library {
         if let Err(err) = install(&library) {
            log::warn!("voice boost: {err}");
            FAILED.store(true, Ordering::Release);
         }
         // Looking read all of the library, most of which never runs.
         #[cfg(target_os = "linux")]
         crate::trim::library(LIBRARY);
         return;
      }
      thread::sleep(LOOK);
   }
}

fn install(library: &Image<'static>) -> Result<(), String> {
   let found = voice_boost(library)?;
   let read = |slot| {
      library
         .read_usize(slot)
         .filter(|&to| library.is_code(to))
         .ok_or_else(|| "a pointer leads nowhere".to_owned())
   };
   let (set, start) = (read(found.set)?, read(found.start)?);
   // SAFETY: the locator checked that both pointers hold functions called with
   // these arguments. They are kept before a detour can run.
   unsafe {
      let _ = SET.set(std::mem::transmute::<usize, SetFn>(set));
      let _ = START.set(std::mem::transmute::<usize, StartFn>(start));
   }
   // SAFETY: both are aligned words of the loaded library, and its threads may
   // call either value: each detour takes the function's arguments.
   unsafe {
      swap_words(&[
         (found.set, set_detour as *const () as usize),
         (found.start, start_detour as *const () as usize),
      ])
   }
   .map_err(|err| err.to_string())?;
   log::info!("voice boost: ready");
   Ok(())
}

unsafe extern "C" fn set_detour(source: usize, volume: f32) {
   if let Some(original) = SET.get() {
      // SAFETY: the library's own arguments, with another volume.
      unsafe { original(source, boosted(volume)) };
   }
}

unsafe extern "C" fn start_detour(
   out: usize,
   mixer: usize,
   flag: usize,
   decoder: usize,
   source: usize,
   muted: usize,
   volume: f32,
) -> usize {
   let Some(original) = START.get() else {
      return out;
   };
   // SAFETY: the library's own arguments, with another volume.
   unsafe {
      original(
         out,
         mixer,
         flag,
         decoder,
         source,
         muted,
         boosted(volume),
      )
   }
}

fn boosted(volume: f32) -> f32 {
   scale(volume, LOUDEST.load(Ordering::Acquire))
}

/// `volume` with the part above 1 stretched so that 2 becomes `loudest`
/// percent.
fn scale(volume: f32, loudest: u32) -> f32 {
   if volume > 1.0 {
      (volume - 1.0).mul_add(loudest as f32 / 100.0 - 1.0, 1.0)
   } else {
      volume
   }
}

#[cfg(test)]
mod tests {
   use super::{
      STOCK,
      scale,
   };

   #[test]
   fn only_the_part_above_full_volume_is_stretched() {
      for volume in [0.0, 0.25, 1.0, 1.5, 2.0] {
         assert_eq!(scale(volume, STOCK), volume);
      }
      assert_eq!(scale(0.5, 1000), 0.5);
      assert_eq!(scale(1.0, 1000), 1.0);
      assert_eq!(scale(1.5, 400), 2.5);
      assert_eq!(scale(2.0, 400), 4.0);
      assert_eq!(scale(2.0, 1000), 10.0);
      assert!(scale(f32::NAN, 400).is_nan());
   }
}
