//! Discord's own reads and writes of the voice settings its RPC server and
//! settings page change: the input mode, and the volume and local mute kept
//! for each user.
//!
//! The input mode is one packed word: the push-to-talk release delay in its
//! low four bytes, the voice threshold, whether push to talk is on, and two
//! switches of voice detection.

use crate::{
   Found,
   index::{
      Func,
      Index,
      Op,
      Reg,
   },
   locate::abi::{
      Abi,
      Arg::{
         Ptr,
         Scalar,
      },
   },
};

const INPUT_MODE: &[u8] = b"libdiscord.voice.input_mode";
const LOCAL_VOLUMES: &[u8] = b"local_volumes";
/// The mode a new install starts in, which only the getter falls back to: 20 ms
/// of release delay, a threshold of -60 dB, voice activity, both switches on.
const DEFAULT_MODE: u64 = 0x0101_00C4_0000_0014;
/// The bit the setter tests to tell whether push to talk was on.
pub const PUSH_TO_TALK: u64 = 1 << 40;
/// The largest function that only names the volumes' field to serde.
const FIELD_HELPER: usize = 64;

/// Where the audio settings keep the muted users' `BTreeSet<u64>`.
pub const LOCAL_MUTES: usize = 0x20;
/// And their `BTreeMap<u64, f64>` of volumes in percent.
pub const VOLUMES: usize = 0x38;
/// A `BTreeMap<u64, f64>` leaf's length, and the edges only inner nodes have.
pub const MAP_LEN: usize = 0xBA;
pub const MAP_EDGES: usize = 0xC0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VoiceSettings {
   /// `fn(client: &Client) -> u64`
   pub input_mode:     usize,
   /// `fn(client: &Client, mode: u64) -> Result<(), Error>`
   pub set_input_mode: usize,
   /// `fn(client: &Client, own_user: u64) -> AudioSettings`
   pub audio:          usize,
   /// `drop_in_place::<AudioSettings>`
   pub drop_audio:     usize,
   /// `fn(client: &Client, own_user: u64, change: &Change) -> Result<_, Error>`
   pub change_user:    usize,
}

pub fn voice_settings(ix: &Index<'_>) -> Found<VoiceSettings> {
   let named = ix.literal(INPUT_MODE);
   let loads = |func: &Func<'_>, want: u64| {
      func
         .steps()
         .iter()
         .any(|step| matches!(step.op, Op::Imm { value, .. } if value == want))
   };
   let input_mode = named
      .iter()
      .filter(|func| loads(func, DEFAULT_MODE))
      .map(|func| func.start)
      .collect::<Vec<_>>();
   let &[input_mode] = input_mode.as_slice() else {
      return Err(format!("{} input mode getters", input_mode.len()));
   };
   let set_input_mode = named
      .filter(|func| func.start != input_mode && loads(func, PUSH_TO_TALK))
      .one("the input mode setter")?
      .start;

   let helper = ix
      .literal(LOCAL_VOLUMES)
      .filter(|func| func.end - func.start <= FIELD_HELPER)
      .one("the local volumes field")?;
   let saves = helper
      .callers()
      .one("the audio settings serializer")?
      .callers();
   let changes = saves
      .callers()
      .iter()
      .filter_map(|func| user_change(ix, func))
      .collect::<Vec<_>>();
   let &[(change_user, audio, drop_audio)] = changes.as_slice() else {
      return Err(format!("{} functions change one user's voice", changes.len()));
   };

   let found = VoiceSettings {
      input_mode,
      set_input_mode,
      audio,
      drop_audio,
      change_user,
   };
   Abi::plain(&[Ptr]).check(ix, "input mode", input_mode)?;
   Abi::sret(&[Ptr, Scalar]).check(ix, "set input mode", set_input_mode)?;
   Abi::sret(&[Ptr, Scalar]).check(ix, "audio settings", audio)?;
   Abi::plain(&[Ptr]).check(ix, "audio settings drop", drop_audio)?;
   Abi::sret(&[Ptr, Scalar, Ptr]).check(ix, "user voice change", change_user)?;
   Ok(found)
}

/// Whether `func` reads the audio settings, changes one user's mute and volume
/// and saves them: the function, the read, and what frees the settings when it
/// unwinds. Holds only while both collections sit where the runtime reads them.
fn user_change(ix: &Index<'_>, func: &Func<'_>) -> Option<(usize, usize, usize)> {
   let steps = func.steps();
   let (sp, arg) = (ix.isa.sp(), ix.isa.arg(0)?);
   let on_stack = |op: Op, reg: Option<Reg>| {
      match op {
         Op::Offset { reg: to, base, offset } if base == sp && reg.is_none_or(|reg| reg == to) => {
            Some(offset)
         },
         _ => None,
      }
   };
   let calls = steps
      .windows(2)
      .filter_map(|pair| {
         let Op::Call(callee) = pair[1].op else {
            return None;
         };
         Some((on_stack(pair[0].op, Some(arg))?, callee))
      })
      .collect::<Vec<_>>();
   let &(slot, audio) = calls.first()?;
   let own = calls
      .iter()
      .filter(|(at, _)| *at == slot)
      .map(|&(_, callee)| callee)
      .collect::<Vec<_>>();
   let &[_, drop_audio] = own.as_slice() else {
      return None;
   };
   let takes = |field: usize| {
      steps
         .iter()
         .any(|step| on_stack(step.op, None) == Some(slot + field.cast_signed()))
   };
   // The mute is an `Option<bool>` and the volume an `Option<f64>`, and a
   // volume of 100 leaves the map, which the function walks to remove it.
   let mute = steps
      .iter()
      .any(|step| matches!(step.op, Op::Cmp { value: 2, .. }));
   let volume = steps
      .iter()
      .any(|step| matches!(step.op, Op::CmpMem { offset: 0, size: 4, value: 1, .. }));
   let walks = steps.iter().any(|step| {
      matches!(step.op, Op::Load { offset, size: 2, .. } if offset == MAP_LEN.cast_signed())
   }) && steps.iter().any(|step| {
      matches!(step.op, Op::LoadIndexed { offset, size: 8, .. } if offset == MAP_EDGES.cast_signed())
   });
   (takes(LOCAL_MUTES) && takes(VOLUMES) && mute && volume && walks)
      .then_some((func.start, audio, drop_audio))
}

/// `fn(rpc: &Server, channel: u64, user: u64, speaking: bool)`, which tells
/// Discord's RPC clients that someone in the call started or stopped speaking.
/// It is called for everyone in the call, subscribed to or not.
pub fn speaking(ix: &Index<'_>) -> Found<usize> {
   let names = |name: &[u8]| {
      ix.funcs(
         ix.text(name)
            .into_iter()
            .flat_map(|at| ix.loads_of(at..at + 1))
            .map(|(site, _)| site),
      )
   };
   let func = names(b"SPEAKING_START")
      .and(&names(b"SPEAKING_STOP"))
      .one("the RPC speaking event")?;
   Abi::plain(&[Ptr, Scalar, Scalar, Scalar]).check(ix, "speaking event", func.start)?;
   Ok(func.start)
}
