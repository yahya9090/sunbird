// @description Quick /ban command with configurable preset ban reasons
// @version 1.1.0
// @author Ritmada (Equicord BetterBanReasons port)
// @permissions discord

const settings = phoenix.settings.define({
  presets: {
    type: "text",
    title: "Preset reasons",
    description: "Separated by commas",
    default: "Spam,Scam / Phishing,Raid,NSFW,Harassment,Alt / Ban Evasion",
  },
  deleteDays: {
    type: "number",
    title: "Delete message history",
    description: "Seconds of messages to delete with the ban, at most 604800 (7 days)",
    min: 0,
    max: 604800,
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

// Picking a preset is the confirmation. Dismissing the sheet bans nobody.
async function pickReason(id) {
  const options = presetList();
  if (options.length === 0) {
    phoenix.ui.toast("No ban presets configured");
    return null;
  }
  const pick = await phoenix.ui.showSheet({
    title: "Ban with reason",
    text: `User ${id}\nPicking a reason bans them right away.`,
    options: options.map((label) => ({ label, danger: true })),
  });
  return options[pick] ?? null;
}

async function ban(guildId, id, reason) {
  const body = {};
  const secs = Math.max(0, Math.min(604800, Math.round(Number(settings.deleteDays) || 0)));
  if (secs > 0) body.delete_message_seconds = secs;
  const res = await phoenix.discord.put(`/guilds/${guildId}/bans/${id}`, body, {
    headers: { "X-Audit-Log-Reason": encodeURIComponent(reason) },
  });
  if (res.ok) phoenix.ui.toast(`Banned ${id}: ${reason}`);
  else if (res.status === 403) phoenix.ui.toast("Ban failed: you can't ban this user here");
  else phoenix.ui.toast(`Ban failed (${res.status})`);
}

phoenix.commands.register({
  name: "ban",
  description: "Ban a user with a preset or custom reason",
  options: [
    { name: "user", description: "Who to ban", type: "user", required: true },
    { name: "reason", description: "Leave out to pick a preset", type: "text", maxLength: 512 },
  ],
  async execute(_args, ctx) {
    const id = ctx.options?.user;
    if (!ctx.channelId || !id) return;
    const guildId = await guildOf(ctx.channelId);
    if (!guildId) {
      phoenix.ui.toast("Not in a server channel");
      return;
    }
    const reason = String(ctx.options.reason ?? "").trim() || (await pickReason(id));
    if (reason) await ban(guildId, id, reason);
  },
});

phoenix.ui.addMenuAction?.({
  target: "user",
  label: "Ban with reason…",
  danger: true,
  visible: (ctx) => Boolean(ctx.guildId ?? phoenix.here().guildId) && ctx.id !== ctx.currentUserId,
  async onPress(ctx) {
    const id = ctx.userId ?? ctx.id;
    const guildId = ctx.guildId ?? phoenix.here().guildId;
    const reason = await pickReason(id);
    if (reason) await ban(guildId, id, reason);
  },
});
