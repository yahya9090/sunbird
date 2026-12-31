//! `theme.color(0xRRGGBBAA)`, which Discord's views call for the colors they
//! hard-code instead of taking from the semantic table.

use iced_x86::{
   Decoder,
   DecoderOptions,
   Mnemonic,
   Register,
};

use crate::{
   Found,
   index::{
      Func,
      Index,
      Op,
   },
   locate::abi::{
      Abi,
      Arg::{
         Ptr,
         Scalar,
      },
   },
   only,
};

/// The blurple a mention's pill turns under the pointer.
const BLURPLE: u64 = 0x5865_F2FF;
/// The most the method spans: it loads the saturation and tail calls.
const SIZE: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FixedColor {
   /// `fn(colors: &SemanticColors, rgba: u32) -> u32`
   pub color:      usize,
   /// Where the saturation it applies sits, an `f32` that ends the table.
   pub saturation: usize,
   /// `fn(rgba: u32, saturation: f32) -> u32`, which the method ends in. A few
   /// views, sliders among them, call it with the table's saturation
   /// themselves.
   pub saturate:   Option<usize>,
}

pub fn fixed_color(ix: &Index<'_>) -> Found<FixedColor> {
   let painter = ix
      .literal(b"role-mention-dot<")
      .one("the painter of mention pills")?;
   let arg = ix.isa.arg(1).ok_or("no second argument")?;
   let steps = painter.steps();
   let mut colors = steps
      .windows(2)
      .filter(|pair| {
         matches!(pair[0].op, Op::Imm { reg, value, .. } if reg == arg && value == BLURPLE)
      })
      .filter_map(|pair| painter.callee(&pair[1]))
      .collect::<Vec<_>>();
   colors.sort_unstable();
   colors.dedup();
   let color = only(colors, "the method behind a pill's blurple")?;
   let saturation = saturation(ix, &ix.func(color)?)
      .ok_or("the blurple's method does not open with the saturation")?;
   Abi::plain(&[Ptr, Scalar]).check(ix, "fixed color", color)?;
   let saturate = <[usize; 1]>::try_from(ix.func(color)?.calls())
      .ok()
      .map(|[saturate]| saturate)
      .filter(|&saturate| {
         Abi::plain(&[Scalar])
            .check(ix, "saturate", saturate)
            .is_ok()
      });
   Ok(FixedColor {
      color,
      saturation,
      saturate,
   })
}

/// What a call's round button is drawn with: its fill, icon and hover fill,
/// for the kind of button it is. The neutral kinds' are hard-coded, past
/// [`FixedColor::color`] too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CallButton {
   /// `fn(out: &mut Colors, kind: u8, theme: &ThemeRef) -> &mut Colors`
   pub colors: usize,
   /// How many kinds its jump table has.
   pub kinds:  usize,
}

/// `Some(0xFFFFFF1A)`, the neutral button's fill, as one store writes it.
const NEUTRAL_FILL: u64 = 0xFFFF_FF1A_0000_0001;
const MAX_KINDS: usize = 16;

pub fn call_button(ix: &Index<'_>) -> Found<CallButton> {
   let color = ix.func(fixed_color(ix)?.color)?;
   let func = color
      .callers()
      .filter(|func| {
         func
            .steps()
            .iter()
            .any(|step| matches!(step.op, Op::Imm { value: NEUTRAL_FILL, .. }))
      })
      .one("the colors of a call's buttons")?;
   let table = func
      .steps()
      .iter()
      .find_map(|step| {
         match step.op {
            Op::Addr { target, .. } => Some(target),
            _ => None,
         }
      })
      .ok_or("a call button's kinds have no jump table")?;
   let kinds = (0..MAX_KINDS)
      .take_while(|kind| {
         ix.image
            .read(table + kind * 4, 4)
            .and_then(|entry| entry.try_into().ok())
            .and_then(|entry| table.checked_add_signed(i32::from_le_bytes(entry) as isize))
            .is_some_and(|block| (func.start..func.end).contains(&block))
      })
      .count();
   Abi::sret(&[Scalar, Ptr]).check(ix, "call button colors", func.start)?;
   Ok(CallButton {
      colors: func.start,
      kinds,
   })
}

fn saturation(ix: &Index<'_>, func: &Func<'_>) -> Option<usize> {
   if func.size() > SIZE {
      return None;
   }
   let step = *func.steps().first()?;
   let code = ix.image.read(step.at, usize::from(step.len))?;
   let load = Decoder::new(64, code, DecoderOptions::NONE).decode();
   (load.mnemonic() == Mnemonic::Movss
      && load.memory_base() == Register::RDI
      && load.memory_index() == Register::None)
      .then(|| usize::try_from(load.memory_displacement64()).ok())
      .flatten()
}
