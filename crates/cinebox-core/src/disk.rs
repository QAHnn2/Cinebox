//! 媒体库磁盘可访问性后台任务。
//!
//! 每隔几秒检查启用中的媒体库文件夹是否可访问（BitLocker 未解锁、移动硬盘未接入、
//! 网络共享断开等都会导致不可访问）：
//! - 不可访问：把该文件夹下的在线媒体文件标记为 missing，影片卡片显示离线；
//! - 恢复可访问：把真实存在的文件恢复为在线，并立即触发该媒体库的增量扫描，刷新监听。
//!
//! 只有状态真的发生变化时才写任务中心记录和通知前端，避免轮询刷屏。

use std::collections::{BTreeSet, HashMap};

use cinebox_db::{folder_accessible, NewTask, TASK_SUCCEEDED};
use serde::Serialize;
use serde_json::json;

use crate::jobs::ScanTarget;
use crate::App;

const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiskChange {
    library_id: i64,
    library: String,
    path: String,
    /// offline / online
    action: &'static str,
    files: u64,
    items: u64,
    #[serde(skip_serializing_if = "is_zero")]
    still_missing: u64,
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

impl App {
    /// 启动后台磁盘检测线程。线程只持有 App 的弱引用，App 关闭后自动退出。
    pub(crate) fn start_disk_monitor(self: &std::sync::Arc<Self>) {
        let weak = std::sync::Arc::downgrade(self);
        if let Err(e) = std::thread::Builder::new().name("cinebox-disk".into()).spawn(move || loop {
            let Some(app) = weak.upgrade() else { break };
            // 单次巡检异常（例如磁盘驱动短暂 I/O 错误或意外 panic）不能让整个后台巡检线程退出
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.check_library_disks())) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tracing::warn!(error = %e, "检测媒体库磁盘状态失败"),
                Err(_) => tracing::error!("检测媒体库磁盘状态时发生异常，下一轮继续"),
            }
            drop(app);
            std::thread::sleep(CHECK_INTERVAL);
        }) {
            tracing::warn!(error = %e, "无法启动媒体库磁盘检测线程");
        }
    }

    /// 检查一次所有启用媒体库的文件夹是否可访问，并同步影片离线状态。
    /// 也可以由 RPC / 测试手动调用。
    pub fn check_library_disks(&self) -> crate::Result<()> {
        let folders = self.db.library_folders(None)?;
        if !folders.is_empty() {
            let lib_names: HashMap<i64, String> = self.db.libraries()?.into_iter().map(|l| (l.id, l.name)).collect();
            let mut changes: Vec<DiskChange> = Vec::new();
            let mut restored_libs: BTreeSet<i64> = BTreeSet::new();

            for (folder_id, lib_id, path) in folders {
                let library = lib_names.get(&lib_id).cloned().unwrap_or_else(|| format!("媒体库 {lib_id}"));
                if folder_accessible(&path) {
                    let r = self.db.restore_folder_disk_online(folder_id)?;
                    if r.was_offline {
                        restored_libs.insert(lib_id);
                        changes.push(DiskChange {
                            library_id: lib_id,
                            library,
                            path,
                            action: "online",
                            files: r.files,
                            items: r.items,
                            still_missing: r.still_missing,
                        });
                    }
                } else {
                    let r = self.db.mark_folder_disk_offline(folder_id)?;
                    if r.changed {
                        changes.push(DiskChange {
                            library_id: lib_id,
                            library,
                            path,
                            action: "offline",
                            files: r.files,
                            items: r.items,
                            still_missing: 0,
                        });
                    }
                }
            }

            if !changes.is_empty() {
                if changes.iter().any(|c| c.action == "offline") {
                    // 磁盘不可访问时立刻丢弃该盘上的旧监听句柄，等恢复后再重建
                    self.refresh_watches();
                }
                if !restored_libs.is_empty() {
                    // 盘符恢复后重新挂上文件夹监听，并扫描一次以发现锁定期间新增/删除/改名的文件
                    self.refresh_watches();
                    for lib_id in &restored_libs {
                        self.jobs.request_scan(ScanTarget::Library(*lib_id));
                    }
                }

                let mut parts: Vec<String> = Vec::new();
                for c in &changes {
                    if c.action == "offline" {
                        parts.push(format!("“{}”磁盘不可访问，{} 个文件已标记离线（{} 部电影）", c.library, c.files, c.items));
                    } else {
                        let extra = if c.still_missing > 0 { format!("，{} 个文件确认缺失", c.still_missing) } else { String::new() };
                        parts.push(format!("“{}”磁盘已恢复，{} 个文件恢复在线（{} 部电影）{}", c.library, c.files, c.items, extra));
                    }
                }
                if !restored_libs.is_empty() {
                    parts.push("已开始重新扫描恢复的媒体库".into());
                }
                let message = parts.join("；");
                tracing::info!(%message, "媒体库磁盘状态变化");

                let meta = json!({ "changes": changes });
                match self.db.create_task(&NewTask {
                    kind: "disk".into(),
                    category: "library".into(),
                    title: "检测媒体库磁盘".into(),
                    phase: String::new(),
                    message: None,
                    total: 0,
                    cancellable: false,
                    meta,
                    instant: Some((TASK_SUCCEEDED, Some(message))),
                }) {
                    Ok(_) => self.jobs.emit_tasks(),
                    Err(e) => tracing::warn!(error = %e, "写入磁盘检测任务记录失败"),
                }
                self.jobs.emit_library_changed("disk-check");
            }
        }
        // 每轮巡检也检查已配置自动解锁的 BitLocker 磁盘，收集待解锁列表
        self.check_bitlocker_pending()?;
        Ok(())
    }
}