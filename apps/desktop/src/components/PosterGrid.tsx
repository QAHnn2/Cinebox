import { findTemplate, footerHeight } from "@cinebox/card-engine";
import { useVirtualizer } from "@tanstack/react-virtual";
import { type RefObject, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { usePrefetchCards } from "../api/hooks";
import { useUi } from "../stores/ui";
import { LazyPosterCard } from "./MovieCard";

/*
 * 虚拟海报墙：只渲染可见行 + 上下缓冲行。
 * 列数由容器宽度和卡片宽度算出，卡片在列宽内等比伸展，两侧不留空洞。
 * 键盘方向键在网格中移动焦点（docs/02-交互与视觉设计.md §5.1）。
 */

const GAP_X = 20;
const GAP_Y = 28;

interface Props {
  ids: number[];
  cardWidth: number;
  scrollRef: RefObject<HTMLElement | null>;
  /** 网格上方内容（页头、筛选条）的高度，虚拟列表据此计算偏移 */
  paddingX?: number;
}

function useWidth(ref: RefObject<HTMLElement | null>) {
  const [w, setW] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => e && setW(e.contentRect.width));
    ro.observe(el);
    setW(el.clientWidth);
    return () => ro.disconnect();
  }, [ref]);
  return w;
}

export function PosterGrid({ ids, cardWidth, scrollRef, paddingX = 32 }: Props) {
  const gridRef = useRef<HTMLDivElement>(null);
  // 海报下方文字区的高度取决于所选卡片模板
  const FOOTER_H = footerHeight(findTemplate(useUi((s) => s.cardTemplate)));
  const width = useWidth(gridRef);
  const inner = Math.max(0, width - paddingX * 2);
  const cols = Math.max(1, Math.floor((inner + GAP_X) / (cardWidth + GAP_X)));
  const colW = cols > 0 ? (inner - GAP_X * (cols - 1)) / cols : cardWidth;
  const rowH = colW * 1.5 + FOOTER_H + GAP_Y;
  const rows = Math.ceil(ids.length / cols);

  const [offset, setOffset] = useState(0);
  useLayoutEffect(() => {
    if (gridRef.current && scrollRef.current) {
      const g = gridRef.current.getBoundingClientRect().top;
      const s = scrollRef.current.getBoundingClientRect().top;
      setOffset(g - s + scrollRef.current.scrollTop);
    }
  });

  const v = useVirtualizer({
    count: rows,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowH,
    overscan: 3,
    scrollMargin: offset,
  });
  // 卡片宽度变化时行高变了，需要重新测量
  // biome-ignore lint/correctness/useExhaustiveDependencies: rowH 变化即重算
  useEffect(() => v.measure(), [rowH]);

  const items = v.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items[items.length - 1]?.index ?? 0;
  // 预取可见区下方再两屏
  const prefetch = useMemo(() => ids.slice((last + 1) * cols, (last + 1 + 8) * cols), [ids, last, cols]);
  usePrefetchCards(prefetch);

  const onKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    const idAttr = target.closest("[data-index]")?.getAttribute("data-index");
    if (idAttr == null) return;
    const i = Number(idAttr);
    const delta = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols }[e.key];
    if (delta === undefined) return;
    e.preventDefault();
    const next = Math.min(ids.length - 1, Math.max(0, i + delta));
    const row = Math.floor(next / cols);
    v.scrollToIndex(row, { align: "auto" });
    requestAnimationFrame(() => {
      const el = gridRef.current?.querySelector<HTMLElement>(`[data-index="${next}"] [role="button"]`);
      el?.focus({ preventScroll: true });
    });
  };

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: 网格内的方向键导航，焦点在卡片上
    <div ref={gridRef} onKeyDown={onKeyDown} style={{ paddingLeft: paddingX, paddingRight: paddingX }}>
      <div style={{ height: v.getTotalSize(), position: "relative" }}>
        {items.map((row) => (
          <div
            key={row.key}
            className="absolute inset-x-0 grid"
            style={{
              top: 0,
              transform: `translateY(${row.start - v.options.scrollMargin}px)`,
              gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`,
              columnGap: GAP_X,
              height: rowH - GAP_Y,
            }}
          >
            {ids.slice(row.index * cols, row.index * cols + cols).map((id, j) => (
              <div key={id} data-index={row.index * cols + j} className="[contain:layout_paint]">
                <LazyPosterCard id={id} width={Math.round(colW)} />
              </div>
            ))}
          </div>
        ))}
      </div>
      <span className="sr-only">
        第 {first + 1}–{last + 1} 行，共 {rows} 行
      </span>
    </div>
  );
}
