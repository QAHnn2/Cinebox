//! 整理功能：图片管理、批量编辑、片单、标签、智能合集、人物编辑、撤销栈。
//!
//! 每个修改都在一个事务内完成。需要撤销的操作由 cinebox-core 在调用前读取"反向操作"并写入 undo_log。

use std::collections::BTreeSet;

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::import::index_item;
use crate::models::{CollectionRow, SmartList, TagInfo};
use crate::text::{pinyin_full, pinyin_search_terms, spaced_cjk};
use crate::{new_uid, now_ms, Db, Error, Result};

const UNDO_KEEP: i64 = 100;

/// 图片所属对象
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind", content = "id")]
pub enum Owner {
    Item(i64),
    Person(i64),
    Collection(i64),
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersonPatch {
    pub name: Option<String>,
    pub original_name: Option<String>,
    pub birth_date: Option<String>,
    pub death_date: Option<String>,
    pub birth_place: Option<String>,
    pub biography: Option<String>,
}

fn opt_text(s: &str) -> Option<&str> {
    let t = s.trim();
    (!t.is_empty()).then_some(t)
}

/// 每种主图类型在 item / person 上对应的冗余列
fn primary_column(owner: Owner, kind: &str) -> Option<(&'static str, &'static str)> {
    match (owner, kind) {
        (Owner::Item(_), "poster") => Some(("item", "poster_id")),
        (Owner::Item(_), "backdrop") => Some(("item", "backdrop_id")),
        (Owner::Item(_), "logo") => Some(("item", "logo_id")),
        (Owner::Item(_), "dvdcover") => Some(("item", "dvdcover_id")),
        (Owner::Person(_), "profile") => Some(("person", "photo_id")),
        (Owner::Collection(_), "poster") => Some(("collection", "poster_id")),
        _ => None,
    }
}

fn owner_of(tx: &rusqlite::Connection, artwork: i64) -> Result<(Owner, String)> {
    let (item, person, coll, kind): (Option<i64>, Option<i64>, Option<i64>, String) = tx
        .query_row("SELECT item_id, person_id, collection_id, type FROM artwork WHERE id = ?1", [artwork], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("图片 {artwork}")))?;
    let owner = match (item, person, coll) {
        (Some(i), _, _) => Owner::Item(i),
        (_, Some(p), _) => Owner::Person(p),
        (_, _, Some(c)) => Owner::Collection(c),
        _ => return Err(Error::Invalid("图片没有归属".into())),
    };
    Ok((owner, kind))
}

fn owner_cols(owner: Owner) -> (&'static str, i64) {
    match owner {
        Owner::Item(id) => ("item_id", id),
        Owner::Person(id) => ("person_id", id),
        Owner::Collection(id) => ("collection_id", id),
    }
}

/// 在 locked_fields 中加入 / 移除字段（只有影片有）
fn lock_field(tx: &Transaction, item: i64, field: &str, lock: bool) -> Result<()> {
    let s: String = tx.query_row("SELECT locked_fields FROM item WHERE id = ?1", [item], |r| r.get(0))?;
    let mut set: BTreeSet<String> = serde_json::from_str(&s).unwrap_or_default();
    if lock {
        set.insert(field.into());
    } else {
        set.remove(field);
    }
    tx.execute("UPDATE item SET locked_fields = ?2 WHERE id = ?1", params![item, serde_json::to_string(&set)?])?;
    Ok(())
}

impl Db {
    // ───────────────────────── 图片 ─────────────────────────

    /// 当前主图 id（撤销时用来还原）
    pub fn primary_artwork(&self, artwork: i64) -> Result<Option<i64>> {
        let c = self.reader();
        let (owner, kind) = owner_of(&c, artwork)?;
        let (col, id) = owner_cols(owner);
        Ok(c.query_row(
            &format!("SELECT id FROM artwork WHERE {col} = ?1 AND type = ?2 AND is_primary = 1"),
            params![id, kind],
            |r| r.get(0),
        )
        .optional()?)
    }

    /// 设为主图（海报、背景、Logo、人物头像）。影片的主图选择会被锁定，扫描不改。
    /// 为影片添加一张主海报（不锁定字段，后续刮削仍可替换）。用于批量刮削失败时的随机截图兜底。
    pub fn add_primary_poster_unlocked(&self, item_id: i64, rel: &str, hash: &str, size: i64) -> Result<i64> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        tx.execute("UPDATE artwork SET is_primary = 0 WHERE item_id = ?1 AND type = 'poster'", [item_id])?;
        tx.execute(
            "INSERT INTO artwork (item_id, type, storage, path, source, content_hash, file_size, is_primary, created_at)
             VALUES (?1, 'poster', 'managed', ?2, 'screenshot', ?3, ?4, 1, ?5)",
            params![item_id, rel, hash, size, now_ms()],
        )?;
        let aid = tx.last_insert_rowid();
        tx.execute("UPDATE item SET poster_id = ?2 WHERE id = ?1", params![item_id, aid])?;
        tx.commit()?;
        Ok(aid)
    }

    pub fn set_primary_artwork(&self, artwork: i64) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let (owner, kind) = owner_of(&tx, artwork)?;
        let (col, id) = owner_cols(owner);
        let Some((table, field)) = primary_column(owner, &kind) else {
            return Err(Error::Invalid(format!("“{kind}”类型的图片不能设为主图")));
        };
        tx.execute(&format!("UPDATE artwork SET is_primary = 0 WHERE {col} = ?1 AND type = ?2"), params![id, kind])?;
        tx.execute("UPDATE artwork SET is_primary = 1, hidden = 0 WHERE id = ?1", [artwork])?;
        tx.execute(&format!("UPDATE {table} SET {field} = ?2 WHERE id = ?1"), params![id, artwork])?;
        if let Owner::Item(item) = owner {
            lock_field(&tx, item, &kind, true)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 隐藏 / 恢复图片。隐藏的若是主图，同类型的下一张自动接替。
    pub fn set_artwork_hidden(&self, artwork: i64, hidden: bool) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let (owner, kind) = owner_of(&tx, artwork)?;
        let (col, id) = owner_cols(owner);
        tx.execute("UPDATE artwork SET hidden = ?2 WHERE id = ?1", params![artwork, hidden])?;
        if let Some((table, field)) = primary_column(owner, &kind) {
            let current: Option<i64> = tx.query_row(&format!("SELECT {field} FROM {table} WHERE id = ?1"), [id], |r| r.get(0))?;
            if hidden && current == Some(artwork) || !hidden && current.is_none() {
                let next: Option<i64> = tx
                    .query_row(
                        &format!(
                            "SELECT id FROM artwork WHERE {col} = ?1 AND type = ?2 AND hidden = 0 AND analyze_error IS NULL
                             ORDER BY sort_order, id LIMIT 1"
                        ),
                        params![id, kind],
                        |r| r.get(0),
                    )
                    .optional()?;
                tx.execute(&format!("UPDATE artwork SET is_primary = 0 WHERE {col} = ?1 AND type = ?2"), params![id, kind])?;
                if let Some(n) = next {
                    tx.execute("UPDATE artwork SET is_primary = 1 WHERE id = ?1", [n])?;
                }
                tx.execute(&format!("UPDATE {table} SET {field} = ?2 WHERE id = ?1"), params![id, next])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// 彻底删除一张图片记录：若删除的是主图，同类型的下一张自动接替。
    /// 返回需要清理的托管原图相对路径（仍被其他图片引用时不返回）。
    pub fn delete_artwork(&self, artwork: i64) -> Result<Option<String>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let (owner, kind) = owner_of(&tx, artwork)?;
        let (storage, path, is_primary): (String, Option<String>, bool) = tx
            .query_row("SELECT storage, path, is_primary FROM artwork WHERE id = ?1", [artwork], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("图片 {artwork}")))?;
        tx.execute("DELETE FROM artwork WHERE id = ?1", [artwork])?;
        if let Some((table, field)) = primary_column(owner, &kind) {
            if is_primary {
                let (col, id) = owner_cols(owner);
                tx.execute(&format!("UPDATE artwork SET is_primary = 0 WHERE {col} = ?1 AND type = ?2"), params![id, kind])?;
                let next: Option<i64> = tx
                    .query_row(
                        &format!(
                            "SELECT id FROM artwork WHERE {col} = ?1 AND type = ?2 AND hidden = 0 AND analyze_error IS NULL
                             ORDER BY sort_order, id LIMIT 1"
                        ),
                        params![id, kind],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(n) = next {
                    tx.execute("UPDATE artwork SET is_primary = 1 WHERE id = ?1", [n])?;
                }
                tx.execute(&format!("UPDATE {table} SET {field} = ?2 WHERE id = ?1"), params![id, next])?;
            }
        }
        let mut orphan = None;
        if storage == "managed" {
            if let Some(rel) = path {
                let remaining: i64 = tx.query_row(
                    "SELECT count(*) FROM artwork WHERE storage = 'managed' AND path = ?1",
                    [&rel],
                    |r| r.get(0),
                )?;
                if remaining == 0 {
                    orphan = Some(rel);
                }
            }
        }
        tx.commit()?;
        Ok(orphan)
    }

    /// 登记一张已复制到数据目录的图片（managed）。没有同类型主图时自动设为主图。
    pub fn add_managed_artwork(&self, owner: Owner, kind: &str, rel_path: &str, hash: &str, size: i64) -> Result<i64> {
        let allowed = ["poster", "keyart", "backdrop", "still", "thumb", "logo", "clearart", "banner", "disc", "profile", "photo", "dvdcover"];
        if !allowed.contains(&kind) {
            return Err(Error::Invalid(format!("未知的图片类型：{kind}")));
        }
        let mut c = self.writer();
        let tx = c.transaction()?;
        let (col, id) = owner_cols(owner);
        // 同一对象重复添加同一张图片时直接返回已有记录
        if let Some(existing) = tx
            .query_row(&format!("SELECT id FROM artwork WHERE {col} = ?1 AND content_hash = ?2"), params![id, hash], |r| r.get(0))
            .optional()?
        {
            tx.execute("UPDATE artwork SET hidden = 0, type = ?2 WHERE id = ?1", params![existing, kind])?;
            tx.commit()?;
            return Ok(existing);
        }
        let order: i64 = tx.query_row(
            &format!("SELECT coalesce(max(sort_order), -1) + 1 FROM artwork WHERE {col} = ?1 AND type = ?2"),
            params![id, kind],
            |r| r.get(0),
        )?;
        tx.execute(
            &format!(
                "INSERT INTO artwork ({col}, type, storage, path, source, content_hash, file_size, sort_order, created_at)
                 VALUES (?1, ?2, 'managed', ?3, 'user', ?4, ?5, ?6, ?7)"
            ),
            params![id, kind, rel_path, hash, size, order, now_ms()],
        )?;
        let aid = tx.last_insert_rowid();
        if let Some((table, field)) = primary_column(owner, kind) {
            let current: Option<i64> = tx.query_row(&format!("SELECT {field} FROM {table} WHERE id = ?1"), [id], |r| r.get(0))?;
            if current.is_none() {
                tx.execute("UPDATE artwork SET is_primary = 1 WHERE id = ?1", [aid])?;
                tx.execute(&format!("UPDATE {table} SET {field} = ?2 WHERE id = ?1"), params![id, aid])?;
            }
        }
        tx.commit()?;
        Ok(aid)
    }

    // ───────────────────────── 移除影片（软删除） ─────────────────────────

    /// 标记 / 取消移除影片。只改数据库记录，不动硬盘文件；返回实际发生变化的 id。
    pub fn set_items_removed(&self, ids: &[i64], removed: bool) -> Result<Vec<i64>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut changed = Vec::new();
        for id in ids {
            let n = tx.execute(
                "UPDATE item SET removed = ?2, updated_at = ?3 WHERE id = ?1 AND removed <> ?2",
                params![id, removed as i64, now_ms()],
            )?;
            if n > 0 {
                changed.push(*id);
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    // ───────────────────────── 批量编辑 ─────────────────────────

    /// 给多部影片添加标签；返回实际新增了标签的 (影片, 标签) 对，撤销时据此移除
    pub fn add_tags(&self, items: &[i64], tags: &[String]) -> Result<Vec<(i64, String)>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut added = Vec::new();
        for t in tags.iter().filter_map(|t| opt_text(t)) {
            tx.execute("INSERT OR IGNORE INTO tag (name, created_at) VALUES (?1, ?2)", params![t, now_ms()])?;
            let tid: i64 = tx.query_row("SELECT id FROM tag WHERE name = ?1", [t], |r| r.get(0))?;
            for i in items {
                if tx.execute("INSERT OR IGNORE INTO item_tag (item_id, tag_id) VALUES (?1, ?2)", params![i, tid])? > 0 {
                    added.push((*i, t.to_string()));
                    lock_field(&tx, *i, "tags", true)?;
                }
            }
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn remove_tags(&self, pairs: &[(i64, String)]) -> Result<Vec<(i64, String)>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut removed = Vec::new();
        for (i, t) in pairs {
            let n = tx.execute(
                "DELETE FROM item_tag WHERE item_id = ?1 AND tag_id = (SELECT id FROM tag WHERE name = ?2)",
                params![i, t],
            )?;
            if n > 0 {
                removed.push((*i, t.clone()));
                lock_field(&tx, *i, "tags", true)?;
            }
        }
        tx.execute("DELETE FROM tag WHERE id NOT IN (SELECT DISTINCT tag_id FROM item_tag) AND color IS NULL", [])?;
        tx.commit()?;
        Ok(removed)
    }

    /// 批量添加类型；返回实际新增的 (影片, 类型名)
    pub fn add_genres(&self, items: &[i64], genres: &[String]) -> Result<Vec<(i64, String)>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut added = Vec::new();
        for g in genres.iter().filter_map(|g| opt_text(g)) {
            let gid: Option<i64> = tx.query_row("SELECT id FROM genre WHERE name = ?1 OR slug = ?1", [g], |r| r.get(0)).optional()?;
            let gid = match gid {
                Some(x) => x,
                None => {
                    let slug = format!("x-{}", pinyin_full(g).replace(' ', "-"));
                    tx.execute("INSERT OR IGNORE INTO genre (slug, name) VALUES (?1, ?2)", params![slug, g])?;
                    tx.query_row("SELECT id FROM genre WHERE slug = ?1", [&slug], |r| r.get(0))?
                }
            };
            for i in items {
                let n = tx.execute(
                    "INSERT OR IGNORE INTO item_genre (item_id, genre_id, sort_order)
                     VALUES (?1, ?2, (SELECT coalesce(max(sort_order), -1) + 1 FROM item_genre WHERE item_id = ?1))",
                    params![i, gid],
                )?;
                if n > 0 {
                    added.push((*i, g.to_string()));
                    lock_field(&tx, *i, "genres", true)?;
                }
            }
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn remove_genres(&self, pairs: &[(i64, String)]) -> Result<Vec<(i64, String)>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut removed = Vec::new();
        for (i, g) in pairs {
            let n = tx.execute(
                "DELETE FROM item_genre WHERE item_id = ?1 AND genre_id IN (SELECT id FROM genre WHERE name = ?2 OR slug = ?2)",
                params![i, g],
            )?;
            if n > 0 {
                removed.push((*i, g.clone()));
                lock_field(&tx, *i, "genres", true)?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    // ───────────────────────── 片单（自建系列） ─────────────────────────

    pub fn create_collection(&self, name: &str) -> Result<i64> {
        let name = opt_text(name).ok_or_else(|| Error::Invalid("片单名称不能为空".into()))?;
        let mut c = self.writer();
        let tx = c.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "INSERT OR IGNORE INTO collection (uid, name, kind, created_at, updated_at) VALUES (?1, ?2, 'manual', ?3, ?3)",
            params![new_uid(), name, now],
        )?;
        if n == 0 {
            return Err(Error::Invalid(format!("已有名为“{name}”的片单")));
        }
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('collection', ?1, ?2, ?3, '')",
            params![id, spaced_cjk(name), pinyin_search_terms(name)],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_collection(&self, id: i64, name: &str) -> Result<()> {
        let name = opt_text(name).ok_or_else(|| Error::Invalid("名称不能为空".into()))?;
        let mut c = self.writer();
        let tx = c.transaction()?;
        tx.execute("UPDATE collection SET name = ?2, updated_at = ?3 WHERE id = ?1", params![id, name, now_ms()])
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
                    Error::Invalid(format!("已有名为“{name}”的片单"))
                }
                e => e.into(),
            })?;
        tx.execute("DELETE FROM search_index WHERE entity = 'collection' AND entity_id = ?1", [id])?;
        tx.execute(
            "INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('collection', ?1, ?2, ?3, '')",
            params![id, spaced_cjk(name), pinyin_search_terms(name)],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 删除片单本身，影片不受影响。返回删除前的名称与成员（撤销用）
    pub fn set_person_favorite(&self, id: i64, favorite: bool) -> Result<()> {
        let c = self.writer();
        let n = c.execute(
            "UPDATE person SET favorite = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, favorite, now_ms()],
        )?;
        if n == 0 {
            return Err(Error::NotFound(format!("人物 {id}")));
        }
        Ok(())
    }

    pub fn set_collection_favorite(&self, id: i64, favorite: bool) -> Result<()> {
        let c = self.writer();
        let n = c.execute(
            "UPDATE collection SET favorite = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, favorite, now_ms()],
        )?;
        if n == 0 {
            return Err(Error::NotFound(format!("系列 {id}")));
        }
        Ok(())
    }

    pub fn delete_collection(&self, id: i64) -> Result<(String, Vec<i64>)> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let (name, kind): (String, String) = tx
            .query_row("SELECT name, kind FROM collection WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("片单 {id}")))?;
        if kind != "manual" {
            return Err(Error::Invalid("来自 NFO 的系列会在下次扫描时重新出现，不能删除".into()));
        }
        let items: Vec<i64> = {
            let mut s = tx.prepare("SELECT item_id FROM collection_item WHERE collection_id = ?1 ORDER BY sort_order")?;
            let r = s.query_map([id], |r| r.get(0))?;
            r.collect::<rusqlite::Result<_>>()?
        };
        tx.execute("DELETE FROM search_index WHERE entity = 'collection' AND entity_id = ?1", [id])?;
        tx.execute("DELETE FROM collection WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok((name, items))
    }

    /// 加入片单；返回实际新加入的影片
    pub fn add_to_collection(&self, id: i64, items: &[i64]) -> Result<Vec<i64>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut added = Vec::new();
        for i in items {
            let n = tx.execute(
                "INSERT OR IGNORE INTO collection_item (collection_id, item_id, sort_order)
                 VALUES (?1, ?2, (SELECT coalesce(max(sort_order), -1) + 1 FROM collection_item WHERE collection_id = ?1))",
                params![id, i],
            )?;
            if n > 0 {
                added.push(*i);
                lock_field(&tx, *i, "collections", true)?;
            }
        }
        tx.execute("UPDATE collection SET updated_at = ?2 WHERE id = ?1", params![id, now_ms()])?;
        tx.commit()?;
        Ok(added)
    }

    pub fn remove_from_collection(&self, id: i64, items: &[i64]) -> Result<Vec<i64>> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        let mut removed = Vec::new();
        for i in items {
            if tx.execute("DELETE FROM collection_item WHERE collection_id = ?1 AND item_id = ?2", params![id, i])? > 0 {
                removed.push(*i);
                lock_field(&tx, *i, "collections", true)?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn manual_collections(&self) -> Result<Vec<CollectionRow>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT c.id, c.name, c.kind, count(ci.item_id) FROM collection c LEFT JOIN collection_item ci ON ci.collection_id = c.id
             WHERE c.kind = 'manual' GROUP BY c.id ORDER BY c.updated_at DESC",
        )?;
        let rows = s.query_map([], |r| Ok(CollectionRow { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, item_count: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ───────────────────────── 标签 ─────────────────────────

    pub fn tags(&self) -> Result<Vec<TagInfo>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT t.id, t.name, t.color, count(i.id) FROM tag t LEFT JOIN item_tag it ON it.tag_id = t.id
               LEFT JOIN item i ON i.id = it.item_id AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
             GROUP BY t.id ORDER BY count(i.id) DESC, t.name",
        )?;
        let rows = s.query_map([], |r| Ok(TagInfo { id: r.get(0)?, name: r.get(1)?, color: r.get(2)?, count: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 重命名标签；新名称已存在时合并到已有标签
    pub fn rename_tag(&self, id: i64, name: &str) -> Result<()> {
        let name = opt_text(name).ok_or_else(|| Error::Invalid("标签名不能为空".into()))?;
        let mut c = self.writer();
        let tx = c.transaction()?;
        let other: Option<i64> =
            tx.query_row("SELECT id FROM tag WHERE name = ?1 AND id <> ?2", params![name, id], |r| r.get(0)).optional()?;
        match other {
            Some(o) => {
                tx.execute("INSERT OR IGNORE INTO item_tag (item_id, tag_id) SELECT item_id, ?2 FROM item_tag WHERE tag_id = ?1", params![id, o])?;
                tx.execute("DELETE FROM tag WHERE id = ?1", [id])?;
            }
            None => {
                tx.execute("UPDATE tag SET name = ?2 WHERE id = ?1", params![id, name])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_tag(&self, id: i64) -> Result<()> {
        self.writer().execute("DELETE FROM tag WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn set_tag_color(&self, id: i64, color: Option<&str>) -> Result<()> {
        if let Some(c) = color {
            if !(c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())) {
                return Err(Error::Invalid("颜色格式应为 #RRGGBB".into()));
            }
        }
        self.writer().execute("UPDATE tag SET color = ?2 WHERE id = ?1", params![id, color])?;
        Ok(())
    }

    // ───────────────────────── 智能合集 ─────────────────────────

    pub fn smart_lists(&self) -> Result<Vec<SmartList>> {
        let c = self.reader();
        let mut s = c.prepare_cached("SELECT id, name, icon, filter, sort FROM smart_list ORDER BY sort_order, id")?;
        let rows = s.query_map([], |r| {
            let f: String = r.get(3)?;
            let so: String = r.get(4)?;
            Ok(SmartList {
                id: r.get(0)?,
                name: r.get(1)?,
                icon: r.get(2)?,
                filter: serde_json::from_str(&f).unwrap_or(Value::Null),
                sort: serde_json::from_str(&so).unwrap_or(Value::Null),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_smart_list(&self, id: Option<i64>, name: &str, filter: &Value, sort: &Value) -> Result<i64> {
        let name = opt_text(name).ok_or_else(|| Error::Invalid("名称不能为空".into()))?;
        let c = self.writer();
        match id {
            Some(id) => {
                c.execute(
                    "UPDATE smart_list SET name = ?2, filter = ?3, sort = ?4 WHERE id = ?1",
                    params![id, name, filter.to_string(), sort.to_string()],
                )?;
                Ok(id)
            }
            None => {
                c.execute(
                    "INSERT INTO smart_list (name, filter, sort, sort_order, created_at)
                     VALUES (?1, ?2, ?3, (SELECT coalesce(max(sort_order), 0) + 1 FROM smart_list), ?4)",
                    params![name, filter.to_string(), sort.to_string(), now_ms()],
                )?;
                Ok(c.last_insert_rowid())
            }
        }
    }

    pub fn delete_smart_list(&self, id: i64) -> Result<Option<(String, Value, Value)>> {
        let c = self.writer();
        let old: Option<(String, String, String)> = c
            .query_row("SELECT name, filter, sort FROM smart_list WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        c.execute("DELETE FROM smart_list WHERE id = ?1", [id])?;
        Ok(old.map(|(n, f, s)| (n, serde_json::from_str(&f).unwrap_or(Value::Null), serde_json::from_str(&s).unwrap_or(Value::Null))))
    }

    // ───────────────────────── 人物 ─────────────────────────

    /// 当前值快照，字段与 PersonPatch 对应（撤销用）
    pub fn person_snapshot(&self, id: i64) -> Result<Value> {
        let c = self.reader();
        c.query_row(
            "SELECT name, original_name, birth_date, death_date, birth_place, biography FROM person WHERE id = ?1",
            [id],
            |r| {
                let s = |i: usize| r.get::<_, Option<String>>(i).map(|v| v.unwrap_or_default());
                Ok(json!({
                    "name": s(0)?, "originalName": s(1)?, "birthDate": s(2)?,
                    "deathDate": s(3)?, "birthPlace": s(4)?, "biography": s(5)?,
                }))
            },
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("人物 {id}")))
    }

    pub fn update_person(&self, id: i64, p: &PersonPatch) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        if let Some(n) = &p.name {
            let n = opt_text(n).ok_or_else(|| Error::Invalid("姓名不能为空".into()))?;
            tx.execute("UPDATE person SET name = ?2, pinyin = ?3 WHERE id = ?1", params![id, n, pinyin_full(n)])?;
        }
        for (col, v) in [
            ("original_name", &p.original_name),
            ("birth_date", &p.birth_date),
            ("death_date", &p.death_date),
            ("birth_place", &p.birth_place),
            ("biography", &p.biography),
        ] {
            if let Some(v) = v {
                tx.execute(&format!("UPDATE person SET {col} = ?2 WHERE id = ?1"), params![id, opt_text(v)])?;
            }
        }
        tx.execute("UPDATE person SET updated_at = ?2 WHERE id = ?1", params![id, now_ms()])?;
        Db::reindex_person_pub(&tx, id)?;
        if p.name.is_some() {
            let ids: Vec<i64> = {
                let mut s = tx.prepare("SELECT DISTINCT item_id FROM credit WHERE person_id = ?1")?;
                let r = s.query_map([id], |r| r.get(0))?;
                r.collect::<rusqlite::Result<_>>()?
            };
            for i in ids {
                index_item(&tx, i)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    // ───────────────────────── 影片快照（撤销用） ─────────────────────────

    /// 读取 patch 涉及字段的当前值，组成"反向 patch"；同时返回当前 locked_fields
    pub fn movie_snapshot(&self, id: i64, fields: &[String]) -> Result<(Value, String)> {
        let c = self.reader();
        let row = c
            .query_row(
                "SELECT scrape_name, title, original_title, sort_title, year, release_date, runtime_min, content_rating,
                        tagline, overview, locked_fields FROM item WHERE id = ?1",
                [id],
                |r| {
                    let s = |i: usize| r.get::<_, Option<String>>(i).map(|v| v.unwrap_or_default());
                    Ok((
                        json!({
                            "scrapeName": s(0)?, "title": s(1)?, "originalTitle": s(2)?, "sortTitle": s(3)?,
                            "year": r.get::<_, Option<i64>>(4)?, "releaseDate": s(5)?, "runtime": r.get::<_, Option<i64>>(6)?,
                            "contentRating": s(7)?, "tagline": s(8)?, "overview": s(9)?,
                        }),
                        r.get::<_, String>(10)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("影片 {id}")))?;
        let (mut all, locked) = row;
        let list = |sql: &str| -> Result<Vec<String>> {
            let mut s = c.prepare(sql)?;
            let r = s.query_map([id], |r| r.get::<_, String>(0))?;
            Ok(r.collect::<rusqlite::Result<_>>()?)
        };
        if fields.iter().any(|f| f == "genres") {
            all["genres"] = json!(list("SELECT g.name FROM item_genre ig JOIN genre g ON g.id = ig.genre_id WHERE ig.item_id = ?1 ORDER BY ig.sort_order")?);
        }
        if fields.iter().any(|f| f == "tags") {
            all["tags"] = json!(list("SELECT t.name FROM item_tag it JOIN tag t ON t.id = it.tag_id WHERE it.item_id = ?1")?);
        }
        let mut out = serde_json::Map::new();
        for f in fields {
            if let Some(v) = all.get(f) {
                out.insert(f.clone(), v.clone());
            }
        }
        Ok((Value::Object(out), locked))
    }

    pub fn set_locked_fields(&self, id: i64, locked: &str) -> Result<()> {
        self.writer().execute("UPDATE item SET locked_fields = ?2 WHERE id = ?1", params![id, locked])?;
        Ok(())
    }

    // ───────────────────────── 撤销栈 ─────────────────────────

    pub fn push_undo(&self, label: &str, inverse: &Value) -> Result<()> {
        let c = self.writer();
        c.execute("INSERT INTO undo_log (label, inverse, created_at) VALUES (?1, ?2, ?3)", params![label, inverse.to_string(), now_ms()])?;
        c.execute("DELETE FROM undo_log WHERE id <= (SELECT max(id) FROM undo_log) - ?1", [UNDO_KEEP])?;
        Ok(())
    }

    /// 取出最近一条撤销记录 (label, 反向操作)
    pub fn pop_undo(&self) -> Result<Option<(String, Value)>> {
        let c = self.writer();
        let row: Option<(i64, String, String)> = c
            .query_row("SELECT id, label, inverse FROM undo_log ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        Ok(match row {
            Some((id, label, inv)) => {
                c.execute("DELETE FROM undo_log WHERE id = ?1", [id])?;
                Some((label, serde_json::from_str(&inv)?))
            }
            None => None,
        })
    }

    pub fn peek_undo_label(&self) -> Result<Option<String>> {
        Ok(self.reader().query_row("SELECT label FROM undo_log ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(db: &Db) {
        db.writer()
            .execute_batch(
                "INSERT INTO library (id, name, kind, created_at) VALUES (1, 'A', 'movie', 0);
                 INSERT INTO item (id, uid, kind, library_id, title, added_at, updated_at) VALUES
                   (1, 'u1', 'movie', 1, '甲', 0, 0), (2, 'u2', 'movie', 1, '乙', 0, 0);
                 INSERT INTO artwork (id, item_id, type, storage, path, source, is_primary, created_at) VALUES
                   (10, 1, 'poster', 'referenced', 'a.jpg', 'local', 1, 0), (11, 1, 'poster', 'referenced', 'b.jpg', 'local', 0, 0);
                 UPDATE item SET poster_id = 10 WHERE id = 1;",
            )
            .unwrap();
    }

    #[test]
    fn primary_and_hide() {
        let db = Db::open_in_memory().unwrap();
        seed(&db);
        db.set_primary_artwork(11).unwrap();
        let d = db.movie_detail(1).unwrap();
        assert_eq!(d.card.poster.as_ref().map(|p| p.id), Some(11));
        assert!(d.locked_fields.contains(&"poster".to_string()));
        db.set_artwork_hidden(11, true).unwrap();
        let d = db.movie_detail(1).unwrap();
        assert_eq!(d.card.poster.as_ref().map(|p| p.id), Some(10), "隐藏主图后由下一张接替");
        assert_eq!(d.artworks.len(), 1);
    }

    #[test]
    fn tags_and_collections() {
        let db = Db::open_in_memory().unwrap();
        seed(&db);
        let added = db.add_tags(&[1, 2], &["周末".into()]).unwrap();
        assert_eq!(added.len(), 2);
        assert_eq!(db.add_tags(&[1], &["周末".into()]).unwrap().len(), 0, "重复添加不计入");
        assert_eq!(db.remove_tags(&added).unwrap().len(), 2);
        assert!(db.tags().unwrap().is_empty(), "无人使用的标签被清理");

        let c = db.create_collection("片单一").unwrap();
        assert!(db.create_collection("片单一").is_err());
        assert_eq!(db.add_to_collection(c, &[1, 2]).unwrap(), vec![1, 2]);
        assert_eq!(db.collection_detail(c).unwrap().items.len(), 2);
        assert!(db.collections().unwrap().iter().any(|x| x.id == c && x.kind == "manual"));
        let (name, items) = db.delete_collection(c).unwrap();
        assert_eq!((name.as_str(), items.len()), ("片单一", 2));
    }

    #[test]
    fn undo_stack() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..105 {
            db.push_undo(&format!("op{i}"), &json!([])).unwrap();
        }
        assert_eq!(db.pop_undo().unwrap().unwrap().0, "op104");
        let n: i64 = db.reader().query_row("SELECT count(*) FROM undo_log", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 99);
    }
}
