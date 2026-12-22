import { type CardImage, type MovieCardData, type PersonCardData, resolutionLabel } from "@cinebox/ui";
import { imageUrl } from "../api/client";
import type { Credit, ImageRef, MovieCard, PersonCard } from "../api/types";

/*
 * 后端 DTO → UI 卡片数据。图片按显示宽度选档并生成 srcset，
 * 高分屏下浏览器自动取更大的一档。
 */

export function toImage(ref: ImageRef | null | undefined, baseWidth: number): CardImage | undefined {
  if (!ref) return undefined;
  const tiers = [200, 400, 800, 1280, 1920];
  const want = tiers.find((t) => t >= baseWidth) ?? 1920;
  const set = tiers.filter((t) => t >= want / 2 && t <= want * 2.5);
  return {
    src: imageUrl(ref.id, want),
    srcSet: set.map((t) => `${imageUrl(ref.id, t)} ${t}w`).join(", "),
    blurhash: ref.blurhash,
    color: ref.color,
    width: ref.w,
    height: ref.h,
  };
}

export function toMovieCardData(m: MovieCard, posterWidth = 200): MovieCardData {
  return {
    id: m.id,
    title: m.title,
    originalTitle: m.originalTitle ?? undefined,
    year: m.year ?? undefined,
    runtimeMin: m.runtimeMin ?? undefined,
    rating: m.rating ?? undefined,
    userRating: m.userRating ?? undefined,
    poster: toImage(m.poster, posterWidth),
    backdrop: toImage(m.backdrop, Math.max(400, posterWidth * 2)),
    logo: m.logo ? { src: imageUrl(m.logo.id, 800) } : undefined,
    resolution: m.resolution ?? undefined,
    resolutionLabel: resolutionLabel(m.resolution ?? undefined),
    hdr: m.hdr ?? undefined,
    genres: m.genres,
    played: m.played,
    favorite: m.favorite,
    progress: m.progress ?? undefined,
    offline: m.offline,
    fileCount: m.fileCount,
  };
}

const roleLabel: Record<string, string> = {
  director: "导演",
  writer: "编剧",
  producer: "制片",
  composer: "配乐",
  cinematographer: "摄影",
  editor: "剪辑",
  creator: "主创",
};

export function creditToPerson(c: Credit): PersonCardData {
  return {
    id: c.personId,
    name: c.name,
    originalName: c.originalName ?? undefined,
    subtitle: c.character ?? roleLabel[c.role] ?? c.role,
    favorite: c.favorite,
    photo: toImage(c.photo, 200),
  };
}

export function toPersonCardData(p: PersonCard): PersonCardData {
  return {
    id: p.id,
    name: p.name,
    originalName: p.originalName ?? undefined,
    photo: toImage(p.photo, 200),
    movieCount: p.movieCount,
    favorite: p.favorite,
  };
}

export { roleLabel };
