//! Cinebox 应用服务层。
//!
//! 所有前端可调用的能力都通过 [`App::call`] 这一个 RPC 入口暴露：方法名 + JSON 参数 → JSON 结果。
//! Tauri 外壳与开发用 HTTP 服务（apps/devserver）都只是它的传输层；
//! 将来的本地 HTTP API 与插件宿主也复用这里，并在入口处加权限检查。

mod bitlocker;
mod chrome_cookies;
mod disk;
mod genres;
mod jobs;
mod manage;
mod map;
pub mod player;
mod probe;
mod remote;
mod scrape;
mod tools;
mod watch;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cinebox_db::{Db, Filter, Sort};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use jobs::{JobStatus, ScanTarget};
use jobs::Jobs;
pub use player::PlayerSettings;

fn fmt_ms(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{sec:02}")
    } else {
        format!("{m:02}:{sec:02}")
    }
}

/// 事件出口：Tauri 外壳转成 app.emit，开发服务转成 SSE
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Db(#[from] cinebox_db::Error),
    #[error("参数错误：{0}")]
    Args(String),
    #[error("未知方法：{0}")]
    UnknownMethod(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Other(String),
}

/// 返回给前端的错误
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        let code = match &e {
            Error::Db(cinebox_db::Error::NotFound(_)) => "not_found",
            Error::Db(cinebox_db::Error::Invalid(_)) | Error::Args(_) => "invalid",
            Error::UnknownMethod(_) => "unknown_method",
            _ => "internal",
        };
        ApiError { code, message: e.to_string() }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct App {
    db: Arc<Db>,
    data_dir: PathBuf,
    thumbs_dir: PathBuf,
    jobs: Arc<Jobs>,
    genres: Arc<genres::GenreCache>,
    watcher: Arc<watch::FolderWatcher>,
    bitlocker: bitlocker::BitLockerManager,
    remote: remote::RemoteManager,
    /// 指向自身，后台任务需要持有 App
    me: std::sync::Weak<App>,
}

pub(crate) fn args<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| Error::Args(e.to_string()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdArg {
    id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdsArg {
    ids: Vec<i64>,
}

const AUTO_BACKUP_KEEP: usize = 7;

/// 启动时每天自动备份一次数据库，保留最近 7 份自动备份。
fn auto_backup_database(db: &Db, data_dir: &Path) {
    let dir = data_dir.join("backups");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::warn!(error = %e, "无法创建数据库备份目录");
        return;
    }
    let day = cinebox_db::now_ms() / 86_400_000;
    let dest = dir.join(format!("auto-{day}.db"));
    if !dest.exists() {
        match db.backup_to(&dest) {
            Ok(()) => tracing::info!(dest = %dest.display(), "已创建每日数据库备份"),
            Err(e) => tracing::warn!(error = %e, "自动备份数据库失败"),
        }
    }
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let mut autos: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("auto-") && n.ends_with(".db"))
        })
        .collect();
    autos.sort();
    let remove = autos.len().saturating_sub(AUTO_BACKUP_KEEP);
    for p in autos.into_iter().take(remove) {
        let _ = std::fs::remove_file(p);
    }
}

impl App {
    /// 打开数据目录（不存在则创建）。目录结构见 docs/03-技术选型与架构.md §9。
    pub fn open(data_dir: impl AsRef<Path>, events: Arc<dyn EventSink>) -> Result<Arc<Self>> {
        let data_dir = data_dir.as_ref().to_path_buf();
        let thumbs_dir = data_dir.join("cache").join("thumbs");
        std::fs::create_dir_all(&thumbs_dir)?;
        std::fs::create_dir_all(data_dir.join("artwork"))?;
        let db = Arc::new(Db::open(data_dir.join("library.db"))?);
        // 上次应用退出时未完成的任务标记为已中断
        let _ = db.fail_interrupted_tasks();
        auto_backup_database(&db, &data_dir);
        scrape::ensure_builtin_scrapers(&db)?;
        let genre_cache = genres::GenreCache::load(db.clone(), &data_dir);
        let jobs = Jobs::new(db.clone(), data_dir.clone(), thumbs_dir.clone(), events.clone(), genre_cache.clone());
        let watcher = watch::FolderWatcher::new(Arc::downgrade(&jobs));
        let app = Arc::new_cyclic(|me| Self {
            db,
            data_dir,
            thumbs_dir,
            jobs,
            genres: genre_cache.clone(),
            watcher,
            bitlocker: bitlocker::BitLockerManager::default(),
            remote: remote::RemoteManager::default(),
            me: me.clone(),
        });
        app.refresh_watches();
        // 先读文件缓存，后台立即刷新并定时更新类型目录
        genre_cache.start_timer(events);
        // 上次未处理完的图片、技术信息继续处理
        app.jobs.request_artwork();
        app.jobs.request_probe();
        // 定时检测媒体库所在磁盘是否可访问（BitLocker 未解锁 / 移动硬盘未接入 → 影片离线）
        app.start_disk_monitor();
        // 自动重挂已配置的 SMB / WebDAV 网络共享，断线后每 60 秒重试
        app.start_remote_mounts();
        Ok(app)
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// 立即把数据库备份到 `backups/manual-<时间戳>.db`
    pub fn backup_database(&self) -> Result<PathBuf> {
        let dir = self.data_dir.join("backups");
        std::fs::create_dir_all(&dir)?;
        let dest = dir.join(format!("manual-{}.db", cinebox_db::now_ms()));
        self.db.backup_to(&dest)?;
        Ok(dest)
    }

    /// 图片协议：返回指定宽度缩略图的本地路径。width 为 None 时返回原图。
    pub fn image_path(&self, artwork_id: i64, width: Option<u32>) -> Result<Option<PathBuf>> {
        let Some(src) = self.db.artwork_source(artwork_id)? else { return Ok(None) };
        let Some(path) = src.path else { return Ok(None) };
        let original = if src.storage == "managed" { self.data_dir.join(&path) } else { PathBuf::from(&path) };
        match width {
            None => Ok(Some(original)),
            Some(w) => match cinebox_media::ensure_thumb(&original, &self.thumbs_dir, artwork_id, w) {
                Ok(p) => Ok(Some(p)),
                Err(e) => {
                    tracing::debug!(artwork_id, error = %e, "生成缩略图失败");
                    Ok(None)
                }
            },
        }
    }

    /// 按当前媒体库设置重新监听文件夹：启用的库、开启了监听、当前可访问的文件夹
    pub fn refresh_watches(&self) {
        match self.db.watched_folders() {
            Ok(f) => self.watcher.set_roots(f.into_iter().map(PathBuf::from).filter(|p| p.is_dir()).collect()),
            Err(e) => tracing::warn!(error = %e, "读取监听文件夹失败"),
        }
    }

    pub(crate) fn self_arc(&self) -> Option<Arc<App>> {
        self.me.upgrade()
    }

    /// 是否有后台任务在运行（迁移数据目录前检查）
    pub fn busy(&self) -> bool {
        self.jobs.status().iter().any(|j| j.running)
    }

    /// 把全部数据复制到新的数据目录：数据库用 VACUUM INTO 生成一致的副本，图片与缩略图缓存逐个复制。
    /// 原目录保持不变。目标目录必须为空或不存在。
    pub fn export_data(&self, dest: &Path) -> Result<()> {
        if self.busy() {
            return Err(Error::Other("扫描或图片处理进行中，请稍后再更换数据目录".into()));
        }
        std::fs::create_dir_all(dest)?;
        if std::fs::read_dir(dest)?.next().is_some() {
            return Err(Error::Other("目标文件夹不是空的，请选择一个空文件夹".into()));
        }
        self.db.writer().execute("VACUUM INTO ?1", [dest.join("library.db").to_string_lossy()]).map_err(cinebox_db::Error::from)?;
        for sub in ["artwork", "cache"] {
            copy_dir(&self.data_dir.join(sub), &dest.join(sub))?;
        }
        Ok(())
    }

    /// RPC 入口
    pub fn call(&self, method: &str, a: Value) -> Result<Value> {
        let db = &self.db;
        let v = match method {
            // ── 媒体库 ──
            "libraries.list" => json!(db.libraries()?),
            // ── 网络共享（SMB / WebDAV）──
            "remote.list" => json!(self.remote_list()?),
            "remote.save" => json!(self.remote_save(a)?),
            "remote.remove" => {
                self.remote_remove(a)?;
                Value::Null
            }
            "remote.mount" => json!(self.remote_mount(a)?),
            "remote.unmount" => {
                self.remote_unmount(a)?;
                Value::Null
            }
            "libraries.create" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    name: String,
                    folders: Vec<String>,
                    #[serde(default)]
                    network: bool,
                }
                let A { name, folders, network } = args(a)?;
                let folders: Vec<String> =
                    folders.iter().map(|f| f.trim()).filter(|f| !f.is_empty()).map(jobs::normalize).collect();
                if folders.is_empty() {
                    return Err(Error::Args("至少需要一个文件夹".into()));
                }
                for f in &folders {
                    if !Path::new(f).is_dir() {
                        return Err(Error::Args(format!("文件夹不存在：{f}")));
                    }
                }
                let name = if name.trim().is_empty() {
                    Path::new(&folders[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "媒体库".into())
                } else {
                    name.trim().to_string()
                };
                let id = db.create_library(&name, "movie", &folders)?;
                if network {
                    // 网络共享盘默认不做文件夹监听（与 UNC 网络路径一致），避免网络驱动器事件不可靠或开销过大
                    for f in &folders {
                        let _ = db.writer().execute(
                            "UPDATE library_folder SET is_network = 1, watch_enabled = 0 WHERE library_id = ?1 AND path = ?2",
                            (id, f.as_str()),
                        );
                    }
                }
                self.jobs.request_scan(ScanTarget::Library(id));
                self.refresh_watches();
                json!({ "id": id })
            }
            "libraries.rename" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    name: String,
                }
                let A { id, name } = args(a)?;
                db.rename_library(id, &name)?;
                Value::Null
            }
            "libraries.delete" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    #[serde(default)]
                    purge_metadata: bool,
                }
                let A { id, purge_metadata } = args(a)?;
                let (art_ids, managed) = db.delete_library(id, purge_metadata)?;
                if purge_metadata {
                    for rel in &managed {
                        let _ = std::fs::remove_file(self.data_dir.join(rel));
                    }
                    for aid in &art_ids {
                        cinebox_media::purge_thumbs(&self.thumbs_dir, *aid);
                    }
                }
                self.refresh_watches();
                json!({
                    "purged": purge_metadata,
                    "removedFiles": managed.len(),
                })
            }
            "libraries.scan" => {
                #[derive(Deserialize)]
                struct A {
                    id: Option<i64>,
                }
                let A { id } = args(a)?;
                match id {
                    Some(id) => {
                        if !db.library_enabled(id)? {
                            return Err(Error::Other("媒体库已禁用，启用后才能扫描".into()));
                        }
                        self.jobs.request_scan(ScanTarget::Library(id));
                    }
                    None => self.jobs.request_scan(ScanTarget::All),
                }
                Value::Null
            }
            "libraries.scanPath" => {
                #[derive(Deserialize)]
                struct A {
                    path: String,
                }
                let A { path } = args(a)?;
                let t = ScanTarget::Path(path);
                self.jobs.validate(&t).map_err(Error::Other)?;
                self.jobs.request_scan(t);
                Value::Null
            }
            "libraries.checkDisks" => {
                self.check_library_disks()?;
                Value::Null
            }
            "libraries.setEnabled" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    enabled: bool,
                }
                let A { id, enabled } = args(a)?;
                db.set_library_enabled(id, enabled)?;
                self.refresh_watches();
                Value::Null
            }
            "libraries.setWatch" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    watch: bool,
                }
                let A { id, watch } = args(a)?;
                db.set_library_watch(id, watch)?;
                self.refresh_watches();
                Value::Null
            }
            "jobs.status" => json!(self.jobs.status()),
            "jobs.cancelScan" => {
                self.jobs.cancel_scan();
                Value::Null
            }

            // ── 影片 ──
            "movies.ids" => {
                #[derive(Deserialize, Default)]
                #[serde(default)]
                struct A {
                    filter: Filter,
                    sort: Sort,
                }
                let A { filter, sort } = args(a)?;
                json!(db.movie_ids(&filter, &sort)?)
            }
            "movies.cards" => {
                let IdsArg { ids } = args(a)?;
                json!(db.movie_cards(&ids)?)
            }
            "movies.facets" => {
                #[derive(Deserialize, Default)]
                #[serde(default, rename_all = "camelCase")]
                struct A {
                    library_id: Option<i64>,
                }
                let A { library_id } = args(a)?;
                json!(db.facets(library_id)?)
            }
            "movies.detail" => {
                let IdArg { id } = args(a)?;
                let detail = db.movie_detail(id)?;
                let related = db.related_by_director(id, 12)?;
                json!({ "detail": detail, "sameDirector": related })
            }
            "movies.setPlayed" => {
                #[derive(Deserialize)]
                struct A {
                    ids: Vec<i64>,
                    played: bool,
                }
                let A { ids, played } = args(a)?;
                db.set_played(&ids, played)?;
                Value::Null
            }
            "movies.setFavorite" => {
                #[derive(Deserialize)]
                struct A {
                    ids: Vec<i64>,
                    favorite: bool,
                }
                let A { ids, favorite } = args(a)?;
                db.set_favorite(&ids, favorite)?;
                Value::Null
            }
            "movies.setRating" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    rating: Option<f64>,
                }
                let A { id, rating } = args(a)?;
                db.set_user_rating(id, rating)?;
                Value::Null
            }
            "movies.play" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    file_id: Option<i64>,
                    #[serde(default)]
                    start_ms: Option<i64>,
                    /// 本次播放临时指定播放器：builtin / system / custom；不传则按设置策略
                    #[serde(default)]
                    player: Option<String>,
                }
                let A { id, file_id, start_ms, player } = args(a)?;
                let files = db.playable_files(id, file_id)?;
                if files.is_empty() {
                    return Err(Error::Other("这部影片没有可播放的文件（可能处于离线状态）".into()));
                }
                let settings: PlayerSettings = db.setting("player")?.unwrap_or_default();
                if player.is_none() && settings.kind == "ask" {
                    let mut options = vec![
                        json!({
                            "kind": "builtin",
                            "label": "内置播放器",
                            "description": "VLC 内核，支持高光时刻标记与跳转",
                        }),
                        json!({
                            "kind": "system",
                            "label": "系统默认播放器",
                            "description": "使用系统关联的默认播放器打开",
                        }),
                    ];
                    if let Some(p) = settings.path.as_deref().filter(|p| !p.trim().is_empty()) {
                        let name = Path::new(p)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| p.to_string());
                        options.push(json!({
                            "kind": "custom",
                            "label": format!("指定播放器 · {name}"),
                            "description": "使用设置中配置的播放器程序打开",
                        }));
                    }
                    return Ok(json!({ "mode": "choose", "options": options }));
                }
                let mut effective = settings.clone();
                effective.kind = match player {
                    Some(p) => p,
                    None => settings.kind.clone(),
                };
                if !matches!(effective.kind.as_str(), "builtin" | "system" | "custom") {
                    return Err(Error::Args(format!("未知的播放器类型：{}", effective.kind)));
                }
                if effective.kind == "custom"
                    && effective.path.as_deref().map(|p| p.trim().is_empty()).unwrap_or(true)
                {
                    return Err(Error::Other("尚未配置指定播放器路径，请在设置中填写或改用其他播放器".into()));
                }
                let paths: Vec<String> = files.iter().map(|(_, p)| p.clone()).collect();
                let start_ms = start_ms.unwrap_or(0).max(0);
                if effective.kind == "builtin" {
                    // 内置播放器由桌面外壳的 libvlc 直接渲染到窗口，这里返回打开参数并记录播放
                    let title = db.item_title(id)?;
                    let dims = files.first().and_then(|(fid, _)| db.file_dimensions(*fid).ok().flatten());
                    db.record_play(id, files.first().map(|(fid, _)| *fid), &effective.label())?;
                    return Ok(json!({
                        "mode": "builtin",
                        "id": id,
                        "title": title,
                        "path": paths.first().cloned().unwrap_or_default(),
                        "files": paths,
                        "startMs": start_ms,
                        "vlcPath": settings.vlc_path.clone().unwrap_or_default(),
                        "width": dims.map(|d| d.0),
                        "height": dims.map(|d| d.1),
                    }));
                }
                player::play(&effective, &paths, Some(start_ms)).map_err(|e| Error::Other(format!("无法启动播放器：{e}")))?;
                db.record_play(id, files.first().map(|(fid, _)| *fid), &effective.label())?;
                json!({ "mode": "external", "files": paths })
            }
            // 仅解析内置播放参数，不记录播放、不按播放策略分流；广场迷你播放器使用
            "movies.playback" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    #[serde(default)]
                    file_id: Option<i64>,
                    #[serde(default)]
                    start_ms: Option<i64>,
                }
                let A { id, file_id, start_ms } = args(a)?;
                let files = db.playable_files(id, file_id)?;
                if files.is_empty() {
                    return Err(Error::Other("这部影片没有可播放的文件（可能处于离线状态）".into()));
                }
                let settings: PlayerSettings = db.setting("player")?.unwrap_or_default();
                let title = db.item_title(id)?;
                let paths: Vec<String> = files.iter().map(|(_, p)| p.clone()).collect();
                let dims = files.first().and_then(|(fid, _)| db.file_dimensions(*fid).ok().flatten());
                json!({
                    "id": id,
                    "title": title,
                    "path": paths.first().cloned().unwrap_or_default(),
                    "files": paths,
                    "startMs": start_ms.unwrap_or(0).max(0),
                    "vlcPath": settings.vlc_path.clone().unwrap_or_default(),
                    "width": dims.map(|d| d.0),
                    "height": dims.map(|d| d.1),
                })
            }
            // ── 高光时刻 ──
            "highlights.list" => {
                let IdArg { id } = args(a)?;
                json!(db.list_highlights(id)?)
            }
            // 为高光时刻截取对应时间的视频画面（详情页高光卡片使用）
            "highlights.frames" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    #[serde(default)]
                    times_ms: Option<Vec<i64>>,
                }
                let A { id, times_ms } = args(a)?;
                let mut times = times_ms.unwrap_or(db.list_highlights(id)?);
                times.truncate(24);
                if times.is_empty() {
                    return Ok(json!({ "frames": [] }));
                }
                let configured: Option<String> = db.setting::<Option<String>>("ffprobePath")?.flatten();
                let ffmpeg = crate::probe::locate_ffmpeg(configured.as_deref()).ok_or_else(|| {
                    Error::Other("没有找到 ffmpeg，无法生成高光截图。请安装到 C:\\ffmpeg，或在设置 → 视频信息里指定 ffprobe 的位置（ffmpeg 需在同一目录）".into())
                })?;
                let files = db.playable_files(id, None)?;
                let (_, path) = files.first().cloned().ok_or_else(|| Error::Other("这部影片没有可用的视频文件".into()))?;
                use base64::Engine as _;
                use rayon::prelude::*;
                let frames: Vec<Value> = times
                    .par_iter()
                    .filter_map(|&t| {
                        crate::probe::frame(&ffmpeg, Path::new(&path), t.max(0)).ok().map(|b| {
                            json!({
                                "timeMs": t,
                                "dataUrl": format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)),
                            })
                        })
                    })
                    .collect();
                json!({ "frames": frames })
            }
            // 为详情页右侧的自动预览截取一小段高光视频（H.264/AAC MP4，带缓存）
            "highlights.preview" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    time_ms: i64,
                    #[serde(default)]
                    duration_ms: Option<i64>,
                }
                let A { id, time_ms, duration_ms } = args(a)?;
                let start_ms = time_ms.max(0);
                let duration_ms = duration_ms.unwrap_or(60_000).clamp(3_000, 120_000);
                let configured: Option<String> = db.setting::<Option<String>>("ffprobePath")?.flatten();
                let ffmpeg = crate::probe::locate_ffmpeg(configured.as_deref()).ok_or_else(|| {
                    Error::Other("没有找到 ffmpeg，无法生成高光预览。请安装到 C:\\ffmpeg，或在设置 → 视频信息里指定 ffprobe 的位置（ffmpeg 需在同一目录）".into())
                })?;
                let files = db.playable_files(id, None)?;
                let (_, path) = files
                    .first()
                    .cloned()
                    .ok_or_else(|| Error::Other("这部影片没有可用的视频文件".into()))?;
                let meta = std::fs::metadata(&path)
                    .map_err(|e| Error::Other(format!("视频文件不可访问：{e}")))?;
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                "cbx-preview-v2".hash(&mut h);
                path.hash(&mut h);
                meta.len().hash(&mut h);
                modified.hash(&mut h);
                start_ms.hash(&mut h);
                duration_ms.hash(&mut h);
                let name = format!("{:016x}.mp4", h.finish());
                let dir = self.data_dir.join("cache").join("previews");
                std::fs::create_dir_all(&dir)?;
                let final_path = dir.join(&name);
                // 同一片段同时被请求时串行生成，避免两个 ffmpeg 抢同一个缓存文件
                static LOCKS: std::sync::OnceLock<
                    std::sync::Mutex<std::collections::HashMap<String, Arc<std::sync::Mutex<()>>>>,
                > = std::sync::OnceLock::new();
                let key_lock = {
                    let mut m = LOCKS
                        .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    m.entry(name.clone())
                        .or_insert_with(|| Arc::new(std::sync::Mutex::new(())))
                        .clone()
                };
                let _guard = key_lock.lock().unwrap_or_else(|e| e.into_inner());
                let cached = std::fs::metadata(&final_path).map(|m| m.len() > 256).unwrap_or(false);
                if !cached {
                    let tmp = dir.join(format!("{name}.{}.tmp.mp4", std::process::id()));
                    crate::probe::preview_clip(&ffmpeg, Path::new(&path), start_ms, duration_ms, &tmp)
                        .map_err(Error::Other)?;
                    if let Err(e) = std::fs::rename(&tmp, &final_path) {
                        let _ = std::fs::remove_file(&tmp);
                        return Err(Error::Other(format!("保存高光预览失败：{e}")));
                    }
                    // 预览缓存是临时文件，按“最近使用”淘汰，总大小控制在 400MB、最多 60 个片段
                    if let Ok(rd) = std::fs::read_dir(&dir) {
                        const CACHE_MAX_BYTES: u64 = 400 * 1024 * 1024;
                        const CACHE_MAX_FILES: usize = 60;
                        let mut items: Vec<(std::time::SystemTime, PathBuf, u64)> = rd
                            .flatten()
                            .filter_map(|e| {
                                let p = e.path();
                                let is_mp4 = p.extension().and_then(|x| x.to_str()) == Some("mp4");
                                is_mp4.then(|| {
                                    let md = e.metadata().ok();
                                    let t = md
                                        .as_ref()
                                        .and_then(|m| m.modified().ok())
                                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                                    let len = md.map(|m| m.len()).unwrap_or(0);
                                    (t, p, len)
                                })
                            })
                            .collect();
                        items.sort_by(|a, b| b.0.cmp(&a.0));
                        let mut kept_bytes = 0u64;
                        for (i, (_, p, len)) in items.into_iter().enumerate() {
                            if i < CACHE_MAX_FILES && kept_bytes.saturating_add(len) <= CACHE_MAX_BYTES {
                                kept_bytes = kept_bytes.saturating_add(len);
                            } else {
                                let _ = std::fs::remove_file(p);
                            }
                        }
                    }
                }
                json!({
                    "clip": name,
                    "timeMs": start_ms,
                    "durationMs": duration_ms,
                    "cached": cached,
                })
            }
            "highlights.mark" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    time_ms: i64,
                }
                let A { id, time_ms } = args(a)?;
                let t = time_ms.max(0);
                let (ok, highlights) = db.mark_highlight(id, t)?;
                json!({
                    "ok": ok,
                    "message": if ok { format!("已标记高光时刻 {}", fmt_ms(t)) } else { "当前位置附近已有高光时刻".to_string() },
                    "highlights": highlights,
                    "timeMs": t,
                })
            }
            "highlights.remove" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    time_ms: i64,
                }
                let A { id, time_ms } = args(a)?;
                let t = time_ms.max(0);
                let highlights = db.list_highlights(id)?;
                if highlights.is_empty() {
                    return Ok(json!({ "ok": false, "message": "该影片尚未标记高光时刻", "highlights": [], "timeMs": t }));
                }
                let (removed, highlights) = db.remove_highlight_near(id, t)?;
                let (ok, message) = match removed {
                    Some(r) => (
                        true,
                        format!("已移除高光时刻 {}，剩余 {} 个", fmt_ms(r), highlights.len()),
                    ),
                    None => (false, "当前位置 5 秒内没有高光时刻".to_string()),
                };
                json!({
                    "ok": ok,
                    "message": message,
                    "highlights": highlights,
                    "timeMs": t,
                })
            }
            "movies.revealFolder" => {
                let IdArg { id } = args(a)?;
                let folder = db.item_folder(id)?.ok_or_else(|| Error::Other("找不到影片所在文件夹".into()))?;
                // 优先在资源管理器中选中该影片的在线主文件；没有可用文件时退回打开所在文件夹
                let files = db.file_rename_rows(id)?;
                let target = files
                    .iter()
                    .find(|f| f.status == "online" && Path::new(&f.path).exists())
                    .map(|f| f.path.clone())
                    .unwrap_or(folder);
                player::reveal(&target)?;
                Value::Null
            }
            "files.reveal" => {
                #[derive(Deserialize)]
                struct A {
                    path: String,
                }
                let A { path } = args(a)?;
                player::reveal(&path)?;
                Value::Null
            }
            "files.openExternal" => {
                #[derive(Deserialize)]
                struct A {
                    path: String,
                }
                let A { path } = args(a)?;
                player::open_with_default(&path).map_err(|e| Error::Other(format!("无法启动播放器：{e}")))?;
                Value::Null
            }

            // ── 人物 / 系列 / 首页 / 搜索 ──
            "people.list" => {
                #[derive(Deserialize, Default)]
                #[serde(default)]
                struct A {
                    role: Option<String>,
                    q: Option<String>,
                    favorite: Option<bool>,
                    limit: Option<i64>,
                    offset: Option<i64>,
                }
                let a = if a.is_null() { json!({}) } else { a };
                let A { role, q, favorite, limit, offset } = args(a)?;
                let (items, total) = db.people_filtered(
                    role.as_deref(),
                    q.as_deref(),
                    favorite.unwrap_or(false),
                    limit.unwrap_or(200).clamp(1, 1000),
                    offset.unwrap_or(0),
                )?;
                json!({ "items": items, "total": total })
            }
            "people.setFavorite" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    favorite: bool,
                }
                let A { id, favorite } = args(a)?;
                db.set_person_favorite(id, favorite)?;
                Value::Null
            }
            "people.detail" => {
                let IdArg { id } = args(a)?;
                json!(db.person_detail(id)?)
            }
            "people.addAlias" | "people.removeAlias" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    name: String,
                }
                let A { id, name } = args(a)?;
                if method == "people.addAlias" {
                    db.add_person_alias(id, &name)?;
                } else {
                    db.remove_person_alias(id, &name)?;
                }
                Value::Null
            }
            "people.merge" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    target_id: i64,
                    source_id: i64,
                }
                let A { target_id, source_id } = args(a)?;
                db.merge_people(target_id, source_id)?;
                Value::Null
            }
            "collections.list" => {
                #[derive(Deserialize, Default)]
                #[serde(default)]
                struct A {
                    q: Option<String>,
                    favorite: Option<bool>,
                }
                let a = if a.is_null() { json!({}) } else { a };
                let A { q, favorite } = args(a)?;
                json!(db.collections_filtered(q.as_deref(), favorite.unwrap_or(false))?)
            }
            "collections.setFavorite" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    favorite: bool,
                }
                let A { id, favorite } = args(a)?;
                db.set_collection_favorite(id, favorite)?;
                Value::Null
            }
            "collections.detail" => {
                let IdArg { id } = args(a)?;
                json!(db.collection_detail(id)?)
            }
            "home.sections" => json!({ "spotlight": db.spotlight()?, "sections": db.home()? }),
            "plaza.get" => json!(db.plaza()?),
            "search" => {
                #[derive(Deserialize)]
                struct A {
                    q: String,
                }
                let A { q } = args(a)?;
                json!(db.search(&q, 8)?)
            }

            // ── 类型目录 ──
            "genres.list" => json!(self.genres.snapshot()),
            "genres.refresh" => json!(self.genres.refresh()?),

            // ── 任务中心 ──
            "tasks.list" => {
                #[derive(Deserialize, Default)]
                #[serde(default)]
                struct A {
                    limit: Option<i64>,
                }
                let A { limit } = args(a)?;
                json!(db.list_tasks(limit.unwrap_or(200))?)
            }
            "tasks.cancel" => {
                let IdArg { id } = args(a)?;
                let task = db.get_task(id)?.ok_or_else(|| Error::Other(format!("任务 {id} 不存在")))?;
                if task.status != "running" && task.status != "queued" {
                    return Err(Error::Other("任务已经结束".into()));
                }
                match task.kind.as_str() {
                    "scan" => self.jobs.cancel_scan(),
                    "scrape" | "tool.dedup" | "tool.garbageImages" | "tool.invalidMovies" => self.jobs.cancel_task(),
                    _ => return Err(Error::Other("该任务不支持取消".into())),
                }
                Value::Null
            }
            "tasks.clearFinished" => {
                json!({ "cleared": db.clear_finished_tasks()? })
            }
            // ── 工具页 ──
            // ── BitLocker 自动解锁 ──
            "bitlocker.disks" => self.bitlocker_disks()?,
            "bitlocker.save" => self.bitlocker_save(a)?,
            "bitlocker.delete" => self.bitlocker_delete(a)?,
            "bitlocker.pending" => self.bitlocker_pending()?,
            "bitlocker.dismiss" => self.bitlocker_dismiss(a)?,
            "bitlocker.unlock" => self.bitlocker_unlock(a)?,
            "tools.run" => self.tool_run(a)?,
            "tools.dedupKeys" => self.dedup_scan_keys()?,
            "tools.dedupGroups" => self.dedup_groups(a)?,
            "tools.dedupApply" => self.dedup_apply(a)?,
            "tasks.log" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    kind: String,
                    #[serde(default = "default_task_category")]
                    category: String,
                    title: String,
                    #[serde(default)]
                    message: Option<String>,
                    #[serde(default)]
                    meta: Option<Value>,
                }
                fn default_task_category() -> String {
                    "system".into()
                }
                let A { kind, category, title, message, meta } = args(a)?;
                let t = cinebox_db::NewTask {
                    kind,
                    category,
                    title,
                    phase: String::new(),
                    message: None,
                    total: 0,
                    cancellable: false,
                    meta: meta.unwrap_or_else(|| json!({})),
                    instant: Some((cinebox_db::TASK_SUCCEEDED, message)),
                };
                let id = db.create_task(&t)?;
                self.jobs.emit_tasks();
                json!({ "id": id })
            }

            // ── 设置 ──
            "settings.nsfw.get" => json!(db.setting::<bool>("nsfw")?.unwrap_or(false)),
            "settings.nsfw.set" => {
                #[derive(Deserialize)]
                struct A {
                    enabled: bool,
                }
                let A { enabled } = args(a)?;
                db.set_setting("nsfw", &enabled)?;
                json!({ "enabled": enabled })
            }
            "settings.player.get" => json!(db.setting::<PlayerSettings>("player")?.unwrap_or_default()),
            "settings.player.set" => {
                let s: PlayerSettings = args(a)?;
                db.set_setting("player", &s)?;
                Value::Null
            }
            "settings.ffprobe.get" => {
                let configured: Option<String> = db.setting("ffprobePath")?;
                json!({ "configured": configured, "found": probe::locate(configured.as_deref()).map(|p| p.to_string_lossy().into_owned()) })
            }
            "settings.ffprobe.set" => {
                #[derive(Deserialize)]
                struct A {
                    path: Option<String>,
                }
                let A { path } = args(a)?;
                let path = path.filter(|p| !p.trim().is_empty());
                if let Some(p) = &path {
                    if !Path::new(p.trim()).is_file() {
                        return Err(Error::Args(format!("找不到文件：{p}")));
                    }
                }
                db.set_setting("ffprobePath", &path)?;
                self.jobs.request_probe();
                Value::Null
            }
            "app.info" => json!({
                "version": env!("CARGO_PKG_VERSION"),
                "dataDir": self.data_dir.to_string_lossy(),
                "database": db.path().to_string_lossy(),
            }),
            "settings.backup.create" => {
                let path = self.backup_database()?;
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                json!({ "path": path.to_string_lossy(), "size": size })
            }
            other => {
                if let Some(v) = self.scrape_call(other, a.clone())? {
                    return Ok(v);
                }
                return self.manage(other, a, true);
            }
        };
        Ok(v)
    }
}

fn copy_dir(src: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    let Ok(rd) = std::fs::read_dir(src) else { return Ok(()) };
    for e in rd.flatten() {
        let to = dest.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Collect(Mutex<Vec<String>>);
    impl EventSink for Collect {
        fn emit(&self, event: &str, _payload: Value) {
            self.0.lock().unwrap().push(event.to_string());
        }
    }

    fn wait_idle(app: &App) {
        for _ in 0..600 {
            let st = app.call("jobs.status", Value::Null).unwrap();
            let busy = st.as_array().is_some_and(|a| a.iter().any(|j| j["running"] == true));
            if !busy && !st.as_array().is_some_and(|a| a.is_empty()) {
                // 扫描结束后图片任务可能还在启动，再等一下
                std::thread::sleep(std::time::Duration::from_millis(200));
                let st = app.call("jobs.status", Value::Null).unwrap();
                if !st.as_array().is_some_and(|a| a.iter().any(|j| j["running"] == true)) {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("任务超时：{}", app.call("jobs.status", Value::Null).unwrap());
    }

    /// 端到端：showcase 测试库 → 扫描 → 查询 → 搜索 → 再次扫描（增量）
    #[test]
    fn scan_showcase_end_to_end() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/showcase");
        if !root.is_dir() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path(), Arc::new(Collect::default())).unwrap();
        app.call("libraries.create", json!({ "name": "经典", "folders": [root.to_string_lossy()] })).unwrap();
        wait_idle(&app);

        let ids: Vec<i64> = serde_json::from_value(app.call("movies.ids", json!({ "sort": { "field": "year", "dir": "asc" } })).unwrap()).unwrap();
        assert_eq!(ids.len(), 30);
        let cards = app.call("movies.cards", json!({ "ids": &ids[..3] })).unwrap();
        assert_eq!(cards[0]["title"], "月球旅行记");
        assert!(cards[0]["poster"]["id"].is_i64());

        let metro_id = app.call("search", json!({ "q": "ddh" })).unwrap();
        assert_eq!(metro_id[0]["title"], "大都会", "拼音首字母搜索");
        let id = metro_id[0]["id"].as_i64().unwrap();
        let d = app.call("movies.detail", json!({ "id": id })).unwrap();
        assert_eq!(d["detail"]["files"].as_array().unwrap().len(), 2);
        assert!(d["detail"]["cast"].as_array().unwrap().iter().any(|c| c["name"] == "布丽吉特·赫尔姆"));
        assert!(d["detail"]["artworks"].as_array().unwrap().iter().any(|a| a["type"] == "still"));
        assert!(d["detail"]["card"]["poster"]["blurhash"].is_string(), "图片分析已完成");

        let keaton = app.call("search", json!({ "q": "基顿" })).unwrap();
        assert!(keaton.as_array().unwrap().iter().any(|h| h["entity"] == "person"));
        assert!(keaton.as_array().unwrap().iter().any(|h| h["entity"] == "collection"));

        let filtered: Vec<i64> = serde_json::from_value(
            app.call("movies.ids", json!({ "filter": { "all": [{ "field": "genre", "op": "in", "value": ["horror"] }] } })).unwrap(),
        )
        .unwrap();
        assert!(filtered.len() >= 5 && filtered.len() < 30);

        // 第二次扫描：全部未变化
        app.call("libraries.scan", json!({})).unwrap();
        wait_idle(&app);
        let st = app.call("jobs.status", Value::Null).unwrap();
        let msg = st.as_array().unwrap().iter().find(|j| j["kind"] == "scan").unwrap()["message"].as_str().unwrap().to_string();
        assert!(msg.contains("未变化 30"), "{msg}");

        // 单独扫描一个子文件夹：只处理其中 1 部，其他影片不受影响、不被标记离线
        app.call("libraries.scanPath", json!({ "path": root.join("Metropolis (1927)").to_string_lossy() })).unwrap();
        wait_idle(&app);
        let st = app.call("jobs.status", Value::Null).unwrap();
        let msg = st.as_array().unwrap().iter().find(|j| j["kind"] == "scan").unwrap()["message"].as_str().unwrap().to_string();
        assert!(msg.contains("未变化 1") && msg.contains("离线 0"), "{msg}");
        assert!(app.call("libraries.scanPath", json!({ "path": std::env::temp_dir().to_string_lossy() })).is_err());

        // 标识名默认是主视频文件名
        assert_eq!(d["detail"]["scrapeName"], "Metropolis (1927) - 2160p");

        // 编辑后撤销：标题与锁定字段都还原
        app.call("movies.update", json!({ "id": id, "patch": { "title": "改过的标题", "tags": ["测试"] } })).unwrap();
        assert_eq!(app.call("movies.detail", json!({ "id": id })).unwrap()["detail"]["card"]["title"], "改过的标题");
        assert_eq!(app.call("undo.last", Value::Null).unwrap()["label"], "编辑《改过的标题》");
        let after = app.call("movies.detail", json!({ "id": id })).unwrap();
        assert_eq!(after["detail"]["card"]["title"], "大都会");
        assert_eq!(after["detail"]["tags"].as_array().unwrap().len(), 0);
        assert!(!after["detail"]["lockedFields"].as_array().unwrap().iter().any(|f| f == "title"));

        // 禁用媒体库后影片与人物都不再显示
        app.call("libraries.setEnabled", json!({ "id": 1, "enabled": false })).unwrap();
        assert_eq!(app.call("movies.ids", json!({})).unwrap().as_array().unwrap().len(), 0);
        assert_eq!(app.call("people.list", json!({})).unwrap()["total"], 0);
        assert!(app.call("libraries.scan", json!({ "id": 1 })).is_err());
        app.call("libraries.setEnabled", json!({ "id": 1, "enabled": true })).unwrap();

        let img = app.image_path(cards[0]["poster"]["id"].as_i64().unwrap(), Some(400)).unwrap().unwrap();
        assert!(img.to_string_lossy().ends_with("_w400.webp"));
    }

    /// 文件夹监听：库里新增一部影片的文件夹，几秒后自动出现
    #[test]
    fn watcher_picks_up_new_movie() {
        let lib = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("First (2001)")).unwrap();
        std::fs::write(lib.path().join("First (2001)").join("First (2001).mkv"), b"").unwrap();
        let data = tempfile::tempdir().unwrap();
        let app = App::open(data.path(), Arc::new(Collect::default())).unwrap();
        app.call("libraries.create", json!({ "name": "w", "folders": [lib.path().to_string_lossy()] })).unwrap();
        wait_idle(&app);
        assert_eq!(app.call("movies.ids", json!({})).unwrap().as_array().unwrap().len(), 1);

        let second = lib.path().join("Second (2002)");
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(second.join("Second (2002).mkv"), b"").unwrap();
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            if app.call("movies.ids", json!({})).unwrap().as_array().unwrap().len() == 2 {
                return;
            }
        }
        panic!("监听没有触发扫描");
    }

    /// 真实网络：刮削 + 截图。cargo test -p cinebox-core -- --ignored live_
    #[test]
    #[ignore]
    fn live_scrape_and_screenshots() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata");
        let (showcase, real) = (root.join("showcase"), root.join("real"));
        if !showcase.is_dir() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path(), Arc::new(Collect::default())).unwrap();
        app.call("libraries.create", json!({ "name": "s", "folders": [showcase.to_string_lossy()] })).unwrap();
        wait_idle(&app);
        let imdb = app.call("scrapers.list", Value::Null).unwrap()[0]["id"].as_i64().unwrap();
        assert!(app.call("scrapers.test", json!({ "id": imdb })).unwrap()["ok"].as_bool().unwrap());

        let metro = app.call("search", json!({ "q": "大都会" })).unwrap()[0]["id"].as_i64().unwrap();
        let r = app.call("scrape.search", json!({ "itemId": metro, "scraperIds": [imdb] })).unwrap();
        // NFO 里有 IMDb 编号，直接定位
        assert_eq!(r["results"][0]["suggested"], "tt0017136");
        let applied = app.call("scrape.apply", json!({ "itemId": metro, "picks": [{ "scraperId": imdb, "id": "tt0017136" }] })).unwrap();
        assert!(applied["images"].as_u64().unwrap() >= 1);
        let d = app.call("movies.detail", json!({ "id": metro })).unwrap();
        assert_eq!(d["detail"]["scrapeState"], "success");
        assert!(d["detail"]["ratings"].as_array().unwrap().iter().any(|r| r["source"] == "imdb"));
        assert!(d["detail"]["artworks"].as_array().unwrap().iter().any(|a| a["source"] == "IMDb"));
        assert!(d["detail"]["crew"].as_array().unwrap().iter().any(|c| c["role"] == "director"));

        // 批量：再刮两部，按状态筛选
        let ids: Vec<i64> = serde_json::from_value(app.call("movies.ids", json!({})).unwrap()).unwrap();
        app.call("scrape.batch", json!({ "ids": &ids[..2], "scraperIds": [imdb] })).unwrap();
        wait_idle(&app);
        let ok: Vec<i64> = serde_json::from_value(
            app.call("movies.ids", json!({ "filter": { "all": [{ "field": "scrapeState", "op": "in", "value": ["success"] }] } })).unwrap(),
        )
        .unwrap();
        assert!(ok.len() >= 2, "{ok:?}");

        if real.is_dir() {
            app.call("libraries.create", json!({ "name": "r", "folders": [real.to_string_lossy()] })).unwrap();
            wait_idle(&app);
            let rid = app.call("search", json!({ "q": "样片" })).unwrap()[0]["id"].as_i64().unwrap();
            let shots = app.call("media.screenshots", json!({ "itemId": rid, "count": 4 })).unwrap();
            assert_eq!(shots["frames"].as_array().unwrap().len(), 4);
            let data = shots["frames"][0]["dataUrl"].as_str().unwrap().to_string();
            app.call("artworks.addBytes", json!({ "owner": { "kind": "item", "id": rid }, "type": "poster", "data": data, "primary": true })).unwrap();
            let d = app.call("movies.detail", json!({ "id": rid })).unwrap();
            assert!(d["detail"]["card"]["poster"]["id"].is_i64());
        }
    }

    /// 彻底删除：视频文件与数据库记录一起消失，无法通过查询找回
    #[test]
    fn permanent_delete_removes_video_and_metadata() {
        let lib = tempfile::tempdir().unwrap();
        let dir = lib.path().join("A (2001)");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("A (2001).mkv");
        std::fs::write(&file, b"video").unwrap();
        let data = tempfile::tempdir().unwrap();
        let app = App::open(data.path(), Arc::new(Collect::default())).unwrap();
        app.call("libraries.create", json!({ "name": "a", "folders": [lib.path().to_string_lossy()] })).unwrap();
        wait_idle(&app);
        let id = app.call("movies.ids", json!({})).unwrap()[0].as_i64().unwrap();
        assert!(file.is_file());
        let r = app.call("movies.deletePermanently", json!({ "id": id })).unwrap();
        assert_eq!(r["filesDeleted"], 1);
        assert!(!file.exists(), "视频文件应被删除");
        assert!(app.call("movies.ids", json!({})).unwrap().as_array().unwrap().is_empty());
        assert!(app.call("movies.detail", json!({ "id": id })).is_err(), "电影记录应被彻底删除");
    }

    /// 托管图片（用户添加、刮削下载）必须能被图片任务正确分析，不能被标成损坏
    #[test]
    fn managed_artwork_is_analyzed() {
        let lib = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("A (2001)")).unwrap();
        std::fs::write(lib.path().join("A (2001)").join("A (2001).mkv"), b"").unwrap();
        let img = lib.path().join("p.png");
        image_png(&img);
        let data = tempfile::tempdir().unwrap();
        let app = App::open(data.path(), Arc::new(Collect::default())).unwrap();
        app.call("libraries.create", json!({ "name": "a", "folders": [lib.path().to_string_lossy()] })).unwrap();
        wait_idle(&app);
        let id = app.call("movies.ids", json!({})).unwrap()[0].as_i64().unwrap();
        app.call("artworks.add", json!({ "owner": { "kind": "item", "id": id }, "type": "poster", "path": img.to_string_lossy() })).unwrap();
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let d = app.call("movies.detail", json!({ "id": id })).unwrap();
            let a = &d["detail"]["artworks"][0];
            assert_eq!(a["broken"], false, "托管图片被误判为损坏");
            if a["blurhash"].is_string() {
                assert!(d["detail"]["card"]["poster"]["id"].is_i64());
                return;
            }
        }
        panic!("图片没有被分析");
    }

    fn image_png(p: &Path) {
        // 2×3 的最小 PNG，由 cinebox-media 的依赖生成
        cinebox_media::write_test_png(p, 60, 90);
    }

    /// 真实网络：CINEBOX_TMDB_KEY=… cargo test -p cinebox-core -- --ignored live_tmdb
    #[test]
    #[ignore]
    fn live_tmdb_with_secret() {
        let Ok(key) = std::env::var("CINEBOX_TMDB_KEY") else { return };
        let showcase = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/showcase");
        if !showcase.is_dir() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path(), Arc::new(Collect::default())).unwrap();
        app.call("libraries.create", json!({ "name": "s", "folders": [showcase.to_string_lossy()] })).unwrap();
        wait_idle(&app);
        let id = app.call("scrapers.list", Value::Null).unwrap().as_array().unwrap().iter().find(|r| r["kind"] == "tmdb").unwrap()["id"].as_i64().unwrap();
        app.call("scrapers.update", json!({ "id": id, "secrets": { "apiKey": key } })).unwrap();
        let row = app.call("scrapers.list", Value::Null).unwrap().as_array().unwrap().iter().find(|r| r["id"] == id).cloned().unwrap();
        assert_eq!(row["secretsSet"]["apiKey"], true);
        assert!(row["settings"].get("apiKey").is_none(), "密钥不能写进数据库");
        assert!(app.call("scrapers.test", json!({ "id": id })).unwrap()["ok"].as_bool().unwrap());

        let metro = app.call("search", json!({ "q": "大都会" })).unwrap()[0]["id"].as_i64().unwrap();
        let r = app.call("scrape.search", json!({ "itemId": metro, "scraperIds": [id] })).unwrap();
        assert_eq!(r["results"][0]["suggested"], "19", "通过 NFO 里的 IMDb 编号换成 TMDB 编号");
        app.call("scrape.apply", json!({ "itemId": metro, "picks": [{ "scraperId": id, "id": "19" }] })).unwrap();
        let d = app.call("movies.detail", json!({ "id": metro })).unwrap();
        assert!(d["detail"]["tagline"].as_str().unwrap().chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
        assert!(d["detail"]["ratings"].as_array().unwrap().iter().any(|r| r["source"] == "tmdb"));
        // 不清除密钥：凭据名只按刮削器 id 区分，清除会连带清掉正式数据目录里同 id 的 TMDB 密钥
    }
}
