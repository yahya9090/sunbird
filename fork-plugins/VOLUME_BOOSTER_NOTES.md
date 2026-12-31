# VolumeBooster / `userVoice` Linux x86_64 Seam Notes (`discord-phoenix` 2.0.102204)

Verified via `sigscan` on `~/.local/opt/discord-phoenix/bin/discord-phoenix`:

- `user_volume::slider_for`: string @ `0x1df3c33`, loaded in `0xf1470be` (vtable `0x1adca148`, caller `0xeceb1a3` <- `0xee2d01e`)
- `stream_volume::send_pending`: string @ `0x1df457e`, loaded in `0xf1483f6` (vtable `0x1adca4c8`, caller `0xecec48b` <- `0xf02872e`)
- `User Volume` / `Stream Volume` menu builders:
  - `0xf017e14` (1,178B, caller `0xee4f896`) — sets default `100.0f` (`0x42C80000`) at `0xf017f60`
  - `0x140c48ef` (548B, callers `0xc5971f7`, `0xee4f867`)
  - `0x12116715` (4,304B, 5 callers)
- `get_user_volume`: `0x17abd4a0` (102B) -> `0x1a103660` -> `0x1a4b21e4` (57B, reads `rdi + 0x67f8 + 0x40` HashMap)
- `get_stream_volume`: `0x17abca60` (102B) -> `0x1a1013d0` -> `0x1a4b214f` (57B, reads `rdi + 0x67f8 + 0x28` HashMap)
- `set_user_volume` / `set_input_mode`: string @ `0x4c8134e`, refs in `0x1372e111`, `0x1373cc5e`, `0x13b5afca`, `0x13b6efb7`
- `local_volumes`: string @ `0x4c48a41`, pref helper `0x1788dfc0` -> `0x178a6020`

## Done

Per-user volume and local mute (0-200%, what Discord itself stores) no longer need the slider or its
converters. `crates/sigs/src/locate/voice_settings.rs` finds the function Discord's RPC server calls
for `SET_USER_VOICE_SETTINGS`, and `crates/runtime-desktop/src/voice_settings.rs` calls it on Discord's
runtime. The iiDiscordVoice bridge uses it.

## Left for VolumeBooster (above 200%)

1. Find the clamp between the saved volume and the engine's `set_user_volume`, and the menu slider's
   maximum (`0xf017e14` builds the row). PR `#762` has the Windows equivalents.
2. `voice_settings::set_user` clamps to 200 on purpose; raise it with the slider, not before.
