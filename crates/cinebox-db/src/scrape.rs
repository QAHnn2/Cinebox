//! 刮削器配置与刮削结果入库。
//!
//! 刮削结果由 cinebox-core 转换成 [`ScrapeApply`]（图片已下载到数据目录）后交给 [`Db::apply_scrape`]，
//! 在一个事务内写入。规则：
//! - 用户锁定的字段不覆盖；
//! - 刮削到的值覆盖扫描（文件名 / NFO）得到的值；
//! - 演职员按外部 ID → 姓名 → 别名匹配已有人物，匹配不到才新建；
//! - 图片：影片没有主海报 / 主背景时用刮削到的；勾选"替换图片"时改为刮削到的并锁定。

use std::collections::BTreeSet;

use rusqlite::{params, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::Value;

use crate::import::{genre_slug, index_item};
use crate::text::{pinyin_full, pinyin_search_terms, spaced_cjk};
use crate::{new_uid, now_ms, Db, Error, Result};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperRow {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i64,
    pub settings: Value,
    pub http: Value,
}

/// 影片当前用于刮削的信息
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrapeTarget {
    pub id: i64,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub scrape_name: Option<String>,
    pub external_ids: Vec<(String, String)>,
    pub locked: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ManagedImage {
    /// poster / backdrop / still / profile
    pub kind: String,
    pub rel_path: String,
    pub hash: String,
    pub size: i64,
    pub remote_url: String,
}

#[derive(Debug, Clone, Default)]
pub struct ScrapedCredit {
    pub name: String,
    pub role: String,
    pub character: Option<String>,
    pub external_id: Option<(String, String)>,
    pub photo: Option<ManagedImage>,
}

#[derive(Debug, Clone, Default)]
pub struct ScrapeApply {
    pub source: String,
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub release_date: Option<String>,
    pub runtime_min: Option<i64>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub content_rating: Option<String>,
    pub genres: Vec<String>,
    pub countries: Vec<String>,
    pub studios: Vec<String>,
    pub ratings: Vec<(String, f64, Option<i64>)>,
    pub external_ids: Vec<(String, String)>,
    pub aliases: Vec<String>,
    pub credits: Vec<ScrapedCredit>,
    pub images: Vec<ManagedImage>,
    /// 用刮削到的海报、背景替换已有的主图
    pub replace_images: bool,
    /// 强制覆盖已有元数据字段（不勾选时只补充空字段；锁定字段始终不覆盖）
    pub force_overwrite_metadata: bool,
    /// 用户在候选里手动确认过
    pub confirmed: bool,
}

const RATING_PREFERENCE: &[&str] = &["douban", "imdb", "tmdb", "nfo"];

impl Db {
    /// 单独刮削人物用：人物姓名与已知外部 ID
    pub fn person_scrape_target(&self, id: i64) -> Result<(String, Vec<(String, String)>)> {
        let c = self.reader();
        let name: String = c
            .query_row("SELECT name FROM person WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("人物 {id}")))?;
        let mut s = c.prepare_cached("SELECT provider, value FROM external_id WHERE person_id = ?1")?;
        let ids = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((name, ids))
    }

    /// 保存人物在刮削源中的页面地址（每个来源保留最新一条）
    pub fn set_person_external_id(&self, person_id: i64, provider: &str, value: &str) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM external_id WHERE person_id = ?1 AND provider = ?2", params![person_id, provider])?;
        tx.execute("INSERT INTO external_id (person_id, provider, value) VALUES (?1, ?2, ?3)", params![person_id, provider, value])?;
        tx.commit()?;
        Ok(())
    }

    // ───────────────────────── 刮削器配置 ─────────────────────────

    pub fn scrapers(&self) -> Result<Vec<ScraperRow>> {
        let c = self.reader();
        let mut s = c.prepare_cached("SELECT id, kind, name, enabled, priority, settings, http FROM scraper ORDER BY priority, id")?;
        let rows = s.query_map([], |r| {
            let st: String = r.get(5)?;
            let h: String = r.get(6)?;
            Ok(ScraperRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                enabled: r.get(3)?,
                priority: r.get(4)?,
                settings: serde_json::from_str(&st).unwrap_or(Value::Null),
                http: serde_json::from_str(&h).unwrap_or(Value::Null),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 刮削器是程序内置的，每种类型一行：启动时补上缺少的类型（排在最后），
    /// 去掉程序已不再支持的类型。返回被去掉的行 id，调用方据此清理凭据。
    pub fn ensure_scrapers(&self, builtin: &[(&str, &str, Value)]) -> Result<Vec<i64>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        for (kind, name, defaults) in builtin {
            tx.execute(
                "INSERT INTO scraper (kind, name, enabled, priority, settings, http, created_at)
                 SELECT ?1, ?2, 1, (SELECT coalesce(max(priority), 0) + 1 FROM scraper), ?3, '{}', ?4
                 WHERE NOT EXISTS (SELECT 1 FROM scraper WHERE kind = ?1)",
                params![kind, name, defaults.to_string(), now_ms()],
            )?;
        }
        let kinds: Vec<&str> = builtin.iter().map(|b| b.0).collect();
        let mut removed = Vec::new();
        {
            let mut s = tx.prepare("SELECT id, kind FROM scraper")?;
            let rows = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            for r in rows {
                let (id, kind) = r?;
                if !kinds.contains(&kind.as_str()) {
                    removed.push(id);
                }
            }
        }
        for id in &removed {
            tx.execute("DELETE FROM scraper WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn update_scraper(&self, id: i64, name: Option<&str>, enabled: Option<bool>, settings: Option<&Value>, http: Option<&Value>) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        if tx.query_row("SELECT 1 FROM scraper WHERE id = ?1", [id], |_| Ok(())).optional()?.is_none() {
            return Err(Error::NotFound(format!("刮削器 {id}")));
        }
        if let Some(n) = name {
            let n = n.trim();
            if n.is_empty() {
                return Err(Error::Invalid("名称不能为空".into()));
            }
            tx.execute("UPDATE scraper SET name = ?2 WHERE id = ?1", params![id, n])?;
        }
        if let Some(e) = enabled {
            tx.execute("UPDATE scraper SET enabled = ?2 WHERE id = ?1", params![id, e])?;
        }
        if let Some(v) = settings {
            tx.execute("UPDATE scraper SET settings = ?2 WHERE id = ?1", params![id, v.to_string()])?;
        }
        if let Some(v) = http {
            tx.execute("UPDATE scraper SET http = ?2 WHERE id = ?1", params![id, v.to_string()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 按给定顺序重排优先级（列表第一个最优先）
    pub fn reorder_scrapers(&self, ids: &[i64]) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE scraper SET priority = ?2 WHERE id = ?1", params![id, i as i64 + 1])?;
        }
        tx.commit()?;
        Ok(())
    }

    // ───────────────────────── 刮削 ─────────────────────────

    pub fn scrape_target(&self, id: i64) -> Result<ScrapeTarget> {
        let c = self.reader();
        let (title, original_title, year, scrape_name, locked): (String, Option<String>, Option<i64>, Option<String>, String) = c
            .query_row(
                "SELECT title, original_title, year, scrape_name, locked_fields FROM item WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("影片 {id}")))?;
        let mut s = c.prepare_cached("SELECT provider, value FROM external_id WHERE item_id = ?1")?;
        let external_ids = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(ScrapeTarget {
            id,
            title,
            original_title,
            year,
            scrape_name,
            external_ids,
            locked: serde_json::from_str(&locked).unwrap_or_default(),
        })
    }

    pub fn set_scrape_failed(&self, id: i64, note: &str) -> Result<()> {
        self.writer().execute(
            "UPDATE item SET scrape_state = CASE WHEN scrape_state = 'success' THEN 'success' ELSE 'failed' END,
                             scrape_note = CASE WHEN scrape_state = 'success' THEN scrape_note ELSE ?2 END,
                             scraped_at = ?3
             WHERE id = ?1",
            params![id, note, now_ms()],
        )?;
        Ok(())
    }

    /// 已在数据目录里的图片哈希（避免重复下载同一张图）
    pub fn has_managed_hash(&self, hash: &str) -> Result<bool> {
        Ok(self.reader().query_row("SELECT 1 FROM artwork WHERE content_hash = ?1 LIMIT 1", [hash], |_| Ok(())).optional()?.is_some())
    }

    pub fn apply_scrape(&self, item: i64, a: &ScrapeApply) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let locked: String = tx
            .query_row("SELECT locked_fields FROM item WHERE id = ?1", [item], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("影片 {item}")))?;
        let mut locked: BTreeSet<String> = serde_json::from_str(&locked).unwrap_or_default();
        // 刮削开始时的锁定状态快照（下面替换主图时会新增锁定）
        let initial = locked.clone();
        let free = |f: &str| !initial.contains(f);
        let force = a.force_overwrite_metadata;
        let now = now_ms();

        // 标量字段：force 时覆盖已有值；否则只补空字段
        for (col, key, v) in [
            ("title", "title", &a.title),
            ("original_title", "originalTitle", &a.original_title),
            ("release_date", "releaseDate", &a.release_date),
            ("overview", "overview", &a.overview),
            ("tagline", "tagline", &a.tagline),
            ("content_rating", "contentRating", &a.content_rating),
        ] {
            if let (Some(v), true) = (v, free(key)) {
                // 刮削结果里的空字符串/纯空白不代表“要清空”，绝不覆盖已有元数据
                if v.trim().is_empty() {
                    continue;
                }
                tx.execute(
                    &format!(
                        "UPDATE item SET {col} = ?2 WHERE id = ?1
                         AND (?3 OR {col} IS NULL OR trim(CAST({col} AS TEXT)) = '')"
                    ),
                    params![item, v, force],
                )?;
            }
        }
        if let (Some(y), true) = (a.year, free("year")) {
            tx.execute(
                "UPDATE item SET year = ?2 WHERE id = ?1 AND (?3 OR year IS NULL OR trim(CAST(year AS TEXT)) = '')",
                params![item, y, force],
            )?;
        }
        if let (Some(r), true) = (a.runtime_min, free("runtime")) {
            tx.execute(
                "UPDATE item SET runtime_min = ?2 WHERE id = ?1 AND (?3 OR runtime_min IS NULL OR trim(CAST(runtime_min AS TEXT)) = '')",
                params![item, r, force],
            )?;
        }

        if !a.genres.is_empty() && free("genres") {
            let existing: i64 = tx.query_row("SELECT count(*) FROM item_genre WHERE item_id = ?1", [item], |r| r.get(0))?;
            if force || existing == 0 {
                tx.execute("DELETE FROM item_genre WHERE item_id = ?1", [item])?;
                for (i, g) in a.genres.iter().enumerate() {
                    let gid = genre_id(&tx, g)?;
                    tx.execute("INSERT OR IGNORE INTO item_genre (item_id, genre_id, sort_order) VALUES (?1, ?2, ?3)", params![item, gid, i as i64])?;
                }
            }
        }
        if !a.countries.is_empty() {
            let existing: i64 = tx.query_row("SELECT count(*) FROM item_country WHERE item_id = ?1", [item], |r| r.get(0))?;
            if force || existing == 0 {
                tx.execute("DELETE FROM item_country WHERE item_id = ?1", [item])?;
                for x in &a.countries {
                    tx.execute("INSERT OR IGNORE INTO item_country (item_id, country) VALUES (?1, ?2)", params![item, x])?;
                }
            }
        }
        if !a.studios.is_empty() {
            let existing: i64 = tx.query_row("SELECT count(*) FROM item_studio WHERE item_id = ?1", [item], |r| r.get(0))?;
            if force || existing == 0 {
                tx.execute("DELETE FROM item_studio WHERE item_id = ?1", [item])?;
                for x in &a.studios {
                    tx.execute("INSERT OR IGNORE INTO studio (name) VALUES (?1)", [x])?;
                    tx.execute("INSERT OR IGNORE INTO item_studio (item_id, studio_id) SELECT ?1, id FROM studio WHERE name = ?2", params![item, x])?;
                }
            }
        }
        for (src, v, votes) in &a.ratings {
            if force {
                tx.execute("INSERT OR REPLACE INTO item_rating (item_id, source, value, votes) VALUES (?1, ?2, ?3, ?4)", params![item, src, v, votes])?;
            } else {
                tx.execute("INSERT OR IGNORE INTO item_rating (item_id, source, value, votes) VALUES (?1, ?2, ?3, ?4)", params![item, src, v, votes])?;
            }
        }
        for (p, v) in &a.external_ids {
            let exists: Option<i64> = tx
                .query_row("SELECT id FROM external_id WHERE item_id = ?1 AND provider = ?2 LIMIT 1", params![item, p], |r| r.get(0))
                .optional()?;
            match exists {
                Some(_) if !force => {}
                Some(_) => {
                    tx.execute("DELETE FROM external_id WHERE item_id = ?1 AND provider = ?2", params![item, p])?;
                    tx.execute("INSERT INTO external_id (item_id, provider, value) VALUES (?1, ?2, ?3)", params![item, p, v])?;
                }
                None => {
                    tx.execute("INSERT INTO external_id (item_id, provider, value) VALUES (?1, ?2, ?3)", params![item, p, v])?;
                }
            }
        }
        for t in &a.aliases {
            let exists = tx.query_row("SELECT 1 FROM item_title WHERE item_id = ?1 AND title = ?2", params![item, t], |_| Ok(())).optional()?;
            if exists.is_none() {
                tx.execute("INSERT INTO item_title (item_id, title, kind) VALUES (?1, ?2, 'translated')", params![item, t])?;
            }
        }

        // 演职员
        if !a.credits.is_empty() && free("credits") {
            let existing: i64 = tx.query_row("SELECT count(*) FROM credit WHERE item_id = ?1", [item], |r| r.get(0))?;
            if force || existing == 0 {
                tx.execute("DELETE FROM credit WHERE item_id = ?1", [item])?;
                for (order, cr) in a.credits.iter().enumerate() {
                    let pid = person_for(&tx, cr, now)?;
                    tx.execute(
                        "INSERT OR IGNORE INTO credit (item_id, person_id, role, character, sort_order) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![item, pid, cr.role, cr.character, order as i64],
                    )?;
                }
            }
        }

        // 图片
        let mut first_of: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
        for (i, img) in a.images.iter().enumerate() {
            let existing: Option<i64> = tx
                .query_row(
                "SELECT id FROM artwork WHERE item_id = ?1 AND content_hash = ?2 AND type = ?3",
                params![item, img.hash, img.kind],
                |r| r.get(0),
            )
                .optional()?;
            let aid = match existing {
                Some(id) => {
                    tx.execute("UPDATE artwork SET hidden = 0 WHERE id = ?1", [id])?;
                    id
                }
                None => {
                    tx.execute(
                        "INSERT INTO artwork (item_id, type, storage, path, remote_url, source, content_hash, file_size, sort_order, created_at)
                         VALUES (?1, ?2, 'managed', ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![item, img.kind, img.rel_path, img.remote_url, a.source, img.hash, img.size, 100 + i as i64, now],
                    )?;
                    tx.last_insert_rowid()
                }
            };
            first_of.entry(img.kind.clone()).or_insert(aid);
        }
        for (kind, col) in [("poster", "poster_id"), ("backdrop", "backdrop_id"), ("dvdcover", "dvdcover_id")] {
            let Some(aid) = first_of.get(kind) else { continue };
            let current: Option<i64> = tx.query_row(&format!("SELECT {col} FROM item WHERE id = ?1"), [item], |r| r.get(0))?;
            // 显式勾选「用刮削到的海报/背景替换现有的」时，即使字段此前被锁定也要替换；
            // 锁定只用于阻止后续扫描/自动刮削把用户选好的主图换回去。
            let replace = current.is_none() || a.replace_images;
            if replace {
                tx.execute("UPDATE artwork SET is_primary = 0 WHERE item_id = ?1 AND type = ?2", params![item, kind])?;
                tx.execute("UPDATE artwork SET is_primary = 1 WHERE id = ?1", [aid])?;
                tx.execute(&format!("UPDATE item SET {col} = ?2 WHERE id = ?1"), params![item, aid])?;
                if current.is_some() {
                    // 替换了扫描得到的主图：锁定，避免下次扫描换回本地图片
                    locked.insert(kind.to_string());
                }
            }
        }

        // 冗余字段、状态、索引
        let rating: Option<f64> = tx
            .query_row(
                &format!(
                    "SELECT value FROM item_rating WHERE item_id = ?1 ORDER BY CASE source {} ELSE 99 END LIMIT 1",
                    RATING_PREFERENCE.iter().enumerate().map(|(i, s)| format!("WHEN '{s}' THEN {i}")).collect::<Vec<_>>().join(" ")
                ),
                [item],
                |r| r.get(0),
            )
            .optional()?;
        let (title, sort): (String, Option<String>) =
            tx.query_row("SELECT title, sort_title FROM item WHERE id = ?1", [item], |r| Ok((r.get(0)?, r.get(1)?)))?;
        tx.execute(
            "UPDATE item SET rating = ?2, pinyin = ?3, locked_fields = ?4, scrape_state = 'success', scraped_at = ?5,
                             scrape_note = ?6, metadata_at = ?5, updated_at = ?5,
                             match_state = CASE WHEN ?7 THEN 'confirmed' WHEN match_state = 'confirmed' THEN 'confirmed' ELSE 'auto' END
             WHERE id = ?1",
            params![item, rating, pinyin_full(sort.as_deref().unwrap_or(&title)), serde_json::to_string(&locked)?, now, a.source, a.confirmed],
        )?;
        index_item(&tx, item)?;
        tx.commit()?;
        Ok(())
    }
}

fn genre_id(tx: &Transaction, name: &str) -> Result<i64> {
    let slug = genre_slug(name).map(str::to_string);
    if let Some(s) = &slug {
        if let Some(id) = tx.query_row("SELECT id FROM genre WHERE slug = ?1", [s], |r| r.get(0)).optional()? {
            return Ok(id);
        }
    }
    if let Some(id) = tx.query_row("SELECT id FROM genre WHERE name = ?1", [name], |r| r.get(0)).optional()? {
        return Ok(id);
    }
    let slug = slug.unwrap_or_else(|| format!("x-{}", pinyin_full(name).replace(' ', "-")));
    tx.execute("INSERT OR IGNORE INTO genre (slug, name) VALUES (?1, ?2)", params![slug, name])?;
    Ok(tx.query_row("SELECT id FROM genre WHERE slug = ?1", [&slug], |r| r.get(0))?)
}

/// 找到或创建演职员对应的人物：外部 ID → 姓名 → 别名
fn person_for(tx: &Transaction, cr: &ScrapedCredit, now: i64) -> Result<i64> {
    let mut found: Option<i64> = None;
    if let Some((p, v)) = &cr.external_id {
        found = tx
            .query_row("SELECT person_id FROM external_id WHERE provider = ?1 AND value = ?2 AND person_id IS NOT NULL", params![p, v], |r| r.get(0))
            .optional()?;
    }
    if found.is_none() {
        found = tx.query_row("SELECT id FROM person WHERE name = ?1 COLLATE NOCASE OR original_name = ?1 COLLATE NOCASE LIMIT 1", [&cr.name], |r| r.get(0)).optional()?;
    }
    if found.is_none() {
        found = tx.query_row("SELECT person_id FROM person_alias WHERE name = ?1 COLLATE NOCASE LIMIT 1", [&cr.name], |r| r.get(0)).optional()?;
    }
    let pid = match found {
        Some(id) => id,
        None => {
            tx.execute(
                "INSERT INTO person (uid, name, pinyin, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                params![new_uid(), cr.name, pinyin_full(&cr.name), now],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('person', ?1, ?2, ?3, '')",
                params![id, spaced_cjk(&cr.name), pinyin_search_terms(&cr.name)],
            )?;
            id
        }
    };
    if let Some((p, v)) = &cr.external_id {
        tx.execute("INSERT OR IGNORE INTO external_id (person_id, provider, value) VALUES (?1, ?2, ?3)", params![pid, p, v])?;
    }
    if let Some(img) = &cr.photo {
        let has: Option<i64> = tx.query_row("SELECT photo_id FROM person WHERE id = ?1", [pid], |r| r.get(0))?;
        if has.is_none() {
            tx.execute(
                "INSERT INTO artwork (person_id, type, storage, path, remote_url, source, content_hash, file_size, is_primary, created_at)
                 VALUES (?1, 'profile', 'managed', ?2, ?3, 'scraper', ?4, ?5, 1, ?6)",
                params![pid, img.rel_path, img.remote_url, img.hash, img.size, now],
            )?;
            let aid = tx.last_insert_rowid();
            tx.execute("UPDATE person SET photo_id = ?2 WHERE id = ?1", params![pid, aid])?;
        }
    }
    Ok(pid)
}
