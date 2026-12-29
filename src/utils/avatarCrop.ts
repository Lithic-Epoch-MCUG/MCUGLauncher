const AVATAR_SIZE = 256;
const MAX_AVATAR_BYTES = 512 * 1024;

function dataUrlByteLength(dataUrl: string): number {
  const comma = dataUrl.indexOf(",");
  if (comma < 0) return dataUrl.length;
  const base64 = dataUrl.slice(comma + 1);
  const padding = base64.endsWith("==") ? 2 : base64.endsWith("=") ? 1 : 0;
  return Math.floor((base64.length * 3) / 4) - padding;
}

/** 将所选图片居中裁切为 256×256 并压缩至 <= 512 KB 的 WebP（或 JPEG 兜底）Data URL。 */
export async function cropAndCompressAvatar(file: File): Promise<string> {
  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error("无法解码所选图片文件。"));
      el.src = objectUrl;
    });

    const side = Math.min(img.naturalWidth || img.width, img.naturalHeight || img.height);
    if (side <= 0) {
      throw new Error("图片尺寸无效。");
    }
    const sx = Math.floor(((img.naturalWidth || img.width) - side) / 2);
    const sy = Math.floor(((img.naturalHeight || img.height) - side) / 2);

    const canvas = document.createElement("canvas");
    canvas.width = AVATAR_SIZE;
    canvas.height = AVATAR_SIZE;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      throw new Error("当前环境不支持画布裁切。");
    }
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, sx, sy, side, side, 0, 0, AVATAR_SIZE, AVATAR_SIZE);

    const mimeCandidates = ["image/webp", "image/jpeg"];
    const qualities = [0.88, 0.78, 0.66, 0.52];
    for (const mime of mimeCandidates) {
      for (const quality of qualities) {
        const out = canvas.toDataURL(mime, quality);
        if (!out.startsWith(`data:${mime}`)) break;
        if (dataUrlByteLength(out) <= MAX_AVATAR_BYTES) {
          return out;
        }
      }
    }
    const fallback = canvas.toDataURL("image/jpeg", 0.45);
    if (dataUrlByteLength(fallback) > MAX_AVATAR_BYTES) {
      throw new Error("图片体积过大，请换一张较小的图片。");
    }
    return fallback;
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}
