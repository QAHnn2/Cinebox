//! 清理影片元数据：清空刮削得到的文字信息、类型、标签、演职员、评分和图片，
//! 保留本地文件、观看状态、收藏、用户评分和片单。清理前会生成快照，支持撤销恢复。

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::import::index_item;
use crate::text::pinyin_full;
use crate::{now_ms, Db, Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemMeta {
    title: String,
    original_title: Option<String>,
    sort_title: Option<String>,
    tagline: Option<String>,
    overview: Option<String>,
    year: Option<i64>,
    release_date: Option<String>,
    runtime_min: Option<i64>,
    content_rating: Option<String>,
    original_language: Option<String>,
    status: Option<String>,
    rating: Option<f64>,
    poster_id: Option<i64>,
    backdrop_id: Option<i64>,
    logo_id: Option<i64>,
    pinyin: Option<String>,
    match_state: String,
    locked_fields: String,
    scrape_state: String,
    scraped_at: Option<i64>,
    scrape_note: Option<String>,
    metadata_at: Option<i64>,
    dvdcover_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtworkState {
    id: i64,
    hidden: i64,
    is_primary: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreditRow {
    person_id: i64,
    role: String,
    character: Option<String>,
    job: Option<String>,
    is_voice: i64,
    sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitleRow {
    title: String,
    language: Option<String>,
    region: Option<String>,
    kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalIdRow {
    provider: String,
    value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttrRow {
    namespace: String,
    key: String,
    value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieMetaSnapshot {
    item_id: i64,
    item: ItemMeta,
    artwork: Vec<ArtworkState>,
    genres: Vec<(i64, i64)>,
    tags: Vec<i64>,
    countries: Vec<String>,
    studios: Vec<i64>,
    ratings: Vec<(String, f64, Option<i64>)>,
    credits: Vec<CreditRow>,
    external_ids: Vec<ExternalIdRow>,
    titles: Vec<TitleRow>,
    attrs: Vec<AttrRow>,
}

fn snapshot_one(c: &Connection, id: i64) -> Result<Option<MovieMetaSnapshot>> {
    let item = c
        .query_row(
            "SELECT title, original_title, sort_title, tagline, overview, year, release_date, runtime_min,
                    content_rating, original_language, status, rating, poster_id, backdrop_id, logo_id,
                    pinyin, match_state, locked_fields, scrape_state, scraped_at, scrape_note, metadata_at, dvdcover_id
             FROM item WHERE id = ?1",
            [id],
            |r| {
                Ok(ItemMeta {
                    title: r.get(0)?,
                    original_title: r.get(1)?,
                    sort_title: r.get(2)?,
                    tagline: r.get(3)?,
                    overview: r.get(4)?,
                    year: r.get(5)?,
                    release_date: r.get(6)?,
                    runtime_min: r.get(7)?,
                    content_rating: r.get(8)?,
                    original_language: r.get(9)?,
                    status: r.get(10)?,
                    rating: r.get(11)?,
                    poster_id: r.get(12)?,
                    backdrop_id: r.get(13)?,
                    logo_id: r.get(14)?,
                    pinyin: r.get(15)?,
                    match_state: r.get(16)?,
                    locked_fields: r.get(17)?,
                    scrape_state: r.get(18)?,
                    scraped_at: r.get(19)?,
                    scrape_note: r.get(20)?,
                    metadata_at: r.get(21)?,
                    dvdcover_id: r.get(22)?,
                })
            },
        )
        .optional()?;
    let Some(item) = item else { return Ok(None) };

    let q = |sql: &str| c.prepare(sql);
    let mut s = q("SELECT id, hidden, is_primary FROM artwork WHERE item_id = ?1")?;
    let artwork = s.query_map([id], |r| Ok(ArtworkState { id: r.get(0)?, hidden: r.get(1)?, is_primary: r.get(2)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT genre_id, sort_order FROM item_genre WHERE item_id = ?1")?;
    let genres = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT tag_id FROM item_tag WHERE item_id = ?1")?;
    let tags = s.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT country FROM item_country WHERE item_id = ?1")?;
    let countries = s.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT studio_id FROM item_studio WHERE item_id = ?1")?;
    let studios = s.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT source, value, votes FROM item_rating WHERE item_id = ?1")?;
    let ratings = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT person_id, role, character, job, is_voice, sort_order FROM credit WHERE item_id = ?1")?;
    let credits = s
        .query_map([id], |r| {
            Ok(CreditRow { person_id: r.get(0)?, role: r.get(1)?, character: r.get(2)?, job: r.get(3)?, is_voice: r.get(4)?, sort_order: r.get(5)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT provider, value FROM external_id WHERE item_id = ?1")?;
    let external_ids = s.query_map([id], |r| Ok(ExternalIdRow { provider: r.get(0)?, value: r.get(1)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT title, language, region, kind FROM item_title WHERE item_id = ?1")?;
    let titles = s.query_map([id], |r| Ok(TitleRow { title: r.get(0)?, language: r.get(1)?, region: r.get(2)?, kind: r.get(3)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = q("SELECT namespace, key, value FROM item_attr WHERE item_id = ?1")?;
    let attrs = s.query_map([id], |r| Ok(AttrRow { namespace: r.get(0)?, key: r.get(1)?, value: r.get(2)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(MovieMetaSnapshot { item_id: id, item, artwork, genres, tags, countries, studios, ratings, credits, external_ids, titles, attrs }))
}

impl Db {
    /// 读取影片元数据快照（用于撤销清理）
    pub fn snapshot_movie_metadata(&self, ids: &[i64]) -> Result<Vec<MovieMetaSnapshot>> {
        let c = self.reader();
        let mut out = Vec::new();
        for &id in ids {
            if let Some(snap) = snapshot_one(&c, id)? {
                out.push(snap);
            }
        }
        Ok(out)
    }

    /// 清空刮削得到的元数据，保留文件、用户状态与刮削名。返回实际清理的影片 id。
    pub fn clear_movie_metadata(&self, ids: &[i64]) -> Result<Vec<i64>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut changed = Vec::new();
        let now = now_ms();
        for &id in ids {
            let (scrape_name, title): (Option<String>, String) = tx
                .query_row("SELECT scrape_name, title FROM item WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?
                .ok_or_else(|| Error::NotFound(format!("影片 {id}")))?;
            let fallback = scrape_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&title).to_string();
            let pinyin = pinyin_full(&fallback);
            tx.execute(
                "UPDATE item SET title = ?2, original_title = NULL, sort_title = NULL, tagline = NULL, overview = NULL,
                                 year = NULL, release_date = NULL, runtime_min = NULL, content_rating = NULL,
                                 original_language = NULL, status = NULL, rating = NULL, pinyin = ?3,
                                 poster_id = NULL, backdrop_id = NULL, logo_id = NULL, dvdcover_id = NULL,
                                 match_state = 'unmatched', locked_fields = '[]',
                                 scrape_state = 'none', scraped_at = NULL, scrape_note = NULL, metadata_at = NULL,
                                 updated_at = ?4
                 WHERE id = ?1",
                params![id, fallback, pinyin, now],
            )?;
            tx.execute("UPDATE artwork SET hidden = 1, is_primary = 0 WHERE item_id = ?1", [id])?;
            for table in ["item_genre", "item_tag", "item_country", "item_studio", "item_rating", "credit", "external_id", "item_title", "item_attr"] {
                tx.execute(&format!("DELETE FROM {table} WHERE item_id = ?1"), [id])?;
            }
            index_item(&tx, id)?;
            changed.push(id);
        }
        tx.commit()?;
        Ok(changed)
    }

    /// 按快照恢复被清理的元数据
    pub fn restore_movie_metadata(&self, snaps: &[MovieMetaSnapshot]) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        for s in snaps {
            let id = s.item_id;
            let m = &s.item;
            tx.execute(
                "UPDATE item SET title = ?2, original_title = ?3, sort_title = ?4, tagline = ?5, overview = ?6,
                                 year = ?7, release_date = ?8, runtime_min = ?9, content_rating = ?10,
                                 original_language = ?11, status = ?12, rating = ?13,
                                 poster_id = ?14, backdrop_id = ?15, logo_id = ?16, pinyin = ?17,
                                 match_state = ?18, locked_fields = ?19, scrape_state = ?20, scraped_at = ?21,
                                 scrape_note = ?22, metadata_at = ?23, updated_at = ?24, dvdcover_id = ?25
                 WHERE id = ?1",
                params![
                    id, m.title, m.original_title, m.sort_title, m.tagline, m.overview, m.year, m.release_date,
                    m.runtime_min, m.content_rating, m.original_language, m.status, m.rating, m.poster_id,
                    m.backdrop_id, m.logo_id, m.pinyin, m.match_state, m.locked_fields, m.scrape_state,
                    m.scraped_at, m.scrape_note, m.metadata_at, now_ms(), m.dvdcover_id
                ],
            )?;
            for a in &s.artwork {
                tx.execute("UPDATE artwork SET hidden = ?2, is_primary = ?3 WHERE id = ?1", params![a.id, a.hidden, a.is_primary])?;
            }
            for table in ["item_genre", "item_tag", "item_country", "item_studio", "item_rating", "credit", "external_id", "item_title", "item_attr"] {
                tx.execute(&format!("DELETE FROM {table} WHERE item_id = ?1"), [id])?;
            }
            for (genre_id, sort_order) in &s.genres {
                tx.execute("INSERT OR IGNORE INTO item_genre (item_id, genre_id, sort_order) VALUES (?1, ?2, ?3)", params![id, genre_id, sort_order])?;
            }
            for tag_id in &s.tags {
                tx.execute("INSERT OR IGNORE INTO item_tag (item_id, tag_id) VALUES (?1, ?2)", params![id, tag_id])?;
            }
            for country in &s.countries {
                tx.execute("INSERT OR IGNORE INTO item_country (item_id, country) VALUES (?1, ?2)", params![id, country])?;
            }
            for studio_id in &s.studios {
                tx.execute("INSERT OR IGNORE INTO item_studio (item_id, studio_id) VALUES (?1, ?2)", params![id, studio_id])?;
            }
            for (source, value, votes) in &s.ratings {
                tx.execute("INSERT OR REPLACE INTO item_rating (item_id, source, value, votes) VALUES (?1, ?2, ?3, ?4)", params![id, source, value, votes])?;
            }
            for cr in &s.credits {
                tx.execute(
                    "INSERT OR IGNORE INTO credit (item_id, person_id, role, character, job, is_voice, sort_order)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![id, cr.person_id, cr.role, cr.character, cr.job, cr.is_voice, cr.sort_order],
                )?;
            }
            for e in &s.external_ids {
                tx.execute("INSERT OR IGNORE INTO external_id (item_id, provider, value) VALUES (?1, ?2, ?3)", params![id, e.provider, e.value])?;
            }
            for t in &s.titles {
                tx.execute(
                    "INSERT INTO item_title (item_id, title, language, region, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, t.title, t.language, t.region, t.kind],
                )?;
            }
            for a in &s.attrs {
                tx.execute("INSERT OR REPLACE INTO item_attr (item_id, namespace, key, value) VALUES (?1, ?2, ?3, ?4)", params![id, a.namespace, a.key, a.value])?;
            }
            index_item(&tx, id)?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_and_restore_metadata() {
        let db = Db::open_in_memory().unwrap();
        db.writer()
            .execute_batch(
                "INSERT INTO library (id, name, kind, created_at) VALUES (1, 'A', 'movie', 0);
                 INSERT INTO item (id, uid, kind, library_id, title, original_title, overview, year, poster_id, scrape_name, scrape_state, added_at, updated_at)
                   VALUES (1, 'u1', 'movie', 1, '旧标题', 'Old', '旧简介', 1999, NULL, 'NEW-001', 'success', 0, 0);
                 INSERT INTO artwork (id, item_id, type, storage, path, source, is_primary, hidden, created_at)
                   VALUES (10, 1, 'poster', 'referenced', 'a.jpg', 'local', 1, 0, 0);
                 UPDATE item SET poster_id = 10 WHERE id = 1;
                 INSERT OR IGNORE INTO genre (id, slug, name) VALUES (1, 'war', '战争');
                 INSERT INTO item_genre (item_id, genre_id, sort_order) VALUES (1, 1, 0);
                 INSERT INTO item_rating (item_id, source, value) VALUES (1, 'tmdb', 8.5);
                 INSERT INTO person (id, uid, name, created_at, updated_at) VALUES (1, 'p1', '演员', 0, 0);
                 INSERT INTO credit (item_id, person_id, role, sort_order) VALUES (1, 1, 'actor', 0);
                 INSERT INTO external_id (item_id, provider, value) VALUES (1, 'tmdb', '123');
                 INSERT INTO item_title (item_id, title, kind) VALUES (1, '别名', 'alias');
                 INSERT INTO item_attr (item_id, namespace, key, value) VALUES (1, 'test', 'k', 'v');
                 INSERT INTO user_data (item_id, played, favorite, user_rating, updated_at) VALUES (1, 1, 1, 8, 0);",
            )
            .unwrap();
        let snaps = db.snapshot_movie_metadata(&[1]).unwrap();
        assert_eq!(snaps.len(), 1);
        assert_eq!(db.clear_movie_metadata(&[1]).unwrap(), vec![1]);

        let (title, overview, poster, scrape): (String, Option<String>, Option<i64>, String) = db
            .reader()
            .query_row("SELECT title, overview, poster_id, scrape_name FROM item WHERE id = 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap();
        assert_eq!(title, "NEW-001");
        assert!(overview.is_none());
        assert!(poster.is_none());
        assert_eq!(scrape, "NEW-001");
        let c = db.reader();
        for sql in [
            "SELECT count(*) FROM item_genre WHERE item_id = 1",
            "SELECT count(*) FROM item_rating WHERE item_id = 1",
            "SELECT count(*) FROM credit WHERE item_id = 1",
            "SELECT count(*) FROM external_id WHERE item_id = 1",
            "SELECT count(*) FROM item_title WHERE item_id = 1",
            "SELECT count(*) FROM item_attr WHERE item_id = 1",
        ] {
            let n: i64 = c.query_row(sql, [], |r| r.get(0)).unwrap();
            assert_eq!(n, 0, "{sql}");
        }
        let hidden: i64 = c.query_row("SELECT hidden FROM artwork WHERE id = 10", [], |r| r.get(0)).unwrap();
        assert_eq!(hidden, 1);
        let ud: (i64, i64, f64) = c.query_row("SELECT played, favorite, user_rating FROM user_data WHERE item_id = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(ud, (1, 1, 8.0));
        drop(c);

        let json = serde_json::to_value(&snaps).unwrap();
        let back: Vec<MovieMetaSnapshot> = serde_json::from_value(json).unwrap();
        db.restore_movie_metadata(&back).unwrap();
        let (title, overview, poster, hidden): (String, Option<String>, Option<i64>, i64) = db
            .reader()
            .query_row(
                "SELECT i.title, i.overview, i.poster_id, a.hidden FROM item i JOIN artwork a ON a.id = 10 WHERE i.id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(title, "旧标题");
        assert_eq!(overview.as_deref(), Some("旧简介"));
        assert_eq!(poster, Some(10));
        assert_eq!(hidden, 0);
        let c = db.reader();
        for sql in [
            "SELECT count(*) FROM item_genre WHERE item_id = 1",
            "SELECT count(*) FROM item_rating WHERE item_id = 1",
            "SELECT count(*) FROM credit WHERE item_id = 1",
            "SELECT count(*) FROM external_id WHERE item_id = 1",
            "SELECT count(*) FROM item_title WHERE item_id = 1",
            "SELECT count(*) FROM item_attr WHERE item_id = 1",
        ] {
            let n: i64 = c.query_row(sql, [], |r| r.get(0)).unwrap();
            assert_eq!(n, 1, "{sql}");
        }
    }
}


