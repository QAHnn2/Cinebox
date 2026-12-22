import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, linkSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

export function ensureDir(p: string) {
  mkdirSync(p, { recursive: true });
}

/** 写入 0 字节的"视频"文件 */
export function touch(p: string) {
  ensureDir(dirname(p));
  try {
    writeFileSync(p, "");
  } catch (e) {
    // 部分机器上 Node 无法创建含 emoji 的文件名（ENOENT），改用 PowerShell 创建
    if (process.platform !== "win32" || (e as NodeJS.ErrnoException).code !== "ENOENT") throw e;
    execFileSync(
      "powershell.exe",
      ["-NoProfile", "-Command", "New-Item -ItemType File -Force -LiteralPath $env:CBX_PATH | Out-Null"],
      {
        env: { ...process.env, CBX_PATH: p },
      },
    );
  }
}

export function writeText(p: string, content: string, encoding: BufferEncoding = "utf8") {
  ensureDir(dirname(p));
  writeFileSync(p, content, { encoding });
}

/** 优先硬链接（不占额外空间），失败时复制 */
export function linkOrCopy(src: string, dest: string) {
  ensureDir(dirname(dest));
  if (existsSync(dest)) return;
  try {
    linkSync(src, dest);
  } catch {
    copyFileSync(src, dest);
  }
}

/** Windows 文件名非法字符替换为全角 */
export function safeName(s: string) {
  return s
    .replace(/:/g, "：")
    .replace(/\?/g, "？")
    .replace(/\*/g, "＊")
    .replace(/"/g, "＂")
    .replace(/</g, "＜")
    .replace(/>/g, "＞")
    .replace(/\|/g, "｜")
    .replace(/[\\/]/g, "／")
    .replace(/[. ]+$/, "");
}

export function slug(s: string) {
  return s
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
}

/** Kodi .actors 目录下的头像文件名：空格替换为下划线 */
export function actorFileName(name: string) {
  return `${safeName(name).replace(/\s+/g, "_")}.jpg`;
}

/** 确定性随机数（mulberry32），保证每次生成结果一致 */
export function rng(seed: number) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return {
    next,
    int: (min: number, max: number) => Math.floor(next() * (max - min + 1)) + min,
    pick: <T>(arr: readonly T[]): T => arr[Math.floor(next() * arr.length)] as T,
    chance: (p: number) => next() < p,
    sample: <T>(arr: readonly T[], n: number): T[] => {
      const copy = [...arr];
      const out: T[] = [];
      while (out.length < n && copy.length)
        out.push(copy.splice(Math.floor(next() * copy.length), 1)[0] as T);
      return out;
    },
    /** 近似正态分布 */
    normal: (mean: number, sd: number) => {
      const u = 1 - next();
      const v = next();
      return mean + sd * Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v);
    },
  };
}

export type Rng = ReturnType<typeof rng>;

/** 并发执行，限制同时进行的任务数 */
export async function pool<T, R>(
  items: T[],
  limit: number,
  fn: (item: T, i: number) => Promise<R>,
): Promise<R[]> {
  const out: R[] = new Array(items.length);
  let i = 0;
  const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (i < items.length) {
      const idx = i++;
      out[idx] = await fn(items[idx] as T, idx);
    }
  });
  await Promise.all(workers);
  return out;
}
