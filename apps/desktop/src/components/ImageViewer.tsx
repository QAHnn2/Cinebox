import { blurhashToDataUrl, cn, IconButton } from "@cinebox/ui";
import * as D from "@radix-ui/react-dialog";
import { ChevronLeft, ChevronRight, FolderOpen, Minus, Plus, RotateCcw, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { imageUrl } from "../api/client";
import type { Artwork } from "../api/types";

const typeLabel: Record<string, string> = {
  poster: "海报",
  keyart: "无字海报",
  backdrop: "背景图",
  still: "剧照",
  screenshot: "截图",
  thumb: "缩略图",
  logo: "Logo",
  clearart: "透明图",
  banner: "横幅",
  disc: "碟片",
  dvdcover: "DVD 封套",
  profile: "头像",
  photo: "写真",
};

export { typeLabel as artworkTypeLabel };

const MIN_ZOOM = 1;
const MAX_ZOOM = 6;

interface View {
  zoom: number;
  x: number;
  y: number;
}

function clampView(v: View, rect: DOMRect): View {
  if (v.zoom <= 1) return { zoom: 1, x: 0, y: 0 };
  const maxX = (rect.width * (v.zoom - 1)) / 2;
  const maxY = (rect.height * (v.zoom - 1)) / 2;
  return {
    zoom: v.zoom,
    x: Math.max(-maxX, Math.min(maxX, v.x)),
    y: Math.max(-maxY, Math.min(maxY, v.y)),
  };
}

/** 全屏图片查看器：← → 翻页，Esc 关闭，滚轮缩放，放大后拖动平移。规范见 docs/02-交互与视觉设计.md §4.4 */
export function ImageViewer({
  images,
  index,
  onIndexChange,
  onClose,
  onReveal,
}: {
  images: Artwork[];
  index: number;
  onIndexChange: (i: number) => void;
  onClose: () => void;
  onReveal?: (path: string) => void;
}) {
  const img = images[index];
  const [loaded, setLoaded] = useState(false);
  const [view, setView] = useState<View>({ zoom: 1, x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const stageRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<{ sx: number; sy: number; ox: number; oy: number } | null>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: 切图时重置
  useEffect(() => {
    setLoaded(false);
    setView({ zoom: 1, x: 0, y: 0 });
    setDragging(false);
    dragRef.current = null;
  }, [index]);

  const zoomAt = (nextZoom: number, cx: number, cy: number) => {
    const el = stageRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    setView((v) => {
      const z = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, nextZoom));
      const ratio = z / v.zoom;
      const next: View = {
        zoom: z,
        x: cx - (cx - v.x) * ratio,
        y: cy - (cy - v.y) * ratio,
      };
      return clampView(next, rect);
    });
  };

  const zoomByStep = (factor: number) => zoomAt(view.zoom * factor, 0, 0);

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const rect = el.getBoundingClientRect();
      const cx = e.clientX - (rect.left + rect.width / 2);
      const cy = e.clientY - (rect.top + rect.height / 2);
      setView((v) => {
        const factor = Math.exp(-e.deltaY * 0.0015);
        const z = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, v.zoom * factor));
        if (z === v.zoom) return v;
        const ratio = z / v.zoom;
        return clampView({ zoom: z, x: cx - (cx - v.x) * ratio, y: cy - (cy - v.y) * ratio }, rect);
      });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "ArrowRight") onIndexChange((index + 1) % images.length);
      if (e.key === "ArrowLeft") onIndexChange((index - 1 + images.length) % images.length);
      if (e.key === "+" || e.key === "=") zoomByStep(1.25);
      if (e.key === "-") zoomByStep(0.8);
      if (e.key === "0") setView({ zoom: 1, x: 0, y: 0 });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [index, images.length, onIndexChange, view.zoom]);

  if (!img) return null;
  const placeholder = img.blurhash ? blurhashToDataUrl(img.blurhash) : undefined;

  return (
    <D.Root open onOpenChange={(o) => !o && onClose()}>
      <D.Portal>
        <D.Overlay className="fixed inset-0 z-50 bg-black/92 backdrop-blur-md animate-[cbx-fade-in_var(--motion-base)]" />
        <D.Content className="fixed inset-0 z-50 flex flex-col outline-none" aria-describedby={undefined}>
          <D.Title className="sr-only">图片查看器</D.Title>
          <div className="flex h-14 shrink-0 items-center gap-3 px-5 text-white/80">
            <span className="text-body font-medium text-white">{typeLabel[img.type] ?? img.type}</span>
            {img.width && (
              <span className="tabular text-caption text-white/50">
                {img.width} × {img.height}
              </span>
            )}
            <span className="tabular text-caption text-white/50">
              {index + 1} / {images.length}
            </span>
            <div className="flex-1" />
            <div className="flex items-center gap-1">
              <IconButton
                label="缩小 (-)"
                variant="glass"
                size="sm"
                disabled={view.zoom <= MIN_ZOOM}
                onClick={() => zoomByStep(0.8)}
              >
                <Minus />
              </IconButton>
              <span className="tabular w-12 text-center text-caption text-white/60">{Math.round(view.zoom * 100)}%</span>
              <IconButton
                label="放大 (+)"
                variant="glass"
                size="sm"
                disabled={view.zoom >= MAX_ZOOM}
                onClick={() => zoomByStep(1.25)}
              >
                <Plus />
              </IconButton>
              {view.zoom > MIN_ZOOM && (
                <IconButton
                  label="重置缩放 (0)"
                  variant="glass"
                  size="sm"
                  onClick={() => setView({ zoom: 1, x: 0, y: 0 })}
                >
                  <RotateCcw />
                </IconButton>
              )}
            </div>
            {img.path && onReveal && (
              <IconButton
                label="在资源管理器中显示"
                variant="glass"
                size="sm"
                onClick={() => img.path && onReveal(img.path)}
              >
                <FolderOpen />
              </IconButton>
            )}
            <D.Close asChild>
              <IconButton label="关闭" variant="glass" size="sm">
                <X />
              </IconButton>
            </D.Close>
          </div>

          <div
            ref={stageRef}
            className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden px-20"
          >
            {/* biome-ignore lint/a11y/noStaticElementInteractions: 点击空白处关闭，键盘用 Esc */}
            {/* biome-ignore lint/a11y/useKeyWithClickEvents: 同上 */}
            <div className="absolute inset-0" onClick={onClose} />
            <div
              className={cn(
                "relative max-h-full max-w-full touch-none select-none",
                view.zoom > 1 ? (dragging ? "cursor-grabbing" : "cursor-grab") : "cursor-zoom-in",
              )}
              style={{
                aspectRatio: img.width && img.height ? `${img.width} / ${img.height}` : undefined,
                height: "100%",
                backgroundImage: placeholder && !loaded ? `url(${placeholder})` : undefined,
                backgroundSize: "cover",
                transform: `translate3d(${view.x}px, ${view.y}px, 0) scale(${view.zoom})`,
                transition: dragging ? "none" : "transform 120ms ease-out",
              }}
              onDoubleClick={(e) => {
                e.stopPropagation();
                if (view.zoom > 1) {
                  setView({ zoom: 1, x: 0, y: 0 });
                } else {
                  const rect = stageRef.current?.getBoundingClientRect();
                  if (!rect) return;
                  zoomAt(2, e.clientX - (rect.left + rect.width / 2), e.clientY - (rect.top + rect.height / 2));
                }
              }}
              onPointerDown={(e) => {
                if (view.zoom <= 1 || e.button !== 0) return;
                e.preventDefault();
                e.stopPropagation();
                e.currentTarget.setPointerCapture(e.pointerId);
                dragRef.current = { sx: e.clientX, sy: e.clientY, ox: view.x, oy: view.y };
                setDragging(true);
              }}
              onPointerMove={(e) => {
                const d = dragRef.current;
                const el = stageRef.current;
                if (!d || !el) return;
                const rect = el.getBoundingClientRect();
                setView((v) =>
                  clampView({ zoom: v.zoom, x: d.ox + e.clientX - d.sx, y: d.oy + e.clientY - d.sy }, rect),
                );
              }}
              onPointerUp={(e) => {
                if (!dragRef.current) return;
                dragRef.current = null;
                setDragging(false);
                if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
              }}
              onPointerCancel={() => {
                dragRef.current = null;
                setDragging(false);
              }}
            >
              <img
                key={img.id}
                src={imageUrl(img.id, 1920)}
                alt={typeLabel[img.type]}
                onLoad={() => setLoaded(true)}
                draggable={false}
                className={cn(
                  "size-full object-contain transition-opacity duration-(--motion-base)",
                  loaded ? "opacity-100" : "opacity-0",
                )}
              />
            </div>
            {images.length > 1 && (
              <>
                <IconButton
                  label="上一张"
                  variant="glass"
                  size="lg"
                  className="absolute left-5"
                  onClick={() => onIndexChange((index - 1 + images.length) % images.length)}
                >
                  <ChevronLeft />
                </IconButton>
                <IconButton
                  label="下一张"
                  variant="glass"
                  size="lg"
                  className="absolute right-5"
                  onClick={() => onIndexChange((index + 1) % images.length)}
                >
                  <ChevronRight />
                </IconButton>
              </>
            )}
          </div>

          <div className="flex h-24 shrink-0 items-center justify-center gap-2 overflow-x-auto px-6">
            {images.map((a, i) => (
              <button
                key={a.id}
                type="button"
                onClick={() => onIndexChange(i)}
                className={cn(
                  "h-14 shrink-0 overflow-hidden rounded-sm opacity-50 ring-2 ring-transparent transition-all hover:opacity-90",
                  i === index && "opacity-100 ring-accent",
                )}
                style={{ aspectRatio: a.width && a.height ? `${a.width} / ${a.height}` : "16 / 9" }}
              >
                <img src={imageUrl(a.id, 200)} alt="" className="size-full object-cover" loading="lazy" />
              </button>
            ))}
          </div>
        </D.Content>
      </D.Portal>
    </D.Root>
  );
}