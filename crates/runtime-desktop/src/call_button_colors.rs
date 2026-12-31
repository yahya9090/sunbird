//! The round buttons of a call: mute, camera, share, leave and the rest.
//! Discord takes only the leave button's colors from the theme and hard-codes
//! the others', white over whatever is behind them. While a theme is on, each
//! kind takes the tokens it stands for here: `control-overlay-secondary-*` for
//! a button at rest, `control-overlay-primary-*` for one that is on and
//! `togglebutton-critical-*-selected` for a muted one, since `*-voice-muted` also
//! colors the small marks beside whoever is muted, on any surface.

use std::sync::{
   OnceLock,
   atomic::{
      AtomicUsize,
      Ordering,
   },
};

use phoenix_hook::image::Image;

const TOKENS: [&str; 9] = [
   "control-overlay-secondary-background-default",
   "control-overlay-secondary-icon-default",
   "control-overlay-secondary-background-hover",
   "control-overlay-primary-background-default",
   "control-overlay-primary-icon-default",
   "control-overlay-primary-background-hover",
   "togglebutton-critical-background-selected",
   "togglebutton-critical-icon-selected",
   "togglebutton-critical-background-selected-hover",
];
/// `#FFFFFF1A`, the neutral kind's fill.
const NEUTRAL: u32 = 0xFFFF_FF1A;

/// What the function returns, colors as `0xRRGGBBAA`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Colors {
   filled: u32,
   fill:   u32,
   icon:   u32,
   hover:  u32,
}

/// Discord's `ThemeRef`: which of its three forms it is, then its pointer.
#[repr(C)]
struct ThemeRef {
   form:    usize,
   pointer: *const u8,
}

impl ThemeRef {
   /// The color table, which sits behind the counts of the two shared forms.
   const fn colors(&self) -> *const u8 {
      self.pointer.wrapping_add(match self.form {
         0 => 0,
         2 => 0x10,
         _ => 0x70,
      })
   }
}

type ColorsFn = unsafe extern "C" fn(*mut Colors, u8, *const ThemeRef) -> *mut Colors;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
   /// No fill until the pointer is over it.
   Clear,
   Neutral,
   /// Sharing or showing video, green.
   On,
   Muted,
   /// The leave button, whose colors are the theme's already.
   Critical,
}

struct Kinds {
   kinds:   Vec<Kind>,
   offsets: [u32; TOKENS.len()],
}

static KINDS: OnceLock<Kinds> = OnceLock::new();
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

pub fn install(image: &Image<'static>, ix: &crate::located::LazyIndex<'_>) {
   let (found, saturation) = match (
      crate::located::CALL_BUTTON.get(ix),
      crate::located::FIXED_COLOR.get(ix),
   ) {
      (Ok(found), Ok(color)) => (found, color.saturation),
      (Err(err), _) | (_, Err(err)) => {
         log::warn!("call button colors: {err}, they stay Discord's");
         return;
      },
   };
   // SAFETY: the locator checked that `colors` takes a return slot, a scalar
   // and a pointer.
   let colors = unsafe { std::mem::transmute::<usize, ColorsFn>(found.colors) };
   let kinds = kinds(colors, found.kinds, saturation);
   let offsets = crate::mana_theme::token_offsets(&TOKENS, saturation + size_of::<f32>())
      .filter(|offsets| !offsets.contains(&u32::MAX));
   let (Some(kinds), Some(offsets)) = (kinds, offsets) else {
      log::warn!("call button colors: not the kinds expected, they stay Discord's");
      return;
   };
   let _ = KINDS.set(Kinds { kinds, offsets });
   // SAFETY: runs before Discord's threads, and the detour has the target's
   // ABI.
   let original = unsafe {
      crate::hook::<usize>(
         image,
         found.colors,
         detour as *const () as usize,
         "call button colors",
      )
   };
   if let Some(original) = original {
      ORIGINAL.store(original, Ordering::Release);
      log::info!("call button colors: hooked @ {:#x}", found.colors);
   }
}

/// What each of the function's `count` kinds is, from what it draws them with
/// on a table of no colors at full saturation.
fn kinds(colors: ColorsFn, count: usize, saturation: usize) -> Option<Vec<Kind>> {
   let mut table = vec![0_u32; saturation / 4 + 1];
   *table.last_mut()? = 1.0_f32.to_bits();
   let theme = ThemeRef {
      form:    0,
      pointer: table.as_ptr().cast(),
   };
   let kinds = (0..u8::try_from(count).ok()?)
      .map(|kind| {
         let mut out = Colors::default();
         // SAFETY: `kind` is in the function's jump table, and it only reads
         // colors and the saturation from the table, which holds them all.
         unsafe { colors(&raw mut out, kind, &raw const theme) };
         classify(out)
      })
      .collect::<Option<Vec<_>>>()?;
   let all = [
      Kind::Clear,
      Kind::Neutral,
      Kind::On,
      Kind::Muted,
      Kind::Critical,
   ];
   (kinds.len() == all.len() && all.iter().all(|kind| kinds.contains(kind))).then_some(kinds)
}

fn classify(colors: Colors) -> Option<Kind> {
   let [red, green, ..] = colors.icon.to_be_bytes();
   Some(match colors {
      Colors { filled: 0, .. } => Kind::Clear,
      Colors { fill: NEUTRAL, .. } => Kind::Neutral,
      Colors { icon: 0, .. } => Kind::Critical,
      _ if green > red => Kind::On,
      _ if red > green => Kind::Muted,
      _ => return None,
   })
}

unsafe extern "C" fn detour(out: *mut Colors, kind: u8, theme: *const ThemeRef) -> *mut Colors {
   let original = ORIGINAL.load(Ordering::Acquire);
   if original != 0 {
      // SAFETY: the trampoline runs the function, with the caller's arguments.
      unsafe { std::mem::transmute::<usize, ColorsFn>(original)(out, kind, theme) };
   }
   if crate::mana_theme::themed()
      && let Some(found) = KINDS.get()
      && let Some(&kind) = found.kinds.get(usize::from(kind))
      && let Some(first) = match kind {
         Kind::Clear | Kind::Neutral => Some(0),
         Kind::On => Some(3),
         Kind::Muted => Some(6),
         Kind::Critical => None,
      }
      && let Some(&[fill, icon, hover]) = found.offsets.get(first..first + 3)
   {
      // SAFETY: `theme` is the caller's live theme, `token_offsets` checked
      // that each offset is a color inside its table, and `out` is the
      // caller's slot.
      unsafe {
         let colors = (*theme).colors();
         let token = |offset: u32| {
            colors
               .wrapping_add(offset as usize)
               .cast::<u32>()
               .read_unaligned()
         };
         out.write(Colors {
            // Also at rest: only the half of a split button under the pointer
            // would get a fill.
            filled: 1,
            fill:   token(fill),
            icon:   token(icon),
            hover:  token(hover),
         });
      }
   }
   out
}

#[cfg(test)]
mod tests {
   use super::{
      Colors,
      Kind,
      classify,
   };

   #[test]
   fn tells_the_kinds_apart_by_what_discord_draws_them_with() {
      let colors = |filled, fill, icon, hover| {
         Colors {
            filled,
            fill,
            icon,
            hover,
         }
      };
      for (drawn, kind) in [
         (colors(0, 0, 0xFFFF_FFFF, 0xFFFF_FF1A), Kind::Clear),
         (colors(1, 0xFFFF_FF1A, 0xFFFF_FFFF, 0xFFFF_FF1A), Kind::Neutral),
         (colors(1, 0x0085_451F, 0x73C4_8BFF, 0x0085_453D), Kind::On),
         (colors(1, 0, 0xDA3E_44FF, 0xD22D_3929), Kind::Muted),
         (colors(1, 0, 0, 0), Kind::Critical),
      ] {
         assert_eq!(classify(drawn), Some(kind));
      }
      assert_eq!(classify(colors(1, 0x1111_11FF, 0x2222_22FF, 0)), None);
   }
}
