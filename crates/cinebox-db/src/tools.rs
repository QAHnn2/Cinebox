//! 工具页的数据支持：重复影片候选、图片引用、回收站影片和无用记录清理。

use rusqlite::{params_from_iter, OptionalExtension};
use crate::{Db, Result};

#[derive(Debug, Clone)]
pub struct DedupCandidate {
    pub id: i64,
    pub title: String,
    pub year: Option<i64>,
    pub has_poster: bool,
    pub has_backdrop: bool,
    pub has_metadata: bool,
    pub rating: Option<f64>,
    pub total_size: i64,
    pub online_files: i64,
    pub quick_hash: String,
    /// 主在线视频文件，用于在任务里计算内容指纹
    pub file_path: Option<String>,
    pub file_size: i64,
    pub duration_ms: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub poster_id: Option<i64>,
}

#[derive(Debug, Default)]
pub struct ArtworkRefs {
    /// (artwork id, 托管相对路径)
    pub managed: Vec<(i64, String)>,
    pub all_ids: Vec<i64>,
}

#[derive(Debug, Default)]
pub struct HardDeleteResult {
    pub deleted: usize,
    pub art_ids: Vec<i64>,
    pub managed_paths: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MovieDeleteFile {
    pub path: String,
    /// 所属媒体库文件夹，用于判断文件缺失是否因为磁盘不可访问
    pub folder_path: String,
}

#[derive(Debug, Clone)]
pub struct MovieDeleteTarget {
    pub title: String,
    pub files: Vec<MovieDeleteFile>,
}

fn placeholders(n: usize) -> String {
    std::iter::repeat("?").take(n).collect::<Vec<_>>().join(",")
}

impl Db {
    /// 启用中且未移除的媒体库里的电影，附带去重需要的字段。
    pub fn dedup_candidates(&self) -> Result<Vec<DedupCandidate>> {
        let c = self.reader();
        let mut s = c.prepare(
            "SELECT i.id, i.title, i.year,
                    i.poster_id IS NOT NULL, i.backdrop_id IS NOT NULL, i.metadata_at IS NOT NULL,
                    i.rating, COALESCE(i.total_size, 0), COALESCE(i.online_file_count, 0),
                    COALESCE((
                      SELECT f.quick_hash FROM media_file f
                      WHERE f.item_id = i.id AND f.status = 'online'
                        AND f.quick_hash IS NOT NULL AND f.quick_hash <> ''
                      ORDER BY f.is_primary DESC, f.id LIMIT 1
                    ), ''),
                    (SELECT f.path FROM media_file f
                     WHERE f.item_id = i.id AND f.status = 'online'
                     ORDER BY f.is_primary DESC, f.id LIMIT 1),
                    COALESCE((SELECT f.size FROM media_file f
                     WHERE f.item_id = i.id AND f.status = 'online'
                     ORDER BY f.is_primary DESC, f.id LIMIT 1), 0),
                    (SELECT f.duration_ms FROM media_file f
                     WHERE f.item_id = i.id AND f.status = 'online'
                     ORDER BY f.is_primary DESC, f.id LIMIT 1),
                    (SELECT f.width FROM media_file f
                     WHERE f.item_id = i.id AND f.status = 'online'
                     ORDER BY f.is_primary DESC, f.id LIMIT 1),
                    (SELECT f.height FROM media_file f
                     WHERE f.item_id = i.id AND f.status = 'online'
                     ORDER BY f.is_primary DESC, f.id LIMIT 1),
                    i.poster_id
             FROM item i JOIN library l ON l.id = i.library_id
             WHERE i.kind = 'movie' AND i.removed = 0 AND l.removed = 0 AND l.enabled = 1
             ORDER BY i.id",
        )?;
        let rows = s.query_map([], |r| {
            Ok(DedupCandidate {
                id: r.get(0)?,
                title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                year: r.get(2)?,
                has_poster: r.get::<_, i64>(3)? != 0,
                has_backdrop: r.get::<_, i64>(4)? != 0,
                has_metadata: r.get::<_, i64>(5)? != 0,
                rating: r.get(6)?,
                total_size: r.get(7)?,
                online_files: r.get(8)?,
                quick_hash: r.get(9)?,
                file_path: r.get(10)?,
                file_size: r.get(11)?,
                duration_ms: r.get(12)?,
                width: r.get(13)?,
                height: r.get(14)?,
                poster_id: r.get(15)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 所有托管图片的相对路径和全部 artwork id（用于清理未引用图片和孤儿缩略图）。
    pub fn artwork_refs(&self) -> Result<ArtworkRefs> {
        let c = self.reader();
        let mut s = c.prepare("SELECT id, storage, path FROM artwork")?;
        let mut out = ArtworkRefs::default();
        let rows = s.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?))
        })?;
        for row in rows {
            let (id, storage, path) = row?;
            out.all_ids.push(id);
            if storage == "managed" {
                if let Some(p) = path {
                    if !p.trim().is_empty() {
                        out.managed.push((id, p));
                    }
                }
            }
        }
        Ok(out)
    }

    /// 视频文件位于回收站的电影记录 id。
    pub fn recycle_bin_movie_ids(&self) -> Result<Vec<i64>> {
        let c = self.reader();
        let mut s = c.prepare(
            "SELECT DISTINCT i.id FROM item i
             JOIN media_file f ON f.item_id = i.id
             WHERE i.kind = 'movie' AND LOWER(f.path) LIKE '%$recycle.bin%'
             ORDER BY i.id",
        )?;
        let rows = s.query_map([], |r| r.get::<_, i64>(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 彻底删除前需要的信息：影片标题以及属于它的全部视频文件路径。
    pub fn movie_delete_target(&self, id: i64) -> Result<MovieDeleteTarget> {
        let c = self.reader();
        let title: Option<String> = c
            .query_row("SELECT title FROM item WHERE id = ?1 AND kind = 'movie'", [id], |r| r.get(0))
            .optional()?;
        let Some(title) = title else {
            return Err(crate::Error::NotFound(format!("影片 {id}")));
        };
        let mut s = c.prepare(
            "SELECT f.path, lf.path FROM media_file f
             JOIN library_folder lf ON lf.id = f.folder_id
             WHERE f.item_id = ?1
             ORDER BY f.is_primary DESC, f.id",
        )?;
        let files = s
            .query_map([id], |r| Ok(MovieDeleteFile { path: r.get(0)?, folder_path: r.get(1)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(MovieDeleteTarget { title, files })
    }

    /// 彻底删除影片记录（不动硬盘视频）：同时删除媒体文件记录与搜索索引，
    /// 返回级联删除的图片 id 和托管图片路径，供调用方清理文件与缩略图。
    pub fn hard_delete_items(&self, ids: &[i64]) -> Result<HardDeleteResult> {
        let mut out = HardDeleteResult::default();
        if ids.is_empty() {
            return Ok(out);
        }
        let ph = placeholders(ids.len());
        let mut c = self.writer();
        let tx = c.transaction()?;

        {
            let sql = format!(
                "SELECT id, storage, path FROM artwork WHERE item_id IN ({ph})"
            );
            let mut s = tx.prepare(&sql)?;
            let rows = s.query_map(params_from_iter(ids.iter()), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?))
            })?;
            for row in rows {
                let (aid, storage, path) = row?;
                out.art_ids.push(aid);
                if storage == "managed" {
                    if let Some(p) = path {
                        out.managed_paths.push(p);
                    }
                }
            }
        }

        // 搜索索引没有外键，手动删除
        tx.execute(
            &format!("DELETE FROM search_index WHERE entity = 'item' AND entity_id IN ({ph})"),
            params_from_iter(ids.iter()),
        )?;
        // media_file 在 item 删除时只是 SET NULL，会留下指向回收站的孤儿文件记录，这里一并删掉
        tx.execute(&format!("DELETE FROM media_file WHERE item_id IN ({ph})"), params_from_iter(ids.iter()))?;
        out.deleted = tx.execute(&format!("DELETE FROM item WHERE id IN ({ph})"), params_from_iter(ids.iter()))?;
        tx.commit()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_shape() {
        assert_eq!(placeholders(3), "?,?,?");
    }

    #[test]
    fn tool_queries_and_hard_delete() {
        let db = crate::Db::open_in_memory().unwrap();
        {
            let w = db.writer();
            w.execute_batch(
                "INSERT INTO library (id, name, kind, created_at) VALUES (1, 'L', 'movie', 1);
                 INSERT INTO library_folder (id, library_id, path) VALUES (1, 1, 'C:\\vids');
                 INSERT INTO item (id, uid, kind, library_id, title, added_at, updated_at)
                   VALUES (1, 'a', 'movie', 1, 'Same Title', 1, 1),
                          (2, 'b', 'movie', 1, 'Same Title', 1, 1),
                          (3, 'c', 'movie', 1, 'Other', 1, 1),
                          (4, 'd', 'movie', 1, 'Recycled', 1, 1);
                 INSERT INTO media_file (id, item_id, folder_id, path, rel_path, size, mtime, first_seen_at, last_seen_at, quick_hash)
                   VALUES (1, 1, 1, 'C:\\vids\\1.mp4', '1.mp4', 10, 1, 1, 1, 'hashA'),
                          (2, 2, 1, 'C:\\vids\\2.mp4', '2.mp4', 20, 1, 1, 1, 'hashA'),
                          (3, 3, 1, 'C:\\vids\\3.mp4', '3.mp4', 30, 1, 1, 1, 'hashB'),
                          (4, 4, 1, 'D:\\$RECYCLE.BIN\\4.mp4', '4.mp4', 40, 1, 1, 1, 'hashC');
                 INSERT INTO artwork (id, item_id, type, storage, path, source, created_at)
                   VALUES (1, 4, 'poster', 'managed', 'artwork/ab/x.jpg', 'user', 1);",
            )
            .unwrap();
        }
        let cands = db.dedup_candidates().unwrap();
        assert_eq!(cands.len(), 4);
        assert_eq!(cands.iter().filter(|c| c.quick_hash == "hashA").count(), 2);

        let ids = db.recycle_bin_movie_ids().unwrap();
        assert_eq!(ids, vec![4]);
        let target = db.movie_delete_target(4).unwrap();
        assert_eq!(target.title, "Recycled");
        assert_eq!(target.files.len(), 1);
        assert_eq!(target.files[0].path, "D:\\$RECYCLE.BIN\\4.mp4");
        let refs = db.artwork_refs().unwrap();
        assert_eq!(refs.all_ids, vec![1]);
        assert_eq!(refs.managed.len(), 1);

        let r = db.hard_delete_items(&ids).unwrap();
        assert_eq!(r.deleted, 1);
        assert_eq!(r.art_ids, vec![1]);
        assert_eq!(r.managed_paths, vec!["artwork/ab/x.jpg".to_string()]);
        let left: i64 = db.writer().query_row("SELECT count(*) FROM media_file WHERE item_id = 4", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        let arts: i64 = db.writer().query_row("SELECT count(*) FROM artwork", [], |r| r.get(0)).unwrap();
        assert_eq!(arts, 0);
    }
}