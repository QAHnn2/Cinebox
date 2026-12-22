import { cn } from "@cinebox/ui";
import { ChevronDown, ChevronUp, GripVertical } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

/*
 * 可拖动排序的列表。用指针事件实现：Windows 上 Tauri 开启了系统文件拖放后，
 * 网页内的 HTML5 拖放不可用。按住左侧把手拖动；也可以用上下箭头按钮（键盘可达）。
 */
export function ReorderList<T>({
  items,
  getKey,
  onReorder,
  render,
}: {
  items: T[];
  getKey: (item: T) => string | number;
  onReorder: (items: T[]) => void;
  render: (item: T, index: number) => ReactNode;
}) {
  const [dragging, setDragging] = useState<string | number | null>(null);

  useEffect(() => {
    if (dragging == null) return;
    const up = () => setDragging(null);
    window.addEventListener("pointerup", up);
    return () => window.removeEventListener("pointerup", up);
  }, [dragging]);

  const move = (from: number, to: number) => {
    if (to < 0 || to >= items.length || from === to) return;
    const next = [...items];
    const [x] = next.splice(from, 1);
    next.splice(to, 0, x as T);
    onReorder(next);
  };

  return (
    <div className={cn("flex flex-col gap-1", dragging != null && "cursor-grabbing select-none")}>
      {items.map((item, i) => {
        const key = getKey(item);
        return (
          <div
            key={key}
            onPointerEnter={() => {
              if (dragging == null || dragging === key) return;
              move(
                items.findIndex((x) => getKey(x) === dragging),
                i,
              );
            }}
            className={cn(
              "group flex items-center gap-2 rounded-md border border-border-subtle bg-sunken px-2 py-1.5 transition-shadow",
              dragging === key && "border-accent shadow-[0_4px_16px_rgb(0_0_0/0.35)]",
            )}
          >
            <button
              type="button"
              aria-label="拖动排序"
              onPointerDown={(e) => {
                e.preventDefault();
                setDragging(key);
              }}
              className="flex cursor-grab touch-none text-tertiary hover:text-primary active:cursor-grabbing"
            >
              <GripVertical className="size-4" />
            </button>
            <span className="tabular w-4 text-center text-caption text-tertiary">{i + 1}</span>
            <div className="min-w-0 flex-1">{render(item, i)}</div>
            <div className="flex opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
              <button
                type="button"
                aria-label="上移"
                disabled={i === 0}
                onClick={() => move(i, i - 1)}
                className="rounded-sm p-0.5 text-tertiary hover:text-primary disabled:opacity-30"
              >
                <ChevronUp className="size-4" />
              </button>
              <button
                type="button"
                aria-label="下移"
                disabled={i === items.length - 1}
                onClick={() => move(i, i + 1)}
                className="rounded-sm p-0.5 text-tertiary hover:text-primary disabled:opacity-30"
              >
                <ChevronDown className="size-4" />
              </button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
