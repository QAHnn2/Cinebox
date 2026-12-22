import { decode } from "blurhash";

/*
 * BlurHash → data URL。结果按哈希缓存，同一张图只解码一次。
 * 32×32 像素的解码耗时约 0.1ms，由浏览器负责放大并平滑。
 */

const cache = new Map<string, string>();
const MAX_ENTRIES = 2000;
let canvas: HTMLCanvasElement | null = null;

export function blurhashToDataUrl(hash: string, width = 32, height = 32): string | undefined {
  const key = `${hash}|${width}x${height}`;
  const hit = cache.get(key);
  if (hit) return hit;
  try {
    const pixels = decode(hash, width, height);
    canvas ??= document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) return undefined;
    const img = ctx.createImageData(width, height);
    img.data.set(pixels);
    ctx.putImageData(img, 0, 0);
    const url = canvas.toDataURL();
    if (cache.size >= MAX_ENTRIES) {
      const first = cache.keys().next().value;
      if (first) cache.delete(first);
    }
    cache.set(key, url);
    return url;
  } catch {
    return undefined;
  }
}
