import { cn, Skeleton } from "@cinebox/ui";
import { Play, Sparkles, Trash2 } from "lucide-react";
import { fmtMs } from "../lib/time";

/** 高光时刻卡片：显示那一刻的视频截图与时间点，点击从该时刻开始播放 */
export function HighlightCard({
  timeMs,
  frameUrl,
  loading,
  onPlay,
  onRemove,
}: {
  timeMs: number;
  frameUrl?: string;
  loading?: boolean;
  onPlay: () => void;
  onRemove: () => void;
}) {
  return (
    <div
      className={cn(
        "group relative aspect-video overflow-hidden rounded-xl border border-border-subtle bg-raised",
        "transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-0.5 hover:border-accent/60 hover:shadow-[0_12px_28px_-16px_rgba(0,0,0,0.75)]",
      )}
    >
      <button
        type="button"
        onClick={onPlay}
        className="absolute inset-0 size-full text-left outline-none focus-visible:ring-2 focus-visible:ring-accent/70"
        title={`从 ${fmtMs(timeMs)} 开始播放`}
        aria-label={`从 ${fmtMs(timeMs)} 开始播放`}
      >
        {frameUrl ? (
          <img
            src={frameUrl}
            alt={`${fmtMs(timeMs)} 的画面`}
            draggable={false}
            className="absolute inset-0 size-full object-cover transition-transform duration-500 group-hover:scale-[1.03]"
          />
        ) : loading ? (
          <Skeleton className="absolute inset-0 size-full rounded-none" />
        ) : (
          <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-br from-white/[0.07] via-raised to-black/50">
            <Sparkles className="size-6 text-white/25" />
          </div>
        )}

        <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/85 via-black/10 to-black/35" />

        <span className="pointer-events-none absolute top-2.5 left-2.5 inline-flex items-center gap-1 rounded-md bg-black/55 px-2 py-1 text-micro font-medium text-white/90 backdrop-blur-sm">
          <Sparkles className="size-3 text-accent" />
          高光时刻
        </span>

        <span className="tabular pointer-events-none absolute bottom-2.5 left-3 text-body font-semibold text-white drop-shadow-[0_2px_6px_rgba(0,0,0,0.7)]">
          {fmtMs(timeMs)}
        </span>

        <span className="pointer-events-none absolute top-1/2 left-1/2 flex size-10 -translate-x-1/2 -translate-y-1/2 scale-90 items-center justify-center rounded-full bg-black/55 text-white opacity-0 backdrop-blur-sm transition-[opacity,transform] duration-200 group-hover:scale-100 group-hover:opacity-100">
          <Play className="ml-0.5 size-4 fill-current" />
        </span>
      </button>

      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          onRemove();
        }}
        title="移除这个高光时刻"
        aria-label="移除高光时刻"
        className="absolute top-2 right-2 z-10 flex size-7 items-center justify-center rounded-full bg-black/55 text-white/80 backdrop-blur-sm transition-colors hover:bg-danger hover:text-white"
      >
        <Trash2 className="size-3.5" />
      </button>
    </div>
  );
}