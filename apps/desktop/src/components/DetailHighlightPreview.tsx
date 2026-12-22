import { cn } from "@cinebox/ui";
import { useQuery } from "@tanstack/react-query";
import { LoaderCircle, Maximize2, Pause, Play, RefreshCw, Sparkles, Volume2, VolumeX } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { clipUrl, rpc } from "../api/client";
import { useHighlightFrames } from "../api/hooks";
import { fmtMs } from "../lib/time";
import { usePlayer } from "../stores/player";

/**
 * 详情页右侧的随机高光预览。
 * 用 ffmpeg 截取高光时刻开始的一小段视频（H.264/AAC MP4），交给 <video> 播放，
 * 这样就能用 CSS/SVG 蒙版做柔化、不规则的边缘，让画面自然融进背景。
 */

type PreviewRpc = { clip: string; timeMs: number; durationMs: number; cached: boolean };

/** 有机的不规则轮廓 + 高斯模糊羽化，作为视频画面的 alpha 蒙版 */
const ORGANIC_MASK = `url("data:image/svg+xml,${encodeURIComponent(
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 450" preserveAspectRatio="none">
    <defs>
      <filter id="soft" x="-15%" y="-15%" width="130%" height="130%">
        <feGaussianBlur stdDeviation="16"/>
      </filter>
    </defs>
    <path fill="#fff" filter="url(#soft)"
      d="M104,64 C188,30 302,40 418,34 C548,27 688,40 726,126 C762,208 750,326 662,378 C566,436 430,418 306,416 C190,414 88,388 58,300 C30,216 38,98 104,64 Z"/>
  </svg>`,
)}")`;

function pickRandom(list: number[], avoid?: number): number {
  if (list.length === 0) return 0;
  const pool = avoid == null || list.length === 1 ? list : list.filter((t) => t !== avoid);
  return pool[Math.floor(Math.random() * pool.length)] ?? list[0] ?? 0;
}

const toolPill =
  "inline-flex h-8 items-center justify-center gap-1.5 rounded-full border border-white/10 bg-black/35 px-2.5 text-caption font-medium text-white/85 backdrop-blur-md transition-colors hover:bg-black/60 hover:text-white disabled:pointer-events-none disabled:opacity-40";

export function DetailHighlightPreview({
  itemId,
  highlights,
  backdropUrl,
  posterUrl,
  onPlay,
}: {
  itemId: number;
  highlights: number[];
  backdropUrl?: string;
  posterUrl?: string;
  onPlay: (ms: number) => void;
}) {
  const signature = `${itemId}:${highlights.join(",")}`;
  const [chosenMs, setChosenMs] = useState(() => pickRandom(highlights));
  const lastSig = useRef(signature);
  useEffect(() => {
    if (lastSig.current === signature) return;
    lastSig.current = signature;
    setChosenMs(pickRandom(highlights));
  }, [signature, highlights]);

  const framesQ = useHighlightFrames(itemId, highlights);
  const frameUrl = framesQ.data?.frames.find((f) => f.timeMs === chosenMs)?.dataUrl;

  const clipQ = useQuery({
    queryKey: ["highlightPreview", itemId, chosenMs],
    queryFn: () => rpc<PreviewRpc>("highlights.preview", { id: itemId, timeMs: chosenMs }),
    enabled: chosenMs >= 0 && highlights.length > 0,
    staleTime: 30 * 60_000,
    retry: 0,
  });
  const src = clipQ.data?.clip ? clipUrl(clipQ.data.clip) : null;

  const rootRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);
  const [inView, setInView] = useState(true);
  const [muted, setMuted] = useState(false);
  const [needsSound, setNeedsSound] = useState(false);
  const [userPaused, setUserPaused] = useState(false);
  const fullBusy = usePlayer((s) => s.req !== null || s.chooseReq !== null);

  // 换片段后重置播放状态（新的 <video> 重新加载）
  useEffect(() => {
    setReady(false);
    setFailed(false);
    setMuted(false);
    setNeedsSound(false);
    setUserPaused(false);
  }, [src]);

  // 滚动出视口 / 打开弹窗时暂停，避免看不见时还在放声音
  useEffect(() => {
    const el = rootRef.current;
    if (!el || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver((entries) => setInView(!!entries[0]?.isIntersecting), {
      threshold: 0.05,
    });
    io.observe(el);
    return () => io.disconnect();
  }, []);

  // 自动播放（默认带声音）；若 WebView 仍拦截有声音的自动播放，则降级静音并提示点击开启
  useEffect(() => {
    if (!src || !ready) return;
    const v = videoRef.current;
    if (!v) return;
    if (fullBusy || !inView || userPaused) {
      v.pause();
      return;
    }
    v.muted = muted;
    v.volume = 0.85;
    const p = v.play();
    if (p) {
      p.catch(() => {
        if (muted) return;
        setMuted(true);
        setNeedsSound(true);
        v.muted = true;
        void v.play().catch(() => {});
      });
    }
  }, [src, ready, fullBusy, inView, userPaused, muted]);

  const enableSound = useCallback(() => {
    const v = videoRef.current;
    setMuted(false);
    setNeedsSound(false);
    setUserPaused(false);
    if (v) {
      v.muted = false;
      v.volume = 0.85;
      void v.play().catch(() => {});
    }
  }, []);

  const togglePlay = () => {
    const v = videoRef.current;
    if (!v || !ready) return;
    if (needsSound) {
      enableSound();
      return;
    }
    if (userPaused) {
      setUserPaused(false);
      v.muted = muted;
      void v.play().catch(() => {});
    } else {
      setUserPaused(true);
      v.pause();
    }
  };

  const toggleMute = () => {
    const v = videoRef.current;
    if (muted || needsSound) {
      enableSound();
    } else {
      setMuted(true);
      setNeedsSound(false);
      if (v) v.muted = true;
    }
  };

  const shuffle = () => {
    if (highlights.length <= 1) {
      const v = videoRef.current;
      if (v) {
        v.currentTime = 0;
        setUserPaused(false);
        setNeedsSound(false);
        setMuted(false);
        v.muted = false;
        void v.play().catch(() => {});
      }
      return;
    }
    const next = pickRandom(highlights, chosenMs);
    if (next === chosenMs) return;
    setReady(false);
    setFailed(false);
    setMuted(false);
    setNeedsSound(false);
    setUserPaused(false);
    setChosenMs(next);
  };

  const openFull = () => {
    const v = videoRef.current;
    if (v) v.pause();
    setUserPaused(true);
    onPlay(chosenMs);
  };

  const fallbackImg = frameUrl ?? backdropUrl ?? posterUrl;
  const err = clipQ.isError ? (clipQ.error as Error).message : failed ? "预览片段无法播放" : null;

  const maskStyle = {
    WebkitMaskImage: ORGANIC_MASK,
    maskImage: ORGANIC_MASK,
    WebkitMaskSize: "100% 100%",
    maskSize: "100% 100%",
    WebkitMaskRepeat: "no-repeat",
    maskRepeat: "no-repeat",
    WebkitMaskPosition: "center",
    maskPosition: "center",
  } as const;

  return (
    <div
      ref={rootRef}
      className="detail-rv-preview group relative aspect-video select-none animate-[cbx-fade-in_var(--motion-slow)]"
      aria-label={`《精彩瞬间》自动预览 ${fmtMs(chosenMs)}`}
    >
      {/* 背后晕开的氛围光，取自同一帧/背景图，让边缘与页面底色自然衔接 */}
      {fallbackImg && (
        <div
          className="pointer-events-none absolute -inset-7 -z-10 opacity-70 blur-2xl saturate-150"
          style={{
            backgroundImage: `url("${fallbackImg}")`,
            backgroundSize: "cover",
            backgroundPosition: "center",
            WebkitMaskImage: "radial-gradient(closest-side, rgba(0,0,0,0.95), transparent 76%)",
            maskImage: "radial-gradient(closest-side, rgba(0,0,0,0.95), transparent 76%)",
          }}
          aria-hidden
        />
      )}

      {/* 视频画面：不规则羽化蒙版 */}
      <div className="absolute inset-0" style={maskStyle}>
        <div className="absolute inset-0 overflow-hidden bg-[#0b0c10]">
          {fallbackImg && (
            <img
              src={fallbackImg}
              alt=""
              aria-hidden
              className={cn(
                "absolute inset-0 size-full scale-[1.06] object-cover blur-[2px] transition-opacity duration-700",
                ready ? "opacity-0" : "opacity-75",
              )}
            />
          )}
          {src && (
            <video
              key={src}
              ref={videoRef}
              src={src}
              loop
              playsInline
              preload="auto"
              className={cn(
                "absolute inset-0 size-full object-cover transition-opacity duration-700",
                ready ? "opacity-100" : "opacity-0",
              )}
              style={{ filter: "saturate(1.05) contrast(1.02)" }}
              onLoadedData={() => setReady(true)}
              onError={() => setFailed(true)}
            />
          )}
          {!ready && !err && (
            <div className="absolute inset-0 flex items-center justify-center gap-2 text-caption text-white/75">
              <LoaderCircle className="size-4 animate-spin" />
              正在准备精彩瞬间…
            </div>
          )}
          {err && (
            <div
              className="absolute inset-x-14 bottom-12 text-center text-caption text-white/65"
              title={err}
            >
              动态预览暂时不可用，可点击下方按钮直接播放
            </div>
          )}
          <div className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_at_center,transparent_52%,rgba(8,10,14,0.32)_100%)]" />
          <div className="pointer-events-none absolute inset-x-0 top-0 h-24 bg-gradient-to-b from-black/35 to-transparent" />
        </div>
      </div>

      {/* 点击视频区域：暂停/继续；静音降级时点击恢复声音 */}
      <button
        type="button"
        onClick={togglePlay}
        disabled={!ready}
        className="absolute inset-0 z-10 cursor-pointer outline-none disabled:cursor-default"
        aria-label={needsSound ? "打开声音" : userPaused ? "继续播放" : "暂停预览"}
        title={needsSound ? "点击打开声音" : undefined}
      >
        <span
          className={cn(
            "absolute top-1/2 left-1/2 flex size-12 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border border-white/15 bg-black/45 text-white shadow-lg backdrop-blur-md transition-opacity duration-300",
            userPaused ? "opacity-100" : "opacity-0 group-hover:opacity-100",
          )}
        >
          {userPaused ? <Play className="ml-0.5 size-5 fill-current" /> : <Pause className="size-5" />}
        </span>
      </button>

      {/* 左上角高光标记 */}
      <div className="pointer-events-none absolute top-6 left-9 z-20 flex items-center gap-1.5 rounded-full border border-white/10 bg-black/30 px-2.5 py-1 text-micro font-medium text-white/85 backdrop-blur-md">
        <Sparkles className="size-3 text-accent" />
        精彩瞬间
        <span className="tabular text-white/55">{fmtMs(chosenMs)}</span>
      </div>

      {/* 底部悬浮操作条：默认隐藏，悬停、暂停或需要开启声音时显示 */}
      <div
        className={cn(
          "absolute right-7 bottom-6 z-20 flex items-center gap-1.5 transition-opacity duration-300 group-hover:opacity-100 focus-within:opacity-100",
          userPaused || needsSound ? "opacity-100" : "opacity-0",
        )}
      >
        {needsSound ? (
          <button type="button" onClick={enableSound} className={cn(toolPill, "text-white")} title="恢复声音">
            <VolumeX className="size-3.5 text-accent" />
            点击开启声音
          </button>
        ) : (
          <button
            type="button"
            onClick={toggleMute}
            className={cn(toolPill, "w-8 px-0")}
            title={muted ? "打开声音" : "静音"}
            aria-label={muted ? "打开声音" : "静音"}
          >
            {muted ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
          </button>
        )}
        <button
          type="button"
          onClick={shuffle}
          disabled={!ready && highlights.length > 1}
          className={toolPill}
          title={highlights.length > 1 ? "随机换一个精彩瞬间" : "重新播放当前精彩瞬间"}
        >
          <RefreshCw className={cn("size-3.5", clipQ.isFetching && "animate-spin")} />
          {highlights.length > 1 ? "换一个" : "重播"}
        </button>
        <button
          type="button"
          onClick={openFull}
          className={toolPill}
          title={`从 ${fmtMs(chosenMs)} 开始在大屏播放器中播放`}
        >
          <Maximize2 className="size-3.5" />
          播放完整影片
        </button>
      </div>
    </div>
  );
}