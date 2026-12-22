//! 迁移后重建拼音与 FTS5 搜索索引。
//! 用法：cargo run -p cinebox-db --example flickdeck_reindex -- H:\Cinebox-data\library.db

use std::env;

use cinebox_db::{pinyin_full, pinyin_search_terms};
use rusqlite::{params, Connection};

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

fn spaced_cjk(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        if is_cjk(c) {
            out.push(' ');
            out.push(c);
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args().nth(1).expect("usage: flickdeck_reindex <library.db>");
    let mut conn = Connection::open(&path)?;
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 30000;")?;
    let tx = conn.transaction()?;

    // 1. 影片拼音 + 搜索索引
    let items: Vec<(i64, String, Option<String>, Option<String>, Option<String>)> = {
        let mut s = tx.prepare("SELECT id, title, sort_title, original_title, scrape_name FROM item")?;
        let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    tx.execute("DELETE FROM search_index WHERE entity = 'item'", [])?;
    let mut upd_py = tx.prepare("UPDATE item SET pinyin = ?2 WHERE id = ?1")?;
    let mut ins_idx = tx.prepare("INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for (id, title, sort_title, original, scrape) in &items {
        let py_src = sort_title.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(title.as_str());
        upd_py.execute(params![id, pinyin_full(py_src)])?;

        let mut titles = vec![title.clone()];
        if let Some(o) = original {
            if !o.trim().is_empty() {
                titles.push(o.clone());
            }
        }
        if let Some(s) = scrape {
            if !s.trim().is_empty() {
                titles.push(s.clone());
            }
        }
        {
            let mut s = tx.prepare_cached("SELECT title FROM item_title WHERE item_id = ?1")?;
            let rows = s.query_map([id], |r| r.get::<_, String>(0))?;
            for t in rows {
                titles.push(t?);
            }
        }
        let people: Vec<String> = {
            let mut s = tx.prepare_cached(
                "SELECT p.name FROM credit c JOIN person p ON p.id = c.person_id
                 WHERE c.item_id = ?1 AND (c.role = 'director' OR (c.role = 'actor' AND c.sort_order < 8))",
            )?;
            let rows = s.query_map([id], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let all_titles = titles.join(" | ");
        ins_idx.execute(params![
            "item",
            id,
            spaced_cjk(&all_titles),
            titles.iter().map(|t| pinyin_search_terms(t)).collect::<Vec<_>>().join(" "),
            spaced_cjk(&people.join(" | ")),
        ])?;
    }
    drop(upd_py);
    drop(ins_idx);
    println!("items indexed: {}", items.len());

    // 2. 人物
    let persons: Vec<(i64, String)> = {
        let mut s = tx.prepare("SELECT id, name FROM person")?;
        let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    tx.execute("DELETE FROM search_index WHERE entity = 'person'", [])?;
    let mut upd_p = tx.prepare("UPDATE person SET pinyin = ?2 WHERE id = ?1")?;
    let mut ins_p = tx.prepare("INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('person', ?1, ?2, ?3, '')")?;
    for (id, name) in &persons {
        upd_p.execute(params![id, pinyin_full(name)])?;
        ins_p.execute(params![id, spaced_cjk(name), pinyin_search_terms(name)])?;
    }
    drop(upd_p);
    drop(ins_p);
    println!("persons indexed: {}", persons.len());

    // 3. 系列 / 片单
    let cols: Vec<(i64, String)> = {
        let mut s = tx.prepare("SELECT id, name FROM collection")?;
        let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    tx.execute("DELETE FROM search_index WHERE entity = 'collection'", [])?;
    let mut ins_c = tx.prepare("INSERT INTO search_index (entity, entity_id, title, pinyin, people) VALUES ('collection', ?1, ?2, ?3, '')")?;
    for (id, name) in &cols {
        ins_c.execute(params![id, spaced_cjk(name), pinyin_search_terms(name)])?;
    }
    drop(ins_c);
    println!("collections indexed: {}", cols.len());

    tx.execute("INSERT INTO search_index(search_index) VALUES ('optimize')", [])?;
    tx.commit()?;
    Ok(())
}