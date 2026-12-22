import { cn, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import {
  ExternalLink,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Sparkles,
  Star,
  StarOff,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { type MouseEvent as ReactMouseEvent, useEffect, useRef, useState } from "react";
import { rpc } from "../api/client";
import { nativePlayer, type NativePlayerStatus } from "../api/player";
import type { HighlightResult } from "../api/types";
import { appWindow, isTauri } from "../lib/platform";
import { fmtMs } from "../lib/time";
import { type BuiltinPlayRequest, usePlayer } from "../stores/player";

type CssRect = { left: number; top: number; right: number; bottom: number };

function intersectRect(a: CssRect, b: CssRect): CssRect | null {
  const left = Math.max(a.left, b.left);
  const top = Math.max(a.top, b.top);
  const right = Math.min(a.right, b.right);
  const bottom = Math.min(a.bottom, b.bottom);
  if (right - left < 2 || bottom - top < 2) return null;
  return { left, top, right, bottom };
}

/** 舞台在 webview 视口与滚动容器中的可见区域 */
function visibleStageRect(stage: HTMLElement): CssRect | null {
  const r = stage.getBoundingClientRect();
  let clip: CssRect | null = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
  clip = intersectRect(clip, { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight });
  if (!clip) return null;
  let el: HTMLElement | null = stage.parentElement;
  while (el && el !== document.documentElement) {
    const st = getComputedStyle(el);
    if (/(auto|scroll|hidden|clip)/.test(st.overflowX) || /(auto|scroll|hidden|clip)/.test(st.overflowY)) {
      const br = el.getBoundingClientRect();
      clip = intersectRect(clip, { left: br.left, top: br.top, right: br.right, bottom: br.bottom });
      if (!clip) return null;
    }
    el = el.parentElement;
  }
  return clip;
}

function bindStageLayoutListeners(stage: HTMLElement, update: () => void): () => void {
  const hosts: Array<HTMLElement | Window> = [window];
  let el: HTMLElement | null = stage.parentElement;
  while (el && el !== document.documentElement) {
    const st = getComputedStyle(el);
    if (/(auto|scroll|overlay)/.test(st.overflow + st.overflowX + st.overflowY)) hosts.push(el);
    el = el.parentElement;
  }
  const opts: AddEventListenerOptions = { passive: true };
  for (const h of hosts) {
    h.addEventListener("scroll", update, opts);
    h.addEventListener("resize", update, opts);
  }
  const ro = new ResizeObserver(update);
  ro.observe(stage);
  return () => {
    for (const h of hosts) {
      h.removeEventListener("scroll", update);
      h.removeEventListener("resize", update);
    }
    ro.disconnect();
  };
}

function syncVideoBounds(
  stage: HTMLElement | null,
  visible: boolean,
  exclude?: { top: number; bottom: number },
) {
  if (!stage || !visible) {
    nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
    return;
  }
  const stageCss = stage.getBoundingClientRect();
  if (stageCss.width < 8 || stageCss.height < 8) {
    nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
    return;
  }
  const vis = visibleStageRect(stage);
  if (!vis) {
    nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
    return;
  }
  const dpr = window.devicePixelRatio || 1;
  let clipX = Math.round((vis.left - stageCss.left) * dpr);
  let clipY = Math.round((vis.top - stageCss.top) * dpr);
  let clipW = Math.round((vis.right - vis.left) * dpr);
  let clipH = Math.round((vis.bottom - vis.top) * dpr);
  if (exclude) {
    // 全屏显示操作栏时，只裁掉原生视频窗口顶/底与控制栏等高的区域，
    // 视频本身保持全屏尺寸和位置不变，不会因为显示/隐藏控制栏而缩放抖动。
    const top = Math.round(exclude.top * dpr);
    const bottom = Math.round(exclude.bottom * dpr);
    clipY += top;
    clipH -= top + bottom;
    if (clipH < 2 || clipW < 2) {
      nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
      return;
    }
  }
  nativePlayer
    .setBounds({
      x: Math.round(stageCss.left * dpr),
      y: Math.round(stageCss.top * dpr),
      w: Math.round(stageCss.width * dpr),
      h: Math.round(stageCss.height * dpr),
      visible: true,
      clipX,
      clipY,
      clipW,
      clipH,
    })
    .catch(() => {});
}

const toolBtn =
  "inline-flex h-8 cursor-default items-center gap-1.5 rounded-md px-2.5 text-caption font-medium text-white/80 transition-colors hover:bg-white/10 hover:text-white disabled:pointer-events-none disabled:opacity-40";

/** 内置播放器（VLC/libvlc 渲染到原生窗口），支持高光时刻标记与跳转 */
export function EmbeddedPlayer() {
  const req = usePlayer((s) => s.req);
  if (!req) return null;
  return <PlayerDialog key={req.nonce} req={req} />;
}

export interface PlazaMiniSource {
  id: number;
  title: string;
  path: string;
  startMs: number;
  vlcPath: string | null;
  nonce: number;
}

/**
 * 广场「精彩瞬间」左侧的极简内置播放器：自动播放高光片段，默认静音。
 * 与全屏内置播放器共用同一个原生 VLC；全屏播放器接管期间只隐藏画面，不关闭底层实例。
 */
export function PlazaMiniPlayer({
  source,
  movieId,
  title,
  posterUrl,
  startMs,
  resolving,
  resolveError,
  active,
  onOpenFull,
  onOpenDetail,
}: {
  source: PlazaMiniSource | null;
  movieId: number;
  title: string;
  posterUrl?: string;
  startMs: number;
  resolving: boolean;
  resolveError: string | null;
  active: boolean;
  onOpenFull: (id: number, ms: number) => void;
  onOpenDetail: (id: number) => void;
}) {
  const fullBusy = usePlayer((s) => s.req !== null || s.chooseReq !== null);
  const live = active && !fullBusy;
  const fullBusyRef = useRef(fullBusy);
  fullBusyRef.current = fullBusy;

  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<NativePlayerStatus | null>(null);
  const [muted, setMuted] = useState(true);
  const mutedRef = useRef(true);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const session = useRef(0);
  const restarting = useRef(false);

  // 打开当前高光片段；源切换/离开广场时释放，全屏播放器接管时让出底层实例
  useEffect(() => {
    restarting.current = false;
    if (!live || !source) {
      setReady(false);
      setError(null);
      return;
    }
    const my = ++session.current;
    let cancelled = false;
    setReady(false);
    setError(null);
    setStatus(null);
    const timer = window.setTimeout(() => {
      if (cancelled || session.current !== my) return;
      nativePlayer
        .open({
          path: source.path,
          startMs: source.startMs > 0 ? source.startMs : null,
          vlcPath: source.vlcPath,
        })
        .then(async (st) => {
          if (cancelled || session.current !== my) return;
          await nativePlayer.setVolume(mutedRef.current ? 0 : 70).catch(() => {});
          if (cancelled || session.current !== my) return;
          setStatus(st);
          setReady(true);
        })
        .catch((e) => {
          if (!cancelled && session.current === my) setError((e as Error).message ?? String(e));
        });
    }, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      session.current += 1;
      nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
      // 全屏播放器正在/即将接管同一个 VLC 时不要关闭
      if (!fullBusyRef.current) nativePlayer.close().catch(() => {});
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [live, source?.nonce]);

  // 轮询状态；片段播完后从高光起点循环
  useEffect(() => {
    if (!ready || !live) return;
    let stop = false;
    let busy = false;
    const tick = async () => {
      if (stop || busy) return;
      busy = true;
      try {
        const st = await nativePlayer.status();
        if (stop) return;
        setStatus(st);
        if (st.state === 6 && source && !restarting.current) {
          restarting.current = true;
          try {
            await nativePlayer.seek(source.startMs);
            const st2 = await nativePlayer.status();
            if (!st2.playing) await nativePlayer.toggle();
            if (!stop) setStatus(st2);
          } catch {
            /* 播放器可能已关闭 */
          }
          window.setTimeout(() => {
            restarting.current = false;
          }, 1200);
        }
      } catch {
        /* 播放器已关闭 */
      } finally {
        busy = false;
      }
    };
    void tick();
    const id = window.setInterval(tick, 300);
    return () => {
      stop = true;
      window.clearInterval(id);
    };
  }, [ready, live, source]);

  // 原生画面跟随舞台区域，并裁剪到页面可见范围
  useEffect(() => {
    if (!ready || !live) return;
    const update = () => syncVideoBounds(stageRef.current, true);
    update();
    const stage = stageRef.current;
    const unbind = stage ? bindStageLayoutListeners(stage, update) : () => {};
    const id = window.setInterval(update, 400);
    return () => {
      unbind();
      window.clearInterval(id);
      nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
    };
  }, [ready, live]);

  const refresh = async () => {
    try {
      setStatus(await nativePlayer.status());
    } catch {
      /* ignore */
    }
  };

  const toggleMute = () => {
    const next = !muted;
    setMuted(next);
    mutedRef.current = next;
    nativePlayer.setVolume(next ? 0 : 70).catch(() => {});
  };

  const openFull = () => {
    onOpenFull(movieId, status?.timeMs ?? startMs);
  };

  const err = resolveError ?? error;
  const curMs = status?.timeMs ?? startMs;

  return (
    <div className="flex min-w-0 flex-col overflow-hidden rounded-xl border border-border-subtle bg-[#0b0c10]">
      <div className="flex h-9 shrink-0 items-center gap-1.5 border-b border-white/10 px-3 text-white">
        <Sparkles className="size-3.5 shrink-0 text-accent" />
        <button
          type="button"
          onClick={() => onOpenDetail(movieId)}
          className="min-w-0 flex-1 truncate text-left text-caption font-medium hover:text-accent"
          title={`查看《${title}》`}
        >
          {title}
        </button>
        <span className="tabular shrink-0 text-micro text-white/45">高光 {fmtMs(startMs)}</span>
      </div>

      <div
        ref={stageRef}
        onClick={openFull}
        className="relative aspect-video w-full shrink-0 cursor-pointer bg-black"
        title="点击打开大屏内置播放器"
      >
        {(!ready || err) && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-1.5 px-5 text-center">
            {posterUrl && (
              <img src={posterUrl} alt="" className="absolute inset-0 size-full object-cover opacity-45" />
            )}
            <div className="absolute inset-0 bg-black/45" />
            <div className="relative flex flex-col items-center gap-1">
              {err ? (
                <>
                  <span className="text-caption font-medium text-white/85">无法在应用内播放</span>
                  <span className="line-clamp-2 text-micro text-white/55">{err}</span>
                </>
              ) : (
                <span className="text-caption text-white/70">
                  {resolving || source ? "正在载入高光片段…" : "选择右侧影片或点击换一个"}
                </span>
              )}
            </div>
          </div>
        )}
      </div>

      <div className="flex h-11 shrink-0 items-center gap-1 border-t border-white/10 bg-[#111318] px-2 text-white">
        <button
          type="button"
          disabled={!ready}
          onClick={() => nativePlayer.toggle().then(refresh).catch(() => {})}
          className="inline-flex size-8 items-center justify-center rounded-md text-white/80 hover:bg-white/10 hover:text-white disabled:pointer-events-none disabled:opacity-35"
          title={status?.playing ? "暂停" : "播放"}
          aria-label={status?.playing ? "暂停" : "播放"}
        >
          {status?.playing ? <Pause className="size-4" /> : <Play className="size-4 fill-current" />}
        </button>
        <button
          type="button"
          disabled={!ready}
          onClick={toggleMute}
          className="inline-flex size-8 items-center justify-center rounded-md text-white/80 hover:bg-white/10 hover:text-white disabled:pointer-events-none disabled:opacity-35"
          title={muted ? "打开声音" : "静音"}
          aria-label={muted ? "打开声音" : "静音"}
        >
          {muted ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
        </button>
        <span className="tabular truncate px-1 text-caption text-white/60">
          {fmtMs(curMs)} / {fmtMs(status?.lengthMs ?? 0)}
        </span>
        <div className="flex-1" />
        <button
          type="button"
          onClick={openFull}
          className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-caption font-medium text-white/80 hover:bg-white/10 hover:text-white"
          title="在内置播放器中大屏播放"
        >
          <Maximize2 className="size-3.5" />
          大屏播放
        </button>
      </div>
    </div>
  );
}

function PlayerDialog({ req }: { req: BuiltinPlayRequest }) {
  const qc = useQueryClient();
  const closeReq = usePlayer((s) => s.close);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<NativePlayerStatus | null>(null);
  const [highlights, setHighlights] = useState<number[]>([]);
  const [msg, setMsg] = useState("");
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [dragMs, setDragMs] = useState<number | null>(null);
  const [full, setFull] = useState(false);
  const [controlsVisible, setControlsVisible] = useState(true);
  const [viewport, setViewport] = useState(() => ({ w: window.innerWidth, h: window.innerHeight }));
  useEffect(() => {
    const onResize = () => setViewport({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const fullRef = useRef(false);
  fullRef.current = full;
  const menuRef = useRef<{ x: number; y: number } | null>(null);
  menuRef.current = menu;
  const [volume, setVolume] = useState(() => {
    const v = Number(localStorage.getItem("cinebox.playerVolume"));
    return Number.isFinite(v) && v >= 0 && v <= 100 ? v : 80;
  });
  const rootRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const headerRef = useRef<HTMLDivElement | null>(null);
  const footerRef = useRef<HTMLDivElement | null>(null);
  const controlsRef = useRef(controlsVisible);
  controlsRef.current = controlsVisible;
  const session = useRef(0);
  const statusRef = useRef<NativePlayerStatus | null>(null);
  statusRef.current = status;

  // 打开媒体；关闭时停止并释放 VLC 与原生视频窗口
  useEffect(() => {
    const my = ++session.current;
    let cancelled = false;
    setReady(false);
    setError(null);
    setMsg("");
    setStatus(null);
    setDragMs(null);
    setMenu(null);
    // 延迟一帧再调用原生播放器：React StrictMode 下首次挂载会立刻 cleanup，
    // 若在 effect 内直接 open，会被随后的 close 误关（表现为打开后立刻黑屏/播放失败）
    const timer = window.setTimeout(() => {
      if (cancelled || session.current !== my) return;
      nativePlayer
        .open({ path: req.path, startMs: req.startMs > 0 ? req.startMs : null, vlcPath: req.vlcPath })
        .then((st) => {
          if (cancelled || session.current !== my) return;
          setStatus(st);
          setReady(true);
        })
        .catch((e) => {
          if (!cancelled && session.current === my) setError((e as Error).message ?? String(e));
        });
    }, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
      nativePlayer.close().catch(() => {});
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [req.nonce]);

  useEffect(() => {
    rpc<number[]>("highlights.list", { id: req.id })
      .then(setHighlights)
      .catch(() => {});
  }, [req.id]);

  useEffect(() => {
    if (!ready) return;
    nativePlayer.setVolume(volume).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);

  // 轮询播放进度
  useEffect(() => {
    if (!ready) return;
    let stop = false;
    let busy = false;
    const tick = async () => {
      if (stop || busy) return;
      busy = true;
      try {
        const st = await nativePlayer.status();
        if (!stop) setStatus(st);
      } catch {
        /* 播放器已关闭 */
      } finally {
        busy = false;
      }
    };
    void tick();
    const id = window.setInterval(tick, 200);
    return () => {
      stop = true;
      window.clearInterval(id);
    };
  }, [ready]);

  // 原生视频窗口跟随舞台区域，并裁剪到可见范围
  useEffect(() => {
    if (!ready) return;
    if (menu) {
      nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
      return;
    }
    const update = () => {
      const stage = stageRef.current;
      if (!stage) return;
      const exclude =
        fullRef.current && controlsRef.current
          ? {
              top: headerRef.current?.offsetHeight ?? 48,
              bottom: footerRef.current?.offsetHeight ?? 0,
            }
          : undefined;
      syncVideoBounds(stage, true, exclude);
    };
    update();
    const stage = stageRef.current;
    const unbind = stage ? bindStageLayoutListeners(stage, update) : () => {};
    const id = window.setInterval(update, 500);
    return () => {
      unbind();
      window.clearInterval(id);
      nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
    };
  }, [ready, full, menu]);

  // 控制栏显示/隐藏时只更新原生窗口裁剪区域（不重新挂载监听，避免视频窗口闪烁）
  useEffect(() => {
    if (!ready || menu) return;
    const raf = window.requestAnimationFrame(() => {
      const stage = stageRef.current;
      if (!stage) return;
      const exclude =
        full && controlsVisible
          ? {
              top: headerRef.current?.offsetHeight ?? 48,
              bottom: footerRef.current?.offsetHeight ?? 0,
            }
          : undefined;
      syncVideoBounds(stage, true, exclude);
    });
    return () => window.cancelAnimationFrame(raf);
  }, [controlsVisible, full, ready, menu]);

  // 同步全屏状态：桌面端使用真正的窗口全屏，浏览器开发模式退回 HTML 全屏
  useEffect(() => {
    let cancelled = false;
    if (isTauri) {
      const sync = () => {
        appWindow
          .isFullscreen()
          .then((v) => {
            if (!cancelled) setFull(!!v);
          })
          .catch(() => {});
      };
      sync();
      const un = appWindow.onResized(sync);
      return () => {
        cancelled = true;
        un.then((f) => f());
      };
    }
    const onFs = () => setFull(!!document.fullscreenElement);
    onFs();
    document.addEventListener("fullscreenchange", onFs);
    return () => document.removeEventListener("fullscreenchange", onFs);
  }, []);

  // 关闭播放器/卸载时退出窗口全屏，避免主界面卡在全屏状态
  useEffect(
    () => () => {
      if (isTauri && fullRef.current) {
        appWindow.setFullscreen(false).catch(() => {});
      } else if (!isTauri && document.fullscreenElement) {
        document.exitFullscreen?.().catch(() => {});
      }
    },
    [],
  );

  // 全屏且播放中时，一段时间无鼠标/键盘操作自动隐藏顶部操作栏、底部控制栏和边框
  const playing = !!status?.playing;
  useEffect(() => {
    if (!full) {
      setControlsVisible(true);
      return;
    }
    setControlsVisible(true);
    if (menu || !playing) return;
    let stop = false;
    let timer = 0;
    let polling = false;
    let lastPos: [number, number] | null = null;
    const hide = () => {
      if (statusRef.current?.playing && !menuRef.current) setControlsVisible(false);
    };
    const reveal = () => {
      setControlsVisible(true);
      window.clearTimeout(timer);
      timer = window.setTimeout(hide, 2600);
    };
    timer = window.setTimeout(hide, 2600);
    const opts: AddEventListenerOptions = { passive: true };
    window.addEventListener("mousemove", reveal, opts);
    window.addEventListener("mousedown", reveal, opts);
    window.addEventListener("wheel", reveal, opts);
    window.addEventListener("keydown", reveal);
    // 全屏隐藏操作栏后，原生视频窗口会盖满整个屏幕，WebView 收不到 mousemove；
    // 因此额外轮询系统鼠标坐标，一移动就重新显示操作栏并重置隐藏计时。
    const poll = async () => {
      if (stop || polling || !isTauri) return;
      polling = true;
      try {
        const p = await nativePlayer.cursorPos();
        if (stop) return;
        if (lastPos && (p[0] !== lastPos[0] || p[1] !== lastPos[1])) reveal();
        lastPos = p;
      } catch {
        /* ignore */
      } finally {
        polling = false;
      }
    };
    void poll();
    const cursorTimer = window.setInterval(poll, 120);
    return () => {
      stop = true;
      window.clearTimeout(timer);
      window.clearInterval(cursorTimer);
      window.removeEventListener("mousemove", reveal);
      window.removeEventListener("mousedown", reveal);
      window.removeEventListener("wheel", reveal);
      window.removeEventListener("keydown", reveal);
    };
  }, [full, menu, playing]);

  useEffect(() => {
    if (!msg) return;
    const t = window.setTimeout(() => setMsg(""), 3500);
    return () => window.clearTimeout(t);
  }, [msg]);

  const refresh = async () => {
    try {
      setStatus(await nativePlayer.status());
    } catch {
      /* ignore */
    }
  };

  const setFullscreenMode = async (next: boolean) => {
    if (isTauri) {
      try {
        await appWindow.setFullscreen(next);
        setFull(next);
      } catch (e) {
        toast.error((e as Error).message ?? String(e));
      }
    } else if (next) {
      await rootRef.current?.requestFullscreen?.().catch(() => {});
    } else {
      await document.exitFullscreen?.().catch(() => {});
    }
  };

  const toggleFull = () => {
    void setFullscreenMode(!fullRef.current);
  };

  const close = () => {
    if (fullRef.current) void setFullscreenMode(false);
    nativePlayer.setBounds({ x: 0, y: 0, w: 0, h: 0, visible: false }).catch(() => {});
    closeReq();
  };

  const openExternal = async () => {
    try {
      await rpc("files.openExternal", { path: req.path });
      close();
    } catch (e) {
      toast.error((e as Error).message);
    }
  };

  const jumpTo = async (target: number, quiet = false) => {
    await nativePlayer.seek(target);
    if (statusRef.current && !statusRef.current.playing) await nativePlayer.toggle();
    setMsg(quiet ? "" : `已跳到高光时刻 ${fmtMs(target)}`);
    await refresh();
  };

  const act = async (kind: "mark" | "remove" | "prev" | "next") => {
    setMenu(null);
    const t = statusRef.current?.timeMs ?? 0;
    try {
      if (kind === "mark") {
        const r = await rpc<HighlightResult>("highlights.mark", { id: req.id, timeMs: t });
        setHighlights(r.highlights);
        setMsg(r.message);
        qc.invalidateQueries({ queryKey: ["highlights", req.id] });
        return;
      }
      if (kind === "remove") {
        const r = await rpc<HighlightResult>("highlights.remove", { id: req.id, timeMs: t });
        setHighlights(r.highlights);
        setMsg(r.message);
        qc.invalidateQueries({ queryKey: ["highlights", req.id] });
        return;
      }
      if (!highlights.length) {
        setMsg("该影片尚未标记高光时刻");
        return;
      }
      const target =
        kind === "prev"
          ? ([...highlights].reverse().find((h) => h < t - 1000) ?? highlights[highlights.length - 1])
          : (highlights.find((h) => h > t + 1000) ?? highlights[0]);
      if (target !== undefined) await jumpTo(target);
    } catch (e) {
      setMsg((e as Error).message ?? String(e));
    }
  };
  const actRef = useRef(act);
  actRef.current = act;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      const isRange = tag === "INPUT" && (target as HTMLInputElement).type === "range";
      const isTextInput =
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        !!target?.isContentEditable ||
        (tag === "INPUT" && !isRange);
      if (isTextInput) {
        if (e.key === "Escape") {
          if (menu) setMenu(null);
          else if (fullRef.current) void setFullscreenMode(false);
          else close();
        }
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        if (menu) setMenu(null);
        else if (fullRef.current) void setFullscreenMode(false);
        else close();
      } else if (e.key === " " || e.code === "Space") {
        e.preventDefault();
        nativePlayer.toggle().then(refresh).catch(() => {});
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        const step = e.shiftKey ? 60_000 : 10_000;
        nativePlayer.seek((statusRef.current?.timeMs ?? 0) + step).then(refresh).catch(() => {});
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        const step = e.shiftKey ? 60_000 : 10_000;
        nativePlayer.seek(Math.max(0, (statusRef.current?.timeMs ?? 0) - step)).then(refresh).catch(() => {});
      } else if (e.key.toLowerCase() === "m" && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        void actRef.current("mark");
      } else if (e.key === "PageDown") {
        e.preventDefault();
        void actRef.current("next");
      } else if (e.key === "PageUp") {
        e.preventDefault();
        void actRef.current("prev");
      } else if (e.key.toLowerCase() === "f" && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        toggleFull();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [menu]);

  const onCtx = (e: ReactMouseEvent) => {
    e.preventDefault();
    const host = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setMenu({
      x: Math.max(4, Math.min(e.clientX - host.left, host.width - 240)),
      y: Math.max(4, Math.min(e.clientY - host.top, host.height - 190)),
    });
  };

  const cur = dragMs ?? status?.timeMs ?? 0;
  const ended = status?.state === 6;
  const playLabel = ended ? "重播" : status?.playing ? "暂停" : "播放";

  const commitSeek = (value: number) => {
    setDragMs(null);
    nativePlayer.seek(value).then(refresh).catch(() => {});
  };

  const controlsHidden = full && !controlsVisible;

  // 默认窗口（舞台）按视频画面比例打开，避免两边或上下大片黑边
  const videoRatio =
    req.width && req.height && req.width > 0 && req.height > 0 ? req.width / req.height : 16 / 9;
  const maxW = Math.min(viewport.w * 0.92, 1500);
  const maxH = viewport.h * 0.86;
  const chromeH = 104; // 标题栏 48 + 底部控制栏约 56
  const stageW = Math.min(maxW, Math.max(320, (maxH - chromeH) * videoRatio));
  const stageH = stageW / videoRatio;
  const boxW = Math.round(stageW);
  const boxH = Math.round(Math.min(maxH, stageH + chromeH));

  return (
    <div
      className={
        full
          ? "fixed inset-0 z-[100] bg-black"
          : "fixed inset-0 z-[100] flex items-center justify-center bg-black/85 p-3 backdrop-blur-sm"
      }
    >
      <div
        ref={rootRef}
        style={full ? undefined : { width: boxW, height: boxH }}
        className={
          full
            ? cn(
                "relative flex size-full flex-col overflow-hidden bg-[#0b0c10]",
                controlsHidden && "cursor-none",
              )
            : "flex max-w-[96vw] max-h-[92vh] flex-col overflow-hidden rounded-xl border border-border-subtle bg-[#0b0c10] shadow-overlay"
        }
      >
        <div
          ref={headerRef}
          className={cn(
            "flex h-12 shrink-0 items-center gap-1 overflow-hidden px-3 text-white",
            full
              ? cn(
                  "absolute inset-x-0 top-0 z-30 bg-black transition-opacity duration-150",
                  controlsHidden ? "pointer-events-none opacity-0" : "opacity-100",
                )
              : "border-b border-white/10",
          )}
        >
          <div className="min-w-0 flex-1 truncate text-body font-medium" title={req.title}>
            ▶ {req.title}
          </div>
          <button
            type="button"
            className={toolBtn}
            onClick={() => act("mark")}
            title="把当前播放时间标记为高光时刻（M，2 秒内不重复）"
          >
            <Star className="size-3.5 text-accent" />
            <span>标记高光</span>
          </button>
          <button
            type="button"
            className={toolBtn}
            onClick={() => act("remove")}
            title="移除当前时间 5 秒内最近的高光时刻"
          >
            <StarOff className="size-3.5" />
            <span>移除高光</span>
          </button>
          <button type="button" className={toolBtn} onClick={() => act("prev")} title="上一高光时刻（PageUp）">
            <SkipBack className="size-3.5" />
          </button>
          <button type="button" className={toolBtn} onClick={() => act("next")} title="下一高光时刻（PageDown）">
            <SkipForward className="size-3.5" />
          </button>
          <span className="mx-1 h-5 w-px bg-white/10" />
          <button type="button" className={toolBtn} onClick={openExternal} title="用系统默认播放器打开">
            <ExternalLink className="size-3.5" />
            <span>外部播放器</span>
          </button>
          <button type="button" className={toolBtn} onClick={toggleFull} title="全屏（F）">
            {full ? <Minimize2 className="size-3.5" /> : <Maximize2 className="size-3.5" />}
          </button>
          <button type="button" className={toolBtn} onClick={close} title="关闭（Esc）">
            <X className="size-4" />
          </button>
        </div>

        <div ref={stageRef} className="relative min-h-0 flex-1 bg-black" onContextMenu={onCtx} onDoubleClick={toggleFull}>
          {error ? (
            <div className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center">
              <div className="text-body text-white/80">内置播放器无法播放：{error}</div>
              <div className="flex gap-2">
                <button
                  type="button"
                  className="h-8 rounded-md bg-accent px-3 text-caption font-medium text-accent-contrast"
                  onClick={openExternal}
                >
                  改用外部播放器
                </button>
                <button
                  type="button"
                  className="h-8 rounded-md border border-white/20 px-3 text-caption text-white/80"
                  onClick={close}
                >
                  关闭
                </button>
              </div>
            </div>
          ) : !ready ? (
            <div className="flex h-full items-center justify-center text-body text-white/60">正在打开…</div>
          ) : null}

          {menu && (
            <div
              className="absolute inset-0 z-30 bg-black/60"
              onClick={(e) => {
                e.stopPropagation();
                setMenu(null);
              }}
            >
              <div
                className="absolute flex w-56 flex-col gap-0.5 rounded-lg border border-border-subtle bg-overlay p-1.5 text-body text-primary shadow-overlay"
                style={{ left: menu.x, top: menu.y }}
                onClick={(e) => e.stopPropagation()}
              >
                {(
                  [
                    ["mark", <Star key="i" className="size-4 text-accent" />, "标记高光时刻"],
                    ["remove", <StarOff key="i" className="size-4" />, "移除附近高光"],
                    ["prev", <SkipBack key="i" className="size-4" />, "上一高光时刻"],
                    ["next", <SkipForward key="i" className="size-4" />, "下一高光时刻"],
                  ] as const
                ).map(([kind, icon, label]) => (
                  <button
                    key={kind}
                    type="button"
                    className="flex h-8 items-center gap-2.5 rounded-md px-2.5 text-left text-caption hover:bg-hover"
                    onClick={() => act(kind)}
                  >
                    {icon}
                    {label}
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>

        <div
          ref={footerRef}
          className={cn(
            "flex shrink-0 flex-col gap-2 overflow-hidden bg-[#111318] px-4 py-3 text-white",
            full
              ? cn(
                  "absolute inset-x-0 bottom-0 z-30 transition-opacity duration-150",
                  controlsHidden ? "pointer-events-none opacity-0" : "opacity-100",
                )
              : "border-t border-white/10",
          )}
        >
          <div className="flex items-center gap-3">
            <span className="tabular w-16 shrink-0 text-caption text-white/70">{fmtMs(cur)}</span>
            <div className="relative flex h-6 min-w-0 flex-1 items-center">
              <input
                aria-label="播放进度"
                type="range"
                min={0}
                max={Math.max(1, status?.lengthMs ?? 0)}
                value={Math.min(cur, Math.max(1, status?.lengthMs ?? 0))}
                onChange={(e) => setDragMs(Number(e.target.value))}
                onPointerUp={(e) => commitSeek(Number((e.target as HTMLInputElement).value))}
                className="relative z-10 w-full accent-[var(--accent)] outline-none focus:outline-none focus-visible:outline-none [&::-moz-focus-inner]:border-0"
              />
              {status && status.lengthMs > 0 && (
                <div className="pointer-events-none absolute inset-x-0 top-1/2 z-20 h-0">
                  {highlights.map((t) => (
                    <span
                      key={t}
                      className="absolute -top-1.5 size-2 -translate-x-1/2 rotate-45 bg-accent shadow-[0_0_4px_rgb(0_0_0/0.6)]"
                      style={{ left: `${Math.min(100, Math.max(0, (t / status.lengthMs) * 100))}%` }}
                    />
                  ))}
                </div>
              )}
            </div>
            <span className="tabular w-16 shrink-0 text-right text-caption text-white/70">{fmtMs(status?.lengthMs ?? 0)}</span>
            <button
              type="button"
              className="inline-flex h-8 min-w-16 items-center justify-center gap-1.5 rounded-md bg-white/10 px-3 text-caption font-medium hover:bg-white/20"
              onClick={() => nativePlayer.toggle().then(refresh).catch(() => {})}
            >
              {ended || !status?.playing ? <Play className="size-3.5 fill-current" /> : <Pause className="size-3.5" />}
              {playLabel}
            </button>
            {msg && (
              <span className="max-w-60 shrink-0 truncate text-caption text-accent" title={msg}>
                {msg}
              </span>
            )}
            <input
              aria-label="音量"
              title="音量"
              type="range"
              min={0}
              max={100}
              value={volume}
              onChange={(e) => {
                const v = Number(e.target.value);
                setVolume(v);
                localStorage.setItem("cinebox.playerVolume", String(v));
                nativePlayer.setVolume(v).catch(() => {});
              }}
              className="w-24 accent-[var(--accent)]"
            />
          </div>
        </div>
      </div>
    </div>
  );
}