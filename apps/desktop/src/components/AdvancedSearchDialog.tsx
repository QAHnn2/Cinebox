import { Button, cn, Dialog, Input, SearchField, toast } from "@cinebox/ui";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import { X } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { useFacets, useGenres, useLibraries } from "../api/hooks";
import type { Sort, SortField } from "../api/types";
import { useAdvancedSearch } from "../stores/advancedSearch";
import {
  emptyFilter,
  isEmptyFilter,
  type MovieFilterState,
  sortOptions,
} from "./FilterBar";

export function AdvancedSearchDialog() {
  const open = useAdvancedSearch((s) => s.open);
  return open ? <AdvancedSearchForm /> : null;
}

interface AdvDraft {
  keyword: string;
  actorName: string;
  minRating: string;
  maxRating: string;
  metadata: "" | "yes" | "no";
  art: "" | "yes" | "no";
  year: string;
  yearFrom: string;
  yearTo: string;
  fileStatus: "" | "ok" | "missing";
  sortField: SortField;
  sortDir: "asc" | "desc";
  /** 类型匹配方式：false 任意 (OR) / true 全部 (AND) */
  typesMatchAll: boolean;
  types: string[];
}

const emptyDraft = (): AdvDraft => ({
  keyword: "",
  actorName: "",
  minRating: "",
  maxRating: "",
  metadata: "",
  art: "",
  year: "",
  yearFrom: "",
  yearTo: "",
  fileStatus: "",
  sortField: "added",
  sortDir: "desc",
  typesMatchAll: false,
  types: [],
});

function parseJson<T>(raw: string | null): T | undefined {
  if (!raw) return undefined;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return undefined;
  }
}

function num(raw: string): number | undefined {
  const s = raw.trim();
  if (!s) return undefined;
  const n = Number(s);
  return Number.isFinite(n) ? n : undefined;
}

function draftFrom(
  q: string,
  f: MovieFilterState | undefined,
  sort: Sort | undefined,
): AdvDraft {
  const d = emptyDraft();
  d.keyword = q;
  if (f) {
    d.actorName = f.actor ?? "";
    d.minRating = f.ratingMin !== undefined ? String(f.ratingMin) : "";
    d.maxRating = f.ratingMax !== undefined ? String(f.ratingMax) : "";
    d.metadata = f.hasMetadata === true ? "yes" : f.hasMetadata === false ? "no" : "";
    d.art = f.hasPoster === true ? "yes" : f.hasPoster === false ? "no" : "";
    if (f.yearFrom !== undefined && f.yearFrom === f.yearTo) {
      d.year = String(f.yearFrom);
    } else {
      d.yearFrom = f.yearFrom !== undefined ? String(f.yearFrom) : "";
      d.yearTo = f.yearTo !== undefined ? String(f.yearTo) : "";
    }
    d.fileStatus = f.fileStatus ?? "";
    d.typesMatchAll = f.genreMatch === "all";
    d.types = [...(f.genres ?? [])];
  }
  if (sort) {
    d.sortField = sort.field === "random" ? "added" : sort.field;
    d.sortDir = sort.dir;
  }
  return d;
}

const selectCls =
  "h-8 w-full rounded-md border border-border-subtle bg-sunken px-2.5 text-body text-primary outline-none transition-colors focus:border-accent";

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-start gap-4">
      <div className="w-28 shrink-0 pt-1.5 text-body text-secondary">{label}</div>
      <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">{children}</div>
    </div>
  );
}

function AdvancedSearchForm() {
  const hide = useAdvancedSearch((s) => s.hide);
  const navigate = useNavigate();
  const loc = useRouterState({ select: (s) => s.location });
  const onMovies =
    loc.pathname === "/movies" || loc.pathname === "/favorites" || loc.pathname === "/recent";
  const params = new URLSearchParams(loc.searchStr);
  const libParam = onMovies ? params.get("lib") : null;
  const libId = libParam && Number.isFinite(Number(libParam)) ? Number(libParam) : undefined;
  const initialQ = onMovies ? (params.get("q") ?? "") : "";
  const initialF = onMovies
    ? (parseJson<MovieFilterState>(params.get("f")) ?? undefined)
    : undefined;
  const initialSort = onMovies ? parseJson<Sort>(params.get("sort")) : undefined;

  const [draft, setDraft] = useState<AdvDraft>(() => draftFrom(initialQ, initialF, initialSort));
  const [typeQuery, setTypeQuery] = useState("");
  const facets = useFacets(libId);
  const genreCatalog = useGenres();
  const libs = useLibraries();
  const lib = libs.data?.find((l) => l.id === libId);
  const allGenres = genreCatalog.data?.genres ?? [];
  const filteredGenres = useMemo(() => {
    const q = typeQuery.trim().toLowerCase();
    if (!q) return allGenres;
    return allGenres.filter(
      (g) => g.label.toLowerCase().includes(q) || g.value.toLowerCase().includes(q),
    );
  }, [allGenres, typeQuery]);

  const years = useMemo(() => {
    const min = facets.data?.yearMin;
    const max = facets.data?.yearMax;
    if (min == null || max == null) return [] as number[];
    const out: number[] = [];
    for (let y = max; y >= min; y--) out.push(y);
    return out;
  }, [facets.data?.yearMin, facets.data?.yearMax]);

  const set = (patch: Partial<AdvDraft>) => setDraft((d) => ({ ...d, ...patch }));
  const toggleType = (slug: string) =>
    setDraft((d) => ({
      ...d,
      types: d.types.includes(slug) ? d.types.filter((x) => x !== slug) : [...d.types, slug],
    }));

  const reset = () => {
    setDraft(emptyDraft());
  };

  const apply = () => {
    const next: MovieFilterState = {
      ...emptyFilter,
      ...(initialF ?? {}),
      genres: [...draft.types],
      genreMatch:
        draft.types.length > 1 ? (draft.typesMatchAll ? "all" : "any") : undefined,
    };
    // 类型与标签已合并为「类型」，高级搜索不再携带旧标签条件
    next.tags = [];
    next.tagMatch = undefined;
    const setOrDelete = <K extends keyof MovieFilterState>(key: K, value: MovieFilterState[K] | undefined) => {
      if (value === undefined) delete next[key];
      else next[key] = value;
    };
    setOrDelete("actor", draft.actorName.trim() || undefined);
    setOrDelete("ratingMin", num(draft.minRating));
    setOrDelete("ratingMax", num(draft.maxRating));
    setOrDelete(
      "hasMetadata",
      draft.metadata === "" ? undefined : draft.metadata === "yes",
    );
    setOrDelete("hasPoster", draft.art === "" ? undefined : draft.art === "yes");
    if (draft.year) {
      const y = Number(draft.year);
      setOrDelete("yearFrom", y);
      setOrDelete("yearTo", y);
    } else {
      let yf = num(draft.yearFrom);
      let yt = num(draft.yearTo);
      if (yf !== undefined && yt !== undefined && yf > yt) [yf, yt] = [yt, yf];
      setOrDelete("yearFrom", yf);
      setOrDelete("yearTo", yt);
    }
    setOrDelete("fileStatus", draft.fileStatus || undefined);
    if (next.genreMatch === undefined) delete next.genreMatch;

    const nextSort: Sort = { field: draft.sortField, dir: draft.sortDir };
    navigate({
      to: (onMovies ? loc.pathname : "/movies") as "/movies",
      search: {
        q: draft.keyword.trim() || undefined,
        f: isEmptyFilter(next) ? undefined : next,
        sort: nextSort,
        lib: libId,
        page: undefined,
      },
    });
    toast("已应用高级搜索");
    hide();
  };

  const scopeName = lib?.name ?? "全部已启用片库";

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && hide()}
      title="高级搜索"
      description={`范围：${scopeName}`}
      width={720}
      footer={
        <>
          <Button type="submit" form="adv-search-form" variant="primary">
            搜索
          </Button>
          <Button variant="ghost" onClick={reset}>
            清空
          </Button>
          <Button variant="ghost" onClick={hide}>
            关闭
          </Button>
        </>
      }
    >
      <form
        id="adv-search-form"
        className="flex flex-col gap-3 pb-2"
        onSubmit={(e) => {
          e.preventDefault();
          apply();
        }}
      >
        <Row label="关键字">
          <Input
            autoFocus
            value={draft.keyword}
            onChange={(e) => set({ keyword: e.target.value })}
            placeholder="标题或原始标题，支持模糊搜索"
          />
        </Row>

        <Row label="演员名称">
          <Input
            value={draft.actorName}
            onChange={(e) => set({ actorName: e.target.value })}
            placeholder="演员名称，模糊搜索"
          />
        </Row>

        <Row label="评分区间">
          <Input
            className="min-w-0 flex-1"
            inputMode="decimal"
            value={draft.minRating}
            onChange={(e) => set({ minRating: e.target.value })}
            placeholder="最小（例如 1.0）"
          />
          <span className="text-tertiary">-</span>
          <Input
            className="min-w-0 flex-1"
            inputMode="decimal"
            value={draft.maxRating}
            onChange={(e) => set({ maxRating: e.target.value })}
            placeholder="最大（例如 10.0）"
          />
        </Row>

        <Row label="是否存在元数据">
          <select
            className={selectCls}
            value={draft.metadata}
            onChange={(e) => set({ metadata: e.target.value as AdvDraft["metadata"] })}
          >
            <option value="">全部</option>
            <option value="yes">有元数据</option>
            <option value="no">无元数据</option>
          </select>
        </Row>

        <Row label="是否有艺术图">
          <select
            className={selectCls}
            value={draft.art}
            onChange={(e) => set({ art: e.target.value as AdvDraft["art"] })}
          >
            <option value="">全部</option>
            <option value="yes">有艺术图</option>
            <option value="no">无艺术图</option>
          </select>
        </Row>

        <Row label="上映年份">
          <select
            className="h-8 min-w-0 flex-1 rounded-md border border-border-subtle bg-sunken px-2.5 text-body text-primary outline-none focus:border-accent"
            value={draft.year}
            onChange={(e) => set({ year: e.target.value, yearFrom: "", yearTo: "" })}
          >
            <option value="">全部</option>
            {years.map((y) => (
              <option key={y} value={String(y)}>
                {y}
              </option>
            ))}
          </select>
          <span className="shrink-0 text-caption text-tertiary">或区间</span>
          <Input
            className="w-24 flex-none"
            inputMode="numeric"
            disabled={!!draft.year}
            value={draft.yearFrom}
            onChange={(e) => set({ yearFrom: e.target.value })}
            placeholder="从"
          />
          <span className="text-tertiary">-</span>
          <Input
            className="w-24 flex-none"
            inputMode="numeric"
            disabled={!!draft.year}
            value={draft.yearTo}
            onChange={(e) => set({ yearTo: e.target.value })}
            placeholder="到"
          />
        </Row>

        <Row label="文件状态">
          <select
            className={selectCls}
            value={draft.fileStatus}
            onChange={(e) => set({ fileStatus: e.target.value as AdvDraft["fileStatus"] })}
          >
            <option value="">全部</option>
            <option value="ok">正常</option>
            <option value="missing">文件缺失</option>
          </select>
        </Row>

        <Row label="排序字段">
          <select
            className="h-8 min-w-0 flex-1 rounded-md border border-border-subtle bg-sunken px-2.5 text-body text-primary outline-none focus:border-accent"
            value={draft.sortField}
            onChange={(e) => set({ sortField: e.target.value as SortField })}
          >
            {sortOptions.map((o) => (
              <option key={o.field} value={o.field}>
                {o.label}
              </option>
            ))}
          </select>
          <select
            className="h-8 w-24 flex-none rounded-md border border-border-subtle bg-sunken px-2.5 text-body text-primary outline-none focus:border-accent"
            value={draft.sortDir}
            onChange={(e) => set({ sortDir: e.target.value as "asc" | "desc" })}
          >
            <option value="desc">DESC</option>
            <option value="asc">ASC</option>
          </select>
        </Row>

        <Row label="类型匹配方式">
          <select
            className={selectCls}
            value={draft.typesMatchAll ? "and" : "or"}
            onChange={(e) => set({ typesMatchAll: e.target.value === "and" })}
          >
            <option value="or">任意 (OR)</option>
            <option value="and">全部 (AND)</option>
          </select>
        </Row>

        <div className="flex items-start gap-4">
          <div className="w-28 shrink-0 pt-1.5 text-body text-secondary">电影类型</div>
          <div className="flex min-w-0 flex-1 flex-col gap-3 rounded-lg border border-border-subtle bg-sunken/50 p-3">
            <SearchField
              value={typeQuery}
              onValueChange={setTypeQuery}
              placeholder={`搜索类型（共 ${allGenres.length} 个）`}
            />
            <div className="flex max-h-48 flex-wrap content-start gap-1.5 overflow-y-auto pr-1">
              {filteredGenres.map((g) => {
                const on = draft.types.includes(g.value);
                return (
                  <button
                    key={g.value}
                    type="button"
                    onClick={() => toggleType(g.value)}
                    className={cn(
                      "inline-flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-caption transition-colors",
                      on
                        ? "border-accent bg-accent-soft text-primary"
                        : "border-border-subtle bg-sunken text-secondary hover:border-border-strong hover:text-primary",
                    )}
                  >
                    <span>{g.label}</span>
                    <span className="tabular text-tertiary">{g.count}</span>
                  </button>
                );
              })}
              {allGenres.length === 0 && (
                <span className="py-1 text-caption text-tertiary">暂无类型数据</span>
              )}
              {allGenres.length > 0 && filteredGenres.length === 0 && (
                <span className="py-1 text-caption text-tertiary">没有匹配的类型</span>
              )}
            </div>
            <div className="text-caption text-tertiary">已选择：</div>
            <div className="flex flex-wrap items-center gap-1.5">
              {draft.types.map((slug) => {
                const label = allGenres.find((g) => g.value === slug)?.label ?? slug;
                return (
                  <span
                    key={slug}
                    className="inline-flex h-7 items-center gap-1 rounded-full bg-accent-soft px-2.5 text-caption text-primary"
                  >
                    {label}
                    <button
                      type="button"
                      aria-label={`移除类型 ${label}`}
                      className="rounded-full p-0.5 text-tertiary hover:bg-hover hover:text-primary"
                      onClick={() => toggleType(slug)}
                    >
                      <X className="size-3" />
                    </button>
                  </span>
                );
              })}
              {draft.types.length === 0 && <span className="text-caption text-tertiary">未选择类型</span>}
            </div>
          </div>
        </div>
      </form>
    </Dialog>
  );
}