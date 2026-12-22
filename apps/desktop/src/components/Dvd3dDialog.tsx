import { Button, cn, Dialog } from "@cinebox/ui";
import { Disc, Maximize2, Minimize2, Minus, Plus, RotateCcw, Sparkles, X } from "lucide-react";
import {
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { imageUrl, rpc } from "../api/client";
import type { MovieCard } from "../api/types";

const BOX_W = 200;
const BOX_H = 280;
const ZOOM_MIN = 0.6;
const ZOOM_MAX = 3.2;

function clamp(v: number, min: number, max: number) {
  return Math.max(min, Math.min(max, v));
}

const rad = (deg: number) => (deg * Math.PI) / 180;

/**
 * 从展开的 DVD 封套图上寻找书脊位置：
 * 参考原 Java 版思路，在图片中线偏左 4%–10% 区域滑动，找相邻像素列差异最小的地方作为“封底 / 书脊”分界，
 * 书脊按居中对称估算宽度。跨域取像素失败时退回通用比例 7%。
 */
function detectSpineRatio(img: HTMLImageElement): number {
  try {
    const w = 360;
    const h = Math.max(1, Math.round((w * img.naturalHeight) / Math.max(1, img.naturalWidth)));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return 0.07;
    ctx.drawImage(img, 0, 0, w, h);
    const data = ctx.getImageData(0, 0, w, h).data;
    const cx = Math.floor(w / 2);
    const minX = Math.floor(w * 0.42);
    const maxX = Math.floor(w * 0.495);
    let bestX = Math.round(w * 0.465);
    let minVar = Number.POSITIVE_INFINITY;
    for (let x = minX; x < maxX; x++) {
      let sum = 0;
      for (let y = 0; y < h; y++) {
        const i = (y * w + x) * 4;
        const j = i + 4;
        const dr = data[i]! - data[j]!;
        const dg = data[i + 1]! - data[j + 1]!;
        const db = data[i + 2]! - data[j + 2]!;
        sum += dr * dr + dg * dg + db * db;
      }
      if (sum < minVar) {
        minVar = sum;
        bestX = x;
      }
    }
    // 只采用合理的书脊宽度（展开图总宽的 4%–11%），否则用默认值
    const ratio = (2 * (cx - bestX)) / w;
    if (ratio < 0.04 || ratio > 0.11) return 0.07;
    return ratio;
  } catch {
    return 0.07;
  }
}

type Rot = { x: number; y: number };

export function Dvd3dDialog({ movie, onClose }: { movie: MovieCard; onClose: () => void }) {
  if (!movie.dvdCover) return null;
  return <Dvd3dDialogInner movie={movie} onClose={onClose} />;
}

function Dvd3dDialogInner({ movie, onClose }: { movie: MovieCard; onClose: () => void }) {
  const wrap = movie.dvdCover!;
  const url = useMemo(() => imageUrl(wrap.id), [wrap.id]);
  const [expanded, setExpanded] = useState(false);
  const [spine, setSpine] = useState(0.07);
  const [loaded, setLoaded] = useState(false);
  const [rot, setRot] = useState<Rot>({ x: -8, y: -24 });
  const [zoom, setZoom] = useState(1);
  const zoomBy = useCallback(
    (factor: number) => setZoom((z) => clamp(z * factor, ZOOM_MIN, ZOOM_MAX)),
    [],
  );
  const resetView = () => {
    setRot({ x: -8, y: -24 });
    setZoom(1);
  };

  useEffect(() => {
    let alive = true;
    const img = new Image();
    img.onload = () => {
      if (!alive) return;
      setSpine(detectSpineRatio(img));
      setLoaded(true);
    };
    img.onerror = () => alive && setLoaded(true);
    img.src = url;
    // 后端按原图做书脊检测（比前端 canvas 更稳，也不受跨域污染影响）
    rpc<{ spine: number }>("artworks.dvdSpine", { id: wrap.id })
      .then((r) => {
        if (alive && Number.isFinite(r.spine)) setSpine(clamp(r.spine, 0.045, 0.12));
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [url, wrap.id]);

  // 放大成全屏时，Esc 退出放大模式而不是直接关闭整个弹窗
  useEffect(() => {
    if (!expanded) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setExpanded(false);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [expanded]);

  const scene = (
    <Dvd3dScene
      movie={movie}
      url={url}
      spine={spine}
      loaded={loaded}
      rot={rot}
      setRot={setRot}
      zoom={zoom}
      zoomBy={zoomBy}
      onReset={resetView}
      expanded={expanded}
    />
  );

  if (expanded) {
    return createPortal(
      <div
        className="fixed inset-0 z-[80] flex flex-col bg-[#05070b]"
        role="dialog"
        aria-modal="true"
        aria-label={`3D 艺术 · ${movie.title}`}
      >
        <div className="flex h-14 shrink-0 items-center gap-3 border-b border-white/10 px-5">
          <Sparkles className="size-4 shrink-0 text-amber-200/80" />
          <span className="min-w-0 truncate text-title font-medium text-white">{movie.title}</span>
          <span className="shrink-0 text-caption text-white/45">3D 艺术</span>
          <div className="flex-1" />
          <button
            type="button"
            onClick={() => setExpanded(false)}
            className="flex items-center gap-1.5 rounded-full border border-white/10 bg-white/[0.06] px-3 py-1.5 text-caption text-white/75 backdrop-blur transition-colors hover:bg-white/[0.12] hover:text-white"
            title="退出放大（Esc）"
          >
            <Minimize2 className="size-3.5" />
            退出放大
          </button>
          <button
            type="button"
            onClick={onClose}
            className="flex size-8 items-center justify-center rounded-full text-white/60 transition-colors hover:bg-white/10 hover:text-white"
            aria-label="关闭"
          >
            <X className="size-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 p-3">{scene}</div>
      </div>,
      document.body,
    );
  }

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      width={1100}
      title={`3D 艺术 · ${movie.title}`}
      description="展开的 DVD 封套折叠成实体盒子，附赠光盘与收藏手册。按住画面拖动可以 360° 自由旋转，滚轮缩放；也可以放大窗口观看。"
      footer={
        <>
          <Button variant="secondary" icon={<Maximize2 />} onClick={() => setExpanded(true)}>
            放大窗口
          </Button>
          <Button variant="ghost" onClick={onClose}>
            关闭
          </Button>
        </>
      }
    >
      {scene}
    </Dialog>
  );
}

function Dvd3dScene({
  movie,
  url,
  spine,
  loaded,
  rot,
  setRot,
  zoom,
  zoomBy,
  onReset,
  expanded,
}: {
  movie: MovieCard;
  url: string;
  spine: number;
  loaded: boolean;
  rot: Rot;
  setRot: (r: Rot) => void;
  zoom: number;
  zoomBy: (factor: number) => void;
  onReset: () => void;
  expanded: boolean;
}) {
  const posterUrl = movie.poster ? imageUrl(movie.poster.id, 800) : null;
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ x: number; y: number; rx: number; ry: number } | null>(null);
  const stageRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      zoomBy(e.deltaY < 0 ? 1.09 : 0.92);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [zoomBy]);

  const s = clamp(spine, 0.045, 0.12);
  const left = 0.5 - s / 2;
  const right = 0.5 + s / 2;
  const frontFrac = 1 - right;
  const backFrac = left;
  // 折叠后盒子厚度 = 书脊宽度（按正面宽度等比换算）
  const depth = Math.round(clamp((BOX_W * s) / frontFrac, 16, 38));

  const backStyle: CSSProperties = {
    backgroundImage: `url("${url}")`,
    backgroundSize: `${(100 / backFrac).toFixed(3)}% 100%`,
    backgroundPosition: "0% 50%",
  };
  const frontStyle: CSSProperties = {
    backgroundImage: `url("${url}")`,
    backgroundSize: `${(100 / frontFrac).toFixed(3)}% 100%`,
    backgroundPosition: "100% 50%",
  };
  const spineStyle: CSSProperties = {
    backgroundImage: `url("${url}")`,
    backgroundSize: `${(100 / s).toFixed(3)}% 100%`,
    backgroundPosition: `${((left / (1 - s)) * 100).toFixed(3)}% 50%`,
  };

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if ((e.target as HTMLElement).closest("button")) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, rx: rot.x, ry: rot.y };
    setDragging(true);
  };
  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const dx = e.clientX - drag.current.x;
    const dy = e.clientY - drag.current.y;
    // 不做角度限制，水平/垂直都可以无限旋转 360°
    setRot({
      x: drag.current.rx - dy * 0.32,
      y: drag.current.ry + dx * 0.42,
    });
  };
  const endDrag = () => {
    drag.current = null;
    setDragging(false);
  };

  const sheenDeg = 115 + rot.y * 0.9;
  const tint = movie.poster?.color ?? "#c8a35a";
  const frontHighlight = clamp(0.35 - rot.y * 0.012, 0, 0.75);

  // 封底光泽：当封底转向观众（rot.y ≈ 180°）时最亮，并随水平/垂直旋转移动高光位置
  const facingBack = Math.max(0, -Math.cos(rad(rot.y)));
  const backStrength = 0.16 + facingBack * 0.74;
  const backSheenDeg = 112 - (rot.y - 180) * 0.85;
  const backShift = clamp(rot.x * 0.3, -16, 16);
  const bp = (v: number) => clamp(v + backShift, 3, 97).toFixed(1);
  const backGlowX = clamp(50 + Math.sin(rad(rot.y - 180)) * 38, 5, 95).toFixed(1);
  const backGlowY = clamp(46 - Math.sin(rad(rot.x)) * 34, 5, 95).toFixed(1);
  const backA = (v: number) => clamp(v * backStrength, 0, 1).toFixed(3);
  const viewScale = zoom * (expanded ? 1.38 : 1);
  // 光盘读取面（背面）的镜面高光与彩虹角度，随旋转滑动
  const discSheenDeg = 118 - (rot.y - 180) * 0.9 + rot.x * 0.25;
  const discRainbowFrom = 210 + (rot.y - 180) * 1.6 + rot.x * 0.8;

  return (
    <div
      className={cn(
        "relative w-full touch-none overflow-hidden bg-[#090b10] select-none",
        expanded ? "h-full rounded-none border-0" : "h-[560px] rounded-xl border border-white/10",
      )}
      style={{
        background: `radial-gradient(75% 70% at 38% 34%, color-mix(in srgb, ${tint} 28%, #12151d), #080a0f 68%), #080a0f`,
      }}
    >
      {/* 顶部氛围光 + 暗角 */}
      <div
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            "radial-gradient(55% 50% at 50% 42%, rgba(255,255,255,0.09), transparent 70%), radial-gradient(120% 100% at 50% 50%, transparent 45%, rgba(0,0,0,0.65) 100%)",
        }}
      />
      <div className="pointer-events-none absolute inset-x-0 top-0 h-28 bg-gradient-to-b from-black/55 to-transparent" />

      <div className="absolute top-5 left-6 z-20 flex items-center gap-2 text-caption tracking-[0.22em] text-white/60 uppercase">
        <Sparkles className="size-3.5 text-amber-200/80" />
        DVD Collector&apos;s Edition
      </div>
      <div className="absolute top-5 right-6 z-20 flex items-center gap-1.5 rounded-full border border-white/10 bg-white/[0.04] px-2.5 py-1 text-caption text-white/55 backdrop-blur">
        <Disc className="size-3.5" />
        书脊占比 {Math.round(s * 1000) / 10}%
      </div>

      {/* 3D 场景 */}
      <div
        ref={stageRef}
        className={cnStage(dragging)}
        style={{ perspective: expanded ? "1900px" : "1500px", perspectiveOrigin: "50% 42%" }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onDoubleClick={onReset}
      >
        <div className="absolute top-1/2 left-1/2 h-0 w-0 -translate-x-1/2 -translate-y-1/2">
          <div
            className="relative"
            style={{
              width: 640,
              height: 430,
              marginLeft: -320,
              marginTop: -215,
              transformStyle: "preserve-3d",
              transform: `scale(${viewScale})`,
              transition: "transform 120ms ease-out",
              willChange: "transform",
            }}
          >
            {/* 地面阴影 */}
            <div className="absolute top-[330px] left-[60px] h-[54px] w-[470px] rounded-[50%] bg-black/70 blur-2xl" />
            <div className="absolute top-[346px] left-[140px] h-[28px] w-[320px] rounded-[50%] bg-black/80 blur-xl" />

            {/* 漂浮整体 */}
            <div className="absolute inset-0 [transform-style:preserve-3d] animate-[cbx-dvd-float_6s_ease-in-out_infinite]">
              <div
                className="absolute inset-0 [transform-style:preserve-3d]"
                style={{
                  transform: `rotateX(${rot.x}deg) rotateY(${rot.y}deg)`,
                  transition: dragging ? "none" : "transform 500ms cubic-bezier(.2,.7,.2,1)",
                }}
              >
                {/* 收藏手册 / 内页册 */}
                <div
                  className="absolute top-[52px] left-[346px] h-[188px] w-[136px] [transform-style:preserve-3d]"
                  style={{ transform: "translateZ(-66px) rotateY(-8deg) rotateZ(-7deg)" }}
                >
                  <div className="absolute inset-0 overflow-hidden rounded-[3px] border border-white/15 shadow-[0_18px_32px_rgba(0,0,0,0.55)]">
                    <div
                      className="absolute inset-0"
                      style={{ ...backStyle, filter: "brightness(0.72) saturate(0.85)" }}
                    />
                    <div className="absolute inset-0 bg-gradient-to-br from-white/10 via-transparent to-black/45" />
                  </div>
                </div>
                <div
                  className="absolute top-[42px] left-[324px] h-[188px] w-[136px] [transform-style:preserve-3d]"
                  style={{ transform: "translateZ(-38px) rotateY(-6deg) rotateZ(5deg)" }}
                >
                  <div className="absolute inset-0 overflow-hidden rounded-[3px] border border-white/20 shadow-[0_18px_34px_rgba(0,0,0,0.55)]">
                    <div className="absolute inset-0" style={frontStyle} />
                    <div className="absolute inset-0 bg-gradient-to-br from-white/15 via-transparent to-black/40" />
                    {/* 纸页侧边 */}
                    <div
                      className="absolute top-0 right-0 h-full w-[5px] opacity-80"
                      style={{
                        background:
                          "repeating-linear-gradient(180deg, #f4efe2 0 2px, #b9b2a2 2px 3px, #e9e3d5 3px 5px)",
                      }}
                    />
                  </div>
                </div>

                {/* DVD 盒子 */}
                <div
                  className="absolute top-[64px] left-[108px] [transform-style:preserve-3d]"
                  style={{ width: BOX_W, height: BOX_H, transform: "translateZ(8px) rotateY(-4deg)" }}
                >
                  {/* 封底（带塑料封套的镜面光泽） */}
                  <div
                    className="absolute inset-0 overflow-hidden rounded-[3px] border border-white/15 bg-[#101216]"
                    style={{
                      ...backStyle,
                      transform: `rotateY(180deg) translateZ(${depth / 2}px)`,
                      backfaceVisibility: "hidden",
                    }}
                  >
                    {/* 基础明暗与暗角 */}
                    <div className="pointer-events-none absolute inset-0 bg-[radial-gradient(120%_100%_at_50%_50%,transparent_50%,rgba(0,0,0,0.5)_100%)]" />
                    {/* 透明塑料封套的大面积环境反射 */}
                    <div
                      className="pointer-events-none absolute inset-0 mix-blend-screen"
                      style={{
                        background: `radial-gradient(90% 75% at ${backGlowX}% ${backGlowY}%, rgba(255,255,255,${backA(0.08 + facingBack * 0.16)}) 0%, rgba(206,228,255,${backA(0.04 + facingBack * 0.08)}) 38%, transparent 72%)`,
                      }}
                    />
                    {/* 斜向主高光带：随旋转在封底表面滑动 */}
                    <div
                      className="pointer-events-none absolute inset-0 mix-blend-screen"
                      style={{
                        background: `linear-gradient(${backSheenDeg.toFixed(1)}deg, transparent ${bp(10)}%, rgba(255,255,255,${backA(0.07)}) ${bp(27)}%, rgba(255,255,255,${backA(0.66)}) ${bp(41)}%, rgba(255,255,255,${backA(0.24)}) ${bp(45.5)}%, rgba(255,255,255,${backA(0.05)}) ${bp(51)}%, transparent ${bp(62)}%)`,
                      }}
                    />
                    {/* 冷色副反射 + 暖色边缘反射，模拟镭射/覆膜的反光层次 */}
                    <div
                      className="pointer-events-none absolute inset-0 opacity-85 mix-blend-screen"
                      style={{
                        background: `linear-gradient(${(backSheenDeg + 28).toFixed(1)}deg, transparent 54%, rgba(172,212,255,${backA(0.17)}) 68%, rgba(255,224,190,${backA(0.13)}) 77%, transparent 87%)`,
                      }}
                    />
                    {/* 覆膜细微纹理 */}
                    <div
                      className="pointer-events-none absolute inset-0 opacity-[0.14] mix-blend-overlay"
                      style={{
                        background:
                          "repeating-linear-gradient(115deg, rgba(255,255,255,0.3) 0 1px, transparent 1px 5px)",
                      }}
                    />
                    {/* 塑料边缘倒角：上亮下暗、左右微光 */}
                    <div
                      className="pointer-events-none absolute inset-0"
                      style={{
                        boxShadow:
                          "inset 0 1px 0 rgba(255,255,255,0.38), inset 0 -1px 0 rgba(0,0,0,0.55), inset 1px 0 0 rgba(255,255,255,0.16), inset -1px 0 0 rgba(0,0,0,0.42), inset 0 0 26px rgba(0,0,0,0.32)",
                      }}
                    />
                  </div>

                  {/* 书脊（左侧） */}
                  <div
                    className="absolute top-0 overflow-hidden border-y border-white/15 bg-[#111]"
                    style={{
                      left: -depth / 2,
                      width: depth,
                      height: BOX_H,
                      ...spineStyle,
                      transform: "rotateY(-90deg)",
                      filter: "brightness(0.93)",
                    }}
                  >
                    <div className="absolute inset-0 bg-gradient-to-r from-black/55 via-transparent to-white/15" />
                  </div>

                  {/* 右侧开口边（半透明塑料） */}
                  <div
                    className="absolute top-0 overflow-hidden rounded-r-[2px] border border-white/15 bg-[#15181e]"
                    style={{
                      left: BOX_W - depth / 2,
                      width: depth,
                      height: BOX_H,
                      transform: "rotateY(90deg)",
                      background:
                        "linear-gradient(90deg, rgba(255,255,255,0.16), rgba(28,32,40,0.96) 32%, rgba(8,10,14,0.98) 62%, rgba(255,255,255,0.1))",
                    }}
                  >
                    {/* 卡扣缺口 */}
                    <div className="absolute top-1/2 left-1/2 h-[54px] w-[5px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-black/75 shadow-[inset_0_0_4px_rgba(255,255,255,0.18)]" />
                  </div>

                  {/* 顶面 / 底面 */}
                  <div
                    className="absolute left-0 rounded-[2px] border border-white/15 bg-[#15181e]"
                    style={{
                      top: -depth / 2,
                      width: BOX_W,
                      height: depth,
                      transform: "rotateX(90deg)",
                      background:
                        "linear-gradient(180deg, rgba(255,255,255,0.16), rgba(32,36,45,0.98) 45%, rgba(9,11,15,1) 100%)",
                    }}
                  />
                  <div
                    className="absolute left-0 rounded-[2px] border border-white/15 bg-[#0c0e13]"
                    style={{
                      top: BOX_H - depth / 2,
                      width: BOX_W,
                      height: depth,
                      transform: "rotateX(-90deg)",
                      background: "linear-gradient(180deg, rgba(4,5,8,1), rgba(27,31,40,0.98))",
                    }}
                  />

                  {/* 封面（正面） */}
                  <div
                    className="absolute inset-0 overflow-hidden rounded-[3px] border border-white/20 shadow-[0_28px_60px_rgba(0,0,0,0.6)]"
                    style={{
                      ...frontStyle,
                      transform: `translateZ(${depth / 2}px)`,
                      backfaceVisibility: "hidden",
                    }}
                  >
                    {/* 盒子左侧书脊折痕 */}
                    <div className="pointer-events-none absolute inset-y-0 left-0 w-[10px] bg-gradient-to-r from-black/60 via-black/15 to-transparent" />
                    <div className="pointer-events-none absolute inset-y-0 left-[10px] w-px bg-white/20" />
                    {/* 塑料膜高光 */}
                    <div
                      className="pointer-events-none absolute inset-0 mix-blend-screen"
                      style={{
                        background: `linear-gradient(${sheenDeg}deg, transparent 22%, rgba(255,255,255,${frontHighlight}) 43%, rgba(255,255,255,${frontHighlight * 0.35}) 50%, transparent 64%)`,
                      }}
                    />
                    <div className="pointer-events-none absolute inset-0 bg-gradient-to-br from-white/[0.08] via-transparent to-black/35" />
                    <div className="pointer-events-none absolute inset-0 rounded-[3px] ring-1 ring-inset ring-white/10" />
                  </div>
                </div>

                {/* DVD 光盘 */}
                <div
                  className="absolute top-[134px] left-[352px] size-[196px] [transform-style:preserve-3d]"
                  style={{ transform: "translateZ(54px) rotateX(57deg) rotateZ(-16deg)" }}
                >
                  {/* 光盘背后的柔光光晕，让盘片从深色背景里“亮”起来 */}
                  <div
                    className="pointer-events-none absolute -inset-[18%] rounded-full bg-[radial-gradient(circle,rgba(140,195,255,0.34)_0%,rgba(205,150,255,0.16)_44%,transparent_72%)] blur-xl"
                    style={{ transform: "translateZ(-12px)" }}
                  />

                  {/* 光盘背面（读取面）：银色金属镜面 + 随视角变化的彩虹镭射反光 */}
                  <div
                    className="absolute inset-0 overflow-hidden rounded-full"
                    style={{
                      transform: "rotateY(180deg) translateZ(6px)",
                      backfaceVisibility: "hidden",
                      background:
                        "radial-gradient(circle at 50% 50%, #ffffff 0 7%, #d3d9e3 8% 12%, #f6f8fb 13% 15%, #aeb7c5 16% 22%, #e6ebf2 23% 25%, #bfc7d4 26% 42%, #eef2f7 43% 47%, #b7c0ce 48% 65%, #e3e8ef 66% 70%, #c2cad6 71% 86%, #f0f3f7 87% 93%, #cdd4de 94% 100%)",
                      boxShadow:
                        "inset 0 0 0 1px rgba(255,255,255,0.85), inset 0 0 20px rgba(30,36,50,0.45), 0 10px 20px rgba(0,0,0,0.5)",
                    }}
                  >
                    {/* 彩虹镭射层：不同角度看到不同色带 */}
                    <div
                      className="pointer-events-none absolute inset-0 mix-blend-screen"
                      style={{
                        background: `conic-gradient(from ${discRainbowFrom.toFixed(1)}deg, rgba(255,116,214,0.58) 0deg, rgba(112,228,255,0.62) 46deg, rgba(255,246,150,0.5) 102deg, rgba(255,255,255,0) 150deg, rgba(162,128,255,0.58) 214deg, rgba(112,255,212,0.52) 274deg, rgba(255,120,208,0.58) 360deg)`,
                        maskImage:
                          "radial-gradient(circle, transparent 14%, black 22%, black 86%, transparent 97%)",
                        WebkitMaskImage:
                          "radial-gradient(circle, transparent 14%, black 22%, black 86%, transparent 97%)",
                      }}
                    />
                    {/* 细密同心轨道纹 */}
                    <div
                      className="pointer-events-none absolute inset-0 rounded-full opacity-70"
                      style={{
                        background:
                          "repeating-radial-gradient(circle at 50% 50%, rgba(255,255,255,0.32) 0 1px, rgba(40,48,64,0.16) 1px 3px, transparent 3px 6px)",
                      }}
                    />
                    {/* 镜面主高光带：滚动旋转时在盘面上扫过 */}
                    <div
                      className="pointer-events-none absolute inset-0 mix-blend-screen"
                      style={{
                        background: `linear-gradient(${discSheenDeg.toFixed(1)}deg, transparent 14%, rgba(255,255,255,0.18) 30%, rgba(255,255,255,0.9) 44%, rgba(255,255,255,0.28) 51%, transparent 66%)`,
                        opacity: 0.78,
                      }}
                    />
                    {/* 冰蓝/紫边缘反光，增强金属反射层次 */}
                    <div
                      className="pointer-events-none absolute inset-0 mix-blend-screen opacity-70"
                      style={{
                        background: `linear-gradient(${(discSheenDeg + 34).toFixed(1)}deg, transparent 55%, rgba(160,215,255,0.55) 69%, rgba(220,170,255,0.4) 77%, transparent 88%)`,
                      }}
                    />
                    {/* 中心卡扣环与通孔 */}
                    <div className="pointer-events-none absolute inset-[5px] rounded-full ring-1 ring-inset ring-white/70" />
                    <div className="absolute inset-[39%] rounded-full border border-white/80 bg-[#0a0c10] shadow-[inset_0_0_8px_rgba(255,255,255,0.4),0_0_0_2px_rgba(190,200,215,0.7)]">
                      <div className="absolute inset-[30%] rounded-full bg-[#030406] ring-1 ring-white/25" />
                    </div>
                    <div className="pointer-events-none absolute inset-0 rounded-full ring-1 ring-inset ring-black/35" />
                  </div>

                  {/* 盘片厚度 */}
                  <div
                    className="absolute top-[3px] left-[2px] size-[196px] rounded-full bg-[#3a3f49] shadow-[0_26px_40px_rgba(0,0,0,0.65)]"
                    style={{ transform: "translateZ(-5px)" }}
                  />
                  <div
                    className="absolute top-[1px] left-[1px] size-[196px] rounded-full bg-[#8e95a3]"
                    style={{ transform: "translateZ(-2px)" }}
                  />
                  <div
                    className="relative size-[196px] overflow-hidden rounded-full"
                    style={{
                      background:
                        "conic-gradient(from 210deg, #f7f9fc 0deg, #b9c0cc 28deg, #eef0f6 55deg, #aab2c0 86deg, #f8fafc 118deg, #c4cad6 150deg, #ffffff 184deg, #b4bcc9 218deg, #eef1f7 252deg, #b0b8c6 286deg, #f5f7fb 320deg, #c2c8d4 344deg, #f7f9fc 360deg)",
                      boxShadow:
                        "inset 0 0 0 1px rgba(255,255,255,0.8), inset 0 0 22px rgba(40,45,60,0.35), 0 8px 18px rgba(0,0,0,0.45)",
                    }}
                  >
                    {/* 印刷盘面（海报） */}
                    {posterUrl ? (
                      <div
                        className="absolute inset-[1px] overflow-hidden rounded-full bg-cover bg-center opacity-[0.82]"
                        style={{
                          backgroundImage: `url("${posterUrl}")`,
                          filter: "saturate(1.22) contrast(1.06)",
                        }}
                      >
                        <div className="absolute inset-0 bg-[radial-gradient(circle_at_50%_50%,transparent_28%,rgba(210,215,225,0.28)_72%,rgba(255,255,255,0.22))]" />
                      </div>
                    ) : (
                      <div className="absolute inset-0 rounded-full bg-[radial-gradient(circle_at_50%_50%,rgba(120,90,45,0.25),rgba(200,190,170,0.15))]" />
                    )}

                    {/* 金属拉丝 / 环带 */}
                    <div
                      className="pointer-events-none absolute inset-0 rounded-full"
                      style={{
                        background:
                          "repeating-radial-gradient(circle at 50% 50%, rgba(255,255,255,0.055) 0 1px, transparent 1px 4px), radial-gradient(circle at 50% 50%, rgba(255,255,255,0.25) 0 15%, transparent 16% 28%, rgba(255,255,255,0.14) 29% 30%, transparent 31% 100%)",
                      }}
                    />

                    {/* 彩虹镭射反光（缓慢转动） */}
                    <div
                      className="pointer-events-none absolute inset-[-25%] rounded-full opacity-90 mix-blend-screen animate-[cbx-dvd-spin_9s_linear_infinite]"
                      style={{
                        background:
                          "conic-gradient(from 0deg, transparent 0deg, rgba(255,92,196,0.72) 30deg, transparent 66deg, rgba(86,214,255,0.78) 108deg, transparent 146deg, rgba(255,242,117,0.68) 188deg, transparent 226deg, rgba(136,124,255,0.72) 266deg, transparent 304deg, rgba(110,255,205,0.64) 334deg, transparent 360deg)",
                        maskImage:
                          "radial-gradient(circle, transparent 16%, black 24%, black 86%, transparent 98%)",
                        WebkitMaskImage:
                          "radial-gradient(circle, transparent 16%, black 24%, black 86%, transparent 98%)",
                      }}
                    />

                    {/* 随旋转滑动的镜面高光 */}
                    <div
                      className="pointer-events-none absolute inset-0 rounded-full mix-blend-screen"
                      style={{
                        background: `linear-gradient(${sheenDeg}deg, transparent 20%, rgba(255,255,255,0.9) 44%, rgba(255,255,255,0.26) 52%, transparent 68%)`,
                        opacity: 0.72,
                      }}
                    />

                    {/* 盘片环边 / 中心孔 */}
                    <div className="pointer-events-none absolute inset-[3px] rounded-full ring-1 ring-inset ring-white/70" />
                    <div className="absolute inset-[42%] rounded-full border border-white/60 bg-[#0a0c10] shadow-[inset_0_0_6px_rgba(255,255,255,0.25)]">
                      <div className="absolute inset-[26%] rounded-full bg-[#050608] ring-1 ring-white/15" />
                    </div>
                    <div className="pointer-events-none absolute inset-0 rounded-full ring-1 ring-inset ring-black/35" />
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* 操作提示与重置 */}
      <div className="absolute bottom-5 left-6 z-20 flex items-center gap-2 text-caption text-white/45">
        <span className="inline-block size-1.5 rounded-full bg-amber-200/80" />
        按住拖动 360° 旋转 · 滚轮缩放 · 双击重置
      </div>
      <div className="absolute right-6 bottom-4 z-20 flex items-center gap-1.5">
        <div className="flex items-center rounded-full border border-white/10 bg-white/[0.05] p-0.5 text-white/70 backdrop-blur">
          <button
            type="button"
            aria-label="缩小"
            onClick={() => zoomBy(1 / 1.15)}
            className="flex size-7 items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white"
          >
            <Minus className="size-3.5" />
          </button>
          <span className="tabular w-11 text-center text-caption text-white/65">
            {Math.round(zoom * 100)}%
          </span>
          <button
            type="button"
            aria-label="放大"
            onClick={() => zoomBy(1.15)}
            className="flex size-7 items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white"
          >
            <Plus className="size-3.5" />
          </button>
        </div>
        <button
          type="button"
          onClick={onReset}
          className="flex items-center gap-1.5 rounded-full border border-white/10 bg-white/[0.05] px-3 py-1.5 text-caption text-white/65 backdrop-blur transition-colors hover:bg-white/[0.1] hover:text-white"
        >
          <RotateCcw className="size-3.5" />
          重置视角
        </button>
      </div>

      {!loaded && (
        <div className="absolute inset-0 z-30 flex items-center justify-center bg-black/50 text-body text-white/60 backdrop-blur-sm">
          正在展开封套…
        </div>
      )}
    </div>
  );
}

function cnStage(dragging: boolean) {
  return `${dragging ? "cursor-grabbing" : "cursor-grab"} absolute inset-0 [transform-style:preserve-3d]`;
}