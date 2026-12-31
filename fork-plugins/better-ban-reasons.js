// @description Quick /ban command with configurable preset ban reasons
// @version 1.0.0
// @author Ritmada (Equicord BetterBanReasons port)
// @permissions discord

const settings = phoenix.settings.define({
  presets: {
    type: "text",
    label: "Preset reasons (comma-separated)",
    default: "Spam,Scam / Phishing,Raid,NSFW,Harassment,Alt / Ban Evasion",
  },
  deleteDays: {
    type: "number",
    label: "Default message delete window (seconds, max 604800)",
    default: 0,
  },
});

function presetList() {
  return String(settings.presets || "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

async function guildOf(channelId) {
  const res = await phoenix.discord.get(`/channels/${channelId}`);
  return res.ok ? (res.json()?.guild_id ?? null) : null;
}

phoenix.commands.register({
  name: "ban",
  description: "Ban @user with a preset or custom reason",
  async execute(args, ctx) {
    if (!ctx.channelId) return;
    const raw = (args || "").trim();
    const id = raw.match(/\d{15,21}/)?.[0];
    if (!id) {
      ctx.reply("Usage: /ban @user [reason]");
      return;
    }

    const guildId = await guildOf(ctx.channelId);
    if (!guildId) {
      phoenix.ui.toast("Not in a server channel");
      return;
    }

    let reason = raw.replace(/<@!?\d{15,21}>|\b\d{15,21}\b/, "").trim();
    if (!reason) {
      const options = presetList();
      if (options.length === 0) {
        ctx.reply("No ban presets configured");
        return;
      }
      const pick = await phoenix.ui.showSheet({
        title: `Select ban reason for ${id}`,
        text: "Choose a preset reason to ban this user:",
        options,
      });
      if (pick == null || pick < 0 || pick >= options.length) return;
      reason = options[pick];
    }

    const body = {};
    const secs = Math.max(0, Math.min(604800, Number(settings.deleteDays) || 0));
    if (secs > 0) body.delete_message_seconds = secs;

    const res = await phoenix.discord.put(`/guilds/${guildId}/bans/${id}`, body, {
      headers: { "X-Audit-Log-Reason": encodeURIComponent(reason) },
    });

    if (res.ok) {
      phoenix.ui.toast(`Banned ${id}: ${reason}`);
    } else {
      phoenix.ui.toast(`Ban failed (${res.status})`);
    }
  },
});
