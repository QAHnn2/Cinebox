//! 整理类 RPC：编辑、图片、批量操作、片单、标签、智能合集、人物，以及撤销。
//!
//! 可撤销的操作在执行前读取当前状态，生成"反向操作"列表写入 undo_log；
//! `undo` 取出最近一条并按顺序执行（执行反向操作时不再记录撤销）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use cinebox_db::{
    FileRenameRow, MovieDeleteTarget, MovieMetaSnapshot, MoviePatch, NewTask, Owner, PersonPatch,
    TASK_FAILED, TASK_SUCCEEDED,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{args, App, Error, Result};

#[derive(Deserialize)]
struct IdArg {
    id: i64,
}

fn op(method: &str, args: Value) -> Value {
    json!({ "method": method, "args": args })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RenamePlanItem {
    file_id: i64,
    from: String,
    to: String,
    skipped: bool,
    reason: Option<String>,
}

/// 清理目标文件名中 Windows 不允许的字符，并规避设备保留名
fn sanitize_file_base(input: &str) -> String {
    let replaced: String = input
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut s = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    s = s.trim_matches([' ', '.']).to_string();
    if s.chars().count() > 150 {
        s = s.chars().take(150).collect::<String>();
        s = s.trim_matches([' ', '.']).to_string();
    }
    let upper = s.to_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        format!("_{s}")
    } else {
        s
    }
}

/// 根据目标主名生成每个视频文件的重命名计划。
/// - 保留原扩展名和所在目录；
/// - 多文件影片按版本 / 分段追加区分后缀（如 ` - 导演剪辑版 CD1`），仍然冲突时再加 ` (2)`；
/// - 硬盘上已存在同名文件，或和本次要改名的其他源文件重名时，自动追加序号避免覆盖。
fn build_rename_plan(rows: &[FileRenameRow], base_input: &str) -> Result<Vec<RenamePlanItem>> {
    let base = sanitize_file_base(base_input);
    if base.is_empty() {
        return Err(Error::Other("目标文件名不能为空，或只包含非法字符".into()));
    }
    let active_ids: HashSet<i64> = rows
        .iter()
        .filter(|f| f.status == "online" && Path::new(&f.path).exists())
        .map(|f| f.id)
        .collect();
    let active_rows: Vec<&FileRenameRow> = rows.iter().filter(|f| active_ids.contains(&f.id)).collect();
    let total_active = active_rows.len();
    let sources: HashSet<String> = active_rows.iter().map(|f| f.path.to_lowercase()).collect();
    let mut used_targets: HashSet<String> = HashSet::new();
    let mut items = Vec::with_capacity(rows.len());

    for f in rows {
        if !active_ids.contains(&f.id) {
            let reason = if f.status != "online" {
                "文件处于离线状态，跳过"
            } else {
                "文件不存在或所在磁盘不可访问，跳过"
            };
            items.push(RenamePlanItem {
                file_id: f.id,
                from: f.path.clone(),
                to: f.path.clone(),
                skipped: true,
                reason: Some(reason.into()),
            });
            continue;
        }
        let active_idx = active_rows.iter().position(|x| x.id == f.id).unwrap_or(0);
        let from_path = Path::new(&f.path);
        let ext = from_path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let mut suffix = String::new();
        if total_active > 1 {
            let mut tags: Vec<String> = Vec::new();
            if let Some(v) = f.version_label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                tags.push(v.to_string());
            }
            if let Some(p) = f.part_number {
                tags.push(format!("CD{p}"));
            }
            if !tags.is_empty() {
                suffix = format!(" - {}", tags.join(" "));
            } else if active_idx > 0 {
                suffix = format!(" ({})", active_idx + 1);
            }
        }
        let parent: PathBuf = from_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let self_lower = f.path.to_lowercase();
        let mut n = 1usize;
        loop {
            let extra = if n == 1 {
                suffix.clone()
            } else if suffix.is_empty() {
                format!(" ({n})")
            } else {
                format!("{suffix} ({n})")
            };
            let target = parent.join(format!("{base}{extra}{ext}"));
            let target_s = target.to_string_lossy().into_owned();
            let lower = target_s.to_lowercase();
            let conflict = lower != self_lower
                && (used_targets.contains(&lower) || sources.contains(&lower) || target.exists());
            if !conflict {
                used_targets.insert(lower);
                items.push(RenamePlanItem {
                    file_id: f.id,
                    from: f.path.clone(),
                    to: target_s,
                    skipped: false,
                    reason: None,
                });
                break;
            }
            n += 1;
            if n > 999 {
                return Err(Error::Other(format!("无法为 {} 生成不冲突的文件名", f.path)));
            }
        }
    }
    Ok(items)
}

impl App {
    fn record(&self, record: bool, label: impl Into<String>, inverse: Vec<Value>) -> Result<()> {
        if record && !inverse.is_empty() {
            self.db.push_undo(&label.into(), &Value::Array(inverse))?;
        }
        Ok(())
    }

    fn movie_title(&self, id: i64) -> String {
        self.db.movie_cards(&[id]).ok().and_then(|mut v| v.pop()).map(|m| m.title).unwrap_or_else(|| format!("#{id}"))
    }

    /// 彻底删除一部电影：先删除硬盘上的视频文件，全部成功后再删除数据库记录与托管图片。
    /// 任何视频文件删除失败（被占用、磁盘不可访问等）都会中止，元数据保持不动，方便重试。
    fn delete_movie_permanently(&self, id: i64, target: &MovieDeleteTarget) -> Result<Value> {
        let mut files_deleted = 0u64;
        let mut files_missing = 0u64;
        let mut errors: Vec<String> = Vec::new();
        for f in &target.files {
            let p = Path::new(&f.path);
            match std::fs::symlink_metadata(p) {
                Ok(meta) => {
                    if meta.is_dir() {
                        errors.push(format!("{}（不是文件）", f.path));
                        continue;
                    }
                    match std::fs::remove_file(p) {
                        Ok(()) => files_deleted += 1,
                        Err(e) => errors.push(format!("{}（{e}）", f.path)),
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    // 文件已经不在：磁盘可访问说明确实已被删除；磁盘不可访问则无法确认，
                    // 此时拒绝继续，避免只删掉元数据而把视频留到磁盘解锁后。
                    if !cinebox_db::folder_accessible(&f.folder_path) {
                        errors.push(format!("{}（所在磁盘不可访问）", f.folder_path));
                    } else {
                        files_missing += 1;
                    }
                }
                Err(e) => errors.push(format!("{}（{e}）", f.path)),
            }
        }
        if !errors.is_empty() {
            let shown: Vec<String> = errors.iter().take(2).cloned().collect();
            let more = if errors.len() > 2 { "…" } else { "" };
            let partial = if files_deleted > 0 { format!("，其中已删除 {files_deleted} 个文件") } else { String::new() };
            return Err(Error::Other(format!(
                "无法彻底删除《{}》：{} 个视频文件处理失败（{}{}）{}；元数据未改动，处理后重试即可",
                target.title,
                errors.len(),
                shown.join("；"),
                more,
                partial
            )));
        }

        let r = self.db.hard_delete_items(&[id])?;
        if r.deleted == 0 {
            return Err(Error::Other(format!("影片《{}》已不存在", target.title)));
        }
        let (images, thumbs) =
            crate::tools::cleanup_managed_files(&self.data_dir, &self.thumbs_dir, &r.art_ids, &r.managed_paths);
        let _ = self.genres.refresh();
        self.jobs.emit_library_changed("movie-delete");
        Ok(json!({
            "deleted": r.deleted,
            "filesDeleted": files_deleted,
            "filesMissing": files_missing,
            "imagesDeleted": images,
            "thumbsDeleted": thumbs,
        }))
    }

    /// 把一次普通操作记录到任务中心。运行期间为 running，结束后标记成功或失败。
    pub(crate) fn tracked<T>(
        &self,
        kind: &str,
        category: &str,
        title: String,
        meta: Value,
        work: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let task = NewTask::quick(kind, category, &title, meta);
        let task_id = self.db.create_task(&task).ok();
        self.jobs.emit_tasks();
        match work() {
            Ok(v) => {
                if let Some(id) = task_id {
                    let _ = self.db.finish_task(id, TASK_SUCCEEDED, "已完成", Some("成功"), None, None, None);
                    self.jobs.emit_tasks();
                }
                Ok(v)
            }
            Err(e) => {
                if let Some(id) = task_id {
                    let msg = e.to_string();
                    let _ = self.db.finish_task(id, TASK_FAILED, "失败", None, Some(&msg), None, None);
                    self.jobs.emit_tasks();
                }
                Err(e)
            }
        }
    }

    /// 把图片字节存进数据目录（按内容哈希命名，自动去重），返回 (相对路径, 哈希, 大小)
    pub(crate) fn store_image_bytes(&self, bytes: &[u8], ext: &str) -> Result<(String, String, i64)> {
        if bytes.is_empty() {
            return Err(Error::Other("图片文件为空".into()));
        }
        let hash = blake3::hash(bytes).to_hex().to_string();
        let rel = format!("artwork/{}/{}.{}", &hash[..2], &hash, ext);
        let dest = self.data_dir.join(&rel);
        if !dest.exists() {
            if let Some(d) = dest.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(&dest, bytes)?;
        }
        Ok((rel, hash, bytes.len() as i64))
    }

    /// 把用户选的图片文件复制进数据目录，返回 (相对路径, 哈希, 大小, 宽, 高)
    fn import_image(&self, src: &Path) -> Result<(String, String, i64, u32, u32)> {
        let ext = src.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
        if !["jpg", "jpeg", "png", "webp", "gif", "bmp"].contains(&ext.as_str()) {
            return Err(Error::Other("只支持 JPG、PNG、WebP、GIF、BMP 图片".into()));
        }
        // 先确认能解码，避免存进损坏的文件
        let info = cinebox_media::analyze(src).map_err(|e| Error::Other(e.to_string()))?;
        let bytes = std::fs::read(src)?;
        let (rel, hash, size) = self.store_image_bytes(&bytes, &ext)?;
        Ok((rel, hash, size, info.width, info.height))
    }

    /// 处理整理类方法。record 为 false 时用于执行撤销，不再写撤销记录。
    pub(crate) fn manage(&self, method: &str, a: Value, record: bool) -> Result<Value> {
        let db = &self.db;
        let v = match method {
            // ── 影片编辑 ──
            "movies.update" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    patch: Value,
                }
                let A { id, patch } = args(a)?;
                let fields: Vec<String> = patch.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
                let title_before = self.movie_title(id);
                let only_scrape_name = fields.len() == 1 && fields[0] == "scrapeName";
                let (old, locked) = db.movie_snapshot(id, &fields)?;
                let typed: MoviePatch = args(patch)?;
                if record {
                    let task_title = if only_scrape_name {
                        format!("重命名《{title_before}》（刮削名）")
                    } else {
                        format!("编辑《{title_before}》")
                    };
                    self.tracked(
                        if only_scrape_name { "movie.rename" } else { "movie.edit" },
                        "edit",
                        task_title,
                        json!({ "itemId": id, "fields": fields }),
                        || Ok(db.update_movie(id, &typed)?),
                    )?;
                } else {
                    db.update_movie(id, &typed)?;
                }
                self.record(
                    record,
                    format!("编辑《{}》", self.movie_title(id)),
                    vec![op("movies.update", json!({ "id": id, "patch": old })), op("_movies.setLocked", json!({ "id": id, "locked": locked }))],
                )?;
                Value::Null
            }
            // 深度重命名：预览 / 执行。修改硬盘上视频文件的实际文件名，并同步数据库中的 path / rel_path
            "movies.renameFilesPreview" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    base: String,
                }
                let A { id, base } = args(a)?;
                let rows = db.file_rename_rows(id)?;
                if rows.is_empty() {
                    return Err(Error::Other("这部影片没有关联的视频文件".into()));
                }
                let clean = sanitize_file_base(&base);
                if clean.is_empty() {
                    return Err(Error::Other("目标文件名不能为空，或只包含非法字符".into()));
                }
                let plan = build_rename_plan(&rows, &base)?;
                json!({ "items": plan, "base": clean })
            }
            "movies.renameFiles" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    base: String,
                }
                let A { id, base } = args(a)?;
                let rows = db.file_rename_rows(id)?;
                if rows.is_empty() {
                    return Err(Error::Other("这部影片没有关联的视频文件".into()));
                }
                let plan = build_rename_plan(&rows, &base)?;
                let changes: Vec<&RenamePlanItem> = plan.iter().filter(|p| !p.skipped && p.from != p.to).collect();
                if changes.is_empty() {
                    let offline = plan.iter().any(|p| p.skipped);
                    return Err(Error::Other(if offline {
                        "没有可重命名的在线视频文件（文件离线或磁盘不可访问），未改动任何文件".into()
                    } else {
                        "文件名没有变化，无需重命名".into()
                    }));
                }
                let title = self.movie_title(id);
                let n_changes = changes.len();
                self.tracked(
                    "movie.renameFiles",
                    "edit",
                    format!("深度重命名《{title}》"),
                    json!({ "itemId": id, "files": n_changes }),
                    || {
                        let mut done: Vec<(String, String)> = Vec::with_capacity(n_changes);
                        for p in &changes {
                            if let Err(e) = std::fs::rename(&p.from, &p.to) {
                                for (from, to) in done.iter().rev() {
                                    let _ = std::fs::rename(to, from);
                                }
                                return Err(Error::Other(format!(
                                    "重命名失败：{} → {}（{e}）；已回滚，磁盘文件未改动",
                                    p.from, p.to
                                )));
                            }
                            done.push((p.from.clone(), p.to.clone()));
                        }
                        let updates: Vec<(i64, String, String)> = changes
                            .iter()
                            .map(|p| {
                                let row = rows.iter().find(|r| r.id == p.file_id).expect("plan file exists");
                                let fname = Path::new(&p.to)
                                    .file_name()
                                    .map(|x| x.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                let new_rel = match Path::new(&row.rel_path).parent().filter(|x| !x.as_os_str().is_empty()) {
                                    Some(parent) => parent.join(&fname).to_string_lossy().into_owned(),
                                    None => fname,
                                };
                                (p.file_id, p.to.clone(), new_rel)
                            })
                            .collect();
                        if let Err(e) = db.apply_file_renames(&updates) {
                            for (from, to) in done.iter().rev() {
                                let _ = std::fs::rename(to, from);
                            }
                            return Err(Error::Other(format!("更新数据库失败（{e}），已回滚文件改名")));
                        }
                        Ok(())
                    },
                )?;
                self.jobs.emit_library_changed("movie-rename-files");
                json!({ "renamed": n_changes, "items": plan, "base": sanitize_file_base(&base) })
            }
            "_movies.setLocked" if !record => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    locked: String,
                }
                let A { id, locked } = args(a)?;
                db.set_locked_fields(id, &locked)?;
                Value::Null
            }

            "movies.remove" => {
                #[derive(Deserialize)]
                struct A {
                    ids: Vec<i64>,
                }
                let A { ids } = args(a)?;
                let titles: Vec<String> = db.movie_cards(&ids).map(|v| v.into_iter().map(|m| m.title).collect()).unwrap_or_default();
                let label = match ids.len() {
                    0 => "移除影片".to_string(),
                    1 => format!("移除《{}》", titles.first().map(String::as_str).unwrap_or("影片")),
                    n => format!("移除 {n} 部影片"),
                };
                let changed = if record {
                    self.tracked("movie.remove", "edit", label.clone(), json!({ "ids": &ids }), || {
                        Ok(db.set_items_removed(&ids, true)?)
                    })?
                } else {
                    db.set_items_removed(&ids, true)?
                };
                self.record(
                    record,
                    label,
                    vec![op("_movies.setRemoved", json!({ "ids": changed, "removed": false }))],
                )?;
                json!({ "removed": changed.len() })
            }
            "_movies.setRemoved" if !record => {
                #[derive(Deserialize)]
                struct A {
                    ids: Vec<i64>,
                    removed: bool,
                }
                let A { ids, removed } = args(a)?;
                db.set_items_removed(&ids, removed)?;
                Value::Null
            }

            // ── 彻底删除（高危、不可撤销）：删除硬盘视频文件 + 全部元数据 ──
            "movies.deletePermanently" => {
                let IdArg { id } = args(a)?;
                let target = db.movie_delete_target(id)?;
                let title = target.title.clone();
                let work = || self.delete_movie_permanently(id, &target);
                if record {
                    self.tracked(
                        "movie.delete",
                        "edit",
                        format!("彻底删除《{title}》"),
                        json!({ "itemId": id, "files": target.files.len() }),
                        work,
                    )?
                } else {
                    work()?
                }
            }

            // ── 清理元数据（可撤销） ──
            "movies.clearMetadata" => {
                #[derive(Deserialize)]
                struct A {
                    ids: Vec<i64>,
                }
                let A { ids } = args(a)?;
                if ids.is_empty() {
                    return Ok(json!({ "cleared": 0 }));
                }
                let titles: Vec<String> = db.movie_cards(&ids).map(|v| v.into_iter().map(|m| m.title).collect()).unwrap_or_default();
                let label = match ids.len() {
                    1 => format!("清理《{}》的元数据", titles.first().map(String::as_str).unwrap_or("影片")),
                    n => format!("清理 {n} 部影片的元数据"),
                };
                let snapshots = db.snapshot_movie_metadata(&ids)?;
                let changed = if record {
                    self.tracked("movie.clearMetadata", "edit", label.clone(), json!({ "ids": &ids }), || {
                        Ok(db.clear_movie_metadata(&ids)?)
                    })?
                } else {
                    db.clear_movie_metadata(&ids)?
                };
                self.record(record, label, vec![op("_movies.restoreMetadata", json!({ "snapshots": snapshots }))])?;
                let _ = self.genres.refresh();
                json!({ "cleared": changed.len() })
            }
            "_movies.restoreMetadata" if !record => {
                #[derive(Deserialize)]
                struct A {
                    snapshots: Value,
                }
                let A { snapshots } = args(a)?;
                let snaps: Vec<MovieMetaSnapshot> = serde_json::from_value(snapshots).map_err(|e| Error::Args(e.to_string()))?;
                db.restore_movie_metadata(&snaps)?;
                let _ = self.genres.refresh();
                Value::Null
            }

            // ── 批量 ──
            "movies.batch" => {
                #[derive(Deserialize)]
                struct A {
                    ids: Vec<i64>,
                    op: String,
                    values: Vec<String>,
                }
                let A { ids, op: kind, values } = args(a)?;
                if ids.is_empty() || values.is_empty() {
                    return Ok(json!({ "changed": 0 }));
                }
                let pairs = |ids: &[i64], vs: &[String]| -> Vec<(i64, String)> {
                    ids.iter().flat_map(|i| vs.iter().map(move |v| (*i, v.clone()))).collect()
                };
                let (inverse_method, tip) = match kind.as_str() {
                    "addTags" => ("_pairs.removeTags", "添加标签"),
                    "removeTags" => ("_pairs.addTags", "移除标签"),
                    "addGenres" => ("_pairs.removeGenres", "添加类型"),
                    "removeGenres" => ("_pairs.addGenres", "移除类型"),
                    other => return Err(Error::Args(format!("未知的批量操作：{other}"))),
                };
                let run = || -> Result<Vec<(i64, String)>> {
                    Ok(match kind.as_str() {
                        "addTags" => db.add_tags(&ids, &values)?,
                        "removeTags" => db.remove_tags(&pairs(&ids, &values))?,
                        "addGenres" => db.add_genres(&ids, &values)?,
                        "removeGenres" => db.remove_genres(&pairs(&ids, &values))?,
                        _ => unreachable!(),
                    })
                };
                let changed = if record {
                    let meta = json!({ "ids": &ids, "op": kind, "values": values });
                    self.tracked("movies.batch", "edit", format!("{tip}（{} 部）", ids.len()), meta, run)?
                } else {
                    run()?
                };
                let n = changed.len();
                self.record(
                    record,
                    format!("{tip}（{} 部）", ids.len()),
                    vec![op(inverse_method, json!({ "pairs": changed }))],
                )?;
                json!({ "changed": n })
            }
            "_pairs.addTags" | "_pairs.removeTags" | "_pairs.addGenres" | "_pairs.removeGenres" if !record => {
                #[derive(Deserialize)]
                struct A {
                    pairs: Vec<(i64, String)>,
                }
                let A { pairs } = args(a)?;
                match method {
                    "_pairs.removeTags" => {
                        db.remove_tags(&pairs)?;
                    }
                    "_pairs.removeGenres" => {
                        db.remove_genres(&pairs)?;
                    }
                    _ => {
                        for (i, v) in pairs {
                            if method == "_pairs.addTags" {
                                db.add_tags(&[i], &[v])?;
                            } else {
                                db.add_genres(&[i], &[v])?;
                            }
                        }
                    }
                }
                Value::Null
            }

            // ── 图片 ──
            "artworks.dvdSpine" => {
                let IdArg { id } = args(a)?;
                let spine = self
                    .image_path(id, Some(640))
                    .ok()
                    .flatten()
                    .and_then(|p| cinebox_media::detect_dvd_spine(&p))
                    .unwrap_or(0.07);
                json!({ "spine": spine })
            }
            "artworks.setPrimary" => {
                let IdArg { id } = args(a)?;
                let prev = db.primary_artwork(id)?;
                db.set_primary_artwork(id)?;
                if let Some(p) = prev.filter(|p| *p != id) {
                    self.record(record, "更换主图", vec![op("artworks.setPrimary", json!({ "id": p }))])?;
                }
                Value::Null
            }
            "artworks.setHidden" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    hidden: bool,
                }
                let A { id, hidden } = args(a)?;
                let prev = db.primary_artwork(id)?;
                db.set_artwork_hidden(id, hidden)?;
                let mut inv = vec![op("artworks.setHidden", json!({ "id": id, "hidden": !hidden }))];
                if let Some(p) = prev {
                    inv.push(op("artworks.setPrimary", json!({ "id": p })));
                }
                self.record(record, if hidden { "移除图片" } else { "恢复图片" }, inv)?;
                Value::Null
            }
            "artworks.delete" => {
                let IdArg { id } = args(a)?;
                let managed = db.delete_artwork(id)?;
                let paths: Vec<String> = managed.into_iter().collect();
                let (images, thumbs) =
                    crate::tools::cleanup_managed_files(&self.data_dir, &self.thumbs_dir, &[id], &paths);
                self.jobs.emit_library_changed("artwork-delete");
                json!({ "deleted": true, "imagesDeleted": images, "thumbsDeleted": thumbs })
            }
            // 上传裁剪界面用的本地图片预览（缩小为 JPEG 的 data URL，并返回原图尺寸）
            "artworks.previewLocal" => {
                #[derive(Deserialize)]
                struct A {
                    path: String,
                }
                let A { path } = args(a)?;
                use base64::Engine as _;
                let (bytes, width, height) =
                    cinebox_media::preview_jpeg(Path::new(&path), 1400).map_err(|e| Error::Other(e.to_string()))?;
                let data_url = format!(
                    "data:image/jpeg;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                );
                json!({ "dataUrl": data_url, "width": width, "height": height })
            }
            "artworks.add" => {
                #[derive(Deserialize)]
                struct A {
                    owner: Owner,
                    #[serde(rename = "type")]
                    kind: String,
                    path: String,
                    #[serde(default)]
                    primary: bool,
                    #[serde(default)]
                    crop: Option<CropRect>,
                }
                #[derive(Deserialize)]
                struct CropRect {
                    x: f64,
                    y: f64,
                    w: f64,
                    h: f64,
                }
                let A { owner, kind, path, primary, crop } = args(a)?;
                let (rel, hash, size, w, h) = if let Some(c) = crop {
                    let (bytes, cw, ch) = cinebox_media::crop_jpeg(Path::new(&path), c.x, c.y, c.w, c.h)
                        .map_err(|e| Error::Other(e.to_string()))?;
                    let (rel, hash, size) = self.store_image_bytes(&bytes, "jpg")?;
                    (rel, hash, size, cw, ch)
                } else {
                    self.import_image(Path::new(&path))?
                };
                // auto：竖图当海报，横图当背景（拖放图片时用）；人物一律是头像
                let kind = match (kind.as_str(), owner) {
                    ("auto", Owner::Person(_)) => "profile".to_string(),
                    ("auto", _) if h as f64 > w as f64 * 1.2 => "poster".to_string(),
                    ("auto", _) => "backdrop".to_string(),
                    _ => kind,
                };
                let id = db.add_managed_artwork(owner, &kind, &rel, &hash, size)?;
                if primary {
                    db.set_primary_artwork(id)?;
                }
                self.record(record, "添加图片", vec![op("artworks.setHidden", json!({ "id": id, "hidden": true }))])?;
                self.jobs.request_artwork();
                json!({ "id": id, "type": kind })
            }

            // ── 片单 ──
            "collections.manual" => json!(db.manual_collections()?),
            "collections.create" => {
                #[derive(Deserialize)]
                struct A {
                    name: String,
                    #[serde(default)]
                    items: Vec<i64>,
                }
                let A { name, items } = args(a)?;
                let id = db.create_collection(&name)?;
                if !items.is_empty() {
                    db.add_to_collection(id, &items)?;
                }
                json!({ "id": id })
            }
            "collections.rename" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    name: String,
                }
                let A { id, name } = args(a)?;
                db.rename_collection(id, &name)?;
                Value::Null
            }
            "collections.delete" => {
                let IdArg { id } = args(a)?;
                let (name, items) = db.delete_collection(id)?;
                self.record(record, format!("删除片单“{name}”"), vec![op("collections.create", json!({ "name": name, "items": items }))])?;
                Value::Null
            }
            "collections.addItems" | "collections.removeItems" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    ids: Vec<i64>,
                }
                let A { id, ids } = args(a)?;
                let adding = method == "collections.addItems";
                let changed = if adding { db.add_to_collection(id, &ids)? } else { db.remove_from_collection(id, &ids)? };
                let inverse = if adding { "collections.removeItems" } else { "collections.addItems" };
                self.record(
                    record,
                    if adding { format!("加入片单（{} 部）", changed.len()) } else { format!("移出片单（{} 部）", changed.len()) },
                    if changed.is_empty() { vec![] } else { vec![op(inverse, json!({ "id": id, "ids": changed }))] },
                )?;
                json!({ "changed": changed.len() })
            }

            // ── 标签 ──
            "tags.list" => json!(db.tags()?),
            "tags.rename" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    name: String,
                }
                let A { id, name } = args(a)?;
                db.rename_tag(id, &name)?;
                Value::Null
            }
            "tags.delete" => {
                let IdArg { id } = args(a)?;
                db.delete_tag(id)?;
                Value::Null
            }
            "tags.setColor" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    color: Option<String>,
                }
                let A { id, color } = args(a)?;
                db.set_tag_color(id, color.as_deref())?;
                Value::Null
            }

            // ── 智能合集 ──
            "smartLists.list" => json!(db.smart_lists()?),
            "smartLists.save" => {
                #[derive(Deserialize)]
                struct A {
                    id: Option<i64>,
                    name: String,
                    filter: Value,
                    sort: Value,
                }
                let A { id, name, filter, sort } = args(a)?;
                json!({ "id": db.save_smart_list(id, &name, &filter, &sort)? })
            }
            "smartLists.delete" => {
                let IdArg { id } = args(a)?;
                if let Some((name, filter, sort)) = db.delete_smart_list(id)? {
                    self.record(
                        record,
                        format!("删除智能合集“{name}”"),
                        vec![op("smartLists.save", json!({ "name": name, "filter": filter, "sort": sort }))],
                    )?;
                }
                Value::Null
            }

            // ── 演职员 ──
            "movies.addActor" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    id: i64,
                    person_id: i64,
                }
                let A { id, person_id } = args(a)?;
                db.add_actor(id, person_id)?;
                Value::Null
            }

            // ── 人物 ──
            "people.update" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    patch: Value,
                }
                let A { id, patch } = args(a)?;
                let old = db.person_snapshot(id)?;
                let typed: PersonPatch = args(patch)?;
                db.update_person(id, &typed)?;
                let name = old["name"].as_str().unwrap_or_default().to_string();
                self.record(record, format!("编辑人物“{name}”"), vec![op("people.update", json!({ "id": id, "patch": old }))])?;
                Value::Null
            }

            // ── 撤销 ──
            "undo.peek" => json!(db.peek_undo_label()?),
            "undo.last" => match db.pop_undo()? {
                Some((label, inverse)) => {
                    for step in inverse.as_array().cloned().unwrap_or_default() {
                        let m = step["method"].as_str().unwrap_or_default().to_string();
                        self.manage(&m, step["args"].clone(), false)?;
                    }
                    json!({ "label": label })
                }
                None => Value::Null,
            },

            other => return Err(Error::UnknownMethod(other.to_string())),
        };
        Ok(v)
    }
}
