import { Heart, MoreHorizontal, Play } from "lucide-react";
import { formatRuntime } from "../lib/format";
import { MediaCard, type MediaCardProps } from "./media-card";
import {
  CardAction,
  CardBadge,
  CardFallback,
  CardMedia,
  CardMeta,
  CardOverlay,
  CardPlayedMark,
  CardProgress,
  CardRating,
  CardStack,
  CardTitle,
} from "./primitives";
import type { CardActionId, CollectionCardData, MovieCardData, PersonCardData } from "./types";

/*
 * 内置卡片预设。每个预设只是把积木放进 MediaCard 的插槽，十几行即可得到一种卡片。
 * 想要新样式：复制一个预设改插槽，或用声明式卡片模板（M2，packages/card-engine）。
 */

type Shared = Omit<MediaCardProps, "media" | "aspect">;

export interface MovieCardOptions {
  showRating?: boolean;
  showBadges?: boolean;
  showPlayed?: boolean;
  showMeta?: boolean;
}

export interface PosterCardProps extends Shared, MovieCardOptions {
  movie: MovieCardData;
  onAction?: (action: CardActionId, movie: MovieCardData) => void;
  sizes?: string;
}

function qualityBadges(m: MovieCardData) {
  const out: string[] = [];
  if (m.resolutionLabel && (m.resolution ?? 0) >= 2160) out.push(m.resolutionLabel);
  if (m.hdr) out.push(m.hdr === "DV" ? "杜比视界" : "HDR");
  return out;
}

/** 海报卡：海报墙默认卡片 */
export function PosterCard({
  movie: m,
  onAction,
  sizes,
  showRating = true,
  showBadges = true,
  showPlayed = true,
  showMeta = true,
  ...rest
}: PosterCardProps) {
  const badges = showBadges ? qualityBadges(m) : [];
  return (
    <MediaCard
      aspect="poster"
      offline={m.offline}
      media={
        <CardMedia
          image={m.poster}
          alt={m.title}
          sizes={sizes}
          fallback={<CardFallback title={m.title} subtitle={m.year?.toString()} />}
        />
      }
      topLeft={
        m.offline ? (
          <CardBadge tone="danger">离线</CardBadge>
        ) : (
          badges.length > 0 && badges.map((b) => <CardBadge key={b}>{b}</CardBadge>)
        )
      }
      topRight={showRating && <CardRating value={m.rating} />}
      bottomRight={showPlayed && m.played && <CardPlayedMark />}
      bottom={<CardProgress value={m.progress} />}
      hover={
        <CardOverlay>
          <CardAction primary label="播放" icon={<Play />} onAction={() => onAction?.("play", m)} />
          <div className="absolute right-2 bottom-2 flex gap-1.5">
            <CardAction
              label={m.favorite ? "取消收藏" : "收藏"}
              icon={<Heart />}
              active={m.favorite}
              onAction={() => onAction?.("favorite", m)}
            />
            <CardAction label="更多" icon={<MoreHorizontal />} onAction={() => onAction?.("more", m)} />
          </div>
        </CardOverlay>
      }
      footer={
        <>
          <CardTitle>{m.title}</CardTitle>
          {showMeta && <CardMeta items={[m.year, m.runtimeMin && formatRuntime(m.runtimeMin)]} />}
        </>
      }
      {...rest}
    />
  );
}

export interface BackdropCardProps extends Shared {
  movie: MovieCardData;
  onAction?: (action: CardActionId, movie: MovieCardData) => void;
  /** 显示剩余时长等说明，如 "剩余 42 分钟" */
  note?: string;
}

/** 横幅卡：继续观看、首页推荐 */
export function BackdropCard({ movie: m, onAction, note, ...rest }: BackdropCardProps) {
  return (
    <MediaCard
      aspect="backdrop"
      offline={m.offline}
      media={
        <CardMedia
          image={m.backdrop ?? m.poster}
          alt={m.title}
          fallback={<CardFallback title={m.title} subtitle={m.year?.toString()} />}
        />
      }
      caption={
        <div className="flex flex-col gap-0.5">
          {m.logo ? (
            <img src={m.logo.src} alt={m.title} className="max-h-10 max-w-[60%] object-contain object-left" />
          ) : (
            <span className="truncate text-title text-white drop-shadow">{m.title}</span>
          )}
          <span className="text-caption text-white/70">
            {note ?? [m.year, m.genres.slice(0, 2).join(" / ")].filter(Boolean).join(" · ")}
          </span>
        </div>
      }
      topRight={<CardRating value={m.rating} />}
      bottom={<CardProgress value={m.progress} />}
      hover={
        <CardOverlay className="bg-black/30">
          <CardAction primary label="播放" icon={<Play />} onAction={() => onAction?.("play", m)} />
        </CardOverlay>
      }
      {...rest}
    />
  );
}

export interface PersonCardProps extends Shared {
  person: PersonCardData;
  shape?: "circle" | "portrait";
  onAction?: (action: CardActionId, person: PersonCardData) => void;
}

/** 人物卡：演职员列表、人物页 */
export function PersonCard({ person: p, shape = "circle", onAction, ...rest }: PersonCardProps) {
  const round = shape === "circle";
  return (
    <MediaCard
      aspect={round ? "square" : "poster"}
      round={round}
      footerAlign={round ? "center" : "start"}
      media={
        <CardMedia
          image={p.photo}
          alt={p.name}
          fallback={<CardFallback title={p.name} variant="initials" />}
        />
      }
      topRight={
        p.favorite ? (
          <span className="flex size-5 items-center justify-center rounded-full bg-black/60 text-accent shadow-[0_2px_8px_rgb(0_0_0/0.35)] backdrop-blur-sm">
            <Heart className="size-3 fill-current" />
          </span>
        ) : undefined
      }
      hover={
        <CardOverlay className="bg-black/25">
          <CardAction
            label={p.favorite ? "取消收藏" : "收藏"}
            icon={<Heart />}
            active={p.favorite}
            onAction={() => onAction?.("favorite", p)}
          />
        </CardOverlay>
      }
      footer={
        <>
          <CardTitle className={round ? "text-caption font-semibold" : undefined}>{p.name}</CardTitle>
          <CardMeta
            className={round ? "justify-center" : undefined}
            items={[p.subtitle ?? (p.movieCount != null ? `${p.movieCount} 部作品` : undefined)]}
          />
        </>
      }
      {...rest}
    />
  );
}

export interface CollectionCardProps extends Shared {
  collection: CollectionCardData;
  onAction?: (action: CardActionId, collection: CollectionCardData) => void;
}

/** 系列卡：多张海报 3D 错落叠放 */
export function CollectionCard({ collection: c, onAction, ...rest }: CollectionCardProps) {
  return (
    <MediaCard
      aspect="poster"
      media={
        <div className="absolute inset-0 overflow-hidden bg-[radial-gradient(120%_90%_at_50%_0%,var(--bg-overlay),var(--bg-raised)_68%)]">
          <div className="pointer-events-none absolute inset-x-0 bottom-0 h-1/2 bg-[radial-gradient(70%_70%_at_50%_100%,rgb(0_0_0/0.4),transparent_72%)]" />
          {c.posters.length > 0 ? (
            <CardStack images={c.posters} alt={c.name} />
          ) : (
            <CardFallback title={c.name} />
          )}
          <div className="pointer-events-none absolute inset-0 z-10 bg-[linear-gradient(128deg,rgb(255_255_255/0.10)_0%,transparent_30%,transparent_72%,rgb(0_0_0/0.18)_100%)]" />
        </div>
      }
      topLeft={
        c.favorite ? (
          <span className="flex size-5 items-center justify-center rounded-full bg-black/60 text-accent shadow-[0_2px_8px_rgb(0_0_0/0.35)] backdrop-blur-sm">
            <Heart className="size-3 fill-current" />
          </span>
        ) : undefined
      }
      topRight={<CardBadge>{c.itemCount} 部</CardBadge>}
      hover={
        <CardOverlay className="bg-black/20">
          <CardAction
            label={c.favorite ? "取消收藏" : "收藏"}
            icon={<Heart />}
            active={c.favorite}
            onAction={() => onAction?.("favorite", c)}
          />
        </CardOverlay>
      }
      footer={
        <>
          <CardTitle>{c.name}</CardTitle>
          <CardMeta items={[c.playedCount != null ? `看过 ${c.playedCount}/${c.itemCount}` : undefined]} />
        </>
      }
      {...rest}
    />
  );
}
