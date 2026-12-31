// @description Finds someone's last message in this server or DM: user menu on desktop, or /lastactive @user anywhere (port of Equicord's LastActive)
// @version 1.1.0
// @author zerobun (PR #572)
// @permissions discord

async function guildOf(channelId) {
  const res = await phoenix.discord.get(`/channels/${channelId}`);
  return res.ok ? (res.json()?.guild_id ?? null) : null;
}

async function lastMessage(userId, channelId) {
  const guildId = await guildOf(channelId);
  const base = guildId ? `/guilds/${guildId}/messages/search` : `/channels/${channelId}/messages/search`;
  for (let tries = 0; tries < 3; tries++) {
    const res = await phoenix.discord.get(`${base}?author_id=${userId}&sort_by=timestamp&sort_order=desc&offset=0`);
    // 202 means Discord is still indexing the server.
    if (res.status === 202) {
      await phoenix.sleep(2000);
      continue;
    }
    const message = res.ok ? res.json()?.messages?.[0]?.[0] : undefined;
    return message ? { message, guildId } : null;
  }
  return null;
}

async function show(userId, channelId) {
  const hit = await lastMessage(userId, channelId);
  if (!hit) {
    phoenix.ui.toast("No messages found");
    return;
  }
  const { message: m, guildId } = hit;
  const path = `${guildId ?? "@me"}/${m.channel_id}/${m.id}`;
  const link = `https://discord.com/channels/${path}`;
  const pick = await phoenix.ui.showSheet({
    title: `Last message by ${m.author?.global_name || m.author?.username}`,
    text: `${new Date(m.timestamp).toLocaleString()}  in <#${m.channel_id}>\n\n${m.content || "(no text)"}\n\n${link}`,
    options: ["Jump to message", "Copy link"],
  });
  if (pick === 0) phoenix.ui.openUrl(`discord://-/channels/${path}`);
  if (pick === 1) {
    phoenix.ui.copy(link);
    phoenix.ui.toast("Link copied");
  }
}

try {
  phoenix.ui.addMenuAction?.({
    target: "user",
    label: "Last message here",
    onPress(ctx) {
      if (ctx.channelId) show(ctx.userId ?? ctx.id, ctx.channelId);
      else phoenix.ui.toast("Open a channel first, or use /lastactive @user");
    },
  });
} catch (err) {
  phoenix.log?.warn?.(`last-active: user menu unavailable (${err})`);
}

phoenix.commands.register({
  name: "lastactive",
  description: "Last message by @user (or yourself) in this server or DM",
  execute(args, ctx) {
    if (!ctx.channelId) return;
    const id = args.match(/\d{15,21}/)?.[0] ?? ctx.currentUserId;
    if (!id) {
      ctx.reply("Usage: /lastactive @user");
      return;
    }
    return show(id, ctx.channelId);
  },
});
