//! 广场：从本地片库聚合精选轮播、精彩瞬间（高光时刻）、个性化推荐、最近加入、收藏、播放记录等。

use std::collections::HashMap;

use rusqlite::{params_from_iter, Connection};

use crate::models::*;
use crate::query::cards_by_ids;
use crate::{Db, Result};

const BASE: &str =
    "i.kind = 'movie' AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)";

fn plaza_ids(c: &Connection, extra: &str, order: &str, limit: i64) -> Result<Vec<i64>> {
    let sql = format!(
        "SELECT i.id FROM item i LEFT JOIN user_data u ON u.item_id = i.id
         WHERE {BASE} {extra} ORDER BY {order} LIMIT {limit}"
    );
    let mut s = c.prepare_cached(&sql)?;
    let rows = s.query_map([], |r| r.get::<_, i64>(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn plaza_strip(c: &Connection, extra: &str, order: &str, limit: i64) -> Result<Vec<MovieCard>> {
    let ids = plaza_ids(c, extra, order, limit)?;
    cards_by_ids(c, &ids)
}

impl Db {
    pub fn plaza(&self) -> Result<PlazaData> {
        let (carousel, highlights, recommended, recommended_basis, recently_added, favorites, recently_played, most_played, high_rated, random) = {
            let c = self.reader();

            let carousel = plaza_strip(
                &c,
                "AND (i.backdrop_id IS NOT NULL OR i.poster_id IS NOT NULL OR EXISTS (
                    SELECT 1 FROM artwork a
                    WHERE a.item_id = i.id AND a.type = 'still' AND a.hidden = 0 AND a.analyze_error IS NULL
                 ))",
                "CASE WHEN i.rating IS NOT NULL AND i.rating > 0 THEN 0
                      WHEN coalesce(u.favorite, 0) = 1 THEN 1
                      WHEN coalesce(u.play_count, 0) > 0 THEN 2
                      ELSE 3 END, random()",
                20,
            )?;

            // 精彩瞬间：有高光时刻的影片，随机优先有图片的
            let hl_ids = {
                let mut s = c.prepare(
                    "SELECT ih.item_id FROM item_highlight ih JOIN item i ON i.id = ih.item_id
                     WHERE EXISTS (SELECT 1 FROM item_highlight x WHERE x.item_id = ih.item_id)
                       AND i.kind = 'movie' AND i.removed = 0
                       AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
                     GROUP BY ih.item_id
                     ORDER BY (i.backdrop_id IS NULL AND i.poster_id IS NULL), random()
                     LIMIT 20",
                )?;
                let rows = s.query_map([], |r| r.get::<_, i64>(0))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };
            let hl_cards = cards_by_ids(&c, &hl_ids)?;
            let by_id: HashMap<i64, MovieCard> = hl_cards.into_iter().map(|m| (m.id, m)).collect();
            let mut highlights = Vec::new();
            let mut ts_stmt = c.prepare_cached(
                "SELECT time_ms FROM item_highlight WHERE item_id = ?1 ORDER BY time_ms, id",
            )?;
            for id in hl_ids {
                let Some(item) = by_id.get(&id).cloned() else { continue };
                let moments_ms = ts_stmt
                    .query_map([id], |r| r.get::<_, i64>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                if !moments_ms.is_empty() {
                    highlights.push(PlazaHighlight { item, moments_ms });
                }
            }

            // 为你推荐：根据最近播放影片的类型统计偏好，推荐未播放过的相近影片
            let mut genre_rows: Vec<(String, i64)> = {
                let mut s = c.prepare(
                    "SELECT g.name, count(*) n
                     FROM item_genre ig
                     JOIN genre g ON g.id = ig.genre_id
                     JOIN item i ON i.id = ig.item_id
                     JOIN user_data u ON u.item_id = i.id
                     WHERE i.kind = 'movie' AND i.removed = 0
                       AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
                       AND u.last_played_at IS NOT NULL
                     GROUP BY g.id ORDER BY n DESC, g.name LIMIT 6",
                )?;
                let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };
            genre_rows.retain(|(name, _)| !name.trim().is_empty());
            let (recommended, recommended_basis) = if genre_rows.is_empty() {
                (
                    plaza_strip(
                        &c,
                        "AND i.poster_id IS NOT NULL",
                        "coalesce(i.rating, 0) DESC, random()",
                        24,
                    )?,
                    "播放记录较少，随机推荐".to_string(),
                )
            } else {
                let names: Vec<String> = genre_rows.iter().take(4).map(|(n, _)| n.clone()).collect();
                let placeholders = vec!["?"; names.len()].join(",");
                let sql = format!(
                    "SELECT i.id, count(ig.genre_id) n
                     FROM item i
                     JOIN item_genre ig ON ig.item_id = i.id
                     JOIN genre g ON g.id = ig.genre_id
                     WHERE {BASE} AND g.name IN ({placeholders})
                       AND NOT EXISTS (SELECT 1 FROM user_data pu WHERE pu.item_id = i.id AND pu.last_played_at IS NOT NULL)
                     GROUP BY i.id
                     ORDER BY n DESC, coalesce(i.rating, 0) DESC, random()
                     LIMIT 24"
                );
                let mut s = c.prepare(&sql)?;
                let ids_owned: Vec<String> = names.clone();
                let ids = s
                    .query_map(params_from_iter(ids_owned.iter()), |r| r.get::<_, i64>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let mut cards = cards_by_ids(&c, &ids)?;
                if cards.len() < 12 {
                    let more = plaza_strip(
                        &c,
                        "AND i.poster_id IS NOT NULL",
                        "random()",
                        24,
                    )?;
                    for m in more {
                        if cards.len() >= 24 {
                            break;
                        }
                        if !cards.iter().any(|x| x.id == m.id) {
                            cards.push(m);
                        }
                    }
                }
                (
                    cards,
                    format!("根据最近播放的偏好：{}", names.join("、")),
                )
            };

            let recently_added = plaza_strip(
                &c,
                "",
                "(i.poster_id IS NULL), i.added_at DESC, i.id DESC",
                24,
            )?;
            let favorites = plaza_strip(
                &c,
                "AND coalesce(u.favorite, 0) = 1",
                "u.updated_at DESC",
                24,
            )?;
            let recently_played = plaza_strip(
                &c,
                "AND u.last_played_at IS NOT NULL",
                "u.last_played_at DESC",
                24,
            )?;
            let most_played = plaza_strip(
                &c,
                "AND coalesce(u.play_count, 0) > 0",
                "coalesce(u.play_count, 0) DESC, coalesce(u.last_played_at, 0) DESC",
                24,
            )?;
            let high_rated = plaza_strip(
                &c,
                "AND i.rating IS NOT NULL AND i.rating > 0",
                "i.rating DESC, coalesce(u.user_rating, 0) DESC, random()",
                24,
            )?;
            let random = plaza_strip(
                &c,
                "",
                "(i.poster_id IS NULL), random()",
                24,
            )?;
            (
                carousel,
                highlights,
                recommended,
                recommended_basis,
                recently_added,
                favorites,
                recently_played,
                most_played,
                high_rated,
                random,
            )
        };

        let mut actors = self.people(None, 600, 0)?;
        actors.sort_by_key(|a| a.photo.is_none());
        actors.truncate(24);

        Ok(PlazaData {
            carousel,
            highlights,
            recommended,
            recommended_basis,
            recently_added,
            favorites,
            recently_played,
            most_played,
            high_rated,
            random,
            featured_actors: actors,
        })
    }
}