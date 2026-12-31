# Fork Plugins (`yahya9090/sunbird`)

Isolated directory of JS plugins kept alongside the patch stack (`patches/*.patch`).
Preserved automatically by `.github/workflows/sync-upstream.yml` whenever `upstream/main` updates.

## Pure-JS plugins (`fork-plugins/*.js`)
Copy any file into `~/.local/share/discord-phoenix/sunbird/plugins/` or install via **Settings → Sunbird → Plugins → + File / + URL**:
- `better-ban-reasons.js` — `/ban @user [reason]` with preset sheet + `X-Audit-Log-Reason`
- `fix-file-extensions.js` — rewrites `.jfif`/`.jpe`/`*_large` on `POST /channels/*/attachments`
- `fix-images-quality.js` — upgrades `media.discordapp.net` → `cdn.discordapp.com`
- `github-repos.js` — `/github <username>` repo lookup
- `jump-to.js` — `/jumpto first | last | <messageId|link>`
- `last-active.js` — ported from PR `#572` (closed/abandoned batch)

## Runtime patch stack (`patches/*.patch`)
- `0001-plugins-add-always-animate.patch` — PR `#1145`
- `0002-plugins-add-fix-spotify-embeds.patch` — PR `#1146`
- `0003-plugins-add-oneko.patch` — PR `#1073`
- `0004-plugins-add-suppress-mass-mentions.patch` — PR `#875`
- `0005-plugins-add-ignore-activities.patch` — PR `#1040`
- `0006-update-point-in-app-updater-loader-version.json-at-f.patch` — fork in-app updater
- `0007-runtime-desktop-add-isolated-iiDiscordVoice-Unix-soc.patch` — Linux Unix-socket bridge for Quickshell/II (`$XDG_RUNTIME_DIR/ii-discord-voice-vencord.sock`)

## Not yet ported (require native Linux hooks / binary locators or rebase)
- `mention-avatars` (native `.dll`/`.dylib` only; needs Linux x86_64 `.so`)
- `VolumeBooster` (PR `#762`, Windows-only)
- `ForceOwnerCrown` (PR `#940`, Windows x64 locator)
- `FileUpload` (PR `#995`, 59-file stale PR needing rebase)
- `MusicRichPresence` (PR `#780`, stale `set-activity` WIT + `activity.rs`) & `CustomRPC`
- `AlwaysTrust` (requires binary locator for Discord's native link-warning modal)
- `LimitlessScreenshare` (partially covered by `stream-codec-selector`)
- `ExpressionManager`, `LoadingQuotes`, `LoginWithQR` (native Discord UI surfaces)
- `DisableDeepLinks`, `EquibopStreamFixes` (Electron/Equibop-only, N/A on `discord-phoenix`)
- `FixYoutubeEmbeds` (covered by `better-youtube-embeds`)
