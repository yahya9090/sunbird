//! How thick Discord's sliders draw their track, on x86-64 Linux: 4 px at
//! rest and 6 px under the pointer, loaded with the size of the round handle.

use phoenix_hook::pattern::Pattern;

use crate::{
   Found,
   index::Index,
};

/// The track and the handle at rest, and those under the pointer.
const REST: (f32, f32) = (4.0, 16.0);
const HOVERED: (f32, f32) = (6.0, 20.0);
/// How far the second pair is loaded after the first.
const REACH: usize = 0x60;
/// How much of the constants around a track's own holds the other sizes.
const NEAR: usize = 0x2_0000;
/// The slider is compiled into several crates, five times at rest and hovered
/// on 2.0.102204; many more would be something else.
const MOST: usize = 20;

/// One `movss xmm0, [rip + constant]` of a track's thickness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TrackLoad {
   /// Where its 32-bit displacement is, which ends the instruction.
   pub field:    usize,
   pub constant: usize,
}

/// Every load of a slider's or a range slider's track.
pub fn slider_track(ix: &Index<'_>) -> Found<Vec<TrackLoad>> {
   // movss xmm0, [rip + track]; movss [rsp + a], xmm0; movss xmm0, [rip + handle]
   const NARROW: Pattern =
      Pattern::new("F3 0F 10 05 ?? ?? ?? ?? F3 0F 11 44 24 ?? F3 0F 10 05 ?? ?? ?? ??");
   const WIDE: Pattern = Pattern::new(
      "F3 0F 10 05 ?? ?? ?? ?? F3 0F 11 84 24 ?? ?? ?? ?? F3 0F 10 05 ?? ?? ?? ??",
   );
   // The same built into other crates, where the handle comes by a movd.
   const MOVED: Pattern =
      Pattern::new("F3 0F 10 05 ?? ?? ?? ?? F3 0F 11 44 24 ?? 66 0F 6E 05 ?? ?? ?? ??");
   const MOVED_WIDE: Pattern = Pattern::new(
      "F3 0F 10 05 ?? ?? ?? ?? F3 0F 11 84 24 ?? ?? ?? ?? 66 0F 6E 05 ?? ?? ?? ??",
   );
   let mut loads = [(NARROW, 18), (WIDE, 21), (MOVED, 18), (MOVED_WIDE, 21)]
      .into_iter()
      .flat_map(|(pattern, handle)| {
         ix.image
            .scan(pattern)
            .into_iter()
            .map(move |at| (at + 4, at + handle))
      })
      .filter_map(|(track, handle)| {
         let load = |field| {
            let constant = relative(ix, field)?;
            Some((constant, float(ix, constant)?))
         };
         let ((constant, track_px), (_, handle_px)) = (load(track)?, load(handle)?);
         Some((TrackLoad { field: track, constant }, (track_px, handle_px)))
      })
      .filter(|&(_, sizes)| sizes == REST || sizes == HOVERED)
      .collect::<Vec<_>>();
   loads.sort_unstable_by_key(|(load, _)| load.field);
   let tracks = loads
      .windows(2)
      .filter(|pair| {
         pair[0].1 == REST && pair[1].1 == HOVERED && pair[1].0.field - pair[0].0.field < REACH
      })
      .flat_map(|pair| [pair[0].0, pair[1].0])
      .collect::<Vec<_>>();
   if tracks.is_empty() || tracks.len() > MOST {
      return Err(format!("{} loads of a slider's track", tracks.len()));
   }
   Ok(tracks)
}

/// A constant of `px` near `constant`, for a load to read in its place.
#[must_use]
pub fn constant_of(
   image: &phoenix_hook::image::Image<'_>,
   constant: usize,
   px: f32,
) -> Option<usize> {
   let start = (constant & !3).checked_sub(NEAR)?;
   (start..constant + NEAR)
      .step_by(4)
      .filter(|&at| image.read(at, 4) == Some(px.to_le_bytes().as_slice()))
      .min_by_key(|at| at.abs_diff(constant))
}

fn float(ix: &Index<'_>, at: usize) -> Option<f32> {
   Some(f32::from_le_bytes(ix.image.read(at, 4)?.try_into().ok()?))
}

fn relative(ix: &Index<'_>, field: usize) -> Option<usize> {
   let distance = i32::from_le_bytes(ix.image.read(field, 4)?.try_into().ok()?);
   field.checked_add(4)?.checked_add_signed(distance as isize)
}
