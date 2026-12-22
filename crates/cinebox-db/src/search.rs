//! 全局搜索：FTS5 + 拼音。索引写入见 import.rs。

use rusqlite::params;

use crate::models::{ImageRef, SearchHit};
use crate::text::{fts_query, fuzzy_like};
use crate::{Db, Result};

impl Db {
    /// 同时搜索影片、人物、系列。结果按类别分组、组内按相关度排序。
    /// 影片和人物在全文索引结果不足时，再用模糊匹配补充（见 fuzzy_like），排在全文结果之后。
    pub fn search(&self, input: &str, limit_per_kind: i64) -> Result<Vec<SearchHit>> {
        let Some(q) = fts_query(input) else { return Ok(Vec::new()) };
        let fuzzy = fuzzy_like(input);
        let c = self.reader();
        let mut out = Vec::new();

        // 影片：标题权重 10、拼音 5、人物 2；精确匹配标题的额外靠前
        let mut s = c.prepare_cached(
            "SELECT i.id, i.title, i.year, i.original_title, a.id, a.blurhash, a.dominant_color, a.width, a.height
             FROM (SELECT entity_id, bm25(search_index, 0, 0, 10.0, 5.0, 2.0) AS score
                   FROM search_index WHERE search_index MATCH ?1 AND entity = 'item' ORDER BY score LIMIT ?2 * 4) s
             JOIN item i ON i.id = s.entity_id AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
             LEFT JOIN artwork a ON a.id = i.poster_id
             ORDER BY (i.title = ?3 OR i.original_title = ?3) DESC, s.score LIMIT ?2",
        )?;
        let rows = s.query_map(params![q, limit_per_kind, input.trim()], |r| {
            let year: Option<i64> = r.get(2)?;
            let original: Option<String> = r.get(3)?;
            let title: String = r.get(1)?;
            let sub = [year.map(|y| y.to_string()), original.filter(|o| *o != title)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            Ok(SearchHit {
                entity: "movie".into(),
                id: r.get(0)?,
                title,
                subtitle: (!sub.is_empty()).then_some(sub),
                image: image(r, 4)?,
            })
        })?;
        for r in rows {
            out.push(r?);
        }
        let found = out.len() as i64;
        if let (Some(p), true) = (&fuzzy, found < limit_per_kind) {
            let seen: Vec<i64> = out.iter().map(|h| h.id).collect();
            // 标题短的更可能是想找的那部
            let mut s = c.prepare_cached(
                "SELECT i.id, i.title, i.year, i.original_title, a.id, a.blurhash, a.dominant_color, a.width, a.height
                 FROM item i LEFT JOIN artwork a ON a.id = i.poster_id
                 WHERE i.kind = 'movie' AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
                   AND (
                     i.title LIKE ?1 OR i.original_title LIKE ?1 OR i.pinyin LIKE ?1
                     OR EXISTS (SELECT 1 FROM item_title t WHERE t.item_id = i.id AND t.title LIKE ?1)
                     OR EXISTS (
                       SELECT 1 FROM credit c JOIN person p ON p.id = c.person_id
                       WHERE c.item_id = i.id AND (p.name LIKE ?1 OR p.pinyin LIKE ?1)
                     )
                   )
                   AND i.id NOT IN (SELECT value FROM json_each(?2))
                 ORDER BY length(i.title), i.id LIMIT ?3",
            )?;
            let rows = s.query_map(params![p, serde_json::to_string(&seen)?, limit_per_kind - found], |r| {
                let year: Option<i64> = r.get(2)?;
                let original: Option<String> = r.get(3)?;
                let title: String = r.get(1)?;
                let sub = [year.map(|y| y.to_string()), original.filter(|o| *o != title)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                Ok(SearchHit { entity: "movie".into(), id: r.get(0)?, title, subtitle: (!sub.is_empty()).then_some(sub), image: image(r, 4)? })
            })?;
            for r in rows {
                out.push(r?);
            }
        }
        let people_start = out.len();

        let mut s = c.prepare_cached(
            "SELECT p.id, p.name,
                    (SELECT count(DISTINCT c.item_id) FROM credit c JOIN item i ON i.id = c.item_id
                     WHERE c.person_id = p.id AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)) AS n,
                    a.id, a.blurhash, a.dominant_color, a.width, a.height
             FROM (SELECT entity_id, bm25(search_index, 0, 0, 10.0, 5.0, 2.0) AS score
                   FROM search_index WHERE search_index MATCH ?1 AND entity = 'person' ORDER BY score LIMIT ?2 * 4) s
             JOIN person p ON p.id = s.entity_id
             LEFT JOIN artwork a ON a.id = p.photo_id
             WHERE n > 0
             ORDER BY s.score LIMIT ?2",
        )?;
        let rows = s.query_map(params![q, limit_per_kind], |r| {
            let n: i64 = r.get(2)?;
            Ok(SearchHit { entity: "person".into(), id: r.get(0)?, title: r.get(1)?, subtitle: Some(format!("{n} 部作品")), image: image(r, 3)? })
        })?;
        for r in rows {
            out.push(r?);
        }
        let found = (out.len() - people_start) as i64;
        if let (Some(p), true) = (&fuzzy, found < limit_per_kind) {
            let seen: Vec<i64> = out[people_start..].iter().map(|h| h.id).collect();
            let mut s = c.prepare_cached(
                "SELECT p.id, p.name, n, a.id, a.blurhash, a.dominant_color, a.width, a.height
                 FROM (SELECT p.id AS pid,
                              (SELECT count(DISTINCT c.item_id) FROM credit c JOIN item i ON i.id = c.item_id
                               WHERE c.person_id = p.id AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)) AS n
                       FROM person p
                       WHERE (p.name LIKE ?1 OR p.pinyin LIKE ?1
                            OR EXISTS (SELECT 1 FROM person_alias pa WHERE pa.person_id = p.id AND pa.name LIKE ?1))
                          AND p.id NOT IN (SELECT value FROM json_each(?2))) x
                 JOIN person p ON p.id = x.pid
                 LEFT JOIN artwork a ON a.id = p.photo_id
                 WHERE n > 0
                 ORDER BY n DESC, length(p.name), p.id LIMIT ?3",
            )?;
            let rows = s.query_map(params![p, serde_json::to_string(&seen)?, limit_per_kind - found], |r| {
                let n: i64 = r.get(2)?;
                Ok(SearchHit { entity: "person".into(), id: r.get(0)?, title: r.get(1)?, subtitle: Some(format!("{n} 部作品")), image: image(r, 3)? })
            })?;
            for r in rows {
                out.push(r?);
            }
        }

        let mut s = c.prepare_cached(
            "SELECT c.id, c.name,
                    (SELECT count(*) FROM collection_item ci JOIN item i ON i.id = ci.item_id
                     WHERE ci.collection_id = c.id AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)) AS n
             FROM (SELECT entity_id, rank FROM search_index WHERE search_index MATCH ?1 AND entity = 'collection'
                   ORDER BY rank LIMIT ?2) s
             JOIN collection c ON c.id = s.entity_id
             WHERE n > 0 AND (c.kind = 'manual' OR n > 1)",
        )?;
        let rows = s.query_map(params![q, limit_per_kind], |r| {
            let n: i64 = r.get(2)?;
            Ok(SearchHit { entity: "collection".into(), id: r.get(0)?, title: r.get(1)?, subtitle: Some(format!("{n} 部")), image: None })
        })?;
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }
}

fn image(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Option<ImageRef>> {
    Ok(r.get::<_, Option<i64>>(i)?.map(|id| ImageRef {
        id,
        blurhash: r.get(i + 1).ok().flatten(),
        color: r.get(i + 2).ok().flatten(),
        w: r.get(i + 3).ok().flatten(),
        h: r.get(i + 4).ok().flatten(),
    }))
}
