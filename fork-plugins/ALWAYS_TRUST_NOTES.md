# AlwaysTrust on Linux (`discord-phoenix` 2.0.102204)

`plugins/always-trust` takes two tweaks, which `crates/runtime-desktop/src/always_trust.rs` carries out:
- `trust-links`: the two lookups in Discord's list of trusted sites and protocols answer yes, so
  "Leaving Discord" is not asked. Sites Discord knows to be harmful are another list and stay blocked.
- `trust-files`: the test for a name that can run code (`runs_code`, `0x1912c44b`) answers no, so
  "Potential Dangerous Download" is not asked.

Off unless the plugin is on. Locators: `crates/sigs/src/locate/always_trust.rs`, checked by
`sigscan <discord-phoenix> check --only "always trust"`.
