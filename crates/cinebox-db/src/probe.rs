//! ffprobe 读到的技术信息入库。

use rusqlite::params;

use crate::{Db, Result, StreamIn};

/// ffprobe 解析结果
#[derive(Debug, Clone, Default)]
pub struct ProbeResult {
    pub container: Option<String>,
    pub duration_ms: Option<i64>,
    pub bitrate: Option<i64>,
    pub video_codec: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub frame_rate: Option<f64>,
    pub hdr_format: Option<String>,
    /// 内嵌的音轨与字幕（外挂字幕不在这里，保持扫描时的记录）
    pub streams: Vec<StreamIn>,
}

impl Db {
    pub fn file_duration(&self, file_id: i64) -> Result<Option<i64>> {
        Ok(self.reader().query_row("SELECT duration_ms FROM media_file WHERE id = ?1", [file_id], |r| r.get(0))?)
    }

    /// 待读取技术信息的文件：在线、非空、尚未读取或上次跳过
    pub fn pending_probes(&self, limit: i64) -> Result<Vec<(i64, String)>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT id, path FROM media_file
             WHERE status = 'online' AND size > 0 AND probe_state IN ('pending', 'skipped') AND item_id IS NOT NULL
             ORDER BY is_primary DESC, id LIMIT ?1",
        )?;
        let r = s.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(r.collect::<rusqlite::Result<_>>()?)
    }

    pub fn pending_probe_count(&self) -> Result<i64> {
        Ok(self.reader().query_row(
            "SELECT count(*) FROM media_file
             WHERE status = 'online' AND size > 0 AND probe_state IN ('pending', 'skipped') AND item_id IS NOT NULL",
            [],
            |r| r.get(0),
        )?)
    }

    /// 写入一批结果。Err 表示读取失败（文件损坏、格式不支持），标记为 failed 不再重试。
    pub fn save_probes(&self, results: &[(i64, std::result::Result<ProbeResult, String>)]) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut items = Vec::new();
        for (fid, r) in results {
            match r {
                Ok(p) => {
                    tx.prepare_cached(
                        "UPDATE media_file SET container = coalesce(?2, container), duration_ms = ?3, bitrate = ?4,
                           video_codec = ?5, width = ?6, height = ?7, frame_rate = ?8, hdr_format = ?9, probe_state = 'ok'
                         WHERE id = ?1",
                    )?
                    .execute(params![fid, p.container, p.duration_ms, p.bitrate, p.video_codec, p.width, p.height, p.frame_rate, p.hdr_format])?;
                    tx.prepare_cached("DELETE FROM media_stream WHERE file_id = ?1 AND external_path IS NULL")?.execute([fid])?;
                    for (i, s) in p.streams.iter().enumerate() {
                        tx.prepare_cached(
                            "INSERT INTO media_stream (file_id, stream_index, type, codec, language, title, channels, is_forced)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        )?
                        .execute(params![fid, i as i64, s.kind, s.codec, s.language, s.title, s.channels, s.is_forced])?;
                    }
                }
                Err(e) => {
                    tracing::debug!(file = fid, error = %e, "读取技术信息失败");
                    tx.prepare_cached("UPDATE media_file SET probe_state = 'failed' WHERE id = ?1")?.execute([fid])?;
                }
            }
            if let Some(item) = tx
                .prepare_cached("SELECT item_id FROM media_file WHERE id = ?1")?
                .query_row([fid], |r| r.get::<_, Option<i64>>(0))?
            {
                items.push(item);
            }
        }
        items.sort_unstable();
        items.dedup();
        for item in items {
            // 冗余字段：最高分辨率、HDR；时长缺失（且用户没改过）时用实际时长补上
            tx.prepare_cached(
                "UPDATE item SET
                   best_video_height = (SELECT max(height) FROM media_file WHERE item_id = ?1 AND status = 'online'),
                   hdr_format = (SELECT hdr_format FROM media_file WHERE item_id = ?1 AND status = 'online' AND hdr_format IS NOT NULL
                                 ORDER BY height DESC LIMIT 1),
                   runtime_min = CASE WHEN runtime_min IS NULL AND locked_fields NOT LIKE '%\"runtime\"%'
                                      THEN (SELECT max(1, CAST(round(max(duration_ms) / 60000.0) AS INTEGER)) FROM media_file
                                            WHERE item_id = ?1 AND part_number IS NULL AND duration_ms > 0)
                                      ELSE runtime_min END
                 WHERE id = ?1",
            )?
            .execute([item])?;
        }
        tx.commit()?;
        Ok(())
    }
}
