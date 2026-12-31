// @description Look up a user's public GitHub repositories with /github <username>
// @version 1.0.0
// @author Ritmada (Equicord GitHubRepos port)
// @permissions http

phoenix.commands.register({
  name: "github",
  description: "Show public GitHub repos for a username",
  async execute(args, ctx) {
    const user = (args || "").trim().replace(/^@/, "");
    if (!user || !/^[A-Za-z0-9-]+$/.test(user)) {
      ctx.reply("Usage: /github <username>");
      return;
    }

    let res;
    try {
      res = await phoenix.fetch(
        `https://api.github.com/users/${encodeURIComponent(user)}/repos?sort=updated&per_page=10`,
        { headers: { Accept: "application/vnd.github+json", "User-Agent": "sunbird-github-repos" } }
      );
    } catch (err) {
      phoenix.ui.toast(`GitHub lookup failed: ${err}`);
      return;
    }

    if (!res.ok) {
      phoenix.ui.toast(`GitHub returned ${res.status} for ${user}`);
      return;
    }

    const repos = res.json();
    if (!Array.isArray(repos) || repos.length === 0) {
      phoenix.ui.toast(`No public repos found for ${user}`);
      return;
    }

    const lines = repos.map((r) => {
      const lang = r.language ? ` [${r.language}]` : "";
      const stars = r.stargazers_count ? ` ★${r.stargazers_count}` : "";
      const desc = r.description ? ` — ${r.description}` : "";
      return `• ${r.name}${lang}${stars}${desc}`;
    });

    const pick = await phoenix.ui.showSheet({
      title: `GitHub: ${user} (${repos.length} recent)`,
      text: lines.join("\n"),
      options: ["Open profile", "Copy profile URL"],
    });
    const url = `https://github.com/${user}`;
    if (pick === 0) phoenix.ui.openUrl?.(url);
    if (pick === 1) {
      phoenix.ui.copy(url);
      phoenix.ui.toast("Profile URL copied");
    }
  },
});
