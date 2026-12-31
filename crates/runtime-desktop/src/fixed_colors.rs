//! The colors Discord's views hard-code, drawn in the theme's. A mention
//! under the pointer, for one, turns `#5865F2` whatever the theme sets. Every
//! view asks one method of the color table for them
//! ([`phoenix_sigs::locate::fixed_color`]), so while a theme is on, that method
//! answers for the brand and status colors with the token they stand for. A few
//! views, such as sliders, pass the table's saturation to the function it ends
//! in themselves, which gets the same answers from the theme showing.

use std::sync::atomic::{
   AtomicU32,
   AtomicUsize,
   Ordering,
};

use phoenix_hook::image::Image;

/// The tokens that stand in, in the order of [`OFFSETS`].
const TOKENS: [&str; 8] = [
   "background-brand",
   "control-primary-background-hover",
   "control-primary-background-active",
   "text-brand",
   "status-positive",
   "status-danger",
   "status-warning",
   "control-primary-text-default",
];
const BRAND: usize = 0;
const BRAND_HOVER: usize = 1;
const BRAND_ACTIVE: usize = 2;
const BRAND_TEXT: usize = 3;
const POSITIVE: usize = 4;
const DANGER: usize = 5;
const WARNING: usize = 6;
const ON_BRAND: usize = 7;

const WHITE: u32 = 0xFFFF_FFFF;
/// How far past a view's request for the brand its request for the white it
/// draws on it sits.
const PAIR_REACH: usize = 0xA0;
const UNSET: u32 = u32::MAX;

/// Where each of [`TOKENS`] sits in the color table.
static OFFSETS: [AtomicU32; TOKENS.len()] = [const { AtomicU32::new(UNSET) }; TOKENS.len()];
/// What each of [`TOKENS`] is in the theme showing.
static SHOWING: [AtomicU32; TOKENS.len()] = [const { AtomicU32::new(0) }; TOKENS.len()];
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_SATURATE: AtomicUsize = AtomicUsize::new(0);
/// Where the last request for the brand came from.
static BRAND_FROM: AtomicUsize = AtomicUsize::new(0);

pub fn install(image: &Image<'static>, ix: &crate::located::LazyIndex<'_>) {
   let found = match crate::located::FIXED_COLOR.get(ix) {
      Ok(found) => found,
      Err(err) => {
         log::warn!("fixed colors: {err}, they stay Discord's");
         return;
      },
   };
   // The saturation is the table's last field.
   let size = found.saturation + size_of::<f32>();
   let Some(offsets) = crate::mana_theme::token_offsets(&TOKENS, size) else {
      log::warn!("fixed colors: no color table to take them from, they stay Discord's");
      return;
   };
   for (slot, offset) in OFFSETS.iter().zip(offsets) {
      slot.store(offset, Ordering::Relaxed);
   }
   // SAFETY: runs before Discord's threads, and the shim keeps the method's
   // arguments and ABI.
   let original = unsafe {
      crate::hook::<usize>(
         image,
         found.color,
         shim as *const () as usize,
         "fixed colors",
      )
   };
   if let Some(original) = original {
      ORIGINAL.store(original, Ordering::Release);
      log::info!("fixed colors: hooked @ {:#x}", found.color);
   }
   let Some(saturate) = found.saturate else {
      log::warn!("fixed colors: sliders keep Discord's");
      return;
   };
   // SAFETY: as above.
   let original = unsafe {
      crate::hook::<usize>(
         image,
         saturate,
         saturate_shim as *const () as usize,
         "fixed colors, saturated",
      )
   };
   if let Some(original) = original {
      ORIGINAL_SATURATE.store(original, Ordering::Release);
   }
}

/// Takes the stand-ins from `table`, the theme showing.
pub fn publish(table: &[u8]) {
   for (slot, offset) in SHOWING.iter().zip(&OFFSETS) {
      let at = offset.load(Ordering::Relaxed) as usize;
      if let Some(word) = table.get(at..).and_then(<[u8]>::first_chunk) {
         slot.store(u32::from_le_bytes(*word), Ordering::Relaxed);
      }
   }
}

/// Hands [`color`] the address its caller goes on from, too.
#[unsafe(naked)]
extern "C" fn shim() {
   core::arch::naked_asm!(
      "mov rdx, qword ptr [rsp]",
      "jmp {color}",
      color = sym color,
   );
}

/// Hands [`saturate`] the address its caller goes on from, too.
#[unsafe(naked)]
extern "C" fn saturate_shim() {
   core::arch::naked_asm!(
      "mov rsi, qword ptr [rsp]",
      "jmp {saturate}",
      saturate = sym saturate,
   );
}

/// The function the method ends in, with `from` as the address of the call it
/// answers. The theme's own colors are saturated by the time they show.
unsafe extern "C" fn saturate(rgba: u32, saturation: f32, from: usize) -> u32 {
   if crate::mana_theme::themed()
      && let Some(token) = stand_in(rgba, from)
      && let Some(slot) = SHOWING.get(token)
      && let themed = slot.load(Ordering::Relaxed)
      && themed != 0
   {
      return fade(themed, rgba);
   }
   let original = ORIGINAL_SATURATE.load(Ordering::Acquire);
   if original == 0 {
      return rgba;
   }
   // SAFETY: the trampoline runs the function, with the caller's own arguments.
   unsafe {
      std::mem::transmute::<usize, unsafe extern "C" fn(u32, f32) -> u32>(original)(
         rgba, saturation,
      )
   }
}

/// The method, with `from` as the address of the call it answers.
unsafe extern "C" fn color(colors: *const u8, rgba: u32, from: usize) -> u32 {
   if crate::mana_theme::themed()
      && let Some(token) = stand_in(rgba, from)
      && let Some(slot) = OFFSETS.get(token)
      && let offset = slot.load(Ordering::Relaxed)
      && offset != UNSET
   {
      // SAFETY: `colors` is a live table, and `token_offsets` checked that the
      // offset is a color inside one.
      let themed = unsafe { colors.add(offset as usize).cast::<u32>().read_unaligned() };
      return fade(themed, rgba);
   }
   let original = ORIGINAL.load(Ordering::Acquire);
   if original == 0 {
      return rgba;
   }
   // SAFETY: the trampoline runs the method, with the caller's own arguments.
   unsafe {
      std::mem::transmute::<usize, unsafe extern "C" fn(*const u8, u32) -> u32>(original)(
         colors, rgba,
      )
   }
}

/// Which of [`TOKENS`] stands in for `rgba`, asked for at `from`.
fn stand_in(rgba: u32, from: usize) -> Option<usize> {
   if rgba == WHITE {
      let brand = BRAND_FROM.load(Ordering::Relaxed);
      // A call that asks for both, one after the other, says nothing of a pair.
      let after = from.wrapping_sub(brand);
      return (brand != 0 && (1..PAIR_REACH).contains(&after)).then_some(ON_BRAND);
   }
   let token = token(rgba >> 8)?;
   if token <= BRAND_ACTIVE {
      BRAND_FROM.store(from, Ordering::Relaxed);
   }
   Some(token)
}

const fn token(rgb: u32) -> Option<usize> {
   Some(match rgb {
      0x58_65F2 | 0x5A_68F2 | 0x63_74F4 | 0x50_5DDB => BRAND,
      0x46_54C0 => BRAND_HOVER,
      0x3A_48A3 | 0x30_3E8D | 0x34_42D9 | 0x2D_35AD => BRAND_ACTIVE,
      0x74_87F8 | 0x79_8DF9 | 0x8C_A0FD | 0x94_A8FF => BRAND_TEXT,
      0x3D_9E60 | 0x73_C48B | 0x00_8545 => POSITIVE,
      0xDA_3E44 | 0xD6_363F | 0xD2_2D39 => DANGER,
      0xFD_B833 => WARNING,
      _ => return None,
   })
}

/// `color` with its alpha times that of the color it replaces.
const fn fade(color: u32, replaced: u32) -> u32 {
   let alpha = ((color & 0xFF) * (replaced & 0xFF) + 127) / 255;
   (color & 0xFFFF_FF00) | alpha
}

#[cfg(test)]
mod tests {
   use super::{
      BRAND,
      ON_BRAND,
      WHITE,
      fade,
      stand_in,
   };

   #[test]
   fn takes_white_for_the_text_on_a_brand_fill_only_right_after_it() {
      assert_eq!(stand_in(WHITE, 0x1000), None);
      assert_eq!(stand_in(0x5865_F2FF, 0x1000), Some(BRAND));
      assert_eq!(stand_in(WHITE, 0x1010), Some(ON_BRAND));
      assert_eq!(stand_in(WHITE, 0x0FF0), None);
      assert_eq!(stand_in(WHITE, 0x1000), None, "the same call");
      assert_eq!(stand_in(WHITE, 0x2000), None);
      assert_eq!(stand_in(0x1234_56FF, 0x1010), None);
   }

   #[test]
   fn keeps_the_alpha_of_the_color_it_replaces() {
      assert_eq!(fade(0x1122_33FF, 0x5865_F252), 0x1122_3352);
      assert_eq!(fade(0x1122_3380, 0x5865_F2FF), 0x1122_3380);
      assert_eq!(fade(0x1122_33FF, 0x5865_F200), 0x1122_3300);
   }
}
