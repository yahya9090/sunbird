//! How thick a slider's track is, for a theme's `--slider-track-size`. The
//! sizes are constants of the code that builds a slider, which every other
//! size of it follows, so the code reads another constant instead.

use std::sync::{
   Mutex,
   OnceLock,
   PoisonError,
};

use phoenix_sigs::locate::slider_track::{
   TrackLoad,
   constant_of,
};

static LOADS: OnceLock<Vec<TrackLoad>> = OnceLock::new();
/// What the tracks have now, `None` for Discord's own.
static SHOWN: Mutex<Option<f32>> = Mutex::new(None);

pub fn install(ix: &crate::located::LazyIndex<'_>) {
   match crate::located::SLIDER_TRACK.get(ix) {
      Ok(loads) => {
         let _ = LOADS.set(loads);
      },
      Err(err) => log::warn!("slider track: {err}, --slider-track-size does nothing"),
   }
}

/// How thick a theme made the tracks at 100% zoom, `None` for Discord's own.
pub fn shown() -> Option<f32> {
   *SHOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Makes every track `px` thick at 100% zoom, or as Discord has it for `None`.
/// On the UI thread, which is the one that builds sliders.
pub fn set(px: Option<f32>) {
   let mut shown = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
   if *shown == px {
      return;
   }
   let (Some(loads), Some(state)) = (LOADS.get(), phoenix_runtime::state()) else {
      return;
   };
   *shown = px;
   for load in loads {
      let to = match px {
         Some(px) => constant_of(&state.image, load.constant, px),
         None => Some(load.constant),
      };
      let distance = to.and_then(|to| {
         i32::try_from(to.wrapping_sub(load.field + 4).cast_signed()).ok()
      });
      let Some(distance) = distance else {
         log::warn!("slider track: no constant of {px:?} px");
         return;
      };
      // SAFETY: the displacement of a load the locator decoded, which only
      // this thread runs.
      if let Err(err) = unsafe { state.image.write_code(load.field, &distance.to_le_bytes()) } {
         log::warn!("slider track: {err}");
         return;
      }
   }
}
