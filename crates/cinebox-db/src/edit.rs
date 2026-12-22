//! 用户编辑：影片元数据、媒体库启用、人物别名与合并。
//!
//! 编辑过的影片字段记入 item.locked_fields，之后的扫描不再覆盖（见 import.rs）。

use std::collections::BTreeSet;

use rusqlite::{params, OptionalExtension};
use serde::Deserialize;

use crate::import::index_item;
use crate::text::{pinyin_full, pinyin_search_terms, spaced_cjk};
use crate::{now_ms, Db, Error, Result};

/// 影片编辑：只包含要修改的字段。字符串字段传空串表示清空。
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MoviePatch {
    pub scrape_name: Option<String>,
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub year: Option<Option<i64>>,
    pub release_date: Option<String>,
    pub runtime: Option<Option<i64>>,
    pub content_rating: Option<String>,
    pub tagline: Option<String>,
    pub overview: Option<String>,
    pub genres: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
}

fn opt_text(s: &str) -> Option<&str> {
    let t = s.trim();
    (!t.is_empty()).then_some(t)
}

impl Db {
    pub fn update_movie(&self, id: i64, p: &MoviePatch) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let locked: String = tx
            .query_row("SELECT locked_fields FROM item WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("影片 {id}")))?;
        let mut locked: BTreeSet<String> = serde_json::from_str(&locked).unwrap_or_default();

        // (列名, 锁定字段名, 新值)
        let mut text_fields: Vec<(&str, &str, Option<&str>)> = Vec::new();
        if let Some(v) = &p.title {
            let t = opt_text(v).ok_or_else(|| Error::Invalid("标题不能为空".into()))?;
            text_fields.push(("title", "title", Some(t)));
        }
        if let Some(v) = &p.scrape_name {
            let t = opt_text(v).ok_or_else(|| Error::Invalid("标识名不能为空".into()))?;
            text_fields.push(("scrape_name", "scrapeName", Some(t)));
        }
        for (col, key, v) in [
            ("original_title", "originalTitle", &p.original_title),
            ("sort_title", "sortTitle", &p.sort_title),
            ("release_date", "releaseDate", &p.release_date),
            ("content_rating", "contentRating", &p.content_rating),
            ("tagline", "tagline", &p.tagline),
            ("overview", "overview", &p.overview),
        ] {
            if let Some(v) = v {
                text_fields.push((col, key, opt_text(v)));
            }
        }
        for (col, key, v) in &text_fields {
            // 列名来自上面的固定列表，不是用户输入
            tx.execute(&format!("UPDATE item SET {col} = ?2 WHERE id = ?1"), params![id, v])?;
            locked.insert((*key).to_string());
        }
        if let Some(y) = p.year {
            if y.is_some_and(|y| !(1870..=2100).contains(&y)) {
                return Err(Error::Invalid("年份不合理".into()));
            }
            tx.execute("UPDATE item SET year = ?2 WHERE id = ?1", params![id, y])?;
            locked.insert("year".into());
        }
        if let Some(r) = p.runtime {
            tx.execute("UPDATE item SET runtime_min = ?2 WHERE id = ?1", params![id, r.filter(|m| *m > 0)])?;
            locked.insert("runtime".into());
        }
        if let Some(gs) = &p.genres {
            tx.execute("DELETE FROM item_genre WHERE item_id = ?1", [id])?;
            for (i, g) in gs.iter().filter_map(|g| opt_text(g)).enumerate() {
                let gid: Option<i64> = tx
                    .query_row("SELECT id FROM genre WHERE name = ?1 OR slug = ?1", [g], |r| r.get(0))
                    .optional()?;
                let gid = match gid {
                    Some(x) => x,
                    None => {
                        let slug = format!("x-{}", pinyin_full(g).replace(' ', "-"));
                        tx.execute("INSERT OR IGNORE INTO genre (slug, name) VALUES (?1, ?2)", params![slug, g])?;
                        tx.query_row("SELECT id FROM genre WHERE slug = ?1", [&slug], |r| r.get(0))?
                    }
                };
                tx.execute(
                    "INSERT OR IGNORE INTO item_genre (item_id, genre_id, sort_order) VALUES (?1, ?2, ?3)",
                    params![id, gid, i as i64],
                )?;
            }
            locked.insert("genres".into());
        }
        if let Some(ts) = &p.tags {
            tx.execute("DELETE FROM item_tag WHERE item_id = ?1", [id])?;
            for t in ts.iter().filter_map(|t| opt_text(t)) {
                tx.execute("INSERT OR IGNORE INTO tag (name, created_at) VALUES (?1, ?2)", params![t, now_ms()])?;
                tx.execute("INSERT OR IGNORE INTO item_tag (item_id, tag_id) SELECT ?1, id FROM tag WHERE name = ?2", params![id, t])?;
            }
            tx.execute("DELETE FROM tag WHERE id NOT IN (SELECT DISTINCT tag_id FROM item_tag)", [])?;
            locked.insert("tags".into());
        }

        // 排序用拼音随标题 / 排序标题变化
        let (title, sort): (String, Option<String>) =
            tx.query_row("SELECT title, sort_title FROM item WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        tx.execute(
            "UPDATE item SET pinyin = ?2, locked_fields = ?3, updated_at = ?4, match_state = 'confirmed' WHERE id = ?1",
            params![id, pinyin_full(sort.as_deref().unwrap_or(&title)), serde_json::to_string(&locked)?, now_ms()],
        )?;
        index_item(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    // ───────────────────────── 媒体库启用 ─────────────────────────

    pub fn set_library_enabled(&self, id: i64, enabled: bool) -> Result<()> {
        let n = self.writer().execute("UPDATE library SET enabled = ?2 WHERE id = ?1", params![id, enabled])?;
        if n == 0 {
            return Err(Error::NotFound(format!("媒体库 {id}")));
        }
        Ok(())
    }

    pub fn set_library_watch(&self, id: i64, watch: bool) -> Result<()> {
        self.writer().execute("UPDATE library_folder SET watch_enabled = ?2 WHERE library_id = ?1", params![id, watch])?;
        Ok(())
    }

    /// 需要监听的文件夹：启用的库中开启了监听的文件夹
    pub fn watched_folders(&self) -> Result<Vec<String>> {
        let c = self.reader();
        let mut s = c.prepare(
            "SELECT f.path FROM library_folder f JOIN library l ON l.id = f.library_id WHERE l.enabled = 1 AND f.watch_enabled = 1",
        )?;
        let r = s.query_map([], |r| r.get(0))?;
        Ok(r.collect::<rusqlite::Result<_>>()?)
    }

    pub fn library_enabled(&self, id: i64) -> Result<bool> {
        self.reader()
            .query_row("SELECT enabled FROM library WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("媒体库 {id}")))
    }

    // ───────────────────────── 演职员 ─────────────────────────

    /// 把已存在的人物添加为影片的演员（role = actor）。已存在同职务记录时返回错误。
    pub fn add_actor(&self, item: i64, person: i64) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let _: i64 = tx
            .query_row("SELECT id FROM item WHERE id = ?1", [item], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("影片 {item}")))?;
        let name: String = tx
            .query_row("SELECT name FROM person WHERE id = ?1", [person], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::Invalid("只能选择片库中已存在的演员".into()))?;
        let dup: Option<i64> = tx
            .query_row(
                "SELECT id FROM credit WHERE item_id = ?1 AND person_id = ?2 AND role = 'actor' LIMIT 1",
                params![item, person],
                |r| r.get(0),
            )
            .optional()?;
        if dup.is_some() {
            return Err(Error::Invalid(format!("“{name}”已经在这部影片的演员列表中")));
        }
        let next: i64 = tx.query_row(
            "SELECT coalesce(max(sort_order), -1) + 1 FROM credit WHERE item_id = ?1",
            [item],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO credit (item_id, person_id, role, sort_order) VALUES (?1, ?2, 'actor', ?3)",
            params![item, person, next],
        )?;
        tx.execute("UPDATE item SET updated_at = ?2 WHERE id = ?1", params![item, now_ms()])?;
        index_item(&tx, item)?;
        tx.commit()?;
        Ok(())
    }

    // ───────────────────────── 人物别名与合并 ─────────────────────────

    pub(crate) fn reindex_person_pub(tx: &rusqlite::Connection, id: i64) -> Result<()> {
        Self::reindex_person(tx, id)
    }

    fn reindex_person(tx: &rusqlite::Connection, id: i64) -> Result<()> {
        let (name, original): (String, Option<String>) =
            tx.query_row("SELECT name, original_name FROM person WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut names = vec![name];
        names.extend(original);
        let mut s = tx.prepare("SELECT name FROM person_alias WHERE person_id = ?1")?;
        for a in s.query_map([id], |r| r.get::<_, String>(0))? {
            names.push(a?);
        }
        let joined = names.join(" | ");
        tx.execute("DELETE FROM search_index WHERE entity = 'person' AND entity_id = ?1", [id])?;
        tx.execute(
            "INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('person', ?1, ?2, ?3, '')",
            params![id, spaced_cjk(&joined), names.iter().map(|n| pinyin_search_terms(n)).collect::<Vec<_>>().join(" ")],
        )?;
        Ok(())
    }

    /// 重建出现了某人物的影片的索引（影片索引里含主要演职员姓名）
    fn reindex_items_of(tx: &rusqlite::Connection, person_id: i64) -> Result<()> {
        let ids: Vec<i64> = {
            let mut s = tx.prepare("SELECT DISTINCT item_id FROM credit WHERE person_id = ?1")?;
            let r = s.query_map([person_id], |r| r.get(0))?;
            r.collect::<rusqlite::Result<_>>()?
        };
        for id in ids {
            index_item(tx, id)?;
        }
        Ok(())
    }

    pub fn add_person_alias(&self, id: i64, alias: &str) -> Result<()> {
        let alias = opt_text(alias).ok_or_else(|| Error::Invalid("别名不能为空".into()))?;
        let mut c = self.writer();
        let tx = c.transaction()?;
        let name: String = tx
            .query_row("SELECT name FROM person WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("人物 {id}")))?;
        if name.eq_ignore_ascii_case(alias) {
            return Ok(());
        }
        // 别名已经是另一个人物的名字时，提示用合并
        let other: Option<i64> = tx
            .query_row("SELECT id FROM person WHERE name = ?1 COLLATE NOCASE AND id <> ?2", params![alias, id], |r| r.get(0))
            .optional()?;
        if other.is_some() {
            return Err(Error::Invalid(format!("“{alias}”已是另一位人物，请使用“关联人物”把两者合并")));
        }
        tx.execute("INSERT OR IGNORE INTO person_alias (person_id, name) VALUES (?1, ?2)", params![id, alias])?;
        Self::reindex_person(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_person_alias(&self, id: i64, alias: &str) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM person_alias WHERE person_id = ?1 AND name = ?2", params![id, alias])?;
        Self::reindex_person(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    /// 把 source 合并进 target：演职员记录、头像、外部 ID 转移到 target，
    /// source 的姓名与别名成为 target 的别名，之后扫描遇到这些名字会归到 target。
    pub fn merge_people(&self, target: i64, source: i64) -> Result<()> {
        if target == source {
            return Err(Error::Invalid("不能与自己合并".into()));
        }
        let mut c = self.writer();
        let tx = c.transaction()?;
        let get = |id: i64| -> Result<(String, Option<String>, Option<i64>)> {
            tx.query_row("SELECT name, original_name, photo_id FROM person WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("人物 {id}")))
        };
        let (t_name, t_orig, t_photo) = get(target)?;
        let (s_name, s_orig, _) = get(source)?;

        // 演职员：同一部影片同一职务同一角色的重复记录以 target 为准
        tx.execute("UPDATE OR IGNORE credit SET person_id = ?1 WHERE person_id = ?2", params![target, source])?;
        tx.execute("DELETE FROM credit WHERE person_id = ?1", [source])?;

        tx.execute("UPDATE artwork SET person_id = ?1, is_primary = 0 WHERE person_id = ?2", params![target, source])?;
        if t_photo.is_none() {
            let pick: Option<i64> = tx
                .query_row("SELECT id FROM artwork WHERE person_id = ?1 AND analyze_error IS NULL ORDER BY sort_order LIMIT 1", [target], |r| r.get(0))
                .optional()?;
            if let Some(a) = pick {
                tx.execute("UPDATE artwork SET is_primary = 1 WHERE id = ?1", [a])?;
                tx.execute("UPDATE person SET photo_id = ?2 WHERE id = ?1", params![target, a])?;
            }
        }
        tx.execute("UPDATE OR IGNORE external_id SET person_id = ?1 WHERE person_id = ?2", params![target, source])?;

        let mut aliases: Vec<String> = vec![s_name];
        aliases.extend(s_orig);
        {
            let mut s = tx.prepare("SELECT name FROM person_alias WHERE person_id = ?1")?;
            for a in s.query_map([source], |r| r.get::<_, String>(0))? {
                aliases.push(a?);
            }
        }
        for a in aliases {
            if a.eq_ignore_ascii_case(&t_name) || t_orig.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(&a)) {
                continue;
            }
            tx.execute("INSERT OR IGNORE INTO person_alias (person_id, name) VALUES (?1, ?2)", params![target, a])?;
        }
        tx.execute("DELETE FROM search_index WHERE entity = 'person' AND entity_id = ?1", [source])?;
        tx.execute("DELETE FROM person WHERE id = ?1", [source])?;
        Self::reindex_person(&tx, target)?;
        Self::reindex_items_of(&tx, target)?;
        tx.commit()?;
        Ok(())
    }
// ───────────────────────── 媒体文件重命名 ─────────────────────────

    /// 深度重命名所需的文件记录：绝对路径、库内相对路径、分段 / 版本信息和所在文件夹
    pub fn file_rename_rows(&self, item_id: i64) -> Result<Vec<crate::FileRenameRow>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT f.id, f.path, f.rel_path, f.status, f.is_primary, f.part_number, f.version_label,
                    coalesce(lf.path, '')
             FROM media_file f LEFT JOIN library_folder lf ON lf.id = f.folder_id
             WHERE f.item_id = ?1
             ORDER BY f.is_primary DESC, f.id",
        )?;
        let rows = s.query_map([item_id], |r| {
            Ok(crate::FileRenameRow {
                id: r.get(0)?,
                path: r.get(1)?,
                rel_path: r.get(2)?,
                status: r.get(3)?,
                is_primary: r.get(4)?,
                part_number: r.get(5)?,
                version_label: r.get(6)?,
                folder_path: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 文件在硬盘上改名后，同步更新数据库中的绝对路径和库内相对路径
    pub fn apply_file_renames(&self, updates: &[(i64, String, String)]) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        for (id, path, rel_path) in updates {
            let n = tx.execute(
                "UPDATE media_file SET path = ?2, rel_path = ?3 WHERE id = ?1",
                params![id, path, rel_path],
            )?;
            if n == 0 {
                return Err(Error::NotFound(format!("媒体文件 {id}")));
            }
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Db, Filter, Sort};

    fn seed(db: &Db) -> (i64, i64) {
        let c = db.writer();
        c.execute_batch(
            "INSERT INTO library (id, name, kind, created_at) VALUES (1, 'A', 'movie', 0), (2, 'B', 'movie', 0);
             INSERT INTO item (id, uid, kind, library_id, title, scrape_name, added_at, updated_at, locked_fields)
               VALUES (10, 'u10', 'movie', 1, '甲', 'a.file', 0, 0, '[]'), (20, 'u20', 'movie', 2, '乙', 'b.file', 0, 0, '[]');
             INSERT INTO person (id, uid, name, created_at, updated_at) VALUES (1, 'p1', '巴斯特·基顿', 0, 0), (2, 'p2', 'Buster Keaton', 0, 0);
             INSERT INTO credit (item_id, person_id, role, sort_order) VALUES (10, 1, 'actor', 0), (20, 2, 'actor', 0), (20, 1, 'director', 0);",
        )
        .unwrap();
        (1, 2)
    }

    #[test]
    fn merge_moves_credits_and_keeps_alias() {
        let db = Db::open_in_memory().unwrap();
        let (t, s) = seed(&db);
        db.merge_people(t, s).unwrap();
        let p = db.person_detail(t).unwrap();
        assert_eq!(p.credits.len(), 3);
        assert_eq!(p.aliases, vec!["Buster Keaton"]);
        assert!(db.person_detail(s).is_err());
        let hits = db.search("Buster", 8).unwrap();
        assert!(hits.iter().any(|h| h.entity == "person" && h.id == t), "按别名能搜到");
    }

    #[test]
    fn disabled_library_hides_movies_and_people() {
        let db = Db::open_in_memory().unwrap();
        seed(&db);
        db.set_library_enabled(2, false).unwrap();
        let ids = db.movie_ids(&Filter::default(), &Sort::default()).unwrap();
        assert_eq!(ids, vec![10]);
        let people = db.people(None, 100, 0).unwrap();
        // 巴斯特·基顿 在启用的库 A 中有作品，仍显示；Buster Keaton 只在被禁用的库 B 中，隐藏
        assert_eq!(people.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["巴斯特·基顿"]);
        assert_eq!(people[0].movie_count, 1, "只统计启用库中的作品");
        let p = db.person_detail(1).unwrap();
        assert_eq!(p.credits.len(), 1);
    }

    #[test]
    fn edit_locks_fields() {
        let db = Db::open_in_memory().unwrap();
        seed(&db);
        let patch: super::MoviePatch =
            serde_json::from_value(serde_json::json!({ "scrapeName": "The Real Name 1999", "title": "新标题", "year": 1999 })).unwrap();
        db.update_movie(10, &patch).unwrap();
        let d = db.movie_detail(10).unwrap();
        assert_eq!(d.scrape_name.as_deref(), Some("The Real Name 1999"));
        assert_eq!(d.card.title, "新标题");
        assert!(d.locked_fields.contains(&"title".to_string()) && d.locked_fields.contains(&"year".to_string()));
        assert!(db.search("Real Name", 8).unwrap().iter().any(|h| h.id == 10), "标识名可搜索");
        assert!(db.search("新题", 8).unwrap().iter().any(|h| h.id == 10), "不连续的字也能模糊匹配");
        assert!(db.search("xbti", 8).unwrap().iter().any(|h| h.id == 10), "拼音首字母模糊匹配");
    }
}
