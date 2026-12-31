//! Where Discord's audio library is told how loud one person is, on x86-64
//! Linux: `libdiscord_media_core.so`, not Discord's own binary.
//!
//! The library caps a person's volume at twice its own level, then hands it on
//! through two pointers. One sets it on audio that already plays, the other
//! starts a person's audio with it.

use phoenix_hook::{
   image::Image,
   pattern::Pattern,
};

use crate::Found;

/// The most a person's volume can be before the pointers see it.
const CAP: f32 = 2.0;
/// The furthest the start of a person's audio lies from its cap.
const CAP_REACH: usize = 0xE0;

/// The pointers the audio library calls with one person's volume in `xmm0`.
#[derive(Clone, Copy, Debug)]
pub struct VoiceBoost {
   /// Holds `set(source, volume)`.
   pub set:   usize,
   /// Holds `start(out, mixer, flag, decoder, source, muted, volume) -> out`.
   pub start: usize,
}

/// Both pointers in the audio library's `image`.
pub fn voice_boost(image: &Image<'_>) -> Found<VoiceBoost> {
   // minss xmm0, xmm1; add rdi, 0x40; call [rip + set]
   const SET: Pattern = Pattern::new("F3 0F 5D C1 48 83 C7 40 FF 15 ?? ?? ?? ??");
   // xorps xmm1, xmm1; maxss xmm0, xmm1; movss [rdi + a], xmm0;
   // mulss xmm0, [rdi + b]; movss [rdi + c], xmm0; ret
   const SETTER: Pattern = Pattern::new(
      "0F 57 C9 F3 0F 5F C1 F3 0F 11 87 ?? ?? ?? ?? F3 0F 59 87 ?? ?? ?? ?? F3 0F 11 87 ?? ?? ?? \
       ?? C3",
   );
   const SETTER_LEN: usize = 32;
   // movzx edx, [rsp + a]; movzx r9d, cl; lea r8, [rip + b]; lea rdi, [rsp + c];
   // mov rsi, rbx; mov rcx, rax; call [rip + start]
   const START: Pattern = Pattern::new(
      "0F B6 54 24 ?? 44 0F B6 C9 4C 8D 05 ?? ?? ?? ?? 48 8D BC 24 ?? ?? ?? ?? 48 89 DE 48 89 C1 \
       FF 15 ?? ?? ?? ??",
   );

   let set = image
      .scan(SET)
      .into_iter()
      .filter(|&at| capped(image, at))
      .filter_map(|at| relative(image, at + 10))
      .filter(|&slot| {
         image
            .read_usize(slot)
            .and_then(|setter| image.read(setter, SETTER_LEN))
            .is_some_and(|code| SETTER.find_in(code).as_slice() == [0])
      })
      .collect::<Vec<_>>();
   let start = image
      .scan(START)
      .into_iter()
      .filter(|&at| (at.saturating_sub(CAP_REACH)..at).any(|cap| capped(image, cap)))
      .filter_map(|at| relative(image, at + 32))
      .filter(|&slot| image.read_usize(slot).is_some_and(|to| image.is_code(to)))
      .collect::<Vec<_>>();
   Ok(VoiceBoost {
      set:   crate::only(set, "voice boost: volume setter")?,
      start: crate::only(start, "voice boost: audio start")?,
   })
}

/// Whether `minss xmm0, xmm1` at `at` caps a volume `movss` loaded just before.
fn capped(image: &Image<'_>, at: usize) -> bool {
   let load = || {
      let start = at.checked_sub(8)?;
      let code = image.read(start, 12)?;
      (code[..4] == [0xF3, 0x0F, 0x10, 0x05] && code[8..] == [0xF3, 0x0F, 0x5D, 0xC1])
         .then(|| relative(image, start + 4))?
   };
   load().and_then(|cap| image.read(cap, 4)) == Some(CAP.to_le_bytes().as_slice())
}

/// What the 32-bit displacement at `field`, which ends its instruction, names.
fn relative(image: &Image<'_>, field: usize) -> Option<usize> {
   let distance = i32::from_le_bytes(image.read(field, 4)?.try_into().ok()?);
   field.checked_add(4)?.checked_add_signed(distance as isize)
}

#[cfg(all(test, feature = "file"))]
mod tests {
   use super::voice_boost;
   use crate::file::BinaryFile;

   /// Reads the library `SUNBIRD_MEDIA_CORE` names, since `sigscan` only checks
   /// Discord's own binary.
   #[test]
   #[ignore = "needs SUNBIRD_MEDIA_CORE"]
   fn finds_both_pointers() {
      let path = std::env::var("SUNBIRD_MEDIA_CORE").expect("SUNBIRD_MEDIA_CORE");
      let data = std::fs::read(&path).expect("the library");
      let file = BinaryFile::parse(&path, &data).expect("an ELF file");
      let found = voice_boost(file.image()).expect("both pointers");
      println!("{found:#x?}");
      assert_ne!(found.set, found.start);
   }
}
