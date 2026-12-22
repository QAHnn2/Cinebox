//! 文件夹监听：媒体库文件夹里有文件新增、删除、改名时，自动扫描受影响的影片文件夹。
//!
//! - 事件先缓冲，安静 3 秒后（最长等 15 秒）统一处理，复制大文件、批量整理时不会反复扫描；
//! - 每个变化映射到"影片文件夹"（文件所在目录；extrafanart、.actors 这类子目录归到上一级），
//!   再去掉互相包含的目录，按子文件夹扫描；变化发生在库根目录本身时扫描整个库（增量，很快）；
//! - 网络文件夹默认不监听（事件不可靠），可在设置中按媒体库开关；
//! - 一批里变化的路径太多（大量拷入、整理）时，改为对监听的库做一次增量扫描。这同时是丢事件的兜底：
//!   Windows 的事件缓冲区（notify 为每个目录 16 KB，约一两百条）来不及读时会溢出，notify 8 对此不报错也不发
//!   rescan，只是丢掉；变化多到可能溢出时整库增量扫描就能补上。监听出错或收到 rescan 标记时同样处理。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;

use crate::jobs::{Jobs, ScanTarget};

const QUIET: Duration = Duration::from_secs(3);
const MAX_WAIT: Duration = Duration::from_secs(15);
/// 一批里超过这么多路径就改为增量扫描整个库（增量扫描 1 万部约几秒，比逐个文件夹扫描更省）
const MAX_PATHS: usize = 500;

enum Msg {
    Changed(PathBuf),
    /// 事件丢失，需要整库补扫
    Rescan,
}

/// 这些子目录里的变化归到上一级（影片文件夹）
const SPECIAL: &[&str] = &[
    "extrafanart", "extrathumbs", ".actors", "trailers", "trailer", "extras", "featurettes", "subs", "subtitles",
    "behind the scenes", "deleted scenes", "interviews", "bdmv", "video_ts", "stream", "playlist", "clipinf",
];
/// 下载、复制过程中的临时文件，忽略
const IGNORED_EXT: &[&str] = &["part", "tmp", "crdownload", "!qb", "td", "bc!", "aria2"];

pub struct FolderWatcher {
    watcher: Mutex<Option<RecommendedWatcher>>,
    tx: Sender<Msg>,
    roots: Arc<Mutex<Vec<PathBuf>>>,
}

impl FolderWatcher {
    pub fn new(jobs: Weak<Jobs>) -> Arc<Self> {
        let (tx, rx) = channel::<Msg>();
        let roots: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));
        let roots2 = roots.clone();
        std::thread::Builder::new()
            .name("cinebox-watch".into())
            .spawn(move || {
                let mut pending: BTreeSet<PathBuf> = BTreeSet::new();
                let mut rescan = false;
                let mut first: Option<Instant> = None;
                loop {
                    let timeout = if pending.is_empty() && !rescan { Duration::from_secs(3600) } else { QUIET };
                    match rx.recv_timeout(timeout) {
                        Ok(m) => {
                            match m {
                                Msg::Changed(p) if !rescan => {
                                    pending.insert(p);
                                    if pending.len() > MAX_PATHS {
                                        rescan = true;
                                        pending.clear();
                                    }
                                }
                                Msg::Changed(_) => {}
                                Msg::Rescan => {
                                    rescan = true;
                                    pending.clear();
                                }
                            }
                            first.get_or_insert_with(Instant::now);
                            if first.is_some_and(|f| f.elapsed() < MAX_WAIT) {
                                continue;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if pending.is_empty() && !rescan {
                        continue;
                    }
                    let Some(jobs) = jobs.upgrade() else { break };
                    let targets = if std::mem::take(&mut rescan) {
                        tracing::warn!("文件变化过多或事件丢失，对监听的库做增量扫描");
                        roots2.lock().iter().map(|r| ScanTarget::Path(r.to_string_lossy().into_owned())).collect()
                    } else {
                        targets(&roots2.lock(), std::mem::take(&mut pending))
                    };
                    first = None;
                    for t in targets {
                        tracing::info!(?t, "检测到文件变化，开始扫描");
                        jobs.request_scan(t);
                    }
                }
            })
            .expect("无法启动监听线程");
        Arc::new(Self { watcher: Mutex::new(None), tx, roots })
    }

    /// 重新设置监听的文件夹（媒体库增删、启用、开关监听后调用）
    pub fn set_roots(&self, folders: Vec<PathBuf>) {
        let tx = self.tx.clone();
        let mut w = match notify::recommended_watcher(move |res: notify::Result<Event>| {
            let ev = match res {
                Ok(ev) => ev,
                Err(e) => {
                    tracing::warn!(error = %e, "文件夹监听出错，稍后补扫");
                    let _ = tx.send(Msg::Rescan);
                    return;
                }
            };
            if ev.need_rescan() {
                let _ = tx.send(Msg::Rescan);
                return;
            }
            if matches!(ev.kind, EventKind::Access(_)) {
                return;
            }
            for p in ev.paths {
                let ext = p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
                if !IGNORED_EXT.contains(&ext.as_str()) {
                    let _ = tx.send(Msg::Changed(p));
                }
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!(error = %e, "无法创建文件夹监听");
                return;
            }
        };
        let mut ok = Vec::new();
        for f in folders {
            match w.watch(&f, RecursiveMode::Recursive) {
                Ok(()) => ok.push(f),
                Err(e) => tracing::warn!(path = %f.display(), error = %e, "无法监听文件夹"),
            }
        }
        tracing::info!(count = ok.len(), "文件夹监听已更新");
        *self.roots.lock() = ok;
        // 旧的监听器随替换而释放
        *self.watcher.lock() = Some(w);
    }
}

fn is_special(p: &Path) -> bool {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| SPECIAL.contains(&n.as_str()))
}

/// 变化的路径 → 要扫描的目标
fn targets(roots: &[PathBuf], changed: BTreeSet<PathBuf>) -> Vec<ScanTarget> {
    let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for p in changed {
        let Some(root) = roots.iter().filter(|r| p.starts_with(r)).max_by_key(|r| r.as_os_str().len()) else { continue };
        // 新建的文件夹本身就是影片文件夹；其余情况取所在目录
        let mut d = if p.is_dir() && p != *root { p.clone() } else { p.parent().map(Path::to_path_buf).unwrap_or_else(|| root.clone()) };
        while is_special(&d) && d != *root {
            d = d.parent().map(Path::to_path_buf).unwrap_or_else(|| root.clone());
        }
        if !d.starts_with(root) {
            d = root.clone();
        }
        dirs.insert(d);
    }
    // 去掉被其他目标包含的目录
    let list: Vec<PathBuf> = dirs.iter().cloned().collect();
    let kept: Vec<PathBuf> = list.iter().filter(|d| !list.iter().any(|o| o != *d && d.starts_with(o))).cloned().collect();
    kept.into_iter().map(|d| ScanTarget::Path(d.to_string_lossy().into_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_changes_to_movie_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let movie = root.join("Alien (1979)");
        std::fs::create_dir_all(movie.join("extrafanart")).unwrap();
        let changed: BTreeSet<PathBuf> = [
            movie.join("Alien.mkv"),
            movie.join("extrafanart").join("1.jpg"),
            root.join("Other (2000)").join("x.mkv"),
            root.join("Other (2000)").join("sub").join("y.mkv"),
        ]
        .into_iter()
        .collect();
        let t = targets(&[root.clone()], changed);
        let paths: Vec<String> = t
            .into_iter()
            .map(|x| match x {
                ScanTarget::Path(p) => p,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(paths, vec![movie.to_string_lossy().to_string(), root.join("Other (2000)").to_string_lossy().to_string()]);
    }
}
