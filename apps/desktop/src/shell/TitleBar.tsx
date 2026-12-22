import { cn, IconButton, Tooltip } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useCanGoBack, useNavigate, useRouter, useRouterState } from "@tanstack/react-router";
import { Activity, ChevronLeft, ChevronRight, Command, Copy, Minus, RotateCw, Search, SlidersHorizontal, Square, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { AdvancedSearchDialog } from "../components/AdvancedSearchDialog";
import { TaskCenterDialog } from "../components/TaskCenterDialog";
import type { JobStatus } from "../api/types";
import { appWindow, isMac, isTauri } from "../lib/platform";
import { useAdvancedSearch } from "../stores/advancedSearch";
import { useTaskCenter } from "../stores/taskCenter";
import { usePalette } from "./CommandPalette";
import type { MoviesSearch } from "../pages/Movies";

/** 自绘标题栏：前进后退 + 搜索入口 + 窗口按钮。空白处可拖动窗口，双击最大化。 */
export function TitleBar({ jobs = [] }: { jobs?: JobStatus[] }) {
  const runningCount = jobs.filter((j) => j.running).length;
  const showTaskCenter = useTaskCenter((s) => s.show);
  const router = useRouter();
  const navigate = useNavigate();
  const canGoBack = useCanGoBack();
  const qc = useQueryClient();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const searchStr = useRouterState({ select: (s) => s.location.searchStr });
  const urlQ = pathname === "/movies" ? (new URLSearchParams(searchStr).get("q") ?? "") : "";
  const [value, setValue] = useState(urlQ);
  const inputRef = useRef<HTMLInputElement>(null);
  const showPalette = usePalette((s) => s.show);
  const showAdvanced = useAdvancedSearch((s) => s.show);
  const timer = useRef<number | null>(null);
  const composing = useRef(false);

  // 地址栏 / 页面内的清除操作变化后同步输入框（输入过程中不打断用户）
  useEffect(() => {
    if (document.activeElement !== inputRef.current) setValue(urlQ);
  }, [urlQ]);
  useEffect(
    () => () => {
      if (timer.current) window.clearTimeout(timer.current);
    },
    [],
  );

  const navigateTo = useCallback(
    (raw: string) => {
      const q = raw.trim();
      const onMovies = router.state.location.pathname === "/movies";
      navigate({
        to: "/movies",
        // 已在电影页时保留当前筛选 / 排序 / 媒体库范围，只更新关键词
        search: (prev: MoviesSearch) =>
          onMovies ? { ...(prev ?? {}), q: q || undefined, page: undefined } : q ? { q } : {},
        replace: true,
      });
    },
    [navigate, router],
  );
  const schedule = (raw: string) => {
    if (composing.current) return;
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => navigateTo(raw), 160);
  };
  const clear = () => {
    if (timer.current) window.clearTimeout(timer.current);
    setValue("");
    if (pathname === "/movies") navigateTo("");
    inputRef.current?.focus();
  };
  const [refreshing, setRefreshing] = useState(false);
  // 刷新：重新读取当前页面的全部数据（不重载整个窗口，滚动位置与选择都保留）
  const refresh = useCallback(async () => {
    setRefreshing(true);
    await qc.invalidateQueries();
    await qc.refetchQueries({ type: "active" });
    setTimeout(() => setRefreshing(false), 300);
  }, [qc]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // F5 / Ctrl+R 默认会重载整个网页，这里改为刷新数据
      if (e.key === "F5" || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "r")) {
        e.preventDefault();
        refresh();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        showAdvanced();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [refresh, showAdvanced]);

  return (
    <header
      data-tauri-drag-region
      className="relative z-40 flex h-(--titlebar-height) shrink-0 items-center gap-2 border-b border-border-subtle bg-raised pl-3"
    >
      {isMac && <div className="w-16" />}
      <div className="flex items-center gap-0.5">
        <Tooltip content="后退" shortcut="Alt ←">
          <IconButton label="后退" size="sm" disabled={!canGoBack} onClick={() => router.history.back()}>
            <ChevronLeft />
          </IconButton>
        </Tooltip>
        <Tooltip content="前进" shortcut="Alt →">
          <IconButton label="前进" size="sm" onClick={() => router.history.forward()}>
            <ChevronRight />
          </IconButton>
        </Tooltip>
        <Tooltip content="刷新" shortcut="F5">
          <IconButton label="刷新" size="sm" onClick={refresh}>
            <RotateCw className={cn(refreshing && "animate-spin")} />
          </IconButton>
        </Tooltip>
        <Tooltip content={runningCount > 0 ? `任务中心 · ${runningCount} 个任务执行中` : "任务中心"}>
          <IconButton
            label="任务中心"
            size="sm"
            onClick={showTaskCenter}
            className={cn("relative", runningCount > 0 && "text-success hover:text-success")}
          >
            {runningCount > 0 && (
              <>
                <span className="task-running-glow pointer-events-none absolute inset-[4px] rounded-full bg-[conic-gradient(from_0deg,#16a34a,#4ade80,#a3e635,#22c55e,#16a34a)] opacity-65 blur-[3px]" />
                <span className="pointer-events-none absolute inset-[5px] animate-pulse rounded-full border border-success/60" />
              </>
            )}
            <Activity
              className={cn(
                "relative size-3.5",
                runningCount > 0 && "task-running-breathe text-[#4ade80]",
              )}
            />
            {runningCount > 0 && (
              <span className="tabular absolute -top-0.5 -right-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[#22c55e] px-1 text-[9px] font-semibold leading-none text-[#04130a] shadow-[0_0_6px_rgba(34,197,94,0.65)]">
                {runningCount > 9 ? "9+" : runningCount}
              </span>
            )}
          </IconButton>
        </Tooltip>
      </div>

      <div data-tauri-drag-region className="flex flex-1 justify-center">
        {/* 搜索框：直接输入关键词，实时在电影页展示所有匹配结果；右侧可打开高级搜索和命令面板 */}
        <div className="flex h-8 w-full max-w-[640px] items-center gap-2 rounded-md border border-border-subtle bg-sunken px-2.5 text-body transition-colors focus-within:border-border-strong">
          <Search className="size-4 shrink-0 text-tertiary" />
          <input
            ref={inputRef}
            type="search"
            value={value}
            placeholder="搜索影片、演员…"
            aria-label="搜索影片"
            className="h-full min-w-0 flex-1 bg-transparent text-primary outline-none placeholder:text-tertiary [&::-webkit-search-cancel-button]:appearance-none"
            onChange={(e) => {
              const v = e.currentTarget.value;
              setValue(v);
              schedule(v);
            }}
            onCompositionStart={() => {
              composing.current = true;
            }}
            onCompositionEnd={(e) => {
              composing.current = false;
              schedule(e.currentTarget.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !composing.current) {
                if (timer.current) window.clearTimeout(timer.current);
                navigateTo(e.currentTarget.value);
              } else if (e.key === "Escape") {
                clear();
              }
            }}
          />
          {value && (
            <button
              type="button"
              aria-label="清除搜索"
              className="flex size-5 shrink-0 items-center justify-center rounded text-tertiary transition-colors hover:bg-hover hover:text-primary"
              onClick={clear}
            >
              <X className="size-3.5" />
            </button>
          )}
          <span className="h-4 w-px shrink-0 bg-border-subtle" />
          <Tooltip content="高级搜索" shortcut="Ctrl Shift F">
            <button
              type="button"
              aria-label="高级搜索"
              className="flex h-6 shrink-0 items-center gap-1 rounded px-1.5 text-caption text-secondary transition-colors hover:bg-hover hover:text-primary"
              onClick={showAdvanced}
            >
              <SlidersHorizontal className="size-3.5" />
              <span>高级</span>
            </button>
          </Tooltip>
          <Tooltip content="命令面板：搜索人物、系列与命令" shortcut="Ctrl K">
            <button
              type="button"
              aria-label="命令面板"
              className="flex size-6 shrink-0 items-center justify-center rounded text-secondary transition-colors hover:bg-hover hover:text-primary"
              onClick={() => showPalette()}
            >
              <Command className="size-3.5" />
            </button>
          </Tooltip>
          <span className="h-4 w-px shrink-0 bg-border-subtle" />
          <AdvancedSearchDialog />
          <TaskCenterDialog />
        </div>
      </div>

      {isTauri && !isMac ? <WindowControls /> : <div className="w-3" />}
    </header>
  );
}

function WindowControls() {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    appWindow.isMaximized().then(setMaximized);
    const un = appWindow.onResized(() => appWindow.isMaximized().then(setMaximized));
    return () => {
      un.then((f) => f());
    };
  }, []);

  const btn =
    "flex h-(--titlebar-height) w-[46px] items-center justify-center text-secondary transition-colors duration-(--motion-fast) hover:bg-hover hover:text-primary [&_svg]:size-4";
  return (
    <div className="flex self-stretch">
      <button type="button" aria-label="最小化" className={btn} onClick={() => appWindow.minimize()}>
        <Minus strokeWidth={1.5} />
      </button>
      <button
        type="button"
        aria-label={maximized ? "还原" : "最大化"}
        className={btn}
        onClick={() => appWindow.toggleMaximize()}
      >
        {maximized ? (
          <Copy strokeWidth={1.5} className="-scale-x-100 !size-3.5" />
        ) : (
          <Square strokeWidth={1.5} className="!size-3.5" />
        )}
      </button>
      <button
        type="button"
        aria-label="关闭"
        className={`${btn} hover:!bg-[#c42b1c] hover:!text-white`}
        onClick={() => appWindow.close()}
      >
        <X strokeWidth={1.5} />
      </button>
    </div>
  );
}
