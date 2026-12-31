# Fork handoff

For an agent continuing this fork. `AGENTS.md` at the root is upstream's and holds the code rules;
this file holds what is only true here. Target: Discord Phoenix 2.0.102204, Linux x86-64.

## Layout
- Branch `patched` = upstream `main` + the stack in `patches/`. Keep commits rebasable: new files over
  edits, one feature per commit. After committing, export with
  `git format-patch -1 --start-number <n> -o patches`. Export only changes to upstream's files:
  `sync-upstream.yml` applies the stack to a clean upstream and copies `patches/`, `fork-plugins/` and
  the two fork workflows over itself.
- `fork-plugins/*.js`: JS plugins. `fork-plugins/plugins-repo/`: patches against sunbird-tools/plugins.
- `crates/runtime-desktop/src/ii_discord_voice.rs`: the Quickshell/II voice bridge, speaking the Vencord
  companion's protocol. `voice_settings.rs` beside it calls Discord's own functions.
- `.github/workflows/release-fork.yml` builds each push to `patched` and publishes the loader and
  `version.json` as the latest release, which the in-app updater reads (`FORK_RELEASES`).
  It lists the loader alone; the updater reads plugins and launchers from upstream's own manifest.
- Only a loader release may be marked latest, or the updater finds no `version.json`.

## Working on it
- Locators: `cargo build --profile dev-fast -p sigscan` (under a minute), then
  `target/dev-fast/sigscan <discord-phoenix> check --only "voice settings"`. Release builds take minutes,
  so batch changes and build release once.
- Discord calls most functions through pointer slots: run `refs` on the function, then on the
  `0x1b…` slot it prints, to find callers.
- `phoenix.gateway` hook points are camelCase (`messageCreate`), settings need `title` (not `label`).
- `POST /plugins/<name>/reload` runs the source already in memory. `PUT /plugins/<name>` installs a new
  file. Both are on the debug shell (127.0.0.1:4242, token in the data folder).
- Element rules do change geometry. Type names work as ancestors: `leyline::hosted::Switch`,
  `leyline::hosted::slider::Slider`, `SwitchIndicator > div`.
- `crates/plugin-harness` runs every plugin without Discord: pack them (`plugin-pack <plugin dir>... --out <dir>`,
  with fakenitro, message-logger and role-color-everywhere from the other repo), set `SUNBIRD_PLUGINS` to that
  folder, `SUNBIRD_STAND_IN` to a release `libstand_in.so` and `SUNBIRD_EVENTS` to a folder holding
  `linux.events` (`sigscan <discord-phoenix> events`), then `cargo test -p plugin-harness --test plugins`.
- The installed launcher updates from assets.sunbird.tools, not from this fork: keep `auto_update=false`
  in `launcher.conf`, or it replaces the fork's loader with upstream's.

## Colors no token reaches
- Views pass hard-coded colors through `theme.color(0xRRGGBBAA)`. `fixed_colors.rs` hooks it and maps the
  brand and status ones to tokens; add a color to `token()` there. Other fixed colors stay Discord's.
- `call_button_colors.rs` hooks the function that colors a call's round buttons. Rest takes
  `control-overlay-secondary-*`, on `control-overlay-primary-*`, muted `*-voice-muted` with
  `control-critical-secondary-background-hover`, and leave `control-critical-primary-*`.
- Code sits 0x1000 past its file offset in the Linux binary; `.rodata` does not.
- The user runs the `ii-midnight` theme only. Its design follows P3DROVFX/ii-p3drovfx (`Appearance.qml`):
  tonal container pairs, no outlines, hover mixes 10% of the on-color in.

## Voice bridge
| Field | Source |
|---|---|
| members, mute, deaf | gateway events |
| `inputMode` | bit 40 of the packed mode, `input_mode` / `set_input_mode` |
| `volume`, `localMute` | the audio settings' `BTreeMap<u64, f64>` and `BTreeSet<u64>` |
| `speaking` | hook on the function that emits RPC `SPEAKING_START` / `SPEAKING_STOP` |

`userVoice` and `inputMode` are advertised only when the locators hit. Never advertise a feature that
only stores state: Quickshell shows its controls.

## mention-avatars on Linux
1. Apply `plugins-repo/0001-mention-avatars-linux.patch` to sunbird-tools/plugins, checked out beside
   this repo, and build `mention-avatars/native` with `cargo +1.98.1 build --release` and
   `RUSTFLAGS=--remap-path-prefix=$HOME=~`, so the library names no home folder.
2. Upload it under a new file name. Users consent to a library by its hash, so a changed one asks again.
   That prompt is the user's to answer; never write `native.json`.
3. Pack with `MENTION_AVATARS_NATIVE_LINUX_X86_64_URL` and `_SHA256` set:
   `target/release/plugin-pack ../sunbird-plugins/mention-avatars --out <plugins folder>`
   (needs `wasm-opt`).

## Open
- Material 3 Expressive switches and sliders: colors are done, geometry is not.
- An element picker easier than DevTools' Elements tab.
- FileUpload (#995), LimitlessScreenshare,
  ExpressionManager. MusicRichPresence is skipped on purpose.
- Memory: of 970 MB resident, 440 MB was Discord's executable, which the locators page in (`trim.rs`
  hands it back), 290 MB is private and 30 MB the mapped cache. The private part is not broken down yet.
