import {
  blurhashToDataUrl,
  CardFallback,
  Chip,
  ContextMenu,
  cn,
  formatBytes,
  formatRuntime,
  resolutionLabel,
} from "@cinebox/ui";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDown, ArrowUp, Check, Heart, Play, Star } from "lucide-react";
import { type MouseEvent, memo, type RefObject, useLayoutEffect, useState } from "react";
import { useMovieActions } from "../api/actions";
import { imageUrl } from "../api/client";
import { useMovieCard } from "../api/hooks";
import type { MovieCard, Sort, SortField } from "../api/types";
import { useSelection } from "../stores/selection";
import { useMovieMenu } from "./useMovieMenu";

/*
 * 列表视图（表格，适合整理）与横幅视图（背景图 + 简介，适合挑片）。两者都只渲染可见行。
 */

const LIST_ROW = 56;
const BANNER_ROW = 212;

interface Column {
  key: string;
  label: string;
  width: string;
  sort?: SortField;
  align?: "right";
}

const columns: Column[] = [
  { key: "title", label: "标题", width: "minmax(240px, 1fr)", sort: "title" },
  { key: "year", label: "年份", width: "64px", sort: "year", align: "right" },
  { key: "rating", label: "评分", width: "64px", sort: "rating", align: "right" },
  { key: "userRating", label: "用户评分", width: "156px", sort: "userRating", align: "right" },
  { key: "runtime", label: "时长", width: "96px", sort: "runtime", align: "right" },
  { key: "genres", label: "类型", width: "minmax(120px, 0.5fr)" },
  { key: "quality", label: "画质", width: "84px" },
  { key: "size", label: "大小", width: "84px", sort: "size", align: "right" },
  { key: "added", label: "添加时间", width: "104px", sort: "added", align: "right" },
  { key: "state", label: "", width: "52px" },
];
const template = columns.map((c) => c.width).join(" ");

function useOffset(ref: RefObject<HTMLDivElement | null>, scrollRef: RefObject<HTMLElement | null>) {
  const [offset, setOffset] = useState(0);
  useLayoutEffect(() => {
    if (ref.current && scrollRef.current) {
      const g = ref.current.getBoundingClientRect().top;
      const s = scrollRef.current.getBoundingClientRect().top;
      setOffset(g - s + scrollRef.current.scrollTop);
    }
  });
  return offset;
}

function useRowSelection(movie: MovieCard | undefined) {
  const selected = useSelection((s) => !!movie && s.ids.has(movie.id));
  const selecting = useSelection((s) => s.ids.size > 0);
  const toggle = useSelection((s) => s.toggle);
  const range = useSelection((s) => s.range);
  const onClick = (e: MouseEvent, open: () => void) => {
    if (!movie) return;
    if (e.shiftKey) range(movie.id);
    else if (e.ctrlKey || e.metaKey || selecting) toggle(movie.id);
    else open();
  };
  return { selected, onClick };
}

// ───────────────────────── 列表 ─────────────────────────

export function MovieTable({
  ids,
  scrollRef,
  sort,
  onSortChange,
}: {
  ids: number[];
  scrollRef: RefObject<HTMLElement | null>;
  sort: Sort;
  onSortChange: (s: Sort) => void;
}) {
  const ref = { current: null as HTMLDivElement | null };
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  ref.current = el;
  const offset = useOffset(ref, scrollRef);
  const v = useVirtualizer({
    count: ids.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => LIST_ROW,
    overscan: 12,
    scrollMargin: offset,
  });
  return (
    <div className="px-8">
      <div
        className="sticky top-[var(--movies-header-h,0px)] z-10 grid h-9 items-center gap-3 border-b border-border-subtle bg-base px-3 text-caption text-tertiary"
        style={{ gridTemplateColumns: template }}
      >
        {columns.map((c) => {
          const active = c.sort && sort.field === c.sort;
          return (
            <button
              key={c.key}
              type="button"
              disabled={!c.sort}
              onClick={() =>
                c.sort &&
                onSortChange({
                  field: c.sort,
                  dir: active ? (sort.dir === "asc" ? "desc" : "asc") : c.sort === "title" ? "asc" : "desc",
                })
              }
              className={cn(
                "flex items-center gap-1 truncate",
                c.align === "right" && "justify-end",
                c.sort && "hover:text-primary",
                active && "text-primary",
              )}
            >
              {c.label}
              {active &&
                (sort.dir === "asc" ? <ArrowUp className="size-3" /> : <ArrowDown className="size-3" />)}
            </button>
          );
        })}
      </div>
      <div ref={setEl} style={{ height: v.getTotalSize(), position: "relative" }}>
        {v.getVirtualItems().map((r) => (
          <div
            key={r.key}
            className="absolute inset-x-0"
            style={{
              top: 0,
              height: LIST_ROW,
              transform: `translateY(${r.start - v.options.scrollMargin}px)`,
            }}
          >
            <TableRow id={ids[r.index] as number} />
          </div>
        ))}
      </div>
    </div>
  );
}

const TableRow = memo(function TableRow({ id }: { id: number }) {
  const { data: m } = useMovieCard(id);
  const actions = useMovieActions();
  const { selected, onClick } = useRowSelection(m ?? undefined);
  const menu = useMovieMenu(m, true);
  if (!m) return <div className="h-full border-b border-border-subtle/50" />;
  return (
    <>
      <ContextMenu items={menu.items}>
        <div
          role="button"
          tabIndex={0}
          aria-pressed={selected || undefined}
          onClick={(e) => onClick(e, () => actions.open(m.id))}
          onKeyDown={(e) => e.key === "Enter" && actions.open(m.id)}
          className={cn(
            "group grid h-full cursor-default items-center gap-3 rounded-md border-b border-border-subtle/50 px-3 text-body outline-none transition-colors",
            "hover:bg-hover focus-visible:bg-hover",
            selected && "bg-accent-soft hover:bg-accent-soft",
            m.offline && "opacity-55",
          )}
          style={{ gridTemplateColumns: template }}
        >
          <div className="flex min-w-0 items-center gap-3">
            <div
              className="relative h-10 w-[27px] shrink-0 overflow-hidden rounded-sm bg-raised"
              style={{ backgroundColor: m.poster?.color }}
            >
              {m.poster ? (
                <img
                  src={imageUrl(m.poster.id, 200)}
                  alt=""
                  loading="lazy"
                  className="size-full object-cover"
                />
              ) : (
                <CardFallback title={m.title} variant="initials" className="[&_span]:text-micro" />
              )}
            </div>
            <div className="min-w-0">
              <div className="truncate font-medium text-primary">{m.title}</div>
              {m.originalTitle && (
                <div className="truncate text-caption text-tertiary">{m.originalTitle}</div>
              )}
            </div>
          </div>
          <span className="tabular text-right text-secondary">{m.year ?? "—"}</span>
          <span className="tabular flex items-center justify-end gap-1 text-secondary">
            {m.rating != null ? (
              <>
                <Star className="size-3 fill-rating text-rating" />
                {m.rating.toFixed(1)}
              </>
            ) : (
              "—"
            )}
          </span>
          <span
            className="flex items-center justify-end"
            onClick={(e) => e.stopPropagation()}
            title={m.userRating != null ? `用户评分 ${m.userRating}/10` : "点击星星评分"}
          >
            <UserRatingStars value={m.userRating} onChange={(r) => actions.setRating(m.id, r)} />
          </span>
          <span className="tabular text-right text-secondary">
            {m.runtimeMin ? formatRuntime(m.runtimeMin) : "—"}
          </span>
          <span className="truncate text-caption text-secondary">{m.genres.slice(0, 3).join(" / ")}</span>
          <span className="flex gap-1 text-micro text-secondary">
            {m.resolution ? (
              <span className="rounded-sm border border-border-strong px-1">
                {resolutionLabel(m.resolution)}
              </span>
            ) : (
              "—"
            )}
            {m.hdr && (
              <span className="rounded-sm border border-border-strong px-1">
                {m.hdr === "DV" ? "DV" : "HDR"}
              </span>
            )}
          </span>
          <span className="tabular text-right text-caption text-secondary">
            {m.totalSize ? formatBytes(m.totalSize) : "—"}
          </span>
          <span className="tabular text-right text-caption text-tertiary">
            {new Date(m.addedAt).toLocaleDateString()}
          </span>
          <span className="flex items-center justify-end gap-1.5">
            {m.favorite && <Heart className="size-3.5 fill-accent text-accent" />}
            {m.played && <Check className="size-3.5 text-accent" strokeWidth={3} />}
            <button
              type="button"
              aria-label="播放"
              onClick={(e) => {
                e.stopPropagation();
                actions.play(m);
              }}
              className="hidden size-6 items-center justify-center rounded-full bg-accent text-accent-contrast group-hover:flex"
            >
              <Play className="size-3 fill-current" />
            </button>
          </span>
        </div>
      </ContextMenu>
      {menu.dialogs}
    </>
  );
});

/** 列表内的用户评分：10 颗星，每颗 1 分，点击已选分数可清除 */
function UserRatingStars({ value, onChange }: { value: number | null; onChange: (v: number | null) => void }) {
  const [hover, setHover] = useState<number | null>(null);
  const shown = hover ?? value ?? 0;
  return (
    <span
      className="flex items-center justify-end"
      role="radiogroup"
      aria-label="用户评分"
      onMouseLeave={() => setHover(null)}
    >
      {Array.from({ length: 10 }, (_, i) => i + 1).map((n) => (
        <button
          key={n}
          type="button"
          role="radio"
          aria-checked={value === n}
          aria-label={`${n} 分`}
          className="rounded-sm p-[1px] leading-none transition-transform hover:scale-110"
          onMouseEnter={() => setHover(n)}
          onFocus={() => setHover(n)}
          onBlur={() => setHover(null)}
          onKeyDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            e.stopPropagation();
            onChange(value === n ? null : n);
          }}
        >
          <Star
            className={cn(
              "size-3",
              shown >= n ? "fill-rating text-rating" : "text-border-strong",
            )}
          />
        </button>
      ))}
    </span>
  );
}

// ───────────────────────── 横幅 ─────────────────────────

export function MovieBanners({
  ids,
  scrollRef,
}: {
  ids: number[];
  scrollRef: RefObject<HTMLElement | null>;
}) {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  const offset = useOffset({ current: el }, scrollRef);
  const v = useVirtualizer({
    count: ids.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => BANNER_ROW,
    overscan: 3,
    scrollMargin: offset,
  });
  return (
    <div ref={setEl} className="px-8" style={{ height: v.getTotalSize(), position: "relative" }}>
      {v.getVirtualItems().map((r) => (
        <div
          key={r.key}
          className="absolute inset-x-8"
          style={{
            top: 0,
            height: BANNER_ROW - 16,
            transform: `translateY(${r.start - v.options.scrollMargin}px)`,
          }}
        >
          <BannerRow id={ids[r.index] as number} />
        </div>
      ))}
    </div>
  );
}

const BannerRow = memo(function BannerRow({ id }: { id: number }) {
  const { data: m } = useMovieCard(id);
  const actions = useMovieActions();
  const { selected, onClick } = useRowSelection(m ?? undefined);
  const menu = useMovieMenu(m, true);
  if (!m) return <div className="h-full rounded-lg bg-raised" />;
  const bd = m.backdrop ?? m.poster;
  const tint = m.poster?.color ?? "#2a2f3a";
  return (
    <>
      <ContextMenu items={menu.items}>
        <div
          role="button"
          tabIndex={0}
          aria-pressed={selected || undefined}
          onClick={(e) => onClick(e, () => actions.open(m.id))}
          onKeyDown={(e) => e.key === "Enter" && actions.open(m.id)}
          className={cn(
            "group relative flex h-full cursor-default overflow-hidden rounded-lg border border-border-subtle bg-raised outline-none",
            "transition-[border-color,box-shadow] hover:border-border-strong focus-visible:shadow-[0_0_0_2px_var(--accent)]",
            selected && "shadow-[0_0_0_2px_var(--accent)]",
            m.offline && "opacity-60",
          )}
          style={{
            background: `linear-gradient(90deg, color-mix(in srgb, ${tint} 35%, var(--bg-raised)) 0%, var(--bg-raised) 55%)`,
          }}
        >
          {bd && (
            <div className="absolute inset-y-0 right-0 w-[55%]">
              <img
                src={imageUrl(bd.id, 1280)}
                alt=""
                loading="lazy"
                className="size-full object-cover opacity-70 transition-transform duration-(--motion-slow) group-hover:scale-[1.03]"
                style={{
                  backgroundImage: bd.blurhash ? `url(${blurhashToDataUrl(bd.blurhash)})` : undefined,
                  backgroundSize: "cover",
                }}
              />
              <div className="absolute inset-0 bg-[linear-gradient(90deg,var(--bg-raised)_0%,transparent_60%)]" />
            </div>
          )}
          <div className="relative flex min-w-0 gap-5 p-4">
            <div
              className="relative h-full shrink-0 overflow-hidden rounded-md shadow-[0_8px_24px_rgb(0_0_0/0.4)]"
              style={{ aspectRatio: "2 / 3", backgroundColor: m.poster?.color }}
            >
              {m.poster ? (
                <img
                  src={imageUrl(m.poster.id, 400)}
                  alt={m.title}
                  loading="lazy"
                  className="size-full object-cover"
                />
              ) : (
                <CardFallback title={m.title} subtitle={m.year?.toString()} />
              )}
            </div>
            <div className="flex min-w-0 max-w-xl flex-col gap-2 py-1">
              <div className="flex items-baseline gap-2">
                <span className="truncate text-title-lg">{m.title}</span>
                {m.played && <Check className="size-4 shrink-0 text-accent" strokeWidth={3} />}
                {m.favorite && <Heart className="size-4 shrink-0 fill-accent text-accent" />}
              </div>
              <div className="tabular flex flex-wrap items-center gap-x-2 text-caption text-secondary">
                {m.rating != null && (
                  <span className="flex items-center gap-1 font-semibold text-primary">
                    <Star className="size-3.5 fill-rating text-rating" />
                    {m.rating.toFixed(1)}
                  </span>
                )}
                {[
                  m.originalTitle,
                  m.year,
                  m.runtimeMin && formatRuntime(m.runtimeMin),
                  resolutionLabel(m.resolution ?? undefined),
                ]
                  .filter(Boolean)
                  .map((x, i) => (
                    // biome-ignore lint/suspicious/noArrayIndexKey: 顺序固定
                    <span key={i}>
                      {(i > 0 || m.rating != null) && <span className="mr-2 text-tertiary">·</span>}
                      {x}
                    </span>
                  ))}
              </div>
              {m.genres.length > 0 && (
                <div className="flex gap-1">
                  {m.genres.slice(0, 4).map((g) => (
                    <Chip key={g} tone="outline" className="h-5 px-2 text-micro">
                      {g}
                    </Chip>
                  ))}
                </div>
              )}
              <p className="line-clamp-3 text-body text-secondary">{m.overview ?? "暂无简介。"}</p>
            </div>
          </div>
          <button
            type="button"
            aria-label="播放"
            onClick={(e) => {
              e.stopPropagation();
              actions.play(m);
            }}
            className="absolute right-5 bottom-5 flex size-11 items-center justify-center rounded-full bg-white/95 text-black opacity-0 shadow-[0_4px_16px_rgb(0_0_0/0.4)] transition-[opacity,transform] group-hover:opacity-100 hover:scale-105"
          >
            <Play className="size-5 fill-current" />
          </button>
        </div>
      </ContextMenu>
      {menu.dialogs}
    </>
  );
});
