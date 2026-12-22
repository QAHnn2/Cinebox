import {
  Button,
  blurhashToDataUrl,
  CardFallback,
  Chip,
  cn,
  ConfirmDialog,
  DropdownMenu,
  formatBytes,
  formatRuntime,
  IconButton,
  PersonCard,
  resolutionLabel,
  Skeleton,
  Tooltip,
  toast,
} from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useCanGoBack, useParams, useRouter } from "@tanstack/react-router";
import {
  Camera,
  Check,
  ChevronLeft,
  Clapperboard,
  Copy,
  Download,
  EyeOff,
  FileVideo,
  FolderOpen,
  Heart,
  ImagePlus,
  MoreHorizontal,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Sparkles,
  Star,
  Subtitles,
  Trash2,
  Volume2,
} from "lucide-react";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { useMovieActions } from "../api/actions";
import { imageUrl, pickImage, rpc } from "../api/client";
import { useHighlightFrames, useHighlights, useMovieDetail } from "../api/hooks";
import type { Artwork, MovieDetail as Detail, MediaFile } from "../api/types";
import { withUndo } from "../api/undo";
import { AddActorDialog } from "../components/AddActorDialog";
import { DetailHighlightPreview } from "../components/DetailHighlightPreview";
import { EditMovieDialog } from "../components/EditMovieDialog";
import { EmptyState } from "../components/EmptyState";
import { HighlightCard } from "../components/HighlightCard";
import { CropUploadDialog } from "../components/CropUploadDialog";
import { artworkTypeLabel, ImageViewer } from "../components/ImageViewer";
import { MovieCardView } from "../components/MovieCard";
import { ScrapeDialog } from "../components/ScrapeDialog";
import { ScreenshotPosterDialog } from "../components/ScreenshotPosterDialog";
import { Shelf, ShelfItem } from "../components/Shelf";
import { creditToPerson } from "../lib/cards";
import { isTauri } from "../lib/platform";
import { useScrollContainer } from "../shell/scroll";
import { useDropTarget } from "../stores/drop";
import { useUi } from "../stores/ui";

/*
 * 影片详情页。布局见 docs/02-交互与视觉设计.md §4.3：
 * 背景大图向下渐隐，叠加取自海报的主色；海报 + 标题信息 + 操作；简介、演职员、图片、文件、同系列。
 */

export function MovieDetail() {
  const { id } = useParams({ strict: false }) as { id: string };
  const q = useMovieDetail(Number(id));
  if (q.isPending) return <DetailSkeleton />;
  if (q.isError || !q.data)
    return (
      <EmptyState icon={<Clapperboard />} title="找不到这部影片" description="它可能已经从媒体库中移除。" />
    );
  return <DetailView key={id} detail={q.data.detail} sameDirector={q.data.sameDirector} />;
}

function langLabel(l?: string | null) {
  if (!l) return undefined;
  const m: Record<string, string> = {
    chi: "中文",
    zho: "中文",
    zh: "中文",
    eng: "英语",
    en: "英语",
    jpn: "日语",
    kor: "韩语",
    fre: "法语",
    ger: "德语",
    spa: "西班牙语",
  };
  return m[l.toLowerCase()] ?? l;
}

function channelLabel(c?: number | null) {
  if (!c) return undefined;
  return { 1: "单声道", 2: "立体声", 6: "5.1", 8: "7.1" }[c] ?? `${c} 声道`;
}

function DetailView({ detail: d, sameDirector }: { detail: Detail; sameDirector: Detail["card"][] }) {
  const m = d.card;
  const actions = useMovieActions();
  const router = useRouter();
  const canGoBack = useCanGoBack();
  const goBack = () => {
    if (canGoBack) router.history.back();
    else router.navigate({ to: "/movies" });
  };
  const scrollRef = useScrollContainer();
  const [scrollY, setScrollY] = useState(0);
  const [viewer, setViewer] = useState<{ list: Artwork[]; index: number } | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [editing, setEditing] = useState(false);
  const [scraping, setScraping] = useState(false);
  const [shooting, setShooting] = useState(false);
  const [cropUpload, setCropUpload] = useState<{ type: string; path: string } | null>(null);
  const [deleteArt, setDeleteArt] = useState<Artwork | null>(null);
  const [addingActor, setAddingActor] = useState(false);
  const detailHighlightPreview = useUi((s) => s.detailHighlightPreview);
  const highlightsQ = useHighlights(m.id);
  const highlights = highlightsQ.data ?? [];
  const [wide, setWide] = useState(
    () => typeof window !== "undefined" && window.matchMedia("(min-width: 1280px)").matches,
  );
  useEffect(() => {
    const mq = window.matchMedia("(min-width: 1280px)");
    const on = () => setWide(mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);
  const qc = useQueryClient();
  const togglePersonFavorite = (personId: number, favorite: boolean) => {
    rpc("people.setFavorite", { id: personId, favorite })
      .then(() => {
        qc.invalidateQueries({ queryKey: ["movies", "detail", m.id] });
        qc.invalidateQueries({ queryKey: ["people"] });
      })
      .catch((e) => toast.error((e as Error).message));
  };
  const addImage = async (type: string) => {
    const path = isTauri
      ? await pickImage(`选择要添加的${artworkTypeLabel[type] ?? "图片"}`)
      : window.prompt("图片文件的完整路径");
    if (!path) return;
    // 海报 / 背景 / DVD 封套 / 剧照先进入裁剪界面，其余类型（透明 Logo）直接添加
    if (["poster", "backdrop", "dvdcover", "still"].includes(type)) {
      setCropUpload({ type, path });
      return;
    }
    await withUndo(qc, `已添加${artworkTypeLabel[type] ?? "图片"}`, () =>
      rpc("artworks.add", { owner: { kind: "item", id: m.id }, type, path }),
    );
  };
  // 拖进窗口的图片文件加到这部影片（见 AppShell）
  useEffect(() => {
    useDropTarget.getState().set({ kind: "item", id: m.id, title: m.title });
    return () => useDropTarget.getState().set(null);
  }, [m.id, m.title]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (
        e.key.toLowerCase() === "e" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !t.closest("input, textarea, [role=dialog]")
      ) {
        e.preventDefault();
        setEditing(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTop = 0;
    const onScroll = () => setScrollY(el.scrollTop);
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, [scrollRef]);

  const tint = m.poster?.color ?? m.backdrop?.color ?? "#2a2f3a";
  const backdrop = m.backdrop;
  const directors = d.crew.filter((c) => c.role === "director");
  const writers = d.crew.filter((c) => c.role === "writer");
  const people = [
    ...d.cast,
    ...d.crew.filter((c) => c.role !== "writer" || !d.cast.some((a) => a.personId === c.personId)),
  ];
  const valid = d.artworks.filter((a) => !a.broken);
  const groups = useMemo(() => {
    const order = ["poster", "backdrop", "dvdcover", "still", "logo", "clearart", "banner", "disc", "thumb"];
    const g = new Map<string, Artwork[]>();
    for (const a of valid) g.set(a.type, [...(g.get(a.type) ?? []), a]);
    return order.filter((t) => g.has(t)).map((t) => ({ type: t, items: g.get(t) ?? [] }));
  }, [valid]);
  const [galleryType, setGalleryType] = useState<string | null>(null);
  const gallery =
    groups.find((g) => g.type === galleryType) ?? groups.find((g) => g.type === "still") ?? groups[0];

  const primaryFile = d.files.find((f) => f.isPrimary) ?? d.files[0];
  const online = d.files.filter((f) => f.status === "online");
  const showPreview = detailHighlightPreview && wide && highlights.length > 0 && online.length > 0;
  const ratingSource = d.ratings.find((r) => r.value === m.rating)?.source;

  const meta: ReactNode[] = [
    m.year,
    m.runtimeMin ? formatRuntime(m.runtimeMin) : undefined,
    d.contentRating,
    d.countries.slice(0, 2).join(" / ") || undefined,
  ].filter(Boolean);

  return (
    <div className="relative min-h-full pb-20">
      {/* 背景：大图 + 主色渐变，滚动时以 0.5 倍速视差 */}
      <div className="pointer-events-none absolute inset-x-0 top-0 h-[620px] overflow-hidden" aria-hidden>
        <div
          className="absolute inset-0"
          style={{
            background: `radial-gradient(120% 90% at 70% 0%, color-mix(in srgb, ${tint} 70%, transparent), transparent 70%)`,
          }}
        />
        {backdrop && (
          <img
            src={imageUrl(backdrop.id, 1920)}
            alt=""
            className="absolute inset-0 size-full object-cover opacity-55 animate-[cbx-fade-in_var(--motion-slow)]"
            style={{
              transform: `translateY(${scrollY * 0.5}px) scale(1.04)`,
              backgroundImage: backdrop.blurhash ? `url(${blurhashToDataUrl(backdrop.blurhash)})` : undefined,
              backgroundSize: "cover",
            }}
          />
        )}
        <div className="absolute inset-0 bg-[linear-gradient(90deg,var(--bg-base)_0%,color-mix(in_srgb,var(--bg-base)_70%,transparent)_45%,transparent_100%)]" />
        <div className="absolute inset-x-0 bottom-0 h-3/4 bg-[linear-gradient(0deg,var(--bg-base)_15%,transparent)]" />
      </div>

      {showPreview && (
        <DetailHighlightPreview
          itemId={m.id}
          highlights={highlights}
          backdropUrl={m.backdrop ? imageUrl(m.backdrop.id, 1920) : undefined}
          posterUrl={m.poster ? imageUrl(m.poster.id, 800) : undefined}
          onPlay={(ms) => actions.play(m, undefined, ms)}
        />
      )}

      <div className="relative flex flex-col gap-12">
        <Button
          variant="secondary"
          size="sm"
          icon={<ChevronLeft />}
          className="absolute top-5 left-10 z-20 border border-border-subtle bg-raised/80 shadow backdrop-blur-md hover:bg-raised"
          onClick={goBack}
          title="返回上一页（Alt + ←）"
        >
          返回
        </Button>
        {/* 头部 */}
        <header className="flex gap-10 px-10 pt-24">
          <div className="w-[240px] shrink-0">
            <button
              type="button"
              className="group relative block aspect-[2/3] w-full overflow-hidden rounded-lg bg-raised shadow-[0_24px_60px_rgb(0_0_0/0.55)] ring-1 ring-white/10"
              onClick={() => {
                const posters = valid.filter((a) => a.type === "poster");
                if (posters.length) setViewer({ list: posters, index: 0 });
              }}
              aria-label="查看海报"
            >
              {m.poster ? (
                <img
                  src={imageUrl(m.poster.id, 800)}
                  alt={m.title}
                  className="size-full object-cover transition-transform duration-(--motion-slow) group-hover:scale-[1.03]"
                  style={{ backgroundColor: m.poster.color }}
                />
              ) : (
                <CardFallback title={m.title} subtitle={m.year?.toString()} />
              )}
            </button>
          </div>

          <div
            className={cn(
              "detail-header-info flex min-w-0 flex-1 flex-col justify-end gap-4 pb-2",
              showPreview && "has-preview",
            )}
          >
            {m.logo ? (
              <img
                src={imageUrl(m.logo.id, 800)}
                alt={m.title}
                className="max-h-28 max-w-[480px] object-contain object-left"
              />
            ) : (
              <h1 className="selectable text-display tracking-tight text-balance">{m.title}</h1>
            )}
            {m.originalTitle && (
              <div className="selectable -mt-2 text-title text-secondary">{m.originalTitle}</div>
            )}

            <div className="tabular flex flex-wrap items-center gap-x-2 gap-y-1 text-body text-secondary">
              {m.rating != null && (
                <span
                  className="flex items-center gap-1 font-semibold text-primary"
                  title={ratingSource ? `${ratingSource.toUpperCase()} 评分` : undefined}
                >
                  <Star className="size-4 fill-rating text-rating" />
                  {m.rating.toFixed(1)}
                </span>
              )}
              {meta.map((x, i) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: 顺序固定
                <span key={i} className="flex items-center gap-2">
                  {(i > 0 || m.rating != null) && <span className="text-tertiary">·</span>}
                  {x}
                </span>
              ))}
              {m.resolution && (
                <span className="ml-1 flex gap-1">
                  <QualityBadge>{resolutionLabel(m.resolution)}</QualityBadge>
                  {m.hdr && <QualityBadge>{m.hdr === "DV" ? "杜比视界" : m.hdr}</QualityBadge>}
                </span>
              )}
            </div>

            {m.genres.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {m.genres.map((g) => (
                  <Chip
                    key={g}
                    tone="outline"
                    className="border-white/15 bg-white/5 text-primary backdrop-blur-sm"
                  >
                    {g}
                  </Chip>
                ))}
              </div>
            )}

            <div className="mt-2 flex flex-wrap items-center gap-2">
              <Button
                variant="primary"
                size="lg"
                icon={<Play className="fill-current" />}
                disabled={online.length === 0}
                onClick={() => actions.play(m)}
              >
                {online.length === 0 ? "文件离线" : m.played ? "再看一遍" : "播放"}
              </Button>
              <Tooltip content={m.played ? "标记为未看" : "标记为看过"} shortcut="W">
                <Button
                  variant="glass"
                  size="lg"
                  icon={<Check className={cn(m.played && "text-accent")} strokeWidth={m.played ? 3 : 2} />}
                  onClick={() => actions.setPlayed([m], !m.played)}
                >
                  {m.played ? "已看过" : "看过"}
                </Button>
              </Tooltip>
              <Tooltip content={m.favorite ? "取消收藏" : "收藏"} shortcut="F">
                <IconButton
                  variant="glass"
                  size="lg"
                  label={m.favorite ? "取消收藏" : "收藏"}
                  onClick={() => actions.setFavorite([m], !m.favorite)}
                >
                  <Heart className={cn(m.favorite && "fill-accent text-accent")} />
                </IconButton>
              </Tooltip>
              <Tooltip content="编辑" shortcut="E">
                <IconButton variant="glass" size="lg" label="编辑" onClick={() => setEditing(true)}>
                  <Pencil />
                </IconButton>
              </Tooltip>
              {m.playCount > 0 && (
                <span className="ml-1 text-body text-secondary">已播放 {m.playCount} 次</span>
              )}
              <Tooltip content="刮削：从网上获取信息与图片">
                <IconButton variant="glass" size="lg" label="刮削" onClick={() => setScraping(true)}>
                  <Download />
                </IconButton>
              </Tooltip>
              <DropdownMenu
                trigger={
                  <IconButton variant="glass" size="lg" label="更多">
                    <MoreHorizontal />
                  </IconButton>
                }
                items={[
                  {
                    id: "edit",
                    label: "编辑信息",
                    icon: <Pencil />,
                    shortcut: "E",
                    onSelect: () => setEditing(true),
                  },
                  { id: "scrape", label: "刮削…", icon: <Download />, onSelect: () => setScraping(true) },
                  {
                    id: "shot",
                    label: "用截图生成海报…",
                    icon: <Camera />,
                    onSelect: () => setShooting(true),
                  },
                  {
                    id: "rescan",
                    label: "重新扫描此文件夹",
                    icon: <RefreshCw />,
                    disabled: !d.folderPath,
                    onSelect: () =>
                      d.folderPath &&
                      rpc("libraries.scanPath", { path: d.folderPath })
                        .then(() => toast("正在重新扫描", { description: d.folderPath ?? undefined }))
                        .catch((e) => toast.error((e as Error).message)),
                  },
                  {
                    id: "folder",
                    label: "打开所在文件夹",
                    icon: <FolderOpen />,
                    onSelect: () => actions.revealFolder(m.id),
                  },
                  {
                    id: "copy",
                    label: "复制标题",
                    icon: <Copy />,
                    onSelect: () =>
                      navigator.clipboard.writeText(
                        m.originalTitle ? `${m.title} ${m.originalTitle}` : m.title,
                      ),
                  },
                  ...(online.length > 1
                    ? [
                        { id: "s", type: "separator" as const },
                        { id: "lbl", type: "label" as const, label: "播放指定版本" },
                        ...online.map((f) => ({
                          id: `f${f.id}`,
                          label: fileLabel(f),
                          icon: <FileVideo />,
                          onSelect: () => actions.play(m, f.id),
                        })),
                      ]
                    : []),
                ]}
              />
              <div className="ml-3">
                <UserRating value={m.userRating} onChange={(r) => actions.setRating(m.id, r)} />
              </div>
            </div>
          </div>
        </header>

        {/* 简介 + 主创 */}
        <div className="grid grid-cols-[minmax(0,1fr)_280px] gap-12 px-10">
          <div className="flex max-w-3xl flex-col gap-3">
            {d.tagline && (
              <p className="selectable text-title font-medium text-primary/90 italic">"{d.tagline}"</p>
            )}
            {d.overview ? (
              <div>
                <p
                  className={cn("selectable text-body leading-7 text-secondary", !expanded && "line-clamp-4")}
                >
                  {d.overview}
                </p>
                {d.overview.length > 180 && (
                  <button
                    type="button"
                    onClick={() => setExpanded((x) => !x)}
                    className="mt-1 text-caption font-medium text-accent hover:underline"
                  >
                    {expanded ? "收起" : "展开"}
                  </button>
                )}
              </div>
            ) : (
              <p className="text-body text-tertiary">暂无简介。</p>
            )}
          </div>
          <dl className="flex flex-col gap-3 text-body">
            <div className="flex gap-3">
              <dt className="w-12 shrink-0 text-tertiary">刮削</dt>
              <dd className="min-w-0 text-primary">
                {d.scrapeState === "success" ? (
                  <span
                    className="text-success"
                    title={d.scrapedAt ? new Date(d.scrapedAt).toLocaleString() : undefined}
                  >
                    已刮削 · {d.scrapeNote}
                  </span>
                ) : d.scrapeState === "failed" ? (
                  <button
                    type="button"
                    className="text-left text-danger hover:underline"
                    onClick={() => setScraping(true)}
                    title={d.scrapeNote ?? undefined}
                  >
                    刮削失败，点此重试
                  </button>
                ) : (
                  <button
                    type="button"
                    className="text-left text-secondary hover:text-accent"
                    onClick={() => setScraping(true)}
                  >
                    未刮削，点此刮削
                  </button>
                )}
              </dd>
            </div>
            {d.scrapeName && (
              <div className="flex gap-3">
                <dt className="w-12 shrink-0 text-tertiary" title="刮削时使用的标准名称，可在编辑中修改">
                  标识名
                </dt>
                <dd className="selectable min-w-0 break-all text-primary">{d.scrapeName}</dd>
              </div>
            )}
            {directors.length > 0 && <Fact label="导演" people={directors} />}
            {writers.length > 0 && <Fact label="编剧" people={writers} />}
            {d.studios.length > 0 && <Fact label="出品" text={d.studios.join(" / ")} />}
            {d.releaseDate && <Fact label="上映" text={d.releaseDate} />}
            {d.collections.map((c) => (
              <div key={c.id} className="flex gap-3">
                <dt className="w-12 shrink-0 text-tertiary">系列</dt>
                <dd>
                  <Link
                    to="/collection/$id"
                    params={{ id: String(c.id) }}
                    className="text-primary hover:text-accent"
                  >
                    {c.name}
                  </Link>
                </dd>
              </div>
            ))}
          </dl>
        </div>

        {/* 演职员 */}
        <HighlightsSection itemId={m.id} onPlay={(ms) => actions.play(m, undefined, ms)} />

        <Shelf
          title="演职员"
          itemWidth={112}
          action={
            <Button size="sm" variant="ghost" icon={<Plus />} onClick={() => setAddingActor(true)}>
              添加演员
            </Button>
          }
        >
          {people.map((c) => (
            <ShelfItem key={`${c.personId}-${c.role}-${c.character}`} width={112}>
              <Link to="/person/$id" params={{ id: String(c.personId) }} className="block outline-none">
                <PersonCard
                  person={creditToPerson(c)}
                  tabIndex={-1}
                  onAction={(action, person) => {
                    if (action === "favorite") togglePersonFavorite(person.id, !person.favorite);
                  }}
                />
              </Link>
            </ShelfItem>
          ))}
          {people.length === 0 && (
            <span className="self-center text-body text-tertiary">
              还没有演职员，可从片库中已存在的演员里添加。
            </span>
          )}
        </Shelf>

        {/* 图片 */}
        {
          <section className="flex flex-col gap-3">
            <div className="flex items-center gap-4 px-8">
              <h2 className="text-title">图片</h2>
              <div className="flex gap-1">
                {groups.map((g) => (
                  <button
                    key={g.type}
                    type="button"
                    onClick={() => setGalleryType(g.type)}
                    className={cn(
                      "h-7 rounded-full px-3 text-caption font-medium transition-colors",
                      g.type === gallery?.type
                        ? "bg-active text-primary"
                        : "text-tertiary hover:text-primary",
                    )}
                  >
                    {artworkTypeLabel[g.type] ?? g.type}{" "}
                    <span className="tabular opacity-60">{g.items.length}</span>
                  </button>
                ))}
              </div>
              <div className="flex-1" />
              <DropdownMenu
                align="end"
                trigger={
                  <Button size="sm" variant="ghost" icon={<ImagePlus />}>
                    添加图片
                  </Button>
                }
                items={(["poster", "backdrop", "dvdcover", "still", "logo"] as const).map((t) => ({
                  id: t,
                  label: `添加${artworkTypeLabel[t]}…`,
                  onSelect: () => addImage(t),
                }))}
              />
            </div>
            {!gallery && (
              <p className="px-8 text-caption text-tertiary">
                还没有图片。可以刮削、点击“添加图片”、把图片文件拖进窗口，或在“更多”里用截图生成海报。
              </p>
            )}
            {gallery && (
              <Shelf itemWidth={gallery.type === "poster" ? 140 : 300} gap={12}>
                {gallery.items.map((a, i) => (
                  <ShelfItem
                    key={a.id}
                    width={gallery.type === "poster" ? 140 : gallery.type === "logo" ? 240 : 300}
                    className="group/art relative"
                  >
                    <button
                      type="button"
                      onClick={() => setViewer({ list: gallery.items, index: i })}
                      className={cn(
                        "group relative block w-full overflow-hidden rounded-md bg-raised ring-1 ring-border-subtle transition-transform duration-(--motion-base) hover:-translate-y-0.5",
                        gallery.type === "poster" ? "aspect-[2/3]" : gallery.type === "dvdcover" ? "aspect-[2/1]" : "aspect-video",
                        gallery.type === "logo" &&
                          "bg-[repeating-conic-gradient(#ffffff0d_0_25%,transparent_0_50%)] bg-[length:16px_16px] p-4",
                      )}
                      style={{ backgroundColor: a.color ?? undefined }}
                    >
                      <img
                        src={imageUrl(a.id, gallery.type === "poster" ? 400 : 800)}
                        alt=""
                        loading="lazy"
                        className={cn(
                          "size-full transition-transform duration-(--motion-slow) group-hover:scale-105",
                          gallery.type === "logo" ? "object-contain" : "object-cover",
                        )}
                      />
                      {a.isPrimary && (
                        <span className="absolute top-1.5 left-1.5 rounded-sm bg-black/60 px-1.5 py-0.5 text-micro text-white">
                          主图
                        </span>
                      )}
                    </button>
                    {/* 悬停操作：设为主图 / 移除（视频旁的原图不会被删除，只是不再显示） */}
                    <div className="pointer-events-none absolute top-1.5 right-1.5 flex gap-1 opacity-0 transition-opacity group-hover/art:pointer-events-auto group-hover/art:opacity-100">
                      {!a.isPrimary && ["poster", "backdrop", "logo", "dvdcover"].includes(a.type) && (
                        <IconButton
                          variant="glass"
                          size="sm"
                          label="设为主图"
                          onClick={() =>
                            withUndo(qc, `已设为主${artworkTypeLabel[a.type]}`, () =>
                              rpc("artworks.setPrimary", { id: a.id }),
                            )
                          }
                        >
                          <Star />
                        </IconButton>
                      )}
                      <IconButton
                        variant="glass"
                        size="sm"
                        label="隐藏图片（可恢复）"
                        onClick={() =>
                          withUndo(qc, "已移除图片", () =>
                            rpc("artworks.setHidden", { id: a.id, hidden: true }),
                          )
                        }
                      >
                        <EyeOff />
                      </IconButton>
                      <IconButton
                        variant="glass"
                        size="sm"
                        label="彻底删除图片"
                        onClick={() => setDeleteArt(a)}
                      >
                        <Trash2 className="text-danger" />
                      </IconButton>
                    </div>
                  </ShelfItem>
                ))}
              </Shelf>
            )}
          </section>
        }

        {/* 文件 */}
        <section className="flex flex-col gap-3 px-8">
          <h2 className="text-title">文件</h2>
          <div className="divide-y divide-border-subtle overflow-hidden rounded-lg border border-border-subtle bg-raised/70">
            {d.files.map((f) => (
              <FileRow
                key={f.id}
                file={f}
                primary={f.id === primaryFile?.id}
                onPlay={() => actions.play(m, f.id)}
                onReveal={() => actions.revealFile(f.path)}
              />
            ))}
          </div>
          {d.extras.length > 0 && (
            <div className="flex flex-wrap gap-2 pt-1">
              {d.extras.map((e) => (
                <Chip key={e.id} tone="outline" icon={<Clapperboard />}>
                  {(
                    {
                      trailer: "预告片",
                      teaser: "先导预告",
                      featurette: "花絮",
                      behind_the_scenes: "幕后",
                      deleted_scene: "删减片段",
                      interview: "访谈",
                    } as Record<string, string>
                  )[e.kind] ?? "其他"}
                  {e.title ? ` · ${e.title}` : ""}
                </Chip>
              ))}
            </div>
          )}
        </section>

        {/* 同系列 / 同导演 */}
        {d.collections.map(
          (c) =>
            c.items.length > 1 && (
              <Shelf key={c.id} title={c.name} itemWidth={150}>
                {c.items.map((x) => (
                  <ShelfItem key={x.id} width={150}>
                    <MovieCardView movie={x} width={150} />
                  </ShelfItem>
                ))}
              </Shelf>
            ),
        )}
        {sameDirector.length > 0 && (
          <Shelf title={`${directors[0]?.name ?? "导演"}的其他作品`} itemWidth={150}>
            {sameDirector.map((x) => (
              <ShelfItem key={x.id} width={150}>
                <MovieCardView movie={x} width={150} />
              </ShelfItem>
            ))}
          </Shelf>
        )}
      </div>

      {editing && <EditMovieDialog detail={d} onClose={() => setEditing(false)} />}
      {scraping && (
        <ScrapeDialog
          mode="single"
          itemId={m.id}
          title={m.title}
          scrapeName={d.scrapeName}
          onClose={() => setScraping(false)}
        />
      )}
      {shooting && (
        <ScreenshotPosterDialog
          itemId={m.id}
          title={m.title}
          year={m.year}
          onClose={() => setShooting(false)}
        />
      )}
      {!d.libraryEnabled && (
        <div className="fixed right-6 bottom-6 z-30 rounded-md border border-warning/40 bg-overlay px-4 py-2.5 text-caption text-warning shadow-overlay">
          这部影片所在的媒体库已禁用，它不会出现在列表和搜索中
        </div>
      )}
      {deleteArt && (
        <ConfirmDialog
          open
          onOpenChange={(o) => !o && setDeleteArt(null)}
          title={`彻底删除这张${artworkTypeLabel[deleteArt.type] ?? "图片"}？`}
          description={
            deleteArt.source === "user"
              ? "会从 Cinebox 中永久删除这张图片，由 Cinebox 托管的原文件和缩略图缓存会一并删除；无法撤销。"
              : "会从 Cinebox 中永久删除这条图片记录和缩略图缓存；托管的图片文件会一并清理，硬盘上本地引用的原始文件不会被删除。无法撤销。"
          }
          confirmLabel="彻底删除"
          danger
          onConfirm={() => {
            const target = deleteArt;
            setDeleteArt(null);
            rpc("artworks.delete", { id: target.id })
              .then(() => {
                qc.invalidateQueries();
                toast(`已删除${artworkTypeLabel[target.type] ?? "图片"}`);
              })
              .catch((e) => toast.error((e as Error).message));
          }}
        />
      )}
      {addingActor && (
        <AddActorDialog
          itemId={m.id}
          existingPersonIds={d.cast.map((c) => c.personId)}
          onClose={() => setAddingActor(false)}
        />
      )}
      {cropUpload && (
        <CropUploadDialog
          ownerId={m.id}
          type={cropUpload.type}
          path={cropUpload.path}
          onClose={() => setCropUpload(null)}
        />
      )}
      {viewer && (
        <ImageViewer
          images={viewer.list}
          index={viewer.index}
          onIndexChange={(i) => setViewer((v) => (v ? { ...v, index: i } : v))}
          onClose={() => setViewer(null)}
          onReveal={actions.revealFile}
        />
      )}
    </div>
  );
}

function HighlightsSection({ itemId, onPlay }: { itemId: number; onPlay: (ms: number) => void }) {
  const qc = useQueryClient();
  const q = useHighlights(itemId);
  const list = q.data ?? [];
  const framesQ = useHighlightFrames(itemId, list);
  const frameMap = useMemo(
    () => new Map((framesQ.data?.frames ?? []).map((f) => [f.timeMs, f.dataUrl])),
    [framesQ.data],
  );
  const remove = async (timeMs: number) => {
    try {
      await rpc("highlights.remove", { id: itemId, timeMs });
      qc.invalidateQueries({ queryKey: ["highlights", itemId] });
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  return (
    <section className="flex flex-col gap-3 px-8">
      <div className="flex items-baseline gap-3">
        <h2 className="flex items-center gap-2 text-title">
          <Sparkles className="size-4 text-accent" />
          高光时刻
        </h2>
        {list.length > 0 && <span className="tabular text-caption text-tertiary">{list.length} 个</span>}
      </div>
      {list.length > 0 ? (
        <>
          <div
            className="grid gap-3"
            style={{ gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))" }}
          >
            {list.map((t) => (
              <HighlightCard
                key={t}
                timeMs={t}
                frameUrl={frameMap.get(t)}
                loading={framesQ.isPending || framesQ.isFetching}
                onPlay={() => onPlay(t)}
                onRemove={() => void remove(t)}
              />
            ))}
          </div>
          {framesQ.isError && (
            <p className="text-caption text-tertiary">
              暂时无法生成高光截图：{(framesQ.error as Error).message}
            </p>
          )}
        </>
      ) : (
        <p className="text-body text-tertiary">
          使用内置播放器播放时按 <code>M</code> 或点击「标记高光」，记录后可以在这里直接跳转播放。
        </p>
      )}
    </section>
  );
}

function QualityBadge({ children }: { children: ReactNode }) {
  return (
    <span className="inline-flex h-5 items-center rounded-sm border border-white/25 px-1.5 text-micro tracking-wide text-primary uppercase">
      {children}
    </span>
  );
}

function Fact({ label, people, text }: { label: string; people?: Detail["crew"]; text?: string }) {
  return (
    <div className="flex gap-3">
      <dt className="w-12 shrink-0 text-tertiary">{label}</dt>
      <dd className="selectable min-w-0 text-primary">
        {people
          ? people.map((p, i) => (
              <span key={p.personId}>
                {i > 0 && " / "}
                <Link to="/person/$id" params={{ id: String(p.personId) }} className="hover:text-accent">
                  {p.name}
                </Link>
              </span>
            ))
          : text}
      </dd>
    </div>
  );
}

function fileLabel(f: MediaFile) {
  const parts = [
    f.versionLabel ?? (f.height ? resolutionLabel(f.height) : undefined),
    f.partNumber ? `第 ${f.partNumber} 段` : undefined,
    f.edition && f.edition !== f.versionLabel ? f.edition : undefined,
  ].filter(Boolean);
  return parts.join(" · ") || (f.path.split(/[\\/]/).pop() ?? f.path);
}

function FileRow({
  file: f,
  primary,
  onPlay,
  onReveal,
}: {
  file: MediaFile;
  primary: boolean;
  onPlay: () => void;
  onReveal: () => void;
}) {
  const audio = f.streams.filter((s) => s.type === "audio");
  const subs = f.streams.filter((s) => s.type === "subtitle");
  const missing = f.status !== "online";
  const tech = [
    f.height ? resolutionLabel(f.height) : undefined,
    f.videoCodec?.toUpperCase(),
    f.hdrFormat,
    f.container?.toUpperCase(),
    f.size > 0 ? formatBytes(f.size) : "0 B",
  ].filter(Boolean);
  return (
    <div className={cn("group flex items-center gap-4 px-4 py-3", missing && "opacity-55")}>
      <span
        className={cn(
          "size-2 shrink-0 rounded-full",
          missing ? "bg-danger" : primary ? "bg-accent" : "bg-border-strong",
        )}
        title={missing ? "文件离线" : primary ? "默认播放版本" : undefined}
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-center gap-2 text-body">
          <span className="font-medium">{fileLabel(f)}</span>
          <span className="tabular text-caption text-tertiary">{tech.join(" · ")}</span>
          {missing && <span className="text-caption text-danger">离线</span>}
        </div>
        <div className="selectable truncate text-caption text-tertiary" title={f.path}>
          {f.path}
        </div>
        {(audio.length > 0 || subs.length > 0) && (
          <div className="flex flex-wrap gap-x-4 gap-y-1 text-caption text-secondary">
            {audio.length > 0 && (
              <span className="flex items-center gap-1.5">
                <Volume2 className="size-3.5 text-tertiary" />
                {audio
                  .map((a) =>
                    [langLabel(a.language), a.codec?.toUpperCase(), channelLabel(a.channels)]
                      .filter(Boolean)
                      .join(" "),
                  )
                  .join("，")}
              </span>
            )}
            {subs.length > 0 && (
              <span className="flex items-center gap-1.5">
                <Subtitles className="size-3.5 text-tertiary" />
                {subs
                  .map((s) =>
                    [
                      langLabel(s.language) ?? "未知",
                      s.isForced ? "强制" : undefined,
                      s.externalPath ? "外挂" : undefined,
                    ]
                      .filter(Boolean)
                      .join(" "),
                  )
                  .join("，")}
              </span>
            )}
          </div>
        )}
      </div>
      <div className="flex gap-1 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
        {!missing && (
          <IconButton label="播放此文件" size="sm" onClick={onPlay}>
            <Play />
          </IconButton>
        )}
        <IconButton label="在资源管理器中显示" size="sm" onClick={onReveal}>
          <FolderOpen />
        </IconButton>
      </div>
    </div>
  );
}

/** 个人评分：5 颗星，支持半星（10 分制） */
function UserRating({ value, onChange }: { value: number | null; onChange: (v: number | null) => void }) {
  const [hover, setHover] = useState<number | null>(null);
  const shown = hover ?? value ?? 0;
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: 仅用于清除悬停预览，评分本身由内部按钮完成
    <div className="flex items-center gap-2" onMouseLeave={() => setHover(null)}>
      <div className="flex" role="radiogroup" aria-label="我的评分">
        {[1, 2, 3, 4, 5].map((i) => {
          const fill = Math.max(0, Math.min(1, (shown - (i - 1) * 2) / 2));
          return (
            <span key={i} className="relative size-6">
              <Star className="absolute inset-0 size-6 text-white/25" />
              <span className="absolute inset-0 overflow-hidden" style={{ width: `${fill * 100}%` }}>
                <Star className="size-6 fill-rating text-rating" />
              </span>
              {[1, 2].map((half) => {
                const v = (i - 1) * 2 + half;
                return (
                  <button
                    key={half}
                    type="button"
                    role="radio"
                    aria-checked={value === v}
                    aria-label={`${v / 2} 星`}
                    className={cn("absolute inset-y-0 w-1/2", half === 1 ? "left-0" : "right-0")}
                    onMouseEnter={() => setHover(v)}
                    onClick={() => onChange(value === v ? null : v)}
                  />
                );
              })}
            </span>
          );
        })}
      </div>
      <span className="tabular whitespace-nowrap text-caption text-secondary">
        {hover != null
          ? `${(hover / 2).toFixed(1)} 星`
          : value != null
            ? `我的评分 ${(value / 2).toFixed(1)}`
            : "我的评分"}
      </span>
    </div>
  );
}

function DetailSkeleton() {
  return (
    <div className="flex gap-10 px-10 pt-24">
      <Skeleton className="aspect-[2/3] w-[240px]" />
      <div className="flex flex-1 flex-col justify-end gap-4 pb-2">
        <Skeleton className="h-12 w-2/3" />
        <Skeleton className="h-5 w-1/3" />
        <Skeleton className="h-10 w-80" />
      </div>
    </div>
  );
}
