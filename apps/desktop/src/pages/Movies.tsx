import {
  Button,
  Chip,
  cn,
  Dialog,
  IconButton,
  Input,
  Pagination,
  Segmented,
  Slider,
  Tooltip,
  toast,
} from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useRouterState, useSearch } from "@tanstack/react-router";
import { EyeOff, Film, Heart, History, LayoutGrid, List, RefreshCw, Rows3, SearchX, Shuffle, Sparkles } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { rpc } from "../api/client";
import { useFacets, useLibraries, useMovieIds, useSmartLists } from "../api/hooks";
import type { Sort } from "../api/types";
import { AddLibraryButton } from "../components/AddLibrary";
import { BatchBar } from "../components/BatchBar";
import { EmptyState } from "../components/EmptyState";
import {
  emptyFilter,
  FilterBar,
  isEmptyFilter,
  type MovieFilterState,
  toBackendFilter,
} from "../components/FilterBar";
import { PosterSkeleton } from "../components/MovieCard";
import { MovieBanners, MovieTable } from "../components/MovieRows";
import { PosterGrid } from "../components/PosterGrid";
import { useShuffledOrder } from "../lib/useShuffledOrder";
import { useScrollContainer } from "../shell/scroll";
import { useSelection } from "../stores/selection";
import { useUi, type ViewMode } from "../stores/ui";

export interface MoviesSearch {
  lib?: number;
  f?: MovieFilterState;
  sort?: Sort;
  /** 关键词搜索（标题 / 拼音 / 别名 / 演员） */
  q?: string;
  /** 从智能合集进入时的合集 id，用于显示名称和"更新合集" */
  smart?: number;
  /** 分页模式下的页码，从 1 开始；第 1 页不写入 URL */
  page?: number;
}

const PAGE_SIZES = [0, 60, 120, 240, 480];

const defaultSort: Sort = { field: "added", dir: "desc" };

export function Movies() {
  const search = useSearch({ strict: false }) as MoviesSearch;
  const navigate = useNavigate();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const preset = pathname === "/favorites" ? "favorites" : pathname === "/recent" ? "recent" : undefined;
  const routePath = preset === "favorites" ? "/favorites" : preset === "recent" ? "/recent" : "/movies";
  const recentSort: Sort = { field: "lastPlayed", dir: "desc" };
  const filter = search.f ?? emptyFilter;
  const sort = search.sort ?? (preset === "recent" ? recentSort : defaultSort);
  const libraryId = search.lib;
  const scrollRef = useScrollContainer();
  const cardWidth = useUi((s) => s.cardWidth);
  const setCardWidth = useUi((s) => s.setCardWidth);
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);
  const pageSize = useUi((s) => s.pageSize);
  const setPageSize = useUi((s) => s.setPageSize);
  const headerRef = useRef<HTMLElement>(null);
  const [saving, setSaving] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  const refresh = async () => {
    setRefreshing(true);
    try {
      // 只重新加载页面数据（不重新扫描媒体库）
      await qc.invalidateQueries();
      await qc.refetchQueries({ type: "active" });
      toast("已刷新");
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setRefreshing(false);
    }
  };

  const backendFilter = useMemo(() => {
    const base = toBackendFilter(filter, libraryId);
    const all = [...(base.all ?? [])];
    if (preset === "favorites") all.push({ field: "favorite", op: "=", value: true });
    if (preset === "recent") all.push({ field: "lastPlayed", op: ">", value: 0 });
    const q = search.q?.trim();
    if (q) all.push({ field: "keyword", op: "match", value: q });
    return { ...base, all };
  }, [filter, libraryId, search.q, preset]);
  const ids = useMovieIds(backendFilter, sort);
  // 随机排序在前端用系统熵洗牌（见 useShuffledOrder），每次点「随机」都重新洗牌，不用固定种子
  const randomActive = sort.field === "random";
  const shuffled = useShuffledOrder(ids.data, randomActive);
  const orderedIds = randomActive ? shuffled.order : ids.data;
  const facets = useFacets(libraryId);
  const libs = useLibraries();
  const lib = libs.data?.find((l) => l.id === libraryId);
  const smartLists = useSmartLists();
  const smart = smartLists.data?.find((s) => s.id === search.smart);
  const qc = useQueryClient();

  // 多选：当前列表顺序（范围选择用）、Ctrl+A 全选；切换页面或条件时清空
  const setOrder = useSelection((s) => s.setOrder);
  const clearSel = useSelection((s) => s.clear);
  const selectAll = useSelection((s) => s.selectAll);
  useEffect(() => setOrder(orderedIds ?? []), [orderedIds, setOrder]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: 条件变化时清空选择
  useEffect(() => clearSel(), [backendFilter, clearSel]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a" && !t.closest?.("input, textarea")) {
        e.preventDefault();
        selectAll();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selectAll]);

  // 列表视图的表头吸顶在页头下方
  useEffect(() => {
    const el = headerRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() =>
      el.parentElement?.style.setProperty("--movies-header-h", `${el.offsetHeight}px`),
    );
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // 筛选与排序写入 URL：前进后退能还原，切换不新增历史记录
  // 筛选、排序变化时回到第 1 页
  const update = (patch: Partial<MoviesSearch>) =>
    navigate({
      to: routePath as "/movies",
      search: (prev: MoviesSearch) => ({ ...prev, page: undefined, ...patch }),
      replace: true,
    });

  const total = facets.data?.total ?? 0;
  const count = ids.data?.length ?? 0;
  // 分页只截取 id 列表，卡片仍按可见区域加载；选择、Ctrl+A 仍作用于全部筛选结果
  const pageCount = pageSize > 0 ? Math.max(1, Math.ceil(count / pageSize)) : 1;
  const page = Math.min(search.page ?? 1, pageCount);
  const shownIds = useMemo(
    () => (pageSize > 0 ? (orderedIds ?? []).slice((page - 1) * pageSize, page * pageSize) : (orderedIds ?? [])),
    [orderedIds, page, pageSize],
  );
  const goPage = (p: number) => {
    update({ page: p > 1 ? p : undefined });
    scrollRef.current?.scrollTo({ top: 0 });
  };
  const q = search.q?.trim() ?? "";
  const filtered = !!preset || !isEmptyFilter(filter) || !!q;
  const smartDirty =
    smart &&
    (JSON.stringify(smart.filter.f ?? null) !== JSON.stringify(search.f ?? null) ||
      JSON.stringify(smart.sort ?? null) !== JSON.stringify(search.sort ?? null));

  const updateSmart = async () => {
    if (!smart) return;
    await rpc("smartLists.save", {
      id: smart.id,
      name: smart.name,
      filter: { f: search.f, lib: libraryId },
      sort: search.sort ?? null,
    });
    qc.invalidateQueries({ queryKey: ["smartLists"] });
    toast(`已更新智能合集“${smart.name}”`);
  };

  return (
    <div className="flex min-h-full flex-col pb-24">
      <header
        ref={headerRef}
        className="sticky top-0 z-20 flex flex-col gap-4 border-b border-transparent bg-base/85 px-8 pt-6 pb-4 backdrop-blur-xl"
      >
        <div className="flex items-end gap-3">
          <h1 className="flex items-center gap-2 text-title-lg">
            {smart && <Sparkles className="size-5 text-accent" />}
            {preset === "favorites" && <Heart className="size-5 text-accent" />}
            {preset === "recent" && <History className="size-5 text-accent" />}
            {!smart && q && !preset
              ? `搜索“${q}”`
              : (smart?.name ??
                (preset === "favorites" ? "收藏夹" : preset === "recent" ? "最近播放" : (lib?.name ?? "电影")))}
          </h1>
          <span className="tabular pb-1 text-body text-tertiary">
            {preset
              ? `${count.toLocaleString()} 部`
              : filtered
                ? `${count.toLocaleString()} / ${total.toLocaleString()} 部`
                : `${total.toLocaleString()} 部`}
          </span>
          {q && (
            <Chip tone="accent" onRemove={() => update({ q: undefined })}>
              搜索：{q}
            </Chip>
          )}
          {filtered && !smart && !q && !preset && (
            <Button
              size="sm"
              variant="ghost"
              icon={<Sparkles />}
              className="mb-0.5"
              onClick={() => setSaving(true)}
            >
              保存为智能合集
            </Button>
          )}
          {smartDirty && (
            <Button size="sm" variant="ghost" icon={<Sparkles />} className="mb-0.5" onClick={updateSmart}>
              更新“{smart.name}”
            </Button>
          )}
          <div className="ml-auto flex items-center gap-3">
            <Tooltip content="随机打乱（每次点击都会重新随机）">
              <IconButton
                label="随机"
                size="sm"
                aria-pressed={randomActive}
                className={cn(randomActive && "text-accent")}
                onClick={() => {
                  shuffled.reshuffle();
                  if (!randomActive) update({ sort: { field: "random", dir: "desc" } });
                  else if ((search.page ?? 1) > 1) goPage(1);
                  else scrollRef.current?.scrollTo({ top: 0 });
                }}
              >
                <Shuffle />
              </IconButton>
            </Tooltip>
            <Tooltip content="刷新页面数据">
              <IconButton label="刷新" size="sm" onClick={refresh}>
                <RefreshCw className={cn(refreshing && "animate-spin")} />
              </IconButton>
            </Tooltip>
            {view === "grid" && (
              <div className="flex items-center gap-2 text-tertiary" title="卡片大小（Ctrl + = / Ctrl + -）">
                <LayoutGrid className="size-3.5" />
                <Slider
                  label="卡片大小"
                  value={cardWidth}
                  min={120}
                  max={280}
                  step={4}
                  onValueChange={setCardWidth}
                  className="w-24"
                />
              </div>
            )}
            <select
              aria-label="每页数量"
              title="每页数量"
              value={pageSize}
              onChange={(e) => {
                setPageSize(Number(e.target.value));
                goPage(1);
              }}
              className="h-7 rounded-md border border-border-subtle bg-sunken px-1.5 text-caption text-secondary outline-none focus:border-accent"
            >
              {PAGE_SIZES.map((n) => (
                <option key={n} value={n}>
                  {n === 0 ? "连续滚动" : `每页 ${n} 部`}
                </option>
              ))}
            </select>
            <Segmented<ViewMode>
              iconOnly
              value={view}
              onValueChange={setView}
              options={[
                { value: "grid", label: "海报墙", icon: <LayoutGrid /> },
                { value: "list", label: "列表", icon: <List /> },
                { value: "banner", label: "横幅", icon: <Rows3 /> },
              ]}
            />
          </div>
        </div>
        <FilterBar
          facets={facets.data}
          value={filter}
          onChange={(f) => update({ f: isEmptyFilter(f) ? undefined : f })}
          sort={sort}
          onSortChange={(s) => {
            // 排序菜单里的「随机打乱」与工具栏随机按钮行为一致：每次选择都重新洗牌
            if (s.field === "random") shuffled.reshuffle();
            update({
              sort:
                s.field === (preset === "recent" ? recentSort.field : defaultSort.field) &&
                s.dir === (preset === "recent" ? recentSort.dir : defaultSort.dir)
                  ? undefined
                  : s,
            });
          }}
        />
      </header>

      <div className="pt-4">
        {lib && !lib.enabled ? (
          <EmptyState
            icon={<EyeOff />}
            title="这个媒体库已禁用"
            description="禁用的媒体库中的影片不会出现在列表、搜索和首页里，数据仍然保留。"
            action={{
              label: "启用媒体库",
              onClick: async () => {
                await rpc("libraries.setEnabled", { id: lib.id, enabled: true });
                qc.invalidateQueries();
              },
            }}
          />
        ) : ids.isPending ? (
          <div
            className="grid gap-x-5 gap-y-7 px-8"
            style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${cardWidth}px, 1fr))` }}
          >
            {Array.from({ length: 12 }, (_, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: 占位骨架
              <PosterSkeleton key={i} />
            ))}
          </div>
        ) : count > 0 ? (
          <>
            {view === "list" ? (
              <MovieTable
                ids={shownIds}
                scrollRef={scrollRef}
                sort={sort}
                onSortChange={(s) => update({ sort: s })}
              />
            ) : view === "banner" ? (
              <MovieBanners ids={shownIds} scrollRef={scrollRef} />
            ) : (
              <PosterGrid ids={shownIds} cardWidth={cardWidth} scrollRef={scrollRef} />
            )}
            {pageCount > 1 && (
              <div className="flex items-center justify-center gap-4 px-8 pt-8">
                <Pagination page={page} pageCount={pageCount} onPageChange={goPage} />
                <span className="tabular text-caption text-tertiary">
                  第 {((page - 1) * pageSize + 1).toLocaleString()}–
                  {Math.min(page * pageSize, count).toLocaleString()} 部
                </span>
              </div>
            )}
          </>
        ) : preset ? (
          <EmptyState
            icon={preset === "favorites" ? <Heart /> : <History />}
            title={preset === "favorites" ? "还没有收藏的影片" : "还没有播放记录"}
            description={
              preset === "favorites"
                ? "在影片上点“收藏”或按 F，就会出现在收藏夹里。"
                : "播放过的影片会按最近播放时间排列在这里。"
            }
          />
        ) : filtered ? (
          <EmptyState
            icon={<SearchX />}
            title={q && isEmptyFilter(filter) ? `没有找到“${q}”相关的影片` : "没有符合条件的影片"}
            description={
              q && isEmptyFilter(filter) ? "可以试试片名的部分字、拼音首字母，或演员、导演的名字。" : undefined
            }
            action={{
              label: q && isEmptyFilter(filter) ? "清除搜索" : "清除筛选",
              onClick: () => (q && isEmptyFilter(filter) ? update({ q: undefined }) : update({ f: undefined })),
            }}
          />
        ) : (
          <EmptyState
            icon={<Film />}
            title="还没有影片"
            description="添加一个存放电影的文件夹，扫描到的影片会实时出现在这里。"
          >
            <AddLibraryButton />
          </EmptyState>
        )}
      </div>

      <BatchBar />
      {saving && (
        <SaveSmartDialog
          onClose={() => setSaving(false)}
          onSave={async (name) => {
            const { id } = await rpc<{ id: number }>("smartLists.save", {
              name,
              filter: { f: search.f, lib: libraryId },
              sort: search.sort ?? null,
            });
            qc.invalidateQueries({ queryKey: ["smartLists"] });
            toast(`已保存智能合集“${name}”`, { description: "它会出现在侧栏，内容随片库实时变化。" });
            update({ smart: id });
          }}
        />
      )}
    </div>
  );
}

function SaveSmartDialog({
  onClose,
  onSave,
}: {
  onClose: () => void;
  onSave: (name: string) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const submit = async () => {
    try {
      await onSave(name.trim());
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title="保存为智能合集"
      description="保存当前的筛选与排序。合集内容会随片库变化自动更新。"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={!name.trim()} onClick={submit}>
            保存
          </Button>
        </>
      }
    >
      <Input
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && name.trim() && submit()}
        placeholder="例如：高分未看的科幻片"
      />
    </Dialog>
  );
}
