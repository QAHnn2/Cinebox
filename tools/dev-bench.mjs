// 性能基准：对开发服务添加 bulk-10k 库，测量扫描、增量扫描、排序筛选、搜索、卡片取数耗时。
// 用法：node tools/dev-bench.mjs（需先启动 apps/devserver，且已生成 testdata/bulk-10k）
const base = "http://127.0.0.1:7341/rpc/";
const call = async (m, a) => {
  const r = await fetch(base + m, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(a ?? null),
  });
  const t = await r.text();
  if (!r.ok) throw new Error(`${m}: ${t}`);
  return t ? JSON.parse(t) : null;
};
const time = async (label, fn, n = 5) => {
  const ts = [];
  let out;
  for (let i = 0; i < n; i++) {
    const t = performance.now();
    out = await fn();
    ts.push(performance.now() - t);
  }
  ts.sort((a, b) => a - b);
  console.log(
    `${label.padEnd(28)} 中位数 ${ts[Math.floor(n / 2)].toFixed(1).padStart(7)} ms   最慢 ${ts[n - 1].toFixed(1).padStart(7)} ms`,
  );
  return out;
};
const waitIdle = async () => {
  for (;;) {
    const j = await call("jobs.status");
    const scan = j.find((x) => x.kind === "scan");
    if (scan && !scan.running) return scan;
    await new Promise((r) => setTimeout(r, 200));
  }
};

const dir = decodeURIComponent(new URL("../testdata/bulk-10k", import.meta.url).pathname)
  .replace(/^\/([A-Za-z]:)/, "$1")
  .replaceAll("/", "\\");
let lib = (await call("libraries.list")).find((l) => l.name === "bench-10k");
if (!lib) {
  const t = performance.now();
  const { id } = await call("libraries.create", { name: "bench-10k", folders: [dir] });
  const s = await waitIdle();
  console.log(
    `全量扫描 10,000 部               ${((performance.now() - t) / 1000).toFixed(1)} s   ${s.message}`,
  );
  lib = { id };
}
{
  const t = performance.now();
  await call("libraries.scan", { id: lib.id });
  await new Promise((r) => setTimeout(r, 300));
  const s = await waitIdle();
  console.log(
    `增量扫描（无变化）                ${((performance.now() - t) / 1000).toFixed(1)} s   ${s.message}`,
  );
}

// 查询测试在图片处理结束后进行；另外记录一次"图片处理进行中"的查询耗时，看后台任务对浏览的影响
{
  const j = await call("jobs.status");
  if (j.some((x) => x.kind === "artwork" && x.running)) {
    await time("处理图片时：ID 列表", () =>
      call("movies.ids", { filter: { libraryId: lib.id }, sort: { field: "title", dir: "asc" } }),
    );
    await time("处理图片时：搜索", () => call("search", { q: "xh" }));
    process.stdout.write("等待图片处理完成…");
    const t = performance.now();
    for (;;) {
      const s = await call("jobs.status");
      const a = s.find((x) => x.kind === "artwork");
      if (!a?.running) {
        console.log(` ${((performance.now() - t) / 1000).toFixed(0)} s，${a?.message ?? ""}`);
        break;
      }
      await new Promise((r) => setTimeout(r, 1000));
    }
  }
}

const f = { libraryId: lib.id };
const ids = await time("ID 列表：添加时间排序", () =>
  call("movies.ids", { filter: f, sort: { field: "added", dir: "desc" } }),
);
console.log(`  共 ${ids.length} 部`);
await time("ID 列表：标题排序", () =>
  call("movies.ids", { filter: f, sort: { field: "title", dir: "asc" } }),
);
await time("ID 列表：评分排序", () =>
  call("movies.ids", { filter: f, sort: { field: "rating", dir: "desc" } }),
);
const filtered = await time("ID 列表：类型+年代+评分筛选", () =>
  call("movies.ids", {
    filter: {
      ...f,
      all: [
        { field: "genre", op: "all", value: ["sci-fi"] },
        { field: "rating", op: ">=", value: 7 },
      ],
      any: [{ field: "decade", op: "=", value: 2010 }],
    },
    sort: { field: "year", dir: "desc" },
  }),
);
console.log(`  命中 ${filtered.length} 部`);
await time("一屏卡片（60 张）", () => call("movies.cards", { ids: ids.slice(5000, 5060) }));
await time("筛选项统计", () => call("movies.facets", { libraryId: lib.id }));
await time("搜索：中文", () => call("search", { q: "星海" }));
await time("搜索：拼音首字母", () => call("search", { q: "xh" }));
await time("搜索：英文前缀", () => call("search", { q: "sil" }));
await time("详情页", () => call("movies.detail", { id: ids[1234] }));
await time("首页", () => call("home.sections"));
