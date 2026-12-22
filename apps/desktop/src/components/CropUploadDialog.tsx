import { Button, Dialog, Spinner, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Minus, Plus, RotateCcw } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { rpc } from "../api/client";
import { undoLast } from "../api/undo";
import { artworkTypeLabel } from "./ImageViewer";

const CROP_ASPECT: Record<string, number> = {
  poster: 2 / 3,
  backdrop: 16 / 9,
  still: 16 / 9,
  dvdcover: 2,
};

const MIN_ZOOM = 1;
const MAX_ZOOM = 5;

interface Preview {
  dataUrl: string;
  width: number;
  height: number;
}

interface View {
  zoom: number;
  x: number;
  y: number;
}

/** 手动上传图片：固定比例裁剪框，拖动图片调整位置，滚轮 / 滑块缩放 */
export function CropUploadDialog({
  ownerId,
  type,
  path,
  onClose,
}: {
  ownerId: number;
  type: string;
  path: string;
  onClose: () => void;
}) {
  const qc = useQueryClient();
  const label = artworkTypeLabel[type] ?? "图片";
  const aspect = CROP_ASPECT[type] ?? 16 / 9;
  const { fw, fh } = useMemo(() => {
    const maxW = 520;
    const maxH = 400;
    let w = maxW;
    let h = w / aspect;
    if (h > maxH) {
      h = maxH;
      w = h * aspect;
    }
    return { fw: Math.round(w), fh: Math.round(h) };
  }, [aspect]);

  const [preview, setPreview] = useState<Preview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [view, setView] = useState<View>({ zoom: 1, x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const frameRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<{ sx: number; sy: number; ox: number; oy: number } | null>(null);

  useEffect(() => {
    let cancelled = false;
    rpc<Preview>("artworks.previewLocal", { path })
      .then((r) => {
        if (!cancelled) setPreview(r);
      })
      .catch((e) => {
        if (!cancelled) setError((e as Error).message);
      });
    return () => {
      cancelled = true;
    };
  }, [path]);

  const baseScale = preview ? Math.max(fw / preview.width, fh / preview.height) : 1;

  const clampView = (v: View): View => {
    if (!preview) return v;
    const rw = preview.width * baseScale * v.zoom;
    const rh = preview.height * baseScale * v.zoom;
    const maxX = Math.max(0, (rw - fw) / 2);
    const maxY = Math.max(0, (rh - fh) / 2);
    return {
      zoom: v.zoom,
      x: Math.max(-maxX, Math.min(maxX, v.x)),
      y: Math.max(-maxY, Math.min(maxY, v.y)),
    };
  };

  const zoomAt = (nextZoom: number, cx: number, cy: number) => {
    setView((v) => {
      const z = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, nextZoom));
      const ratio = z / v.zoom;
      return clampView({ zoom: z, x: cx - (cx - v.x) * ratio, y: cy - (cy - v.y) * ratio });
    });
  };

  // 滚轮缩放：以鼠标位置为中心；阻止滚轮穿透滚动页面
  useEffect(() => {
    const el = frameRef.current;
    if (!el || !preview) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const rect = el.getBoundingClientRect();
      const cx = e.clientX - (rect.left + rect.width / 2);
      const cy = e.clientY - (rect.top + rect.height / 2);
      const delta = e.deltaMode === 1 ? e.deltaY * 32 : e.deltaY;
      setView((v) => {
        const z = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, v.zoom * Math.exp(-delta * 0.0015)));
        if (z === v.zoom) return v;
        const ratio = z / v.zoom;
        return clampView({ zoom: z, x: cx - (cx - v.x) * ratio, y: cy - (cy - v.y) * ratio });
      });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [preview, fw, fh, baseScale]);

  const cropRect = () => {
    if (!preview) return { x: 0, y: 0, w: 1, h: 1 };
    const rw = preview.width * baseScale * view.zoom;
    const rh = preview.height * baseScale * view.zoom;
    const w = Math.max(0.001, Math.min(1, fw / rw));
    const h = Math.max(0.001, Math.min(1, fh / rh));
    const x = Math.max(0, Math.min(1 - w, ((rw - fw) / 2 - view.x) / rw));
    const y = Math.max(0, Math.min(1 - h, ((rh - fh) / 2 - view.y) / rh));
    return { x, y, w, h };
  };

  const confirm = async () => {
    if (!preview || busy) return;
    setBusy(true);
    try {
      await rpc("artworks.add", {
        owner: { kind: "item", id: ownerId },
        type,
        path,
        crop: cropRect(),
      });
      qc.invalidateQueries();
      toast(`已添加${label}`, {
        action: {
          label: "撤销",
          onClick: () => {
            undoLast(qc);
          },
        },
      });
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o && !busy) onClose();
      }}
      width={620}
      title={`上传${label}`}
      description="拖动图片调整裁剪位置，滚轮或滑块缩放；裁剪框比例与展示效果一致。"
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={busy || !preview || !!error} onClick={confirm}>
            {busy ? "正在上传…" : `裁剪并上传`}
          </Button>
        </>
      }
    >
      <div className="flex flex-col items-center gap-3">
        {error ? (
          <div className="w-full rounded-md border border-border-subtle bg-raised px-3 py-2 text-caption text-danger">
            {error}
          </div>
        ) : !preview ? (
          <div className="flex h-64 items-center gap-2 text-caption text-tertiary">
            <Spinner className="size-4" /> 正在读取图片…
          </div>
        ) : (
          <>
            {/* biome-ignore lint/a11y/noStaticElementInteractions: 裁剪框通过拖动/滚轮交互 */}
            <div
              ref={frameRef}
              className={`relative overflow-hidden rounded-md bg-black select-none touch-none ${
                dragging ? "cursor-grabbing" : "cursor-grab"
              }`}
              style={{ width: fw, height: fh }}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                e.preventDefault();
                e.currentTarget.setPointerCapture(e.pointerId);
                dragRef.current = { sx: e.clientX, sy: e.clientY, ox: view.x, oy: view.y };
                setDragging(true);
              }}
              onPointerMove={(e) => {
                const d = dragRef.current;
                if (!d) return;
                setView((v) => clampView({ zoom: v.zoom, x: d.ox + e.clientX - d.sx, y: d.oy + e.clientY - d.sy }));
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
              onDoubleClick={() => setView({ zoom: 1, x: 0, y: 0 })}
            >
              <img
                src={preview.dataUrl}
                alt=""
                draggable={false}
                className="pointer-events-none absolute top-1/2 left-1/2 max-w-none"
                style={{
                  width: preview.width * baseScale * view.zoom,
                  height: preview.height * baseScale * view.zoom,
                  transform: `translate(-50%, -50%) translate(${view.x}px, ${view.y}px)`,
                }}
              />
              {/* 三分线参考 */}
              <div className="pointer-events-none absolute inset-0 ring-1 ring-white/70 ring-inset">
                <div className="absolute top-0 bottom-0 left-1/3 w-px bg-white/25" />
                <div className="absolute top-0 bottom-0 left-2/3 w-px bg-white/25" />
                <div className="absolute top-1/3 right-0 left-0 h-px bg-white/25" />
                <div className="absolute top-2/3 right-0 left-0 h-px bg-white/25" />
              </div>
              <div className="pointer-events-none absolute right-2 bottom-2 rounded bg-black/55 px-1.5 py-0.5 text-[11px] text-white/75">
                双击复位
              </div>
            </div>

            <div className="flex w-full max-w-[420px] items-center gap-2">
              <Button
                size="sm"
                variant="ghost"
                icon={<Minus />}
                disabled={view.zoom <= MIN_ZOOM}
                onClick={() => zoomAt(view.zoom / 1.25, 0, 0)}
                aria-label="缩小"
              />
              <input
                type="range"
                min={MIN_ZOOM}
                max={MAX_ZOOM}
                step={0.01}
                value={view.zoom}
                onChange={(e) => zoomAt(Number(e.target.value), 0, 0)}
                className="flex-1 accent-[var(--color-accent)]"
                aria-label="缩放"
              />
              <Button
                size="sm"
                variant="ghost"
                icon={<Plus />}
                disabled={view.zoom >= MAX_ZOOM}
                onClick={() => zoomAt(view.zoom * 1.25, 0, 0)}
                aria-label="放大"
              />
              <span className="tabular w-12 text-center text-caption text-secondary">{Math.round(view.zoom * 100)}%</span>
              <Button
                size="sm"
                variant="ghost"
                icon={<RotateCcw />}
                disabled={view.zoom <= MIN_ZOOM && view.x === 0 && view.y === 0}
                onClick={() => setView({ zoom: 1, x: 0, y: 0 })}
                aria-label="重置"
              />
            </div>
            <p className="text-caption text-tertiary">原图 {preview.width} × {preview.height} · 输出比例 {Math.round(aspect * 100) / 100}</p>
          </>
        )}
      </div>
    </Dialog>
  );
}