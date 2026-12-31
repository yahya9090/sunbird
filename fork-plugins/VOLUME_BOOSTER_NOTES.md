# VolumeBooster on Linux (`discord-phoenix` 2.0.102204)

`plugins/volume-booster` takes the `voice-boost-<percent>` tweak (200 to 1000), which
`crates/runtime-desktop/src/voice_boost.rs` carries out. Discord's slider, saved volumes and what it
syncs stay between 0 and 200%; only the part above 100% is played louder, so 200% becomes `<percent>`.

## Where
The volume is applied in `lib/discord-phoenix/libdiscord_media_core.so`, not in Discord's binary. It is
loaded after start in the same process, so a thread looks for it once the tweak is held.
- `0x65506c1` turns 0-200 into a gain, `0x45c2e30` sends it with command 11 (`0x49dc6f0`), as on Windows.
- One person's gain is capped at 2.0 in three places: `0x49d2884` (the command), `0x49d77ec` (joining)
  and `0x49ab5b4` (started again).
- After the caps it goes through two pointers in `.data.rel.ro`: `0x69b95d0` (`set`, `0x59dcc50`) and
  `0x69b9398` (`start`, `0x59f1650`). Swapping those needs no code patch.

`crates/sigs/src/locate/voice_boost.rs` finds both. `sigscan` reads Discord's binary alone, so check it with
`SUNBIRD_MEDIA_CORE=<library> cargo test -p phoenix-sigs --features file --lib voice_boost -- --ignored`.

## Limits
- Someone already heard changes when their slider moves or they rejoin.
- Discord's own label still says 200%.
