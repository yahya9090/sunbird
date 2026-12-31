// @description Fixes broken/weird image file extensions (.jfif, .jpeg_large, .png_large, etc.) on outgoing uploads
// @version 1.0.1
// @author Ritmada (Equicord FixFileExtensions port)
// @permissions discord

const MAP = {
  jfif: "jpg",
  jpe: "jpg",
  pjpeg: "jpg",
  pjp: "jpg",
  jpg_large: "jpg",
  jpeg_large: "jpg",
  jpg_orig: "jpg",
  jpeg_orig: "jpg",
  png_large: "png",
  png_orig: "png",
  webp_large: "webp",
  gif_large: "gif",
};

function fixName(name) {
  if (typeof name !== "string") return name;
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return name;
  const base = name.slice(0, dot);
  const ext = name.slice(dot + 1).toLowerCase();
  return MAP[ext] ? `${base}.${MAP[ext]}` : name;
}

const off = phoenix.discord.onRequest(
  { method: "POST", pathPrefix: "/channels/", pathSuffix: "/attachments" },
  (req) => {
    if (!req.body) return;
    try {
      const data = JSON.parse(req.body);
      if (!Array.isArray(data?.files)) return;
      let changed = false;
      for (const file of data.files) {
        const next = fixName(file?.filename);
        if (next !== file?.filename) {
          file.filename = next;
          changed = true;
        }
      }
      if (changed) return { body: JSON.stringify(data) };
    } catch {}
  }
);

phoenix.onUnload(() => off());
