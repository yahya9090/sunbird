# AlwaysTrust binary seam notes (`discord-phoenix` 2026-12-11 / build 693288)

Verified via `sigscan` on Linux x86_64 `/home/danc/.local/opt/discord-phoenix/bin/discord-phoenix`:

## Dialog / alert strings
- `MASKED_LINK_ALERT_V2_HEADER`: string at `0x492ca83`, single load at `0x121a165c` (`fn 0x121a0773` + `0xee9`, 12306 bytes — overlay/modal dispatcher, 1 caller `0x11e98df9`).
- `Leaving Discord`: string at `0x492ca9e`, loaded at `0x121a162f` (`fn 0x121a0773` + `0xebc`).
- `masked-link-confirm`: string at `0x492e955`, loaded in `fn 0x11f0cfb3` (5175 bytes, 1 caller `0x11f7422c`).
- `masked-link-trust`: string at `0x492b411`, loaded in `fn 0x11d0295b` (304 bytes, 1 caller `0x11f0cfb3`).
- `MASKED_LINK_ALERT_V2_TRUST_WEBSITE`: string at `0x492e9f2`, loaded in `fn 0x11f0cfb3` + `0xb72` and `fn 0x13335f76` + `0x796`.

## Store & serialization
- `MaskedLinkStore`: string at `0x492de90`, loaded in `0x11f40feb` (deserializer), `0x11f417e0` (`electron_sync/codecs/desktop.rs:965`), and `0x1212da0b`.
- `trustedDomains`: string at `0x492b20c`, loaded in `0x11f40feb`, `0x11f417e0`, `0x15cc46ef` (`serde::Serialize` impl, 176 bytes), and `0x17f95910`.
- `trustedProtocols`: string at `0x1606d50`, loaded in the same 4 functions plus `0x17f96060`.

## `discord-desktop-chat/src/chat/links.rs`
- `0xf93aa43` (198 bytes, 2 callers: `0xf71c620`, `0xf7ac51f`, line 142) — wrapper calling `0x14eb2d46` and opening URL via `0xf46a4ab` when discriminant `!= 0xFF`.
- `0xf93ad68` (570 bytes, 3 callers: `0xf71cc8d`, `0xf79ba85`, `0xf7b60d4`, line 175) — spawns async link open via `0xf5a2c48` + `0x150e0c10` (`cx.spawn`).
- `0xf7b0bca` (516 bytes, 1 caller: `0xf81515e`, line 215) — spawns async link open via `0xf5a2b3b` + `0x150e0c10` (`cx.spawn`).

## Built-in behavior
`discord-phoenix` persists per-domain/protocol trust inside `MaskedLinkStore` (`trustedDomains` / `trustedProtocols`) via the "Trust **{domain}** links from now on" checkbox in the dialog.
A global `AlwaysTrust` patch should hook the `MaskedLinkStore` lookup function itself (or write `"trustedDomains"` wildcard handling in the store codec) rather than patching the 12 KB overlay dispatcher or async spawn wrappers.
