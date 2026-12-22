import {
  Button,
  CardFallback,
  cn,
  formatRuntime,
  IconButton,
  PersonCard,
  Skeleton,
} from "@cinebox/ui";
import { Link } from "@tanstack/react-router";
import {
  ChevronLeft,
  ChevronRight,
  Clapperboard,
  Compass,
  Heart,
  Info,
  Play,
  RefreshCw,
  Sparkles,
  Star,
  Users,
} from "lucide-react";
import {
  type CSSProperties,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useMovieActions } from "../api/actions";
import { imageUrl, rpc } from "../api/client";
import { useLibraries, usePlaza } from "../api/hooks";
import type { MovieCard, PlazaData, PlazaHighlight } from "../api/types";
import { PlazaMiniPlayer, type PlazaMiniSource } from "../components/EmbeddedPlayer";
import { EmptyState } from "../components/EmptyState";
import { MovieCardView } from "../components/MovieCard";
import { Shelf, ShelfItem } from "../components/Shelf";
import { toPersonCardData } from "../lib/cards";
import { fmtMs } from "../lib/time";
import { Welcome } from "./Welcome";

export function Plaza() {
  const libs = useLibraries();
  const q = usePlaza();
  if (libs.isPending) return null;
  if (!libs.data?.length) return <Welcome />;
  if (q.isPending) return <PlazaSkeleton />;
  const data = q.data;

  const empty =
    !data ||
    (data.carousel.length === 0 &&
      !data.recentlyAdded.length &&
      !data.highRated.length &&
      !data.random.length);

  return (
    <div className="flex flex-col gap-5 pb-20">
      <div className="flex items-center gap-3 px-8 pt-6">
        <h1 className="flex items-center gap-2 text-title-lg tracking-tight">
          <Compass className="size-5 text-accent" />
          广场
        </h1>
        <span className="pb-0.5 text-body text-tertiary">本地精选 · 不做在线推荐</span>
        <div className="flex-1" />
        <Button
          variant="ghost"
          size="sm"
          icon={<RefreshCw className={cn(q.isFetching && "animate-spin")} />}
          disabled={q.isFetching}
          onClick={() => q.refetch()}
        >
          换一批
        </Button>
      </div>

      {empty || !data ? (
        <EmptyState
          icon={<Compass />}
          title="片库还是空的"
          description="扫描并挂削电影后，这里会出现精选推荐、精彩瞬间与更多内容。"
        />
      ) : (
        <PlazaContent data={data} />
      )}
    </div>
  );
}

function PlazaContent({ data }: { data: PlazaData }) {
  return (
    <>
      {data.carousel.length > 0 && <HeroCoverflow movies={data.carousel} />}
      {data.highlights.length > 0 && <MomentsSection items={data.highlights} />}

      <div className="mt-4 flex flex-col gap-10">
        <FlowSection title="为你推荐" note={data.recommendedBasis} items={data.recommended} />
        <FlowSection title="最近加入" items={data.recentlyAdded} linkTo="/movies" />
        <FlowSection title="收藏精选" items={data.favorites} linkTo="/favorites" />
        <FlowSection title="最近播放" items={data.recentlyPlayed} linkTo="/recent" />
        <FlowSection title="热门播放" items={data.mostPlayed} />
        <FlowSection title="高分影片" items={data.highRated} />
        <FlowSection title="随便看看" items={data.random} />

        {data.featuredActors.length > 0 && (
          <section className="flex flex-col gap-4">
            <div className="flex items-center gap-3 px-8">
              <h2 className="flex items-center gap-2 text-title">
                <Users className="size-4 text-tertiary" />
                推荐演员
              </h2>
            </div>
            <div
              className="grid gap-x-5 gap-y-7 px-8"
              style={{ gridTemplateColumns: "repeat(auto-fill, minmax(112px, 1fr))" }}
            >
              {data.featuredActors.map((p) => (
                <Link
                  key={p.id}
                  to="/person/$id"
                  params={{ id: String(p.id) }}
                  className="outline-none"
                >
                  <PersonCard person={toPersonCardData(p)} tabIndex={-1} />
                </Link>
              ))}
            </div>
          </section>
        )}
      </div>
    </>
  );
}

/** 精选推荐：面板内的 3D coverflow，中间主卡片带标题与操作，5 秒自动轮播 */
function HeroCoverflow({ movies }: { movies: MovieCard[] }) {
  const a = useMovieActions();
  const [currentId, setCurrentId] = useState<number | null>(movies[0]?.id ?? null);
  const [hover, setHover] = useState(false);
  const n = movies.length;
  const idx = useMemo(() => {
    if (currentId == null) return 0;
    const i = movies.findIndex((m) => m.id === currentId);
    return i >= 0 ? i : 0;
  }, [movies, currentId]);

  useEffect(() => {
    if (movies.length && !movies.some((m) => m.id === currentId)) {
      setCurrentId(movies[0]?.id ?? null);
    }
  }, [movies, currentId]);

  const select = (i: number) => {
    const m = movies[((i % n) + n) % n];
    if (m) setCurrentId(m.id);
  };

  useEffect(() => {
    if (hover || n < 2) return;
    const t = window.setInterval(() => {
      const next = movies[(idx + 1) % n];
      if (next) setCurrentId(next.id);
    }, 5000);
    return () => window.clearInterval(t);
  }, [hover, n, idx, movies]);

  // 始终按影片原始顺序渲染全部卡片（不按距离排序），这样切换时 DOM 顺序稳定，
  // 每张卡片的 transform 变化都能连续触发过渡，不会出现一半有动画一半瞬移。
  const visible = useMemo(() => {
    if (n === 0) return [];
    const half = Math.floor(n / 2);
    return movies.map((m, i) => {
      let d = (i - idx + n) % n;
      if (d > half) d -= n;
      return { m, d };
    });
  }, [movies, idx, n]);

  if (n === 0) return null;
  const go = (delta: number) => select(idx + delta);

  return (
    <section className="mx-8 overflow-hidden rounded-xl border border-border-subtle bg-raised">
      <div className="flex items-start justify-between px-5 pt-4 pb-1">
        <div>
          <h2 className="flex items-center gap-2 text-title">
            <Clapperboard className="size-4 text-accent" />
            精选推荐
          </h2>
          <p className="mt-0.5 text-caption text-tertiary">为您精心挑选的优质影片</p>
        </div>
        <span className="tabular pt-1 text-caption text-tertiary">
          {idx + 1} / {n}
        </span>
      </div>

      <div
        className="relative mx-auto flex h-[440px] w-full items-center justify-center overflow-hidden"
        onMouseEnter={() => setHover(true)}
        onMouseLeave={() => setHover(false)}
      >
        <div
          className="relative size-full"
          style={{ perspective: "1600px", transformStyle: "preserve-3d" }}
        >
          {visible.map(({ m, d }) => {
            const abs = Math.min(Math.abs(d), 2);
            const out = Math.abs(d) > 2;
            const active = d === 0;
            const scale = active ? 1 : abs === 1 ? 0.73 : 0.58;
            const opacity = out ? 0 : active ? 1 : abs === 1 ? 0.75 : 0.4;
            // 远处的卡片也保留在 DOM 中，只收缩到屏外并透明，进退场时才有滑动动画
            const dStyle = Math.max(-3, Math.min(3, d));
            // 轮播图取图优先级：横版非封面海报 → 横版海报/背景图 → 剧照 → 竖版封面
            const img = m.altPoster ?? m.backdrop ?? m.still ?? m.poster;
            const imgUrl = img ? imageUrl(img.id, active ? 1280 : 800) : null;
            const style = {
              "--d": dStyle,
              width: "560px",
              height: "380px",
              left: "50%",
              top: "44%",
              zIndex: out ? 0 : 20 - abs * 5,
              opacity,
              pointerEvents: out ? ("none" as const) : undefined,
              filter: active ? undefined : "brightness(0.62) saturate(0.9)",
              transform:
                "translate(-50%, -50%) translateX(calc(var(--d) * 330px)) rotateY(calc(var(--d) * -26deg)) scale(var(--scale))",
              "--scale": scale,
              transition:
                "transform 620ms cubic-bezier(0.22, 1, 0.36, 1), opacity 450ms ease, filter 450ms ease",
            } as CSSProperties;

            // 固定尺寸卡片内：模糊铺底 + 保持原始比例完整缩放嵌入的海报/剧照
            const ambient = imgUrl ? (
              <img
                src={imgUrl}
                alt=""
                draggable={false}
                className="pointer-events-none absolute inset-0 size-full scale-110 object-cover opacity-55 blur-[26px] saturate-125"
              />
            ) : null;
            const fitted = imgUrl ? (
              <img
                src={imgUrl}
                alt={m.title}
                draggable={false}
                className="pointer-events-none absolute inset-0 size-full object-contain"
              />
            ) : (
              <div className="absolute inset-0 flex items-center justify-center">
                <CardFallback title={m.title} />
              </div>
            );
            const reflection = imgUrl ? (
              <div
                className="pointer-events-none absolute inset-x-0 top-full mt-2 h-[58%] overflow-hidden rounded-b-2xl opacity-55 blur-[1px]"
                style={{
                  maskImage: "linear-gradient(to bottom, rgba(0,0,0,0.72) 0%, transparent 82%)",
                  WebkitMaskImage: "linear-gradient(to bottom, rgba(0,0,0,0.72) 0%, transparent 82%)",
                }}
              >
                <div
                  className="absolute inset-x-0 top-0 h-[380px]"
                  style={{ transform: "scaleY(-1)" }}
                >
                  <img
                    src={imgUrl}
                    alt=""
                    draggable={false}
                    className="absolute inset-0 size-full scale-110 object-cover opacity-55 blur-[26px]"
                  />
                  <img
                    src={imgUrl}
                    alt=""
                    draggable={false}
                    className="absolute inset-0 size-full object-contain"
                  />
                </div>
              </div>
            ) : null;

            if (!active) {
              return (
                <div key={m.id} style={style} className="group absolute">
                  <button
                    type="button"
                    aria-label={`切换到《${m.title}》`}
                    onClick={() => setCurrentId(m.id)}
                    className="relative block size-full overflow-hidden rounded-2xl bg-[#0b0c10] text-left shadow-[0_26px_50px_-22px_rgba(0,0,0,0.85)] outline-none ring-1 ring-white/10 transition-[box-shadow] duration-500 hover:shadow-[0_30px_56px_-20px_rgba(0,0,0,0.9)] focus-visible:ring-2 focus-visible:ring-accent"
                  >
                    {ambient}
                    <div className="pointer-events-none absolute inset-0 bg-black/25" />
                    {fitted}
                    <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/45 via-transparent to-black/10" />
                  </button>
                  {reflection}
                </div>
              );
            }

            return (
              <div key={m.id} style={style} className="group absolute">
                <div className="relative size-full overflow-hidden rounded-2xl bg-[#0b0c10] text-left shadow-[0_36px_70px_-20px_rgba(0,0,0,0.95)] ring-1 ring-white/15 transition-shadow duration-500 focus-within:ring-2 focus-within:ring-accent">
                  <button
                    type="button"
                    aria-label={`查看《${m.title}》`}
                    onClick={() => a.open(m.id)}
                    className="absolute inset-0 size-full text-left outline-none"
                  >
                    {ambient}
                    <div className="absolute inset-0 bg-black/15" />
                    {fitted}
                    <div className="absolute inset-0 bg-gradient-to-t from-black/90 via-black/20 to-transparent" />
                  </button>

                  {m.rating != null && (
                    <span className="pointer-events-none absolute top-3 right-3 z-10 flex items-center gap-1 rounded-md bg-black/55 px-2 py-1 text-caption font-semibold text-white backdrop-blur-sm">
                      <Star className="size-3.5 fill-rating text-rating" />
                      {m.rating.toFixed(1)}
                    </span>
                  )}

                  <div className="pointer-events-none absolute inset-x-0 bottom-0 z-10 flex flex-col gap-2 p-4 text-white">
                    <h3 className="line-clamp-2 text-title font-semibold text-balance drop-shadow">
                      {m.title}
                    </h3>
                    <div className="tabular flex flex-wrap items-center gap-1.5 text-caption text-white/85">
                      {m.runtimeMin != null && <span>时长 {formatRuntime(m.runtimeMin)}</span>}
                      {m.playCount > 0 && <span>· 播放 {m.playCount} 次</span>}
                      {m.year != null && (
                        <span className="rounded bg-black/55 px-1.5 py-0.5 text-white">
                          {m.year}
                        </span>
                      )}
                      {m.genres.slice(0, 2).map((g) => (
                        <span
                          key={g}
                          className="rounded bg-white/15 px-1.5 py-0.5 text-white backdrop-blur-sm"
                        >
                          {g}
                        </span>
                      ))}
                    </div>
                    <div className="pointer-events-auto mt-0.5 flex gap-2">
                      <Button
                        variant="primary"
                        size="sm"
                        icon={<Play className="fill-current" />}
                        disabled={m.offline}
                        onClick={() => void a.play(m)}
                      >
                        播放
                      </Button>
                      <Button
                        variant="glass"
                        size="sm"
                        icon={<Info />}
                        onClick={() => a.open(m.id)}
                      >
                        详情
                      </Button>
                      <Button
                        variant="glass"
                        size="sm"
                        icon={<Heart className={cn(m.favorite && "fill-current text-accent")} />}
                        onClick={() => void a.setFavorite([m], !m.favorite)}
                      >
                        {m.favorite ? "已收藏" : "收藏"}
                      </Button>
                    </div>
                  </div>
                </div>
                {reflection}
              </div>
            );
          })}
        </div>

        <div className="pointer-events-none absolute inset-x-0 bottom-0 z-30 h-14 bg-gradient-to-t from-raised to-transparent" />

        {n > 1 && (
          <>
            <IconButton
              label="上一部"
              variant="secondary"
              size="lg"
              className="absolute top-1/2 left-4 z-30 -translate-y-1/2 rounded-full shadow"
              onClick={() => go(-1)}
            >
              <ChevronLeft />
            </IconButton>
            <IconButton
              label="下一部"
              variant="secondary"
              size="lg"
              className="absolute top-1/2 right-4 z-30 -translate-y-1/2 rounded-full shadow"
              onClick={() => go(1)}
            >
              <ChevronRight />
            </IconButton>
          </>
        )}
      </div>

      {n > 1 && (
        <div className="flex items-center justify-center gap-1.5 pb-3" role="tablist" aria-label="精选推荐">
          {movies.map((m, i) => (
            <button
              key={m.id}
              type="button"
              role="tab"
              aria-selected={i === idx}
              aria-label={`第 ${i + 1} 部：${m.title}`}
              onClick={() => select(i)}
              className={cn(
                "h-1.5 rounded-full transition-all duration-300",
                i === idx ? "w-6 bg-accent" : "w-1.5 bg-active hover:bg-tertiary",
              )}
            />
          ))}
        </div>
      )}
    </section>
  );
}

/* ── 精彩瞬间：左侧极简内置播放器自动播放高光，右侧高光影片手风琴自动展开 ── */

const MOMENTS_LAYOUT = {
  cycleMs: 5000,
  gapPx: 8,
  collapsedMinPx: 46,
  collapsedMaxPx: 78,
  openRatio: 2 / 3,
} as const;

/** 每个影片稳定的随机渐变色，用于收起状态与展开/收起的过渡底色 */
function gradientForMovie(id: number) {
  const h1 = Math.round((id * 137.508 + 24) % 360);
  const h2 = Math.round((h1 + 46 + ((id * 17) % 28)) % 360);
  return [
    "radial-gradient(circle at 28% 16%, rgba(255,255,255,0.22), transparent 55%)",
    `linear-gradient(158deg, hsl(${h1} 58% 38%) 0%, hsl(${h2} 62% 24%) 52%, hsl(${h2} 55% 15%) 100%)`,
  ].join(", ");
}

function fitVisibleCount(poolLen: number, box: { w: number; h: number }) {
  if (!(box.w > 0 && box.h > 0) || poolLen <= 0) return poolLen;
  const desiredOpen = box.h * MOMENTS_LAYOUT.openRatio;
  for (let k = poolLen; k >= 1; k--) {
    const g = Math.max(0, k - 1) * MOMENTS_LAYOUT.gapPx;
    const collapsedRoom = (box.w - g) / k >= MOMENTS_LAYOUT.collapsedMinPx - 0.5;
    const openRoom =
      k === 1 ||
      box.w - g - (k - 1) * MOMENTS_LAYOUT.collapsedMinPx >= desiredOpen - 0.5;
    if (collapsedRoom && openRoom) return k;
  }
  return 1;
}

function windowStartFor(
  ids: number[],
  expanded: number | null,
  winStart: number,
  visibleCount: number,
) {
  const expandedIndex = expanded == null ? -1 : ids.indexOf(expanded);
  let start = winStart;
  if (expandedIndex >= 0) {
    if (expandedIndex < start) start = expandedIndex;
    else if (expandedIndex >= start + visibleCount) start = expandedIndex - visibleCount + 1;
  }
  return Math.max(0, Math.min(start, Math.max(0, ids.length - visibleCount)));
}

function pickMoment(h: PlazaHighlight): number {
  const arr = h.momentsMs;
  if (!arr.length) return 0;
  return arr[Math.floor(Math.random() * arr.length)] ?? 0;
}

function MomentsSection({ items }: { items: PlazaHighlight[] }) {
  const a = useMovieActions();
  const [current, setCurrent] = useState<{ id: number; ms: number; nonce: number }>(() => {
    const h = items[Math.floor(Math.random() * items.length)] ?? items[0];
    return { id: h?.item.id ?? 0, ms: h ? pickMoment(h) : 0, nonce: 1 };
  });
  const nonceRef = useRef(1);

  // 当前播放的影片若从高光列表消失，切换到第一部
  useEffect(() => {
    if (!current.id || items.some((h) => h.item.id === current.id)) return;
    const h = items[0];
    if (!h) return;
    nonceRef.current += 1;
    setCurrent({ id: h.item.id, ms: pickMoment(h), nonce: nonceRef.current });
  }, [items, current.id]);

  const playItem = (h: PlazaHighlight, ms?: number) => {
    nonceRef.current += 1;
    setCurrent({
      id: h.item.id,
      ms: ms ?? pickMoment(h),
      nonce: nonceRef.current,
    });
  };

  const curHl = items.find((h) => h.item.id === current.id) ?? items[0];

  // 解析当前高光影片的本地文件路径（不记录播放）
  const [source, setSource] = useState<PlazaMiniSource | null>(null);
  const [resolving, setResolving] = useState(false);
  const [resolveError, setResolveError] = useState<string | null>(null);
  const resolveSeq = useRef(0);
  useEffect(() => {
    if (!current.id) return;
    const seq = ++resolveSeq.current;
    setSource(null);
    setResolveError(null);
    setResolving(true);
    rpc<{
      id: number;
      title: string;
      path: string;
      startMs: number;
      vlcPath: string;
    }>("movies.playback", { id: current.id, startMs: current.ms })
      .then((info) => {
        if (seq !== resolveSeq.current) return;
        setSource({ ...info, nonce: current.nonce });
      })
      .catch((e) => {
        if (seq !== resolveSeq.current) return;
        setResolveError((e as Error).message ?? String(e));
      })
      .finally(() => {
        if (seq === resolveSeq.current) setResolving(false);
      });
    return () => {
      resolveSeq.current += 1;
    };
  }, [current.id, current.ms, current.nonce]);

  // 右侧手风琴池：排除当前左屏正在播放的影片；只有一部时仍显示它自身
  const pool = useMemo(() => {
    const others = items.filter((h) => h.item.id !== current.id);
    return others.length ? others : items;
  }, [items, current.id]);
  const poolKey = pool.map((h) => h.item.id).join("|");

  const [expandedId, setExpandedId] = useState<number | null>(() => pool[0]?.item.id ?? null);
  const [paused, setPaused] = useState(false);
  const expandedRef = useRef<number | null>(expandedId);
  expandedRef.current = expandedId;
  const poolRef = useRef(pool);
  poolRef.current = pool;

  useEffect(() => {
    if (expandedId != null && pool.some((h) => h.item.id === expandedId)) return;
    setExpandedId(pool[0]?.item.id ?? null);
  }, [pool, expandedId]);

  // 自动轮换展开项：每 5 秒只展开一个；鼠标移到右侧区域时暂停
  useEffect(() => {
    if (paused || pool.length < 2) return;
    const t = window.setInterval(() => {
      const hs = poolRef.current;
      if (!hs.length) return;
      const cur = expandedRef.current;
      const curIdx = cur == null ? -1 : hs.findIndex((h) => h.item.id === cur);
      const next = hs[(curIdx + 1) % hs.length];
      if (next) setExpandedId(next.item.id);
    }, MOMENTS_LAYOUT.cycleMs);
    return () => window.clearInterval(t);
  }, [paused, poolKey, pool.length]);

  const stripRef = useRef<HTMLDivElement | null>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  useLayoutEffect(() => {
    const el = stripRef.current;
    if (!el) return;
    const measure = () => setBox({ w: el.clientWidth, h: el.clientHeight });
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [pool.length, poolKey]);

  const [winStart, setWinStart] = useState(0);
  const ids = pool.map((h) => h.item.id);
  const visibleCount = fitVisibleCount(pool.length, box);
  const start = windowStartFor(ids, expandedId, winStart, visibleCount);
  useEffect(() => {
    if (start !== winStart) setWinStart(start);
  }, [start, winStart]);
  const others = pool.slice(start, start + visibleCount);

  const measured = box.w > 0 && box.h > 0;
  const n = others.length;
  const gaps = Math.max(0, n - 1) * MOMENTS_LAYOUT.gapPx;
  const isOpen = expandedId != null && others.some((h) => h.item.id === expandedId);
  let openW = box.h * MOMENTS_LAYOUT.openRatio;
  let closedW = n > 0 ? (box.w - gaps) / n : 0;
  if (isOpen && n > 1) {
    const rest = n - 1;
    const maxOpen = box.w - gaps - rest * MOMENTS_LAYOUT.collapsedMinPx;
    openW = Math.max(
      MOMENTS_LAYOUT.collapsedMinPx,
      Math.min(openW, maxOpen),
    );
    closedW = (box.w - gaps - openW) / rest;
  }
  closedW = Math.max(
    MOMENTS_LAYOUT.collapsedMinPx,
    Math.min(MOMENTS_LAYOUT.collapsedMaxPx, closedW),
  );

  const switchRandom = () => {
    const choices = items.length > 1 ? items.filter((h) => h.item.id !== current.id) : items;
    const h = choices[Math.floor(Math.random() * choices.length)] ?? items[0];
    if (h) playItem(h);
  };

  if (!curHl) return null;
  const backdrop = curHl.item.backdrop ?? curHl.item.poster;
  return (
    <section className="mx-8 overflow-hidden rounded-xl border border-border-subtle bg-raised">
      <div className="flex items-start gap-3 px-5 pt-4 pb-3">
        <div>
          <h2 className="flex items-center gap-2 text-title">
            <Sparkles className="size-4 text-accent" />
            精彩瞬间
          </h2>
          <p className="mt-0.5 text-caption text-tertiary">
            内置播放器自动播放高光片段 · {items.length} 部
          </p>
        </div>
        <div className="flex-1" />
        <Button
          variant="ghost"
          size="sm"
          icon={<RefreshCw />}
          onClick={switchRandom}
          title="随机播放另一个高光片段"
        >
          换一个
        </Button>
      </div>

      <div className="grid grid-cols-1 items-stretch gap-3 px-5 pb-5 xl:grid-cols-[minmax(0,560px)_minmax(0,1fr)]">
        <PlazaMiniPlayer
          source={source}
          movieId={curHl.item.id}
          title={curHl.item.title}
          posterUrl={backdrop ? imageUrl(backdrop.id, 800) : undefined}
          startMs={current.ms}
          resolving={resolving}
          resolveError={resolveError}
          active
          onOpenFull={(id, ms) => {
            const hit = items.find((h) => h.item.id === id) ?? curHl;
            void a.play(hit.item, undefined, ms, "builtin");
          }}
          onOpenDetail={(id) => a.open(id)}
        />

        <div className="relative h-[320px] min-w-0 xl:h-auto">
          <div
            ref={stripRef}
            className="absolute inset-0 flex gap-2 overflow-hidden"
            onMouseEnter={() => setPaused(true)}
            onMouseLeave={() => setPaused(false)}
          >
            {others.map((h) => {
              const open = isOpen && expandedId === h.item.id;
              const w = open ? openW : closedW;
              const img = h.item.poster ?? h.item.backdrop;
              const gradient = gradientForMovie(h.item.id);
              return (
                <div
                  key={h.item.id}
                  style={{
                    ...(measured ? { width: w } : {}),
                    backgroundImage: gradient,
                  }}
                  onMouseEnter={() => {
                    setPaused(true);
                    setExpandedId(h.item.id);
                  }}
                  className={cn(
                    "group relative h-full min-w-0 shrink-0 overflow-hidden rounded-xl border transition-[width,border-color,box-shadow] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)]",
                    open
                      ? "border-accent/50 shadow-[0_18px_36px_-20px_rgba(0,0,0,0.75)]"
                      : "border-white/10",
                  )}
                >
                  <button
                    type="button"
                    onClick={() => {
                      setExpandedId(h.item.id);
                      playItem(h);
                    }}
                    className="absolute inset-0 size-full text-left outline-none"
                    title={`${h.item.title} · 点击在左侧播放高光片段`}
                    aria-label={`在左侧播放《${h.item.title}》的高光片段`}
                  >
                    {img && (
                      <img
                        src={imageUrl(img.id, 400)}
                        alt=""
                        draggable={false}
                        className={cn(
                          "absolute inset-0 size-full object-cover transition-[opacity,filter,transform] duration-500 ease-out",
                          open
                            ? "scale-100 opacity-100 blur-0 delay-0"
                            : "scale-110 opacity-0 blur-[2px] delay-100",
                        )}
                      />
                    )}
                    <div
                      className={cn(
                        "pointer-events-none absolute inset-0 transition-opacity duration-500",
                        open
                          ? "bg-gradient-to-t from-black/90 via-black/10 to-black/55"
                          : "bg-gradient-to-b from-white/10 via-transparent to-black/30",
                      )}
                    />

                    <div
                      className={cn(
                        "pointer-events-none absolute inset-x-0 top-0 p-3 transition-[opacity,transform] duration-500",
                        open
                          ? "translate-y-0 opacity-100"
                          : "pointer-events-none -translate-y-2 opacity-0",
                      )}
                    >
                      <div className="line-clamp-2 text-body font-semibold text-white drop-shadow">
                        {h.item.title}
                      </div>
                      <div className="tabular mt-1 text-caption text-white/70">
                        {h.momentsMs.length} 个高光 · {fmtMs(h.momentsMs[0] ?? 0)}
                      </div>
                    </div>

                    <span
                      className={cn(
                        "pointer-events-none absolute top-1/2 left-1/2 max-h-[86%] -translate-x-1/2 -translate-y-1/2 overflow-hidden text-ellipsis whitespace-nowrap text-[17px] leading-none font-bold tracking-[0.12em] text-white drop-shadow-[0_2px_8px_rgba(0,0,0,0.5)] transition-[opacity,transform] duration-500 [writing-mode:vertical-rl]",
                        open ? "scale-95 opacity-0" : "scale-100 opacity-100",
                      )}
                    >
                      {h.item.title}
                    </span>
                  </button>

                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void a.play(h.item, undefined, pickMoment(h), "builtin");
                    }}
                    className={cn(
                      "absolute bottom-3 left-1/2 z-10 inline-flex h-8 -translate-x-1/2 items-center gap-1.5 whitespace-nowrap rounded-md bg-black/60 px-3 text-caption font-medium text-white backdrop-blur-sm transition-[opacity,transform,background-color] duration-500 hover:bg-accent hover:text-accent-contrast",
                      open
                        ? "translate-y-0 opacity-100"
                        : "pointer-events-none translate-y-2 opacity-0",
                    )}
                    title="从该影片的高光时刻开始大屏播放"
                  >
                    <Play className="size-3.5 fill-current" />
                    高光场景
                  </button>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </section>
  );
}

function FlowSection({
  title,
  note,
  items,
  linkTo,
}: {
  title: string;
  note?: string;
  items: MovieCard[];
  linkTo?: "/movies" | "/favorites" | "/recent";
}) {
  if (!items.length) return null;
  return (
    <Shelf
      title={
        <span className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
          <span>{title}</span>
          {note && <span className="text-caption font-normal text-tertiary">{note}</span>}
        </span>
      }
      action={
        linkTo ? (
          <Link to={linkTo} className="text-caption text-secondary hover:text-accent">
            全部 →
          </Link>
        ) : undefined
      }
      itemWidth={160}
    >
      {items.map((m) => (
        <ShelfItem key={m.id} width={160}>
          <MovieCardView movie={m} width={160} />
        </ShelfItem>
      ))}
    </Shelf>
  );
}

function PlazaSkeleton() {
  return (
    <div className="flex flex-col gap-5 px-8 pt-6">
      <Skeleton className="h-[440px] w-full rounded-xl" />
      <Skeleton className="h-[420px] w-full rounded-xl" />
      <div className="flex gap-5">
        {Array.from({ length: 6 }, (_, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: 骨架
          <Skeleton key={i} className="aspect-[2/3] w-40" />
        ))}
      </div>
    </div>
  );
}