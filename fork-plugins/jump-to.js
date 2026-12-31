// @description Jump to the first message, latest message, or a specific message ID/link in the current channel
// @version 1.0.0
// @author Ritmada (Equicord JumpTo port)
// @permissions discord

async function guildOf(channelId) {
  const res = await phoenix.discord.get(`/channels/${channelId}`);
  return res.ok ? (res.json()?.guild_id ?? "@me") : "@me";
}

async function openMessage(guildId, channelId, messageId) {
  const link = `https://discord.com/channels/${guildId}/${channelId}/${messageId}`;
  const pick = await phoenix.ui.showSheet({
    title: "Jump to message",
    text: link,
    options: ["Open link", "Copy link"],
  });
  if (pick === 0) phoenix.ui.openUrl?.(link);
  if (pick === 1) {
    phoenix.ui.copy(link);
    phoenix.ui.toast("Link copied");
  }
}

phoenix.commands.register({
  name: "jumpto",
  description: "Jump to first, last, or a message ID/link in this channel",
  async execute(args, ctx) {
    if (!ctx.channelId) return;
    const raw = (args || "").trim();
    if (!raw) {
      ctx.reply("Usage: /jumpto first | last | <messageId or link>");
      return;
    }

    const linkMatch = raw.match(/discord\.com\/channels\/(@me|\d+)\/(\d+)\/(\d+)/);
    if (linkMatch) {
      await openMessage(linkMatch[1], linkMatch[2], linkMatch[3]);
      return;
    }

    const guildId = await guildOf(ctx.channelId);

    if (raw.toLowerCase() === "first") {
      const res = await phoenix.discord.get(`/channels/${ctx.channelId}/messages?after=0&limit=1`);
      const msg = res.ok ? res.json()?.[0] : null;
      if (!msg?.id) {
        phoenix.ui.toast("Could not find first message");
        return;
      }
      await openMessage(guildId, ctx.channelId, msg.id);
      return;
    }

    if (raw.toLowerCase() === "last") {
      const res = await phoenix.discord.get(`/channels/${ctx.channelId}/messages?limit=1`);
      const msg = res.ok ? res.json()?.[0] : null;
      if (!msg?.id) {
        phoenix.ui.toast("Could not find latest message");
        return;
      }
      await openMessage(guildId, ctx.channelId, msg.id);
      return;
    }

    const id = raw.match(/\d{15,21}/)?.[0];
    if (!id) {
      ctx.reply("Usage: /jumpto first | last | <messageId or link>");
      return;
    }
    await openMessage(guildId, ctx.channelId, id);
  },
});
