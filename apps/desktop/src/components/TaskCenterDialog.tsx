import { Button, cn, Dialog, ProgressBar, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  Ban,
  CheckCircle2,
  Clock,
  Copy,
  Eraser,
  FileVideo,
  HardDrive,
  Image as ImageIcon,
  ImageOff,
  ListChecks,
  ListTodo,
  Loader2,
  Pencil,
  RefreshCw,
  Sparkles,
  Trash2,
  TriangleAlert,
  XCircle,
} from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { rpc } from "../api/client";
import { useTasks } from "../api/hooks";
import type { TaskRecord } from "../api/types";
import { useTaskCenter } from "../stores/taskCenter";

export function TaskCenterDialog() {
  const open = useTaskCenter((s) => s.open);
  return open ? <TaskCenterPanel /> : null;
}

type Filter = "all" | "active" | "done" | "failed";

const filterLabels: Record<Filter, string> = {
  all: "全部",
  active: "进行中",
  done: "已完成",
  failed: "失败 / 已取消",
};

const statusLabel: Record<TaskRecord["status"], string> = {
  queued: "排队中",
  running: "进行中",
  succeeded: "已完成",
  failed: "失败",
  cancelled: "已取消",
};

const statusCls: Record<TaskRecord["status"], string> = {
  queued: "bg-raised text-secondary",
  running: "bg-accent-soft text-accent",
  succeeded: "bg-success/15 text-success",
  failed: "bg-danger-soft text-danger",
  cancelled: "bg-raised text-tertiary",
};

const categoryLabel: Record<string, string> = {
  library: "媒体库",
  scrape: "刮削",
  edit: "编辑",
  maintenance: "维护",
  system: "系统",
  tools: "工具",
};

function kindIcon(kind: string): ReactNode {
  if (kind === "scan") return <RefreshCw />;
  if (kind === "scrape") return <Sparkles />;
  if (kind === "probe") return <FileVideo />;
  if (kind === "artwork") return <ImageIcon />;
  if (kind === "disk") return <HardDrive />;
  if (kind === "movie.rename") return <Pencil />;
  if (kind === "movie.remove") return <Trash2 />;
  if (kind === "movie.delete") return <TriangleAlert />;
  if (kind === "movies.batch") return <ListChecks />;
  if (kind === "movie.edit") return <Pencil />;
  if (kind === "tool.dedup") return <Copy />;
  if (kind === "tool.garbageImages") return <ImageOff />;
  if (kind === "tool.invalidMovies") return <Eraser />;
  return <Activity />;
}

function fmtTime(ms: number | null): string {
  if (!ms) return "—";
  const d = new Date(ms);
  const now = new Date();
  const sameDay = d.toDateString() === now.toDateString();
  const hm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}`;
  return sameDay ? hm : `${d.getMonth() + 1}/${d.getDate()} ${hm}`;
}

function fmtDuration(task: TaskRecord): string {
  const start = task.startedAt ?? task.createdAt;
  const end = task.finishedAt ?? task.updatedAt;
  const sec = Math.max(0, Math.round((end - start) / 1000));
  if (sec < 60) return `${sec} 秒`;
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  if (m < 60) return `${m} 分 ${s} 秒`;
  return `${Math.floor(m / 60)} 小时 ${m % 60} 分`;
}

function TaskCenterPanel() {
  const hide = useTaskCenter((s) => s.hide);
  const qc = useQueryClient();
  const tasks = useTasks();
  const [filter, setFilter] = useState<Filter>("all");
  const [cancelling, setCancelling] = useState<number | null>(null);
  const all = tasks.data ?? [];

  const counts = useMemo(
    () => ({
      all: all.length,
      active: all.filter((t) => t.status === "running" || t.status === "queued").length,
      done: all.filter((t) => t.status === "succeeded").length,
      failed: all.filter((t) => t.status === "failed" || t.status === "cancelled").length,
    }),
    [all],
  );

  const shown = useMemo(() => {
    if (filter === "active") return all.filter((t) => t.status === "running" || t.status === "queued");
    if (filter === "done") return all.filter((t) => t.status === "succeeded");
    if (filter === "failed") return all.filter((t) => t.status === "failed" || t.status === "cancelled");
    return all;
  }, [all, filter]);

  const cancel = async (task: TaskRecord) => {
    setCancelling(task.id);
    try {
      await rpc("tasks.cancel", { id: task.id });
      toast("正在取消任务…");
      qc.invalidateQueries({ queryKey: ["tasks"] });
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setCancelling(null);
    }
  };

  const clearFinished = async () => {
    try {
      const r = await rpc<{ cleared: number }>("tasks.clearFinished");
      qc.invalidateQueries({ queryKey: ["tasks"] });
      toast(r.cleared > 0 ? `已清空 ${r.cleared} 条历史任务` : "没有可清空的历史任务");
    } catch (e) {
      toast.error((e as Error).message);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && hide()}
      title="任务中心"
      description="后台批量任务（扫描、刮削等）与普通操作任务的进度和记录"
      width={760}
      footer={
        <>
          <Button variant="ghost" onClick={clearFinished} disabled={counts.done + counts.failed === 0}>
            <Eraser className="size-4" />
            清空历史记录
          </Button>
          <Button variant="ghost" onClick={hide}>
            关闭
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 pb-1">
        <div className="flex flex-wrap items-center gap-1.5">
          {(Object.keys(filterLabels) as Filter[]).map((f) => (
            <button
              key={f}
              type="button"
              onClick={() => setFilter(f)}
              className={cn(
                "inline-flex h-7 items-center gap-1.5 rounded-full border px-3 text-caption transition-colors",
                filter === f
                  ? "border-accent bg-accent-soft text-primary"
                  : "border-border-subtle bg-sunken text-secondary hover:border-border-strong hover:text-primary",
              )}
            >
              {filterLabels[f]}
              <span className="tabular text-tertiary">{counts[f]}</span>
            </button>
          ))}
          {counts.active > 0 && (
            <span className="ml-auto flex items-center gap-1.5 text-caption text-accent">
              <Loader2 className="size-3.5 animate-spin" />
              {counts.active} 个任务进行中
            </span>
          )}
        </div>

        <div className="flex max-h-[56vh] min-h-[160px] flex-col gap-2 overflow-y-auto pr-1">
          {tasks.isLoading && (
            <div className="flex items-center justify-center gap-2 py-10 text-body text-tertiary">
              <Loader2 className="size-4 animate-spin" />
              正在加载任务记录…
            </div>
          )}
          {!tasks.isLoading && shown.length === 0 && (
            <div className="flex flex-col items-center gap-2 py-10 text-center">
              <ListTodo className="size-8 text-tertiary" />
              <div className="text-body text-secondary">
                {filter === "all" ? "还没有任务记录" : "这个分类下还没有任务"}
              </div>
              <div className="text-caption text-tertiary">
                扫描、刮削、重命名、移除影片或批量编辑后，会在这里留下进度和记录
              </div>
            </div>
          )}
          {shown.map((t) => {
            const running = t.status === "running" || t.status === "queued";
            const pct = t.percent;
            return (
              <div key={t.id} className="rounded-lg border border-border-subtle bg-sunken/60 p-3">
                <div className="flex items-start gap-3">
                  <div
                    className={cn(
                      "mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-md bg-raised text-secondary [&_svg]:size-4",
                      running && "text-accent",
                    )}
                  >
                    {running ? <Loader2 className="animate-spin" /> : kindIcon(t.kind)}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                      <span className="truncate font-medium text-primary" title={t.title}>
                        {t.title}
                      </span>
                      <span
                        className={cn(
                          "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-micro font-medium",
                          statusCls[t.status],
                        )}
                      >
                        {running && <Loader2 className="size-3 animate-spin" />}
                        {t.status === "succeeded" && <CheckCircle2 className="size-3" />}
                        {t.status === "failed" && <XCircle className="size-3" />}
                        {t.status === "cancelled" && <Ban className="size-3" />}
                        {statusLabel[t.status]}
                      </span>
                      <span className="text-micro text-tertiary">{categoryLabel[t.category] ?? t.category}</span>
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-tertiary">
                      <span className="flex items-center gap-1">
                        <Clock className="size-3" />
                        {fmtTime(t.createdAt)}
                      </span>
                      <span>耗时 {fmtDuration(t)}</span>
                      {t.total > 0 && (
                        <span className="tabular">
                          {Math.min(t.done, t.total)} / {t.total}
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-col items-end gap-1.5">
                    {running && pct != null && (
                      <span className="tabular text-body font-medium text-primary">{Math.round(pct)}%</span>
                    )}
                    {running && t.cancellable && (
                      <button
                        type="button"
                        disabled={cancelling === t.id}
                        onClick={() => cancel(t)}
                        className="text-caption text-tertiary transition-colors hover:text-danger disabled:opacity-50"
                      >
                        {cancelling === t.id ? "取消中…" : "取消任务"}
                      </button>
                    )}
                  </div>
                </div>

                {(running || t.total > 0) && (
                  <div className="mt-2.5 pl-11">
                    {running && pct == null ? (
                      <div className="h-1.5 w-full overflow-hidden rounded-full bg-active">
                        <div className="h-full w-1/3 animate-pulse rounded-full bg-accent" />
                      </div>
                    ) : (
                      <ProgressBar value={Math.max(0, Math.min(1, (pct ?? 0) / 100))} />
                    )}
                  </div>
                )}

                {(t.phase || t.message || t.error) && (
                  <div className="mt-2 flex flex-col gap-1 pl-11">
                    {t.phase && (
                      <div
                        className={cn(
                          "flex items-start gap-1.5 text-caption",
                          t.status === "failed" ? "text-danger" : running ? "text-secondary" : "text-tertiary",
                        )}
                      >
                        {running && <Loader2 className="mt-0.5 size-3 shrink-0 animate-spin text-accent" />}
                        <span className="break-all">{t.phase}</span>
                      </div>
                    )}
                    {t.message && (
                      <div className="break-all text-caption text-tertiary">{t.message}</div>
                    )}
                    {t.error && t.error !== t.message && (
                      <div className="break-all text-caption text-danger">{t.error}</div>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </Dialog>
  );
}