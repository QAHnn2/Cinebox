//! 任务中心：抽象的任务记录存储。
//!
//! 批量任务（扫描、刮削、读技术信息、图片处理）与普通操作任务（重命名、移除、批量编辑等）
//! 都写入同一张 task 表，通过 kind / category 区分；进度用 done/total 估算百分比，
//! 无法估算时 percent 为 NULL，由前端显示不确定进度。

use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use serde_json::{json, Value};

use crate::{now_ms, Db, Result};

pub const TASK_RUNNING: &str = "running";
pub const TASK_QUEUED: &str = "queued";
pub const TASK_SUCCEEDED: &str = "succeeded";
pub const TASK_FAILED: &str = "failed";
pub const TASK_CANCELLED: &str = "cancelled";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub id: i64,
    pub kind: String,
    pub category: String,
    pub title: String,
    pub status: String,
    pub phase: String,
    pub message: Option<String>,
    pub done: u64,
    pub total: u64,
    pub percent: Option<f64>,
    pub cancellable: bool,
    pub error: Option<String>,
    pub meta: Value,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewTask {
    pub kind: String,
    pub category: String,
    pub title: String,
    pub phase: String,
    pub message: Option<String>,
    pub total: u64,
    pub cancellable: bool,
    pub meta: Value,
    /// 直接完成（普通一次性任务）
    pub instant: Option<(&'static str, Option<String>)>,
}

impl NewTask {
    pub fn batch(kind: &str, category: &str, title: &str, total: u64, cancellable: bool, meta: Value) -> Self {
        Self {
            kind: kind.into(),
            category: category.into(),
            title: title.into(),
            phase: "准备中".into(),
            message: None,
            total,
            cancellable,
            meta,
            instant: None,
        }
    }

    pub fn quick(kind: &str, category: &str, title: &str, meta: Value) -> Self {
        Self {
            kind: kind.into(),
            category: category.into(),
            title: title.into(),
            phase: "".into(),
            message: None,
            total: 0,
            cancellable: false,
            meta,
            instant: None,
        }
    }
}

fn calc_percent(done: u64, total: u64) -> Option<f64> {
    if total > 0 {
        Some((done as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
    } else {
        None
    }
}

const COLS: &str = "id, kind, category, title, status, phase, message, done, total, percent, cancellable, error, meta, created_at, started_at, finished_at, updated_at";

fn task_from_row(r: &Row) -> rusqlite::Result<TaskRecord> {
    let meta: String = r.get(12)?;
    Ok(TaskRecord {
        id: r.get(0)?,
        kind: r.get(1)?,
        category: r.get(2)?,
        title: r.get(3)?,
        status: r.get(4)?,
        phase: r.get(5)?,
        message: r.get(6)?,
        done: r.get::<_, i64>(7)?.max(0) as u64,
        total: r.get::<_, i64>(8)?.max(0) as u64,
        percent: r.get(9)?,
        cancellable: r.get::<_, i64>(10)? != 0,
        error: r.get(11)?,
        meta: serde_json::from_str(&meta).unwrap_or(json!({})),
        created_at: r.get(13)?,
        started_at: r.get(14)?,
        finished_at: r.get(15)?,
        updated_at: r.get(16)?,
    })
}

impl Db {
    /// 新建任务记录，返回任务 id
    pub fn create_task(&self, t: &NewTask) -> Result<i64> {
        let now = now_ms();
        let (status, phase, message, done, total, percent, started_at, finished_at, error): (&str, &str, Option<String>, u64, u64, Option<f64>, Option<i64>, Option<i64>, Option<String>) = match &t.instant {
            Some((status, msg)) => (
                *status,
                if *status == TASK_SUCCEEDED { "已完成" } else if *status == TASK_FAILED { "失败" } else { "" },
                msg.clone(),
                if *status == TASK_SUCCEEDED { 1u64 } else { 0u64 },
                0u64,
                if *status == TASK_SUCCEEDED { Some(100.0f64) } else { None },
                Some(now),
                Some(now),
                if *status == TASK_FAILED { msg.clone() } else { None },
            ),
            None => (if t.total > 0 { TASK_QUEUED } else { TASK_RUNNING }, t.phase.as_str(), t.message.clone(), 0u64, t.total, None, Some(now), None, None),
        };
        let mut c = self.writer();
        let tx = c.transaction()?;
        tx.execute(
            "INSERT INTO task (kind, category, title, status, phase, message, done, total, percent, cancellable, error, meta, created_at, started_at, finished_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?13)",
            params![
                t.kind,
                t.category,
                t.title,
                status,
                phase,
                message,
                done as i64,
                total as i64,
                percent,
                t.cancellable as i64,
                error,
                serde_json::to_string(&t.meta)?,
                now,
                started_at,
                finished_at,
            ],
        )?;
        let id = tx.last_insert_rowid();
        // 只保留最近 300 条历史，避免无限增长
        tx.execute(
            "DELETE FROM task WHERE status NOT IN ('queued','running') AND id NOT IN (
               SELECT id FROM task ORDER BY created_at DESC, id DESC LIMIT 300
             )",
            [],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// 更新运行中的任务进度。phase/message 为 None 表示保持原值。
    #[allow(clippy::too_many_arguments)]
    pub fn update_task_progress(
        &self,
        id: i64,
        phase: Option<&str>,
        message: Option<&str>,
        done: Option<u64>,
        total: Option<u64>,
    ) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let cur: Option<(i64, i64)> = tx
            .query_row("SELECT done, total FROM task WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((cur_done, cur_total)) = cur else {
            tx.commit()?;
            return Ok(());
        };
        let nd = done.unwrap_or(cur_done.max(0) as u64);
        let nt = total.unwrap_or(cur_total.max(0) as u64).max(nd);
        let percent = calc_percent(nd, nt);
        tx.execute(
            "UPDATE task SET status = 'running', phase = coalesce(?2, phase), message = coalesce(?3, message),
                    done = ?4, total = ?5, percent = ?6, updated_at = ?7
             WHERE id = ?1 AND status IN ('queued','running')",
            params![id, phase, message, nd as i64, nt as i64, percent, now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 结束任务。status 为 succeeded / failed / cancelled。
    pub fn finish_task(
        &self,
        id: i64,
        status: &str,
        phase: &str,
        message: Option<&str>,
        error: Option<&str>,
        done: Option<u64>,
        total: Option<u64>,
    ) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let cur: Option<(i64, i64)> = tx
            .query_row("SELECT done, total FROM task WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((cur_done, cur_total)) = cur else {
            tx.commit()?;
            return Ok(());
        };
        let nd = done.unwrap_or(cur_done.max(0) as u64);
        let nt = total.unwrap_or(cur_total.max(0) as u64).max(nd);
        let percent = if status == TASK_SUCCEEDED {
            if nt > 0 { Some(100.0) } else { Some(100.0) }
        } else {
            calc_percent(nd, nt)
        };
        let now = now_ms();
        tx.execute(
            "UPDATE task SET status = ?2, phase = ?3, message = coalesce(?4, message), error = ?5,
                    done = ?6, total = ?7, percent = ?8, finished_at = ?9, updated_at = ?9
             WHERE id = ?1 AND status IN ('queued','running')",
            params![id, status, phase, message, error, nd as i64, nt as i64, percent, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 标记应用退出时遗留的运行中任务为失败（中断）
    pub fn fail_interrupted_tasks(&self) -> Result<usize> {
        let now = now_ms();
        let n = self.writer().execute(
            "UPDATE task SET status = 'failed', phase = '已中断', error = '应用退出时任务尚未完成', finished_at = ?1, updated_at = ?1
             WHERE status IN ('queued','running')",
            [now],
        )?;
        Ok(n)
    }

    pub fn list_tasks(&self, limit: i64) -> Result<Vec<TaskRecord>> {
        let c = self.reader();
        let mut s = c.prepare_cached(&format!("SELECT {COLS} FROM task ORDER BY created_at DESC, id DESC LIMIT ?1"))?;
        let rows = s.query_map([limit.clamp(1, 500)], task_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_task(&self, id: i64) -> Result<Option<TaskRecord>> {
        let c = self.reader();
        Ok(c.query_row(&format!("SELECT {COLS} FROM task WHERE id = ?1"), [id], task_from_row).optional()?)
    }

    /// 清空已结束的历史任务，运行中的保留
    pub fn clear_finished_tasks(&self) -> Result<usize> {
        let n = self.writer().execute("DELETE FROM task WHERE status NOT IN ('queued','running')", [])?;
        Ok(n)
    }
}