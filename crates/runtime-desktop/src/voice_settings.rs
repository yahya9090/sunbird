//! Push to talk and each user's volume and local mute, through the functions
//! Discord's own settings page and RPC server use
//! ([`phoenix_sigs::locate::voice_settings`]).
//!
//! They run on Discord's runtime, where its RPC server calls them.

use std::{
   collections::HashMap,
   ffi::c_void,
   mem,
   ptr,
   sync::OnceLock,
};

use phoenix_hook::image::Image;
use phoenix_runtime::discord::DiscordError;
use phoenix_sigs::locate::voice_settings::{
   LOCAL_MUTES,
   MAP_EDGES,
   MAP_LEN,
   PUSH_TO_TALK,
   VOLUMES,
   VoiceSettings,
};

static SETTINGS: OnceLock<VoiceSettings> = OnceLock::new();
static SPEAKING: OnceLock<SpeakingFn> = OnceLock::new();

/// Room for the results and the audio settings, which take at most 0x80 bytes.
const OUT: usize = 0x200;
/// The first word of a result that holds no error.
const OK: u32 = u32::MAX;
/// The most entries a B-tree node holds, and more levels than one can have.
const NODE: usize = 11;
const LEVELS: usize = 16;
/// `Option<bool>`'s `None`.
const NO_MUTE: u8 = 2;
/// Where a B-tree node's keys start, after its parent.
const KEYS: usize = 8;
/// A `BTreeSet<u64>` leaf's length and edges, laid out as the map's without
/// values.
const SET_LEN: usize = MAP_LEN - NODE * 8;
const SET_EDGES: usize = MAP_EDGES - NODE * 8;

type SpeakingFn = extern "C" fn(*mut c_void, u64, u64, u8);
type ModeFn = unsafe extern "C" fn(*const c_void) -> u64;
type SetModeFn = unsafe extern "C" fn(*mut Out, *const c_void, u64) -> *mut Out;
type AudioFn = unsafe extern "C" fn(*mut Out, *const c_void, u64) -> *mut Out;
type DropFn = unsafe extern "C" fn(*mut Out);
type ChangeFn = unsafe extern "C" fn(*mut Out, *const c_void, u64, *const Change) -> *mut Out;

#[repr(C, align(16))]
struct Out([u8; OUT]);

/// `Option<f64>` as Discord lays it out.
#[repr(C)]
struct Volume {
   some:    u32,
   percent: f64,
}

/// What the change function's closure borrows.
#[repr(C)]
struct Change {
   mute:   *const u8,
   user:   *const u64,
   volume: *const Volume,
}

/// How a user sounds here. Volume is in percent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct User {
   pub volume: f64,
   pub muted:  bool,
}

impl Default for User {
   fn default() -> Self {
      Self {
         volume: 100.0,
         muted:  false,
      }
   }
}

pub fn install(image: &Image<'static>, ix: &crate::located::LazyIndex<'_>) {
   match crate::located::VOICE_SETTINGS.get(ix) {
      Ok(found) => drop(SETTINGS.set(found)),
      Err(err) => log::warn!("voice settings: {err}"),
   }
   match crate::located::SPEAKING.get(ix) {
      Ok(target) => {
         // SAFETY: runs before Discord's threads, and `speaking` takes what the
         // located function does.
         let original = unsafe {
            crate::hook::<SpeakingFn>(image, target, speaking as *const () as usize, "speaking")
         };
         if let Some(original) = original {
            let _ = SPEAKING.set(original);
         }
      },
      Err(err) => log::warn!("speaking: {err}"),
   }
}

/// Whether push to talk and users' volumes can be read and changed.
pub fn supported() -> bool {
   SETTINGS.get().is_some()
}

extern "C" fn speaking(rpc: *mut c_void, channel: u64, user: u64, on: u8) {
   crate::ii_discord_voice::on_speaking(user, on & 1 != 0);
   if let Some(original) = SPEAKING.get() {
      original(rpc, channel, user, on);
   }
}

/// Runs `call` with the functions and a `&Client` on Discord's runtime.
fn with_client<T: Send + 'static>(
   call: impl FnOnce(&VoiceSettings, *const c_void) -> Result<T, DiscordError> + Send + 'static,
) -> Result<T, DiscordError> {
   let settings = *SETTINGS.get().ok_or(DiscordError::NotInBuild {
      what: "the voice settings",
   })?;
   crate::discord::on_runtime(move || {
      let client = crate::clients::for_front().ok_or(DiscordError::NoSession)?;
      call(&settings, (&raw const client).cast())
   })?
}

fn check(out: &Out, setting: &str) -> Result<(), DiscordError> {
   if u32::from_ne_bytes([out.0[0], out.0[1], out.0[2], out.0[3]]) == OK {
      Ok(())
   } else {
      Err(DiscordError::SettingRefused {
         setting: setting.to_owned(),
      })
   }
}

pub fn push_to_talk() -> Result<bool, DiscordError> {
   with_client(|settings, client| {
      // SAFETY: the located getter, called with the `&Client` it takes.
      let mode = unsafe { mem::transmute::<usize, ModeFn>(settings.input_mode)(client) };
      Ok(mode & PUSH_TO_TALK != 0)
   })
}

/// Turns push to talk on, or voice activity, and keeps the rest of the mode.
pub fn set_push_to_talk(on: bool) -> Result<(), DiscordError> {
   with_client(move |settings, client| {
      let mut out = Out([0; OUT]);
      // SAFETY: the located getter and setter, called with the `&Client` they
      // take, a mode the getter returned but for its bool, and room for the
      // result.
      unsafe {
         let mode = mem::transmute::<usize, ModeFn>(settings.input_mode)(client);
         let mode = if on { mode | PUSH_TO_TALK } else { mode & !PUSH_TO_TALK };
         mem::transmute::<usize, SetModeFn>(settings.set_input_mode)(&raw mut out, client, mode);
      }
      check(&out, "push to talk")
   })
}

/// Changes how `user` sounds to the account `own`, which can't change itself.
pub fn set_user(
   own: u64,
   user: u64,
   muted: Option<bool>,
   volume: Option<f64>,
) -> Result<(), DiscordError> {
   if own == user {
      return Err(DiscordError::SettingRefused {
         setting: "your own volume".to_owned(),
      });
   }
   let volume = volume.filter(|percent| percent.is_finite());
   with_client(move |settings, client| {
      let mute = muted.map_or(NO_MUTE, u8::from);
      let volume = Volume {
         some:    u32::from(volume.is_some()),
         percent: volume.unwrap_or(100.0).clamp(0.0, 200.0),
      };
      let change = Change {
         mute:   &raw const mute,
         user:   &raw const user,
         volume: &raw const volume,
      };
      let mut out = Out([0; OUT]);
      // SAFETY: the located function, called with the `&Client` it takes, the
      // references its closure borrows and room for the result.
      unsafe {
         mem::transmute::<usize, ChangeFn>(settings.change_user)(
            &raw mut out,
            client,
            own,
            &raw const change,
         );
      }
      check(&out, "user volume")
   })
}

/// Everyone the account `own` muted here or gave another volume.
pub fn users(own: u64) -> Result<HashMap<u64, User>, DiscordError> {
   with_client(move |settings, client| {
      let mut out = Out([0; OUT]);
      let mut users = HashMap::<u64, User>::new();
      // SAFETY: the located read fills `out` with audio settings, whose set and
      // map the locator checked the places of. They are read before the drop
      // function frees them, once.
      unsafe {
         mem::transmute::<usize, AudioFn>(settings.audio)(&raw mut out, client, own);
         let at = (&raw const out).cast::<u8>();
         walk(at.add(LOCAL_MUTES), SET_LEN, SET_EDGES, &mut |node, index| {
            users.entry(key(node, index)).or_default().muted = true;
         });
         walk(at.add(VOLUMES), MAP_LEN, MAP_EDGES, &mut |node, index| {
            let volume = node.add(KEYS + (NODE + index) * 8).cast::<f64>().read();
            users.entry(key(node, index)).or_default().volume = volume;
         });
         mem::transmute::<usize, DropFn>(settings.drop_audio)(&raw mut out);
      }
      Ok(users)
   })
}

/// # Safety
///
/// `node` is a B-tree node with `u64` keys and `index` under its length.
unsafe fn key(node: *const u8, index: usize) -> u64 {
   // SAFETY: forwarded from the caller.
   unsafe { node.add(KEYS + index * 8).cast::<u64>().read() }
}

/// Calls `visit` with the node and index of each entry of the B-tree at `tree`.
///
/// # Safety
///
/// `tree` is a live `BTreeMap` or `BTreeSet` with `u64` keys, whose nodes keep
/// their length and edges at `len` and `edges`.
unsafe fn walk(
   tree: *const u8,
   len: usize,
   edges: usize,
   visit: &mut impl FnMut(*const u8, usize),
) {
   // SAFETY: a tree is its root, that node's height and the count of entries.
   let (root, height) = unsafe {
      (
         tree.cast::<*const u8>().read(),
         tree.add(8).cast::<usize>().read(),
      )
   };
   if root.is_null() || height >= LEVELS {
      return;
   }
   let mut nodes = vec![(root, height)];
   while let Some((node, height)) = nodes.pop() {
      // SAFETY: a live node, whose length says how many entries it holds.
      let count = usize::from(unsafe { ptr::read_unaligned(node.add(len).cast::<u16>()) });
      if count > NODE {
         return;
      }
      for index in 0..count {
         visit(node, index);
      }
      if height > 0 {
         // SAFETY: an inner node has one more edge than entries.
         nodes.extend((0..=count).map(|index| unsafe {
            (
               node.add(edges + index * 8).cast::<*const u8>().read(),
               height - 1,
            )
         }));
      }
   }
}

#[test]
fn a_map_reads_back() {
   use std::collections::{
      BTreeMap,
      BTreeSet,
   };

   // std lays its own trees out the way Discord's build does, so a toolchain
   // that moved a field fails here.
   let map = (0..500_u64)
      .map(|user| (user * 7, f64::from(u32::try_from(user % 200).unwrap_or(0))))
      .collect::<BTreeMap<_, _>>();
   let mut read = BTreeMap::new();
   // SAFETY: a live map of the walked shape.
   unsafe {
      walk((&raw const map).cast(), MAP_LEN, MAP_EDGES, &mut |node, index| {
         read.insert(key(node, index), node.add(KEYS + (NODE + index) * 8).cast::<f64>().read());
      });
   }
   assert_eq!(read, map);
   let set = (0..500_u64).map(|user| user * 3).collect::<BTreeSet<_>>();
   let mut read = BTreeSet::new();
   // SAFETY: a live set of the walked shape.
   unsafe {
      walk((&raw const set).cast(), SET_LEN, SET_EDGES, &mut |node, index| {
         read.insert(key(node, index));
      });
   }
   assert_eq!(read, set);
}
