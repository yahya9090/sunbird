//! Links that open and files that download without Discord asking first, for
//! the `trust-links` and `trust-files` tweaks, like Vencord's AlwaysTrust.
//!
//! Before it opens a link Discord looks its site or protocol up in the ones
//! the user trusted from the "Leaving Discord" dialog, and is told it is one.
//! Before it downloads a file it asks whether its name says it can run code,
//! and is told it does not. Sites Discord knows to be harmful stay blocked:
//! that is another list.

use std::{
   ffi::c_void,
   sync::{
      OnceLock,
      atomic::{
         AtomicBool,
         Ordering,
      },
   },
};

use phoenix_hook::image::Image;

/// `trusted(app, name, len) -> bool`.
type TrustedFn = unsafe extern "C" fn(*const c_void, *const u8, usize) -> bool;
/// `runs_code(name, len) -> bool`.
type RunsCodeFn = unsafe extern "C" fn(*const u8, usize) -> bool;

static DOMAIN: OnceLock<TrustedFn> = OnceLock::new();
static PROTOCOL: OnceLock<TrustedFn> = OnceLock::new();
static RUNS_CODE: OnceLock<RunsCodeFn> = OnceLock::new();
static LINKS: AtomicBool = AtomicBool::new(false);
static FILES: AtomicBool = AtomicBool::new(false);

pub fn install(image: &Image<'static>, ix: &crate::located::LazyIndex<'_>) {
   install_links(image, ix);
   install_files(image, ix);
}

fn install_links(image: &Image<'static>, ix: &crate::located::LazyIndex<'_>) {
   let found = match crate::located::get("always_trust::always_trust", || {
      phoenix_sigs::locate::always_trust::always_trust(ix)
   }) {
      Ok(found) => found,
      Err(err) => {
         log::warn!("always trust: {err}");
         return;
      },
   };
   // SAFETY: runs before Discord's threads; the detour has the function's ABI
   // and forwards every argument.
   if let Some(original) = unsafe {
      crate::hook::<TrustedFn>(
         image,
         found.is_trusted_domain,
         domain_detour as *const () as usize,
         "always trust: domains",
      )
   } {
      let _ = DOMAIN.set(original);
   }
   // SAFETY: as above.
   if let Some(original) = unsafe {
      crate::hook::<TrustedFn>(
         image,
         found.is_trusted_protocol,
         protocol_detour as *const () as usize,
         "always trust: protocols",
      )
   } {
      let _ = PROTOCOL.set(original);
   }
}

fn install_files(image: &Image<'static>, ix: &crate::located::LazyIndex<'_>) {
   let found = match crate::located::get("always_trust::runs_code", || {
      phoenix_sigs::locate::always_trust::runs_code(ix)
   }) {
      Ok(found) => found,
      Err(err) => {
         log::warn!("always trust: {err}");
         return;
      },
   };
   // SAFETY: as in `install_links`.
   if let Some(original) = unsafe {
      crate::hook::<RunsCodeFn>(
         image,
         found,
         runs_code_detour as *const () as usize,
         "always trust: files",
      )
   } {
      let _ = RUNS_CODE.set(original);
   }
}

pub fn links_ready() -> bool {
   DOMAIN.get().is_some() && PROTOCOL.get().is_some()
}

pub fn files_ready() -> bool {
   RUNS_CODE.get().is_some()
}

pub fn trust(links: bool, files: bool) {
   LINKS.store(links, Ordering::Relaxed);
   FILES.store(files, Ordering::Relaxed);
}

unsafe extern "C" fn domain_detour(app: *const c_void, name: *const u8, len: usize) -> bool {
   // SAFETY: forwards the function's own arguments.
   LINKS.load(Ordering::Relaxed) || unsafe { DOMAIN.wait()(app, name, len) }
}

unsafe extern "C" fn protocol_detour(app: *const c_void, name: *const u8, len: usize) -> bool {
   // SAFETY: forwards the function's own arguments.
   LINKS.load(Ordering::Relaxed) || unsafe { PROTOCOL.wait()(app, name, len) }
}

unsafe extern "C" fn runs_code_detour(name: *const u8, len: usize) -> bool {
   // SAFETY: forwards the function's own arguments.
   !FILES.load(Ordering::Relaxed) && unsafe { RUNS_CODE.wait()(name, len) }
}
