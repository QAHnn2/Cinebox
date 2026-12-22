// 向开发服务（apps/devserver）添加测试媒体库。用法：node tools/dev-seed.mjs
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
const root = new URL("../testdata/", import.meta.url);
const p = (n) =>
  decodeURIComponent(new URL(n, root).pathname)
    .replace(/^\/([A-Za-z]:)/, "$1")
    .replaceAll("/", "\\");

const existing = await call("libraries.list");
const want = [
  ["经典电影", "showcase"],
  ["虚构片库", "bulk-1k"],
  ["边界用例", "edge-cases"],
];
for (const [name, dir] of want) {
  if (existing.some((l) => l.name === name)) continue;
  console.log("添加", name, await call("libraries.create", { name, folders: [p(dir)] }));
}
const t0 = Date.now();
for (;;) {
  const jobs = await call("jobs.status");
  if (jobs.length && !jobs.some((j) => j.running)) {
    console.log(JSON.stringify(jobs, null, 1));
    break;
  }
  await new Promise((r) => setTimeout(r, 500));
  if (Date.now() - t0 > 300_000) throw new Error("超时");
}
console.log(`用时 ${((Date.now() - t0) / 1000).toFixed(1)} 秒`);
