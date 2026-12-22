/** 生成器内部使用的影片描述，最终写成 Kodi 格式 movie.nfo */

export interface CastMember {
  name: string;
  /** 英文 / 原名，用于查找照片与生成 .actors 文件名 */
  original?: string;
  role?: string;
  /** 英文维基百科条目名，用于取公有领域照片 */
  wiki?: string;
}

export interface CrewMember {
  name: string;
  original?: string;
  wiki?: string;
}

export interface VideoSpec {
  codec: "h264" | "hevc" | "av1" | "mpeg4";
  width: number;
  height: number;
  hdr?: "hdr10" | "dolbyvision" | "hlg";
  audio: { codec: string; channels: number; language: string }[];
  subtitles: string[];
}

export interface MovieSpec {
  title: string;
  originalTitle?: string;
  sortTitle?: string;
  year?: number;
  premiered?: string;
  runtime?: number;
  genres: string[];
  tags?: string[];
  countries?: string[];
  studios?: string[];
  mpaa?: string;
  tagline?: string;
  plot?: string;
  rating?: { source: string; value: number; votes?: number };
  imdb?: string;
  directors: CrewMember[];
  writers?: CrewMember[];
  cast: CastMember[];
  set?: { name: string; overview?: string };
  playcount?: number;
  lastplayed?: string;
  userrating?: number;
  video?: VideoSpec;
}
