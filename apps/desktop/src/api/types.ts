// 与 crates/cinebox-db/src/models.rs 一一对应

export interface ImageRef {
  id: number;
  blurhash?: string;
  color?: string;
  w?: number;
  h?: number;
}

export interface MovieCard {
  id: number;
  uid: string;
  title: string;
  originalTitle: string | null;
  year: number | null;
  runtimeMin: number | null;
  rating: number | null;
  userRating: number | null;
  poster: ImageRef | null;
  backdrop: ImageRef | null;
  still?: ImageRef | null;
  altPoster?: ImageRef | null;
  /** DVD 展开封面（正反面 + 书脊），用于 3D 艺术展示 */
  dvdCover?: ImageRef | null;
  logo: ImageRef | null;
  resolution: number | null;
  hdr: string | null;
  genres: string[];
  played: boolean;
  playCount: number;
  favorite: boolean;
  progress: number | null;
  offline: boolean;
  fileCount: number;
  addedAt: number;
  totalSize: number | null;
  overview: string | null;
  libraryId: number;
}

export interface PersonCard {
  id: number;
  name: string;
  originalName: string | null;
  photo: ImageRef | null;
  movieCount: number;
  favorite: boolean;
}

export interface CollectionCard {
  id: number;
  name: string;
  kind: "franchise" | "manual";
  posters: ImageRef[];
  itemCount: number;
  playedCount: number;
  favorite: boolean;
}

export interface Credit {
  personId: number;
  name: string;
  originalName: string | null;
  role: string;
  character: string | null;
  favorite: boolean;
  photo: ImageRef | null;
}

export interface Artwork {
  id: number;
  type: string;
  width: number | null;
  height: number | null;
  blurhash: string | null;
  color: string | null;
  isPrimary: boolean;
  source: string;
  path: string | null;
  broken: boolean;
}

export interface Stream {
  type: "video" | "audio" | "subtitle";
  codec: string | null;
  language: string | null;
  title: string | null;
  channels: number | null;
  isForced: boolean;
  externalPath: string | null;
}

export interface MediaFile {
  id: number;
  path: string;
  size: number;
  status: "online" | "missing" | "ignored";
  edition: string | null;
  partNumber: number | null;
  versionLabel: string | null;
  isPrimary: boolean;
  container: string | null;
  durationMs: number | null;
  videoCodec: string | null;
  width: number | null;
  height: number | null;
  hdrFormat: string | null;
  streams: Stream[];
}

export interface UserData {
  played: boolean;
  playCount: number;
  lastPlayedAt: number | null;
  positionMs: number | null;
  favorite: boolean;
  userRating: number | null;
  note: string | null;
}

export interface MovieDetail {
  card: MovieCard;
  sortTitle: string | null;
  tagline: string | null;
  overview: string | null;
  releaseDate: string | null;
  contentRating: string | null;
  folderPath: string | null;
  countries: string[];
  studios: string[];
  tags: string[];
  aliases: string[];
  ratings: { source: string; value: number; votes: number | null }[];
  externalIds: [string, string][];
  cast: Credit[];
  crew: Credit[];
  artworks: Artwork[];
  files: MediaFile[];
  extras: { id: number; kind: string; title: string | null; path: string | null }[];
  collections: { id: number; name: string; items: MovieCard[] }[];
  user: UserData;
  matchState: string;
  updatedAt: number;
  /** 标识名：刮削时使用的标准名称，默认是主视频文件名 */
  scrapeName: string | null;
  scrapeState: "none" | "success" | "failed";
  scrapedAt: number | null;
  scrapeNote: string | null;
  /** 用户编辑过、扫描不再覆盖的字段 */
  lockedFields: string[];
  libraryEnabled: boolean;
}

export interface MoviePatch {
  scrapeName?: string;
  title?: string;
  originalTitle?: string;
  sortTitle?: string;
  year?: number | null;
  releaseDate?: string;
  runtime?: number | null;
  contentRating?: string;
  tagline?: string;
  overview?: string;
  genres?: string[];
  tags?: string[];
}

export interface PersonDetail {
  id: number;
  name: string;
  originalName: string | null;
  favorite: boolean;
  biography: string | null;
  birthDate: string | null;
  deathDate: string | null;
  birthPlace: string | null;
  photo: ImageRef | null;
  photos: Artwork[];
  aliases: string[];
  credits: { role: string; character: string | null; movie: MovieCard }[];
}

export interface CollectionDetail {
  id: number;
  name: string;
  kind: "franchise" | "manual";
  favorite: boolean;
  overview: string | null;
  items: MovieCard[];
}

export interface Library {
  id: number;
  name: string;
  kind: string;
  folders: { id: number; path: string; lastScanAt: number | null; online: boolean; watch: boolean }[];
  itemCount: number;
  enabled: boolean;
}

export interface RemoteShare {
  id: string;
  protocol: "smb" | "webdav";
  name: string;
  host: string;
  port: number | null;
  path: string;
  username: string;
  secure: boolean;
  autoMount: boolean;
  hasPassword: boolean;
  drive: string | null;
  root: string | null;
  target: string;
  mounted: boolean;
  accessible: boolean;
}

export interface RemoteMountResult {
  id: string;
  protocol: "smb" | "webdav";
  drive: string;
  root: string;
  target: string;
}

export interface FacetValue {
  value: string;
  label: string;
  count: number;
}

export interface Facets {
  genres: FacetValue[];
  tags: FacetValue[];
  countries: FacetValue[];
  decades: FacetValue[];
  resolutions: FacetValue[];
  scrape: FacetValue[];
  yearMin: number | null;
  yearMax: number | null;
  total: number;
}

export interface GenreCatalog {
  generatedAt: number;
  genres: FacetValue[];
}

export interface SearchHit {
  entity: "movie" | "person" | "collection";
  id: number;
  title: string;
  subtitle: string | null;
  image: ImageRef | null;
}

export interface JobStatus {
  kind: "scan" | "artwork" | "probe" | "scrape";
  running: boolean;
  phase: string;
  done: number;
  total: number;
  message: string | null;
  startedAt: number;
}

export interface TaskRecord {
  id: number;
  kind: string;
  category: string;
  title: string;
  status: "queued" | "running" | "succeeded" | "failed" | "cancelled";
  phase: string;
  message: string | null;
  done: number;
  total: number;
  /** 0-100；无法估算进度时为 null */
  percent: number | null;
  cancellable: boolean;
  error: string | null;
  meta: Record<string, unknown>;
  createdAt: number;
  startedAt: number | null;
  finishedAt: number | null;
  updatedAt: number;
}

export interface FilterCond {
  field: string;
  op: string;
  value: unknown;
  role?: string;
}

export interface Filter {
  all?: FilterCond[];
  any?: FilterCond[];
  libraryId?: number | null;
}

export type SortField =
  "added" | "title" | "year" | "rating" | "userRating" | "runtime" | "lastPlayed" | "playCount" | "size" | "random";

export interface Sort {
  field: SortField;
  dir: "asc" | "desc";
}

export interface PlayerSettings {
  /** builtin：内置 VLC；system：系统默认；custom：指定播放器；ask：每次播放时询问 */
  kind: "builtin" | "system" | "custom" | "ask";
  path: string | null;
  args: string | null;
  /** 内置 VLC 播放器目录或 vlc.exe 路径（留空自动探测） */
  vlcPath: string | null;
}

export interface PlayOption {
  kind: "builtin" | "system" | "custom";
  label: string;
  description: string;
}

export type PlayResult =
  | {
      mode: "builtin";
      id: number;
      title: string;
      path: string;
      files: string[];
      startMs: number;
      vlcPath: string;
      width?: number | null;
      height?: number | null;
    }
  | { mode: "external"; files: string[] }
  | { mode: "choose"; options: PlayOption[] };

export interface HighlightResult {
  ok: boolean;
  message: string;
  highlights: number[];
  timeMs: number;
}

export interface TagInfo {
  id: number;
  name: string;
  color: string | null;
  count: number;
}

export interface SmartList {
  id: number;
  name: string;
  icon: string | null;
  /** 前端筛选状态原样保存：{ f, lib } */
  filter: { f?: unknown; lib?: number };
  sort: Sort | null;
}

export interface CollectionRow {
  id: number;
  name: string;
  kind: string;
  itemCount: number;
}

export interface ProxyConfig {
  mode: "none" | "system" | "custom";
  url: string;
  username: string;
}

export interface HttpConfig {
  proxy: ProxyConfig;
  timeoutSecs: number;
  intervalMs: number;
  userAgent: string;
}

export interface ScraperRow {
  id: number;
  kind: string;
  name: string;
  enabled: boolean;
  priority: number;
  settings: Record<string, unknown>;
  http: HttpConfig;
  hasPassword: boolean;
  /** 密钥类设置是否已填写（内容不返回） */
  secretsSet: Record<string, boolean>;
}

export interface ScraperKind {
  kind: string;
  name: string;
  description: string;
  fields: {
    key: string;
    label: string;
    type: "select" | "number" | "text" | "secret";
    options: [string, string][];
    hint: string;
  }[];
  defaults: Record<string, unknown>;
}

export interface ScrapeCandidate {
  id: string;
  title: string;
  year: number | null;
  kind: string | null;
  poster: string | null;
  subtitle: string | null;
  score: number;
}

export interface ScrapeSearchResult {
  query: { titles: string[]; year: number | null; externalIds: [string, string][] };
  results: {
    scraperId: number;
    name: string;
    candidates: ScrapeCandidate[];
    suggested?: string | null;
    known?: string | null;
    error?: string;
  }[];
}

export interface PlazaHighlight {
  item: MovieCard;
  momentsMs: number[];
}

export interface PlazaData {
  carousel: MovieCard[];
  highlights: PlazaHighlight[];
  recommended: MovieCard[];
  recommendedBasis: string;
  recentlyAdded: MovieCard[];
  favorites: MovieCard[];
  recentlyPlayed: MovieCard[];
  mostPlayed: MovieCard[];
  highRated: MovieCard[];
  random: MovieCard[];
  featuredActors: PersonCard[];
}

export interface BitLockerDisk {
  drive: string;
  root: string;
  label: string;
  filesystem: string | null;
  driveType: "fixed" | "removable" | string;
  accessible: boolean;
  locked: boolean;
  totalBytes: number | null;
  freeBytes: number | null;
  configured: boolean;
  autoUnlock: boolean;
  hasPassword: boolean;
}

export interface BitLockerUnlockDriveResult {
  drive: string;
  ok: boolean;
  message: string;
}

export interface BitLockerUnlockResult {
  results: BitLockerUnlockDriveResult[];
  unlocked: string[];
  failed: BitLockerUnlockDriveResult[];
}
