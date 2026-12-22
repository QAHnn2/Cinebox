import { Button, cn, toast } from "@cinebox/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Copy,
  Eraser,
  HardDrive,
  ImageOff,
  ListChecks,
  Loader2,
  LockKeyhole,
  Play,
  ShieldCheck,
  Wrench,
  Zap,
} from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { rpc } from "../api/client";
import { qk, useLibraries, useTasks } from "../api/hooks";
import type { TaskRecord } from "../api/types";
import { DedupDialog } from "../components/DedupDialog";
import { useBitLocker } from "../stores/bitlocker";
import { useTaskCenter } from "../stores/taskCenter";

interface ToolDef {
  id: "dedup" | "garbageImages" | "invalidMovies" | "bitlocker";
  kind: string;
  num: string;
  code: string;
  title: string;
  description: string;
  tags: string[];
  icon: ReactNode;
  accent: string;
  accent2: string;
  infoTitle: string;
  infoValue: (ctx: { libraries: number; dataDir: string }) => string;
  infoNote: string;
}

const TOOLS: ToolDef[] = [
  {
    id: "dedup",
    kind: "tool.dedup",
    num: "01",
    code: "DEDUP",
    title: "电影去重",
    description:
      "扫描启用中的媒体库，找出视频指纹相同或文件名相同的重复影片，打开去重窗口逐组选择保留 / 移除哪一部。分组键一次统计，影片明细每次只加载 20 组（不删除硬盘视频文件）。",
    tags: ["视频指纹", "相同文件名", "每组手选"],
    icon: <Copy />,
    accent: "#7fe3bd",
    accent2: "#4cc9a4",
    infoTitle: "去重方式",
    infoValue: () => "指纹采样（64 KB × 头/中/尾）或原文件名",
    infoNote: "窗口内默认建议每组保留信息最完整的一部，可点击卡片自行切换保留 / 移除；每次只加载 20 组",
  },
  {
    id: "garbageImages",
    kind: "tool.garbageImages",
    num: "02",
    code: "CLEANUP",
    title: "清除垃圾图片",
    description:
      "收集数据库中所有仍被引用的海报、背景、剧照与头像，递归扫描数据目录的托管图片和缩略图缓存，删除不再被任何记录引用的垃圾文件。",
    tags: ["托管图片", "缩略图缓存", "未引用文件"],
    icon: <ImageOff />,
    accent: "#ff9aae",
    accent2: "#ff6f91",
    infoTitle: "扫描目录",
    infoValue: ({ dataDir }) => `${dataDir ? `${dataDir}\\` : ""}artwork · cache\\thumbs`,
    infoNote: "只清理数据目录里的托管图片与缩略图；媒体库原始图片、视频文件不会触碰",
  },
  {
    id: "invalidMovies",
    kind: "tool.invalidMovies",
    num: "03",
    code: "REPAIR",
    title: "清除无效电影",
    description:
      "检查电影关联的视频路径，找出已经进入回收站（$RECYCLE.BIN）的记录，彻底删除电影记录、媒体文件记录及其托管图片和缩略图。",
    tags: ["回收站路径", "无效记录", "关联清理"],
    icon: <Eraser />,
    accent: "#b6a5ff",
    accent2: "#9380ff",
    infoTitle: "检测规则",
    infoValue: () => "视频路径包含 $RECYCLE.BIN",
    infoNote: "清理电影记录、关联图片与缩略图；不会改动任何硬盘上的文件",
  },
  {
    id: "bitlocker",
    kind: "tool.bitlocker",
    num: "04",
    code: "BITLOCKER",
    title: "BitLocker 自动解锁",
    description:
      "为启用了 BitLocker 的磁盘保存解锁密码并开启自动解锁。系统巡检发现已锁定的磁盘时会先弹窗询问，确认后调用系统解锁进程，期间需要在 Windows 权限确认（UAC）中点击「是」。",
    tags: ["凭据管理器", "自动巡检", "UAC 权限确认"],
    icon: <LockKeyhole />,
    accent: "#7cc4ff",
    accent2: "#4f8cff",
    infoTitle: "巡检方式",
    infoValue: () => "随磁盘巡检每 5 秒检查已配置磁盘",
    infoNote: "密码仅保存在 Windows 凭据管理器，不写入数据库或日志；不会在后台静默解锁，每次都要你确认",
  },
];

function activeTask(tasks: TaskRecord[] | undefined, kind: string): TaskRecord | undefined {
  return tasks?.find((t) => t.kind === kind && (t.status === "running" || t.status === "queued"));
}

function statusBadge(task: TaskRecord | undefined) {
  if (!task) {
    return (
      <span className="inline-flex items-center gap-1.5 rounded-full border border-success/25 bg-success/10 px-2 py-0.5 text-micro font-medium text-success">
        <span className="size-1.5 rounded-full bg-success" />
        就绪
      </span>
    );
  }
  const pct = task.percent != null ? ` ${Math.round(task.percent)}%` : "";
  return (
    <span className="inline-flex items-center gap-1.5 rounded-full border border-success/30 bg-success/10 px-2 py-0.5 text-micro font-medium text-success">
      <span className="relative flex size-1.5">
        <span className="absolute inline-flex size-full animate-ping rounded-full bg-success opacity-70" />
        <span className="relative inline-flex size-1.5 rounded-full bg-success" />
      </span>
      {task.status === "queued" ? "排队中" : `运行中${pct}`}
    </span>
  );
}

export function Tools() {
  const qc = useQueryClient();
  const showTaskCenter = useTaskCenter((s) => s.show);
  const tasks = useTasks();
  const libs = useLibraries();
  const info = useQuery({
    queryKey: ["settings", "info"],
    queryFn: () => rpc<{ version: string; dataDir: string; database: string }>("app.info"),
  });
  const [starting, setStarting] = useState<string | null>(null);
  const [dedupOpen, setDedupOpen] = useState(false);

  const anyRunning = useMemo(
    () => TOOLS.some((t) => activeTask(tasks.data, t.kind)),
    [tasks.data],
  );

  const run = async (tool: ToolDef) => {
    if (tool.id === "dedup") {
      setDedupOpen(true);
      return;
    }
    if (tool.id === "bitlocker") {
      useBitLocker.getState().showSettings();
      return;
    }
    setStarting(tool.id);
    try {
      await rpc("tools.run", { tool: tool.id });
      qc.invalidateQueries({ queryKey: qk.tasks });
      toast(`“${tool.title}”已加入任务队列，可在任务中心查看进度`);
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setStarting(null);
    }
  };

  const dataDir = info.data?.dataDir ?? "";
  const libCount = libs.data?.filter((l) => l.enabled).length ?? 0;

  return (
    <div className="relative min-h-full overflow-hidden">
      <div
        className="pointer-events-none absolute inset-x-0 top-0 h-96 opacity-70"
        style={{
          background:
            "radial-gradient(520px 220px at 12% 0%, color-mix(in srgb, var(--accent) 14%, transparent), transparent 70%), radial-gradient(520px 200px at 82% 8%, rgba(147,128,255,0.12), transparent 70%)",
        }}
      />
      <div className="relative mx-auto flex max-w-6xl flex-col gap-5 px-8 py-7 pb-16">
        <header className="flex flex-col gap-2">
          <div className="flex items-center gap-2 text-micro font-semibold tracking-[0.22em] text-warning">
            <span className="h-px w-5 bg-warning/70" />
            TOOLBOX
          </div>
          <div className="flex flex-wrap items-end gap-x-4 gap-y-1">
            <h1 className="text-[34px] leading-none font-semibold tracking-tight text-primary">工具</h1>
            <span className="pb-0.5 font-mono text-caption tracking-wide text-tertiary">Local only</span>
          </div>
          <p className="text-body text-secondary">
            去重、清理等批量工具通过任务队列执行，可查看进度、取消任务，运行记录会保留在任务中心；BitLocker
            自动解锁在独立窗口中配置，由系统巡检配合触发。
          </p>
        </header>

        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex h-7 items-center gap-1.5 rounded-full border border-warning/25 bg-warning/10 px-3 text-caption text-warning">
            <Zap className="size-3.5" />
            任务队列执行
          </span>
          <span className="inline-flex h-7 items-center gap-1.5 rounded-full border border-success/25 bg-success/10 px-3 text-caption text-success">
            <ShieldCheck className="size-3.5" />
            仅在本机运行
          </span>
          <span className="inline-flex h-7 items-center gap-1.5 rounded-full border border-border-subtle bg-raised px-3 text-caption text-secondary">
            <Wrench className="size-3.5" />
            {TOOLS.length} 个可用工具
          </span>
          <Button
            size="sm"
            variant="ghost"
            className="ml-auto"
            icon={<ListChecks />}
            onClick={showTaskCenter}
          >
            任务中心
          </Button>
        </div>

        <div className="grid grid-cols-1 gap-4 xl:grid-cols-3">
          {TOOLS.map((tool) => {
            const runningTask = activeTask(tasks.data, tool.kind);
            const isStarting = starting === tool.id;
            const blocked = tool.id === "bitlocker" ? isStarting : anyRunning || isStarting;
            return (
              <article
                key={tool.id}
                className="group relative flex flex-col overflow-hidden rounded-2xl border border-border-subtle bg-raised/90 shadow-[0_24px_60px_-38px_rgba(0,0,0,0.85)] transition-[transform,border-color] duration-200 hover:-translate-y-0.5 hover:border-border-strong"
              >
                <div
                  className="pointer-events-none absolute inset-x-0 top-0 h-[2px] opacity-80"
                  style={{ background: `linear-gradient(90deg, ${tool.accent}, ${tool.accent2}, transparent 92%)` }}
                />
                <div
                  className="pointer-events-none absolute -top-20 -left-16 size-44 rounded-full opacity-[0.13] blur-3xl transition-opacity group-hover:opacity-25"
                  style={{ background: tool.accent }}
                />
                <div className="relative flex flex-1 flex-col gap-3.5 p-5">
                  <div className="flex items-start gap-3">
                    <span
                      className="flex size-10 shrink-0 items-center justify-center rounded-xl border [&_svg]:size-[18px]"
                      style={{
                        color: tool.accent,
                        borderColor: `color-mix(in srgb, ${tool.accent} 30%, transparent)`,
                        background: `color-mix(in srgb, ${tool.accent} 12%, transparent)`,
                      }}
                    >
                      {tool.icon}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="text-[17px] font-semibold text-primary">{tool.title}</div>
                      <div className="mt-0.5 font-mono text-micro tracking-[0.16em] text-tertiary">
                        {tool.code} · {tool.num}
                      </div>
                    </div>
                    {statusBadge(runningTask)}
                  </div>

                  <p className="min-h-[66px] text-body leading-relaxed text-secondary">
                    {tool.description}
                  </p>

                  <div className="flex flex-wrap gap-1.5">
                    {tool.tags.map((tag) => (
                      <span
                        key={tag}
                        className="inline-flex items-center gap-1 rounded-md border border-border-subtle bg-sunken/70 px-2 py-0.5 text-micro text-secondary"
                      >
                        <span className="size-1 rounded-full bg-tertiary" />
                        {tag}
                      </span>
                    ))}
                  </div>

                  <div className="rounded-xl border border-border-subtle bg-sunken/50 px-3.5 py-3">
                    <div className="flex items-center gap-1.5 text-micro font-medium tracking-wide text-tertiary">
                      <HardDrive className="size-3" />
                      {tool.infoTitle}
                    </div>
                    <div
                      className="selectable mt-1 truncate font-mono text-caption text-primary"
                      title={tool.infoValue({ libraries: libCount, dataDir })}
                    >
                      {tool.infoValue({ libraries: libCount, dataDir })}
                    </div>
                    <div className="mt-1.5 text-micro leading-relaxed text-tertiary">{tool.infoNote}</div>
                    {runningTask && (
                      <div className="mt-2.5 flex flex-col gap-1 border-t border-border-subtle pt-2">
                        <div className="text-caption text-success">
                          {runningTask.phase || runningTask.message || "正在执行…"}
                        </div>
                        <div className="h-1 w-full overflow-hidden rounded-full bg-active">
                          {runningTask.percent == null ? (
                            <div className="h-full w-1/3 animate-pulse rounded-full bg-success" />
                          ) : (
                            <div
                              className="h-full rounded-full bg-success transition-[width] duration-300"
                              style={{ width: `${Math.max(4, runningTask.percent)}%` }}
                            />
                          )}
                        </div>
                      </div>
                    )}
                  </div>

                  <button
                    type="button"
                    disabled={blocked}
                    onClick={() => run(tool)}
                    className={cn(
                      "mt-auto flex h-11 w-full items-center justify-center gap-2 rounded-lg text-body font-semibold text-[#10151c] transition-all duration-200",
                      "hover:brightness-110 active:scale-[0.985] disabled:cursor-not-allowed disabled:opacity-55 disabled:hover:brightness-100",
                    )}
                    style={{
                      background: `linear-gradient(90deg, ${tool.accent}, ${tool.accent2})`,
                      boxShadow: runningTask ? undefined : `0 10px 28px -16px ${tool.accent}`,
                    }}
                  >
                    {isStarting || runningTask ? (
                      <Loader2 className="size-4 animate-spin" />
                    ) : (
                      <Play className="size-4 fill-current" />
                    )}
                    {runningTask
                      ? runningTask.status === "queued"
                        ? "排队中…"
                        : "正在运行…"
                      : isStarting
                        ? "正在启动…"
                        : tool.id === "dedup"
                          ? "打开去重窗口"
                          : tool.id === "bitlocker"
                            ? "打开解锁设置"
                            : "运行工具"}
                  </button>
                </div>
              </article>
            );
          })}
        </div>

        {anyRunning && (
          <div className="text-caption text-tertiary">
            已有工具任务在运行，其他工具需等待当前任务结束后再启动；可在右上角
            <button
              type="button"
              onClick={showTaskCenter}
              className="mx-1 text-accent underline-offset-2 hover:underline"
            >
              任务中心
            </button>
            查看进度或取消。
          </div>
        )}
      </div>
      {dedupOpen && <DedupDialog onClose={() => setDedupOpen(false)} />}
    </div>
  );
}