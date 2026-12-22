//! 扫描结果入库。一次扫描创建一个 [`Importer`]，按批次在事务中写入。
//!
//! 规则：
//! - 影片按"任一文件路径已存在"识别为同一部；否则新建。
//! - 目录签名（scan_sig）未变化时只刷新文件的 last_seen，跳过元数据导入。
//! - 用户手动锁定的字段（locked_fields）不被覆盖。
//! - 本地图片以"引用"方式入库，不复制；路径不变的图片保留原 id，缩略图缓存继续有效。

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::text::{pinyin_full, pinyin_search_terms, spaced_cjk};
use crate::{new_uid, now_ms, Db, Result};

#[derive(Debug, Clone, Default)]
pub struct MovieMeta {
    pub title: String,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub tagline: Option<String>,
    pub overview: Option<String>,
    pub year: Option<i64>,
    pub release_date: Option<String>,
    pub runtime_min: Option<i64>,
    pub content_rating: Option<String>,
    /// (来源, 10 分制分值, 票数)
    pub ratings: Vec<(String, f64, Option<i64>)>,
    /// 中文显示名或英文名，入库时映射到内置类型，未知的新建
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub countries: Vec<String>,
    pub studios: Vec<String>,
    pub external_ids: Vec<(String, String)>,
    pub aliases: Vec<String>,
    pub credits: Vec<CreditIn>,
    pub collection: Option<(String, Option<String>)>,
    /// 是否来自 NFO（false 表示仅从文件名识别）
    pub from_nfo: bool,
}

#[derive(Debug, Clone)]
pub struct CreditIn {
    pub name: String,
    pub role: String,
    pub character: Option<String>,
    pub photo_path: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct StreamIn {
    pub kind: String,
    pub codec: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub channels: Option<i64>,
    pub is_forced: bool,
    pub external_path: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FileIn {
    pub folder_id: i64,
    pub path: String,
    pub rel_path: String,
    pub size: i64,
    pub mtime: i64,
    pub edition: Option<String>,
    pub part_number: Option<i64>,
    pub version_label: Option<String>,
    pub container: Option<String>,
    pub duration_ms: Option<i64>,
    pub video_codec: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub hdr_format: Option<String>,
    pub streams: Vec<StreamIn>,
}

#[derive(Debug, Clone)]
pub struct ArtworkIn {
    pub kind: String,
    pub path: String,
    pub mtime: i64,
    pub size: i64,
}

#[derive(Debug, Clone)]
pub struct ExtraIn {
    pub kind: String,
    pub title: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, Default)]
pub struct NfoUserData {
    pub play_count: Option<i64>,
    pub last_played_at: Option<i64>,
    pub user_rating: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct MovieImport {
    pub library_id: i64,
    pub folder_path: String,
    pub scan_sig: String,
    /// 扫描器因签名未变而没有解析 NFO；此时 meta 不完整，只能走"未变化"分支
    pub metadata_skipped: bool,
    pub meta: MovieMeta,
    pub files: Vec<FileIn>,
    pub artworks: Vec<ArtworkIn>,
    pub extras: Vec<ExtraIn>,
    pub user: NfoUserData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportOutcome {
    Created(i64),
    Updated(i64),
    Unchanged(i64),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportStats {
    pub created: u64,
    pub updated: u64,
    pub unchanged: u64,
    pub missing_files: u64,
    pub restored_files: u64,
}

pub struct Importer<'a> {
    db: &'a Db,
    scan_started: i64,
    people: HashMap<String, i64>,
    genres: HashMap<String, i64>,
    /// 本次扫描中已经被某个扫描影片认领的 item。扫描分组变化（例如原先把副本合并进同一部）
    /// 时，第二个命中同一 item 的影片应从旧 item 拆出并新建，而不是再次覆盖同一部。
    claimed_items: HashSet<i64>,
    pub stats: ImportStats,
}

/// NFO 中常见的英文类型名 → 内置类型 slug
pub(crate) fn genre_slug(name: &str) -> Option<&'static str> {
    let n = name.trim().to_lowercase();
    Some(match n.as_str() {
        "剧情" | "drama" => "drama",
        "喜剧" | "comedy" => "comedy",
        "动作" | "action" => "action",
        "科幻" | "science fiction" | "sci-fi" | "scifi" => "sci-fi",
        "悬疑" | "mystery" => "mystery",
        "惊悚" | "thriller" => "thriller",
        "爱情" | "romance" => "romance",
        "恐怖" | "horror" => "horror",
        "冒险" | "adventure" => "adventure",
        "奇幻" | "fantasy" => "fantasy",
        "犯罪" | "crime" => "crime",
        "动画" | "animation" => "animation",
        "纪录" | "纪录片" | "documentary" => "documentary",
        "战争" | "war" => "war",
        "历史" | "history" => "history",
        "音乐" | "music" | "musical" | "歌舞" => "music",
        "家庭" | "family" => "family",
        "西部" | "western" => "western",
        "传记" | "biography" => "biography",
        "运动" | "sport" | "sports" => "sport",
        _ => return None,
    })
}

const RATING_PREFERENCE: &[&str] = &["douban", "imdb", "tmdb", "nfo"];

impl<'a> Importer<'a> {
    pub fn new(db: &'a Db) -> Result<Self> {
        let mut people = HashMap::new();
        let mut genres = HashMap::new();
        {
            let c = db.reader();
            let mut s = c.prepare("SELECT id, name FROM person")?;
            for r in s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (id, name) = r?;
                people.insert(name.to_lowercase(), id);
            }
            // 别名也指向同一人物：扫描时 NFO 里写的是别名，也能归到已合并的人物
            let mut s = c.prepare("SELECT person_id, name FROM person_alias")?;
            for r in s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (id, name) = r?;
                people.entry(name.to_lowercase()).or_insert(id);
            }
            let mut s = c.prepare("SELECT id, slug, name FROM genre")?;
            for r in s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
                let (id, slug, name) = r?;
                genres.insert(slug, id);
                genres.insert(name, id);
            }
        }
        Ok(Self { db, scan_started: now_ms(), people, genres, claimed_items: HashSet::new(), stats: ImportStats::default() })
    }

    pub fn scan_started(&self) -> i64 {
        self.scan_started
    }

    /// 已入库影片的目录签名，扫描器据此跳过未变化的影片
    pub fn known_signatures(&self) -> Result<HashSet<String>> {
        let c = self.db.reader();
        let mut s = c.prepare("SELECT scan_sig FROM item WHERE scan_sig IS NOT NULL")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 写入一批影片（一个事务）。签名未变的影片走集合操作快速路径，其余逐部导入。
    pub fn import_batch(&mut self, movies: &[MovieImport]) -> Result<()> {
        let mut conn = self.db.writer();
        let tx = conn.transaction()?;
        let now = now_ms();

        let sigs: Vec<rusqlite::types::Value> = movies
            .iter()
            .filter(|m| m.metadata_skipped)
            .map(|m| rusqlite::types::Value::Text(m.scan_sig.clone()))
            .collect();
        if !sigs.is_empty() {
            let sigs = std::rc::Rc::new(sigs);
            // 之前离线、这次又出现的文件所属影片需要重算冗余字段
            let restored: Vec<i64> = {
                let mut s = tx.prepare_cached(
                    "SELECT DISTINCT f.item_id FROM media_file f JOIN item i ON i.id = f.item_id
                     WHERE i.scan_sig IN rarray(?1) AND f.status <> 'online'",
                )?;
                let rows = s.query_map([sigs.clone()], |r| r.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            let touched = tx
                .prepare_cached(
                    "UPDATE media_file SET last_seen_at = ?2, status = 'online'
                     WHERE item_id IN (SELECT id FROM item WHERE scan_sig IN rarray(?1))",
                )?
                .execute((sigs.clone(), now))?;
            let matched: i64 =
                tx.prepare_cached("SELECT count(*) FROM item WHERE scan_sig IN rarray(?1)")?.query_row([sigs.clone()], |r| r.get(0))?;
            {
                let mut s = tx.prepare_cached("SELECT id FROM item WHERE scan_sig IN rarray(?1)")?;
                for id in s.query_map([sigs.clone()], |r| r.get::<_, i64>(0))? {
                    self.claimed_items.insert(id?);
                }
            }
            for id in &restored {
                self.refresh_item_stats(&tx, *id)?;
            }
            self.stats.unchanged += matched as u64;
            self.stats.restored_files += restored.len() as u64;
            tracing::trace!(matched, touched, "未变化影片批量刷新");
        }

        for m in movies.iter().filter(|m| !m.metadata_skipped) {
            match self.import_one(&tx, m)? {
                ImportOutcome::Created(_) => self.stats.created += 1,
                ImportOutcome::Updated(_) => self.stats.updated += 1,
                ImportOutcome::Unchanged(_) => self.stats.unchanged += 1,
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn import_one(&mut self, tx: &Transaction, m: &MovieImport) -> Result<ImportOutcome> {
        let now = now_ms();
        // 1. 识别已有影片。
        // 优先认领本次扫描中尚未被认领的 item；若命中的 item 已被同批另一部影片认领，
        // 说明扫描分组把原先合并的文件拆成了多部（例如旧库里把“- 重复”并入了原片），
        // 需要拆出新 item，否则重复副本会继续藏在原片的多文件里，去重工具扫不到。
        let mut existing: Option<(i64, Option<String>, String, i64)> = None;
        let mut claimed_sibling: Option<i64> = None;
        {
            let mut s = tx.prepare_cached(
                "SELECT i.id, i.scan_sig, i.locked_fields, i.removed FROM media_file f JOIN item i ON i.id = f.item_id WHERE f.path = ?1",
            )?;
            for f in &m.files {
                if let Some(row) = s
                    .query_row([&f.path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .optional()?
                {
                    // 用户手动移除过的影片：重新扫描时保持忽略，不恢复也不重新导入
                    if row.3 != 0 {
                        return Ok(ImportOutcome::Unchanged(row.0));
                    }
                    if self.claimed_items.contains(&row.0) {
                        claimed_sibling.get_or_insert(row.0);
                        continue;
                    }
                    existing = Some(row);
                    break;
                }
            }
        }
        if let Some((id, _, _, _)) = &existing {
            self.claimed_items.insert(*id);
        }

        if let Some((id, Some(sig), _, _)) = &existing {
            if *sig == m.scan_sig {
                self.touch_files(tx, *id, &m.files, now)?;
                self.refresh_item_stats(tx, *id)?;
                return Ok(ImportOutcome::Unchanged(*id));
            }
        }
        if m.metadata_skipped {
            // 扫描器认为未变化而跳过了 NFO，但找不到对应影片（签名相同意味着路径相同，正常不会发生）。
            // 不用残缺的元数据建档；清空签名后下次扫描会完整导入。
            tracing::warn!(folder = %m.folder_path, "签名匹配但找不到影片，跳过");
            return Ok(ImportOutcome::Unchanged(0));
        }

        let split_from = if existing.is_none() { claimed_sibling } else { None };
        let meta = &m.meta;
        let pinyin = pinyin_full(meta.sort_title.as_deref().unwrap_or(&meta.title));
        let (item_id, created, locked) = match existing {
            Some((id, _, locked, _)) => (id, false, serde_json::from_str::<Vec<String>>(&locked).unwrap_or_default()),
            None => {
                // 标识名默认取主视频文件名；之后扫描不再改动
                // 与默认播放版本一致：分辨率最高者，分段影片取第 1 段
                let primary = m.files.iter().max_by_key(|f| (f.height.unwrap_or(0), std::cmp::Reverse(f.part_number.unwrap_or(0))));
                let scrape = crate::default_scrape_name(primary.map(|f| f.path.as_str()), Some(&m.folder_path));
                tx.prepare_cached(
                    "INSERT INTO item (uid, kind, library_id, title, scrape_name, added_at, updated_at)
                     VALUES (?1, 'movie', ?2, ?3, ?4, ?5, ?5)",
                )?
                .execute(params![new_uid(), m.library_id, meta.title, scrape, now])?;
                (tx.last_insert_rowid(), true, Vec::new())
            }
        };
        let locked: HashSet<String> = locked.into_iter().collect();
        // 已刮削成功的影片，元数据以刮削结果为准：重新扫描只同步文件、本地图片与花絮
        let scraped: bool = !created
            && tx
                .prepare_cached("SELECT scrape_state = 'success' FROM item WHERE id = ?1")?
                .query_row([item_id], |r| r.get(0))?;
        let keep = |f: &str| scraped || locked.contains(f);

        // 2. 标量字段（锁定的字段保持原值）
        tx.prepare_cached(
            "UPDATE item SET
               title          = CASE WHEN ?2  THEN title          ELSE ?3  END,
               original_title = CASE WHEN ?4  THEN original_title ELSE ?5  END,
               sort_title     = CASE WHEN ?6  THEN sort_title     ELSE ?7  END,
               tagline        = CASE WHEN ?8  THEN tagline        ELSE ?9  END,
               overview       = CASE WHEN ?10 THEN overview       ELSE ?11 END,
               year           = CASE WHEN ?12 THEN year           ELSE ?13 END,
               release_date   = CASE WHEN ?14 THEN release_date   ELSE ?15 END,
               runtime_min    = CASE WHEN ?16 THEN runtime_min    ELSE ?17 END,
               content_rating = CASE WHEN ?18 THEN content_rating ELSE ?19 END,
               pinyin = CASE WHEN ?2 THEN pinyin ELSE ?20 END, folder_path = ?21, scan_sig = ?22, library_id = ?23,
               match_state = CASE WHEN match_state = 'confirmed' THEN match_state WHEN ?24 THEN 'auto' ELSE 'unmatched' END,
               updated_at = ?25, metadata_at = CASE WHEN ?24 THEN ?25 ELSE metadata_at END
             WHERE id = ?1",
        )?
        .execute(params![
            item_id,
            keep("title"),
            meta.title,
            keep("originalTitle"),
            meta.original_title,
            keep("sortTitle"),
            meta.sort_title,
            keep("tagline"),
            meta.tagline,
            keep("overview"),
            meta.overview,
            keep("year"),
            meta.year,
            keep("releaseDate"),
            meta.release_date,
            keep("runtime"),
            meta.runtime_min,
            keep("contentRating"),
            meta.content_rating,
            pinyin,
            m.folder_path,
            m.scan_sig,
            m.library_id,
            meta.from_nfo,
            now,
        ])?;

        // 3. 多值字段：整体替换
        if !keep("genres") {
            tx.execute("DELETE FROM item_genre WHERE item_id = ?1", [item_id])?;
            for (i, g) in meta.genres.iter().enumerate() {
                let gid = self.genre_id(tx, g)?;
                tx.prepare_cached("INSERT OR IGNORE INTO item_genre (item_id, genre_id, sort_order) VALUES (?1, ?2, ?3)")?
                    .execute(params![item_id, gid, i as i64])?;
            }
        }
        if !keep("tags") {
            tx.execute("DELETE FROM item_tag WHERE item_id = ?1", [item_id])?;
            for t in &meta.tags {
                tx.prepare_cached("INSERT OR IGNORE INTO tag (name, created_at) VALUES (?1, ?2)")?.execute(params![t, now])?;
                tx.prepare_cached("INSERT OR IGNORE INTO item_tag (item_id, tag_id) SELECT ?1, id FROM tag WHERE name = ?2")?
                    .execute(params![item_id, t])?;
            }
        }
        if !scraped {
        tx.execute("DELETE FROM item_country WHERE item_id = ?1", [item_id])?;
        for c in &meta.countries {
            tx.prepare_cached("INSERT OR IGNORE INTO item_country (item_id, country) VALUES (?1, ?2)")?.execute(params![item_id, c])?;
        }
        tx.execute("DELETE FROM item_studio WHERE item_id = ?1", [item_id])?;
        for s in &meta.studios {
            tx.prepare_cached("INSERT OR IGNORE INTO studio (name) VALUES (?1)")?.execute([s])?;
            tx.prepare_cached("INSERT OR IGNORE INTO item_studio (item_id, studio_id) SELECT ?1, id FROM studio WHERE name = ?2")?
                .execute(params![item_id, s])?;
        }
        tx.execute("DELETE FROM item_rating WHERE item_id = ?1", [item_id])?;
        for (src, v, votes) in &meta.ratings {
            tx.prepare_cached("INSERT OR REPLACE INTO item_rating (item_id, source, value, votes) VALUES (?1, ?2, ?3, ?4)")?
                .execute(params![item_id, src, v, votes])?;
        }
        tx.execute("DELETE FROM item_title WHERE item_id = ?1", [item_id])?;
        for a in &meta.aliases {
            tx.prepare_cached("INSERT INTO item_title (item_id, title) VALUES (?1, ?2)")?.execute(params![item_id, a])?;
        }
        tx.execute("DELETE FROM external_id WHERE item_id = ?1", [item_id])?;
        for (p, v) in &meta.external_ids {
            // 不同目录里同一部影片的两个副本可能有相同外部 ID，此时只保留第一个
            tx.prepare_cached("INSERT OR IGNORE INTO external_id (item_id, provider, value) VALUES (?1, ?2, ?3)")?
                .execute(params![item_id, p, v])?;
        }
        }

        // 4. 演职员
        if !keep("credits") {
            tx.execute("DELETE FROM credit WHERE item_id = ?1", [item_id])?;
            for (order, c) in meta.credits.iter().enumerate() {
                let pid = self.person_id(tx, &c.name, c.photo_path.as_deref(), now)?;
                tx.prepare_cached(
                    "INSERT OR IGNORE INTO credit (item_id, person_id, role, character, sort_order) VALUES (?1, ?2, ?3, ?4, ?5)",
                )?
                .execute(params![item_id, pid, c.role, c.character, order as i64])?;
            }
        }

        // 5. 系列
        if !keep("collections") {
            tx.execute(
                "DELETE FROM collection_item WHERE item_id = ?1 AND collection_id IN (SELECT id FROM collection WHERE kind = 'franchise')",
                [item_id],
            )?;
            if let Some((name, overview)) = &meta.collection {
                tx.prepare_cached(
                    "INSERT INTO collection (uid, name, overview, kind, created_at, updated_at) VALUES (?1, ?2, ?3, 'franchise', ?4, ?4)
                     ON CONFLICT (name, kind) DO UPDATE SET overview = coalesce(excluded.overview, overview)",
                )?
                .execute(params![new_uid(), name, overview, now])?;
                let cid: i64 = tx.query_row("SELECT id FROM collection WHERE name = ?1 AND kind = 'franchise'", [name], |r| r.get(0))?;
                tx.prepare_cached("INSERT OR IGNORE INTO collection_item (collection_id, item_id, sort_order) VALUES (?1, ?2, ?3)")?
                    .execute(params![cid, item_id, meta.year.unwrap_or(9999)])?;
                self.index_collection(tx, cid, name)?;
            }
        }

        // 6. 文件
        self.upsert_files(tx, item_id, &m.files, now)?;

        // 7. 图片
        self.sync_artworks(tx, item_id, &m.artworks, &locked, now)?;

        // 8. 花絮
        tx.execute("DELETE FROM extra WHERE item_id = ?1", [item_id])?;
        for (i, e) in m.extras.iter().enumerate() {
            tx.prepare_cached("INSERT INTO extra (item_id, kind, title, path, sort_order) VALUES (?1, ?2, ?3, ?4, ?5)")?
                .execute(params![item_id, e.kind, e.title, e.path, i as i64])?;
        }

        // 9. NFO 中的观看记录：只在新建且尚无个人数据时导入，之后以应用内记录为准
        if created && (m.user.play_count.is_some() || m.user.user_rating.is_some()) {
            let pc = m.user.play_count.unwrap_or(0);
            tx.prepare_cached(
                "INSERT OR IGNORE INTO user_data (item_id, played, play_count, last_played_at, user_rating, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![item_id, pc > 0, pc, m.user.last_played_at, m.user.user_rating, now])?;
        }

        // 10. 冗余字段与搜索索引
        let rating = RATING_PREFERENCE
            .iter()
            .find_map(|src| meta.ratings.iter().find(|(s, _, _)| s == src).map(|(_, v, _)| *v))
            .or_else(|| meta.ratings.first().map(|(_, v, _)| *v));
        if !scraped {
            tx.prepare_cached("UPDATE item SET rating = ?2 WHERE id = ?1")?.execute(params![item_id, rating])?;
        }
        self.refresh_item_stats(tx, item_id)?;
        index_item(tx, item_id)?;

        // 从旧影片拆出的副本：文件已通过 upsert_files 改挂到新 item，刷新旧 item 的统计和默认播放文件
        if let Some(prev) = split_from {
            self.ensure_primary(tx, prev)?;
            self.refresh_item_stats(tx, prev)?;
        }

        Ok(if created { ImportOutcome::Created(item_id) } else { ImportOutcome::Updated(item_id) })
    }

    /// 保证仍在线文件的影片有且只有一个主文件（拆出文件后旧 item 可能失去 primary）。
    fn ensure_primary(&self, tx: &Transaction, item_id: i64) -> Result<()> {
        let has: i64 = tx
            .prepare_cached("SELECT count(*) FROM media_file WHERE item_id = ?1 AND status = 'online' AND is_primary = 1")?
            .query_row([item_id], |r| r.get(0))?;
        if has == 0 {
            tx.prepare_cached(
                "UPDATE media_file SET is_primary = 1
                 WHERE id = (SELECT id FROM media_file WHERE item_id = ?1 AND status = 'online'
                             ORDER BY COALESCE(height, 0) DESC, COALESCE(part_number, 0) ASC, id ASC LIMIT 1)",
            )?
            .execute([item_id])?;
        }
        Ok(())
    }

    fn genre_id(&mut self, tx: &Transaction, name: &str) -> Result<i64> {
        if let Some(slug) = genre_slug(name) {
            if let Some(id) = self.genres.get(slug) {
                return Ok(*id);
            }
        }
        if let Some(id) = self.genres.get(name) {
            return Ok(*id);
        }
        let slug = format!("x-{}", pinyin_full(name).replace(' ', "-"));
        tx.execute("INSERT OR IGNORE INTO genre (slug, name) VALUES (?1, ?2)", params![slug, name])?;
        let id: i64 = tx.query_row("SELECT id FROM genre WHERE slug = ?1", [&slug], |r| r.get(0))?;
        self.genres.insert(name.to_string(), id);
        Ok(id)
    }

    fn person_id(&mut self, tx: &Transaction, name: &str, photo: Option<&str>, now: i64) -> Result<i64> {
        let key = name.to_lowercase();
        let id = match self.people.get(&key) {
            Some(id) => *id,
            None => {
                tx.prepare_cached("INSERT INTO person (uid, name, pinyin, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)")?
                    .execute(params![new_uid(), name, pinyin_full(name), now])?;
                let id = tx.last_insert_rowid();
                self.people.insert(key, id);
                tx.prepare_cached(
                    "INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('person', ?1, ?2, ?3, '')",
                )?
                .execute(params![id, spaced_cjk(name), pinyin_search_terms(name)])?;
                id
            }
        };
        if let Some(p) = photo {
            let has: Option<i64> = tx.prepare_cached("SELECT photo_id FROM person WHERE id = ?1")?.query_row([id], |r| r.get(0))?;
            if has.is_none() {
                let (mtime, size) = file_sig(p);
                tx.prepare_cached(
                    "INSERT INTO artwork (person_id, type, storage, path, source, source_mtime, file_size, is_primary, created_at)
                     VALUES (?1, 'profile', 'referenced', ?2, 'local', ?3, ?4, 1, ?5)",
                )?
                .execute(params![id, p, mtime, size, now])?;
                let aid = tx.last_insert_rowid();
                tx.prepare_cached("UPDATE person SET photo_id = ?2 WHERE id = ?1")?.execute(params![id, aid])?;
            }
        }
        Ok(id)
    }

    fn touch_files(&mut self, tx: &Transaction, item_id: i64, files: &[FileIn], now: i64) -> Result<()> {
        for f in files {
            let restored = tx
                .prepare_cached(
                    "UPDATE media_file SET status = 'online', last_seen_at = ?2, size = ?3, mtime = ?4, item_id = coalesce(item_id, ?5)
                     WHERE path = ?1 RETURNING id",
                )?
                .query_row(params![f.path, now, f.size, f.mtime, item_id], |_| Ok(()))
                .optional()?;
            if restored.is_none() {
                self.insert_file(tx, item_id, f, now)?;
            }
        }
        Ok(())
    }

    fn insert_file(&mut self, tx: &Transaction, item_id: i64, f: &FileIn, now: i64) -> Result<i64> {
        tx.prepare_cached(
            "INSERT INTO media_file (item_id, folder_id, path, rel_path, size, mtime, edition, part_number, version_label,
                                     container, duration_ms, video_codec, width, height, hdr_format, probe_state,
                                     status, first_seen_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 'skipped', 'online', ?16, ?16)
             ON CONFLICT (path) DO UPDATE SET
               item_id = excluded.item_id, folder_id = excluded.folder_id, rel_path = excluded.rel_path,
               edition = excluded.edition, part_number = excluded.part_number, version_label = excluded.version_label,
               -- 文件变了需要重新读取技术信息；没变且 ffprobe 已读过时，保留实际读到的值而不用 NFO 里的
               probe_state = CASE WHEN size <> excluded.size OR mtime <> excluded.mtime THEN 'pending' ELSE probe_state END,
               container   = CASE WHEN probe_state = 'ok' AND size = excluded.size AND mtime = excluded.mtime THEN container   ELSE excluded.container END,
               duration_ms = CASE WHEN probe_state = 'ok' AND size = excluded.size AND mtime = excluded.mtime THEN duration_ms ELSE excluded.duration_ms END,
               video_codec = CASE WHEN probe_state = 'ok' AND size = excluded.size AND mtime = excluded.mtime THEN video_codec ELSE excluded.video_codec END,
               width       = CASE WHEN probe_state = 'ok' AND size = excluded.size AND mtime = excluded.mtime THEN width       ELSE excluded.width END,
               height      = CASE WHEN probe_state = 'ok' AND size = excluded.size AND mtime = excluded.mtime THEN height      ELSE excluded.height END,
               hdr_format  = CASE WHEN probe_state = 'ok' AND size = excluded.size AND mtime = excluded.mtime THEN hdr_format  ELSE excluded.hdr_format END,
               size = excluded.size, mtime = excluded.mtime, status = 'online', last_seen_at = excluded.last_seen_at",
        )?
        .execute(params![
            item_id,
            f.folder_id,
            f.path,
            f.rel_path,
            f.size,
            f.mtime,
            f.edition,
            f.part_number,
            f.version_label,
            f.container,
            f.duration_ms,
            f.video_codec,
            f.width,
            f.height,
            f.hdr_format,
            now,
        ])?;
        let id: i64 = tx.prepare_cached("SELECT id FROM media_file WHERE path = ?1")?.query_row([&f.path], |r| r.get(0))?;
        Ok(id)
    }

    fn upsert_files(&mut self, tx: &Transaction, item_id: i64, files: &[FileIn], now: i64) -> Result<()> {
        let mut ids = Vec::new();
        for f in files {
            let fid = self.insert_file(tx, item_id, f, now)?;
            // ffprobe 读过的文件保留内嵌流，只刷新外挂字幕
            let probed: bool = tx
                .prepare_cached("SELECT probe_state = 'ok' FROM media_file WHERE id = ?1")?
                .query_row([fid], |r| r.get(0))?;
            if probed {
                tx.execute("DELETE FROM media_stream WHERE file_id = ?1 AND external_path IS NOT NULL", [fid])?;
            } else {
                tx.execute("DELETE FROM media_stream WHERE file_id = ?1", [fid])?;
            }
            for (i, s) in f.streams.iter().enumerate().filter(|(_, s)| !probed || s.external_path.is_some()) {
                tx.prepare_cached(
                    "INSERT INTO media_stream (file_id, stream_index, type, codec, language, title, channels, is_forced, external_path)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )?
                .execute(params![
                    fid,
                    if s.external_path.is_some() { None } else { Some(i as i64) },
                    s.kind,
                    s.codec,
                    s.language,
                    s.title,
                    s.channels,
                    s.is_forced,
                    s.external_path
                ])?;
            }
            ids.push((fid, f.height.unwrap_or(0), f.part_number.unwrap_or(0)));
        }
        // 默认播放版本：分辨率最高者；分段影片取第 1 段
        ids.sort_by_key(|(_, h, part)| (std::cmp::Reverse(*h), *part));
        if let Some((primary, _, _)) = ids.first() {
            tx.execute("UPDATE media_file SET is_primary = (id = ?2) WHERE item_id = ?1", params![item_id, primary])?;
        }
        Ok(())
    }

    fn sync_artworks(
        &mut self,
        tx: &Transaction,
        item_id: i64,
        arts: &[ArtworkIn],
        locked: &HashSet<String>,
        now: i64,
    ) -> Result<()> {
        let mut existing: HashMap<String, (i64, Option<i64>)> = HashMap::new();
        {
            let mut s = tx.prepare_cached(
                "SELECT id, path, source_mtime FROM artwork WHERE item_id = ?1 AND storage = 'referenced' AND source = 'local'",
            )?;
            for r in s.query_map([item_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?)))? {
                let (id, path, mt) = r?;
                existing.insert(path, (id, mt));
            }
        }
        let mut seen = HashSet::new();
        let mut order: HashMap<&str, i64> = HashMap::new();
        for a in arts {
            let so = order.entry(a.kind.as_str()).or_insert(0);
            match existing.get(&a.path) {
                Some((id, mt)) => {
                    seen.insert(*id);
                    let changed = *mt != Some(a.mtime);
                    tx.prepare_cached(
                        "UPDATE artwork SET type = ?2, sort_order = ?3, source_mtime = ?4, file_size = ?5,
                           thumbs_ready = CASE WHEN ?6 THEN 0 ELSE thumbs_ready END,
                           analyze_error = CASE WHEN ?6 THEN NULL ELSE analyze_error END
                         WHERE id = ?1",
                    )?
                    .execute(params![id, a.kind, *so, a.mtime, a.size, changed])?;
                }
                None => {
                    tx.prepare_cached(
                        "INSERT INTO artwork (item_id, type, storage, path, source, source_mtime, file_size, sort_order, created_at,
                                              analyze_error)
                         VALUES (?1, ?2, 'referenced', ?3, 'local', ?4, ?5, ?6, ?7, ?8)",
                    )?
                    .execute(params![
                        item_id,
                        a.kind,
                        a.path,
                        a.mtime,
                        a.size,
                        *so,
                        now,
                        if a.size == 0 { Some("文件为空") } else { None }
                    ])?;
                    seen.insert(tx.last_insert_rowid());
                }
            }
            *so += 1;
        }
        for (id, _) in existing.values() {
            if !seen.contains(id) {
                tx.execute("DELETE FROM artwork WHERE id = ?1", [id])?;
            }
        }

        // 主图：用户锁定了就保留，否则每种类型取排序第一的有效图片
        for (kind, col, lock) in [("poster", "poster_id", "poster"), ("backdrop", "backdrop_id", "backdrop"), ("logo", "logo_id", "logo")] {
            let current: Option<i64> =
                tx.query_row(&format!("SELECT {col} FROM item WHERE id = ?1"), [item_id], |r| r.get(0))?;
            let current_valid = match current {
                Some(id) => tx
                    .query_row("SELECT 1 FROM artwork WHERE id = ?1 AND analyze_error IS NULL AND hidden = 0", [id], |_| Ok(()))
                    .optional()?
                    .is_some(),
                None => false,
            };
            if locked.contains(lock) && current_valid {
                continue;
            }
            let pick: Option<i64> = tx
                .prepare_cached(
                    "SELECT id FROM artwork WHERE item_id = ?1 AND type = ?2 AND analyze_error IS NULL AND hidden = 0
                     ORDER BY source = 'local' DESC, sort_order LIMIT 1",
                )?
                .query_row(params![item_id, kind], |r| r.get(0))
                .optional()?;
            tx.execute("UPDATE artwork SET is_primary = 0 WHERE item_id = ?1 AND type = ?2 AND is_primary = 1", params![item_id, kind])?;
            if let Some(p) = pick {
                tx.execute("UPDATE artwork SET is_primary = 1 WHERE id = ?1", [p])?;
            }
            tx.execute(&format!("UPDATE item SET {col} = ?2 WHERE id = ?1"), params![item_id, pick])?;
        }
        Ok(())
    }

    /// 重新计算列表与卡片用的冗余字段
    pub(crate) fn refresh_item_stats(&self, tx: &Transaction, item_id: i64) -> Result<()> {
        crate::disk::refresh_item_stats(tx, item_id)
    }

    fn index_collection(&self, tx: &Transaction, id: i64, name: &str) -> Result<()> {
        tx.prepare_cached("DELETE FROM search_index WHERE entity = 'collection' AND entity_id = ?1")?.execute([id])?;
        tx.prepare_cached("INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('collection', ?1, ?2, ?3, '')")?
            .execute(params![id, spaced_cjk(name), pinyin_search_terms(name)])?;
        Ok(())
    }

    /// 扫描结束：本次扫描范围内没被看到的文件标记为离线。
    /// scopes 为 (library_folder id, 子路径前缀)；前缀为 None 表示整个媒体库文件夹。
    pub fn finish(&mut self, scopes: &[(i64, Option<String>)]) -> Result<ImportStats> {
        let mut conn = self.db.writer();
        let tx = conn.transaction()?;
        let mut affected = HashSet::new();
        for (fid, prefix) in scopes {
            let mut s = tx.prepare(
                "UPDATE media_file SET status = 'missing'
                 WHERE folder_id = ?1 AND status = 'online' AND last_seen_at < ?2
                   AND (?3 IS NULL OR substr(path, 1, length(?3)) = ?3)
                 RETURNING item_id",
            )?;
            for r in s.query_map(params![fid, self.scan_started, prefix], |r| r.get::<_, Option<i64>>(0))? {
                self.stats.missing_files += 1;
                if let Some(id) = r? {
                    affected.insert(id);
                }
            }
            if prefix.is_none() {
                tx.execute("UPDATE library_folder SET last_scan_at = ?2 WHERE id = ?1", params![fid, now_ms()])?;
            }
        }
        for id in affected {
            self.refresh_item_stats(&tx, id)?;
        }
        tx.commit()?;
        Ok(self.stats.clone())
    }
}

fn file_sig(path: &str) -> (Option<i64>, Option<i64>) {
    match std::fs::metadata(path) {
        Ok(m) => (
            m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64),
            Some(m.len() as i64),
        ),
        Err(_) => (None, None),
    }
}

/// 重建一部影片的搜索索引：标题、原名、标识名、别名、主要演职员
pub(crate) fn index_item(tx: &rusqlite::Connection, item_id: i64) -> Result<()> {
    let (title, original, scrape): (String, Option<String>, Option<String>) = tx.query_row(
        "SELECT title, original_title, scrape_name FROM item WHERE id = ?1",
        [item_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut titles = vec![title.clone()];
    titles.extend(original);
    titles.extend(scrape);
    {
        let mut s = tx.prepare_cached("SELECT title FROM item_title WHERE item_id = ?1")?;
        for t in s.query_map([item_id], |r| r.get::<_, String>(0))? {
            titles.push(t?);
        }
    }
    let people: Vec<String> = {
        let mut s = tx.prepare_cached(
            "SELECT p.name FROM credit c JOIN person p ON p.id = c.person_id
             WHERE c.item_id = ?1 AND (c.role = 'director' OR (c.role = 'actor' AND c.sort_order < 8))",
        )?;
        let rows = s.query_map([item_id], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let all_titles = titles.join(" | ");
    tx.prepare_cached("DELETE FROM search_index WHERE entity = 'item' AND entity_id = ?1")?.execute([item_id])?;
    tx.prepare_cached("INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('item', ?1, ?2, ?3, ?4)")?
        .execute(params![
            item_id,
            spaced_cjk(&all_titles),
            titles.iter().map(|t| pinyin_search_terms(t)).collect::<Vec<_>>().join(" "),
            spaced_cjk(&people.join(" | ")),
        ])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_file_import(path: &str, sig: &str, height: Option<i64>) -> MovieImport {
        MovieImport {
            library_id: 1,
            folder_path: "H:\\test-movie".into(),
            scan_sig: sig.into(),
            metadata_skipped: false,
            meta: MovieMeta { title: "阿甘正传".into(), ..Default::default() },
            files: vec![FileIn {
                folder_id: 1,
                path: path.into(),
                rel_path: path.into(),
                size: 10,
                mtime: 1,
                height,
                ..Default::default()
            }],
            artworks: Vec::new(),
            extras: Vec::new(),
            user: NfoUserData::default(),
        }
    }

    #[test]
    fn split_sibling_file_out_of_claimed_item() {
        let db = Db::open_in_memory().unwrap();
        {
            let w = db.writer();
            w.execute_batch(
                "INSERT INTO library (id, name, kind, created_at) VALUES (1, 'L', 'movie', 1);
                 INSERT INTO library_folder (id, library_id, path) VALUES (1, 1, 'H:\\test-movie');
                 INSERT INTO item (id, uid, kind, library_id, title, added_at, updated_at, scan_sig)
                   VALUES (1, 'a', 'movie', 1, '阿甘正传', 1, 1, 'old');
                 INSERT INTO media_file (id, item_id, folder_id, path, rel_path, size, mtime, is_primary, first_seen_at, last_seen_at)
                   VALUES (1, 1, 1, 'H:\\test-movie\\阿甘正传.mkv', '阿甘正传.mkv', 10, 1, 1, 1, 1),
                          (2, 1, 1, 'H:\\test-movie\\阿甘正传 - 重复.mkv', '阿甘正传 - 重复.mkv', 10, 1, 0, 1, 1);",
            )
            .unwrap();
        }
        let mut imp = Importer::new(&db).unwrap();
        imp.import_batch(&[
            single_file_import("H:\\test-movie\\阿甘正传.mkv", "sigA", Some(1080)),
            single_file_import("H:\\test-movie\\阿甘正传 - 重复.mkv", "sigB", None),
        ])
        .unwrap();
        let c = db.reader();
        let items: i64 = c.query_row("SELECT count(*) FROM item", [], |r| r.get(0)).unwrap();
        let old_files: i64 = c.query_row("SELECT count(*) FROM media_file WHERE item_id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(items, 2);
        assert_eq!(old_files, 1);
        let new_path: String = c
            .query_row("SELECT path FROM media_file WHERE item_id <> 1", [], |r| r.get(0))
            .unwrap();
        assert!(new_path.contains("重复"));
    }
}
