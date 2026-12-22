import { ChevronLeft, ChevronRight } from "lucide-react";
import { cn } from "../lib/cn";
import { Button, IconButton } from "./button";

export interface PaginationProps {
  /** 当前页，从 1 开始 */
  page: number;
  pageCount: number;
  onPageChange: (page: number) => void;
  className?: string;
}

/** 页码列表：首尾页、当前页前后各 1 页，中间用省略号 */
function pageItems(page: number, count: number): (number | "gap")[] {
  const keep = new Set([1, count, page - 1, page, page + 1]);
  // 靠近两端时多显示一个，避免出现"1 … 3"这种只省略一页的情况
  if (page <= 3) keep.add(2).add(3).add(4);
  if (page >= count - 2)
    keep
      .add(count - 1)
      .add(count - 2)
      .add(count - 3);
  const pages = [...keep].filter((p) => p >= 1 && p <= count).sort((a, b) => a - b);
  const out: (number | "gap")[] = [];
  for (const p of pages) {
    const last = out[out.length - 1];
    if (typeof last === "number" && p - last > 1) out.push("gap");
    out.push(p);
  }
  return out;
}

export function Pagination({ page, pageCount, onPageChange, className }: PaginationProps) {
  if (pageCount <= 1) return null;
  const go = (p: number) => onPageChange(Math.max(1, Math.min(pageCount, p)));
  return (
    <nav aria-label="分页" className={cn("flex items-center justify-center gap-1", className)}>
      <IconButton size="sm" label="上一页" disabled={page <= 1} onClick={() => go(page - 1)}>
        <ChevronLeft />
      </IconButton>
      {pageItems(page, pageCount).map((p, i) =>
        p === "gap" ? (
          // biome-ignore lint/suspicious/noArrayIndexKey: 省略号没有自然的键
          <span key={`gap-${i}`} className="w-7 text-center text-caption text-tertiary">
            …
          </span>
        ) : (
          <Button
            key={p}
            size="sm"
            variant={p === page ? "secondary" : "ghost"}
            aria-current={p === page ? "page" : undefined}
            className="tabular min-w-7 px-1.5"
            onClick={() => go(p)}
          >
            {p}
          </Button>
        ),
      )}
      <IconButton size="sm" label="下一页" disabled={page >= pageCount} onClick={() => go(page + 1)}>
        <ChevronRight />
      </IconButton>
    </nav>
  );
}
