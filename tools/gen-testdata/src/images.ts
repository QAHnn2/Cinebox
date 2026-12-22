import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import sharp from "sharp";
import { ensureDir } from "./util";

/*
 * 图片下载与处理。
 * - 公有领域海报 / 人物照片：Wikimedia Commons，逐张校验授权，记录署名
 * - 背景图 / 剧照：Lorem Picsum（图片来自 Unsplash，Unsplash License）
 * 所有下载缓存在 testdata/_cache，重复运行不重复下载。
 */

const UA = "Cinebox-testdata/0.1 (local test data generator)";

export interface Attribution {
  file: string;
  usedFor: string;
  source: string;
  author?: string;
  license: string;
}

export const attributions: Attribution[] = [];

let cacheDir = "";
let offline = false;

export function initImages(dir: string, opts: { offline: boolean }) {
  cacheDir = dir;
  offline = opts.offline;
  ensureDir(cacheDir);
}

async function fetchWithRetry(url: string, tries = 3): Promise<Response> {
  let last: unknown;
  for (let i = 0; i < tries; i++) {
    try {
      const res = await fetch(url, { headers: { "User-Agent": UA }, signal: AbortSignal.timeout(30_000) });
      if (res.status === 429 || res.status >= 500) throw new Error(`HTTP ${res.status}`);
      return res;
    } catch (e) {
      last = e;
      await new Promise((r) => setTimeout(r, 1500 * 2 ** i));
    }
  }
  throw last;
}

// Wikimedia 对并发请求限流：所有 wikimedia.org / wikipedia.org 请求串行执行，间隔 250ms
let wmQueue: Promise<unknown> = Promise.resolve();
function throttled<T>(url: string, fn: () => Promise<T>): Promise<T> {
  if (!/wiki(media|pedia)\.org/.test(url)) return fn();
  const run = wmQueue.then(fn);
  wmQueue = run.catch(() => {}).then(() => new Promise((r) => setTimeout(r, 250)));
  return run;
}

export const failures: string[] = [];

/** 下载并缓存。validate 不通过的响应（如限流时返回的错误页）不写入缓存。 */
async function fetchCached(
  url: string,
  key: string,
  validate?: (buf: Buffer) => boolean,
): Promise<Buffer | undefined> {
  const p = join(cacheDir, key);
  if (existsSync(p)) {
    const cached = readFileSync(p);
    if (!validate || validate(cached)) return cached;
  }
  if (offline) return undefined;
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      const res = await throttled(url, () => fetchWithRetry(url, 5));
      if (!res.ok) {
        failures.push(`${res.status} ${url}`);
        return undefined;
      }
      const buf = Buffer.from(await res.arrayBuffer());
      if (validate && !validate(buf)) {
        await new Promise((r) => setTimeout(r, 5000 * (attempt + 1)));
        continue;
      }
      writeFileSync(p, buf);
      return buf;
    } catch (e) {
      failures.push(`${(e as Error).message} ${url}`);
      return undefined;
    }
  }
  failures.push(`响应无效 ${url}`);
  return undefined;
}

const isJson = (buf: Buffer) => {
  try {
    const j = JSON.parse(buf.toString("utf8"));
    return typeof j === "object" && j !== null && !("error" in j);
  } catch {
    return false;
  }
};

async function fetchJsonCached<T>(url: string, key: string): Promise<T | undefined> {
  const buf = await fetchCached(url, `${key}.json`, isJson);
  return buf ? (JSON.parse(buf.toString("utf8")) as T) : undefined;
}

const hashKey = (s: string) => {
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) >>> 0;
  return h.toString(36);
};

// ───────────────────────── Wikimedia ─────────────────────────

interface PageImageResp {
  query?: { pages?: Record<string, { pageimage?: string; missing?: string }> };
}
interface ImageInfoResp {
  query?: {
    pages?: Record<
      string,
      {
        imagerepository?: string;
        imageinfo?: {
          width?: number;
          height?: number;
          thumburl?: string;
          url?: string;
          descriptionurl?: string;
          extmetadata?: Record<string, { value?: string }>;
        }[];
      }
    >;
  };
}

const stripHtml = (s?: string) =>
  s
    ?.replace(/<[^>]+>/g, "")
    .replace(/\s+/g, " ")
    .trim();

/**
 * 取英文维基百科条目的主图，且仅当它存放在 Commons 并标注为公有领域 / CC0 时才使用。
 * 维基百科本地上传的海报多为"合理使用"，这里会被排除。
 */
export async function wikimediaImage(
  wikiTitle: string,
  width: number,
  usedFor: string,
  /** 条目主图不可用时，用这个关键词在 Commons 上搜索 */
  searchFallback?: string,
): Promise<Buffer | undefined> {
  const pi = await fetchJsonCached<PageImageResp>(
    `https://en.wikipedia.org/w/api.php?action=query&format=json&redirects=1&prop=pageimages&piprop=name&titles=${encodeURIComponent(wikiTitle)}`,
    `wp-${hashKey(wikiTitle)}`,
  );
  const page = Object.values(pi?.query?.pages ?? {})[0];
  const fileName = page?.pageimage;
  if (fileName) {
    // 先查 Commons；不在 Commons 上时查英文维基百科本地文件（同样只接受自由授权）
    for (const host of ["commons.wikimedia.org", "en.wikipedia.org"]) {
      const buf = await imageFromFile(host, fileName, width, usedFor);
      if (buf) return buf;
    }
  }
  if (searchFallback) return commonsSearch(searchFallback, width, usedFor);
  return undefined;
}

/** Commons 文件搜索：取第一张授权自由的竖版图片 */
async function commonsSearch(query: string, width: number, usedFor: string): Promise<Buffer | undefined> {
  const res = await fetchJsonCached<{ query?: { search?: { title: string }[] } }>(
    `https://commons.wikimedia.org/w/api.php?action=query&format=json&list=search&srnamespace=6&srlimit=8&srsearch=${encodeURIComponent(query)}`,
    `cs-${hashKey(query)}`,
  );
  for (const hit of res?.query?.search ?? []) {
    if (!/\.(jpe?g|png)$/i.test(hit.title)) continue;
    const buf = await imageFromFile(
      "commons.wikimedia.org",
      hit.title.replace(/^File:/, ""),
      width,
      usedFor,
      true,
    );
    if (buf) return buf;
  }
  return undefined;
}

async function imageFromFile(
  host: string,
  fileName: string,
  width: number,
  usedFor: string,
  portraitOnly = false,
): Promise<Buffer | undefined> {
  const info = await fetchJsonCached<ImageInfoResp>(
    `https://${host}/w/api.php?action=query&format=json&prop=imageinfo&iiprop=url|size|extmetadata&iiurlwidth=${width}&titles=${encodeURIComponent(`File:${fileName}`)}`,
    `${host === "en.wikipedia.org" ? "wf" : "cm"}-${hashKey(fileName)}-${width}`,
  );
  const ipage = Object.values(info?.query?.pages ?? {})[0];
  const ii = ipage?.imageinfo?.[0];
  if (!ii) return undefined;
  if (portraitOnly && ii.width && ii.height && ii.height < ii.width * 1.2) return undefined;
  const meta = ii.extmetadata ?? {};
  const license = stripHtml(meta.LicenseShortName?.value) ?? "";
  // 公有领域、CC0，以及要求署名的 CC BY / CC BY-SA（署名写入 ATTRIBUTION.md）
  const isFree =
    /public domain|^pd|cc0|^cc[- ]by(-sa)?[- ]\d/i.test(license) || /^pd/i.test(meta.License?.value ?? "");
  if (!isFree) return undefined;

  const url = ii.thumburl ?? ii.url;
  if (!url) return undefined;
  const buf = await fetchCached(
    url,
    `img-${hashKey(url)}${url.match(/\.(jpe?g|png|webp|gif)/i)?.[0] ?? ".bin"}`,
  );
  if (buf) {
    attributions.push({
      file: fileName,
      usedFor,
      source: ii.descriptionurl ?? `https://commons.wikimedia.org/wiki/File:${encodeURIComponent(fileName)}`,
      author: stripHtml(meta.Artist?.value)?.slice(0, 120),
      license,
    });
  }
  return buf;
}

// ───────────────────────── Picsum ─────────────────────────

export async function picsum(seed: string, w: number, h: number): Promise<Buffer | undefined> {
  return fetchCached(
    `https://picsum.photos/seed/${encodeURIComponent(seed)}/${w}/${h}.jpg`,
    `picsum-${seed}-${w}x${h}.jpg`,
  );
}

// ───────────────────────── 处理与生成 ─────────────────────────

export async function saveJpeg(
  input: Buffer,
  dest: string,
  opts: { width?: number; height?: number; fit?: "cover" | "inside" },
) {
  await sharp(input)
    .rotate()
    .resize({
      width: opts.width,
      height: opts.height,
      fit: opts.fit ?? "inside",
      // 裁剪时保留画面中最"有内容"的区域（人脸、主体）
      position: opts.fit === "cover" ? sharp.strategy.attention : undefined,
      withoutEnlargement: opts.fit !== "cover",
    })
    .flatten({ background: "#000" })
    .jpeg({ quality: 82, mozjpeg: true })
    .toFile(dest);
}

function hue(s: string) {
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}

const xmlEsc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** 下载失败时用的生成海报：渐变 + 片名排版 */
export async function generatedPoster(title: string, subtitle: string, dest: string) {
  const h1 = hue(title);
  const h2 = (h1 + 50) % 360;
  const lines =
    title.length > 8
      ? [title.slice(0, Math.ceil(title.length / 2)), title.slice(Math.ceil(title.length / 2))]
      : [title];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="600" height="900">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0.6" y2="1">
    <stop offset="0" stop-color="hsl(${h1},45%,38%)"/><stop offset="1" stop-color="hsl(${h2},40%,12%)"/>
  </linearGradient></defs>
  <rect width="600" height="900" fill="url(#g)"/>
  <circle cx="470" cy="190" r="150" fill="hsl(${h1},60%,70%)" opacity="0.12"/>
  ${lines.map((l, i) => `<text x="56" y="${690 + i * 72}" font-family="Microsoft YaHei, sans-serif" font-size="60" font-weight="700" fill="#fff">${xmlEsc(l)}</text>`).join("")}
  <text x="58" y="${710 + lines.length * 72}" font-family="Segoe UI, sans-serif" font-size="26" fill="#ffffffaa" letter-spacing="4">${xmlEsc(subtitle)}</text>
</svg>`;
  await sharp(Buffer.from(svg)).jpeg({ quality: 85 }).toFile(dest);
}
