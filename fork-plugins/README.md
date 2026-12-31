# Fork Plugins (`yahya9090/sunbird`)

Isolated directory of JS plugins kept alongside the patch stack (`patches/*.patch`).
Preserved automatically by `.github/workflows/sync-upstream.yml` whenever `upstream/main` updates.

## Pure-JS plugins (`fork-plugins/*.js`)
Copy any file into `~/.local/share/discord-phoenix/sunbird/plugins/` or install via **Settings → Sunbird → Plugins → + File / + URL**:
- `better-ban-reasons.js` — `/ban` and a "Ban with reason…" user menu row, with preset reasons + `X-Audit-Log-Reason`
- `fix-file-extensions.js` — rewrites `.jfif`/`.jpe`/`*_large` on `POST /channels/*/attachments`
- `fix-images-quality.js` — upgrades `media.discordapp.net` → `cdn.discordapp.com`
- `force-owner-crown.js` — the owner crown in servers where Discord hides it; needs no native hook
- `github-repos.js` — `/github <username>` repo lookup
- `jump-to.js` — `/jumpto first | last | <messageId|link>`, jumps in the running client
- `last-active.js` — ported from PR `#572` (closed/abandoned batch)

## Runtime patch stack (`patches/*.patch`)
- `0001-plugins-add-always-animate.patch` — PR `#1145`
- `0002-plugins-add-fix-spotify-embeds.patch` — PR `#1146`
- `0003-plugins-add-oneko.patch` — PR `#1073`
- `0004-plugins-add-suppress-mass-mentions.patch` — PR `#875`
- `0005-plugins-add-ignore-activities.patch` — PR `#1040`
- `0006-update-point-in-app-updater-loader-version.json-at-f.patch` — fork in-app updater
- `0007-runtime-desktop-add-isolated-iiDiscordVoice-Unix-soc.patch` — Linux Unix-socket bridge for Quickshell/II (`$XDG_RUNTIME_DIR/ii-discord-voice-vencord.sock`)
- `0008` to `0013` — AlwaysTrust, read-all icon, the live iiDiscordVoice bridge, slider locator
- `0014` — real push to talk, per-user volume and speaking in the bridge
- `0015` — pages of Discord's executable are handed back to the system a minute after start
- `0016` — the updater takes the loader from the fork and everything else from upstream
- `0017` — colors Discord hard-codes (mention hover, call buttons) follow the theme
- `0018` — always-animate also in an unfocused window, and on avatar decorations
- `0019` — server list buttons (read-all) draw their icon
- `0020` — the always-trust and volume-booster plugins (200% on the slider plays up to 10x) and their tweaks
- `0021` — calls (buttons, speaking outline) and sliders follow the theme; the trim also covers the audio library, Sunbird and the heaps
- `0022` — `--slider-track-size` and `::thumb` for sliders, muted call buttons in the active colors, bounded heaps and a trim while idle
- `0023` — call buttons filled at rest; white stays white where one call draws brand and white
- `0024` — call tiles follow a palette change instead of keeping the old colors
- `0025` — every slider takes the thick track and upright handle; `::box` corners stay within the box

## Patches for sunbird-tools/plugins (`fork-plugins/plugins-repo/*.patch`)
- `0001-mention-avatars-linux.patch` — Linux x86_64 port. Its native library is an asset of the
  `mention-avatars-linux-v0.1.1` release; `agents.md` says how to build and pack it

- `0002-fakenitro-stickers.patch` — stickers sent as links or as Vencord's attachments show as stickers,
  animated ones move, and edits keep them

## Not yet ported (require native Linux hooks / binary locators or rebase)
- `FileUpload` (PR `#995`, 59-file stale PR needing rebase)
- `CustomRPC` (`custom-rpc.py` stands in); `MusicRichPresence` (PR `#780`) is skipped on purpose
- `LimitlessScreenshare` (partially covered by `stream-codec-selector`)
- `ExpressionManager`, `LoadingQuotes`, `LoginWithQR` (native Discord UI surfaces)
- `DisableDeepLinks`, `EquibopStreamFixes` (Electron/Equibop-only, N/A on `discord-phoenix`)
- `FixYoutubeEmbeds` (covered by `better-youtube-embeds`)
