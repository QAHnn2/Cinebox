import { Button, cn, Dialog, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import {
  AlertCircle,
  Check,
  Copy,
  FileText,
  Film,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { imageUrl, rpc } from "../api/client";
import { qk } from "../api/hooks";
import { useTaskCenter } from "../stores/taskCenter";

const BATCH = 20;

type DedupKind = "fingerprint" | "fileName";

interface DedupKeysResult {
  scanId: number;
  fingerprintKeys: string[];
  fileNameKeys: string[];
  movieCount: number;
}

interface DedupMovie {
  id: number;
  title: string;
  year: number | null;
  posterId: number | null;
  rating: number | null;
  totalSize: number;
  fileSize: number;
  filePath: string | null;
  fileName: string;
  durationMs: number | null;
  onlineFiles: number;
  hasPoster: boolean;
  hasBackdrop: boolean;
  hasMetadata: boolean;
  defaultRemove: boolean;
}

interface DedupGroup {
  key: string;
  movies: DedupMovie[];
}

function fetchGroups(scanId: number, kind: DedupKind, keys: string[]) {
  if (!keys.length) return Promise.resolve<DedupGroup[]>([]);
  return rpc<DedupGroup[]>("tools.dedupGroups", { scanId, kind, keys });
}

function fmtSize(bytes: number): string {
  if (!bytes) return "—";
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function fmtDuration(ms: number | null): string {
  if (!ms) return "—";
  const min = Math.floor(ms / 60000);
  const h = Math.floor(min / 60);
  const m = min % 60;
  return h > 0 ? `${h} 小时 ${m} 分` : `${m} 分钟`;
}

export function DedupDialog({ onClose }: { onClose: () => void }) {
  const qc = useQueryClient();
  const showTaskCenter = useTaskCenter((s) => s.show);
  const [phase, setPhase] = useState<"loading" | "ready" | "error">("loading");
  const [error, setError] = useState<string | null>(null);
  const [scan, setScan] = useState<DedupKeysResult | null>(null);
  const [groups, setGroups] = useState<Record<DedupKind, DedupGroup[]>>({
    fingerprint: [],
    fileName: [],
  });
  const [nextIndex, setNextIndex] = useState<Record<DedupKind, number>>({
    fingerprint: 0,
    fileName: 0,
  });
  const [loadingKind, setLoadingKind] = useState<DedupKind | null>(null);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [starting, setStarting] = useState(false);
  const [attempt, setAttempt] = useState(0);

  const loadInitial = useCallback(async () => {
    setPhase("loading");
    setError(null);
    setScan(null);
    setGroups({ fingerprint: [], fileName: [] });
    setNextIndex({ fingerprint: 0, fileName: 0 });
    setSelected(new Set());
    try {
      // 第一步：只拉重复分组键（不传影片明细），第二步：每边先取前 20 组
      const info = await rpc<DedupKeysResult>("tools.dedupKeys");
      const fpKeys = info.fingerprintKeys.slice(0, BATCH);
      const fnKeys = info.fileNameKeys.slice(0, BATCH);
      const [fp, fn] = await Promise.all([
        fetchGroups(info.scanId, "fingerprint", fpKeys),
        fetchGroups(info.scanId, "fileName", fnKeys),
      ]);
      setScan(info);
      setGroups({ fingerprint: fp, fileName: fn });
      setNextIndex({
        fingerprint: Math.min(BATCH, info.fingerprintKeys.length),
        fileName: Math.min(BATCH, info.fileNameKeys.length),
      });
      const preset = new Set<number>();
      for (const g of [...fp, ...fn]) {
        for (const m of g.movies) if (m.defaultRemove) preset.add(m.id);
      }
      setSelected(preset);
      setPhase("ready");
    } catch (e) {
      setError((e as Error).message);
      setPhase("error");
    }
  }, []);

  useEffect(() => {
    void loadInitial();
  }, [loadInitial, attempt]);

  const loadMore = async (kind: DedupKind) => {
    if (!scan || loadingKind) return;
    const allKeys = kind === "fingerprint" ? scan.fingerprintKeys : scan.fileNameKeys;
    const start = nextIndex[kind];
    if (start >= allKeys.length) return;
    setLoadingKind(kind);
    try {
      const batch = await fetchGroups(
        scan.scanId,
        kind,
        allKeys.slice(start, start + BATCH),
      );
      setGroups((prev) => ({ ...prev, [kind]: [...prev[kind], ...batch] }));
      setNextIndex((prev) => ({
        ...prev,
        [kind]: Math.min(allKeys.length, start + BATCH),
      }));
      setSelected((prev) => {
        const next = new Set(prev);
        for (const g of batch) {
          for (const m of g.movies) {
            if (m.defaultRemove) next.add(m.id);
          }
        }
        return next;
      });
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setLoadingKind(null);
    }
  };

  const toggleMovie = (group: DedupGroup, movie: DedupMovie) => {
    const removed = selected.has(movie.id);
    if (!removed) {
      const kept = group.movies.filter((m) => !selected.has(m.id)).length;
      if (kept <= 1) {
        toast.error("每组至少保留一部影片");
        return;
      }
    }
    setSelected((prev) => {
      const next = new Set(prev);
      if (removed) next.delete(movie.id);
      else next.add(movie.id);
      return next;
    });
  };

  const apply = async () => {
    if (selected.size === 0) {
      toast("还没有选择要移除的影片，点击影片卡片可切换保留 / 移除");
      return;
    }
    setStarting(true);
    try {
      const r = await rpc<{ started: boolean; count: number }>("tools.dedupApply", {
        ids: [...selected],
      });
      qc.invalidateQueries({ queryKey: qk.tasks });
      toast(`已提交任务：移除 ${r.count} 部重复影片，可在任务中心查看结果`);
      showTaskCenter();
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setStarting(false);
    }
  };

  const fpTotal = scan?.fingerprintKeys.length ?? 0;
  const fnTotal = scan?.fileNameKeys.length ?? 0;
  const totalGroups = fpTotal + fnTotal;
  const loadedCount = groups.fingerprint.length + groups.fileName.length;

  const column = (kind: DedupKind) => {
    const isFp = kind === "fingerprint";
    const keys = scan ? (isFp ? scan.fingerprintKeys : scan.fileNameKeys) : [];
    const list = groups[kind];
    const next = nextIndex[kind];
    const remaining = Math.max(0, keys.length - next);
    const title = isFp ? "相同指纹（视频内容相同）" : "相同文件名";
    return (
      <div className="flex min-w-0 flex-col gap-2.5">
        <div className="flex items-center gap-2 rounded-lg border border-border-subtle bg-sunken px-3 py-2">
          <span className={cn("flex size-6 items-center justify-center rounded-md", isFp ? "bg-success/15 text-success" : "bg-accent-soft text-accent")}>
            {isFp ? <Copy className="size-3.5" /> : <FileText className="size-3.5" />}
          </span>
          <span className="min-w-0 flex-1 truncate text-body font-semibold text-primary">{title}</span>
          <span className="tabular shrink-0 rounded-full bg-active px-2 py-0.5 text-micro text-secondary">
            {keys.length} 组
          </span>
        </div>

        {phase === "ready" && list.length === 0 && (
          <div className="rounded-xl border border-dashed border-border-subtle px-4 py-8 text-center text-caption text-tertiary">
            {isFp ? "没有视频指纹相同的重复影片" : "没有文件名相同的重复影片"}
          </div>
        )}

        {list.map((group, gi) => {
          const label = isFp ? `指纹 ${group.key.slice(0, 12)}…` : group.key;
          return (
            <div key={`${group.key}-${gi}`} className="flex flex-col gap-2 rounded-xl border border-border-subtle bg-sunken/45 p-2.5">
              <div className="flex items-center gap-2 px-0.5">
                <span
                  className="min-w-0 flex-1 truncate font-mono text-caption font-medium text-secondary"
                  title={group.key}
                >
                  {label}
                </span>
                <span className="shrink-0 text-micro text-tertiary">{group.movies.length} 部</span>
              </div>
              <div className="flex flex-col gap-1.5">
                {group.movies.map((m) => {
                  const removed = selected.has(m.id);
                  return (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => toggleMovie(group, m)}
                      title={removed ? "点击改为保留" : "点击改为移除"}
                      className={cn(
                        "flex w-full items-center gap-2.5 rounded-lg border p-2 text-left transition-colors",
                        removed
                          ? "border-danger/45 bg-danger/10 hover:border-danger/70"
                          : "border-success/35 bg-success/[0.07] hover:border-success/65",
                      )}
                    >
                      <div className="flex h-[58px] w-[40px] shrink-0 items-center justify-center overflow-hidden rounded bg-active text-tertiary">
                        {m.posterId ? (
                          <img
                            src={imageUrl(m.posterId, 200)}
                            alt=""
                            loading="lazy"
                            className="h-full w-full object-cover"
                          />
                        ) : (
                          <Film className="size-4" />
                        )}
                      </div>
                      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                        <div className="flex items-center gap-1.5">
                          <span className="truncate text-body font-medium text-primary">
                            {m.title || "未知标题"}
                          </span>
                          {m.year && (
                            <span className="tabular shrink-0 text-caption text-tertiary">{m.year}</span>
                          )}
                        </div>
                        <div className="truncate font-mono text-micro text-secondary" title={m.filePath ?? m.fileName}>
                          {m.fileName}
                        </div>
                        <div className="flex flex-wrap items-center gap-x-2 text-micro text-tertiary">
                          <span>{fmtSize(m.fileSize || m.totalSize)}</span>
                          <span>{fmtDuration(m.durationMs)}</span>
                          {m.rating != null && <span>评分 {m.rating.toFixed(1)}</span>}
                          {m.onlineFiles > 1 && <span>{m.onlineFiles} 个文件</span>}
                        </div>
                      </div>
                      <span
                        className={cn(
                          "flex shrink-0 items-center gap-1 rounded-full border px-2 py-0.5 text-micro font-semibold",
                          removed
                            ? "border-danger/40 bg-danger/15 text-danger"
                            : "border-success/40 bg-success/15 text-success",
                        )}
                      >
                        {removed ? <AlertCircle className="size-3" /> : <Check className="size-3" />}
                        {removed ? "移除" : "保留"}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          );
        })}

        {phase === "ready" && remaining > 0 && (
          <Button
            variant="outline"
            size="sm"
            disabled={loadingKind !== null}
            onClick={() => void loadMore(kind)}
            className="w-full"
          >
            {loadingKind === kind ? (
              <>
                <Loader2 className="size-3.5 animate-spin" />
                正在加载…
              </>
            ) : (
              `加载更多（剩余 ${remaining} 组，每次 ${BATCH} 组）`
            )}
          </Button>
        )}
        {phase === "ready" && keys.length > 0 && remaining === 0 && (
          <div className="py-1 text-center text-micro text-tertiary">已加载全部 {keys.length} 组</div>
        )}
      </div>
    );
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && !starting && onClose()}
      title="电影去重"
      description={
        phase === "ready" && scan
          ? `重复组：${fpTotal}（指纹）/ ${fnTotal}（文件名） · 已检查 ${scan.movieCount} 部电影 · 默认每组保留信息最完整的一部，点击卡片可切换保留 / 移除`
          : "扫描视频指纹或文件名相同的重复影片，由你决定每组保留哪一部"
      }
      width={1120}
      footer={
        <>
          <span className="mr-auto self-center text-caption text-secondary">
            {phase === "ready" ? (
              <>
                已加载 <span className="tabular text-primary">{loadedCount}/{totalGroups}</span> 组，已选择移除{" "}
                <span className="tabular font-semibold text-danger">{selected.size}</span> 部
              </>
            ) : (
              "原始视频文件不会被删除"
            )}
          </span>
          <Button variant="ghost" onClick={onClose} disabled={starting}>
            关闭
          </Button>
          <Button
            variant="danger"
            className="bg-danger text-white hover:brightness-110"
            onClick={() => void apply()}
            disabled={phase !== "ready" || selected.size === 0 || starting}
          >
            {starting ? (
              <>
                <Loader2 className="size-4 animate-spin" />
                正在提交…
              </>
            ) : (
              `移除所选（${selected.size}）`
            )}
          </Button>
        </>
      }
    >
      <div className="max-h-[62vh] overflow-y-auto pr-1">
        {phase === "loading" && (
        <div className="flex flex-col items-center justify-center gap-3 py-16 text-center">
          <Loader2 className="size-6 animate-spin text-accent" />
          <div className="text-body text-secondary">正在分组统计重复影片…</div>
          <div className="text-caption text-tertiary">
            只对可能重复的影片读取文件头 / 中 / 尾采样计算指纹，不会全库读盘
          </div>
        </div>
      )}

      {phase === "error" && (
        <div className="flex flex-col items-center justify-center gap-3 py-14 text-center">
          <AlertCircle className="size-7 text-danger" />
          <div className="text-body text-secondary">扫描失败：{error}</div>
          <Button variant="outline" size="sm" onClick={() => setAttempt((n) => n + 1)}>
            <RefreshCw className="size-3.5" />
            重试
          </Button>
        </div>
      )}

      {phase === "ready" && scan && totalGroups === 0 && (
        <div className="flex flex-col items-center justify-center gap-3 py-14 text-center">
          <div className="flex size-12 items-center justify-center rounded-full bg-success/15 text-success">
            <Check className="size-6" />
          </div>
          <div className="text-title text-primary">没有发现重复影片</div>
          <div className="text-caption text-tertiary">
            已检查 {scan.movieCount} 部启用媒体库中的电影，视频指纹与文件名均未发现重复
          </div>
        </div>
      )}

      {phase === "ready" && scan && totalGroups > 0 && (
        <div className="grid grid-cols-1 gap-4 pb-1 lg:grid-cols-2">
          {column("fingerprint")}
          {column("fileName")}
        </div>
      )}
      </div>
    </Dialog>
  );
}