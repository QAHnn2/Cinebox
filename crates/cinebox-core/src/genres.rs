//! 电影类型目录：启用媒体库中所有类型去重后的列表（带影片数量）。
//!
//! 结果缓存到数据目录的 `cache/genres.json`：下次启动先直接读文件秒开，
//! 同时后台立即刷新并每隔 5 分钟、扫描/刮削完成后刷新一次。

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::EventSink;
use cinebox_db::{now_ms, Db};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenreItem {
    pub value: String,
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GenreCatalog {
    pub generated_at: i64,
    pub genres: Vec<GenreItem>,
}

pub struct GenreCache {
    db: Arc<Db>,
    path: PathBuf,
    inner: RwLock<GenreCatalog>,
}

impl GenreCache {
    /// 启动时加载文件缓存（没有或损坏则为空目录，等后台刷新补齐）
    pub fn load(db: Arc<Db>, data_dir: &Path) -> Arc<Self> {
        let path = data_dir.join("cache").join("genres.json");
        let catalog = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Arc::new(Self { db, path, inner: RwLock::new(catalog) })
    }

    pub fn snapshot(&self) -> GenreCatalog {
        self.inner.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 重新从数据库统计去重后的类型并写回文件缓存
    pub fn refresh(&self) -> cinebox_db::Result<GenreCatalog> {
        let rows = self.db.distinct_genres()?;
        let catalog = GenreCatalog {
            generated_at: now_ms(),
            genres: rows
                .into_iter()
                .map(|(value, label, count)| GenreItem { value, label, count })
                .collect(),
        };
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string(&catalog) {
            let tmp = self.path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                if std::fs::rename(&tmp, &self.path).is_err() {
                    let _ = std::fs::remove_file(&self.path);
                    let _ = std::fs::rename(&tmp, &self.path);
                }
            }
        }
        *self.inner.write().unwrap_or_else(|e| e.into_inner()) = catalog.clone();
        Ok(catalog)
    }

    /// 启动后台定时刷新线程：立即刷新一次，之后每 5 分钟刷新
    pub fn start_timer(self: &Arc<Self>, events: Arc<dyn EventSink>) {
        let me = self.clone();
        let _ = std::thread::Builder::new().name("cinebox-genres".into()).spawn(move || {
            loop {
                if let Ok(c) = me.refresh() {
                    events.emit("genres", serde_json::json!({ "generatedAt": c.generated_at }));
                } else {
                    tracing::warn!("刷新类型目录失败");
                }
                std::thread::sleep(Duration::from_secs(300));
            }
        });
    }
}