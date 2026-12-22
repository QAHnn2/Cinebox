import { existsSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { generateEdgeCases } from "./edge";
import { type FictionMovie, makeMovies, makePeople } from "./fiction";
import {
  attributions,
  failures,
  generatedPoster,
  initImages,
  picsum,
  saveJpeg,
  wikimediaImage,
} from "./images";
import { buildNfo } from "./nfo";
import { type ShowcaseMovie, showcase } from "./showcase";
import { actorFileName, ensureDir, linkOrCopy, pool, rng, safeName, slug, touch, writeText } from "./util";

/*
 * 用法：
 *   pnpm testdata                         生成 showcase + edge-cases + bulk-300（规模够日常开发即可）
 *   pnpm testdata --bulk 1000,10000,50000 生成指定规模的虚构库
 *   pnpm testdata --only showcase         只生成某一部分（showcase / edge / bulk）
 *   pnpm testdata --offline               不联网，图片全部用生成的占位图
 *   pnpm testdata --mutate bulk-1k        对已生成的库做随机改动（删除 / 移动 / 新增），测试增量扫描
 *   pnpm testdata --clean                 删除已生成的库（保留下载缓存）
 */

const { values: args } = parseArgs({
  options: {
    out: { type: "string", default: resolve(import.meta.dirname, "../../../testdata") },
    only: { type: "string" },
    bulk: { type: "string", default: "300" },
    offline: { type: "boolean", default: false },
    mutate: { type: "string" },
    clean: { type: "boolean", default: false },
    seed: { type: "string", default: "20261216" },
  },
});

const OUT = resolve(args.out!);
const CACHE = join(OUT, "_cache");
const POOL = join(OUT, "_pool");
const parts = new Set((args.only ?? "showcase,edge,bulk").split(","));
const t0 = Date.now();
const log = (...m: unknown[]) => console.log(`[${((Date.now() - t0) / 1000).toFixed(1)}s]`, ...m);

const POOL_POSTERS = 120;
const POOL_BACKDROPS = 120;
const POOL_PEOPLE = 80;

// ───────────────────────── 图片池 ─────────────────────────

async function buildPool() {
  for (const d of ["posters", "backdrops", "stills", "people"]) ensureDir(join(POOL, d));
  const jobs: { seed: string; w: number; h: number; dest: string; width: number }[] = [];
  for (let i = 0; i < POOL_POSTERS; i++)
    jobs.push({
      seed: `cbx-poster-${i}`,
      w: 600,
      h: 900,
      dest: join(POOL, "posters", `p${i}.jpg`),
      width: 600,
    });
  for (let i = 0; i < POOL_BACKDROPS; i++)
    jobs.push({
      seed: `cbx-backdrop-${i}`,
      w: 1920,
      h: 1080,
      dest: join(POOL, "backdrops", `b${i}.jpg`),
      width: 1920,
    });
  for (let i = 0; i < POOL_PEOPLE; i++)
    jobs.push({
      seed: `cbx-person-${i}`,
      w: 400,
      h: 400,
      dest: join(POOL, "people", `f${i}.jpg`),
      width: 400,
    });

  let ok = 0;
  await pool(jobs, 8, async (j) => {
    if (existsSync(j.dest)) return ok++;
    const buf = await picsum(j.seed, j.w, j.h);
    if (buf) {
      await saveJpeg(buf, j.dest, { width: j.width });
      ok++;
    } else {
      await generatedPoster(j.seed, "PLACEHOLDER", j.dest);
    }
  });
  log(`图片池：${ok}/${jobs.length} 张来自 Picsum`);
}

const poolPath = (kind: "posters" | "backdrops" | "people", i: number) =>
  join(POOL, kind, `${kind === "posters" ? "p" : kind === "backdrops" ? "b" : "f"}${i}.jpg`);

// ───────────────────────── 展示库 ─────────────────────────

const personPhotoCache = new Map<string, Promise<string | undefined>>();

/** 人物照片：维基百科条目主图（仅公有领域），保存到 _pool/people/<slug>.jpg */
function personPhoto(wiki: string, label: string): Promise<string | undefined> {
  let p = personPhotoCache.get(wiki);
  if (!p) {
    p = (async () => {
      const dest = join(POOL, "people", `${slug(label)}.jpg`);
      if (existsSync(dest)) return dest;
      const buf = await wikimediaImage(wiki, 500, `人物：${label}`);
      if (!buf) return undefined;
      await saveJpeg(buf, dest, { width: 400, height: 400, fit: "cover" });
      return dest;
    })();
    personPhotoCache.set(wiki, p);
  }
  return p;
}

function specVideo(m: ShowcaseMovie, i: number, version?: string) {
  const height =
    version === "2160p" ? 2160 : version === "1080p" ? 1080 : [1080, 1080, 720, 2160, 1080][i % 5]!;
  return {
    codec: height === 2160 ? ("hevc" as const) : ("h264" as const),
    width: height === 2160 ? 3840 : height === 1080 ? 1440 : 960,
    height,
    hdr: height === 2160 ? ("hdr10" as const) : undefined,
    audio: [{ codec: m.year! < 1927 ? "flac" : "ac3", channels: m.year! < 1950 ? 1 : 2, language: "eng" }],
    subtitles: m.layout?.subtitles?.map((s) => (s === "zh" ? "chi" : "eng")) ?? [],
  };
}

async function generateShowcase() {
  const root = join(OUT, "showcase");
  const r = rng(Number(args.seed) + 1);
  let posters = 0;
  let people = 0;

  await pool(showcase, 4, async (m, i) => {
    const folder = safeName(`${m.originalTitle} (${m.year})`);
    const dir = join(root, folder);
    ensureDir(dir);

    // 视频文件（0 字节）
    const versions = m.layout?.versions;
    const partCount = m.layout?.parts;
    if (versions) for (const v of versions) touch(join(dir, `${folder} - ${v}.mkv`));
    else if (partCount) for (let p = 1; p <= partCount; p++) touch(join(dir, `${folder}.CD${p}.mkv`));
    else touch(join(dir, `${folder}.mkv`));
    for (const s of m.layout?.subtitles ?? []) touch(join(dir, `${folder}.${s}.srt`));
    if (m.layout?.trailer) touch(join(dir, "trailers", `${folder} - 预告片.mp4`));

    // NFO
    writeText(join(dir, "movie.nfo"), buildNfo({ ...m, video: specVideo(m, i, versions?.[0]) }));

    // 海报
    // 每次都走查询（结果已缓存，很快），这样 ATTRIBUTION.md 始终完整，之前用了占位图的也会重试
    const posterDest = join(dir, "poster.jpg");
    const buf = await wikimediaImage(m.wiki, 1000, `海报：${m.title}`, `${m.originalTitle} ${m.year} poster`);
    if (buf) {
      // 条目主图不一定是竖版海报（可能是剧照或字幕卡），统一裁成 2:3
      await saveJpeg(buf, posterDest, { width: 800, height: 1200, fit: "cover" });
      posters++;
    } else if (!existsSync(posterDest)) {
      await generatedPoster(m.title, `${m.originalTitle} · ${m.year}`, posterDest);
    }

    // 背景图 + 额外背景 + 剧照（Picsum）
    const base = `cbx-${slug(m.originalTitle!)}`;
    const imgs: [string, string, number, number][] = [
      [join(dir, "fanart.jpg"), `${base}-fanart`, 1920, 1080],
      ...Array.from({ length: r.int(1, 3) }, (_, k): [string, string, number, number] => [
        join(dir, "extrafanart", `fanart${k + 1}.jpg`),
        `${base}-fanart-${k + 1}`,
        1920,
        1080,
      ]),
      ...Array.from({ length: r.int(3, 8) }, (_, k): [string, string, number, number] => [
        join(dir, "extrathumbs", `thumb${k + 1}.jpg`),
        `${base}-still-${k + 1}`,
        1280,
        720,
      ]),
    ];
    for (const [dest, seed, w, h] of imgs) {
      if (existsSync(dest)) continue;
      ensureDir(dirname(dest));
      const buf = await picsum(seed, w, h);
      if (buf) await saveJpeg(buf, dest, { width: w });
    }

    // 演职员照片 → .actors/<Name>.jpg（Kodi 约定）
    for (const c of [...m.cast, ...m.directors]) {
      if (!c.wiki) continue;
      const src = await personPhoto(c.wiki, c.original ?? c.name);
      if (src) {
        linkOrCopy(src, join(dir, ".actors", actorFileName(c.name)));
        people++;
      }
    }
  });

  log(`展示库：${showcase.length} 部，公有领域海报 ${posters} 张，人物照片 ${people} 张`);
}

// ───────────────────────── 虚构库 ─────────────────────────

function writeFictionMovie(root: string, m: FictionMovie, peopleIdx: Map<string, number | undefined>) {
  const folder = safeName(`${m.title} (${m.year})`);
  const dir = join(root, folder);
  ensureDir(dir);
  const res = m.video!.height;
  const quality = res >= 2160 ? "2160p" : res >= 1080 ? "1080p" : res >= 720 ? "720p" : "480p";
  const codec = m.video!.codec === "hevc" ? "x265" : m.video!.codec === "av1" ? "AV1" : "x264";

  if (m.versions) for (const v of m.versions) touch(join(dir, `${folder} - ${v}.mkv`));
  else if (m.hasNfo) touch(join(dir, `${folder}.mkv`));
  // 约 3% 无 NFO：用常见的发布组命名，测试纯文件名识别
  else
    touch(join(dir, `${m.originalTitle!.replace(/ /g, ".")}.${m.year}.${quality}.BluRay.${codec}-CBX.mkv`));

  if (m.hasNfo) writeText(join(dir, "movie.nfo"), buildNfo(m));
  if (m.posterIndex !== undefined) linkOrCopy(poolPath("posters", m.posterIndex), join(dir, "poster.jpg"));
  if (m.backdropIndex !== undefined)
    linkOrCopy(poolPath("backdrops", m.backdropIndex), join(dir, "fanart.jpg"));
  for (const c of m.cast.slice(0, 6)) {
    const idx = peopleIdx.get(c.name);
    if (idx !== undefined) linkOrCopy(poolPath("people", idx), join(dir, ".actors", actorFileName(c.name)));
  }
}

function generateBulk(count: number) {
  const name = count >= 1000 ? `bulk-${count / 1000}k` : `bulk-${count}`;
  const root = join(OUT, name);
  const r = rng(Number(args.seed) + count);
  const people = makePeople(r, Math.min(2000, Math.max(200, Math.round(count / 4))), POOL_PEOPLE);
  const peopleIdx = new Map(people.map((p) => [p.name, p.photo]));
  const movies = makeMovies(r, count, people, { posters: POOL_POSTERS, backdrops: POOL_BACKDROPS });
  movies.forEach((m, i) => {
    writeFictionMovie(root, m, peopleIdx);
    if ((i + 1) % 5000 === 0) log(`  ${name}: ${i + 1}/${count}`);
  });
  log(`虚构库 ${name}：${count} 部，人物 ${people.length} 位`);
  return { name, count, people: people.length };
}

// ───────────────────────── 变更（增量扫描测试） ─────────────────────────

function mutate(name: string) {
  const root = join(OUT, name);
  if (!existsSync(root)) throw new Error(`${root} 不存在`);
  const r = rng(Date.now() & 0xffffffff);
  const dirs = readdirSync(root).filter((d) => statSync(join(root, d)).isDirectory());
  const moved = join(root, "_moved");
  ensureDir(moved);
  let removed = 0;
  let renamed = 0;
  for (const d of r.sample(dirs, Math.ceil(dirs.length * 0.02))) {
    rmSync(join(root, d), { recursive: true, force: true });
    removed++;
  }
  for (const d of r.sample(dirs, Math.ceil(dirs.length * 0.02))) {
    if (!existsSync(join(root, d))) continue;
    renameSync(join(root, d), join(moved, d));
    renamed++;
  }
  const added = makeMovies(r, 10, makePeople(r, 30, 0), { posters: POOL_POSTERS, backdrops: 0 });
  for (const m of added) writeFictionMovie(root, { ...m, title: `新增·${m.title}` }, new Map());
  log(`${name}：删除 ${removed}，移动到 _moved/ ${renamed}，新增 ${added.length}`);
}

// ───────────────────────── 入口 ─────────────────────────

function writeAttribution() {
  const lines = [
    "# 测试数据图片来源",
    "",
    "本目录由 `pnpm testdata` 生成，仅供 Cinebox 开发测试使用。",
    "",
    "- 背景图、剧照、虚构影片海报、虚构人物头像：[Lorem Picsum](https://picsum.photos)，图片来自 [Unsplash](https://unsplash.com)，遵循 [Unsplash License](https://unsplash.com/license)。",
    "- 生成式占位海报：由生成器绘制。",
    "- 以下海报与人物照片来自 Wikimedia Commons，生成器仅在授权标注为公有领域或 CC0 时下载：",
    "",
    "| 用途 | 文件 | 作者 | 授权 |",
    "|---|---|---|---|",
    ...attributions
      .sort((a, b) => a.usedFor.localeCompare(b.usedFor, "zh"))
      .map(
        (a) =>
          `| ${a.usedFor} | [${a.file}](${a.source}) | ${(a.author ?? "").replace(/\|/g, "/")} | ${a.license} |`,
      ),
    "",
  ];
  writeText(join(OUT, "ATTRIBUTION.md"), lines.join("\n"));
}

async function main() {
  ensureDir(OUT);
  initImages(CACHE, { offline: args.offline! });

  if (args.clean) {
    for (const d of readdirSync(OUT))
      if (!d.startsWith("_cache")) rmSync(join(OUT, d), { recursive: true, force: true });
    log("已清理（保留 _cache）");
    return;
  }
  if (args.mutate) return mutate(args.mutate);

  log(`输出目录：${OUT}`);
  await buildPool();

  const manifest: Record<string, unknown> = {
    generatedAt: new Date().toISOString(),
    seed: args.seed,
    libraries: [],
  };
  const libs = manifest.libraries as unknown[];

  if (parts.has("showcase")) {
    await generateShowcase();
    libs.push({ name: "showcase", path: join(OUT, "showcase"), movies: showcase.length });
  }
  if (parts.has("edge")) {
    const res = generateEdgeCases(join(OUT, "edge-cases"));
    log(
      `边界用例：${res.files} 个文件${res.skipped.length ? `，跳过 ${res.skipped.length} 个：${res.skipped.join("; ")}` : ""}`,
    );
    libs.push({ name: "edge-cases", path: join(OUT, "edge-cases"), files: res.files, skipped: res.skipped });
  }
  if (parts.has("bulk")) {
    for (const n of args.bulk!.split(",").map(Number).filter(Boolean)) {
      const res = generateBulk(n);
      libs.push({ ...res, path: join(OUT, res.name) });
    }
  }

  writeAttribution();
  writeFileSync(join(OUT, "manifest.json"), JSON.stringify(manifest, null, 2));
  if (failures.length)
    log(`下载失败 ${failures.length} 个（已用占位图替代）：\n  ${failures.slice(0, 10).join("\n  ")}`);
  log("完成");
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
