import { Button, cn, Dialog, Slider, Spinner } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { ImageIcon, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { rpc } from "../api/client";
import { withUndo } from "../api/undo";

/*
 * 截图生成海报：刮削不到海报时，用 ffmpeg 从视频里截几帧，选一帧裁成 2:3 竖版，
 * 可叠加片名，保存为主海报；也可以把整帧设为背景。生成在前端 canvas 完成（中文字体渲染更好）。
 */

interface Frame {
  timeMs: number;
  dataUrl: string;
}

const OUT_W = 800;
const OUT_H = 1200;

function fmtTime(ms: number) {
  const s = Math.floor(ms / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h
    ? `${h}:${String(m).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`
    : `${m}:${String(s % 60).padStart(2, "0")}`;
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((ok, fail) => {
    const i = new Image();
    i.onload = () => ok(i);
    i.onerror = fail;
    i.src = src;
  });
}

/** 文字按宽度折行（中文逐字、英文按词） */
function wrap(ctx: CanvasRenderingContext2D, text: string, maxW: number): string[] {
  const lines: string[] = [];
  let cur = "";
  const tokens = text.match(/[一-鿿]|[^\s一-鿿]+|\s+/g) ?? [text];
  for (const t of tokens) {
    const next = cur + t;
    if (ctx.measureText(next).width > maxW && cur.trim()) {
      lines.push(cur.trim());
      cur = t.trimStart();
    } else cur = next;
  }
  if (cur.trim()) lines.push(cur.trim());
  return lines.slice(0, 3);
}

export function ScreenshotPosterDialog({
  itemId,
  title,
  year,
  onClose,
}: {
  itemId: number;
  title: string;
  year: number | null;
  onClose: () => void;
}) {
  const qc = useQueryClient();
  const [frames, setFrames] = useState<Frame[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [index, setIndex] = useState(0);
  const [img, setImg] = useState<HTMLImageElement | null>(null);
  /** 裁剪框水平位置 0–1 */
  const [pos, setPos] = useState(0.5);
  /** 放大倍数 1–2.5 */
  const [zoom, setZoom] = useState(1);
  const [withTitle, setWithTitle] = useState(true);
  const [busy, setBusy] = useState(false);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const drag = useRef<{ x: number; pos: number } | null>(null);
  const seen = useRef<number[]>([]);

  const load = useCallback(async () => {
    setFrames(null);
    setError(null);
    try {
      const r = await rpc<{ frames: Frame[] }>("media.screenshots", {
        itemId,
        count: 8,
        avoid: seen.current,
      });
      seen.current = [...seen.current.slice(-48), ...r.frames.map((f) => f.timeMs)];
      setFrames(r.frames);
      setIndex(Math.floor(r.frames.length / 2));
    } catch (e) {
      setError((e as Error).message);
    }
  }, [itemId]);
  useEffect(() => {
    load();
  }, [load]);

  const frame = frames?.[index];
  useEffect(() => {
    if (frame) loadImage(frame.dataUrl).then(setImg);
  }, [frame]);

  // 渲染预览（同时就是最终输出）
  useEffect(() => {
    const c = canvasRef.current;
    if (!c || !img) return;
    const ctx = c.getContext("2d");
    if (!ctx) return;
    c.width = OUT_W;
    c.height = OUT_H;
    // 源图中 2:3 区域：高度取满（除以放大倍数），宽度 = 高 × 2/3
    const sh = img.height / zoom;
    const sw = Math.min(img.width, (sh * 2) / 3);
    const sx = (img.width - sw) * pos;
    const sy = (img.height - sh) / 2;
    ctx.drawImage(img, sx, sy, sw, sh, 0, 0, OUT_W, OUT_H);
    if (withTitle) {
      const g = ctx.createLinearGradient(0, OUT_H * 0.45, 0, OUT_H);
      g.addColorStop(0, "rgba(0,0,0,0)");
      g.addColorStop(1, "rgba(0,0,0,0.85)");
      ctx.fillStyle = g;
      ctx.fillRect(0, OUT_H * 0.45, OUT_W, OUT_H * 0.55);
      ctx.fillStyle = "#fff";
      ctx.font = '700 76px "Inter Variable", "Microsoft YaHei UI", "PingFang SC", sans-serif';
      ctx.textBaseline = "alphabetic";
      const lines = wrap(ctx, title, OUT_W - 112);
      const bottom = OUT_H - (year ? 120 : 80);
      for (const [i, l] of lines.entries()) ctx.fillText(l, 56, bottom - (lines.length - 1 - i) * 90);
      if (year) {
        ctx.fillStyle = "rgba(255,255,255,0.7)";
        ctx.font = '500 34px "Inter Variable", "Microsoft YaHei UI", sans-serif';
        ctx.fillText(String(year), 58, OUT_H - 64);
      }
    }
  }, [img, pos, zoom, withTitle, title, year]);

  const save = async (kind: "poster" | "backdrop") => {
    if (!canvasRef.current || !frame) return;
    setBusy(true);
    const data = kind === "poster" ? canvasRef.current.toDataURL("image/jpeg", 0.9) : frame.dataUrl;
    await withUndo(qc, kind === "poster" ? "已用截图生成海报" : "已把截图设为背景", () =>
      rpc("artworks.addBytes", { owner: { kind: "item", id: itemId }, type: kind, data, primary: true }),
    );
    setBusy(false);
    // 保存后保持弹窗打开：用户可能接着把同一帧再设为背景或海报
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && !busy && onClose()}
      title="用截图生成海报"
      description="从视频中截取画面，选一帧裁成竖版海报。拖动右侧预览可以调整取景位置。"
      width={880}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button variant="outline" disabled={!frame || busy} onClick={() => save("backdrop")}>
            整帧设为背景
          </Button>
          <Button variant="primary" disabled={!frame || busy} onClick={() => save("poster")}>
            保存为海报
          </Button>
        </>
      }
    >
      {error ? (
        <div className="flex flex-col items-center gap-3 py-10 text-center">
          <ImageIcon className="size-8 text-tertiary" />
          <div className="max-w-md text-body text-secondary">{error}</div>
          <Button variant="outline" icon={<RefreshCw />} onClick={load}>
            重试
          </Button>
        </div>
      ) : !frames ? (
        <div className="flex items-center justify-center gap-2 py-16 text-body text-secondary">
          <Spinner /> 正在从视频中截图…
        </div>
      ) : (
        <div className="flex gap-5">
          <div className="flex min-w-0 flex-1 flex-col gap-3">
            <div className="grid grid-cols-4 gap-2">
              {frames.map((f, i) => (
                <button
                  key={f.timeMs}
                  type="button"
                  onClick={() => setIndex(i)}
                  className={cn(
                    "group relative overflow-hidden rounded-sm ring-2 transition-all",
                    i === index ? "ring-accent" : "ring-transparent hover:ring-border-strong",
                  )}
                >
                  <img src={f.dataUrl} alt="" className="aspect-video w-full object-cover" />
                  <span className="tabular absolute right-1 bottom-1 rounded-sm bg-black/65 px-1 text-micro text-white">
                    {fmtTime(f.timeMs)}
                  </span>
                </button>
              ))}
            </div>
            <div className="flex items-center gap-3 text-caption text-secondary">
              取景
              <Slider
                label="取景位置"
                value={Math.round(pos * 100)}
                min={0}
                max={100}
                onValueChange={(v) => setPos(v / 100)}
                className="w-40"
              />
              放大
              <Slider
                label="放大"
                value={Math.round(zoom * 100)}
                min={100}
                max={250}
                onValueChange={(v) => setZoom(v / 100)}
                className="w-32"
              />
            </div>
            <label className="flex cursor-pointer items-center gap-2 text-body">
              <input
                type="checkbox"
                checked={withTitle}
                onChange={(e) => setWithTitle(e.target.checked)}
                className="size-4 accent-[var(--accent)]"
              />
              在海报上叠加片名与年份
            </label>
            <Button variant="ghost" size="sm" icon={<RefreshCw />} className="w-fit" onClick={load}>
              重新截图
            </Button>
          </div>
          <div className="w-[220px] shrink-0">
            <canvas
              ref={canvasRef}
              className="aspect-[2/3] w-full cursor-ew-resize rounded-md shadow-[0_12px_32px_rgb(0_0_0/0.45)] ring-1 ring-border-subtle"
              onPointerDown={(e) => {
                (e.target as HTMLElement).setPointerCapture(e.pointerId);
                drag.current = { x: e.clientX, pos };
              }}
              onPointerMove={(e) => {
                if (!drag.current || !img) return;
                // 向右拖动画面向右移动 = 取景框向左
                const range = 220 * (img.width / ((img.height / zoom) * (2 / 3)) - 1);
                const next = drag.current.pos - (e.clientX - drag.current.x) / Math.max(range, 1);
                setPos(Math.min(1, Math.max(0, next)));
              }}
              onPointerUp={() => {
                drag.current = null;
              }}
            />
            <div className="mt-2 text-center text-micro text-tertiary">预览 · 800 × 1200</div>
          </div>
        </div>
      )}
    </Dialog>
  );
}
