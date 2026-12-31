// @description Jump to the first message, latest message, or a specific message ID/link in the current channel
// @version 1.1.0
// @author Ritmada (Equicord JumpTo port)
// @permissions discord

async function guildOf(channelId) {
  const res = await phoenix.discord.get(`/channels/${channelId}`);
  return res.ok ? (res.json()?.guild_id ?? "@me") : "@me";
}

function openMessage(guildId, channelId, messageId) {
  const path = `${guildId}/${channelId}/${messageId}`;
  try {
    // Discord's own handler brings the message up in the running client.
    phoenix.ui.openUrl(`discord://-/channels/${path}`);
  } catch (err) {
    phoenix.log.warn(`jump-to: ${err}`);
    phoenix.ui.copy(`https://discord.com/channels/${path}`);
    phoenix.ui.toast("Couldn't jump there, link copied");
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

    const linkMatch = raw.match(/discord(?:app)?\.com\/channels\/(@me|\d+)\/(\d+)\/(\d+)/);
    if (linkMatch) {
      openMessage(linkMatch[1], linkMatch[2], linkMatch[3]);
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
      openMessage(guildId, ctx.channelId, msg.id);
      return;
    }

    if (raw.toLowerCase() === "last") {
      const res = await phoenix.discord.get(`/channels/${ctx.channelId}/messages?limit=1`);
      const msg = res.ok ? res.json()?.[0] : null;
      if (!msg?.id) {
        phoenix.ui.toast("Could not find latest message");
        return;
      }
      openMessage(guildId, ctx.channelId, msg.id);
      return;
    }

    const id = raw.match(/\d{15,21}/)?.[0];
    if (!id) {
      ctx.reply("Usage: /jumpto first | last | <messageId or link>");
      return;
    }
    openMessage(guildId, ctx.channelId, id);
  },
});
