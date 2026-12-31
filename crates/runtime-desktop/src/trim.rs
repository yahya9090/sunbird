//! Hands memory that only Sunbird's start needed back to the system: the pages
//! of Discord's files that only the locators read, and what is free in the heap.
//!
//! Locating reads most of a file of several hundred MB, and those pages stay in
//! memory although Discord runs little of it. They are clean copies of the
//! file, so the kernel drops them and reads back what Discord touches. A page
//! Sunbird or the dynamic linker changed is swapped out instead, never lost.
//!
//! glibc keeps what a program frees, in a heap for every few threads. Compiling
//! plugins and indexing the executable free a lot of it at once, and so does
//! Discord with every large server, so the heaps are trimmed from then on.
//!
//! Discord's own code goes too whenever nobody uses the window: what the last
//! hour's clicks read is most of what it keeps, and the next ones read back
//! only what they need.

use std::{
   ffi::OsStr,
   ops::Range,
   path::{
      Path,
      PathBuf,
   },
   thread,
   time::Duration,
};

/// Late enough for Discord's start and for plugins' native libraries, which
/// read the executable again.
const AFTER: Duration = Duration::from_secs(60);
/// By then the account is loaded, and what drawing it for the first time read
/// goes too. From then on only while Discord is idle, or it would wait for its
/// own code.
const AGAIN: Duration = Duration::from_secs(4 * 60);
const HEAPS_EVERY: Duration = Duration::from_secs(2 * 60);
/// How many of those in a row the window's thread has to be idle for.
const IDLE_FOR: u32 = 3;
/// How much of a core that thread takes at most while nobody uses the window.
const IDLE_SHARE: f64 = 0.05;
/// The files read whole, besides the executable: the audio library, for
/// `voice_boost`, and Sunbird, whose bundled plugins are compiled once.
const LIBRARIES: [&str; 2] = ["libdiscord_media_core.so", "libphoenix.so"];

pub fn start() {
   let _ = thread::Builder::new()
      .name("sunbird-trim".to_owned())
      .spawn(|| {
         for after in [AFTER, AGAIN] {
            thread::sleep(after);
            let before = resident();
            trim_heaps();
            let failed = std::env::current_exe().map_or(0, |exe| trim(&exe))
               + LIBRARIES.into_iter().map(library).sum::<usize>();
            let after = resident();
            log::info!(
               "trim: {} MB resident, {} MB before, {failed} ranges refused",
               after >> 20,
               before >> 20,
            );
         }
         let mut idle = 0;
         let mut used = window_time();
         loop {
            thread::sleep(HEAPS_EVERY);
            trim_heaps();
            let now = window_time();
            let busy = match (used, now) {
               (Some(used), Some(now)) => {
                  now.saturating_sub(used).as_secs_f64() > IDLE_SHARE * HEAPS_EVERY.as_secs_f64()
               },
               _ => true,
            };
            used = now;
            idle = if busy { 0 } else { idle + 1 };
            // Once for each time it falls idle.
            if idle == IDLE_FOR
               && let Ok(exe) = std::env::current_exe()
            {
               let before = resident();
               trim(&exe);
               log::info!(
                  "trim: idle, {} MB resident, {} MB before",
                  resident() >> 20,
                  before >> 20,
               );
            }
         }
      });
}

/// How long the thread of Discord's windows, the process's first, has run.
fn window_time() -> Option<Duration> {
   let process = std::process::id();
   let stat = std::fs::read_to_string(format!("/proc/self/task/{process}/schedstat")).ok()?;
   Some(Duration::from_nanos(stat.split_ascii_whitespace().next()?.parse().ok()?))
}

/// Returns the free pages of every heap to the system.
fn trim_heaps() {
   #[cfg(target_env = "gnu")]
   // SAFETY: takes each heap's own lock, as `free` does.
   unsafe {
      libc::malloc_trim(0);
   }
}

/// Pages out the loaded library called `name`, as [`trim`] does, and returns
/// how many ranges the kernel refused.
pub fn library(name: &str) -> usize {
   let mut files = std::fs::read_to_string("/proc/self/maps")
      .unwrap_or_default()
      .lines()
      .filter_map(|line| line.find('/').map(|at| PathBuf::from(&line[at..])))
      .filter(|path| path.file_name() == Some(OsStr::new(name)))
      .collect::<Vec<_>>();
   files.sort_unstable();
   files.dedup();
   files.iter().map(|file| trim(file)).sum()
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
fn the_window_threads_time_is_known() {
   assert!(window_time().is_some_and(|time| time > Duration::ZERO));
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
