// 把开发需要的最少文件同步到一个可拷贝的文件夹（默认 D:\Cinebox-portable）。
//
//   node tools/sync-portable.mjs              同步到 D:\Cinebox-portable
//   node tools/sync-portable.mjs E:\某个目录   同步到指定目录
//
// 只复制源码、配置、文档与 samples/ 里的测试样例。下面这些都能在新机器上重新生成，不复制：
//   node_modules（pnpm install）、target（cargo 编译缓存）、testdata（pnpm testdata）、dist、storybook-static
//
// 目标文件夹是生成出来的：同步时会覆盖其中的同名文件，并删除上次同步过、但源码里已经不存在的文件。
// 不会动目标里的 node_modules、target 等目录，也不会删除不是由本脚本复制的文件。

import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const dest = resolve(process.argv[2] ?? "D:\\Cinebox-portable");
const MANIFEST = ".portable-manifest.json";

if (dest === root || dest.startsWith(root + sep)) {
  console.error("目标目录不能在项目目录里面");
  process.exit(1);
}

/** 不复制的目录名（任何层级） */
const SKIP_DIRS = new Set(["node_modules", "target", "dist", "storybook-static", "testdata", ".git", "gen"]);
/** 不复制的文件 */
const SKIP_FILES = [/\.log$/, /^\.portable-manifest\.json$/, /^settings\.local\.json$/, /^\.env(\..*)?$/];

function walk(dir, out) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (!SKIP_DIRS.has(e.name)) walk(p, out);
    } else if (e.isFile() && !SKIP_FILES.some((r) => r.test(e.name))) {
      out.push(relative(root, p));
    }
  }
  return out;
}

const hash = (p) => createHash("sha1").update(readFileSync(p)).digest("hex");

const files = walk(root, []).sort();
mkdirSync(dest, { recursive: true });
const manifestPath = join(dest, MANIFEST);
const previous = existsSync(manifestPath) ? JSON.parse(readFileSync(manifestPath, "utf8")) : [];

let copied = 0;
let unchanged = 0;
let bytes = 0;
for (const rel of files) {
  const src = join(root, rel);
  const to = join(dest, rel);
  const size = statSync(src).size;
  bytes += size;
  if (existsSync(to) && statSync(to).size === size && hash(to) === hash(src)) {
    unchanged++;
    continue;
  }
  mkdirSync(dirname(to), { recursive: true });
  copyFileSync(src, to);
  copied++;
}

// 删除上次同步过、这次源码里已经没有的文件
const now = new Set(files);
let removed = 0;
for (const rel of previous) {
  if (!now.has(rel) && existsSync(join(dest, rel))) {
    rmSync(join(dest, rel));
    removed++;
  }
}
writeFileSync(manifestPath, JSON.stringify(files, null, 0));

const mb = (bytes / 1024 / 1024).toFixed(1);
console.log(`已同步到 ${dest}`);
console.log(`共 ${files.length} 个文件（${mb} MB）：更新 ${copied}，未变 ${unchanged}，删除 ${removed}`);
