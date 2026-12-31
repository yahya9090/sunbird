//! Hands the pages of Discord's executable that only the locators read back to
//! the system.
//!
//! Locating reads most of a file of several hundred MB, and those pages stay in
//! memory although Discord runs little of it. They are clean copies of the
//! file, so the kernel drops them and reads back what Discord touches. A page
//! Sunbird or the dynamic linker changed is swapped out instead, never lost.

use std::{
   ops::Range,
   path::Path,
   thread,
   time::Duration,
};

/// Late enough for Discord's start and for plugins' native libraries, which
/// read the executable again.
const AFTER: Duration = Duration::from_secs(60);

pub fn start() {
   let _ = thread::Builder::new()
      .name("sunbird-trim".to_owned())
      .spawn(|| {
         thread::sleep(AFTER);
         let Ok(exe) = std::env::current_exe() else {
            return;
         };
         let before = resident();
         let failed = trim(&exe);
         let after = resident();
         log::info!(
            "trim: {} MB resident, {} MB before, {failed} ranges refused",
            after >> 20,
            before >> 20,
         );
      });
}

/// Pages out every mapping of `file` that is not writable, and returns how many
/// the kernel refused.
fn trim(file: &Path) -> usize {
   mappings(file)
      .into_iter()
      .filter(|range| {
         // SAFETY: MADV_PAGEOUT keeps what the pages hold: they fault back in
         // from the file or from swap, even if the range changed meanwhile.
         unsafe {
            libc::madvise(
               range.start as *mut libc::c_void,
               range.len(),
               libc::MADV_PAGEOUT,
            ) != 0
         }
      })
      .count()
}

fn mappings(file: &Path) -> Vec<Range<usize>> {
   let Some(file) = file.to_str() else {
      return Vec::new();
   };
   std::fs::read_to_string("/proc/self/maps")
      .unwrap_or_default()
      .lines()
      .filter(|line| line.split_once('/').is_some_and(|(_, path)| path == &file[1..]))
      .filter_map(|line| {
         let mut words = line.split_ascii_whitespace();
         let (start, end) = words.next()?.split_once('-')?;
         let writable = words.next()?.as_bytes().get(1) == Some(&b'w');
         let range = usize::from_str_radix(start, 16).ok()?..usize::from_str_radix(end, 16).ok()?;
         (!writable).then_some(range)
      })
      .collect()
}

/// Bytes of this process in memory.
fn resident() -> usize {
   std::fs::read_to_string("/proc/self/statm")
      .ok()
      .and_then(|text| text.split_ascii_whitespace().nth(1)?.parse::<usize>().ok())
      .map_or(0, |pages| pages << 12)
}

#[test]
fn a_trimmed_file_reads_the_same() {
   let exe = std::env::current_exe().unwrap();
   let ranges = mappings(&exe);
   assert!(!ranges.is_empty());
   let sum = || {
      ranges
         .iter()
         .flat_map(|range| {
            // SAFETY: the test's own executable, mapped for its whole life.
            unsafe { std::slice::from_raw_parts(range.start as *const u8, range.len()) }
         })
         .fold(0_u64, |sum, &byte| sum.wrapping_mul(31).wrapping_add(u64::from(byte)))
   };
   let read = sum();
   let before = resident();
   assert_eq!(trim(&exe), 0);
   let after = resident();
   assert!(after < before, "{after} of {before} bytes are left");
   assert_eq!(sum(), read);
}
