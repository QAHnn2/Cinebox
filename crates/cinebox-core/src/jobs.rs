//! 后台任务：扫描媒体库、分析图片。任务在独立线程运行，进度以事件推送给前端（节流 200ms）。
//! 同一时间只运行一个扫描；扫描请求在运行中到达时排队合并。

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cinebox_db::{Db, Importer, NewTask, TASK_CANCELLED, TASK_FAILED, TASK_SUCCEEDED};
use cinebox_scanner::{scan_folder, ScanOptions};
use parking_lot::Mutex;
use rayon::prelude::*;
use serde::Serialize;

use crate::map::to_import;
use crate::EventSink;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct JobStatus {
    /// scan / artwork
    pub kind: String,
    pub running: bool,
    /// 阶段说明，如"正在读取 E:\电影"
    pub phase: String,
    pub done: u64,
    pub total: u64,
    pub message: Option<String>,
    pub started_at: i64,
}

/// 扫描范围
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScanTarget {
    /// 全部启用的媒体库
    All,
    Library(i64),
    /// 媒体库中的某个子文件夹（或某部影片的文件夹）
    Path(String),
}

/// 统一路径写法：转成绝对路径（消去 `..`）、分隔符统一、去掉末尾分隔符。
/// 媒体库文件夹入库时与扫描子文件夹时都经过这里，保证同一文件的路径字符串一致。
pub fn normalize(p: &str) -> String {
    let abs = std::path::absolute(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string());
    let abs = if cfg!(windows) { abs.replace('/', "\\") } else { abs };
    let trimmed = abs.trim_end_matches(['\\', '/']);
    // 盘符根目录保留末尾分隔符（"D:\\"）
    if trimmed.ends_with(':') { format!("{trimmed}\\") } else { trimmed.to_string() }
}

/// 找到包含 path 的媒体库文件夹；返回 (folder_id, library_id, 库根目录, 按库根目录大小写重写后的 path)
fn locate(folders: &[(i64, i64, String)], path: &str) -> Option<(i64, i64, String, String)> {
    let p = normalize(path);
    let sep = if cfg!(windows) { '\\' } else { '/' };
    folders
        .iter()
        .filter_map(|(fid, lid, root)| {
            let r = normalize(root);
            let head = p.get(..r.len())?;
            let same = if cfg!(windows) { head.eq_ignore_ascii_case(&r) } else { head == r };
            let rest = &p[r.len()..];
            (same && (rest.is_empty() || rest.starts_with(sep))).then(|| (*fid, *lid, root.clone(), format!("{r}{rest}")))
        })
        // 嵌套的库文件夹取最深的那个
        .max_by_key(|(_, _, root, _)| root.len())
}

#[derive(Default)]
struct State {
    scan: Option<JobStatus>,
    artwork: Option<JobStatus>,
    probe: Option<JobStatus>,
    probe_running: bool,
    /// 等待执行的扫描
    queued: BTreeSet<ScanTarget>,
    scan_running: bool,
    artwork_running: bool,
    /// 通用任务（批量刮削等），按 kind 区分，同一 kind 同时只运行一个
    tasks: std::collections::BTreeMap<String, JobStatus>,
    /// 与任务中心 task 表记录的对应关系
    scan_task: Option<i64>,
    artwork_task: Option<i64>,
    probe_task: Option<i64>,
    task_ids: std::collections::BTreeMap<String, i64>,
}

/// 通用任务的上下文：更新进度、检查是否被取消
pub struct TaskCtx<'a> {
    jobs: &'a Jobs,
    kind: String,
    throttle: Mutex<Throttle>,
}

impl TaskCtx<'_> {
    pub fn cancelled(&self) -> bool {
        self.jobs.task_cancel.load(Ordering::Relaxed)
    }

    pub fn progress(&self, done: u64, message: Option<String>) {
        if let Some(t) = self.jobs.state.lock().tasks.get_mut(&self.kind) {
            t.done = done;
            if message.is_some() {
                t.message = message;
            }
        }
        if self.throttle.lock().ready() {
            self.jobs.emit_status();
            self.jobs.events.emit("library:changed", serde_json::json!({ "reason": self.kind }));
        }
    }

    /// 设置任务总数（初始化时实际数量未知的通用任务使用），让任务中心显示百分比
    pub fn total(&self, total: u64) {
        if let Some(t) = self.jobs.state.lock().tasks.get_mut(&self.kind) {
            t.total = total;
        }
        self.jobs.emit_status();
    }

    /// 更新当前阶段（例如“正在刮削《霸王别姬》”），让任务中心显示正在做什么
    pub fn stage(&self, phase: String, message: Option<String>) {
        if let Some(t) = self.jobs.state.lock().tasks.get_mut(&self.kind) {
            t.phase = phase;
            if message.is_some() {
                t.message = message;
            }
        }
        if self.throttle.lock().ready() {
            self.jobs.emit_status();
            self.jobs.events.emit("library:changed", serde_json::json!({ "reason": self.kind }));
        }
    }
}

pub struct Jobs {
    db: Arc<Db>,
    thumbs_dir: PathBuf,
    /// 数据目录：托管图片（managed）的路径相对于它
    data_dir: PathBuf,
    events: Arc<dyn EventSink>,
    genres: Arc<crate::genres::GenreCache>,
    state: Mutex<State>,
    cancel: AtomicBool,
    task_cancel: AtomicBool,
}

struct Throttle(Instant);
impl Throttle {
    fn ready(&mut self) -> bool {
        if self.0.elapsed() >= Duration::from_millis(200) {
            self.0 = Instant::now();
            true
        } else {
            false
        }
    }
}

impl Jobs {
    pub fn new(
        db: Arc<Db>,
        data_dir: PathBuf,
        thumbs_dir: PathBuf,
        events: Arc<dyn EventSink>,
        genres: Arc<crate::genres::GenreCache>,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            thumbs_dir,
            data_dir,
            events,
            genres,
            state: Mutex::new(State::default()),
            cancel: AtomicBool::new(false),
            task_cancel: AtomicBool::new(false),
        })
    }

    fn refresh_genres(&self) {
        if let Ok(c) = self.genres.refresh() {
            self.events.emit("genres", serde_json::json!({ "generatedAt": c.generated_at }));
        }
    }

    pub fn status(&self) -> Vec<JobStatus> {
        let s = self.state.lock();
        [s.scan.clone(), s.artwork.clone(), s.probe.clone()].into_iter().flatten().chain(s.tasks.values().cloned()).collect()
    }

    pub fn emit_tasks(&self) {
        self.events.emit("tasks", serde_json::json!({ "reason": "changed" }));
    }

    /// 通知前端媒体库相关数据（媒体库列表、影片卡片等）需要刷新
    pub fn emit_library_changed(&self, reason: &str) {
        self.events.emit("library:changed", serde_json::json!({ "reason": reason }));
    }

    pub fn emit_event(&self, event: &str, payload: serde_json::Value) {
        self.events.emit(event, payload);
    }

    /// 将运行中的任务状态同步到任务中心表（emit_status 时调用，已按 200ms 节流）
    fn sync_task_records(&self, s: &State) {
        let sync_one = |id: Option<i64>, st: &Option<JobStatus>| {
            let (Some(id), Some(st)) = (id, st) else { return };
            if st.running {
                let total = (st.total > 0).then_some(st.total);
                if let Err(e) = self.db.update_task_progress(
                    id,
                    (!st.phase.is_empty()).then_some(st.phase.as_str()),
                    st.message.as_deref(),
                    Some(st.done),
                    total,
                ) {
                    tracing::warn!(error = %e, "更新任务进度失败");
                }
            } else {
                let cancelled = st.phase == "已取消" || st.message.as_deref().is_some_and(|m| m.contains("已取消"));
                let failed = st.phase == "失败" || st.message.as_deref().is_some_and(|m| m.starts_with("扫描失败"));
                let status = if failed {
                    TASK_FAILED
                } else if cancelled {
                    TASK_CANCELLED
                } else {
                    TASK_SUCCEEDED
                };
                let phase = if st.phase.is_empty() {
                    if failed {
                        "失败"
                    } else if cancelled {
                        "已取消"
                    } else {
                        "已完成"
                    }
                } else {
                    st.phase.as_str()
                };
                let error = if failed { st.message.clone() } else { None };
                if let Err(e) = self.db.finish_task(
                    id,
                    status,
                    phase,
                    st.message.as_deref(),
                    error.as_deref(),
                    Some(st.done),
                    (st.total > 0).then_some(st.total),
                ) {
                    tracing::warn!(error = %e, "结束任务记录失败");
                }
            }
        };
        sync_one(s.scan_task, &s.scan);
        sync_one(s.artwork_task, &s.artwork);
        sync_one(s.probe_task, &s.probe);
        for (kind, st) in &s.tasks {
            sync_one(s.task_ids.get(kind).copied(), &Some(st.clone()));
        }
    }

    fn emit_status(&self) {
        {
            let s = self.state.lock();
            self.sync_task_records(&s);
        }
        self.events.emit("tasks", serde_json::json!({ "reason": "changed" }));
        self.events.emit("jobs", serde_json::to_value(self.status()).unwrap_or_default());
    }

    pub fn cancel_scan(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancel_task(&self) {
        self.task_cancel.store(true, Ordering::Relaxed);
    }

    /// 启动一个通用后台任务。work 返回完成摘要。同 kind 的任务正在运行时返回 false。
#[allow(clippy::too_many_arguments)]
    pub fn start_task(
        self: &Arc<Self>,
        kind: &str,
        category: &str,
        title: &str,
        phase: &str,
        total: u64,
        cancellable: bool,
        meta: serde_json::Value,
        work: impl FnOnce(&TaskCtx) -> Result<String, String> + Send + 'static,
    ) -> bool {
        {
            let s = self.state.lock();
            if s.tasks.get(kind).is_some_and(|t| t.running) {
                return false;
            }
        }
        let task_id = match self.db.create_task(&NewTask::batch(kind, category, title, total, cancellable, meta)) {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::warn!(error = %e, "创建任务记录失败");
                None
            }
        };
        {
            let mut s = self.state.lock();
            s.tasks.insert(
                kind.to_string(),
                JobStatus { kind: kind.into(), running: true, phase: phase.into(), total, started_at: cinebox_db::now_ms(), ..Default::default() },
            );
            if let Some(id) = task_id {
                s.task_ids.insert(kind.to_string(), id);
            }
        }
        self.task_cancel.store(false, Ordering::Relaxed);
        self.emit_status();
        let me = self.clone();
        let kind = kind.to_string();
        std::thread::Builder::new()
            .name(format!("cinebox-{kind}"))
            .spawn(move || {
                let ctx = TaskCtx { jobs: &me, kind: kind.clone(), throttle: Mutex::new(Throttle(Instant::now())) };
                let result = work(&ctx);
                if let Some(t) = me.state.lock().tasks.get_mut(&kind) {
                    t.running = false;
                    match result {
                        Ok(msg) => {
                            t.phase = if me.task_cancel.load(Ordering::Relaxed) { "已取消".into() } else { "已完成".into() };
                            t.message = Some(msg);
                        }
                        Err(e) => {
                            t.phase = "失败".into();
                            t.message = Some(e);
                        }
                    }
                }
                me.emit_status();
                me.events.emit("library:changed", serde_json::json!({ "reason": format!("{kind}-finished") }));
                if kind == "scrape" {
                    me.refresh_genres();
                }
                // 刮削会下载新图片，交给图片任务生成缩略图
                me.request_artwork();
            })
            .expect("无法启动后台任务");
        true
    }

    /// 检查扫描目标是否有效：子文件夹必须位于某个启用的媒体库中
    pub fn validate(&self, target: &ScanTarget) -> Result<(), String> {
        if let ScanTarget::Path(p) = target {
            if !std::path::Path::new(p).is_dir() {
                return Err(format!("文件夹不存在：{p}"));
            }
            let folders = self.db.library_folders(None).map_err(|e| e.to_string())?;
            if locate(&folders, p).is_none() {
                return Err("该文件夹不在任何启用的媒体库中".into());
            }
        }
        Ok(())
    }

    /// 请求扫描。扫描进行中到达的请求排队，"全部"会吸收其他请求。
    pub fn request_scan(self: &Arc<Self>, target: ScanTarget) {
        let start = {
            let mut s = self.state.lock();
            s.queued.insert(target);
            if s.scan_running {
                false
            } else {
                s.scan_running = true;
                true
            }
        };
        if start {
            let me = self.clone();
            std::thread::Builder::new()
                .name("cinebox-scan".into())
                .spawn(move || me.scan_loop())
                .expect("无法启动扫描线程");
        }
    }

    fn scan_loop(self: Arc<Self>) {
        loop {
            let next = {
                let mut s = self.state.lock();
                // 有"全部"请求时，其他请求一并合并
                let all = s.queued.contains(&ScanTarget::All);
                let pick = if all { Some(ScanTarget::All) } else { s.queued.iter().next().cloned() };
                match pick {
                    Some(p) => {
                        if all {
                            s.queued.clear();
                        } else {
                            s.queued.remove(&p);
                        }
                        Some(p)
                    }
                    None => {
                        s.scan_running = false;
                        None
                    }
                }
            };
            let Some(target) = next else { break };
            self.cancel.store(false, Ordering::Relaxed);
            if let Err(e) = self.run_scan(&target) {
                tracing::error!(error = %e, "扫描失败");
                let msg = format!("扫描失败：{e}");
                let task_id = self
                    .db
                    .create_task(&NewTask {
                        kind: "scan".into(),
                        category: "library".into(),
                        title: "扫描媒体库".into(),
                        phase: String::new(),
                        message: None,
                        total: 0,
                        cancellable: false,
                        meta: serde_json::json!({}),
                        instant: Some((TASK_FAILED, Some(msg.clone()))),
                    })
                    .ok();
                {
                    let mut s = self.state.lock();
                    s.scan_task = task_id;
                    s.scan = Some(JobStatus { kind: "scan".into(), phase: "失败".into(), message: Some(msg), ..Default::default() });
                }
                self.emit_status();
            }
        }
        self.request_artwork();
        self.request_probe();
    }

    /// 启动技术信息读取（ffprobe）。没装 ffprobe 时直接返回。
    pub fn request_probe(self: &Arc<Self>) {
        {
            let mut s = self.state.lock();
            if s.probe_running {
                return;
            }
            s.probe_running = true;
        }
        let me = self.clone();
        std::thread::Builder::new()
            .name("cinebox-probe".into())
            .spawn(move || {
                if let Err(e) = me.run_probe() {
                    tracing::error!(error = %e, "读取技术信息失败");
                }
                me.state.lock().probe_running = false;
            })
            .expect("无法启动技术信息线程");
    }

    fn run_probe(&self) -> cinebox_db::Result<()> {
        let configured: Option<String> = self.db.setting("ffprobePath")?.flatten();
        let Some(ffprobe) = crate::probe::locate(configured.as_deref()) else {
            tracing::info!("未找到 ffprobe，跳过技术信息读取");
            return Ok(());
        };
        let total = self.db.pending_probe_count()? as u64;
        if total == 0 {
            return Ok(());
        }
        let started = cinebox_db::now_ms();
        let task_id = self
            .db
            .create_task(&NewTask::batch("probe", "library", "读取视频技术信息", total, false, serde_json::json!({})))
            .ok();
        {
            let mut s = self.state.lock();
            s.probe_task = task_id;
            s.probe = Some(JobStatus { kind: "probe".into(), running: true, phase: "正在读取视频信息".into(), total, started_at: started, ..Default::default() });
        }
        self.emit_status();
        // ffprobe 是独立进程，主要耗在磁盘读取上，并发 4 个即可
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().map_err(|e| cinebox_db::Error::Invalid(e.to_string()))?;
        let mut done = 0u64;
        let mut throttle = Throttle(Instant::now());
        loop {
            let batch = self.db.pending_probes(16)?;
            if batch.is_empty() {
                break;
            }
            let results: Vec<_> =
                pool.install(|| batch.par_iter().map(|(id, path)| (*id, crate::probe::probe(&ffprobe, std::path::Path::new(path)))).collect());
            self.db.save_probes(&results)?;
            done += results.len() as u64;
            if let Some(s) = self.state.lock().probe.as_mut() {
                s.done = done;
                s.total = s.total.max(done);
            }
            if throttle.ready() {
                self.emit_status();
                self.events.emit("library:changed", serde_json::json!({ "reason": "probe" }));
            }
        }
        if let Some(s) = self.state.lock().probe.as_mut() {
            s.running = false;
            s.phase = "视频信息读取完成".into();
            s.message = Some(format!("{done} 个文件"));
        }
        self.emit_status();
        self.events.emit("library:changed", serde_json::json!({ "reason": "probe-finished" }));
        Ok(())
    }

    fn set_scan(&self, f: impl FnOnce(&mut JobStatus)) {
        let mut s = self.state.lock();
        let st = s.scan.get_or_insert_with(|| JobStatus { kind: "scan".into(), ..Default::default() });
        f(st);
    }

    fn run_scan(&self, target: &ScanTarget) -> cinebox_db::Result<()> {
        self.state.lock().scan_task = None;
        // (folder_id, library_id, 库根目录, 实际扫描起点, 是否是子文件夹)
        let jobs: Vec<(i64, i64, String, String, bool)> = match target {
            ScanTarget::All => self.db.library_folders(None)?.into_iter().map(|(f, l, p)| (f, l, p.clone(), p, false)).collect(),
            ScanTarget::Library(id) => {
                self.db.library_folders(Some(*id))?.into_iter().map(|(f, l, p)| (f, l, p.clone(), p, false)).collect()
            }
            ScanTarget::Path(p) => {
                let folders = self.db.library_folders(None)?;
                match locate(&folders, p) {
                    Some((f, l, root, sub)) => {
                        let is_sub = normalize(&sub) != normalize(&root);
                        vec![(f, l, root, sub, is_sub)]
                    }
                    None => return Err(cinebox_db::Error::Invalid("该文件夹不在任何启用的媒体库中".into())),
                }
            }
        };
        let started = cinebox_db::now_ms();
        let title = match target {
            ScanTarget::All => "扫描全部媒体库".to_string(),
            ScanTarget::Library(id) => self
                .db
                .libraries()
                .ok()
                .and_then(|ls| ls.into_iter().find(|l| l.id == *id))
                .map(|l| format!("扫描媒体库“{}”", l.name))
                .unwrap_or_else(|| "扫描媒体库".into()),
            ScanTarget::Path(p) => {
                let name = PathBuf::from(p).file_name().and_then(|n| n.to_str()).map(str::to_string).unwrap_or_else(|| p.clone());
                format!("扫描文件夹：{name}")
            }
        };
        let meta = serde_json::json!({ "target": title, "type": "scan" });
        let task_id = self.db.create_task(&NewTask::batch("scan", "library", &title, 0, true, meta)).ok();
        self.state.lock().scan_task = task_id;
        self.set_scan(|s| *s = JobStatus { kind: "scan".into(), running: true, phase: "准备扫描".into(), started_at: started, ..Default::default() });
        self.emit_status();

        let mut importer = Importer::new(&self.db)?;
        let known = importer.known_signatures()?;
        let mut scanned_scopes: Vec<(i64, Option<String>)> = Vec::new();
        let mut warnings = 0usize;
        let mut throttle = Throttle(Instant::now());

        for (folder_id, lib_id, root_path, path, is_sub) in jobs {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            let root = PathBuf::from(&root_path);
            let start_dir = PathBuf::from(&path);
            if !cinebox_db::folder_accessible(&path) {
                // 根文件夹不可访问（移动硬盘未接、网络断开、BitLocker 未解锁）时跳过遍历，
                // 但要把其中影片标记为离线；子文件夹缺失则只跳过，避免误伤整个媒体库。
                tracing::warn!(path, "媒体库文件夹不可用，跳过");
                if !is_sub {
                    match self.db.mark_folder_disk_offline(folder_id) {
                        Ok(r) if r.changed => {
                            tracing::info!(path, files = r.files, items = r.items, "媒体库不可访问，已标记离线");
                        }
                        Ok(_) => {}
                        Err(e) => tracing::warn!(error = %e, path, "标记媒体库离线失败"),
                    }
                }
                self.set_scan(|s| s.message = Some(format!("文件夹不可用：{path}")));
                continue;
            }
            self.set_scan(|s| {
                s.phase = format!("正在读取 {path}");
                s.done = 0;
                s.total = 0;
            });
            self.emit_status();

            let dirs_seen = AtomicUsize::new(0);
            let t0 = Instant::now();
            let done = AtomicBool::new(false);
            let out = std::thread::scope(|scope| {
                // 遍历期间每 200ms 报告已读目录数
                scope.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(200));
                        let n = dirs_seen.load(Ordering::Relaxed);
                        self.set_scan(|s| s.message = Some(format!("已读取 {n} 个目录")));
                        self.emit_status();
                    }
                });
                let out = scan_folder(
                    &start_dir,
                    &ScanOptions { cancel: &self.cancel, dirs_seen: &dirs_seen, known: &known, root_is_library: !is_sub },
                );
                done.store(true, Ordering::Relaxed);
                out
            });
            warnings += out.warnings.len();
            for w in out.warnings.iter().take(20) {
                tracing::warn!("{w}");
            }
            tracing::info!(path, movies = out.movies.len(), dirs = out.dirs, elapsed = ?t0.elapsed(), "目录遍历完成");

            let total = out.movies.len() as u64;
            self.set_scan(|s| {
                s.phase = format!("正在导入 {path}");
                s.total = total;
                s.done = 0;
            });
            self.emit_status();

            let imports: Vec<_> = out.movies.par_iter().map(|m| to_import(m, lib_id, folder_id, &root)).collect();
            for chunk in imports.chunks(300) {
                if self.cancel.load(Ordering::Relaxed) {
                    break;
                }
                importer.import_batch(chunk)?;
                let n = chunk.len() as u64;
                self.set_scan(|s| s.done += n);
                if throttle.ready() {
                    self.emit_status();
                    self.events.emit("library:changed", serde_json::json!({ "reason": "scan" }));
                }
            }
            if !self.cancel.load(Ordering::Relaxed) {
                let sep = if cfg!(windows) { "\\" } else { "/" };
                scanned_scopes.push((folder_id, is_sub.then(|| format!("{}{sep}", normalize(&path)))));
            }
        }

        let cancelled = self.cancel.load(Ordering::Relaxed);
        let stats = importer.finish(&scanned_scopes)?;
        let elapsed = cinebox_db::now_ms() - started;
        tracing::info!(?stats, elapsed_ms = elapsed, warnings, "扫描结束");
        self.set_scan(|s| {
            s.running = false;
            s.phase = if cancelled { "已取消".into() } else { "扫描完成".into() };
            s.message = Some(format!(
                "新增 {}，更新 {}，未变化 {}，离线 {}{}",
                stats.created,
                stats.updated,
                stats.unchanged,
                stats.missing_files,
                if warnings > 0 { format!("，{warnings} 条警告") } else { String::new() }
            ));
        });
        self.emit_status();
        self.events.emit("library:changed", serde_json::json!({ "reason": "scan-finished", "stats": stats }));
        self.refresh_genres();
        Ok(())
    }

    /// 启动图片分析（BlurHash、主色、预生成常用缩略图）
    pub fn request_artwork(self: &Arc<Self>) {
        {
            let mut s = self.state.lock();
            if s.artwork_running {
                return;
            }
            s.artwork_running = true;
        }
        let me = self.clone();
        std::thread::Builder::new()
            .name("cinebox-artwork".into())
            .spawn(move || {
                if let Err(e) = me.run_artwork() {
                    tracing::error!(error = %e, "图片分析失败");
                }
                me.state.lock().artwork_running = false;
            })
            .expect("无法启动图片线程");
    }

    fn run_artwork(&self) -> cinebox_db::Result<()> {
        let total = self.db.pending_artwork_count()? as u64;
        if total == 0 {
            return Ok(());
        }
        let started = cinebox_db::now_ms();
        let task_id = self
            .db
            .create_task(&NewTask::batch("artwork", "library", "处理图片（缩略图与主色分析）", total, false, serde_json::json!({})))
            .ok();
        {
            let mut s = self.state.lock();
            s.artwork_task = task_id;
            s.artwork = Some(JobStatus { kind: "artwork".into(), running: true, phase: "正在处理图片".into(), total, started_at: started, ..Default::default() });
        }
        self.emit_status();
        let mut throttle = Throttle(Instant::now());
        let mut done = 0u64;
        // 图片处理用独立的小线程池（最多一半核心），浏览与扫描不被拖慢
        let threads = std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(2).max(1);
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("cinebox-img-{i}"))
            .build()
            .map_err(|e| cinebox_db::Error::Invalid(e.to_string()))?;
        loop {
            let batch = self.db.pending_artworks(64)?;
            if batch.is_empty() {
                break;
            }
            let results: Vec<_> = pool.install(|| batch
                .par_iter()
                .map(|a| {
                    // 预生成卡片最常用的一档；其他尺寸由图片协议按需生成
                    let widths: &[u32] = match a.kind.as_str() {
                        "poster" | "keyart" => &[400],
                        "profile" | "photo" => &[200],
                        "backdrop" | "thumb" => &[1280],
                        "dvdcover" => &[1280],
                        "still" | "screenshot" => &[400],
                        _ => &[],
                    };
                    let path = if a.storage == "managed" { self.data_dir.join(&a.path) } else { PathBuf::from(&a.path) };
                    let r = cinebox_media::analyze_with_thumbs(&path, &self.thumbs_dir, a.id, widths)
                        .map(|x| (x.width as i64, x.height as i64, x.blurhash, x.color))
                        .map_err(|e| e.to_string());
                    (a.id, r)
                })
                .collect());
            self.db.save_artwork_analysis(&results)?;
            done += results.len() as u64;
            if let Some(s) = self.state.lock().artwork.as_mut() {
                s.done = done;
                s.total = s.total.max(done);
            }
            if throttle.ready() {
                self.emit_status();
                self.events.emit("library:changed", serde_json::json!({ "reason": "artwork" }));
            }
        }
        if let Some(s) = self.state.lock().artwork.as_mut() {
            s.running = false;
            s.phase = "图片处理完成".into();
            s.message = Some(format!("{done} 张，用时 {:.1} 秒", (cinebox_db::now_ms() - started) as f64 / 1000.0));
        }
        self.emit_status();
        self.events.emit("library:changed", serde_json::json!({ "reason": "artwork-finished" }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::locate;

    #[test]
    fn locate_subfolder() {
        let folders = vec![(1, 1, r"D:\Movies".to_string()), (2, 2, r"D:\Movies\Kids".to_string())];
        assert_eq!(locate(&folders, r"d:/movies/Alien (1979)/").map(|x| (x.0, x.3)), Some((1, r"D:\Movies\Alien (1979)".into())));
        assert_eq!(locate(&folders, r"D:\Movies\Kids\Up").map(|x| x.0), Some(2), "取最深的库文件夹");
        assert_eq!(locate(&folders, r"D:\Movies").map(|x| x.3), Some(r"D:\Movies".into()));
        assert!(locate(&folders, r"D:\MoviesOld\x").is_none());
        assert!(locate(&folders, r"E:\x").is_none());
    }
}
