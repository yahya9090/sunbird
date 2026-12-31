// @description Upgrades media.discordapp.net image links to full-quality cdn.discordapp.com originals
// @version 1.0.1
// @author Ritmada (Equicord FixImagesQuality port)
// @permissions gateway

const settings = phoenix.settings.define({
  stripResize: {
    type: "switch",
    title: "Strip resize parameters",
    description: "Drops width, height, quality and format from image links",
    default: true,
  },
});

function upgradeUrl(url) {
  if (typeof url !== "string" || !url.includes("media.discordapp.net/")) return url;
  let next = url.replace("https://media.discordapp.net/", "https://cdn.discordapp.com/");
  if (settings.stripResize) {
    const q = next.indexOf("?");
    if (q !== -1) {
      const base = next.slice(0, q);
      const kept = next
        .slice(q + 1)
        .split("&")
        .filter((p) => {
          const k = p.split("=")[0].toLowerCase();
          return k !== "width" && k !== "height" && k !== "quality" && k !== "format";
        });
      next = kept.length ? `${base}?${kept.join("&")}` : base;
    }
  }
  return next;
}

function patchMessage(msg) {
  if (!msg) return;
  if (Array.isArray(msg.attachments)) {
    for (const att of msg.attachments) {
      if (att?.proxy_url) att.proxy_url = upgradeUrl(att.proxy_url);
      if (att?.url) att.url = upgradeUrl(att.url);
    }
  }
  if (Array.isArray(msg.embeds)) {
    for (const emb of msg.embeds) {
      if (emb?.image?.proxy_url) emb.image.proxy_url = upgradeUrl(emb.image.proxy_url);
      if (emb?.thumbnail?.proxy_url) emb.thumbnail.proxy_url = upgradeUrl(emb.thumbnail.proxy_url);
    }
  }
}

phoenix.hook(phoenix.gateway.messageCreate, {
  before(payload) {
    patchMessage(payload);
  },
});

phoenix.hook(phoenix.gateway.messageUpdate, {
  before(payload) {
    patchMessage(payload);
  },
});
