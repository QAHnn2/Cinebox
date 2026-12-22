import { Button, cn, Dialog, Input, Spinner, toast } from "@cinebox/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Search, Settings2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { rpc } from "../api/client";
import { useMovieDetail, useScrapers } from "../api/hooks";
import type { ScraperRow, ScrapeSearchResult } from "../api/types";
import { ReorderList } from "./ReorderList";

/*
 * 刮削弹窗。
 * 第一步：勾选本次使用的刮削器、拖动调整本次的优先级（默认取设置里的启用状态与顺序）。
 * 单部：按标识名搜索 → 每个刮削器给出候选（已有 IMDb 编号时直接选中）→ 选好后取详情并入库。
 * 批量：后台逐部自动匹配，进度显示在侧栏；匹配不上的标为"刮削失败"，可用筛选找出来。
 * 整库：同批量，影片取自整个媒体库，默认跳过已刮削成功的。
 */

type Props =
  /** scrapeName 不传时从影片详情读取（右键菜单打开时） */
  | { mode: "single"; itemId: number; title: string; scrapeName?: string | null; onClose: () => void }
  | { mode: "batch"; ids: number[]; onClose: () => void }
  | { mode: "library"; library: { id: number; name: string }; onClose: () => void };

export function ScrapeDialog(props: Props) {
  const qc = useQueryClient();
  const scrapers = useScrapers();
  const [order, setOrder] = useState<ScraperRow[]>([]);
  const [checked, setChecked] = useState<Set<number>>(new Set());
  const [replaceImages, setReplaceImages] = useState(true);
  // 已有元数据字段默认也强制覆盖（锁定的字段仍不覆盖）
  const [forceOverwriteMeta, setForceOverwriteMeta] = useState(true);
  // 批量/整库：刮削不到时用视频随机截图裁成海报兜底
  const [fallbackShot, setFallbackShot] = useState(true);
  // 批量/整库默认命中一个就停止；单部默认全部匹配，方便对比各个源
  const [stopOnFirst, setStopOnFirst] = useState(true);
  const detail = useMovieDetail(
    props.mode === "single" && props.scrapeName === undefined ? props.itemId : -1,
  );
  const scrapeName =
    props.mode === "single"
      ? props.scrapeName !== undefined
        ? props.scrapeName
        : detail.data?.detail.scrapeName
      : null;
  const [query, setQuery] = useState(props.mode === "single" ? (props.scrapeName ?? "") : "");
  const [touched, setTouched] = useState(false);
  // 标识名异步读到后填入搜索框（用户还没改过时）
  useEffect(() => {
    if (props.mode === "single" && !touched && scrapeName != null) setQuery(scrapeName);
  }, [scrapeName, touched, props.mode]);
  const [result, setResult] = useState<ScrapeSearchResult | null>(null);
  const [picks, setPicks] = useState<Record<number, string | null>>({});
  const [busy, setBusy] = useState<null | "search" | "apply">(null);
  // 刮削/搜索进行中也可以关闭弹窗：关闭后后台继续执行，完成时仍然刷新数据并提示
  const dismissed = useRef(false);
  const closeNow = () => {
    if (dismissed.current) return;
    dismissed.current = true;
    props.onClose();
  };
  const dismiss = () => {
    if (dismissed.current) return;
    if (busy === "apply") {
      toast("刮削仍在后台继续", { description: "窗口已隐藏，完成后会自动更新影片信息并通知你。" });
    } else if (busy === "search") {
      toast("搜索仍在后台继续", { description: "窗口已隐藏，搜索完成后结果不会自动弹出。" });
    }
    closeNow();
  };
  const libraryId = props.mode === "library" ? props.library.id : null;
  const [skipScraped, setSkipScraped] = useState(true);
  const libIds = useQuery({
    queryKey: ["scrapeLibraryIds", libraryId],
    enabled: libraryId != null,
    queryFn: async () => {
      const [all, pending] = await Promise.all([
        rpc<number[]>("movies.ids", { filter: { libraryId } }),
        rpc<number[]>("movies.ids", {
          filter: { libraryId, all: [{ field: "scrapeState", op: "in", value: ["none", "failed"] }] },
        }),
      ]);
      return { all, pending };
    },
  });
  const batchIds =
    props.mode === "batch"
      ? props.ids
      : props.mode === "library"
        ? ((skipScraped ? libIds.data?.pending : libIds.data?.all) ?? [])
        : [];

  useEffect(() => {
    if (!scrapers.data) return;
    setOrder(scrapers.data);
    setChecked(new Set(scrapers.data.filter((s) => s.enabled).map((s) => s.id)));
  }, [scrapers.data]);

  const selected = order.filter((s) => checked.has(s.id)).map((s) => s.id);
  const toggle = (id: number) =>
    setChecked((c) => {
      const n = new Set(c);
      n.has(id) ? n.delete(id) : n.add(id);
      return n;
    });

  const search = async () => {
    if (props.mode !== "single") return;
    setBusy("search");
    try {
      const r = await rpc<ScrapeSearchResult>("scrape.search", {
        itemId: props.itemId,
        scraperIds: selected,
        query: query.trim() && query.trim() !== scrapeName ? query.trim() : null,
        stopOnFirst,
      });
      if (!dismissed.current) {
        setResult(r);
        setPicks(Object.fromEntries(r.results.map((x) => [x.scraperId, x.suggested ?? null])));
      }
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      if (!dismissed.current) setBusy(null);
    }
  };

  const apply = async () => {
    if (props.mode !== "single") return;
    const chosen = selected
      .map((id) => ({ scraperId: id, id: picks[id] }))
      .filter((p): p is { scraperId: number; id: string } => !!p.id);
    if (!chosen.length) return toast.error("请至少为一个刮削器选择匹配的影片");
    setBusy("apply");
    try {
      const r = await rpc<{ source: string; images: number }>("scrape.apply", {
        itemId: props.itemId,
        picks: chosen,
        replaceImages,
        forceOverwriteMetadata: forceOverwriteMeta,
      });
      qc.invalidateQueries();
      toast.success(`刮削完成：${r.source}`, { description: `已更新信息，下载 ${r.images} 张图片` });
      closeNow();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      if (!dismissed.current) setBusy(null);
    }
  };

  const startBatch = async () => {
    if (props.mode === "single" || !batchIds.length) return;
    try {
      await rpc("scrape.batch", {
        ids: batchIds,
        scraperIds: selected,
        replaceImages,
        forceOverwriteMetadata: forceOverwriteMeta,
        stopOnFirst,
        fallbackScreenshot: fallbackShot,
      });
      toast(`已开始刮削 ${batchIds.length} 部影片`, {
        description: "进度显示在侧栏底部，完成后可用“刮削状态”筛选查看失败的影片。",
      });
      closeNow();
    } catch (e) {
      toast.error((e as Error).message);
    }
  };

  const setup = (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <div className="flex items-center gap-2 text-caption text-secondary">
          <Settings2 className="size-3.5" />
          本次使用的刮削器（勾选启用，拖动调整优先级，越靠上越优先）
        </div>
        {order.length === 0 ? (
          <div className="text-caption text-tertiary">没有可用的刮削器。</div>
        ) : (
          <ReorderList
            items={order}
            getKey={(s) => s.id}
            onReorder={setOrder}
            render={(s) => (
              <label className="flex cursor-pointer items-center gap-2.5">
                <input
                  type="checkbox"
                  checked={checked.has(s.id)}
                  onChange={() => toggle(s.id)}
                  className="size-4 accent-[var(--accent)]"
                />
                <span className={cn("text-body", !checked.has(s.id) && "text-tertiary")}>{s.name}</span>
              </label>
            )}
          />
        )}
      </div>
      <label className="flex cursor-pointer items-center gap-2.5 text-body">
        <input
          type="checkbox"
          checked={forceOverwriteMeta}
          onChange={(e) => setForceOverwriteMeta(e.target.checked)}
          className="size-4 accent-[var(--accent)]"
        />
        强制覆盖元数据
        <span className="text-caption text-tertiary">（不勾选时只补充空字段，已有元数据不覆盖）</span>
      </label>
      <label className="flex cursor-pointer items-center gap-2.5 text-body">
        <input
          type="checkbox"
          checked={replaceImages}
          onChange={(e) => setReplaceImages(e.target.checked)}
          className="size-4 accent-[var(--accent)]"
        />
        用刮削到的海报和背景替换现有的
        <span className="text-caption text-tertiary">（不勾选时只在没有海报、背景时使用）</span>
      </label>
      {props.mode !== "single" && (
        <label className="flex cursor-pointer items-center gap-2.5 text-body">
          <input
            type="checkbox"
            checked={fallbackShot}
            onChange={(e) => setFallbackShot(e.target.checked)}
            className="size-4 accent-[var(--accent)]"
          />
          刮削不到数据时使用随机截图作为海报
          <span className="text-caption text-tertiary">（从视频随机截一帧裁成竖版海报）</span>
        </label>
      )}
      <div className="flex flex-col gap-2">
        <span className="flex items-center gap-2 text-caption text-secondary">
          <Settings2 className="size-3.5" />
          匹配策略（按上面的刮削器优先级依次尝试）
        </span>
        <label className="flex cursor-pointer items-start gap-2.5 text-body">
          <input
            type="radio"
            name="scrape-stop-strategy"
            checked={stopOnFirst}
            onChange={() => setStopOnFirst(true)}
            className="mt-0.5 size-4 accent-[var(--accent)]"
          />
          <span>
            只要匹配到电影就停止
            <span className="text-caption text-tertiary">
              （速度快：第一个命中并取到详情的刮削器就停止，后面的不再请求{props.mode !== "single" ? "；批量默认" : ""}）
            </span>
          </span>
        </label>
        <label className="flex cursor-pointer items-start gap-2.5 text-body">
          <input
            type="radio"
            name="scrape-stop-strategy"
            checked={!stopOnFirst}
            onChange={() => setStopOnFirst(false)}
            className="mt-0.5 size-4 accent-[var(--accent)]"
          />
          <span>
            全部匹配
            <span className="text-caption text-tertiary">
              （所有勾选的刮削器都会跑一遍{props.mode !== "single" ? "并合并结果" : "，列出每个源的候选"}；更全但更慢）
            </span>
          </span>
        </label>
      </div>
      {props.mode === "library" && (
        <label className="flex cursor-pointer items-center gap-2.5 text-body">
          <input
            type="checkbox"
            checked={skipScraped}
            onChange={(e) => setSkipScraped(e.target.checked)}
            className="size-4 accent-[var(--accent)]"
          />
          跳过已刮削成功的影片
          <span className="text-caption text-tertiary">
            {libIds.data
              ? `（共 ${libIds.data.all.length} 部，其中 ${libIds.data.all.length - libIds.data.pending.length} 部已刮削成功）`
              : "（正在统计…）"}
          </span>
        </label>
      )}
      {props.mode === "single" && (
        <div className="flex flex-col gap-1.5">
          <span className="text-caption text-secondary">搜索词（默认是标识名，可临时修改）</span>
          <Input
            prefix={<Search />}
            value={query}
            onChange={(e) => {
              setTouched(true);
              setQuery(e.target.value);
            }}
            onKeyDown={(e) => e.key === "Enter" && selected.length && search()}
          />
        </div>
      )}
    </div>
  );

  const candidates = result && (
    <div className="flex flex-col gap-5">
      <div className="text-caption text-tertiary">
        搜索：{result.query.titles.join(" / ")}
        {result.query.year ? `（${result.query.year}）` : ""}。点击选中匹配的影片，不选表示这个刮削器跳过。
      </div>
      {result.results.map((r) => (
        <div key={r.scraperId} className="flex flex-col gap-2">
          <div className="flex items-center gap-2 text-body font-medium">
            {r.name}
            {r.known && (
              <span className="text-caption font-normal text-success">已有编号 {r.known}，已自动选中</span>
            )}
          </div>
          {r.error ? (
            <div className="rounded-md bg-danger-soft px-3 py-2 text-caption text-danger">{r.error}</div>
          ) : r.candidates.length === 0 && !r.known ? (
            <div className="text-caption text-tertiary">没有找到结果，试试修改搜索词。</div>
          ) : (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(112px,1fr))] gap-3">
              {r.candidates.map((c) => {
                const on = picks[r.scraperId] === c.id;
                return (
                  <button
                    key={c.id}
                    type="button"
                    onClick={() => setPicks({ ...picks, [r.scraperId]: on ? null : c.id })}
                    className={cn(
                      "group flex flex-col gap-1.5 rounded-md p-1.5 text-left transition-colors",
                      on ? "bg-accent-soft ring-2 ring-accent" : "hover:bg-hover",
                    )}
                  >
                    <div className="relative aspect-[2/3] w-full overflow-hidden rounded-sm bg-raised">
                      {c.poster ? (
                        <img
                          src={c.poster}
                          alt=""
                          className="size-full object-cover"
                          loading="lazy"
                          referrerPolicy="no-referrer"
                        />
                      ) : null}
                      {on && (
                        <span className="absolute top-1 right-1 flex size-5 items-center justify-center rounded-full bg-accent text-accent-contrast">
                          <Check className="size-3" strokeWidth={3} />
                        </span>
                      )}
                      <span
                        className="tabular absolute bottom-1 left-1 rounded-sm bg-black/65 px-1 text-micro text-white"
                        title="匹配度"
                      >
                        {Math.round(c.score * 100)}%
                      </span>
                    </div>
                    <div className="line-clamp-2 text-caption font-medium">{c.title}</div>
                    <div className="truncate text-micro text-tertiary">
                      {[c.year, c.kind === "movie" ? "电影" : c.kind, c.id].filter(Boolean).join(" · ")}
                    </div>
                    {c.subtitle && <div className="truncate text-micro text-tertiary">{c.subtitle}</div>}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      ))}
    </div>
  );

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && dismiss()}
      title={
        props.mode === "single"
          ? `刮削：${props.title}`
          : props.mode === "library"
            ? `刮削整个库：${props.library.name}`
            : `批量刮削 ${props.ids.length} 部影片`
      }
      description={
        props.mode !== "single"
          ? "逐部按标识名自动匹配。匹配度不够高的不会乱选，会标记为“刮削失败”，之后可以单独处理。"
          : "用标识名在刮削源中查找这部影片。手动修改过、已锁定的字段不会被覆盖。"
      }
      width={result ? 760 : 560}
      footer={
        props.mode !== "single" ? (
          <>
            <Button variant="ghost" onClick={dismiss}>
              取消
            </Button>
            <Button variant="primary" disabled={!selected.length || !batchIds.length} onClick={startBatch}>
              {props.mode === "library" ? `开始刮削 ${batchIds.length} 部` : "开始刮削"}
            </Button>
          </>
        ) : result ? (
          <>
            {busy === "apply" ? (
              <Button variant="ghost" onClick={dismiss}>
                隐藏窗口（后台继续）
              </Button>
            ) : (
              <Button variant="ghost" disabled={!!busy} onClick={() => setResult(null)}>
                返回
              </Button>
            )}
            <Button
              variant="primary"
              disabled={!!busy}
              icon={busy === "apply" ? <Spinner className="size-3.5" /> : undefined}
              onClick={apply}
            >
              {busy === "apply" ? "正在获取详情和图片…" : "使用所选"}
            </Button>
          </>
        ) : (
          <>
            <Button variant="ghost" onClick={dismiss}>
              取消
            </Button>
            <Button
              variant="primary"
              disabled={!selected.length || !!busy}
              icon={busy === "search" ? <Spinner className="size-3.5" /> : <Search />}
              onClick={search}
            >
              搜索
            </Button>
          </>
        )
      }
    >
      <div className="max-h-[62vh] overflow-y-auto pb-1">{result ? candidates : setup}</div>
    </Dialog>
  );
}
