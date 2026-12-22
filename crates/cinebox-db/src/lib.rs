//! Cinebox 数据库层：SQLite（WAL），一个写连接 + 若干读连接。
//!
//! 结构说明见 docs/04-数据模型.md。迁移文件位于 `migrations/`，只增不改。

mod disk;
mod edit;
mod filter;
mod highlights;
mod import;
mod manage;
mod meta;
mod models;
mod plaza;
mod probe;
mod query;
mod scrape;
mod search;
mod tasks;
mod text;
mod tools;
mod userdata;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::{Mutex, MutexGuard};
use rusqlite::Connection;

pub use disk::{folder_accessible, DiskOfflineResult, DiskRestoreResult};
pub use edit::MoviePatch;
pub use manage::{Owner, PersonPatch};
pub use meta::MovieMetaSnapshot;
pub use filter::{Filter, FilterCond, Sort, SortDir, SortField};
pub use import::{
    ArtworkIn, CreditIn, ExtraIn, FileIn, ImportOutcome, ImportStats, Importer, MovieImport, MovieMeta,
    NfoUserData, StreamIn,
};
pub use models::*;
pub use probe::ProbeResult;
pub use scrape::{ManagedImage, ScrapeApply, ScrapeTarget, ScrapedCredit, ScraperRow};
pub use tasks::{NewTask, TaskRecord, TASK_CANCELLED, TASK_FAILED, TASK_QUEUED, TASK_RUNNING, TASK_SUCCEEDED};
pub use text::{pinyin_full, pinyin_search_terms};
pub use tools::{ArtworkRefs, DedupCandidate, HardDeleteResult, MovieDeleteFile, MovieDeleteTarget};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("数据库错误：{0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("JSON 错误：{0}")]
    Json(#[from] serde_json::Error),
    #[error("IO 错误：{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("找不到：{0}")]
    NotFound(String),
}

/// 迁移脚本，下标 + 1 = 目标 user_version
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_init.sql"),
    include_str!("../migrations/002_identity_enable_alias.sql"),
    include_str!("../migrations/003_artwork_hidden_undo.sql"),
    include_str!("../migrations/004_scrapers.sql"),
    include_str!("../migrations/005_repair_managed_artwork.sql"),
    include_str!("../migrations/006_item_removed.sql"),
    include_str!("../migrations/007_task_center.sql"),
    include_str!("../migrations/008_item_highlights.sql"),
    include_str!("../migrations/009_library_removed.sql"),
    include_str!("../migrations/010_dvd_cover.sql"),
    include_str!("../migrations/011_entity_favorite.sql"),
    include_str!("../migrations/012_library_folder_disk_offline.sql"),
    include_str!("../migrations/013_item_external_id_non_unique.sql"),
];

pub struct Db {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
}

impl Db {
    /// 打开（必要时创建）数据库并执行迁移。迁移前自动把旧库复制到 `backups/`。
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut writer = Connection::open(&path)?;
        configure(&writer)?;
        migrate(&mut writer, &path)?;
        backfill_scrape_names(&writer)?;

        let reader_count = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8);
        let readers = (0..reader_count)
            .map(|_| {
                let c = Connection::open_with_flags(
                    &path,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )?;
                configure(&c)?;
                Ok(Mutex::new(c))
            })
            .collect::<Result<Vec<_>>>()?;

        Ok(Self { path, writer: Mutex::new(writer), readers, next_reader: AtomicUsize::new(0) })
    }

    /// 内存库，测试用
    pub fn open_in_memory() -> Result<Self> {
        let mut writer = Connection::open_in_memory()?;
        configure(&writer)?;
        migrate(&mut writer, Path::new(":memory:"))?;
        Ok(Self { path: PathBuf::from(":memory:"), writer: Mutex::new(writer), readers: Vec::new(), next_reader: AtomicUsize::new(0) })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn writer(&self) -> MutexGuard<'_, Connection> {
        self.writer.lock()
    }

    /// 取一个读连接：优先找空闲的，都忙则轮询等待。内存库没有读连接，退回写连接。
    pub fn reader(&self) -> MutexGuard<'_, Connection> {
        if self.readers.is_empty() {
            return self.writer.lock();
        }
        for r in &self.readers {
            if let Some(g) = r.try_lock() {
                return g;
            }
        }
        let i = self.next_reader.fetch_add(1, Ordering::Relaxed) % self.readers.len();
        self.readers[i].lock()
    }
}

fn configure(c: &Connection) -> Result<()> {
    c.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA mmap_size = 268435456;
         PRAGMA cache_size = -32000;
         PRAGMA busy_timeout = 5000;",
    )?;
    rusqlite::vtab::array::load_module(c)?;
    Ok(())
}

fn migrate(c: &mut Connection, path: &Path) -> Result<()> {
    let current: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if current >= MIGRATIONS.len() {
        return Ok(());
    }
    if current > 0 && path.exists() {
        backup(c, path, current)?;
    }
    // 迁移期间关闭外键：重建 artwork 表（修改 type CHECK）时，避免 DROP TABLE 触发
    // item.poster_id 等外键的 ON DELETE SET NULL；提交后统一检查外键完整性。
    c.pragma_update(None, "foreign_keys", "OFF")?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = c.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        tracing::info!(version = i + 1, "数据库迁移完成");
    }
    c.pragma_update(None, "foreign_keys", "ON")?;
    let violations: i64 = c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
    if violations > 0 {
        tracing::warn!(violations, "数据库迁移后发现外键异常");
    }
    Ok(())
}

/// 为没有标识名的影片填入默认值：主视频文件名（不含扩展名）；原盘取影片所在文件夹名
fn backfill_scrape_names(c: &Connection) -> Result<()> {
    let rows: Vec<(i64, Option<String>, Option<String>)> = {
        let mut s = c.prepare(
            "SELECT i.id, (SELECT f.path FROM media_file f WHERE f.item_id = i.id ORDER BY f.is_primary DESC, f.path LIMIT 1), i.folder_path
             FROM item i WHERE i.scrape_name IS NULL",
        )?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        r.collect::<rusqlite::Result<_>>()?
    };
    if rows.is_empty() {
        return Ok(());
    }
    let tx = c.unchecked_transaction()?;
    for (id, file, folder) in rows {
        if let Some(name) = default_scrape_name(file.as_deref(), folder.as_deref()) {
            tx.execute("UPDATE item SET scrape_name = ?2 WHERE id = ?1", rusqlite::params![id, name])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn default_scrape_name(file: Option<&str>, folder: Option<&str>) -> Option<String> {
    let f = Path::new(file?);
    let stem = f.file_stem()?.to_string_lossy().into_owned();
    // 蓝光 / DVD 原盘的入口文件名没有意义，改用影片文件夹名
    let lower = stem.to_lowercase();
    if lower == "index" || lower == "video_ts" {
        return folder.and_then(|d| Path::new(d).file_name()).map(|n| n.to_string_lossy().into_owned());
    }
    Some(stem)
}

fn backup(c: &Connection, path: &Path, version: usize) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new(".")).join("backups");
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("library-v{version}-{}.db", now_ms()));
    c.execute("VACUUM INTO ?1", [dest.to_string_lossy()])?;
    tracing::info!(dest = %dest.display(), "迁移前已备份数据库");
    Ok(())
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Db {
    /// 把当前数据库的一致性快照写到 destination。使用 SQLite `VACUUM INTO`，会自动合并 WAL 中的新数据，
    /// 可以在应用运行期间安全执行。
    pub fn backup_to(&self, destination: &Path) -> Result<()> {
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if destination.exists() {
            return Err(Error::Invalid(format!("备份文件已存在：{}", destination.display())));
        }
        let writer = self.writer.lock();
        writer.execute("VACUUM INTO ?1", [destination.to_string_lossy()])?;
        Ok(())
    }
}

pub(crate) fn new_uid() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_fresh_db() {
        let db = Db::open_in_memory().unwrap();
        let v: i64 = db.writer().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        let genres: i64 = db.writer().query_row("SELECT count(*) FROM genre", [], |r| r.get(0)).unwrap();
        assert!(genres >= 18);
    }

    #[test]
    fn reopen_file_db_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("library.db");
        drop(Db::open(&p).unwrap());
        let db = Db::open(&p).unwrap();
        drop(db.reader());
    }
}
