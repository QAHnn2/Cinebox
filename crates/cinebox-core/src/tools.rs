//! 工具页：电影去重弹窗接口、去重移除任务、清除垃圾图片、清除无效电影。
//! 实际执行的任务通过 `Jobs::start_task` 接入任务中心（进度、取消、历史记录）。

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::OnceLock;

use cinebox_db::{Db, DedupCandidate};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::jobs::TaskCtx;
use crate::{args, App, Error, Result};

pub const TOOL_DEDUP: &str = "tool.dedup";
pub const TOOL_GARBAGE_IMAGES: &str = "tool.garbageImages";
pub const TOOL_INVALID_MOVIES: &str = "tool.invalidMovies";

/// 去重窗口一次扫描的结果缓存：按批次取出某组详情，避免每次翻页重新读盘计算指纹。
struct DedupCache {
    scan_id: u64,
    fingerprint: HashMap<String, Vec<DedupCandidate>>,
    file_name: HashMap<String, Vec<DedupCandidate>>,
}

static DEDUP_CACHE: OnceLock<Mutex<Option<DedupCache>>> = OnceLock::new();
static DEDUP_SCAN_SEQ: AtomicU64 = AtomicU64::new(1);

fn dedup_cache() -> &'static Mutex<Option<DedupCache>> {
    DEDUP_CACHE.get_or_init(|| Mutex::new(None))
}

#[derive(Deserialize)]
struct RunToolArg {
    tool: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DedupGroupsArg {
    scan_id: u64,
    kind: String,
    keys: Vec<String>,
}

#[derive(Deserialize)]
struct DedupApplyArg {
    ids: Vec<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DedupMovie {
    id: i64,
    title: String,
    year: Option<i64>,
    poster_id: Option<i64>,
    rating: Option<f64>,
    total_size: i64,
    file_size: i64,
    file_path: Option<String>,
    file_name: String,
    duration_ms: Option<i64>,
    online_files: i64,
    has_poster: bool,
    has_backdrop: bool,
    has_metadata: bool,
    /// 系统默认建议移除（每组保留排在第一的最佳项）
    default_remove: bool,
}

#[derive(Serialize)]
struct DedupGroup {
    key: String,
    movies: Vec<DedupMovie>,
}

impl App {
    /// tools.run：启动清除垃圾图片 / 清除无效电影任务；电影去重改为窗口交互（tools.dedupKeys / dedupApply）。
    pub(crate) fn tool_run(&self, a: Value) -> Result<Value> {
        let RunToolArg { tool } = args(a)?;
        let me = self.self_arc().ok_or_else(|| Error::Other("应用正在退出".into()))?;
        let started = match tool.as_str() {
            "garbageImages" => {
                let db = self.db.clone();
                let data_dir = self.data_dir.clone();
                let thumbs_dir = self.thumbs_dir.clone();
                me.jobs.start_task(
                    TOOL_GARBAGE_IMAGES,
                    "tools",
                    "清除垃圾图片",
                    "准备中",
                    0,
                    true,
                    json!({ "tool": "garbageImages" }),
                    move |ctx| run_garbage_images(&db, &data_dir, &thumbs_dir, ctx),
                )
            }
            "invalidMovies" => {
                let db = self.db.clone();
                let data_dir = self.data_dir.clone();
                let thumbs_dir = self.thumbs_dir.clone();
                me.jobs.start_task(
                    TOOL_INVALID_MOVIES,
                    "tools",
                    "清除无效电影",
                    "准备中",
                    0,
                    true,
                    json!({ "tool": "invalidMovies" }),
                    move |ctx| run_invalid_movies(&db, &data_dir, &thumbs_dir, ctx),
                )
            }
            "dedup" => return Err(Error::Args("电影去重需要在去重窗口中选择保留/移除后再执行".into())),
            other => return Err(Error::Args(format!("未知工具：{other}"))),
        };
        if !started {
            return Err(Error::Other("该工具正在运行，请等待当前任务完成".into()));
        }
        Ok(json!({ "started": true }))
    }

    /// tools.dedupKeys：扫描重复组（只算分组键，不返回影片明细），供去重窗口分批加载。
    pub(crate) fn dedup_scan_keys(&self) -> Result<Value> {
        let cands = self.db.dedup_candidates()?;
        let scan_id = DEDUP_SCAN_SEQ.fetch_add(1, AtomicOrdering::Relaxed);

        // 1) 视频指纹：已有 quick_hash 直接用；否则先按 大小/时长/分辨率 粗分组，只对可能重复的读头中尾采样
        let mut fp_groups: HashMap<String, Vec<DedupCandidate>> = HashMap::new();
        let mut by_known: HashMap<String, Vec<DedupCandidate>> = HashMap::new();
        let mut by_meta: HashMap<String, Vec<DedupCandidate>> = HashMap::new();
        for c in &cands {
            let h = c.quick_hash.trim();
            if !h.is_empty() {
                by_known.entry(h.to_string()).or_default().push(c.clone());
            } else if let Some(sig) = metadata_signature(c) {
                by_meta.entry(sig).or_default().push(c.clone());
            }
        }
        for (key, group) in by_known {
            if group.len() >= 2 {
                fp_groups.insert(key, group);
            }
        }
        let mut hashed: HashMap<String, Vec<DedupCandidate>> = HashMap::new();
        for (_, group) in by_meta {
            if group.len() < 2 {
                continue;
            }
            for c in group {
                if let Some(path) = c.file_path.as_deref() {
                    if let Some(hash) = video_fingerprint(path) {
                        hashed.entry(hash).or_default().push(c);
                    }
                }
            }
        }
        for (key, group) in hashed {
            if group.len() >= 2 {
                fp_groups.insert(key, group);
            }
        }

        // 2) 文件名相同：排除已在指纹重复组里的影片，避免同一批影片在两个区域重复出现
        let fp_ids: HashSet<i64> = fp_groups.values().flatten().map(|c| c.id).collect();
        let mut name_groups: HashMap<String, Vec<DedupCandidate>> = HashMap::new();
        for c in &cands {
            if fp_ids.contains(&c.id) {
                continue;
            }
            let Some(path) = c.file_path.as_deref() else { continue };
            let Some(stem) = Path::new(path).file_stem().and_then(|s| s.to_str()) else { continue };
            let key = normalize_file_stem(stem);
            if key.is_empty() {
                continue;
            }
            name_groups.entry(key).or_default().push(c.clone());
        }
        name_groups.retain(|_, g| g.len() >= 2);

        let mut fingerprint_keys: Vec<String> = fp_groups.keys().cloned().collect();
        fingerprint_keys.sort();
        let mut file_name_keys: Vec<String> = name_groups.keys().cloned().collect();
        file_name_keys.sort();

        *dedup_cache().lock() = Some(DedupCache { scan_id, fingerprint: fp_groups, file_name: name_groups });

        Ok(json!({
            "scanId": scan_id,
            "fingerprintKeys": fingerprint_keys,
            "fileNameKeys": file_name_keys,
            "movieCount": cands.len(),
        }))
    }

    /// tools.dedupGroups：按批次取指定重复组的影片明细（每组保留项排最前，其余默认标记移除）。
    pub(crate) fn dedup_groups(&self, a: Value) -> Result<Value> {
        let DedupGroupsArg { scan_id, kind, keys } = args(a)?;
        let cache = dedup_cache().lock();
        let Some(cache) = cache.as_ref() else {
            return Err(Error::Other("去重结果已失效，请关闭窗口后重新打开".into()));
        };
        if cache.scan_id != scan_id {
            return Err(Error::Other("去重结果已更新，请重新打开去重窗口".into()));
        }
        let source = match kind.as_str() {
            "fingerprint" => &cache.fingerprint,
            "fileName" => &cache.file_name,
            other => return Err(Error::Args(format!("未知重复类型：{other}"))),
        };
        let mut out: Vec<DedupGroup> = Vec::new();
        for key in keys.iter().take(100) {
            let Some(list) = source.get(key) else { continue };
            let mut refs: Vec<&DedupCandidate> = list.iter().collect();
            sort_keeper_first(&mut refs);
            let movies = refs
                .iter()
                .enumerate()
                .map(|(i, c)| to_dedup_movie(c, i > 0))
                .collect();
            out.push(DedupGroup { key: key.clone(), movies });
        }
        Ok(json!(out))
    }

    /// tools.dedupApply：按用户在去重窗口中的选择移除影片，并记入任务中心。
    pub(crate) fn dedup_apply(&self, a: Value) -> Result<Value> {
        let DedupApplyArg { ids } = args(a)?;
        let mut seen = HashSet::new();
        let ids: Vec<i64> = ids.into_iter().filter(|id| seen.insert(*id)).collect();
        if ids.is_empty() {
            return Err(Error::Args("没有选择要移除的影片".into()));
        }
        let me = self.self_arc().ok_or_else(|| Error::Other("应用正在退出".into()))?;
        let db = self.db.clone();
        let total = ids.len() as u64;
        let started = me.jobs.start_task(
            TOOL_DEDUP,
            "tools",
            &format!("电影去重（移除 {} 部）", ids.len()),
            "准备中",
            total,
            true,
            json!({ "tool": "dedup", "count": ids.len() }),
            move |ctx| run_dedup_apply(&db, &ids, ctx),
        );
        if !started {
            return Err(Error::Other("电影去重任务正在运行，请等待当前任务完成".into()));
        }
        Ok(json!({ "started": true, "count": total }))
    }
}

// ───────────────────────── 电影去重 ─────────────────────────

fn better_candidate(a: &DedupCandidate, b: &DedupCandidate) -> bool {
    if a.online_files != b.online_files {
        return a.online_files > b.online_files;
    }
    if a.has_poster != b.has_poster {
        return a.has_poster;
    }
    if a.has_backdrop != b.has_backdrop {
        return a.has_backdrop;
    }
    if a.has_metadata != b.has_metadata {
        return a.has_metadata;
    }
    let ar = a.rating.unwrap_or(-1.0);
    let br = b.rating.unwrap_or(-1.0);
    if ar != br {
        return ar > br;
    }
    if a.total_size != b.total_size {
        return a.total_size > b.total_size;
    }
    // 其他条件相同时保留先入库的那一部
    a.id < b.id
}

fn sort_keeper_first(group: &mut Vec<&DedupCandidate>) {
    group.sort_by(|a, b| {
        if better_candidate(a, b) {
            Ordering::Less
        } else if better_candidate(b, a) {
            Ordering::Greater
        } else {
            a.id.cmp(&b.id)
        }
    });
}

fn normalize_file_stem(stem: &str) -> String {
    stem.trim().to_lowercase()
}

/// 视频内容指纹（参考原版实现）：文件大小 + 头 / 中 / 尾各 64 KB 采样（小文件直接全部内容），
/// 不带修改时间，这样复制出来的副本也能识别为同一视频。
fn video_fingerprint(path: &str) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    const CHUNK: u64 = 64 * 1024;
    let mut h = blake3::Hasher::new();
    h.update(&len.to_le_bytes());
    if len <= CHUNK * 3 {
        let mut all = vec![0u8; len as usize];
        f.read_exact(&mut all).ok()?;
        h.update(&all);
    } else {
        let mut buf = vec![0u8; CHUNK as usize];
        // 头
        f.read_exact(&mut buf).ok()?;
        h.update(&buf);
        // 中
        f.seek(SeekFrom::Start(len / 2 - CHUNK / 2)).ok()?;
        f.read_exact(&mut buf).ok()?;
        h.update(&buf);
        // 尾
        f.seek(SeekFrom::Start(len - CHUNK)).ok()?;
        f.read_exact(&mut buf).ok()?;
        h.update(&buf);
    }
    Some(h.finalize().to_hex().to_string())
}

/// 先按文件大小粗分组，只对大小相同的影片读内容采样确认，避免全库读盘。
fn metadata_signature(c: &DedupCandidate) -> Option<String> {
    if c.file_path.is_none() || c.file_size <= 0 {
        return None;
    }
    Some(c.file_size.to_string())
}

fn to_dedup_movie(c: &DedupCandidate, default_remove: bool) -> DedupMovie {
    let file_name = c
        .file_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "—".into());
    DedupMovie {
        id: c.id,
        title: c.title.clone(),
        year: c.year,
        poster_id: c.poster_id,
        rating: c.rating,
        total_size: c.total_size,
        file_size: c.file_size,
        file_path: c.file_path.clone(),
        file_name,
        duration_ms: c.duration_ms,
        online_files: c.online_files,
        has_poster: c.has_poster,
        has_backdrop: c.has_backdrop,
        has_metadata: c.has_metadata,
        default_remove,
    }
}

fn run_dedup_apply(db: &Db, ids: &[i64], ctx: &TaskCtx<'_>) -> std::result::Result<String, String> {
    ctx.stage(format!("正在移除 {} 部重复影片…", ids.len()), None);
    if ctx.cancelled() {
        return Ok("已取消：未修改任何影片".into());
    }
    let changed = db.set_items_removed(ids, true).map_err(|e| e.to_string())?;
    ctx.progress(ids.len() as u64, None);
    Ok(format!("去重完成：已移除 {} 部重复影片（原始视频文件未改动）", changed.len()))
}


// ───────────────────────── 文件清理公共逻辑 ─────────────────────────

fn is_image(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "avif")
    )
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>, image_only: bool) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_files(&p, out, image_only);
        } else if p.is_file() && (!image_only || is_image(&p)) {
            out.push(p);
        }
    }
}

fn remove_empty_dirs(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            remove_empty_dirs(&p);
            let _ = std::fs::remove_dir(&p);
        }
    }
}

fn normalize_rel(rel: &str) -> String {
    rel.replace('\\', "/").trim_start_matches("./").trim_start_matches('/').to_lowercase()
}

pub(crate) fn cleanup_managed_files(
    data_dir: &Path,
    thumbs_dir: &Path,
    art_ids: &[i64],
    managed_paths: &[String],
) -> (usize, usize) {
    let mut images = 0usize;
    let mut thumbs = 0usize;
    for rel in managed_paths {
        let norm = normalize_rel(rel);
        // 只清理数据目录下的托管图片，避免异常路径误删其他文件
        if !norm.starts_with("artwork/") || norm.contains("..") {
            continue;
        }
        if std::fs::remove_file(data_dir.join(rel)).is_ok() {
            images += 1;
        }
    }
    for aid in art_ids {
        for w in cinebox_media::THUMB_WIDTHS {
            let p = cinebox_media::thumb_path(thumbs_dir, *aid, *w);
            if std::fs::remove_file(p).is_ok() {
                thumbs += 1;
            }
        }
    }
    (images, thumbs)
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / 1024.0 / 1024.0)
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

// ───────────────────────── 清除垃圾图片 ─────────────────────────

fn run_garbage_images(
    db: &Db,
    data_dir: &Path,
    thumbs_dir: &Path,
    ctx: &TaskCtx<'_>,
) -> std::result::Result<String, String> {
    ctx.stage("正在收集数据库中引用的图片路径…".into(), None);
    let refs = db.artwork_refs().map_err(|e| e.to_string())?;
    let referenced: HashSet<String> = refs.managed.iter().map(|(_, p)| normalize_rel(p)).collect();
    let all_ids: HashSet<i64> = refs.all_ids.into_iter().collect();
    // 托管原图已丢失的 artwork，缩略图也一并清理（与参考项目"主文件不存在则删缩略图"一致）
    let missing_originals: HashSet<i64> = refs
        .managed
        .iter()
        .filter(|(_, p)| !data_dir.join(p).exists())
        .map(|(id, _)| *id)
        .collect();

    let artwork_dir = data_dir.join("artwork");
    let mut images = Vec::new();
    collect_files(&artwork_dir, &mut images, true);
    let mut thumbs = Vec::new();
    collect_files(thumbs_dir, &mut thumbs, false);

    let total = (images.len() + thumbs.len()) as u64;
    ctx.total(total);
    ctx.progress(0, Some(format!("已收集 {} 条托管图片引用，开始扫描…", referenced.len())));

    let mut processed = 0u64;
    let mut deleted = 0u64;
    let mut deleted_images = 0u64;
    let mut deleted_thumbs = 0u64;
    let mut freed = 0u64;

    for file in images {
        if ctx.cancelled() {
            remove_empty_dirs(&artwork_dir);
            return Ok(format!(
                "已取消：已扫描并清理 {} 个垃圾文件，回收 {}",
                deleted,
                format_size(freed)
            ));
        }
        processed += 1;
        let rel_path = file.strip_prefix(data_dir).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let rel = normalize_rel(&rel_path);
        if !referenced.contains(&rel) {
            let len = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&file).is_ok() {
                deleted += 1;
                deleted_images += 1;
                freed += len;
            }
        }
        if processed % 20 == 0 || processed == total {
            ctx.progress(processed, Some(format!("扫描托管图片 {processed}/{total}")));
        }
    }

    for file in thumbs {
        if ctx.cancelled() {
            remove_empty_dirs(thumbs_dir);
            return Ok(format!(
                "已取消：已扫描并清理 {} 个垃圾文件，回收 {}",
                deleted,
                format_size(freed)
            ));
        }
        processed += 1;
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let aid = name.split("_w").next().and_then(|s| s.parse::<i64>().ok());
        let garbage = match aid {
            Some(id) => !all_ids.contains(&id) || missing_originals.contains(&id),
            None => false,
        };
        if garbage {
            let len = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&file).is_ok() {
                deleted += 1;
                deleted_thumbs += 1;
                freed += len;
            }
        }
        if processed % 20 == 0 || processed == total {
            ctx.progress(processed, Some(format!("扫描缩略图缓存 {processed}/{total}")));
        }
    }

    remove_empty_dirs(&artwork_dir);
    remove_empty_dirs(thumbs_dir);
    ctx.progress(total, None);

    if deleted == 0 {
        return Ok(format!("清理完成：扫描 {total} 个文件，没有发现垃圾图片"));
    }
    Ok(format!(
        "清理完成：扫描 {total} 个文件，删除 {deleted} 个垃圾文件（原图 {deleted_images} / 缩略图 {deleted_thumbs}），回收 {}",
        format_size(freed)
    ))
}

// ───────────────────────── 清除无效电影 ─────────────────────────

fn run_invalid_movies(
    db: &Db,
    data_dir: &Path,
    thumbs_dir: &Path,
    ctx: &TaskCtx<'_>,
) -> std::result::Result<String, String> {
    ctx.stage("正在扫描数据库中视频路径指向回收站的电影…".into(), None);
    let ids = db.recycle_bin_movie_ids().map_err(|e| e.to_string())?;
    if ids.is_empty() {
        return Ok("未发现指向回收站的电影记录".into());
    }
    ctx.total(ids.len() as u64);
    ctx.progress(0, Some(format!("找到 {} 部指向回收站的电影，开始清理…", ids.len())));

    let mut done = 0u64;
    let mut deleted_movies = 0usize;
    let mut deleted_images = 0usize;
    let mut deleted_thumbs = 0usize;

    for chunk in ids.chunks(25) {
        if ctx.cancelled() {
            return Ok(format!(
                "已取消：已删除 {deleted_movies} 部无效电影记录（清理图片 {deleted_images} 张 / 缩略图 {deleted_thumbs} 个）"
            ));
        }
        let r = db.hard_delete_items(chunk).map_err(|e| e.to_string())?;
        let (imgs, th) = cleanup_managed_files(data_dir, thumbs_dir, &r.art_ids, &r.managed_paths);
        deleted_movies += r.deleted;
        deleted_images += imgs;
        deleted_thumbs += th;
        done += chunk.len() as u64;
        ctx.progress(
            done.min(ids.len() as u64),
            Some(format!("已清理 {done}/{} 部无效电影", ids.len())),
        );
    }

    ctx.progress(ids.len() as u64, None);
    Ok(format!(
        "清理完成：删除 {deleted_movies} 部指向回收站的无效电影记录，清理关联图片 {deleted_images} 张、缩略图 {deleted_thumbs} 个（原始视频文件未改动）"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rel_slashes_and_case() {
        assert_eq!(normalize_rel("Artwork\\AB\\X.JPG"), "artwork/ab/x.jpg");
        assert_eq!(normalize_rel("./artwork/a.webp"), "artwork/a.webp");
    }

    #[test]
    fn keeper_prefers_complete_entry() {
        let mk = |id, poster, meta, size| DedupCandidate {
            id,
            title: "t".into(),
            year: Some(2020),
            has_poster: poster,
            has_backdrop: false,
            has_metadata: meta,
            rating: None,
            total_size: size,
            online_files: 1,
            quick_hash: String::new(),
            file_path: None,
            file_size: 0,
            duration_ms: None,
            width: None,
            height: None,
            poster_id: None,
        };
        assert!(better_candidate(&mk(1, true, false, 10), &mk(2, false, true, 100)));
        assert!(better_candidate(&mk(1, true, true, 10), &mk(2, true, false, 100)));
        assert!(better_candidate(&mk(1, true, true, 100), &mk(2, true, true, 10)));
        assert!(better_candidate(&mk(1, true, true, 100), &mk(2, true, true, 100)));
    }
}