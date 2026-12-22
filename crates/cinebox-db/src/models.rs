//! 对外的数据结构（DTO）。序列化为 camelCase，与前端 TypeScript 类型一一对应
//! （apps/desktop/src/api/types.ts）。

use serde::{Deserialize, Serialize};

/// 卡片与列表里用到的图片引用。前端按 id 拼出 `/img/{id}/w{宽度}` 地址。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRef {
    pub id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blurhash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovieCard {
    pub id: i64,
    pub uid: String,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub runtime_min: Option<i64>,
    pub rating: Option<f64>,
    pub user_rating: Option<f64>,
    pub poster: Option<ImageRef>,
    pub backdrop: Option<ImageRef>,
    /// 第一张可用剧照（横图），广场轮播在海报/背景图缺失时使用
    pub still: Option<ImageRef>,
    /// 非封面海报中优先取横版的一张（刮削保留的原始横版封面/海报），轮播首选
    pub alt_poster: Option<ImageRef>,
    /// DVD 展开封面（正反面 + 书脊），用于 3D 艺术展示
    pub dvd_cover: Option<ImageRef>,
    pub logo: Option<ImageRef>,
    pub resolution: Option<i64>,
    pub hdr: Option<String>,
    pub genres: Vec<String>,
    pub played: bool,
    pub play_count: i64,
    pub favorite: bool,
    pub progress: Option<f64>,
    pub offline: bool,
    pub file_count: i64,
    pub added_at: i64,
    pub total_size: Option<i64>,
    /// 简介前 240 字，横幅视图用
    pub overview: Option<String>,
    pub library_id: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonCard {
    pub id: i64,
    pub name: String,
    pub original_name: Option<String>,
    pub photo: Option<ImageRef>,
    pub movie_count: i64,
    pub favorite: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCard {
    pub id: i64,
    pub name: String,
    /// franchise：来自 NFO 的系列；manual：用户自建片单
    pub kind: String,
    pub posters: Vec<ImageRef>,
    pub item_count: i64,
    pub played_count: i64,
    pub favorite: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    pub person_id: i64,
    pub name: String,
    pub original_name: Option<String>,
    pub role: String,
    pub character: Option<String>,
    pub favorite: bool,
    pub photo: Option<ImageRef>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artwork {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub blurhash: Option<String>,
    pub color: Option<String>,
    pub is_primary: bool,
    pub source: String,
    pub path: Option<String>,
    pub broken: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    #[serde(rename = "type")]
    pub kind: String,
    pub codec: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub channels: Option<i64>,
    pub is_forced: bool,
    pub external_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFile {
    pub id: i64,
    pub path: String,
    pub size: i64,
    pub status: String,
    pub edition: Option<String>,
    pub part_number: Option<i64>,
    pub version_label: Option<String>,
    pub is_primary: bool,
    pub container: Option<String>,
    pub duration_ms: Option<i64>,
    pub video_codec: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub hdr_format: Option<String>,
    pub streams: Vec<Stream>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRenameRow {
    pub id: i64,
    pub path: String,
    pub rel_path: String,
    pub status: String,
    pub is_primary: bool,
    pub part_number: Option<i64>,
    pub version_label: Option<String>,
    pub folder_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RatingEntry {
    pub source: String,
    pub value: f64,
    pub votes: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Extra {
    pub id: i64,
    pub kind: String,
    pub title: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRef {
    pub id: i64,
    pub name: String,
    pub items: Vec<MovieCard>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserData {
    pub played: bool,
    pub play_count: i64,
    pub last_played_at: Option<i64>,
    pub position_ms: Option<i64>,
    pub favorite: bool,
    pub user_rating: Option<f64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovieDetail {
    pub card: MovieCard,
    pub sort_title: Option<String>,
    pub tagline: Option<String>,
    pub overview: Option<String>,
    pub release_date: Option<String>,
    pub content_rating: Option<String>,
    pub folder_path: Option<String>,
    pub countries: Vec<String>,
    pub studios: Vec<String>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub ratings: Vec<RatingEntry>,
    pub external_ids: Vec<(String, String)>,
    pub cast: Vec<Credit>,
    pub crew: Vec<Credit>,
    pub artworks: Vec<Artwork>,
    pub files: Vec<MediaFile>,
    pub extras: Vec<Extra>,
    pub collections: Vec<CollectionRef>,
    pub user: UserData,
    pub match_state: String,
    pub updated_at: i64,
    /// 标识名：刮削时使用的标准名称，默认是主视频文件名
    pub scrape_name: Option<String>,
    /// none / success / failed
    pub scrape_state: String,
    pub scraped_at: Option<i64>,
    /// 成功时为数据来源，失败时为原因
    pub scrape_note: Option<String>,
    /// 用户编辑过、扫描不再覆盖的字段
    pub locked_fields: Vec<String>,
    pub library_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filmography {
    pub role: String,
    pub character: Option<String>,
    pub movie: MovieCard,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonDetail {
    pub id: i64,
    pub name: String,
    pub original_name: Option<String>,
    pub favorite: bool,
    pub biography: Option<String>,
    pub birth_date: Option<String>,
    pub death_date: Option<String>,
    pub birth_place: Option<String>,
    pub photo: Option<ImageRef>,
    pub photos: Vec<Artwork>,
    pub aliases: Vec<String>,
    pub credits: Vec<Filmography>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionDetail {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub favorite: bool,
    pub overview: Option<String>,
    pub items: Vec<MovieCard>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFolder {
    pub id: i64,
    pub path: String,
    pub last_scan_at: Option<i64>,
    pub online: bool,
    /// 是否监听文件变化
    pub watch: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub folders: Vec<LibraryFolder>,
    pub item_count: i64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacetValue {
    pub value: String,
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facets {
    pub genres: Vec<FacetValue>,
    pub tags: Vec<FacetValue>,
    pub countries: Vec<FacetValue>,
    pub decades: Vec<FacetValue>,
    pub resolutions: Vec<FacetValue>,
    pub scrape: Vec<FacetValue>,
    pub year_min: Option<i64>,
    pub year_max: Option<i64>,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeSection {
    pub id: String,
    pub title: String,
    pub items: Vec<MovieCard>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub entity: String,
    pub id: i64,
    pub title: String,
    pub subtitle: Option<String>,
    pub image: Option<ImageRef>,
}

/// 广场页数据：本地片库聚合、推荐与高光时刻
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlazaHighlight {
    pub item: MovieCard,
    pub moments_ms: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlazaData {
    pub carousel: Vec<MovieCard>,
    pub highlights: Vec<PlazaHighlight>,
    pub recommended: Vec<MovieCard>,
    pub recommended_basis: String,
    pub recently_added: Vec<MovieCard>,
    pub favorites: Vec<MovieCard>,
    pub recently_played: Vec<MovieCard>,
    pub most_played: Vec<MovieCard>,
    pub high_rated: Vec<MovieCard>,
    pub random: Vec<MovieCard>,
    pub featured_actors: Vec<PersonCard>,
}

/// 后台图片分析任务的待处理项
#[derive(Debug, Clone)]
pub struct PendingArtwork {
    pub id: i64,
    /// referenced 为绝对路径；managed 为相对数据目录的路径
    pub path: String,
    pub kind: String,
    pub storage: String,
}

/// 图片协议查询用：原图位置
#[derive(Debug, Clone)]
pub struct ArtworkSource {
    pub id: i64,
    pub storage: String,
    pub path: Option<String>,
    pub source_mtime: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub id: i64,
    pub name: String,
    pub color: Option<String>,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartList {
    pub id: i64,
    pub name: String,
    pub icon: Option<String>,
    /// 前端筛选状态原样保存（JSON）
    pub filter: serde_json::Value,
    pub sort: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub item_count: i64,
}
