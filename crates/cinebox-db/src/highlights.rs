//! 电影高光时刻：按影片保存若干毫秒时间点，用于内置播放器中快速跳转。

use rusqlite::params;

use crate::{now_ms, Db, Result};

impl Db {
    pub fn list_highlights(&self, item_id: i64) -> Result<Vec<i64>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT time_ms FROM item_highlight WHERE item_id = ?1 ORDER BY time_ms, id",
        )?;
        let rows = s.query_map([item_id], |r| r.get::<_, i64>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 标记一个高光时刻；2 秒内已有标记则不重复添加。
    pub fn mark_highlight(&self, item_id: i64, time_ms: i64) -> Result<(bool, Vec<i64>)> {
        let t = time_ms.max(0);
        let list = self.list_highlights(item_id)?;
        if list.iter().any(|x| (x - t).abs() < 2000) {
            return Ok((false, list));
        }
        self.writer().execute(
            "INSERT INTO item_highlight (item_id, time_ms, created_at) VALUES (?1, ?2, ?3)",
            params![item_id, t, now_ms()],
        )?;
        Ok((true, self.list_highlights(item_id)?))
    }

    /// 移除当前播放位置附近（5 秒内最近）的高光时刻。
    pub fn remove_highlight_near(&self, item_id: i64, time_ms: i64) -> Result<(Option<i64>, Vec<i64>)> {
        let list = self.list_highlights(item_id)?;
        let mut best: Option<(i64, i64)> = None;
        for &t in &list {
            let d = (t - time_ms).abs();
            if d <= 5000 && best.map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, t));
            }
        }
        if let Some((_, t)) = best {
            self.writer()
                .execute("DELETE FROM item_highlight WHERE item_id = ?1 AND time_ms = ?2", params![item_id, t])?;
            Ok((Some(t), self.list_highlights(item_id)?))
        } else {
            Ok((None, list))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_and_remove_highlights() {
        let db = Db::open_in_memory().unwrap();
        // 创建最小媒体库和影片以满足外键
        {
            let c = db.writer();
            c.execute(
                "INSERT INTO library (id, name, kind, created_at) VALUES (1, 'lib', 'movie', 0)",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO item (id, uid, kind, library_id, title, added_at, updated_at)
                 VALUES (1, 'u1', 'movie', 1, 'film', 0, 0)",
                [],
            )
            .unwrap();
        }
        let (ok, list) = db.mark_highlight(1, 60_000).unwrap();
        assert!(ok);
        assert_eq!(list, vec![60_000]);
        // 2 秒内不重复
        assert!(!db.mark_highlight(1, 61_000).unwrap().0);
        assert!(db.mark_highlight(1, 90_000).unwrap().0);
        // 移除 5 秒内最近的
        let (removed, list) = db.remove_highlight_near(1, 63_000).unwrap();
        assert_eq!(removed, Some(60_000));
        assert_eq!(list, vec![90_000]);
        // 附近没有时不删除
        let (removed, list) = db.remove_highlight_near(1, 10_000).unwrap();
        assert_eq!(removed, None);
        assert_eq!(list, vec![90_000]);
    }
}