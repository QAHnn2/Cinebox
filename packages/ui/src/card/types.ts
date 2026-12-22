/*
 * 卡片数据模型（CardModel）。与 docs/04-数据模型.md §6 对应。
 * UI 包不关心图片从哪来：应用层把 artworkId 转成可直接使用的 src 后传入。
 */

export interface CardImage {
  src: string;
  /** 用于响应式选档，如 { 200: "…/w200", 400: "…/w400" } */
  srcSet?: string;
  blurhash?: string;
  /** 主色 #RRGGBB，图片加载前作为底色 */
  color?: string;
  width?: number;
  height?: number;
}

export type CardAspect = "poster" | "backdrop" | "square";

export const aspectRatio: Record<CardAspect, string> = {
  poster: "2 / 3",
  backdrop: "16 / 9",
  square: "1 / 1",
};

export interface MovieCardData {
  id: number;
  title: string;
  originalTitle?: string;
  year?: number;
  runtimeMin?: number;
  rating?: number;
  userRating?: number;
  poster?: CardImage;
  backdrop?: CardImage;
  logo?: CardImage;
  resolution?: number;
  resolutionLabel?: string;
  hdr?: string;
  genres: string[];
  played: boolean;
  favorite: boolean;
  /** 0~1 */
  progress?: number;
  offline: boolean;
  fileCount: number;
  attrs?: Record<string, unknown>;
}

export interface PersonCardData {
  id: number;
  name: string;
  originalName?: string;
  /** 在当前影片中的角色或职务 */
  subtitle?: string;
  photo?: CardImage;
  movieCount?: number;
  favorite?: boolean;
}

export interface CollectionCardData {
  id: number;
  name: string;
  posters: CardImage[];
  itemCount: number;
  playedCount?: number;
  favorite?: boolean;
}

/** 卡片上可触发的标准动作；应用层统一处理，插件可扩展 */
export type CardActionId = "play" | "favorite" | "played" | "more" | (string & {});
