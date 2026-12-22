import { Button, CardFallback, cn, Spinner } from "@cinebox/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Palette,
  Play,
  Power,
  RadioTower,
  RefreshCw,
  Shuffle,
  Sparkles,
  Volume2,
  VolumeX,
} from "lucide-react";
import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { clipUrl, imageUrl, rpc } from "../api/client";
import { useMovieActions } from "../api/actions";
import type { Artwork, MovieCard, MovieDetail } from "../api/types";

/*
 * 电台：一台摆在木质电视桌上的老式 CRT 电视。
 *
 * · 真播放：后台用 ffmpeg 从随机影片的随机时间点截取 60 秒 H.264/AAC 片段（复用 highlights.preview 缓存），
 *   交给 CRT 屏幕里的 <video> 播放，带原片声音，音量固定，可随时静音。
 * · 随机：每次进入、每次换台都重新随机抽片、随机分配频道号、随机挑选播放起点，不设固定种子。
 * · 环境光：实时采样正在播放的视频画面（按左 / 右 / 上 / 下分区取色 + 亮度），
 *   把颜色投射到背后墙面、电视机身、木质桌面、地板以及桌上的摆件上，并随画面变化平滑过渡。
 */

type SceneId = "midnight" | "sunset" | "cinema" | "rain" | "neon";

interface Scene {
  id: SceneId;
  name: string;
  hint: string;
  dot: string;
  bg: string;
  floor: string;
  cabinet: string;
  trim: string;
  lamp: string;
  wallPattern: string;
  rain?: boolean;
}

const SCENES: Scene[] = [
  {
    id: "midnight",
    name: "午夜蓝调",
    hint: "深蓝夜色与暖黄台灯",
    dot: "#7aa2ff",
    bg: "radial-gradient(120% 100% at 72% 12%, #25345e 0%, #131a30 42%, #080b15 100%)",
    floor: "linear-gradient(180deg, #121828 0%, #090c14 70%)",
    cabinet: "linear-gradient(145deg, #6e4a2d 0%, #4d301c 45%, #2f1c10 100%)",
    trim: "rgba(255, 205, 140, 0.22)",
    lamp: "#ffb261",
    wallPattern:
      "repeating-linear-gradient(90deg, rgba(255,255,255,0.035) 0 2px, transparent 2px 38px)",
  },
  {
    id: "sunset",
    name: "黄昏橘光",
    hint: "七十年代的午后客厅",
    dot: "#ff9b52",
    bg: "radial-gradient(120% 100% at 18% 8%, #7c3b23 0%, #3d1e1c 42%, #140a0b 100%)",
    floor: "linear-gradient(180deg, #2a1411 0%, #110807 75%)",
    cabinet: "linear-gradient(145deg, #9a6a36 0%, #6a421d 48%, #3c230f 100%)",
    trim: "rgba(255, 197, 120, 0.3)",
    lamp: "#ff9f55",
    wallPattern:
      "repeating-linear-gradient(0deg, rgba(255,220,170,0.05) 0 1px, transparent 1px 26px), repeating-linear-gradient(90deg, rgba(255,220,170,0.045) 0 1px, transparent 1px 26px)",
  },
  {
    id: "cinema",
    name: "红丝绒放映室",
    hint: "深红帷幕与老放映灯",
    dot: "#e35d6a",
    bg: "radial-gradient(120% 95% at 50% 0%, #5b1a25 0%, #2c0c14 45%, #0d0508 100%)",
    floor: "linear-gradient(180deg, #240a0f 0%, #0c0406 75%)",
    cabinet: "linear-gradient(145deg, #7b4a27 0%, #4b2913 50%, #241109 100%)",
    trim: "rgba(255, 190, 160, 0.25)",
    lamp: "#ff7f73",
    wallPattern:
      "repeating-linear-gradient(90deg, rgba(0,0,0,0.28) 0 16px, rgba(255,255,255,0.035) 16px 24px, rgba(0,0,0,0.28) 24px 40px)",
  },
  {
    id: "rain",
    name: "雨夜窗边",
    hint: "青蓝雨声与远处霓虹",
    dot: "#5fd4d0",
    bg: "radial-gradient(120% 100% at 82% 5%, #17414e 0%, #0d2530 45%, #050d12 100%)",
    floor: "linear-gradient(180deg, #0d1c22 0%, #050b0e 75%)",
    cabinet: "linear-gradient(145deg, #5d4632 0%, #3c2b1d 50%, #1d140d 100%)",
    trim: "rgba(145, 235, 230, 0.22)",
    lamp: "#6de1dc",
    wallPattern:
      "repeating-linear-gradient(90deg, rgba(160,230,255,0.035) 0 1px, transparent 1px 54px)",
    rain: true,
  },
  {
    id: "neon",
    name: "霓虹紫雾",
    hint: "紫粉夜色与合成器波",
    dot: "#cf7dff",
    bg: "radial-gradient(120% 100% at 28% 10%, #3b2268 0%, #1c1436 46%, #070611 100%)",
    floor: "linear-gradient(180deg, #171128 0%, #07050e 75%)",
    cabinet: "linear-gradient(145deg, #5a4568 0%, #362842 50%, #1a1321 100%)",
    trim: "rgba(225, 175, 255, 0.25)",
    lamp: "#f78cff",
    wallPattern:
      "repeating-linear-gradient(90deg, rgba(210,160,255,0.05) 0 2px, transparent 2px 44px)",
  },
];

interface Channel {
  num: number;
  movie: MovieCard;
}

interface PreviewRpc {
  clip: string;
  timeMs: number;
  durationMs: number;
  cached: boolean;
}

const NOISE_BG =
  "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='180' height='180'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='0.92' numOctaves='2' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)' opacity='0.85'/%3E%3C/svg%3E\")";

function rnd(min: number, max: number) {
  return min + Math.random() * (max - min);
}

function shuffle<T>(arr: T[]): T[] {
  const a = [...arr];
  for (let i = a.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const tmp = a[i]!;
    a[i] = a[j]!;
    a[j] = tmp;
  }
  return a;
}

function pad2(n: number) {
  return String(n).padStart(2, "0");
}

function fmtHour(ms: number) {
  const d = new Date(ms);
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

function fmtClock(ms: number) {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return `${pad2(h)}:${pad2(m)}:${pad2(s)}`;
}

function clamp(v: number, lo = 0, hi = 255) {
  return Math.max(lo, Math.min(hi, v));
}

function rgbString(color: string | null | undefined, fallback = "#6b9cff") {
  const hex = /^#([0-9a-f]{6})$/i.exec((color ?? "").trim())?.[1];
  if (!hex) return fallback.slice(1).match(/../g)!.map((x) => parseInt(x, 16)).join(" ");
  return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(" ");
}

function popColor(r: number, g: number, b: number, boost = 1.45) {
  const l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return [clamp(l + (r - l) * boost), clamp(l + (g - l) * boost), clamp(l + (b - l) * boost)] as const;
}

export function Radio() {
  const actions = useMovieActions();
  const qc = useQueryClient();
  const pageRef = useRef<HTMLDivElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);

  const [scene, setScene] = useState<Scene>(
    () => SCENES[Math.floor(Math.random() * SCENES.length)] ?? SCENES[0]!,
  );
  const [lineup, setLineup] = useState<Channel[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [tuneNonce, setTuneNonce] = useState(0);
  const [power, setPower] = useState(true);
  const [muted, setMuted] = useState(false);
  const [tuning, setTuning] = useState(false);
  const [preparing, setPreparing] = useState(false);
  const [clip, setClip] = useState<{ src: string; name: string; timeMs: number } | null>(null);
  const [clipError, setClipError] = useState<string | null>(null);
  const [auto, setAuto] = useState(true);
  const [osd, setOsd] = useState(true);
  const [dialSpin, setDialSpin] = useState(() => rnd(0, 360));
  const [powerEpoch, setPowerEpoch] = useState(0);
  const [slideIdx, setSlideIdx] = useState(0);
  const [drift, setDrift] = useState(() => ({
    duration: rnd(10, 16),
    fx: rnd(-2, 2),
    fy: rnd(-2, 2),
    tx: rnd(-3, 3),
    ty: rnd(-3, 3),
    fs: rnd(1.05, 1.12),
    ts: rnd(1.13, 1.24),
  }));
  const [clock, setClock] = useState(() => Date.now());
  const [vh, setVh] = useState(() => (typeof window === "undefined" ? 900 : window.innerHeight));
  const sceneScale = Math.max(0.68, Math.min(0.86, (vh - 120) / 1100));

  const powerRef = useRef(power);
  powerRef.current = power;
  const clipRef = useRef(clip);
  clipRef.current = clip;
  const tuneTimer = useRef<number | null>(null);
  const osdTimer = useRef<number | null>(null);

  const runDial = useCallback(() => {
    setDialSpin((d) => d + rnd(120, 300));
  }, []);

  const showOsd = useCallback(() => {
    setOsd(true);
    if (osdTimer.current) window.clearTimeout(osdTimer.current);
    osdTimer.current = window.setTimeout(() => setOsd(false), rnd(4200, 5600));
  }, []);

  // 随机取一批影片（后端 ORDER BY random()，每次进入/重抽都不同）
  const loadLineup = useCallback(async (keepActive = false) => {
    setLoading((v) => v || !keepActive);
    setLoadError(null);
    try {
      const ids = await rpc<number[]>("movies.ids", {
        filter: {},
        sort: { field: "random", dir: "desc" },
      });
      if (!ids.length) {
        setLineup([]);
        setActiveId(null);
        setClip(null);
        return;
      }
      const picked = shuffle(ids).slice(0, Math.min(ids.length, 16));
      const cards = await rpc<MovieCard[]>("movies.cards", { ids: picked });
      const shuffledCards = shuffle(cards);
      const pool = Array.from({ length: 99 }, (_, i) => i + 1);
      const nums = shuffle(pool).slice(0, shuffledCards.length);
      const next: Channel[] = shuffledCards.map((movie, i) => ({ num: nums[i]!, movie }));
      setLineup(next);
      setActiveId((prev) => {
        if (keepActive && prev != null && next.some((c) => c.movie.id === prev)) return prev;
        return next[Math.floor(Math.random() * next.length)]?.movie.id ?? null;
      });
      setTuneNonce((n) => n + 1);
      runDial();
      showOsd();
    } catch (e) {
      setLoadError((e as Error).message);
    } finally {
      setLoading(false);
    }
  }, [runDial, showOsd]);

  useEffect(() => {
    void loadLineup();
    return () => {
      if (tuneTimer.current) window.clearTimeout(tuneTimer.current);
      if (osdTimer.current) window.clearTimeout(osdTimer.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const t = window.setInterval(() => setClock(Date.now()), 30_000);
    return () => window.clearInterval(t);
  }, []);

  // 按窗口高度缩放电视场景；高窗口把整组电视桌下移，地板随桌子一起移动，桌腿永远踩在木地板上
  useEffect(() => {
    const update = () => setVh(window.innerHeight);
    update();
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, []);

  const active = useMemo(
    () => lineup.find((c) => c.movie.id === activeId) ?? lineup[0] ?? null,
    [lineup, activeId],
  );

  const detailQ = useQuery({
    queryKey: ["radio", "detail", active?.movie.id],
    queryFn: () => rpc<{ detail: MovieDetail }>("movies.detail", { id: active!.movie.id }),
    enabled: !!active,
    staleTime: 5 * 60_000,
  });

  // 真正的播放：随机选一个时间点，让后台生成 60 秒可播放片段（带原片声音）
  useEffect(() => {
    if (!active) return;
    let cancelled = false;
    setClip(null);
    setClipError(null);
    setPreparing(true);
    setTuning(true);
    showOsd();
    void (async () => {
      try {
        const res = await qc.fetchQuery({
          queryKey: ["radio", "detail", active.movie.id],
          queryFn: () => rpc<{ detail: MovieDetail }>("movies.detail", { id: active.movie.id }),
          staleTime: 5 * 60_000,
        });
        if (cancelled) return;
        const files = res.detail.files.filter((f) => f.status === "online" && typeof f.durationMs === "number" && f.durationMs! > 5000);
        const primary = files.find((f) => f.isPrimary)?.durationMs;
        const longest = files.reduce((m, f) => Math.max(m, f.durationMs ?? 0), 0);
        const duration = primary ?? (longest > 0 ? longest : undefined) ?? Math.max(45, active.movie.runtimeMin ?? 90) * 60_000;
        // 随机起点：避开片头广告/片尾，同时保证留出足够片段长度
        const lo = Math.max(0, Math.floor(duration * 0.04));
        const hi = Math.max(lo + 1000, Math.floor(duration * 0.86));
        const timeMs = Math.floor(lo + Math.random() * (hi - lo));
        const r = await rpc<PreviewRpc>("highlights.preview", {
          id: active.movie.id,
          timeMs,
          durationMs: 60_000,
        });
        if (cancelled) return;
        setClip({ src: clipUrl(r.clip), name: r.clip, timeMs: r.timeMs });
      } catch (e) {
        if (cancelled) return;
        setClipError((e as Error).message);
        setPreparing(false);
        setTuning(false);
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active?.movie.id, tuneNonce]);

  // 播放状态与静音
  useEffect(() => {
    const v = videoRef.current;
    if (!v) return;
    v.volume = 0.62;
    v.muted = muted;
    if (power && clip && !tuning) {
      const p = v.play();
      if (p) {
        p.catch(() => {
          if (!muted) {
            // WebView 阻止带声音自动播放时降级静音，用户点一下静音按钮即可恢复声音
            setMuted(true);
            v.muted = true;
            void v.play().catch(() => {});
          }
        });
      }
    } else if (!power) {
      v.pause();
    }
  }, [muted, power, clip, tuning]);

  const onCanPlay = () => {
    setPreparing(false);
    if (!powerRef.current) {
      setTuning(false);
      return;
    }
    setTuning(false);
    const v = videoRef.current;
    if (v) {
      v.volume = 0.62;
      v.muted = muted;
      const p = v.play();
      if (p) {
        p.catch(() => {
          if (!muted) {
            setMuted(true);
            v.muted = true;
            void v.play().catch(() => {});
          }
        });
      }
    }
  };

  // 画面颜色采样 → 实时驱动环境光（墙面、机身、桌面、地板）
  useEffect(() => {
    const root = pageRef.current;
    if (!root) return;
    let raf = 0;
    let stopped = false;

    const setDefault = () => {
      const rgbL = rgbString(active?.movie.backdrop?.color ?? active?.movie.poster?.color, scene.dot);
      const rgbR = rgbString(active?.movie.poster?.color ?? active?.movie.backdrop?.color, scene.dot);
      const rgbC = rgbString(active?.movie.poster?.color ?? active?.movie.backdrop?.color, scene.dot);
      root.style.setProperty("--amb-l", rgbL);
      root.style.setProperty("--amb-r", rgbR);
      root.style.setProperty("--amb-t", rgbL);
      root.style.setProperty("--amb-b", rgbR);
      root.style.setProperty("--amb-c", rgbC);
      root.style.setProperty("--amb-power", "0.72");
    };

    if (!power || !clip) {
      setDefault();
      return;
    }

    const canvas = document.createElement("canvas");
    const W = 40;
    const H = 24;
    canvas.width = W;
    canvas.height = H;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) {
      setDefault();
      return;
    }

    // 平滑用当前值（从上一帧颜色逐渐过渡，避免颜色跳变）
    const cur = {
      l: [120, 150, 220, 1],
      r: [120, 150, 220, 1],
      t: [120, 150, 220, 1],
      b: [120, 150, 220, 1],
      c: [120, 150, 220, 1],
      power: 0.7,
    };
    let last = 0;

    const tick = (now: number) => {
      if (stopped) return;
      raf = requestAnimationFrame(tick);
      if (now - last < 130) return;
      last = now;
      const v = videoRef.current;
      if (!v || v.readyState < 2 || !v.videoWidth) return;
      try {
        ctx.drawImage(v, 0, 0, W, H);
        const data = ctx.getImageData(0, 0, W, H).data;
        type Acc = [number, number, number, number];
        const acc: Record<"l" | "r" | "t" | "b" | "c", Acc> = {
          l: [0, 0, 0, 0],
          r: [0, 0, 0, 0],
          t: [0, 0, 0, 0],
          b: [0, 0, 0, 0],
          c: [0, 0, 0, 0],
        };
        let lumSum = 0;
        let count = 0;
        const add = (a: Acc, r: number, g: number, b: number, w: number) => {
          a[0] += r * w;
          a[1] += g * w;
          a[2] += b * w;
          a[3] += w;
        };
        for (let y = 0; y < H; y++) {
          for (let x = 0; x < W; x++) {
            const i = (y * W + x) * 4;
            const r = data[i]!;
            const g = data[i + 1]!;
            const b = data[i + 2]!;
            const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            lumSum += lum;
            count++;
            // 亮部对环境的贡献更大，同时保底暗部也有微弱色光
            const w = Math.pow(lum / 255 + 0.06, 1.5);
            add(acc.c, r, g, b, w);
            if (x < W * 0.4) add(acc.l, r, g, b, w * (1 - x / (W * 0.4)));
            if (x > W * 0.6) add(acc.r, r, g, b, w * ((x - W * 0.6) / (W * 0.4)));
            if (y < H * 0.45) add(acc.t, r, g, b, w * (1 - y / (H * 0.45)));
            if (y > H * 0.55) add(acc.b, r, g, b, w * ((y - H * 0.55) / (H * 0.45)));
          }
        }
        const norm = (a: Acc) => {
          const w = Math.max(a[3], 0.001);
          const raw: [number, number, number] = [a[0] / w, a[1] / w, a[2] / w];
          return popColor(raw[0], raw[1], raw[2], 1.5);
        };
        const tl = norm(acc.l);
        const tr = norm(acc.r);
        const tt = norm(acc.t);
        const tb = norm(acc.b);
        const tc = norm(acc.c);
        const avgLum = lumSum / Math.max(1, count);
        const targetPower = Math.max(0.22, Math.min(1, 0.26 + (avgLum / 255) * 0.95));
        const lerp = (from: number[], to: readonly number[] | number[], k: number) =>
          from.map((v, idx) => v + ((typeof to[idx] === "number" ? to[idx]! : 0) - v) * k);
        cur.l = lerp(cur.l, tl, 0.22) as unknown as number[];
        cur.r = lerp(cur.r, tr, 0.22) as unknown as number[];
        cur.t = lerp(cur.t, tt, 0.22) as unknown as number[];
        cur.b = lerp(cur.b, tb, 0.22) as unknown as number[];
        cur.c = lerp(cur.c, tc, 0.22) as unknown as number[];
        cur.power += (targetPower - cur.power) * 0.2;
        const str = (arr: number[]) => `${Math.round(clamp(arr[0]!))} ${Math.round(clamp(arr[1]!))} ${Math.round(clamp(arr[2]!))}`;
        root.style.setProperty("--amb-l", str(cur.l));
        root.style.setProperty("--amb-r", str(cur.r));
        root.style.setProperty("--amb-t", str(cur.t));
        root.style.setProperty("--amb-b", str(cur.b));
        root.style.setProperty("--amb-c", str(cur.c));
        root.style.setProperty("--amb-power", cur.power.toFixed(3));
      } catch {
        // 某些环境下 canvas 被跨域污染，退回封面主色即可
        setDefault();
        stopped = true;
        cancelAnimationFrame(raf);
      }
    };
    raf = requestAnimationFrame(tick);
    return () => {
      stopped = true;
      cancelAnimationFrame(raf);
    };
  }, [clip, power, active?.movie.id, scene.dot]);

  // 备用图片轮播（片段还没准备好、或生成失败时显示）
  const slides = useMemo(() => {
    const arts = detailQ.data?.detail.artworks ?? [];
    const rank: Record<string, number> = { backdrop: 0, still: 1, poster: 2, dvdcover: 3 };
    const usable = arts
      .filter((a: Artwork) => !a.broken && rank[a.type] !== undefined)
      .sort((a, b) => rank[a.type]! - rank[b.type]!);
    if (usable.length) return usable.slice(0, 12).map((a) => ({ id: a.id, type: a.type, color: a.color }));
    const m = active?.movie;
    if (!m) return [];
    return [
      { ref: m.backdrop, type: "backdrop" },
      { ref: m.still, type: "still" },
      { ref: m.poster, type: "poster" },
      { ref: m.altPoster, type: "altPoster" },
    ]
      .filter((x): x is { ref: NonNullable<typeof x.ref>; type: string } => !!x.ref)
      .map((x) => ({ id: x.ref.id, type: x.type, color: x.ref.color ?? null }));
  }, [detailQ.data, active]);

  useEffect(() => {
    setSlideIdx(0);
  }, [active?.movie.id]);

  useEffect(() => {
    if (!power || clip || slides.length === 0) return;
    const t = window.setTimeout(
      () => {
        setSlideIdx((i) => (i + 1) % slides.length);
        setDrift({
          duration: rnd(10, 16),
          fx: rnd(-2, 2),
          fy: rnd(-2, 2),
          tx: rnd(-3, 3),
          ty: rnd(-3, 3),
          fs: rnd(1.05, 1.12),
          ts: rnd(1.13, 1.24),
        });
      },
      rnd(6500, 11000),
    );
    return () => window.clearTimeout(t);
  }, [power, clip, slides, slideIdx]);

  const slide = slides.length ? slides[slideIdx % slides.length] : null;
  const ambient = slide?.color || active?.movie.poster?.color || active?.movie.backdrop?.color || scene.dot;
  const channelNum = active?.num ?? 0;
  const movie = active?.movie;

  const switchChannel = useCallback(
    (target: Channel | null) => {
      if (!target) return;
      if (!powerRef.current) {
        setPower(true);
        powerRef.current = true;
        setPowerEpoch((v) => v + 1);
      }
      setActiveId(target.movie.id);
      setTuneNonce((n) => n + 1);
      runDial();
      showOsd();
    },
    [runDial, showOsd],
  );

  const switchRandom = useCallback(
    (step?: 1 | -1) => {
      const others = lineup.filter((c) => c.movie.id !== active?.movie.id);
      if (!others.length) return;
      if (step) {
        const idx = lineup.findIndex((c) => c.movie.id === active?.movie.id);
        const nextIdx =
          (idx + step + lineup.length + Math.floor(Math.random() * (lineup.length - 1)) + 1) % lineup.length;
        const target = lineup[nextIdx];
        switchChannel(
          target && target.movie.id !== active?.movie.id
            ? target
            : (others[Math.floor(Math.random() * others.length)] ?? null),
        );
        return;
      }
      switchChannel(others[Math.floor(Math.random() * others.length)] ?? null);
    },
    [lineup, active?.movie.id, switchChannel],
  );

  const togglePower = useCallback(() => {
    const next = !powerRef.current;
    powerRef.current = next;
    setPower(next);
    setPowerEpoch((v) => v + 1);
    if (next) {
      showOsd();
      setTuning(true);
      if (!clipRef.current) {
        setTuneNonce((n) => n + 1);
      } else {
        if (tuneTimer.current) window.clearTimeout(tuneTimer.current);
        tuneTimer.current = window.setTimeout(() => setTuning(false), rnd(460, 780));
        const v = videoRef.current;
        if (v) {
          v.volume = 0.62;
          v.muted = muted;
          void v.play().catch(() => {});
        }
      }
    } else {
      setTuning(false);
      if (osdTimer.current) window.clearTimeout(osdTimer.current);
      videoRef.current?.pause();
    }
  }, [muted, showOsd]);

  const toggleMute = useCallback(() => {
    setMuted((m) => {
      const next = !m;
      const v = videoRef.current;
      if (v) {
        v.muted = next;
        v.volume = 0.62;
        if (!next && powerRef.current) void v.play().catch(() => {});
      }
      return next;
    });
  }, []);

  // 自动漫游：开机且开启时，每隔随机 28–52 秒换一台（每台都会重新随机影片与起点）
  useEffect(() => {
    if (!auto || !power || lineup.length < 2) return;
    const t = window.setTimeout(() => switchRandom(), rnd(28_000, 52_000));
    return () => window.clearTimeout(t);
  }, [auto, power, lineup.length, active?.movie.id, clip?.src, switchRandom]);

  // 键盘：← / → 调台，M 静音，P 电源
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (t.closest?.("input, textarea, [contenteditable]")) return;
      if (e.key === "ArrowRight") {
        e.preventDefault();
        switchRandom(1);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        switchRandom(-1);
      } else if (e.key.toLowerCase() === "m") {
        e.preventDefault();
        toggleMute();
      } else if (e.key.toLowerCase() === "p") {
        e.preventDefault();
        togglePower();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [switchRandom, togglePower, toggleMute]);

  const isOn = power;

  return (
    <div
      ref={pageRef}
      className={cn(
        "radio-page relative flex h-full min-h-0 flex-col overflow-hidden text-white",
        isOn ? "amb-on" : "amb-off",
      )}
      style={{ background: scene.bg, "--amb-c": rgbString(ambient, scene.dot) } as CSSProperties}
    >
      <style>{RADIO_CSS}</style>

      {/* 房间背景 */}
      <div className="pointer-events-none absolute inset-0" style={{ background: scene.bg }} />
      <div
        className="pointer-events-none absolute inset-0 opacity-35 mix-blend-soft-light"
        style={{ backgroundImage: scene.wallPattern, backgroundSize: "auto" }}
      />
      <div className="radio-wall-panels pointer-events-none absolute inset-0" aria-hidden />
      <div className="radio-lamp-glow pointer-events-none absolute inset-0" aria-hidden style={{ "--lamp": scene.lamp } as CSSProperties} />
      {/* 电视画面投射到房间墙面上的环境光（颜色实时取自视频） */}
      <div className="radio-wall-wash pointer-events-none absolute inset-0" aria-hidden />
      <div
        className="pointer-events-none absolute top-[8%] right-[8%] size-[420px] rounded-full blur-[90px] transition-opacity duration-1000"
        style={{ background: scene.lamp, opacity: isOn ? 0.1 : 0.16 }}
      />
      {scene.rain && (
        <>
          <div className="radio-rain pointer-events-none absolute inset-0 opacity-45" />
          <div className="radio-rain pointer-events-none absolute inset-0 opacity-25 [animation-duration:0.6s] [background-size:130px_160px]" />
        </>
      )}
      <div className="pointer-events-none absolute inset-0 bg-[radial-gradient(120%_100%_at_50%_45%,transparent_35%,rgba(0,0,0,0.62)_100%)]" />

      {/* 顶部标题 */}
      <header className="relative z-10 flex flex-wrap items-end justify-between gap-3 px-8 pt-4">
        <div>
          <div className="flex items-center gap-2 text-caption font-semibold tracking-[0.28em] text-white/55 uppercase">
            <RadioTower className="size-4" style={{ color: scene.dot }} />
            Cinebox Radio · 午夜放映电台
          </div>
          <h1 className="mt-1 font-serif text-[34px] leading-tight tracking-wide text-white/95">
            把片库调到一个频道
          </h1>
          <p className="mt-1 text-body text-white/50">随机抽台 · 随机起播 · 真电影片段 · 画面色彩实时映进房间</p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={toggleMute}
            className={cn(
              "flex items-center gap-2 rounded-full border px-3 py-1.5 text-caption backdrop-blur-md transition-colors",
              muted
                ? "border-white/10 bg-black/35 text-white/60 hover:text-white"
                : "border-white/20 bg-white/10 text-white/85 hover:bg-white/15",
            )}
            title="静音 / 取消静音（M）"
          >
            {muted ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
            {muted ? "已静音" : "声音 62%"}
          </button>
          <div className="flex items-center gap-2 rounded-full border border-white/10 bg-black/25 px-3 py-1.5 text-caption text-white/65 backdrop-blur-md">
            {fmtHour(clock)}
          </div>
        </div>
      </header>

      <main className="relative z-10 mx-auto grid w-full max-w-[1480px] flex-1 grid-cols-1 items-start gap-8 px-6 pt-1 pb-6 xl:grid-cols-[minmax(0,1fr)_360px] xl:px-10">
        {/* 左侧：摆在电视桌上的 CRT 电视 */}
        <section className="flex min-w-0 flex-col items-center justify-center">
          <div
            className="radio-scene relative flex w-full max-w-[940px] flex-col items-center pt-0"
            style={{
              transform: `scale(${sceneScale})`,
              transformOrigin: "top center",
              marginBottom: `${Math.round(-(1 - sceneScale) * 810)}px`,
            }}
          >
            {/* 电视画面投到背后的彩色光晕 */}
            <div className="radio-ambient-field pointer-events-none" aria-hidden>
              <div className="amb-glow amb-glow-c" />
              <div className="amb-glow amb-glow-l" />
              <div className="amb-glow amb-glow-r" />
            </div>

            {/* 兔耳天线 */}
            <div className="pointer-events-none relative z-0 h-[56px] w-[270px]">
              <div className="radio-antenna -left-[4px] bottom-0 h-[96px] origin-bottom-right [transform:rotate(-34deg)]" />
              <div className="radio-antenna -right-[4px] bottom-0 h-[96px] origin-bottom-left [transform:rotate(31deg)]" />
              <div className="absolute bottom-0 left-1/2 h-3 w-16 -translate-x-1/2 rounded-full bg-gradient-to-b from-zinc-700 to-black shadow-[0_2px_6px_rgba(0,0,0,0.6)]" />
            </div>

            {/* CRT 机身 */}
            <div className="crt-cabinet relative z-20 w-[66%] rounded-[46px] px-5 pt-5 pb-4 sm:px-5 sm:pt-5">
              <div className="relative rounded-[36px] bg-gradient-to-b from-[#090807] via-[#121110] to-[#0a0908] p-3 shadow-[inset_0_2px_3px_rgba(255,255,255,0.12),inset_0_-4px_10px_rgba(0,0,0,0.9),0_4px_12px_rgba(0,0,0,0.65)]">
                {/* 屏幕 */}
                <div className="crt-screen relative aspect-[4/3] w-full overflow-hidden rounded-[28px] bg-[#05070a]">
                  {loading ? (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-[#090d12] text-white/70">
                      <Spinner />
                      <span className="font-mono text-sm tracking-[0.25em] text-white/55">正在搜索信号…</span>
                    </div>
                  ) : loadError ? (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-[#090d12] px-8 text-center">
                      <span className="font-mono text-sm text-red-300">信号中断</span>
                      <span className="max-w-sm text-caption text-white/55">{loadError}</span>
                      <Button size="sm" variant="outline" icon={<RefreshCw />} onClick={() => void loadLineup()}>
                        重新搜索
                      </Button>
                    </div>
                  ) : !lineup.length ? (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-[#070b10] text-center text-white/60">
                      <div className="font-mono text-2xl tracking-[0.25em] text-white/60">NO SIGNAL</div>
                      <div className="text-caption">片库里还没有电影，先添加一个媒体库吧。</div>
                    </div>
                  ) : (
                    <>
                      <div
                        key={powerEpoch}
                        className={cn(
                          "radio-content absolute inset-0",
                          isOn ? "radio-content-on" : "radio-content-off",
                        )}
                      >
                        {/* 真电影片段；未就绪/失败时退回封面与剧照轮播 */}
                        {clip && isOn ? (
                          <video
                            key={clip.src}
                            ref={videoRef}
                            src={clip.src}
                            crossOrigin="anonymous"
                            autoPlay
                            loop
                            playsInline
                            muted={muted}
                            onCanPlay={onCanPlay}
                            onError={() => {
                              setClipError("片段无法在电视里解码");
                              setPreparing(false);
                              setTuning(false);
                            }}
                            className={cn(
                              "absolute inset-0 size-full object-cover",
                              tuning && "invisible",
                            )}
                          />
                        ) : slide ? (
                          <img
                            key={`${active?.movie.id}-${slide.id}-${slideIdx}`}
                            src={imageUrl(slide.id, 1280)}
                            alt=""
                            draggable={false}
                            className={cn(
                              "radio-drift absolute inset-0 size-full object-cover",
                              tuning && "invisible",
                            )}
                            style={
                              {
                                "--fx": `${drift.fx}%`,
                                "--fy": `${drift.fy}%`,
                                "--tx": `${drift.tx}%`,
                                "--ty": `${drift.ty}%`,
                                "--fs": drift.fs,
                                "--ts": drift.ts,
                                "--dur": `${drift.duration}s`,
                              } as CSSProperties
                            }
                          />
                        ) : (
                          <div
                            className={cn(
                              "absolute inset-0 flex items-center justify-center",
                              tuning && "invisible",
                            )}
                            style={{
                              background: `radial-gradient(circle at 40% 35%, ${ambient}66, #080b12 70%)`,
                            }}
                          >
                            <CardFallback title={movie?.title ?? ""} />
                          </div>
                        )}
                        <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/65 via-transparent to-black/20" />
                        {/* CRT 叠加效果 */}
                        <div className="radio-grain pointer-events-none absolute inset-0" />
                        <div className="radio-scanlines pointer-events-none absolute inset-0" />
                        <div className="radio-beam pointer-events-none absolute inset-x-0" />
                        <div className="radio-vignette pointer-events-none absolute inset-0" />
                        <div className="radio-glass pointer-events-none absolute inset-0" />

                        {/* 调台/接收信号雪花 */}
                        {tuning && (
                          <div className="radio-static absolute inset-0 z-20">
                            <div
                              className="radio-static-noise absolute inset-0"
                              style={{ backgroundImage: NOISE_BG }}
                            />
                            <div className="radio-roll absolute inset-x-0" />
                            <div className="absolute inset-0 flex flex-col items-center justify-center gap-2">
                              <span className="radio-osd-text font-mono text-4xl font-bold tracking-[0.3em] text-white/85 sm:text-5xl">
                                CH {pad2(channelNum)}
                              </span>
                              <span className="font-mono text-[11px] tracking-[0.28em] text-white/55">
                                {preparing ? "正在接收信号…" : "TUNING"}
                              </span>
                            </div>
                          </div>
                        )}

                        {/* 台标 */}
                        <div
                          className={cn(
                            "absolute top-4 left-5 z-10 flex items-center gap-2 font-mono text-[13px] tracking-[0.18em] text-white/85 transition-opacity duration-700",
                            isOn && !tuning ? "opacity-100" : "opacity-0",
                          )}
                        >
                          <span className="rounded-[3px] bg-white/15 px-1.5 py-0.5 backdrop-blur-sm">
                            CH {pad2(channelNum)}
                          </span>
                          <span className="text-[11px] text-white/55">CINEBOX</span>
                        </div>
                        <div
                          className={cn(
                            "absolute top-4 right-5 z-10 flex items-center gap-2 font-mono text-[11px] tracking-[0.2em] text-white/55 transition-opacity duration-700",
                            isOn && !tuning ? "opacity-100" : "opacity-0",
                          )}
                        >
                          {muted && <VolumeX className="size-3 text-red-300/80" />}
                          {auto ? "AUTO" : "MANUAL"} · {fmtHour(clock)}
                        </div>

                        {/* 换台时的节目 OSD */}
                        {movie && (
                          <div
                            className={cn(
                              "absolute inset-x-0 bottom-0 z-10 flex items-end justify-between gap-4 p-5 transition-opacity duration-700 sm:p-6",
                              osd && isOn && !tuning ? "opacity-100" : "opacity-0",
                            )}
                          >
                            <div className="max-w-[76%]">
                              <div className="font-mono text-[11px] tracking-[0.24em] text-white/60">
                                正在放映 · {pad2(channelNum)} 频道
                                {clip ? ` · 随机起点 ${fmtClock(clip.timeMs)}` : ""}
                              </div>
                              <div className="radio-osd-text mt-1 truncate text-[25px] leading-tight font-bold text-white sm:text-[29px]">
                                {movie.title}
                              </div>
                              <div className="mt-1 flex flex-wrap items-center gap-2 font-mono text-[12px] text-white/70">
                                {movie.year && <span>{movie.year}</span>}
                                {movie.rating != null && <span>★ {movie.rating.toFixed(1)}</span>}
                                {movie.genres.slice(0, 2).map((g) => (
                                  <span key={g} className="rounded-sm bg-white/10 px-1.5 py-0.5">
                                    {g}
                                  </span>
                                ))}
                              </div>
                            </div>
                            <div className="hidden shrink-0 text-right font-mono text-[11px] leading-relaxed text-white/55 sm:block">
                              <div>VOL 62% · M 静音</div>
                              <div>STEREO · 4:3</div>
                              <div>{auto ? "自动漫游中" : "手动调台中"}</div>
                            </div>
                          </div>
                        )}
                      </div>

                      {/* 生成失败提示（仍保留剧照轮播） */}
                      {clipError && isOn && !tuning && (
                        <div className="absolute bottom-3 left-1/2 z-20 -translate-x-1/2 rounded-full border border-white/10 bg-black/60 px-3 py-1 font-mono text-[10px] tracking-wide text-white/60 backdrop-blur-md">
                          片段生成失败，已切回剧照：{clipError.slice(0, 42)}
                        </div>
                      )}
                    </>
                  )}

                  {/* 关机后的黑屏反光 */}
                  {!isOn && (
                    <div className="absolute inset-0 z-30 flex flex-col items-center justify-center gap-2 bg-[#050608] transition-opacity duration-500">
                      <div className="radio-screen-gloss pointer-events-none absolute inset-0" />
                      <Power className="size-5 text-white/25" />
                      <span className="font-mono text-[11px] tracking-[0.22em] text-white/30">
                        已关机 · 按下电源键开机
                      </span>
                    </div>
                  )}
                </div>
              </div>

              {/* 机身底部：铭牌、旋钮、电源 */}
              <div className="mt-3 flex items-center justify-between gap-3 px-2 pb-1 sm:px-4">
                <div className="flex items-center gap-2">
                  <span className="rounded-full border border-white/15 bg-black/25 px-2.5 py-1 font-mono text-[10px] tracking-[0.22em] text-white/55">
                    CINEBOX · COLOR TV
                  </span>
                  <span
                    className={cn(
                      "size-1.5 rounded-full transition-all",
                      isOn ? "bg-red-500 shadow-[0_0_8px_2px_rgba(239,68,68,0.75)]" : "bg-white/15",
                    )}
                  />
                </div>
                <div className="flex items-center gap-3">
                  <button
                    type="button"
                    aria-label="旋转频道旋钮换台"
                    onClick={() => {
                      if (isOn) switchRandom();
                    }}
                    className="group relative size-11 rounded-full border border-black/50 bg-[radial-gradient(circle_at_35%_30%,#5a5a5f,#1c1c20_65%)] shadow-[0_3px_6px_rgba(0,0,0,0.7),inset_0_1px_1px_rgba(255,255,255,0.25)] transition-transform active:scale-95"
                    title="调台"
                  >
                    <span
                      className="absolute top-1/2 left-1/2 h-[17px] w-[2px] origin-bottom rounded-full bg-white/80 transition-transform duration-500 ease-out"
                      style={{ transform: `translate(-50%, -100%) rotate(${dialSpin}deg)` }}
                    />
                    <span className="absolute inset-0 rounded-full shadow-[inset_0_0_0_5px_rgba(0,0,0,0.18)]" />
                  </button>
                  <button
                    type="button"
                    aria-label={isOn ? "关闭电视" : "打开电视"}
                    onClick={togglePower}
                    className={cn(
                      "flex size-9 items-center justify-center rounded-full border border-black/50 shadow-[0_3px_6px_rgba(0,0,0,0.7),inset_0_1px_1px_rgba(255,255,255,0.3)] transition-all active:scale-95",
                      isOn
                        ? "bg-[radial-gradient(circle_at_35%_30%,#e65d5d,#8a1f24_65%)]"
                        : "bg-[radial-gradient(circle_at_35%_30%,#4a4a4f,#1e1e22_65%)]",
                    )}
                    title={isOn ? "关闭电视" : "打开电视"}
                  >
                    <Power className="size-4 text-white/85" />
                  </button>
                </div>
              </div>
              {/* 扬声器格栅 */}
              <div className="pointer-events-none absolute top-1/2 right-0 hidden h-24 w-1.5 -translate-y-1/2 flex-col gap-[3px] opacity-45 sm:flex">
                {Array.from({ length: 12 }).map((_, i) => (
                  <span key={i} className="h-[3px] w-full rounded-full bg-black/60" />
                ))}
              </div>
              {/* 机身接收环境光 */}
              <div className="crt-ambient-overlay pointer-events-none absolute inset-0 rounded-[46px]" aria-hidden />
              {/* CRT 的木质机脚，让机身真正落在桌面上 */}
              <div className="crt-foot left-[9%]" />
              <div className="crt-foot right-[9%]" />
            </div>

            {/* 木质电视桌（有透视桌面、厚台面、抽屉柜体、斜腿和下层隔板） */}
            <div className="relative z-10 -mt-[20px] w-full">
              {/* 有透视的桌面（后窄前宽） */}
              <div className="table-top-plane relative h-[44px] w-full">
                <div className="table-top-surface absolute inset-0">
                  <div className="table-ambient pointer-events-none absolute inset-0" aria-hidden />
                </div>
                {/* 桌面左侧：叠放的录像带 */}
                <div className="pointer-events-none absolute bottom-[9px] left-[4.2%] z-30 flex flex-col items-start">
                  {["#d1aa70", "#7c93ad", "#b07474", "#dcc690", "#8f7fa8"].map((c, i) => (
                    <div
                      key={c}
                      className="vhs-tape relative flex h-[14px] w-[88px] items-center justify-center rounded-[2px] text-[6px] font-semibold tracking-[0.2em] text-black/55"
                      style={{
                        background: `linear-gradient(180deg, ${c} 0%, ${c} 45%, rgba(0,0,0,0.32) 100%)`,
                        transform: `translateX(${i % 2 === 0 ? 0 : 5}px) rotate(${(i - 2) * 0.8}deg)`,
                      }}
                    >
                      <span className="rounded-[1px] border border-black/20 bg-white/55 px-1.5 py-[1px] text-[6px] leading-none text-black/70">
                        VHS
                      </span>
                      <span className="prop-ambient pointer-events-none absolute inset-0" />
                    </div>
                  ))}
                  <div className="mt-[2px] h-[5px] w-[104px] rounded-[100%] bg-black/55 blur-[3px]" />
                </div>

                {/* 桌面右侧：复古小台灯 */}
                <div className="pointer-events-none absolute top-[-43px] right-[3.4%] z-30 flex flex-col items-center">
                  <div className="relative h-[86px] w-[64px]">
                    <div
                      className="absolute top-0 left-1/2 h-[40px] w-[62px] -translate-x-1/2 rounded-t-[100%]"
                      style={{
                        clipPath: "polygon(18% 0, 82% 0, 100% 100%, 0 100%)",
                        background: `linear-gradient(180deg, ${scene.lamp}cc 0%, ${scene.lamp}99 45%, #5a331c 100%)`,
                        boxShadow: `0 0 28px ${scene.lamp}66`,
                      }}
                    >
                      <span
                        className="absolute top-[2px] left-1/2 h-[5px] w-[16px] -translate-x-1/2 rounded-[100%]"
                        style={{ background: `linear-gradient(90deg, transparent, ${scene.lamp}, transparent)` }}
                      />
                      <span className="absolute inset-0 bg-[repeating-linear-gradient(90deg,rgba(0,0,0,0.16)_0_1px,transparent_1px_5px)] opacity-60" />
                    </div>
                    <div className="absolute top-[36px] left-1/2 h-[8px] w-[46px] -translate-x-1/2 rounded-[100%] bg-[radial-gradient(ellipse,rgba(255,214,150,0.75),transparent_72%)] blur-[3px]" />
                    <div className="absolute top-[40px] left-1/2 h-[44px] w-[6px] -translate-x-1/2 rounded-full bg-[linear-gradient(90deg,#3b2414,#8a5c34_45%,#2e1b0e)] shadow-[0_2px_4px_rgba(0,0,0,0.5)]" />
                    <div className="absolute bottom-[2px] left-1/2 h-[16px] w-[48px] -translate-x-1/2 rounded-[50%_50%_46%_46%/70%_70%_30%_30%] bg-[linear-gradient(145deg,#6d4a2b,#2d1a0c)] shadow-[0_5px_8px_rgba(0,0,0,0.6),inset_0_1px_0_rgba(255,220,170,0.28)]" />
                    <span className="prop-ambient absolute inset-0 rounded-[40%]" />
                  </div>
                  <div className="-mt-[2px] h-[5px] w-[68px] rounded-[100%] bg-black/55 blur-[3px]" />
                </div>

                {/* 电视压在桌面上的接触阴影 */}
                <div className="pointer-events-none absolute top-[20px] left-1/2 h-[14px] w-[64%] -translate-x-1/2 rounded-[100%] bg-black/65 blur-[7px]" />
              </div>

              {/* 台面厚前沿 */}
              <div className="table-lip relative -mt-px h-[14px] w-full">
                <div className="table-ambient pointer-events-none absolute inset-0 opacity-80" aria-hidden />
              </div>

              {/* 柜体与双抽屉 */}
              <div className="table-body relative mx-auto mt-[2px] flex h-[74px] w-[97%] items-center gap-0 rounded-b-[9px] px-3.5">
                <div className="table-drawer relative flex h-[52px] flex-1 items-center justify-center">
                  <span className="drawer-knob" />
                  <span className="prop-ambient pointer-events-none absolute inset-0 rounded-[4px]" />
                </div>
                <div className="h-[56px] w-[14px] shrink-0 bg-[linear-gradient(90deg,rgba(0,0,0,0.35),rgba(255,220,170,0.10)_45%,rgba(0,0,0,0.38))]" />
                <div className="table-drawer relative flex h-[52px] flex-1 items-center justify-center">
                  <span className="drawer-knob" />
                  <span className="prop-ambient pointer-events-none absolute inset-0 rounded-[4px]" />
                </div>
                <div className="table-ambient pointer-events-none absolute inset-0 rounded-b-[9px] opacity-50" aria-hidden />
              </div>

              {/* 四条斜腿：后腿更短更暗，前腿是锥形车木腿 + 黄铜脚套 + 顶部安装座 */}
              <div className="table-leg table-leg-back left-[19%] -rotate-[2deg] brightness-[0.42]" style={{ top: 124, height: 86 }}>
                <span className="leg-shaft" />
              </div>
              <div className="table-leg table-leg-back right-[19%] rotate-[2deg] brightness-[0.42]" style={{ top: 124, height: 86 }}>
                <span className="leg-shaft" />
              </div>
              <div className="table-leg left-[8%] -rotate-[4.5deg] z-20" style={{ top: 130, height: 104 }}>
                <span className="leg-shaft" />
                <span className="leg-collar" />
                <span className="leg-cap" />
              </div>
              <div className="table-leg right-[8%] rotate-[4.5deg] z-20" style={{ top: 130, height: 104 }}>
                <span className="leg-shaft" />
                <span className="leg-collar" />
                <span className="leg-cap" />
              </div>

              {/* 下层隔板与杂物 */}
              <div className="absolute top-[180px] left-[8.5%] z-10 h-[9px] w-[83%] rounded-[5px] bg-[linear-gradient(180deg,#6a4526_0%,#4a2e18_45%,#24130a_100%)] shadow-[0_8px_14px_rgba(0,0,0,0.58),inset_0_1px_0_rgba(255,215,165,0.25)]">
                <div className="table-ambient pointer-events-none absolute inset-0 rounded-[5px]" aria-hidden />
              </div>
              <div className="pointer-events-none absolute top-[152px] left-[17%] z-10 flex items-end gap-[3px]">
                {["#b38555", "#7389a4", "#a66767", "#d1ba86", "#8776a6"].map((c, i) => (
                  <span
                    key={c}
                    className="block w-[13px] rounded-[1px] border border-black/40 shadow-[0_2px_4px_rgba(0,0,0,0.5)]"
                    style={{ height: 22 + ((i * 8) % 13), background: `linear-gradient(180deg, ${c}, rgba(0,0,0,0.35))` }}
                  />
                ))}
              </div>
              <div className="pointer-events-none absolute top-[156px] left-[55%] z-10 flex items-end gap-[2px]">
                {Array.from({ length: 7 }).map((_, i) => (
                  <span
                    key={i}
                    className="block h-[26px] w-[7px] rounded-[1px] border border-black/50 shadow-[0_2px_3px_rgba(0,0,0,0.5)]"
                    style={{ background: `linear-gradient(180deg, ${i % 2 ? "#d8c08c" : "#4b4e58"}, rgba(0,0,0,0.4))` }}
                  />
                ))}
              </div>
              <div className="pointer-events-none absolute top-[152px] right-[15%] z-10 h-[27px] w-[72px] rounded-[4px] border border-black/45 bg-[linear-gradient(180deg,#3d4049,#14161a)] shadow-[0_4px_8px_rgba(0,0,0,0.6)]">
                <span className="absolute top-2 left-3 h-[15px] w-[26px] rounded-[2px] border border-white/5 bg-[radial-gradient(circle_at_40%_35%,#2c3038,#0b0c10)]" />
                <span className="absolute top-[11px] right-3 size-1.5 rounded-full bg-red-400/75 shadow-[0_0_5px_rgba(248,113,113,0.7)]" />
                <span className="absolute right-6 bottom-[7px] h-[3px] w-5 rounded-full bg-white/15" />
              </div>
              {/* 与桌子绑定的木地板、踢脚线和地毯：随场景一起缩放，桌腿始终踩在上面 */}
              <div className="table-floor" aria-hidden>
                <div className="radio-floor-wood absolute inset-0" />
                <div className="radio-floor-sheen absolute inset-0" />
                <div className="table-floor-ambient absolute inset-0" />
                <div className="table-floor-baseboard absolute inset-x-0 top-0" />
              </div>
              <div className="radio-rug table-rug" aria-hidden />
              {/* 桌腿占位，使容器高度包含桌腿，桌脚、地毯与地板阴影才能对齐 */}
              <div className="pointer-events-none h-[104px]" aria-hidden />
              {/* 地板上的环境光与阴影 */}
              <div className="radio-floor-spill pointer-events-none absolute -bottom-1 left-1/2 h-20 w-[96%] -translate-x-1/2 rounded-[100%] blur-2xl" aria-hidden />
              <div className="pointer-events-none absolute bottom-0 left-1/2 h-[26px] w-[78%] -translate-x-1/2 rounded-[100%] bg-black/65 blur-xl" />
              <div className="pointer-events-none absolute bottom-0 left-[4.2%] h-[15px] w-[11%] rounded-[100%] bg-black/75 blur-md" />
              <div className="pointer-events-none absolute right-[4.2%] bottom-0 h-[15px] w-[11%] rounded-[100%] bg-black/75 blur-md" />
              <div className="pointer-events-none absolute bottom-[6px] left-[15.5%] h-[11px] w-[9%] rounded-[100%] bg-black/55 blur-md" />
              <div className="pointer-events-none absolute right-[15.5%] bottom-[6px] h-[11px] w-[9%] rounded-[100%] bg-black/55 blur-md" />
            </div>
          </div>
        </section>

        {/* 右侧：遥控器 / 节目单 / 氛围 */}
        <aside className="relative z-20 flex w-full flex-col gap-4 xl:sticky xl:top-4 xl:max-h-[calc(100vh-120px)] xl:overflow-y-auto xl:pr-1 xl:[scrollbar-width:thin]">
          {/* 信号状态 */}
          <div className="flex items-center justify-between rounded-2xl border border-white/10 bg-black/30 px-4 py-3 backdrop-blur-xl">
            <div className="flex items-center gap-2.5">
              <span
                className={cn(
                  "size-2 rounded-full",
                  isOn ? "animate-pulse bg-red-500 shadow-[0_0_10px_2px_rgba(239,68,68,0.6)]" : "bg-white/20",
                )}
              />
              <div>
                <div className="font-mono text-[10px] tracking-[0.22em] text-white/45">
                  {isOn ? (preparing || tuning ? "TUNING" : "ON AIR") : "STANDBY"}
                </div>
                <div className="text-body font-medium text-white/90">
                  {isOn ? (preparing ? "正在截取影片片段…" : tuning ? "正在接通信号…" : "正在接收信号") : "电视已关闭"}
                </div>
              </div>
            </div>
            <div className="text-right font-mono">
              <div className="text-[10px] tracking-[0.2em] text-white/40">CHANNEL</div>
              <div className="text-2xl leading-none font-bold tracking-wider text-white/90">{pad2(channelNum)}</div>
            </div>
          </div>

          {/* 当前节目 */}
          <div className="rounded-2xl border border-white/10 bg-black/30 p-4 backdrop-blur-xl">
            <div className="mb-3 flex items-center justify-between">
              <span className="flex items-center gap-1.5 text-caption font-semibold tracking-[0.18em] text-white/55 uppercase">
                <Sparkles className="size-3.5" style={{ color: scene.dot }} />
                今晚放映
              </span>
              {movie?.rating != null && (
                <span className="font-mono text-caption text-amber-200/85">★ {movie.rating.toFixed(1)}</span>
              )}
            </div>
            {movie ? (
              <>
                <div className="flex gap-3">
                  <div className="relative h-[104px] w-[72px] shrink-0 overflow-hidden rounded-lg bg-white/5 shadow-lg">
                    {movie.poster ? (
                      <img src={imageUrl(movie.poster.id, 400)} alt="" className="size-full object-cover" />
                    ) : (
                      <CardFallback title={movie.title} />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <h2 className="line-clamp-2 text-[17px] leading-snug font-semibold text-white/95">
                      {movie.title}
                    </h2>
                    <div className="mt-1 font-mono text-caption text-white/45">
                      {[movie.year, movie.runtimeMin ? `${movie.runtimeMin} 分钟` : null, movie.resolution ? `${movie.resolution}p` : null]
                        .filter(Boolean)
                        .join(" · ")}
                    </div>
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {movie.genres.slice(0, 3).map((g) => (
                        <span key={g} className="rounded-full border border-white/10 bg-white/5 px-2 py-0.5 text-[11px] text-white/65">
                          {g}
                        </span>
                      ))}
                    </div>
                    {clip && (
                      <div className="mt-2 font-mono text-[11px] text-white/45">
                        随机起点 {fmtClock(clip.timeMs)}
                      </div>
                    )}
                  </div>
                </div>
                {detailQ.data?.detail.overview && (
                  <p className="mt-3 line-clamp-3 text-caption leading-relaxed text-white/55">
                    {detailQ.data.detail.overview}
                  </p>
                )}
                <div className="mt-4 flex gap-2">
                  <Link to="/movie/$id" params={{ id: String(movie.id) }} className="flex-1">
                    <Button size="sm" variant="outline" icon={<ExternalLink />} className="w-full">
                      看详情
                    </Button>
                  </Link>
                  <Button
                    size="sm"
                    variant="primary"
                    icon={<Play className="fill-current" />}
                    disabled={movie.offline}
                    onClick={() => void actions.play(movie)}
                  >
                    播放
                  </Button>
                </div>
              </>
            ) : (
              <div className="py-4 text-center text-caption text-white/45">暂无节目</div>
            )}
          </div>

          {/* 调台控制 */}
          <div className="rounded-2xl border border-white/10 bg-black/30 p-4 backdrop-blur-xl">
            <div className="mb-3 flex items-center justify-between">
              <span className="text-caption font-semibold tracking-[0.18em] text-white/55 uppercase">调台</span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={toggleMute}
                  className={cn(
                    "flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] transition-colors",
                    muted
                      ? "border-white/10 bg-white/5 text-white/45 hover:text-white/80"
                      : "border-sky-400/35 bg-sky-400/10 text-sky-100",
                  )}
                >
                  {muted ? <VolumeX className="size-3" /> : <Volume2 className="size-3" />}
                  {muted ? "已静音" : "固定音量"}
                </button>
                <button
                  type="button"
                  onClick={() => setAuto((v) => !v)}
                  className={cn(
                    "flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] transition-colors",
                    auto && isOn
                      ? "border-emerald-400/35 bg-emerald-400/10 text-emerald-200"
                      : "border-white/10 bg-white/5 text-white/50",
                  )}
                >
                  <span className={cn("size-1.5 rounded-full", auto && isOn ? "bg-emerald-300" : "bg-white/25")} />
                  自动漫游
                </button>
              </div>
            </div>
            <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-2">
              <Button
                size="sm"
                variant="outline"
                icon={<ChevronLeft />}
                disabled={!lineup.length}
                onClick={() => {
                  if (!isOn) return togglePower();
                  switchRandom(-1);
                }}
              >
                上一台
              </Button>
              <button
                type="button"
                aria-label="随机换台"
                onClick={() => {
                  if (!isOn) return togglePower();
                  switchRandom();
                }}
                className="flex size-11 items-center justify-center rounded-full border border-white/15 bg-white/10 text-white/85 transition hover:bg-white/15 active:scale-95"
                title="随机换台"
              >
                <Shuffle className="size-4" />
              </button>
              <Button
                size="sm"
                variant="outline"
                icon={<ChevronRight />}
                disabled={!lineup.length}
                onClick={() => {
                  if (!isOn) return togglePower();
                  switchRandom(1);
                }}
              >
                下一台
              </Button>
            </div>
            <div className="mt-3 flex items-center justify-between text-[11px] text-white/40">
              <span>← / → 调台 · M 静音 · P 电源</span>
              <button
                type="button"
                className="flex items-center gap-1 text-white/55 hover:text-white"
                onClick={() => void loadLineup(true)}
              >
                <RefreshCw className="size-3" />
                重抽节目单
              </button>
            </div>
          </div>

          {/* 随机频道单 */}
          <div className="rounded-2xl border border-white/10 bg-black/30 p-4 backdrop-blur-xl">
            <div className="mb-2 flex items-center justify-between">
              <span className="text-caption font-semibold tracking-[0.18em] text-white/55 uppercase">
                今晚节目单
              </span>
              <span className="font-mono text-[11px] text-white/35">{lineup.length} 个频道</span>
            </div>
            <div className="radio-scroll flex max-h-[236px] flex-col gap-0.5 overflow-y-auto pr-1">
              {lineup.map((c) => {
                const isActive = c.movie.id === active?.movie.id;
                return (
                  <button
                    key={c.movie.id}
                    type="button"
                    onClick={() => switchChannel(c)}
                    className={cn(
                      "flex items-center gap-2.5 rounded-lg px-2 py-1.5 text-left transition-colors",
                      isActive ? "bg-white/12 text-white" : "text-white/65 hover:bg-white/6 hover:text-white/90",
                    )}
                  >
                    <span className={cn("w-6 shrink-0 font-mono text-[11px]", isActive ? "text-white" : "text-white/35")}>
                      {pad2(c.num)}
                    </span>
                    <span className="h-8 w-12 shrink-0 overflow-hidden rounded-[3px] bg-white/5">
                      {c.movie.backdrop || c.movie.poster ? (
                        <img
                          src={imageUrl((c.movie.backdrop ?? c.movie.poster)!.id, 200)}
                          alt=""
                          className="size-full object-cover"
                          loading="lazy"
                        />
                      ) : null}
                    </span>
                    <span className="min-w-0 flex-1 truncate text-caption">{c.movie.title}</span>
                    {isActive && isOn && <span className="size-1.5 shrink-0 animate-pulse rounded-full bg-red-500" />}
                  </button>
                );
              })}
            </div>
          </div>

          {/* 场景氛围 */}
          <div className="rounded-2xl border border-white/10 bg-black/30 p-4 backdrop-blur-xl">
            <div className="mb-2.5 flex items-center gap-1.5 text-caption font-semibold tracking-[0.18em] text-white/55 uppercase">
              <Palette className="size-3.5" />
              房间氛围
            </div>
            <div className="grid grid-cols-2 gap-2">
              {SCENES.map((s) => (
                <button
                  key={s.id}
                  type="button"
                  onClick={() => setScene(s)}
                  className={cn(
                    "flex items-center gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors",
                    scene.id === s.id
                      ? "border-white/25 bg-white/12 text-white"
                      : "border-white/8 bg-white/3 text-white/55 hover:bg-white/8 hover:text-white/85",
                  )}
                >
                  <span className="size-2.5 shrink-0 rounded-full" style={{ background: s.dot, boxShadow: `0 0 8px ${s.dot}88` }} />
                  <span className="min-w-0">
                    <span className="block truncate text-caption font-medium">{s.name}</span>
                    <span className="block truncate text-[10px] text-white/40">{s.hint}</span>
                  </span>
                </button>
              ))}
            </div>
          </div>
        </aside>
      </main>
    </div>
  );
}

const RADIO_CSS = `
.radio-page {
  --amb-l: 120 160 255;
  --amb-r: 120 160 255;
  --amb-t: 120 160 255;
  --amb-b: 120 160 255;
  --amb-c: 120 160 255;
  --amb-power: 0.72;
  --amb-on: 1;
}
.radio-page.amb-off { --amb-on: 0; }

/* 电视背后与墙面上的彩色环境光：由视频采样颜色实时驱动 */

.radio-wall-panels {
  z-index: 0;
  background:
    linear-gradient(180deg, rgba(255, 220, 180, 0.08) 0%, transparent 22%),
    repeating-linear-gradient(90deg, rgba(255, 214, 170, 0.07) 0 2px, transparent 2px 150px, rgba(0, 0, 0, 0.28) 150px 154px, rgba(255, 214, 170, 0.05) 154px 156px, transparent 156px 300px),
    linear-gradient(180deg, transparent 0 52%, rgba(20, 8, 6, 0.0) 52%, rgba(0, 0, 0, 0.38) 53%, rgba(255, 206, 150, 0.16) 53.5%, rgba(48, 22, 14, 0.55) 55.2%, rgba(0, 0, 0, 0.22) 58%, transparent 60%),
    linear-gradient(180deg, transparent 0 58%, rgba(0, 0, 0, 0.18) 58%, rgba(0, 0, 0, 0.32) 100%),
    radial-gradient(90% 70% at 50% 18%, rgba(255, 196, 140, 0.06), transparent 62%);
  opacity: 1;
}
.radio-lamp-glow {
  z-index: 1;
  background:
    radial-gradient(ellipse 22% 28% at 67% 42%, color-mix(in srgb, var(--lamp, #ffb261) 70%, transparent), transparent 68%),
    radial-gradient(ellipse 36% 30% at 64% 50%, color-mix(in srgb, var(--lamp, #ffb261) 34%, transparent), transparent 74%),
    radial-gradient(ellipse 30% 18% at 62% 74%, color-mix(in srgb, var(--lamp, #ffb261) 28%, transparent), transparent 72%),
    linear-gradient(90deg, rgba(0,0,0,0.28) 0%, transparent 28%, transparent 78%, rgba(255, 190, 120, 0.05) 100%);
  mix-blend-mode: screen;
  opacity: 0.95;
  pointer-events: none;
}
.radio-wall-wash {
  background:
    radial-gradient(ellipse 46% 64% at 12% 52%, rgb(var(--amb-l) / 0.62), transparent 72%),
    radial-gradient(ellipse 46% 64% at 88% 52%, rgb(var(--amb-r) / 0.58), transparent 72%),
    radial-gradient(ellipse 62% 42% at 50% 8%, rgb(var(--amb-t) / 0.34), transparent 72%);
  mix-blend-mode: screen;
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.92);
  filter: blur(22px);
  transition: opacity 0.5s ease;
  z-index: 1;
}
.radio-ambient-field {
  position: absolute;
  inset: -16% -12% -8%;
  z-index: 0;
  pointer-events: none;
}
.amb-glow {
  position: absolute;
  border-radius: 999px;
  mix-blend-mode: screen;
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.66);
  transition: background-color 0.35s linear, opacity 0.5s ease;
  will-change: background-color;
}
.amb-glow-c {
  inset: 8% 20% 12%;
  background-color: rgb(var(--amb-c) / 0.7);
  filter: blur(74px);
}
.amb-glow-l {
  left: -2%;
  top: 20%;
  width: 36%;
  height: 62%;
  background-color: rgb(var(--amb-l) / 0.85);
  filter: blur(72px);
}
.amb-glow-r {
  right: -2%;
  top: 20%;
  width: 36%;
  height: 62%;
  background-color: rgb(var(--amb-r) / 0.85);
  filter: blur(72px);
}
/* 电视机身/桌面/摆件被画面颜色照亮 */
.crt-ambient-overlay {
  background: linear-gradient(115deg, rgb(var(--amb-l) / 0.55), transparent 36%, transparent 64%, rgb(var(--amb-r) / 0.55));
  mix-blend-mode: soft-light;
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.85);
  transition: opacity 0.5s ease;
  box-shadow: inset 0 0 55px rgb(var(--amb-c) / 0.28);
}
.table-ambient {
  background: linear-gradient(90deg, rgb(var(--amb-l) / 0.7), rgb(var(--amb-c) / 0.45) 50%, rgb(var(--amb-r) / 0.7));
  mix-blend-mode: screen;
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.55);
  transition: opacity 0.5s ease;
}
.prop-ambient {
  background: linear-gradient(135deg, rgb(var(--amb-l) / 0.7), rgb(var(--amb-r) / 0.7));
  mix-blend-mode: color-dodge;
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.32);
  transition: opacity 0.5s ease;
  border-radius: inherit;
}
.radio-floor-spill {
  background: radial-gradient(ellipse at 50% 40%, rgb(var(--amb-c) / 0.5), transparent 70%);
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.55);
  mix-blend-mode: screen;
  transition: opacity 0.5s ease;
}

/* 与桌子绑定的木地板：透视木板 + 木纹高光 + 踢脚线（随场景缩放，永远托住桌腿） */
.table-floor {
  position: absolute;
  top: 142px;
  left: 50%;
  width: 4200px;
  height: 2200px;
  transform: translateX(-50%);
  z-index: -20;
  overflow: hidden;
  background: linear-gradient(180deg, #1b110b 0%, #0d0806 100%);
  pointer-events: none;
}
.radio-floor-wood {
  transform-origin: 50% 0%;
  transform: perspective(620px) rotateX(64deg) scale(1.35);
  background-color: #3a2416;
  background-image:
    repeating-linear-gradient(90deg,
      rgba(92, 58, 32, 0.18) 0 78px,
      rgba(48, 28, 16, 0.10) 78px 156px,
      rgba(120, 76, 40, 0.12) 156px 232px,
      rgba(36, 20, 12, 0.16) 232px 310px),
    repeating-linear-gradient(90deg, transparent 0 154px, rgba(12, 6, 3, 0.62) 154px 157px, rgba(255, 214, 160, 0.10) 157px 159px),
    repeating-linear-gradient(0deg, transparent 0 310px, rgba(0, 0, 0, 0.34) 310px 313px, rgba(255, 214, 160, 0.05) 313px 314px),
    repeating-linear-gradient(0deg, transparent 0 310px, transparent 154px, rgba(0,0,0,0.0) 154px),
    repeating-linear-gradient(3deg, rgba(255, 220, 170, 0.045) 0 1px, transparent 1px 7px, rgba(0, 0, 0, 0.07) 7px 9px, transparent 9px 18px),
    repeating-linear-gradient(88deg, rgba(255, 210, 150, 0.03) 0 2px, transparent 2px 19px),
    linear-gradient(180deg, #6a4528 0%, #4a2e1a 28%, #322014 62%, #1c100a 100%);
  box-shadow: inset 0 80px 120px rgba(0,0,0,0.55);
}
.table-floor .radio-floor-sheen {
  background:
    radial-gradient(900px 320px at 50% 0%, rgba(255,214,160,0.13), transparent 68%),
    linear-gradient(180deg, rgba(0,0,0,0.48) 0%, transparent 16%, transparent 70%, rgba(0,0,0,0.5) 100%);
}
.table-floor-ambient {
  z-index: 4;
  background:
    radial-gradient(900px 360px at 50% 0%, rgb(var(--amb-c) / 0.42), transparent 72%),
    linear-gradient(90deg, rgb(var(--amb-l) / 0.25), transparent 32%, transparent 68%, rgb(var(--amb-r) / 0.25));
  mix-blend-mode: screen;
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.85);
  transition: opacity 0.5s ease;
}
.table-floor-baseboard {
  z-index: 3;
  height: 34px;
  border-top: 1px solid rgba(255, 226, 180, 0.16);
  background:
    linear-gradient(180deg, #3a2618 0%, #5a3b24 18%, #2c1b10 46%, #1a100a 78%, #0e0906 100%);
  box-shadow:
    0 14px 22px rgba(0, 0, 0, 0.55),
    inset 0 1px 0 rgba(255, 226, 180, 0.22),
    inset 0 -8px 12px rgba(0, 0, 0, 0.45);
}
.table-rug {
  position: absolute;
  top: 214px;
  left: 50%;
  width: 680px;
  height: 172px;
  transform: translateX(-50%);
  z-index: -10;
  pointer-events: none;
}
.radio-rug {
  border-radius: 50%;
  opacity: 0.88;
  background:
    repeating-linear-gradient(45deg, rgba(255,225,190,0.10) 0 2px, transparent 2px 18px),
    repeating-linear-gradient(-45deg, rgba(255,225,190,0.08) 0 2px, transparent 2px 18px),
    radial-gradient(ellipse at 50% 45%, #7e2f2b 0%, #57201f 55%, #371314 100%);
  border: 5px solid rgba(214, 174, 112, 0.5);
  box-shadow:
    inset 0 0 0 10px rgba(40, 16, 13, 0.55),
    inset 0 0 0 14px rgba(214, 174, 112, 0.22),
    0 18px 28px rgba(0, 0, 0, 0.6);
  filter: saturate(0.9) brightness(0.85);
  mix-blend-mode: normal;
}

.radio-antenna {
  position: absolute;
  width: 2px;
  border-radius: 999px;
  background: linear-gradient(180deg, #d7dbe2 0%, #838b97 55%, #3a4049 100%);
  box-shadow: 0 0 3px rgba(255,255,255,0.25);
}
.radio-antenna::after {
  content: "";
  position: absolute;
  top: -4px;
  left: 50%;
  width: 7px;
  height: 7px;
  transform: translateX(-50%);
  border-radius: 999px;
  background: radial-gradient(circle at 35% 30%, #f4f4f5, #6b7280 70%);
}
.crt-cabinet {
  background:
    linear-gradient(145deg, rgba(255,255,255,0.10), transparent 28%),
    radial-gradient(120% 130% at 20% 0%, #5a3d28 0%, #352317 45%, #1d120b 100%);
  box-shadow:
    0 26px 48px -12px rgba(0,0,0,0.92),
    0 0 0 1px rgba(255,255,255,0.06),
    inset 0 2px 2px rgba(255,235,205,0.18),
    inset 0 -6px 16px rgba(0,0,0,0.75);
}
.crt-foot {
  position: absolute;
  bottom: -11px;
  z-index: -1;
  width: 64px;
  height: 14px;
  border-radius: 2px 2px 5px 5px;
  background: linear-gradient(180deg, #33200f 0%, #1c1008 60%, #0b0604 100%);
  box-shadow: 0 3px 5px rgba(0,0,0,0.65), inset 0 1px 0 rgba(255,215,160,0.2);
}
.crt-screen {
  box-shadow:
    inset 0 0 18px rgba(0,0,0,0.95),
    inset 0 0 70px rgba(0,0,0,0.55),
    0 0 0 2px rgba(0,0,0,0.9),
    0 0 34px rgb(var(--amb-c) / 0.55);
  border-radius: 32px / 28px;
}
.table-top-surface {
  clip-path: polygon(7% 0, 93% 0, 100% 100%, 0 100%);
  background:
    linear-gradient(90deg, rgba(0,0,0,0.22) 0%, transparent 12%, transparent 88%, rgba(0,0,0,0.22) 100%),
    repeating-linear-gradient(92deg, rgba(255,220,170,0.05) 0 1px, transparent 1px 9px, rgba(0,0,0,0.05) 9px 11px, transparent 11px 26px),
    linear-gradient(180deg, #6f4a2a 0%, #8a5f37 38%, #6d4929 78%, #4d311b 100%);
  filter: drop-shadow(0 8px 10px rgba(0,0,0,0.55));
}
.table-lip {
  background:
    linear-gradient(90deg, rgba(0,0,0,0.38) 0%, transparent 3.5%, transparent 96.5%, rgba(0,0,0,0.42) 100%),
    repeating-linear-gradient(92deg, rgba(255,220,170,0.06) 0 1px, transparent 1px 16px),
    linear-gradient(180deg, #9a6a3c 0%, #6d4828 32%, #4a3019 72%, #2a180c 100%);
  box-shadow:
    inset 0 1px 0 rgba(255,225,180,0.42),
    inset 0 -4px 7px rgba(0,0,0,0.55),
    0 12px 18px rgba(0, 0, 0, 0.5);
}
.table-body {
  z-index: 5;
  background:
    repeating-linear-gradient(90deg, rgba(255,220,170,0.035) 0 1px, transparent 1px 22px, rgba(0,0,0,0.06) 22px 24px, transparent 24px 48px),
    linear-gradient(180deg, #52341d 0%, #3d2614 45%, #25160b 100%);
  box-shadow:
    inset 0 2px 0 rgba(255,215,165,0.14),
    inset 0 -10px 18px rgba(0,0,0,0.55),
    0 14px 22px rgba(0, 0, 0, 0.55);
}
.table-body::after,
.table-body::before {
  display: none;
  content: "";
  position: absolute;
  top: 2px;
  bottom: 2px;
  width: 14px;
  z-index: -1;
  background: linear-gradient(180deg, #3a2414 0%, #22140b 55%, #120a06 100%);
  box-shadow: 0 6px 10px rgba(0,0,0,0.45);
}
.table-body::after {
  right: -12px;
  transform: skewY(-8deg);
  border-radius: 0 2px 2px 0;
  background:
    linear-gradient(90deg, #2c1a0e, #140c07),
    linear-gradient(180deg, #3a2414, #120a06);
}
.table-body::before {
  left: -12px;
  transform: skewY(8deg);
  border-radius: 2px 0 0 2px;
  background: linear-gradient(270deg, #3a2414, #1a1008);
}
.table-drawer {
  background:
    linear-gradient(180deg, rgba(255,225,180,0.08), rgba(0,0,0,0.18)),
    linear-gradient(180deg, #5b3a20 0%, #462c17 55%, #2c1a0d 100%);
  border: 1px solid rgba(0,0,0,0.55);
  border-radius: 4px;
  box-shadow:
    inset 0 1px 0 rgba(255,220,170,0.2),
    inset 0 0 0 3px rgba(0,0,0,0.16),
    inset 0 -5px 10px rgba(0,0,0,0.45),
    0 1px 0 rgba(255,215,165,0.08);
}
.drawer-knob {
  width: 16px;
  height: 7px;
  border-radius: 99px;
  background: radial-gradient(circle at 35% 30%, #f3d48d, #a8772e 55%, #5d3d12 100%);
  box-shadow: 0 2px 3px rgba(0,0,0,0.65), inset 0 1px 1px rgba(255,255,225,0.5);
}
.table-leg {
  position: absolute;
  width: 30px;
  transform-origin: 50% 0%;
}
.table-leg-back { z-index: 0; width: 24px; }
.leg-shaft {
  position: absolute;
  inset: 0;
  display: block;
  clip-path: polygon(10% 0, 90% 0, 70% 100%, 30% 100%);
  background:
    repeating-linear-gradient(88deg, rgba(255,225,180,0.06) 0 1px, transparent 1px 5px, rgba(0,0,0,0.08) 5px 7px, transparent 7px 13px),
    linear-gradient(90deg, #241308 0%, #4f311a 18%, #8b5e35 40%, #a77445 48%, #6d4828 63%, #3a2211 84%, #1a0d06 100%);
  filter: drop-shadow(2px 4px 4px rgba(0,0,0,0.45));
}
.leg-shaft::after {
  content: "";
  position: absolute;
  inset: 0;
  background: rgb(var(--amb-c) / 0.45);
  mix-blend-mode: screen;
  opacity: calc(var(--amb-power) * var(--amb-on) * 0.5);
  transition: opacity 0.5s ease;
}
.leg-collar {
  position: absolute;
  top: -5px;
  left: 50%;
  display: block;
  width: 30px;
  height: 10px;
  transform: translateX(-50%);
  border-radius: 3px 3px 2px 2px;
  background: linear-gradient(90deg, #241308 0%, #6d4828 32%, #a77445 48%, #50331b 72%, #1c0e07 100%);
  box-shadow:
    0 2px 4px rgba(0, 0, 0, 0.55),
    inset 0 1px 0 rgba(255, 225, 180, 0.35),
    inset 0 -2px 2px rgba(0, 0, 0, 0.35);
}
.leg-cap {
  position: absolute;
  bottom: 0;
  left: 50%;
  display: block;
  width: 16px;
  height: 15px;
  transform: translateX(-50%);
  clip-path: polygon(8% 0, 92% 0, 100% 78%, 86% 100%, 14% 100%, 0 78%);
  background: linear-gradient(90deg, #4d3310 0%, #b68a3e 26%, #f4d68f 46%, #c69a4b 62%, #5f4116 92%, #33200a 100%);
  filter: drop-shadow(0 2px 2px rgba(0,0,0,0.45));
}
.leg-cap::after {
  content: "";
  position: absolute;
  top: 3px;
  right: 0;
  left: 0;
  height: 1px;
  background: rgba(45, 27, 7, 0.45);
}
.vhs-tape {
  border: 1px solid rgba(0,0,0,0.55);
  box-shadow:
    0 3px 5px rgba(0,0,0,0.55),
    inset 0 1px 0 rgba(255,255,255,0.28),
    inset 0 -2px 3px rgba(0,0,0,0.28);
}

.radio-content { overflow: hidden; border-radius: inherit; }
.radio-content-on { animation: radio-crt-on 0.62s cubic-bezier(0.2, 0.9, 0.2, 1) both; }
.radio-content-off { animation: radio-crt-off 0.55s cubic-bezier(0.7, 0, 0.9, 0.3) both; }
@keyframes radio-crt-on {
  0% { transform: scale(0.55, 0.004); filter: brightness(7); opacity: 0; }
  32% { transform: scale(1, 0.018); filter: brightness(4.5); opacity: 1; }
  58% { transform: scale(1, 0.55); filter: brightness(2.2); }
  82% { transform: scale(1, 1.04); filter: brightness(1.2); }
  100% { transform: scale(1); filter: brightness(1); opacity: 1; }
}
@keyframes radio-crt-off {
  0% { transform: scale(1); filter: brightness(1); opacity: 1; }
  42% { transform: scale(1, 0.016); filter: brightness(7); opacity: 1; }
  100% { transform: scale(0.18, 0.002); filter: brightness(10); opacity: 0; }
}
.radio-drift {
  animation: radio-drift var(--dur, 12s) ease-in-out both;
  transform-origin: center;
}
@keyframes radio-drift {
  from { transform: translate(var(--fx, 0%), var(--fy, 0%)) scale(var(--fs, 1.08)); }
  to { transform: translate(var(--tx, 0%), var(--ty, 0%)) scale(var(--ts, 1.18)); }
}
.radio-grain {
  pointer-events: none;
  opacity: 0.16;
  mix-blend-mode: overlay;
  background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='140' height='140'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='0.85' numOctaves='3' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E");
  animation: radio-grain 0.32s steps(2) infinite;
}
@keyframes radio-grain {
  0% { background-position: 0 0; }
  25% { background-position: -36px 22px; }
  50% { background-position: 28px -34px; }
  75% { background-position: -18px -16px; }
  100% { background-position: 16px 26px; }
}
.radio-scanlines {
  pointer-events: none;
  background: repeating-linear-gradient(
    to bottom,
    rgba(0, 0, 0, 0.2) 0px,
    rgba(0, 0, 0, 0.2) 1px,
    rgba(255, 255, 255, 0.015) 2px,
    transparent 3px,
    transparent 5px
  );
  background-size: 100% 5px;
  opacity: 0.68;
  animation: radio-scan 9s linear infinite;
}
@keyframes radio-scan {
  from { background-position-y: 0; }
  to { background-position-y: 5px; }
}
.radio-beam {
  pointer-events: none;
  height: 70px;
  background: linear-gradient(180deg, transparent, rgba(255,255,255,0.065), transparent);
  animation: radio-beam 7.5s linear infinite;
  opacity: 0.6;
}
@keyframes radio-beam {
  0% { transform: translateY(-90px); opacity: 0; }
  12% { opacity: 0.65; }
  88% { opacity: 0.5; }
  100% { transform: translateY(520px); opacity: 0; }
}
.radio-vignette {
  pointer-events: none;
  background: radial-gradient(120% 115% at 50% 48%, transparent 48%, rgba(0,0,0,0.28) 78%, rgba(0,0,0,0.72) 100%);
}
.radio-glass {
  pointer-events: none;
  background:
    radial-gradient(70% 55% at 22% 12%, rgba(255,255,255,0.14), transparent 56%),
    linear-gradient(115deg, transparent 42%, rgba(255,255,255,0.035) 50%, transparent 58%);
  mix-blend-mode: screen;
}
.radio-screen-gloss {
  background:
    radial-gradient(70% 50% at 24% 12%, rgba(255,255,255,0.08), transparent 55%),
    repeating-linear-gradient(to bottom, rgba(255,255,255,0.014) 0 1px, transparent 1px 5px);
}
.radio-static {
  overflow: hidden;
  background: #070b10;
}
.radio-static::after {
  content: "";
  position: absolute;
  inset: 0;
  pointer-events: none;
  background: repeating-linear-gradient(
    to bottom,
    rgba(0, 0, 0, 0.42) 0 1px,
    transparent 1px 3px
  );
  opacity: 0.75;
}
.radio-static-noise {
  background-size: 160px 160px;
  animation: radio-static-jitter 0.09s steps(2) infinite;
  opacity: 0.92;
  filter: contrast(1.35) brightness(1.08);
  mix-blend-mode: screen;
}
@keyframes radio-static-jitter {
  0% { background-position: 0 0; filter: contrast(1.2); }
  33% { background-position: 40px -22px; }
  66% { background-position: -28px 32px; }
  100% { background-position: 18px 12px; }
}
.radio-roll {
  height: 24%;
  top: 0;
  background: linear-gradient(180deg, transparent, rgba(255,255,255,0.28), transparent);
  filter: blur(1px);
  animation: radio-roll 0.48s linear infinite;
  mix-blend-mode: screen;
}
@keyframes radio-roll {
  from { transform: translateY(-120%); }
  to { transform: translateY(520%); }
}
.radio-osd-text {
  text-shadow:
    0 0 1px rgba(255,255,255,0.8),
    2px 0 0 rgba(255, 60, 80, 0.25),
    -2px 0 0 rgba(60, 160, 255, 0.25),
    0 3px 12px rgba(0,0,0,0.75);
  letter-spacing: 0.02em;
}
.radio-rain {
  background-image: repeating-linear-gradient(
    104deg,
    transparent 0 9px,
    rgba(190, 230, 255, 0.35) 9px 10px,
    transparent 10px 28px
  );
  background-size: 100px 130px;
  animation: radio-rain 0.9s linear infinite;
  mix-blend-mode: screen;
  mask-image: radial-gradient(80% 80% at 75% 20%, black, transparent 75%);
}
@keyframes radio-rain {
  from { background-position: 0 0; }
  to { background-position: -34px 130px; }
}
.radio-scroll::-webkit-scrollbar { width: 4px; }
.radio-scroll::-webkit-scrollbar-thumb { background: rgba(255,255,255,0.16); border-radius: 99px; }
`;