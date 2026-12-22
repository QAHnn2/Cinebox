import { Button, Chip, cn, DropdownMenu, type MenuEntry } from "@cinebox/ui";
import * as Popover from "@radix-ui/react-dialog";
import { ArrowDownWideNarrow, ArrowUpNarrowWide, Check, ChevronDown, Search, X } from "lucide-react";
import { type ReactNode, useState } from "react";
import type { Facets, FacetValue, Sort, SortField } from "../api/types";

/*
 * 筛选条：每个维度一个下拉；已生效的条件以胶囊显示，点 × 移除。
 * 规范见 docs/02-交互与视觉设计.md §4.6。
 */

export interface MovieFilterState {
  genres: string[];
  /** 多类型匹配方式：any 任意一个 / all 全部命中，默认 all（旧行为）；高级搜索显式写入 */
  genreMatch?: "any" | "all";
  tags: string[];
  /** 多标签匹配方式：any 任意一个 / all 全部命中，默认 any */
  tagMatch?: "any" | "all";
  countries: string[];
  decades: string[];
  resolution?: number;
  ratingMin?: number;
  ratingMax?: number;
  /** 演员姓名（模糊匹配） */
  actor?: string;
  /** 上映年份区间 */
  yearFrom?: number;
  yearTo?: number;
  /** 是否有元数据（刮削成功） */
  hasMetadata?: boolean;
  /** 是否有艺术图（海报） */
  hasPoster?: boolean;
  /** 文件状态 */
  fileStatus?: "ok" | "missing";
  played?: boolean;
  favorite?: boolean;
  offline?: boolean;
  /** 刮削状态，可多选：none / success / failed */
  scrape?: string[];
}

export const emptyFilter: MovieFilterState = { genres: [], tags: [], countries: [], decades: [] };

export function isEmptyFilter(f: MovieFilterState) {
  return (
    !f.genres.length &&
    !f.tags.length &&
    !f.countries.length &&
    !f.decades.length &&
    f.resolution === undefined &&
    f.ratingMin === undefined &&
    f.ratingMax === undefined &&
    !f.actor?.trim() &&
    f.yearFrom === undefined &&
    f.yearTo === undefined &&
    f.hasMetadata === undefined &&
    f.hasPoster === undefined &&
    !f.fileStatus &&
    f.played === undefined &&
    f.favorite === undefined &&
    f.offline === undefined &&
    !f.scrape?.length
  );
}

export const sortOptions: { field: SortField; label: string; defaultDir: "asc" | "desc" }[] = [
  { field: "added", label: "添加时间", defaultDir: "desc" },
  { field: "title", label: "标题", defaultDir: "asc" },
  { field: "year", label: "上映时间", defaultDir: "desc" },
  { field: "rating", label: "评分", defaultDir: "desc" },
  { field: "userRating", label: "我的评分", defaultDir: "desc" },
  { field: "runtime", label: "时长", defaultDir: "desc" },
  { field: "lastPlayed", label: "最近播放", defaultDir: "desc" },
  { field: "playCount", label: "播放次数", defaultDir: "desc" },
  { field: "size", label: "文件大小", defaultDir: "desc" },
];

/** 多选面板：带搜索（选项多时） */
function MultiSelect({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: FacetValue[];
  value: string[];
  onChange: (v: string[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const shown = q ? options.filter((o) => o.label.toLowerCase().includes(q.toLowerCase())) : options;
  if (options.length === 0) return null;
  return (
    <FilterPopover
      open={open}
      onOpenChange={setOpen}
      trigger={
        <TriggerButton active={value.length > 0}>
          {label}
          {value.length > 0 && <span className="tabular text-accent">{value.length}</span>}
        </TriggerButton>
      }
    >
      {options.length > 10 && (
        <div className="flex items-center gap-2 border-b border-border-subtle px-2.5 pb-2">
          <Search className="size-3.5 text-tertiary" />
          <input
            // biome-ignore lint/a11y/noAutofocus: 打开面板后直接输入
            autoFocus
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder={`搜索${label}`}
            className="h-7 flex-1 bg-transparent text-body outline-none placeholder:text-tertiary"
          />
        </div>
      )}
      <div className="max-h-72 overflow-y-auto p-1">
        {shown.map((o) => {
          const on = value.includes(o.value);
          return (
            <button
              key={o.value}
              type="button"
              onClick={() => onChange(on ? value.filter((v) => v !== o.value) : [...value, o.value])}
              className="flex h-8 w-full items-center gap-2.5 rounded-md px-2 text-left text-body hover:bg-hover"
            >
              <span
                className={cn(
                  "flex size-4 items-center justify-center rounded-sm border",
                  on ? "border-accent bg-accent text-accent-contrast" : "border-border-strong",
                )}
              >
                {on && <Check className="size-3" strokeWidth={3} />}
              </span>
              <span className="flex-1 truncate">{o.label}</span>
              <span className="tabular text-caption text-tertiary">{o.count}</span>
            </button>
          );
        })}
        {shown.length === 0 && <div className="px-2 py-3 text-caption text-tertiary">没有匹配的选项</div>}
      </div>
      {value.length > 0 && (
        <div className="border-t border-border-subtle p-1">
          <button
            type="button"
            onClick={() => onChange([])}
            className="h-7 w-full rounded-md text-caption text-secondary hover:bg-hover"
          >
            清除{label}
          </button>
        </div>
      )}
    </FilterPopover>
  );
}

/** 用 Radix Dialog 的非模态形态做轻量弹出面板，跟随触发按钮定位 */
function FilterPopover({
  open,
  onOpenChange,
  trigger,
  children,
}: {
  open: boolean;
  onOpenChange: (v: boolean) => void;
  trigger: ReactNode;
  children: ReactNode;
}) {
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  return (
    <Popover.Root open={open} onOpenChange={onOpenChange} modal={false}>
      <Popover.Trigger
        asChild
        onClick={(e) => setAnchor((e.currentTarget as HTMLElement).getBoundingClientRect())}
      >
        {trigger}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          aria-describedby={undefined}
          onInteractOutside={() => onOpenChange(false)}
          className="fixed z-50 w-60 overflow-hidden rounded-lg border border-border-subtle bg-overlay pt-2 shadow-overlay outline-none animate-[cbx-pop-in_var(--motion-base)_var(--ease-standard)]"
          style={
            anchor
              ? { top: anchor.bottom + 6, left: Math.min(anchor.left, window.innerWidth - 250) }
              : undefined
          }
        >
          <Popover.Title className="sr-only">筛选</Popover.Title>
          {children}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function TriggerButton({
  active,
  children,
  ...props
}: { active?: boolean; children: ReactNode } & React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      {...props}
      className={cn(
        "inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-caption font-medium transition-colors duration-(--motion-fast)",
        active
          ? "border-accent/40 bg-accent-soft text-primary"
          : "border-border-subtle text-secondary hover:bg-hover hover:text-primary",
      )}
    >
      {children}
      <ChevronDown className="size-3.5 opacity-60" />
    </button>
  );
}

export function FilterBar({
  facets,
  value,
  onChange,
  sort,
  onSortChange,
}: {
  facets?: Facets;
  value: MovieFilterState;
  onChange: (v: MovieFilterState) => void;
  sort: Sort;
  onSortChange: (s: Sort) => void;
}) {
  const set = (patch: Partial<MovieFilterState>) => onChange({ ...value, ...patch });
  const label = (opts: FacetValue[] | undefined, v: string) => opts?.find((o) => o.value === v)?.label ?? v;

  const statusItems: MenuEntry[] = [
    { id: "lbl", type: "label", label: "观看状态" },
    {
      id: "unplayed",
      type: "checkbox",
      label: "未看过",
      checked: value.played === false,
      onCheckedChange: (c) => set({ played: c ? false : undefined }),
    },
    {
      id: "played",
      type: "checkbox",
      label: "看过",
      checked: value.played === true,
      onCheckedChange: (c) => set({ played: c ? true : undefined }),
    },
    { id: "s", type: "separator" },
    {
      id: "fav",
      type: "checkbox",
      label: "收藏",
      checked: value.favorite === true,
      onCheckedChange: (c) => set({ favorite: c ? true : undefined }),
    },
    {
      id: "off",
      type: "checkbox",
      label: "离线",
      checked: value.offline === true,
      onCheckedChange: (c) => set({ offline: c ? true : undefined }),
    },
    { id: "s2", type: "separator" },
    { id: "lbl2", type: "label", label: "刮削状态" },
    ...[
      ["none", "未刮削"],
      ["success", "已刮削"],
      ["failed", "刮削失败"],
    ].map(([v, l]): MenuEntry => {
      const cur = value.scrape ?? [];
      const n = facets?.scrape.find((x) => x.value === v)?.count;
      return {
        id: `sc-${v}`,
        type: "checkbox",
        label: n != null ? `${l}（${n}）` : (l as string),
        checked: cur.includes(v as string),
        onCheckedChange: (c) => {
          const next = c ? [...cur, v as string] : cur.filter((x) => x !== v);
          set({ scrape: next.length ? next : undefined });
        },
      };
    }),
  ];
  const ratingItems: MenuEntry[] = [
    { id: "lbl", type: "label", label: "最低评分" },
    ...[9, 8, 7, 6].map(
      (r): MenuEntry => ({
        id: `r${r}`,
        type: "checkbox",
        label: `${r} 分以上`,
        checked: value.ratingMin === r,
        onCheckedChange: (c) => set({ ratingMin: c ? r : undefined }),
      }),
    ),
  ];
  const resItems: MenuEntry[] = [
    { id: "lbl", type: "label", label: "最低画质" },
    ...[
      [2160, "4K"],
      [1080, "1080p"],
      [720, "720p"],
    ].map(
      ([h, l]): MenuEntry => ({
        id: `h${h}`,
        type: "checkbox",
        label: `${l} 及以上`,
        checked: value.resolution === h,
        onCheckedChange: (c) => set({ resolution: c ? (h as number) : undefined }),
      }),
    ),
  ];

  const sortMeta = sortOptions.find((o) => o.field === sort.field) ?? sortOptions[0];
  const sortItems: MenuEntry[] = [
    { id: "lbl", type: "label", label: "排序方式" },
    ...sortOptions.map(
      (o): MenuEntry => ({
        id: o.field,
        type: "checkbox",
        label: o.label,
        checked: sort.field === o.field,
        onCheckedChange: () => onSortChange({ field: o.field, dir: o.defaultDir }),
      }),
    ),
    { id: "s", type: "separator" },
    { id: "random", label: "随机打乱", onSelect: () => onSortChange({ field: "random", dir: "desc" }) },
  ];

  const chips: { key: string; text: string; remove: () => void }[] = [
    ...value.genres.map((g) => ({
      key: `g${g}`,
      text: label(facets?.genres, g),
      remove: () => set({ genres: value.genres.filter((x) => x !== g) }),
    })),
    ...value.decades.map((d) => ({
      key: `d${d}`,
      text: label(facets?.decades, d),
      remove: () => set({ decades: value.decades.filter((x) => x !== d) }),
    })),
    ...value.countries.map((c) => ({
      key: `c${c}`,
      text: c,
      remove: () => set({ countries: value.countries.filter((x) => x !== c) }),
    })),
        ...(value.ratingMin !== undefined || value.ratingMax !== undefined
      ? [
          {
            key: "r",
            text:
              value.ratingMin !== undefined && value.ratingMax !== undefined
                ? `评分 ${value.ratingMin}–${value.ratingMax}`
                : value.ratingMin !== undefined
                  ? `评分 ≥ ${value.ratingMin}`
                  : `评分 ≤ ${value.ratingMax}`,
            remove: () => set({ ratingMin: undefined, ratingMax: undefined }),
          },
        ]
      : []),
    ...(value.actor?.trim()
      ? [{ key: "actor", text: `演员：${value.actor.trim()}`, remove: () => set({ actor: undefined }) }]
      : []),
    ...(value.yearFrom !== undefined && value.yearTo !== undefined && value.yearFrom === value.yearTo
      ? [{ key: "year", text: `年份：${value.yearFrom}`, remove: () => set({ yearFrom: undefined, yearTo: undefined }) }]
      : []),
    ...(value.yearFrom !== undefined && value.yearFrom !== value.yearTo
      ? [{ key: "yf", text: `年份 ≥ ${value.yearFrom}`, remove: () => set({ yearFrom: undefined }) }]
      : []),
    ...(value.yearTo !== undefined && value.yearFrom !== value.yearTo
      ? [{ key: "yt", text: `年份 ≤ ${value.yearTo}`, remove: () => set({ yearTo: undefined }) }]
      : []),
    ...(value.hasMetadata !== undefined
      ? [
          {
            key: "meta",
            text: value.hasMetadata ? "有元数据" : "无元数据",
            remove: () => set({ hasMetadata: undefined }),
          },
        ]
      : []),
    ...(value.hasPoster !== undefined
      ? [
          {
            key: "poster",
            text: value.hasPoster ? "有艺术图" : "无艺术图",
            remove: () => set({ hasPoster: undefined }),
          },
        ]
      : []),
    ...(value.fileStatus
      ? [
          {
            key: "fs",
            text: value.fileStatus === "ok" ? "文件正常" : "文件缺失",
            remove: () => set({ fileStatus: undefined }),
          },
        ]
      : []),
    ...(value.tags.length > 1 && value.tagMatch === "all"
      ? [{ key: "tagm", text: "标签：全部匹配", remove: () => set({ tagMatch: undefined }) }]
      : []),
    ...(value.genres.length > 1 && value.genreMatch === "any"
      ? [{ key: "genrem", text: "类型：任意匹配", remove: () => set({ genreMatch: undefined }) }]
      : []),
    ...(value.resolution !== undefined
      ? [
          {
            key: "h",
            text: `${value.resolution >= 2160 ? "4K" : `${value.resolution}p`} 及以上`,
            remove: () => set({ resolution: undefined }),
          },
        ]
      : []),
    ...(value.played !== undefined
      ? [{ key: "p", text: value.played ? "看过" : "未看过", remove: () => set({ played: undefined }) }]
      : []),
    ...(value.favorite ? [{ key: "f", text: "收藏", remove: () => set({ favorite: undefined }) }] : []),
    ...(value.offline ? [{ key: "o", text: "离线", remove: () => set({ offline: undefined }) }] : []),
    ...(value.scrape ?? []).map((v) => ({
      key: `sc${v}`,
      text: ({ none: "未刮削", success: "已刮削", failed: "刮削失败" } as Record<string, string>)[v] ?? v,
      remove: () => {
        const next = (value.scrape ?? []).filter((x) => x !== v);
        set({ scrape: next.length ? next : undefined });
      },
    })),
  ];

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <MultiSelect
          label="类型"
          options={facets?.genres ?? []}
          value={value.genres}
          onChange={(genres) => set({ genres })}
        />
        <MultiSelect
          label="年代"
          options={facets?.decades ?? []}
          value={value.decades}
          onChange={(decades) => set({ decades })}
        />
        <MultiSelect
          label="国家地区"
          options={facets?.countries ?? []}
          value={value.countries}
          onChange={(countries) => set({ countries })}
        />
        <DropdownMenu
          trigger={<TriggerButton active={value.ratingMin !== undefined}>评分</TriggerButton>}
          items={ratingItems}
        />
        <DropdownMenu
          trigger={<TriggerButton active={value.resolution !== undefined}>画质</TriggerButton>}
          items={resItems}
        />
        <DropdownMenu
          trigger={
            <TriggerButton
              active={
                value.played !== undefined || !!value.favorite || !!value.offline || !!value.scrape?.length
              }
            >
              状态
            </TriggerButton>
          }
          items={statusItems}
        />

        <div className="ml-auto flex items-center gap-1">
          <DropdownMenu
            align="end"
            trigger={
              <Button variant="ghost" size="sm" className="text-caption">
                {sort.field === "random" ? "随机" : sortMeta?.label}
                <ChevronDown className="!size-3.5 opacity-60" />
              </Button>
            }
            items={sortItems}
          />
          {sort.field !== "random" && (
            <Button
              variant="ghost"
              size="sm"
              className="w-7 px-0"
              aria-label={sort.dir === "asc" ? "升序" : "降序"}
              title={sort.dir === "asc" ? "升序" : "降序"}
              onClick={() => onSortChange({ ...sort, dir: sort.dir === "asc" ? "desc" : "asc" })}
            >
              {sort.dir === "asc" ? <ArrowUpNarrowWide /> : <ArrowDownWideNarrow />}
            </Button>
          )}
        </div>
      </div>
      {chips.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5">
          {chips.map((c) => (
            <Chip key={c.key} tone="accent" onRemove={c.remove}>
              {c.text}
            </Chip>
          ))}
          <button
            type="button"
            onClick={() => onChange(emptyFilter)}
            className="ml-1 inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-caption text-secondary hover:bg-hover hover:text-primary"
          >
            <X className="size-3" /> 清除全部
          </button>
        </div>
      )}
    </div>
  );
}

/** 筛选状态 → 后端 Filter */
export function toBackendFilter(f: MovieFilterState, libraryId?: number) {
  const all = [];
  if (f.genres.length) all.push({ field: "genre", op: f.genreMatch === "any" ? "in" : "all", value: f.genres });
  if (f.tags.length) all.push({ field: "tag", op: f.tagMatch === "all" ? "all" : "in", value: f.tags });
  if (f.countries.length) all.push({ field: "country", op: "in", value: f.countries });
  if (f.ratingMin !== undefined) all.push({ field: "rating", op: ">=", value: f.ratingMin });
  if (f.ratingMax !== undefined) all.push({ field: "rating", op: "<=", value: f.ratingMax });
  if (f.actor?.trim()) all.push({ field: "actorName", op: "match", value: f.actor.trim() });
  if (f.yearFrom !== undefined) all.push({ field: "year", op: ">=", value: f.yearFrom });
  if (f.yearTo !== undefined) all.push({ field: "year", op: "<=", value: f.yearTo });
  if (f.hasMetadata !== undefined) all.push({ field: "hasMetadata", op: "=", value: f.hasMetadata });
  if (f.hasPoster !== undefined) all.push({ field: "hasPoster", op: "=", value: f.hasPoster });
  if (f.fileStatus) all.push({ field: "fileStatus", op: "=", value: f.fileStatus });
  if (f.resolution !== undefined) all.push({ field: "resolution", op: ">=", value: f.resolution });
  if (f.played !== undefined) all.push({ field: "played", op: "=", value: f.played });
  if (f.favorite !== undefined) all.push({ field: "favorite", op: "=", value: f.favorite });
  if (f.offline !== undefined) all.push({ field: "offline", op: "=", value: f.offline });
  if (f.scrape?.length) all.push({ field: "scrapeState", op: "in", value: f.scrape });
  const any = f.decades.map((d) => ({ field: "decade", op: "=", value: Number(d) }));
  return { all, any, libraryId: libraryId ?? null };
}
