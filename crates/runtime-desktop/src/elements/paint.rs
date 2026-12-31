//! Rules for what an element paints (`::text`, `::icon`, `::image`, `::box`),
//! applied as GPUI paints it. Text, icons and images have no style of their
//! own: their element hands GPUI a finished color or set of corners. Each of
//! `Window`'s paint functions is hooked, and inside a matching element its
//! argument is swapped for a changed copy. Of Discord's memory only the clip of
//! a marker in the server row is written, until the marker is painted.
//!
//! The window's ID stack is as valid while painting as during layout, so a
//! selector is matched against the names on it.

#[cfg(all(x86_desktop, any(windows, target_os = "linux")))]
pub mod voice_message;

use std::cell::{
   Cell,
   LazyCell,
   RefCell,
};

use phoenix_sigs::{
   layout,
   locate::paint::QuadShape,
};
use phoenix_themes::elements::{
   Sheet,
   props::{
      Axis,
      Edges,
      Len,
      Prop,
      Sizes,
   },
   selector::{
      Level,
      NameSet,
      Target,
   },
};

use crate::{
   elements::{
      Call,
      FOUND,
      Hook,
      INTS,
      guard,
      layout::at_zoom,
      path::{
         DEEPEST,
         Stack,
      },
      sheet,
      tint,
   },
   mana_theme::color_to_hsla,
};

/// The four hooks, in the order of `Paints::subject`.
const GLYPH: usize = 0;
pub const IMAGE: usize = 1;
const SVG: usize = 2;
pub const QUAD: usize = 3;
/// Where the rules for a slider's handle are matched, which the quad hook paints.
const THUMB: usize = 4;
const ENDINGS: [Target; 5] =
   [Target::Text, Target::Image, Target::Icon, Target::Box, Target::Thumb];
/// How wide a slider's handle is at 100% zoom, at rest and under the pointer
/// and between them.
const THUMB_PX: std::ops::RangeInclusive<f32> = 15.0..=21.0;

/// How thick a slider's track is at 100% zoom, at rest and under the pointer.
fn track_px() -> [f32; 2] {
   #[cfg(all(target_os = "linux", x86_desktop))]
   if let Some(px) = crate::slider_track::shown() {
      return [px; 2];
   }
   [4.0, 6.0]
}

pub static HOOKS: [Hook; 4] = [
   hook!("paint glyph", painted::<GLYPH>),
   hook!("paint image", painted::<IMAGE>),
   #[cfg(all(windows, target_arch = "x86_64"))]
   hook!("paint svg", painted_svg, ninth),
   #[cfg(not(all(windows, target_arch = "x86_64")))]
   hook!("paint svg", painted::<SVG>),
   hook!("paint quad", painted::<QUAD>),
];

type Floats = [f32; 4];

thread_local! {
   /// What a hooked call reads in place of Discord's own argument.
   static FLOATS: Cell<Floats> = const { Cell::new([0.0; 4]) };
   static QUAD_COPY: Cell<[u8; layout::PAINT_QUAD_CAP]> =
      const { Cell::new([0; layout::PAINT_QUAD_CAP]) };
   /// The rules each hook matched for the names on the last ID stack it saw.
   /// The glyphs of one run of text come one after another under the same
   /// stack.
   static MEMO: RefCell<[Memo; ENDINGS.len()]> = RefCell::new(Default::default());
   /// The bounds of the last quad as thick as a slider's track, which its
   /// handle is painted over.
   static TRACK: Cell<Floats> = const { Cell::new([0.0; 4]) };
   /// The bounds Discord gave the last handle that was reshaped. Its border
   /// is a quad of its own that comes after it.
   static HANDLE: Cell<Option<Floats>> = const { Cell::new(None) };
}

#[derive(Default)]
struct Memo {
   /// The generation of the rules in effect the memo is of.
   sheet: u64,
   /// Copied, since a name the stack held may be gone by the next call.
   names: Vec<Box<[u8]>>,
   rules: Vec<u32>,
}

/// # Safety
/// `call` is Discord's, of the paint function `KIND`.
unsafe fn painted<const KIND: usize>(call: Call) -> usize {
   // SAFETY: the caller's call of this painter.
   unsafe { paint_with::<KIND>(call, |call| HOOKS[KIND].pass(call)) }
}

/// # Safety
/// `call` is the SVG painter's call. Only the shared scene layout puts a
/// ninth argument at the address supplied by `win64::enter`.
#[cfg(all(windows, target_arch = "x86_64"))]
unsafe fn painted_svg(call: Call, ninth: *const usize) -> usize {
   if !FOUND.get().is_some_and(|found| found.paints.svg_ninth) {
      // SAFETY: the ordinary eight-place SVG layout.
      return unsafe { painted::<SVG>(call) };
   }
   // SAFETY: the locator verified nine places. The caller's stack slot
   // remains live until this synchronous call returns.
   unsafe {
      paint_with::<SVG>(call, |call| {
         super::win64::forward(HOOKS[SVG].original(), call, ninth)
      })
   }
}

/// # Safety
/// `call` belongs to the painter of `KIND`, and `pass` forwards the call to it.
unsafe fn paint_with<const KIND: usize>(
   mut call: Call,
   pass: impl FnOnce(&Call) -> usize,
) -> usize {
   #[cfg(all(x86_desktop, any(windows, target_os = "linux")))]
   {
      let mut done = false;
      // SAFETY: the caller's call, of `KIND`.
      guard("painting a lens or a voice message", || unsafe {
         done = super::lens::paint(KIND, &call) || (KIND == QUAD && voice_message::hold(call));
      });
      if done {
         return 0;
      }
   }
   let mut clip = None;
   guard("painting", || {
      if KIND == QUAD {
         // SAFETY: `paint_quad`'s own arguments, decoded by `paints`.
         clip = unsafe { turn_marker(&mut call.x) };
         // SAFETY: as above.
         unsafe { measure_quad(&call.x) };
      }
      if KIND == GLYPH && let Some(found) = FOUND.get() {
         let slot = found.paints.subject[GLYPH];
         if call.x[slot] != 0 && super::gradient::registered() {
            // SAFETY: paint_glyph reads a four-float HSLA from this argument.
            let color = unsafe { (call.x[slot] as *const Floats).read_unaligned() };
            // SAFETY: the live window of this glyph.
            if let Some(tint) = unsafe {
               super::gradient::glyph(call.x[0], call.float(0, 1), call.float(1, 1), color)
            } {
               call.x[slot] = FLOATS.with(|cell| {
                  cell.set(tint);
                  cell.as_ptr() as usize
               });
            }
         }
      }
      // SAFETY: `Window`'s paint function's own arguments, decoded by `paints`.
      unsafe { repaint(KIND, &mut call.x) };
   });
   let out = pass(&call);
   if let Some((at, clip)) = clip {
      // SAFETY: the window's own clip, which painting a quad neither moves nor
      // drops.
      unsafe { at.write_unaligned(clip) };
   }
   out
}

/// Points the call's argument at a changed copy when rules match.
///
/// # Safety
/// `x` are the arguments of the hooked paint function `kind`.
unsafe fn repaint(kind: usize, x: &mut [usize; INTS]) {
   let window = x[0];
   #[cfg(x86_desktop)]
   if kind == IMAGE
      && super::gray::wanted()
      // SAFETY: the window being painted.
      && let Some(stack) = FOUND.get().and_then(|found| unsafe { found.stack(window) })
   {
      // SAFETY: the caller's arguments of `paint_image`.
      unsafe { super::gray::paint(stack, x) };
   }
   let wanted = |sheet: &Sheet| {
      sheet.index.any_ending_in(ENDINGS[kind])
         || kind == QUAD && sheet.index.any_ending_in(Target::Thumb)
   };
   let (Some(sheet), Some(found)) = (sheet(wanted), FOUND.get()) else {
      return;
   };
   // SAFETY: the window being painted.
   let Some(stack) = (unsafe { found.stack(window) }) else {
      return;
   };
   let subject = found.paints.subject[kind];
   let _ = MEMO.try_with(|memo| {
      let mut memos = memo.borrow_mut();
      if x[subject] == 0 {
         return;
      }
      matched(&mut memos[kind], &sheet, sheet.generation, kind, stack);
      let props = |memo: &Memo| {
         let rules = memo.rules.clone();
         rules.into_iter().flat_map(|rule| sheet.rules[rule as usize].props.iter())
      };
      if kind == QUAD {
         // SAFETY: `paint_quad`'s `&PaintQuad`, of the shape `paints` read.
         let host = unsafe { Quad::read(x[subject] as *const u8, &found.paints.shape) };
         let thumbs = sheet.index.any_ending_in(Target::Thumb);
         if thumbs && host.track() {
            TRACK.set(host.get(host.shape.bounds));
         }
         let thumb = thumbs && host.thumb() && host.lies_on(TRACK.get());
         if thumb {
            matched(&mut memos[THUMB], &sheet, sheet.generation, THUMB, stack);
         }
         let thumb = thumb && !memos[THUMB].rules.is_empty();
         // The outline of a handle that has another shape now.
         let outline = thumbs
            && !host.filled()
            && host.bordered()
            && HANDLE.get() == Some(host.get(host.shape.bounds));
         if memos[QUAD].rules.is_empty() && !thumb && !outline {
            return;
         }
         let mut quad = host;
         for prop in props(&memos[QUAD]) {
            restyle(&mut quad, &host, prop);
         }
         if thumb {
            for prop in props(&memos[THUMB]) {
               reshape(&mut quad, &host, prop);
            }
            HANDLE.set(Some(host.get(host.shape.bounds)));
         }
         if outline {
            quad.set(quad.shape.border_widths, [0.0; 4]);
            HANDLE.set(None);
         }
         quad.fit_corners();
         x[subject] = QUAD_COPY.with(|cell| {
            cell.set(quad.bytes);
            cell.as_ptr() as usize
         });
         return;
      }
      let memo = &memos[kind];
      if memo.rules.is_empty() {
         return;
      }
      // SAFETY: the color or corner radii the function reads, four floats.
      let mut floats = unsafe { (x[subject] as *const Floats).read_unaligned() };
      for prop in props(memo) {
         match prop {
            Prop::TextColor(color) => floats = color_to_hsla(*color, None),
            Prop::Edge(Edges::Radius, corner, len) => set(&mut floats, *corner, px(*len)),
            _ => {},
         }
      }
      x[subject] = FLOATS.with(|cell| {
         cell.set(floats);
         cell.as_ptr() as usize
      });
   });
}

/// Points the call's quad at a turned copy when it is the marker of an entry
/// in the server row, and lets it out of its box, which clips it. What it
/// returns puts the clip back.
///
/// # Safety
/// `x` are the arguments of `paint_quad`.
#[expect(
   clippy::cast_ptr_alignment,
   reason = "vec_of requires eight-byte alignment"
)]
unsafe fn turn_marker(x: &mut [usize; INTS]) -> Option<(*mut Floats, Floats)> {
   let found = FOUND.get().filter(|_| crate::rail_row::active())?;
   let subject = found.paints.subject[QUAD];
   let stack = found.paints.clips?;
   if x[0] == 0 || x[subject] == 0 {
      return None;
   }
   // SAFETY: the decoded field is the pointer in the live window's clip Vec.
   let (clips, len) =
      unsafe { crate::folder_column::vec_of(x[0] as *const u8, isize::try_from(stack).ok()?) }?;
   if !(2..=DEEPEST).contains(&len) {
      return None;
   }
   let clips = clips.cast_mut().cast::<Floats>();
   // SAFETY: the last two of the stack's entries, of 16 bytes each.
   let (at, clip, outer) = unsafe {
      let at = clips.add(len - 1);
      (at, at.read_unaligned(), at.sub(1).read_unaligned())
   };
   // SAFETY: `paint_quad`'s `&PaintQuad`, of the shape `paints` read.
   let mut quad = unsafe { Quad::read(x[subject] as *const u8, &found.paints.shape) };
   let shape = quad.shape;
   let bounds = crate::rail_row::turned(quad.get(shape.bounds), clip)?;
   // SAFETY: the window being painted.
   let in_row = unsafe { found.stack(x[0]) }?
      .names(0)
      .any(|name| name == crate::rail_row::ID.as_bytes());
   if !in_row || !quad.filled() || quad.bordered() {
      return None;
   }
   // A quarter turn to the left: the top right corner is the top left one.
   let mut radii = quad.get(shape.corner_radii);
   radii.rotate_left(1);
   quad.set(shape.bounds, bounds);
   quad.set(shape.corner_radii, radii);
   x[subject] = QUAD_COPY.with(|cell| {
      cell.set(quad.bytes);
      cell.as_ptr() as usize
   });
   // SAFETY: the stack's last entry, as above.
   unsafe { at.write_unaligned(outer) };
   Some((at, clip))
}

/// Brings `memo` up to date with the rules of `sheet`, of `generation`,
/// ending in hook `kind`'s target that match the names on `stack`.
fn matched(memo: &mut Memo, sheet: &Sheet, generation: u64, kind: usize, stack: Stack<'_>) {
   let names = || stack.names(0).take(DEEPEST);
   if memo.sheet == generation && names().eq(memo.names.iter().map(|name| &**name)) {
      return;
   }
   memo.sheet = generation;
   memo.names = names().map(Box::from).collect();
   memo.rules.clear();
   let mut present = NameSet::default();
   names().for_each(|name| present.insert_name(name));
   let path = LazyCell::new(|| {
      let level = |name, target| {
         Level {
            name,
            target,
            container: false,
            ..Level::EMPTY
         }
      };
      names()
         .map(|name| level(name, Target::Div))
         .chain([level(&[], ENDINGS[kind])])
         .collect::<Vec<_>>()
   });
   memo
      .rules
      .extend(sheet.index.ending_in(ENDINGS[kind]).filter(|&number| {
         let rule = &sheet.rules[number as usize];
         present.contains(&rule.required) && rule.selector.matches(&path)
      }));
}

/// The pixels a length of a painted part comes to: `px` follow Discord's
/// zoom, `dpx` do not.
fn px(len: Len) -> Option<f32> {
   match len {
      Len::Px(px) => Some(at_zoom(px)),
      Len::Dpx(px) => Some(px),
      Len::Fraction(_) | Len::Auto => None,
   }
}

fn set(sides: &mut Floats, side: u8, value: Option<f32>) {
   if let Some(value) = value {
      sides[usize::from(side)] = value;
   }
}

/// The fills of header icons and the message box identify their painted bounds.
///
/// # Safety
/// `x` are the arguments of `paint_quad`.
unsafe fn measure_quad(x: &[usize; INTS]) {
   let icons = crate::double_click::wasm_clicks() || crate::context_menu::toolbar_secondary();
   let composer = crate::composer::room::active();
   if !icons && !composer {
      return;
   }
   let Some(found) = FOUND.get() else {
      return;
   };
   let quad = x[found.paints.subject[QUAD]] as *const u8;
   if quad.is_null() {
      return;
   }
   let shape = &found.paints.shape;
   // SAFETY: `paint_quad`'s `&PaintQuad`, of the shape `paints` read.
   let [color, bounds] = [shape.solid(), shape.bounds]
      .map(|at| unsafe { quad.add(at).cast::<Floats>().read_unaligned() });
   if icons {
      crate::double_click::quad_painted(color, bounds);
   }
   if composer {
      crate::composer::room::quad_painted(color, bounds);
   }
}

/// A copy of a `PaintQuad`, its parts where `shape` has them.
#[derive(Clone, Copy)]
struct Quad {
   bytes: [u8; layout::PAINT_QUAD_CAP],
   shape: &'static QuadShape,
}

impl Quad {
   const fn empty(shape: &'static QuadShape) -> Self {
      Self {
         bytes: [0; layout::PAINT_QUAD_CAP],
         shape,
      }
   }

   /// # Safety
   /// `at` points to a `PaintQuad` of `shape`.
   const unsafe fn read(at: *const u8, shape: &'static QuadShape) -> Self {
      let mut quad = Self::empty(shape);
      // SAFETY: the caller's quad, `shape.bytes` long, which the locator
      // checked fits the copy.
      unsafe { std::ptr::copy_nonoverlapping(at, quad.bytes.as_mut_ptr(), shape.bytes) };
      quad
   }

   fn get(&self, at: usize) -> Floats {
      std::array::from_fn(|index| {
         let word = self.bytes[at + index * 4..at + index * 4 + 4].try_into().unwrap_or_default();
         f32::from_ne_bytes(word)
      })
   }

   fn set(&mut self, at: usize, value: Floats) {
      for (index, float) in value.iter().enumerate() {
         self.bytes[at + index * 4..at + index * 4 + 4].copy_from_slice(&float.to_ne_bytes());
      }
   }

   fn filled(&self) -> bool {
      let background = self.shape.background;
      self.bytes[background..background + 4] != [0; 4] || self.get(self.shape.solid())[3] > 0.0
   }

   fn bordered(&self) -> bool {
      self.get(self.shape.border_widths).iter().any(|&width| width > 0.0)
   }

   /// Keeps the corners within the box, as Discord does before it paints
   /// one: the renderer leaves out what a larger radius cuts off.
   fn fit_corners(&mut self) {
      let [_, _, width, height] = self.get(self.shape.bounds);
      let most = width.min(height).max(0.0) / 2.0;
      let radii = self.get(self.shape.corner_radii).map(|radius| radius.min(most));
      self.set(self.shape.corner_radii, radii);
   }

   /// Whether it is as thick as the track of a slider, or a part of one.
   fn track(&self) -> bool {
      let height = self.get(self.shape.bounds)[3] / at_zoom(1.0);
      self.filled() && track_px().iter().any(|px| (height - px).abs() < 0.25)
   }

   /// Whether its middle is on the line through `track`'s, at most a handle
   /// past its ends: an empty part of a track has no width.
   fn lies_on(&self, track: Floats) -> bool {
      let [x, y, width, height] = self.get(self.shape.bounds);
      let (middle, across) = (x + width / 2.0, y + height / 2.0);
      track[3] > 0.0
         && (across - (track[1] + track[3] / 2.0)).abs() < 1.0
         && middle > track[0] - width
         && middle < track[0] + track[2] + width
   }

   /// Whether it is a filled circle the size of a slider's handle.
   fn thumb(&self) -> bool {
      let [_, _, width, height] = self.get(self.shape.bounds);
      let zoom = at_zoom(1.0);
      self.filled()
         && (width - height).abs() < 0.5
         && THUMB_PX.contains(&(width / zoom))
         && self
            .get(self.shape.corner_radii)
            .iter()
            .all(|&radius| radius >= width / 2.0 - 1.0)
   }
}

/// Sets a part of `quad` whether it has it or not.
fn put(quad: &mut Quad, prop: &Prop) {
   let shape = quad.shape;
   match prop {
      Prop::Background(color) => quad.set(shape.solid(), color_to_hsla(*color, None)),
      Prop::BorderColor(color) => quad.set(shape.border_color, color_to_hsla(*color, None)),
      Prop::Edge(Edges::BorderWidth | Edges::Radius, side, len) => {
         let at = if matches!(prop, Prop::Edge(Edges::Radius, ..)) {
            shape.corner_radii
         } else {
            shape.border_widths
         };
         let mut values = quad.get(at);
         set(&mut values, *side, px(*len));
         quad.set(at, values);
      },
      _ => {},
   }
}

/// One `::box` declaration on a `PaintQuad`, Discord's `host` as it came. An
/// element paints its background and its border as separate quads, the
/// border after its children, so a property changes only a quad that has
/// that part. A tint takes Discord's color, whatever rules wrote before it.
fn restyle(quad: &mut Quad, host: &Quad, prop: &Prop) {
   match prop {
      Prop::Background(_) if quad.filled() => {
         let background = quad.shape.background;
         quad.bytes[background..background + layout::BACKGROUND].fill(0);
         put(quad, prop);
      },
      Prop::BackgroundTint(color) => {
         let (background, solid) = (host.shape.background, host.shape.solid());
         let under = host.get(solid);
         if host.bytes[background..background + 4] == [0; 4] && under[3] > 0.0 {
            quad.set(solid, tint(under, *color));
         }
      },
      Prop::BorderColor(_) | Prop::Edge(Edges::BorderWidth, ..) if quad.bordered() => {
         put(quad, prop);
      },
      Prop::Edge(Edges::Radius, ..) => put(quad, prop),
      _ => {},
   }
}

/// One `::thumb` declaration on a slider's handle: as [`restyle`], but it can
/// get a border, and its width and height change around its middle.
fn reshape(quad: &mut Quad, host: &Quad, prop: &Prop) {
   match prop {
      Prop::Size(Sizes::Size, axis, len) => {
         let Some(px) = px(*len) else {
            return;
         };
         let mut bounds = quad.get(quad.shape.bounds);
         let side = match axis {
            Axis::Width => 0,
            Axis::Height => 1,
         };
         bounds[side] += (bounds[side + 2] - px) / 2.0;
         bounds[side + 2] = px;
         quad.set(quad.shape.bounds, bounds);
      },
      Prop::BorderColor(_) | Prop::Edge(Edges::BorderWidth, ..) => put(quad, prop),
      _ => restyle(quad, host, prop),
   }
}

#[cfg(test)]
mod tests {
   use phoenix_themes::{
      Color,
      ThemeSpec,
   };

   use super::*;
   use crate::elements::path::tests::stack;

   /// What was matched for the names on one stack is not kept for others.
   #[test]
   fn matching_follows_the_names() {
      let elements = ThemeSpec::parse_css("#a::box { background: #ffffff; }").elements();
      let named = stack(&[Some("a")]);
      let mut memo = Memo::default();
      matched(&mut memo, &elements.dark, 1, QUAD, Stack::new(&named));
      assert_eq!(memo.rules.len(), 1);
      matched(&mut memo, &elements.dark, 1, QUAD, Stack::new(&stack(&[Some("b")])));
      assert_eq!(memo.rules, Vec::<u32>::new());
   }

   fn quad(background: Floats, widths: Floats) -> Quad {
      // As `paints` reads it on 2498 and 2.0.100805.
      const SHAPE: QuadShape = QuadShape {
         background:    0x4,
         bounds:        0x4C,
         corner_radii:  0x5C,
         border_widths: 0x6C,
         border_color:  0x7C,
         bytes:         0x8C,
      };
      let mut quad = Quad::empty(&SHAPE);
      quad.set(quad.shape.solid(), background);
      quad.set(quad.shape.border_widths, widths);
      quad.set(quad.shape.corner_radii, [8.0; 4]);
      quad
   }

   #[test]
   fn a_round_handle_is_reshaped_around_its_middle() {
      let mut host = quad([0.0, 0.0, 1.0, 1.0], [0.0; 4]);
      host.set(host.shape.bounds, [100.0, 50.0, 16.0, 16.0]);
      assert!(host.thumb());
      let mut handle = host;
      for (axis, px) in [(Axis::Width, 4.0), (Axis::Height, 28.0)] {
         reshape(&mut handle, &host, &Prop::Size(Sizes::Size, axis, Len::Px(px)));
      }
      assert_eq!(handle.get(handle.shape.bounds), [106.0, 44.0, 4.0, 28.0]);
      host.set(host.shape.bounds, [100.0, 50.0, 300.0, 16.0]);
      assert!(!host.thumb(), "a track");
   }

   #[test]
   fn a_handle_lies_on_its_track() {
      let mut handle = quad([0.0, 0.0, 1.0, 1.0], [0.0; 4]);
      handle.set(handle.shape.bounds, [100.0, 50.0, 16.0, 16.0]);
      assert!(handle.lies_on([20.0, 56.0, 300.0, 4.0]));
      assert!(handle.lies_on([108.0, 56.0, 0.0, 4.0]), "an empty part");
      assert!(!handle.lies_on([20.0, 80.0, 300.0, 4.0]), "another row");
      assert!(!handle.lies_on([200.0, 56.0, 300.0, 4.0]), "beside it");
      assert!(!handle.lies_on([0.0; 4]), "no track yet");
      let mut track = handle;
      track.set(track.shape.bounds, [20.0, 56.0, 300.0, 4.0]);
      assert!(track.track() && !handle.track());
   }

   #[test]
   fn corners_stay_within_the_box() {
      let mut button = quad([0.0, 0.0, 1.0, 1.0], [0.0; 4]);
      button.set(button.shape.bounds, [0.0, 0.0, 40.0, 30.0]);
      button.set(button.shape.corner_radii, [999.0, 6.0, 6.0, 999.0]);
      button.fit_corners();
      assert_eq!(button.get(button.shape.corner_radii), [15.0, 6.0, 6.0, 15.0]);
   }

   #[test]
   fn a_box_changes_only_the_part_it_has() {
      let white = Prop::Background(Color::rgb(255, 255, 255));
      let tinted = Prop::BackgroundTint(Color::rgba(255, 0, 0, 128));
      let red = Prop::BorderColor(Color::rgb(255, 0, 0));
      let square = (0..4).map(|corner| Prop::Edge(Edges::Radius, corner, Len::Px(0.0)));
      let square = square.collect::<Vec<_>>();
      let mut background = quad([0.0, 0.0, 0.1, 1.0], [0.0; 4]);
      let mut border = quad([0.0; 4], [1.0; 4]);
      let host = quad([0.5, 0.5, 0.5, 0.5], [0.0; 4]);
      let mut tinted_background = host;
      let blue = Color::rgba(0, 0, 255, 64);
      for prop in [&tinted, &white, &Prop::BackgroundTint(blue)] {
         restyle(&mut tinted_background, &host, prop);
      }
      for quad in [&mut background, &mut border] {
         let host = *quad;
         for prop in [&tinted, &white, &red].into_iter().chain(&square) {
            restyle(quad, &host, prop);
         }
      }
      let shape = background.shape;
      let white = color_to_hsla(Color::rgb(255, 255, 255), None);
      assert_eq!(background.get(shape.solid()), white);
      let blue = color_to_hsla(blue, None);
      assert_eq!(tinted_background.get(shape.solid()), [blue[0], blue[1], blue[2], 0.5 * blue[3]]);
      assert_eq!(background.get(shape.border_color), [0.0; 4], "no border to color");
      assert_eq!(border.get(shape.solid()), [0.0; 4], "no background to fill");
      assert_eq!(border.get(shape.border_color), color_to_hsla(Color::rgb(255, 0, 0), None));
      assert_eq!(background.get(shape.corner_radii), [0.0; 4]);
      assert_eq!(border.get(shape.corner_radii), [0.0; 4]);
   }
}
