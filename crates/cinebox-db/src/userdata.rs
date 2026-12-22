//! 个人数据：看过、收藏、评分、播放记录。

use rusqlite::params;

use crate::{now_ms, Db, Result};

impl Db {
    fn ensure_user_data(c: &rusqlite::Connection, item_id: i64) -> Result<()> {
        c.prepare_cached("INSERT OR IGNORE INTO user_data (item_id, updated_at) VALUES (?1, ?2)")?.execute(params![item_id, now_ms()])?;
        Ok(())
    }

    pub fn set_played(&self, item_ids: &[i64], played: bool) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        for id in item_ids {
            Self::ensure_user_data(&tx, *id)?;
            tx.prepare_cached(
                "UPDATE user_data SET played = ?2, position_ms = CASE WHEN ?2 THEN NULL ELSE position_ms END,
                   play_count = CASE WHEN ?2 AND play_count = 0 THEN 1 WHEN NOT ?2 THEN 0 ELSE play_count END,
                   updated_at = ?3
                 WHERE item_id = ?1",
            )?
            .execute(params![id, played, now_ms()])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_favorite(&self, item_ids: &[i64], favorite: bool) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        for id in item_ids {
            Self::ensure_user_data(&tx, *id)?;
            tx.prepare_cached("UPDATE user_data SET favorite = ?2, updated_at = ?3 WHERE item_id = ?1")?
                .execute(params![id, favorite, now_ms()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 个人评分，0–10，步进 0.5；None 表示清除
    pub fn set_user_rating(&self, item_id: i64, rating: Option<f64>) -> Result<()> {
        let rating = rating.map(|r| (r.clamp(0.0, 10.0) * 2.0).round() / 2.0);
        let c = self.writer();
        Self::ensure_user_data(&c, item_id)?;
        c.execute("UPDATE user_data SET user_rating = ?2, updated_at = ?3 WHERE item_id = ?1", params![item_id, rating, now_ms()])?;
        Ok(())
    }

    /// 记录一次播放。外部播放器无法回报进度，调用播放器即计为看过一次。
    pub fn record_play(&self, item_id: i64, file_id: Option<i64>, player: &str) -> Result<()> {
        let now = now_ms();
        let mut c = self.writer();
        let tx = c.transaction()?;
        Self::ensure_user_data(&tx, item_id)?;
        tx.execute(
            "INSERT INTO play_history (item_id, file_id, player, started_at) VALUES (?1, ?2, ?3, ?4)",
            params![item_id, file_id, player, now],
        )?;
        tx.execute(
            "UPDATE user_data SET play_count = play_count + 1, last_played_at = ?2, played = 1, updated_at = ?2 WHERE item_id = ?1",
            params![item_id, now],
        )?;
        tx.commit()?;
        Ok(())
    }
}
