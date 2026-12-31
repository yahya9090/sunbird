//! AlwaysTrust: bypasses Discord's "Leaving Discord" link/protocol warning
//! modal by returning `true` from `MaskedLinkStore`'s domain and protocol
//! trust checks (`is_trusted_domain` and `is_trusted_protocol`).
//!
//! Enabled by default when compiled into the fork. Set
//! `SUNBIRD_ALWAYS_TRUST=0` to restore Discord's default warning dialog.

use std::{
   ffi::c_void,
   sync::OnceLock,
};

use phoenix_hook::image::Image;

type IsTrustedFn = unsafe extern "C" fn(*const c_void, *const u8, usize) -> bool;

static ORIG_DOMAIN: OnceLock<IsTrustedFn> = OnceLock::new();
static ORIG_PROTOCOL: OnceLock<IsTrustedFn> = OnceLock::new();

fn disabled_by_env() -> bool {
   matches!(
      std::env::var("SUNBIRD_ALWAYS_TRUST").as_deref(),
      Ok("0") | Ok("false") | Ok("off")
   )
}

unsafe extern "C" fn domain_detour(app: *const c_void, ptr: *const u8, len: usize) -> bool {
   if !disabled_by_env() {
      return true;
   }
   if let Some(orig) = ORIG_DOMAIN.get() {
      // SAFETY: forwards original arguments to the located function.
      return unsafe { orig(app, ptr, len) };
   }
   true
}

unsafe extern "C" fn protocol_detour(app: *const c_void, ptr: *const u8, len: usize) -> bool {
   if !disabled_by_env() {
      return true;
   }
   if let Some(orig) = ORIG_PROTOCOL.get() {
      // SAFETY: forwards original arguments to the located function.
      return unsafe { orig(app, ptr, len) };
   }
   true
}

pub fn install(image: &Image<'static>, ix: &crate::located::LazyIndex<'_>) {
   let found = match crate::located::get("always_trust::always_trust", || {
      phoenix_sigs::locate::always_trust::always_trust(ix)
   }) {
      Ok(found) => found,
      Err(err) => {
         log::warn!("always trust: {err}");
         return;
      },
   };

   // SAFETY: runs before Discord's threads; detours match the located ABI.
   if let Some(orig) = unsafe {
      crate::hook::<IsTrustedFn>(
         image,
         found.is_trusted_domain,
         domain_detour as *const () as usize,
         "always trust domain",
      )
   } {
      let _ = ORIG_DOMAIN.set(orig);
   }
   if let Some(orig) = unsafe {
      crate::hook::<IsTrustedFn>(
         image,
         found.is_trusted_protocol,
         protocol_detour as *const () as usize,
         "always trust protocol",
      )
   } {
      let _ = ORIG_PROTOCOL.set(orig);
   }
   log::info!(
      "always trust: hooked domain=0x{:x} protocol=0x{:x}",
      found.is_trusted_domain,
      found.is_trusted_protocol
   );
}
