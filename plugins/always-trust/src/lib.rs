//! Opens links and downloads files without asking first, like Vencord's
//! AlwaysTrust.

#[derive(sunbird_sdk::Settings)]
#[expect(dead_code, reason = "the host reads these switches itself")]
struct Options {
   #[setting(
      key = "links",
      title = "Links",
      description = "Open links to other sites and applications without the \"Leaving Discord\" question",
      default = true,
      tweak = TrustLinks
   )]
   links: bool,
   #[setting(
      key = "files",
      title = "Files",
      description = "Download files that can run code without the \"Potential Dangerous Download\" question",
      default = true,
      tweak = TrustFiles
   )]
   files: bool,
}

struct AlwaysTrust;

#[sunbird_sdk::plugin(
   platform: ["windows-x86_64", "linux-x86_64"],
   settings: Options,
   grants: [],
   description: "Opens links and downloads files without asking whether you trust them",
   version: "1.0.0",
   author: "zt64 (Vencord AlwaysTrust port)",
   enabled: false,
   min_sunbird: "2026.12.31.1755",
)]
impl Plugin for AlwaysTrust {}
