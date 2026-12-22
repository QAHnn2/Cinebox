//! 媒体库所在磁盘的可访问性检测。
//!
//! 有些媒体库位于 BitLocker 加密盘或移动硬盘上：磁盘未解锁 / 未接入时，
//! 库文件夹无法读取，但数据库里的影片原本仍被当成在线。后台任务会定期调用这里：
//! - 文件夹不可访问：把该文件夹下仍在线的媒体文件标为 `missing` 并重算影片统计，
//!   影片卡片因此显示为离线；同时记录 `library_folder.disk_offline = 1`；
//! - 文件夹恢复可访问：磁盘恢复后只把磁盘上确实存在的文件恢复为在线，并清除标记，
//!   调用方随后会触发一次增量扫描来对账。

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, OptionalExtension, Transaction};
use serde::Serialize;

use crate::{now_ms, Db, Result};

/// 文件夹是否可访问。比单纯 `is_dir()` 更可靠：BitLocker 锁定 / 网络共享断开 /
/// 权限不足时 `read_dir` 会失败，即使盘符仍然存在。
pub fn folder_accessible(path: &str) -> bool {
    let p = Path::new(path);
    p.is_dir() && std::fs::read_dir(p).is_ok()
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskOfflineResult {
    /// 本次是否从“在线”切换到“离线”（之前已经是离线的不会重复算）
    pub changed: bool,
    pub files: u64,
    pub items: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskRestoreResult {
    /// 该文件夹之前是否被标记为磁盘离线
    pub was_offline: bool,
    pub files: u64,
    pub items: u64,
    pub still_missing: u64,
}

/// 重算影片卡片的冗余字段（在线文件数、最高分辨率、HDR、总大小）。
pub(crate) fn refresh_item_stats(tx: &Transaction, item_id: i64) -> Result<()> {
    tx.prepare_cached(
        "UPDATE item SET
           best_video_height = (SELECT max(height) FROM media_file WHERE item_id = ?1 AND status = 'online'),
           hdr_format = (SELECT hdr_format FROM media_file WHERE item_id = ?1 AND status = 'online' AND hdr_format IS NOT NULL
                         ORDER BY height DESC LIMIT 1),
           total_size = (SELECT coalesce(sum(size), 0) FROM media_file WHERE item_id = ?1),
           online_file_count = (SELECT count(*) FROM media_file WHERE item_id = ?1 AND status = 'online')
         WHERE id = ?1",
    )?
    .execute([item_id])?;
    Ok(())
}

impl Db {
    /// 文件夹不可访问：把该文件夹下所有在线文件标为 missing，并把所属文件夹记为磁盘离线。
    pub fn mark_folder_disk_offline(&self, folder_id: i64) -> Result<DiskOfflineResult> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let was_offline = tx
            .query_row("SELECT disk_offline FROM library_folder WHERE id = ?1", [folder_id], |r| r.get::<_, i64>(0))
            .optional()?
            .map(|v| v != 0)
            .unwrap_or(false);
        if !was_offline {
            tx.execute("UPDATE library_folder SET disk_offline = 1 WHERE id = ?1", [folder_id])?;
        }

        let mut affected: HashSet<i64> = HashSet::new();
        let mut files = 0u64;
        {
            let mut s = tx.prepare(
                "UPDATE media_file SET status = 'missing'
                 WHERE folder_id = ?1 AND status = 'online'
                 RETURNING item_id",
            )?;
            let mut rows = s.query([folder_id])?;
            while let Some(row) = rows.next()? {
                files += 1;
                if let Some(item_id) = row.get::<_, Option<i64>>(0)? {
                    affected.insert(item_id);
                }
            }
        }
        for &item_id in &affected {
            refresh_item_stats(&tx, item_id)?;
        }
        tx.commit()?;
        Ok(DiskOfflineResult { changed: !was_offline || files > 0, files, items: affected.len() as u64 })
    }

    /// 文件夹恢复可访问：若之前被标记为磁盘离线，检查缺失文件是否真实存在，
    /// 存在则恢复为在线；之后调用方应触发扫描处理新增 / 改名等情况。
    pub fn restore_folder_disk_online(&self, folder_id: i64) -> Result<DiskRestoreResult> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let was_offline = tx
            .query_row("SELECT disk_offline FROM library_folder WHERE id = ?1", [folder_id], |r| r.get::<_, i64>(0))
            .optional()?
            .map(|v| v != 0)
            .unwrap_or(false);
        if !was_offline {
            return Ok(DiskRestoreResult::default());
        }

        let candidates: Vec<(i64, String, Option<i64>)> = {
            let mut s = tx.prepare("SELECT id, path, item_id FROM media_file WHERE folder_id = ?1 AND status = 'missing'")?;
            let rows = s.query_map([folder_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let now = now_ms();
        let mut affected: HashSet<i64> = HashSet::new();
        let mut files = 0u64;
        let mut still_missing = 0u64;
        for (file_id, path, item_id) in candidates {
            if Path::new(&path).is_file() {
                tx.execute("UPDATE media_file SET status = 'online', last_seen_at = ?2 WHERE id = ?1", params![file_id, now])?;
                files += 1;
                if let Some(item_id) = item_id {
                    affected.insert(item_id);
                }
            } else {
                still_missing += 1;
            }
        }
        tx.execute("UPDATE library_folder SET disk_offline = 0 WHERE id = ?1", [folder_id])?;
        for &item_id in &affected {
            refresh_item_stats(&tx, item_id)?;
        }
        tx.commit()?;
        Ok(DiskRestoreResult { was_offline: true, files, items: affected.len() as u64, still_missing })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(db: &Db, dir: &Path) -> (i64, i64, i64) {
        let now = 1_000i64;
        {
            let c = db.writer();
            c.execute("INSERT INTO library (id, name, kind, created_at) VALUES (1, '测试库', 'movie', ?1)", [now]).unwrap();
            let folder_id = {
                c.execute("INSERT INTO library_folder (id, library_id, path, last_scan_at) VALUES (1, 1, ?1, ?2)", params![dir.to_string_lossy(), now]).unwrap();
                1i64
            };
            c.execute(
                "INSERT INTO item (id, uid, kind, library_id, title, added_at, updated_at, online_file_count, best_video_height)
                 VALUES (1, 'uid-1', 'movie', 1, '电影', ?1, ?1, 1, 1080)",
                [now],
            )
            .unwrap();
            let file = dir.join("movie.mkv");
            std::fs::write(&file, b"video").unwrap();
            c.execute(
                "INSERT INTO media_file (id, item_id, folder_id, path, rel_path, size, mtime, status, height, first_seen_at, last_seen_at)
                 VALUES (1, 1, 1, ?1, 'movie.mkv', 5, ?2, 'online', 1080, ?2, ?2)",
                params![file.to_string_lossy(), now],
            )
            .unwrap();
            (1, folder_id, 1)
        }
    }

    #[test]
    fn disk_offline_and_restore_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();
        let (item_id, folder_id, _) = setup(&db, dir.path());

        let r = db.mark_folder_disk_offline(folder_id).unwrap();
        assert!(r.changed);
        assert_eq!((r.files, r.items), (1, 1));
        let (online, status): (i64, String) = db
            .writer()
            .query_row(
                "SELECT i.online_file_count, f.status FROM item i JOIN media_file f ON f.item_id = i.id WHERE i.id = ?1",
                [item_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((online, status.as_str()), (0, "missing"));
        // 幂等：再次标记不会重复统计
        let again = db.mark_folder_disk_offline(folder_id).unwrap();
        assert!(!again.changed);
        assert_eq!(again.files, 0);

        let restored = db.restore_folder_disk_online(folder_id).unwrap();
        assert!(restored.was_offline);
        assert_eq!((restored.files, restored.items, restored.still_missing), (1, 1, 0));
        let (online, height): (i64, Option<i64>) = db
            .writer()
            .query_row("SELECT online_file_count, best_video_height FROM item WHERE id = ?1", [item_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((online, height), (1, Some(1080)));
    }

    #[test]
    fn restore_keeps_really_deleted_files_missing() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();
        let (item_id, folder_id, _) = setup(&db, dir.path());
        db.mark_folder_disk_offline(folder_id).unwrap();
        std::fs::remove_file(dir.path().join("movie.mkv")).unwrap();
        let restored = db.restore_folder_disk_online(folder_id).unwrap();
        assert_eq!((restored.files, restored.still_missing), (0, 1));
        let online: i64 = db.writer().query_row("SELECT online_file_count FROM item WHERE id = ?1", [item_id], |r| r.get(0)).unwrap();
        assert_eq!(online, 0);
    }
}