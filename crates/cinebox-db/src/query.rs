//! 读查询：影片 ID 列表、卡片、详情、人物、系列、媒体库、首页、筛选项统计。
//!
//! 列表采用"两步查询"（docs/03-技术选型与架构.md §4.1）：先按筛选与排序取有序 ID，
//! 再按可见区域分批取卡片数据，排序筛选的代价与卡片数据大小无关。

use std::collections::HashMap;
use std::rc::Rc;

use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};

use crate::filter::{Filter, Sort};
use crate::models::*;
use crate::{Db, Error, Result};

fn id_array(ids: &[i64]) -> Rc<Vec<Value>> {
    Rc::new(ids.iter().map(|i| Value::Integer(*i)).collect())
}

fn image_ref(r: &Row, id: usize) -> rusqlite::Result<Option<ImageRef>> {
    Ok(r.get::<_, Option<i64>>(id)?.map(|aid| ImageRef {
        id: aid,
        blurhash: r.get(id + 1).ok().flatten(),
        color: r.get(id + 2).ok().flatten(),
        w: r.get(id + 3).ok().flatten(),
        h: r.get(id + 4).ok().flatten(),
    }))
}

const CARD_SELECT: &str = "
  SELECT i.id, i.uid, i.title, i.original_title, i.year, i.runtime_min, i.rating, u.user_rating,
         p.id, p.blurhash, p.dominant_color, p.width, p.height,
         b.id, b.blurhash, b.dominant_color, b.width, b.height,
         l.id, l.blurhash, l.dominant_color, l.width, l.height,
         i.best_video_height, i.hdr_format, coalesce(u.played, 0), coalesce(u.favorite, 0),
         u.position_ms, i.runtime_min, i.online_file_count,
         (SELECT count(*) FROM media_file f WHERE f.item_id = i.id), i.added_at,
         i.total_size, substr(i.overview, 1, 240), i.library_id, coalesce(u.play_count, 0),
         s.id, s.blurhash, s.dominant_color, s.width, s.height,
         ap.id, ap.blurhash, ap.dominant_color, ap.width, ap.height,
         dc.id, dc.blurhash, dc.dominant_color, dc.width, dc.height
  FROM item i
  LEFT JOIN user_data u ON u.item_id = i.id
  LEFT JOIN artwork p ON p.id = i.poster_id
  LEFT JOIN artwork b ON b.id = i.backdrop_id
  LEFT JOIN artwork l ON l.id = i.logo_id
  LEFT JOIN artwork dc ON dc.id = i.dvdcover_id
  LEFT JOIN artwork s ON s.id = (
    SELECT a.id FROM artwork a
    WHERE a.item_id = i.id AND a.type = 'still' AND a.hidden = 0 AND a.analyze_error IS NULL
    ORDER BY a.sort_order, a.id LIMIT 1
  )
  LEFT JOIN artwork ap ON ap.id = (
    SELECT a.id FROM artwork a
    WHERE a.item_id = i.id AND a.type IN ('poster', 'keyart') AND a.hidden = 0 AND a.analyze_error IS NULL
      AND a.id != coalesce(i.poster_id, -1)
      AND a.width IS NOT NULL AND a.height IS NOT NULL AND a.width > a.height
    ORDER BY (CAST(a.width AS REAL) / a.height) DESC, a.sort_order, a.id LIMIT 1
  )";

fn card_from_row(r: &Row) -> rusqlite::Result<MovieCard> {
    let position: Option<i64> = r.get(27)?;
    let runtime: Option<i64> = r.get(28)?;
    let progress = match (position, runtime) {
        (Some(p), Some(rt)) if rt > 0 && p > 0 => Some((p as f64 / (rt as f64 * 60_000.0)).min(1.0)),
        _ => None,
    };
    Ok(MovieCard {
        id: r.get(0)?,
        uid: r.get(1)?,
        title: r.get(2)?,
        original_title: r.get(3)?,
        year: r.get(4)?,
        runtime_min: r.get(5)?,
        rating: r.get(6)?,
        user_rating: r.get(7)?,
        poster: image_ref(r, 8)?,
        backdrop: image_ref(r, 13)?,
        still: image_ref(r, 36)?,
        alt_poster: image_ref(r, 41)?,
        dvd_cover: image_ref(r, 46)?,
        logo: image_ref(r, 18)?,
        resolution: r.get(23)?,
        hdr: r.get(24)?,
        genres: Vec::new(),
        played: r.get(25)?,
        play_count: r.get(35)?,
        favorite: r.get(26)?,
        progress,
        offline: r.get::<_, i64>(29)? == 0,
        file_count: r.get(30)?,
        added_at: r.get(31)?,
        total_size: r.get(32)?,
        overview: r.get(33)?,
        library_id: r.get(34)?,
    })
}

fn fill_genres(c: &Connection, cards: &mut [MovieCard]) -> Result<()> {
    if cards.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = cards.iter().map(|c| c.id).collect();
    let mut s = c.prepare_cached(
        "SELECT ig.item_id, g.name FROM item_genre ig JOIN genre g ON g.id = ig.genre_id
         WHERE ig.item_id IN rarray(?1) ORDER BY ig.item_id, ig.sort_order",
    )?;
    let mut map: HashMap<i64, Vec<String>> = HashMap::new();
    for r in s.query_map([id_array(&ids)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, g) = r?;
        map.entry(id).or_default().push(g);
    }
    for card in cards {
        if let Some(g) = map.remove(&card.id) {
            card.genres = g;
        }
    }
    Ok(())
}

/// 按给定 ID 顺序返回卡片（不存在的 ID 被跳过）
pub(crate) fn cards_by_ids(c: &Connection, ids: &[i64]) -> Result<Vec<MovieCard>> {
    let mut s = c.prepare_cached(&format!("{CARD_SELECT} WHERE i.id IN rarray(?1) AND i.removed = 0"))?;
    let mut by_id: HashMap<i64, MovieCard> = s
        .query_map([id_array(ids)], card_from_row)?
        .map(|r| r.map(|c| (c.id, c)))
        .collect::<rusqlite::Result<_>>()?;
    let mut out: Vec<MovieCard> = ids.iter().filter_map(|id| by_id.remove(id)).collect();
    fill_genres(c, &mut out)?;
    Ok(out)
}

fn cards_where(c: &Connection, where_order: &str, p: impl rusqlite::Params) -> Result<Vec<MovieCard>> {
    let mut s = c.prepare_cached(&format!("{CARD_SELECT} {where_order}"))?;
    let mut out: Vec<MovieCard> = s.query_map(p, card_from_row)?.collect::<rusqlite::Result<_>>()?;
    fill_genres(c, &mut out)?;
    Ok(out)
}

fn strings(c: &Connection, sql: &str, id: i64) -> Result<Vec<String>> {
    let mut s = c.prepare_cached(sql)?;
    let rows = s.query_map([id], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn artwork_from_row(r: &Row) -> rusqlite::Result<Artwork> {
    Ok(Artwork {
        id: r.get(0)?,
        kind: r.get(1)?,
        width: r.get(2)?,
        height: r.get(3)?,
        blurhash: r.get(4)?,
        color: r.get(5)?,
        is_primary: r.get(6)?,
        source: r.get(7)?,
        path: r.get(8)?,
        broken: r.get::<_, Option<String>>(9)?.is_some(),
    })
}

/// 只显示启用的媒体库中的影片。library 表只有几行，子查询只求值一次
pub(crate) const ENABLED_ITEM: &str = "i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)";

const ARTWORK_COLS: &str =
    "id, type, width, height, blurhash, dominant_color, is_primary, source, path, analyze_error";

impl Db {
    // ───────────────────────── 列表 ─────────────────────────

    pub fn movie_ids(&self, filter: &Filter, sort: &Sort) -> Result<Vec<i64>> {
        let parts = filter.to_sql();
        let sql = format!(
            "SELECT i.id FROM item i LEFT JOIN user_data u ON u.item_id = i.id WHERE {} ORDER BY {}",
            parts.where_sql,
            sort.order_sql()
        );
        let c = self.reader();
        let mut s = c.prepare_cached(&sql)?;
        let ids = s.query_map(params_from_iter(parts.params.iter()), |r| r.get::<_, i64>(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    pub fn movie_cards(&self, ids: &[i64]) -> Result<Vec<MovieCard>> {
        cards_by_ids(&self.reader(), ids)
    }

    pub fn facets(&self, library_id: Option<i64>) -> Result<Facets> {
        let c = self.reader();
        let lib = library_id.unwrap_or(-1);
        let scope = format!("i.kind = 'movie' AND (?1 = -1 OR i.library_id = ?1) AND {ENABLED_ITEM}");
        let facet = |sql: &str| -> Result<Vec<FacetValue>> {
            let mut s = c.prepare_cached(sql)?;
            let rows = s.query_map([lib], |r| Ok(FacetValue { value: r.get(0)?, label: r.get(1)?, count: r.get(2)? }))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let genres = facet(&format!(
            "SELECT g.slug, g.name, count(*) n FROM item_genre ig JOIN genre g ON g.id = ig.genre_id JOIN item i ON i.id = ig.item_id
             WHERE {scope} GROUP BY g.id ORDER BY n DESC"
        ))?;
        let tags = facet(&format!(
            "SELECT t.name, t.name, count(*) n FROM item_tag it JOIN tag t ON t.id = it.tag_id JOIN item i ON i.id = it.item_id
             WHERE {scope} GROUP BY t.id ORDER BY n DESC"
        ))?;
        let countries = facet(&format!(
            "SELECT ic.country, ic.country, count(*) n FROM item_country ic JOIN item i ON i.id = ic.item_id
             WHERE {scope} GROUP BY ic.country ORDER BY n DESC"
        ))?;
        let decades = facet(&format!(
            "SELECT CAST(i.year / 10 * 10 AS TEXT), (i.year / 10 * 10) || ' 年代', count(*) FROM item i
             WHERE {scope} AND i.year IS NOT NULL GROUP BY i.year / 10 ORDER BY i.year / 10 DESC"
        ))?;
        let resolutions = facet(&format!(
            "SELECT CAST(h AS TEXT), CASE h WHEN 2160 THEN '4K' WHEN 1080 THEN '1080p' WHEN 720 THEN '720p' ELSE '标清' END, count(*)
             FROM (SELECT CASE WHEN best_video_height >= 2160 THEN 2160 WHEN best_video_height >= 1080 THEN 1080
                               WHEN best_video_height >= 720 THEN 720 ELSE 0 END h
                   FROM item i WHERE {scope} AND best_video_height IS NOT NULL)
             GROUP BY h ORDER BY h DESC"
        ))?;
        let scrape = facet(&format!(
            "SELECT i.scrape_state, CASE i.scrape_state WHEN 'success' THEN '已刮削' WHEN 'failed' THEN '刮削失败' ELSE '未刮削' END, count(*)
             FROM item i WHERE {scope} GROUP BY i.scrape_state"
        ))?;
        let (year_min, year_max, total): (Option<i64>, Option<i64>, i64) = c.query_row(
            &format!("SELECT min(year), max(year), count(*) FROM item i WHERE {scope}"),
            [lib],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(Facets { genres, tags, countries, decades, resolutions, scrape, year_min, year_max, total })
    }

    /// 所有启用媒体库里的电影类型（去重，带影片数量），按数量从多到少
    pub fn distinct_genres(&self) -> Result<Vec<(String, String, i64)>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT g.slug, g.name, count(DISTINCT i.id) n
             FROM item_genre ig JOIN genre g ON g.id = ig.genre_id JOIN item i ON i.id = ig.item_id
             WHERE i.kind = 'movie' AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
             GROUP BY g.id ORDER BY n DESC, g.name",
        )?;
        let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ───────────────────────── 详情 ─────────────────────────

    pub fn movie_detail(&self, id: i64) -> Result<MovieDetail> {
        let c = self.reader();
        let card = cards_by_ids(&c, &[id])?.pop().ok_or_else(|| Error::NotFound(format!("影片 {id}")))?;

        #[allow(clippy::type_complexity)]
        type Head = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, String, i64, Option<String>, String);
        type Scrape = (String, Option<i64>, Option<String>);
        let ((sort_title, tagline, overview, release_date, content_rating, folder_path, match_state, updated_at, scrape_name, locked), (scrape_state, scraped_at, scrape_note)): (Head, Scrape) = c.query_row(
            "SELECT sort_title, tagline, overview, release_date, content_rating, folder_path, match_state, updated_at,
                    scrape_name, locked_fields, scrape_state, scraped_at, scrape_note
             FROM item WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?),
                    (r.get(10)?, r.get(11)?, r.get(12)?),
                ))
            },
        )?;

        let countries = strings(&c, "SELECT country FROM item_country WHERE item_id = ?1", id)?;
        let studios = strings(&c, "SELECT s.name FROM item_studio x JOIN studio s ON s.id = x.studio_id WHERE x.item_id = ?1", id)?;
        let tags = strings(&c, "SELECT t.name FROM item_tag x JOIN tag t ON t.id = x.tag_id WHERE x.item_id = ?1 ORDER BY t.name", id)?;
        let aliases = strings(&c, "SELECT title FROM item_title WHERE item_id = ?1", id)?;

        let ratings = {
            let mut s = c.prepare_cached("SELECT source, value, votes FROM item_rating WHERE item_id = ?1")?;
            let rows = s.query_map([id], |r| Ok(RatingEntry { source: r.get(0)?, value: r.get(1)?, votes: r.get(2)? }))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let external_ids = {
            let mut s = c.prepare_cached("SELECT provider, value FROM external_id WHERE item_id = ?1")?;
            let rows = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let credits: Vec<Credit> = {
            let mut s = c.prepare_cached(
                "SELECT p.id, p.name, p.original_name, c.role, c.character, p.favorite,
                        a.id, a.blurhash, a.dominant_color, a.width, a.height
                 FROM credit c JOIN person p ON p.id = c.person_id LEFT JOIN artwork a ON a.id = p.photo_id
                 WHERE c.item_id = ?1 ORDER BY c.sort_order",
            )?;
            let rows = s.query_map([id], |r| {
                Ok(Credit {
                    person_id: r.get(0)?,
                    name: r.get(1)?,
                    original_name: r.get(2)?,
                    role: r.get(3)?,
                    character: r.get(4)?,
                    favorite: r.get(5)?,
                    photo: image_ref(r, 6)?,
                })
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let (cast, crew): (Vec<_>, Vec<_>) = credits.into_iter().partition(|c| c.role == "actor" || c.role == "guest_star");

        let artworks = {
            let mut s = c.prepare_cached(&format!(
                "SELECT {ARTWORK_COLS} FROM artwork WHERE item_id = ?1 AND hidden = 0 ORDER BY type, is_primary DESC, sort_order"
            ))?;
            let rows = s.query_map([id], artwork_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut files: Vec<MediaFile> = {
            let mut s = c.prepare_cached(
                "SELECT id, path, size, status, edition, part_number, version_label, is_primary, container, duration_ms,
                        video_codec, width, height, hdr_format
                 FROM media_file WHERE item_id = ?1 ORDER BY is_primary DESC, height DESC, part_number, path",
            )?;
            let rows = s.query_map([id], |r| {
                Ok(MediaFile {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    size: r.get(2)?,
                    status: r.get(3)?,
                    edition: r.get(4)?,
                    part_number: r.get(5)?,
                    version_label: r.get(6)?,
                    is_primary: r.get(7)?,
                    container: r.get(8)?,
                    duration_ms: r.get(9)?,
                    video_codec: r.get(10)?,
                    width: r.get(11)?,
                    height: r.get(12)?,
                    hdr_format: r.get(13)?,
                    streams: Vec::new(),
                })
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        {
            let mut s = c.prepare_cached(
                "SELECT type, codec, language, title, channels, is_forced, external_path FROM media_stream
                 WHERE file_id = ?1 ORDER BY external_path IS NOT NULL, stream_index",
            )?;
            for f in &mut files {
                let rows = s.query_map([f.id], |r| {
                    Ok(Stream {
                        kind: r.get(0)?,
                        codec: r.get(1)?,
                        language: r.get(2)?,
                        title: r.get(3)?,
                        channels: r.get(4)?,
                        is_forced: r.get(5)?,
                        external_path: r.get(6)?,
                    })
                })?;
                f.streams = rows.collect::<rusqlite::Result<_>>()?;
            }
        }

        let extras = {
            let mut s = c.prepare_cached("SELECT id, kind, title, path FROM extra WHERE item_id = ?1 ORDER BY sort_order")?;
            let rows = s.query_map([id], |r| Ok(Extra { id: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, path: r.get(3)? }))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let collections = {
            let mut s = c.prepare_cached(
                "SELECT c.id, c.name FROM collection_item ci JOIN collection c ON c.id = ci.collection_id WHERE ci.item_id = ?1",
            )?;
            let refs: Vec<(i64, String)> =
                s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            let mut out = Vec::new();
            for (cid, name) in refs {
                let items = cards_where(
                    &c,
                    &format!("JOIN collection_item ci ON ci.item_id = i.id WHERE ci.collection_id = ?1 AND {ENABLED_ITEM} ORDER BY ci.sort_order, i.year"),
                    [cid],
                )?;
                out.push(CollectionRef { id: cid, name, items });
            }
            out
        };

        let user = c
            .query_row(
                "SELECT played, play_count, last_played_at, position_ms, favorite, user_rating, note FROM user_data WHERE item_id = ?1",
                [id],
                |r| {
                    Ok(UserData {
                        played: r.get(0)?,
                        play_count: r.get(1)?,
                        last_played_at: r.get(2)?,
                        position_ms: r.get(3)?,
                        favorite: r.get(4)?,
                        user_rating: r.get(5)?,
                        note: r.get(6)?,
                    })
                },
            )
            .optional()?
            .unwrap_or(UserData {
                played: false,
                play_count: 0,
                last_played_at: None,
                position_ms: None,
                favorite: false,
                user_rating: None,
                note: None,
            });

        Ok(MovieDetail {
            card,
            sort_title,
            tagline,
            overview,
            release_date,
            content_rating,
            folder_path,
            countries,
            studios,
            tags,
            aliases,
            ratings,
            external_ids,
            cast,
            crew,
            artworks,
            files,
            extras,
            collections,
            user,
            match_state,
            updated_at,
            scrape_name,
            scrape_state,
            scraped_at,
            scrape_note,
            locked_fields: serde_json::from_str(&locked).unwrap_or_default(),
            library_enabled: c.query_row(
                "SELECT l.enabled FROM item i JOIN library l ON l.id = i.library_id WHERE i.id = ?1",
                [id],
                |r| r.get(0),
            )?,
        })
    }

    /// 同导演的其他作品
    pub fn related_by_director(&self, item_id: i64, limit: i64) -> Result<Vec<MovieCard>> {
        let c = self.reader();
        cards_where(
            &c,
            "WHERE i.id IN (SELECT c2.item_id FROM credit c1 JOIN credit c2 ON c2.person_id = c1.person_id AND c2.role = 'director'
                            WHERE c1.item_id = ?1 AND c1.role = 'director' AND c2.item_id <> ?1)
             AND i.removed = 0
             AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
             ORDER BY i.year DESC LIMIT ?2",
            params![item_id, limit],
        )
    }

    // ───────────────────────── 人物 ─────────────────────────

    pub fn person_detail(&self, id: i64) -> Result<PersonDetail> {
        let c = self.reader();
        #[allow(clippy::type_complexity)]
        let (name, original_name, favorite, biography, birth_date, death_date, birth_place, photo): (
            String,
            Option<String>,
            bool,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<ImageRef>,
        ) = c
            .query_row(
                "SELECT p.name, p.original_name, p.favorite, p.biography, p.birth_date, p.death_date, p.birth_place,
                        a.id, a.blurhash, a.dominant_color, a.width, a.height
                 FROM person p LEFT JOIN artwork a ON a.id = p.photo_id WHERE p.id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, image_ref(r, 7)?)),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("人物 {id}")))?;

        let photos = {
            let mut s = c.prepare_cached(&format!("SELECT {ARTWORK_COLS} FROM artwork WHERE person_id = ?1 AND hidden = 0 ORDER BY sort_order"))?;
            let rows = s.query_map([id], artwork_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let aliases = strings(&c, "SELECT name FROM person_alias WHERE person_id = ?1", id)?;

        let roles: Vec<(i64, String, Option<String>)> = {
            let mut s = c.prepare_cached(
                "SELECT c.item_id, c.role, c.character FROM credit c JOIN item i ON i.id = c.item_id
                 WHERE c.person_id = ?1 AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
                 ORDER BY i.year DESC, i.id",
            )?;
            let rows = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let ids: Vec<i64> = roles.iter().map(|r| r.0).collect();
        let cards: HashMap<i64, MovieCard> = cards_by_ids(&c, &ids)?.into_iter().map(|m| (m.id, m)).collect();
        let credits = roles
            .into_iter()
            .filter_map(|(mid, role, character)| cards.get(&mid).map(|m| Filmography { role, character, movie: m.clone() }))
            .collect();

        Ok(PersonDetail { id, name, original_name, favorite, biography, birth_date, death_date, birth_place, photo, photos, aliases, credits })
    }

    /// 人物列表：按参与作品数排序。role 为空时统计全部职务。
    pub fn people(&self, role: Option<&str>, limit: i64, offset: i64) -> Result<Vec<PersonCard>> {
        Ok(self.people_filtered(role, None, false, limit, offset)?.0)
    }

    /// 人物列表（支持姓名模糊搜索、收藏筛选）；返回 (当前页, 匹配总数)。
    pub fn people_filtered(
        &self,
        role: Option<&str>,
        q: Option<&str>,
        favorite_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<PersonCard>, i64)> {
        let c = self.reader();
        let pattern = q
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_lowercase()));
        let from = "FROM person p
             JOIN credit c ON c.person_id = p.id
             JOIN item i ON i.id = c.item_id";
        let wheres = "WHERE (?1 IS NULL OR c.role = ?1)
               AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
               AND (?2 = 0 OR p.favorite = 1)
               AND (?3 IS NULL
                    OR p.name LIKE ?3
                    OR coalesce(p.original_name, '') LIKE ?3
                    OR coalesce(p.pinyin, '') LIKE ?3
                    OR EXISTS (SELECT 1 FROM person_alias pa WHERE pa.person_id = p.id AND pa.name LIKE ?3))";
        let total: i64 = c.query_row(&format!("SELECT count(DISTINCT p.id) {from} {wheres}"), params![role, favorite_only, pattern], |r| r.get(0))?;
        let mut s = c.prepare_cached(&format!(
            "SELECT p.id, p.name, p.original_name, a.id, a.blurhash, a.dominant_color, a.width, a.height,
                    p.favorite, count(DISTINCT c.item_id) n
             {from} LEFT JOIN artwork a ON a.id = p.photo_id {wheres}
             GROUP BY p.id ORDER BY p.favorite DESC, n DESC, p.photo_id IS NULL, p.pinyin LIMIT ?4 OFFSET ?5"
        ))?;
        let rows = s.query_map(params![role, favorite_only, pattern, limit, offset], |r| {
            Ok(PersonCard {
                id: r.get(0)?,
                name: r.get(1)?,
                original_name: r.get(2)?,
                photo: image_ref(r, 3)?,
                movie_count: r.get(9)?,
                favorite: r.get(8)?,
            })
        })?;
        Ok((rows.collect::<rusqlite::Result<_>>()?, total))
    }

    pub fn people_count(&self) -> Result<i64> {
        Ok(self.reader().query_row(
            "SELECT count(DISTINCT c.person_id) FROM credit c JOIN item i ON i.id = c.item_id
             WHERE i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)",
            [],
            |r| r.get(0),
        )?)
    }

    // ───────────────────────── 系列 ─────────────────────────

    pub fn collections(&self) -> Result<Vec<CollectionCard>> {
        self.collections_filtered(None, false)
    }

    /// 系列/片单列表：支持名称模糊搜索、收藏筛选
    pub fn collections_filtered(&self, q: Option<&str>, favorite_only: bool) -> Result<Vec<CollectionCard>> {
        let c = self.reader();
        let pattern = q
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_lowercase()));
        let mut s = c.prepare_cached(
            // 自建片单即使为空也显示；来自 NFO 的系列在启用库中没有影片时隐藏
            "SELECT c.id, c.name, count(i.id), coalesce(sum(coalesce(u.played, 0)), 0), c.kind, c.favorite
             FROM collection c LEFT JOIN collection_item ci ON ci.collection_id = c.id
               LEFT JOIN item i ON i.id = ci.item_id AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
               LEFT JOIN user_data u ON u.item_id = i.id
             WHERE (?1 IS NULL
                    OR c.name LIKE ?1
                    OR EXISTS (SELECT 1 FROM search_index sx WHERE sx.entity = 'collection' AND sx.entity_id = c.id AND sx.pinyin LIKE ?1))
               AND (?2 = 0 OR c.favorite = 1)
             -- 自建片单即使为空也显示；来自 NFO 的系列在启用库中不足 2 部时不算合集，直接隐藏
             GROUP BY c.id HAVING (c.kind = 'manual') OR count(i.id) >= 2
             ORDER BY c.kind = 'manual' DESC, c.favorite DESC, c.name",
        )?;
        let mut out: Vec<CollectionCard> = s
            .query_map(params![pattern, favorite_only], |r| {
                Ok(CollectionCard {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: r.get(4)?,
                    posters: Vec::new(),
                    item_count: r.get(2)?,
                    played_count: r.get(3)?,
                    favorite: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut ps = c.prepare_cached(
            "SELECT a.id, a.blurhash, a.dominant_color, a.width, a.height
             FROM collection_item ci JOIN item i ON i.id = ci.item_id JOIN artwork a ON a.id = i.poster_id
             WHERE ci.collection_id = ?1 AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1)
             ORDER BY ci.sort_order LIMIT 3",
        )?;
        for col in &mut out {
            col.posters = ps.query_map([col.id], |r| image_ref(r, 0))?.filter_map(|x| x.ok().flatten()).collect();
        }
        Ok(out)
    }

    pub fn collection_detail(&self, id: i64) -> Result<CollectionDetail> {
        let c = self.reader();
        let (name, overview, kind, favorite): (String, Option<String>, String, bool) = c
            .query_row("SELECT name, overview, kind, favorite FROM collection WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("系列 {id}")))?;
        let items = cards_where(
            &c,
            &format!("JOIN collection_item ci ON ci.item_id = i.id WHERE ci.collection_id = ?1 AND {ENABLED_ITEM} ORDER BY ci.sort_order, i.year"),
            [id],
        )?;
        Ok(CollectionDetail { id, name, kind, favorite, overview, items })
    }

    // ───────────────────────── 首页 ─────────────────────────

    pub fn home(&self) -> Result<Vec<HomeSection>> {
        let c = self.reader();
        let mut out = Vec::new();
        let mut push = |id: &str, title: &str, items: Vec<MovieCard>| {
            if !items.is_empty() {
                out.push(HomeSection { id: id.into(), title: title.into(), items });
            }
        };
        push(
            "continue",
            "继续观看",
            cards_where(&c, "WHERE u.position_ms > 0 AND coalesce(u.played, 0) = 0 AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1) ORDER BY u.last_played_at DESC LIMIT 20", [])?,
        );
        push(
            "recent",
            "最近添加",
            cards_where(
                &c,
                "WHERE i.id IN (SELECT id FROM item WHERE kind = 'movie' AND removed = 0 AND library_id IN (SELECT id FROM library WHERE enabled = 1) ORDER BY added_at DESC, id DESC LIMIT 24)
                 ORDER BY i.added_at DESC, i.id DESC",
                [],
            )?,
        );
        push(
            "unwatched-top",
            "高分未看",
            cards_where(
                &c,
                "WHERE i.id IN (SELECT x.id FROM item x LEFT JOIN user_data ux ON ux.item_id = x.id
                                WHERE x.kind = 'movie' AND coalesce(ux.played, 0) = 0 AND x.rating >= 7.5
                                  AND x.removed = 0 AND x.library_id IN (SELECT id FROM library WHERE enabled = 1)
                                ORDER BY x.rating DESC LIMIT 24)
                 ORDER BY i.rating DESC",
                [],
            )?,
        );
        push(
            "history",
            "最近看过",
            cards_where(&c, "WHERE u.last_played_at IS NOT NULL AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1) ORDER BY u.last_played_at DESC LIMIT 24", [])?,
        );
        push("favorites", "收藏", cards_where(&c, "WHERE u.favorite = 1 AND i.removed = 0 AND i.library_id IN (SELECT id FROM library WHERE enabled = 1) ORDER BY u.updated_at DESC LIMIT 24", [])?);
        push(
            "random",
            "随便看看",
            cards_where(
                &c,
                "WHERE i.id IN (SELECT id FROM item WHERE kind = 'movie' AND removed = 0 AND poster_id IS NOT NULL
                                AND library_id IN (SELECT id FROM library WHERE enabled = 1) ORDER BY random() LIMIT 24)",
                [],
            )?,
        );
        Ok(out)
    }

    /// 首页顶部大图：随机取一部有背景图的高分影片
    pub fn spotlight(&self) -> Result<Option<MovieCard>> {
        let c = self.reader();
        Ok(cards_where(
            &c,
            "WHERE i.id = (SELECT x.id FROM item x JOIN artwork bx ON bx.id = x.backdrop_id
                           WHERE x.kind = 'movie' AND x.removed = 0 AND bx.analyze_error IS NULL
                             AND x.library_id IN (SELECT id FROM library WHERE enabled = 1)
                           ORDER BY (x.rating >= 7.5) DESC, random() LIMIT 1)",
            [],
        )?
        .pop())
    }

    // ───────────────────────── 媒体库 ─────────────────────────

    pub fn libraries(&self) -> Result<Vec<Library>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT l.id, l.name, l.kind, (SELECT count(*) FROM item i WHERE i.library_id = l.id AND i.kind = 'movie' AND i.removed = 0), l.enabled
             FROM library l WHERE l.removed = 0 ORDER BY l.sort_order, l.id",
        )?;
        let mut libs: Vec<Library> = s
            .query_map([], |r| Ok(Library { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, folders: Vec::new(), item_count: r.get(3)?, enabled: r.get(4)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let mut fs = c.prepare_cached("SELECT id, path, last_scan_at, watch_enabled FROM library_folder WHERE library_id = ?1 ORDER BY path")?;
        for l in &mut libs {
            l.folders = fs
                .query_map([l.id], |r| {
                    let path: String = r.get(1)?;
                    let online = crate::disk::folder_accessible(&path);
                    Ok(LibraryFolder { id: r.get(0)?, path, last_scan_at: r.get(2)?, online, watch: r.get(3)? })
                })?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(libs)
    }

    pub fn create_library(&self, name: &str, kind: &str, folders: &[String]) -> Result<i64> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        // 重新添加同一文件夹时，如果它属于之前“移除但保留元数据”的媒体库，则恢复该库
        let mut restore: Option<i64> = None;
        for f in folders {
            let row: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT l.id, l.removed FROM library_folder f JOIN library l ON l.id = f.library_id WHERE f.path = ?1",
                    [f],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((lid, removed)) = row {
                if removed != 0 {
                    if let Some(prev) = restore {
                        if prev != lid {
                            return Err(Error::Invalid(format!("文件夹属于不同的已移除媒体库：{f}")));
                        }
                    } else {
                        restore = Some(lid);
                    }
                } else {
                    return Err(Error::Invalid(format!("文件夹已在其他媒体库中：{f}")));
                }
            }
        }
        if let Some(id) = restore {
            tx.execute(
                "UPDATE library SET name = ?2, kind = ?3, removed = 0, enabled = 1 WHERE id = ?1",
                params![id, name, kind],
            )?;
            for f in folders {
                let owner: Option<i64> = tx
                    .query_row("SELECT library_id FROM library_folder WHERE path = ?1", [f], |r| r.get(0))
                    .optional()?;
                match owner {
                    Some(lid) if lid == id => {}
                    Some(_) => return Err(Error::Invalid(format!("文件夹已在其他媒体库中：{f}"))),
                    None => {
                        let is_network = f.starts_with("\\\\") || f.starts_with("//");
                        tx.execute(
                            "INSERT INTO library_folder (library_id, path, is_network, watch_enabled) VALUES (?1, ?2, ?3, ?4)",
                            params![id, f, is_network, !is_network],
                        )?;
                    }
                }
            }
            tx.commit()?;
            return Ok(id);
        }
        tx.execute("INSERT INTO library (name, kind, created_at) VALUES (?1, ?2, ?3)", params![name, kind, crate::now_ms()])?;
        let id = tx.last_insert_rowid();
        for f in folders {
            let is_network = f.starts_with("\\\\") || f.starts_with("//");
            tx.execute(
                "INSERT INTO library_folder (library_id, path, is_network, watch_enabled) VALUES (?1, ?2, ?3, ?4)",
                params![id, f, is_network, !is_network],
            )
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(err, _) if err.code == rusqlite::ErrorCode::ConstraintViolation => {
                    Error::Invalid(format!("文件夹已在其他媒体库中：{f}"))
                }
                e => e.into(),
            })?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_library(&self, id: i64, name: &str) -> Result<()> {
        self.writer().execute("UPDATE library SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    /// 删除/移除媒体库。硬盘上的视频文件永远不动。
    /// - `purge = false`：软移除，仅标记 removed 并禁用（影片记录、观看记录、刮削与图片数据保留，
    ///   重新添加同一文件夹时可恢复）。
    /// - `purge = true`：彻底删除媒体库及关联的电影记录、观看记录、高光、刮削数据、人物/合集孤儿记录，
    ///   并返回需要在数据目录中清理的托管图片路径和缩略图对应的 artwork id。
    pub fn delete_library(&self, id: i64, purge: bool) -> Result<(Vec<i64>, Vec<String>)> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        if !purge {
            tx.execute("UPDATE library SET removed = 1, enabled = 0 WHERE id = ?1", [id])?;
            tx.commit()?;
            return Ok((Vec::new(), Vec::new()));
        }
        // 收集即将被级联删除的图片（影片图片 + 仅属于该库而会成为孤儿的人物/合集图片）
        let mut art_ids: Vec<i64> = Vec::new();
        let mut managed: Vec<String> = Vec::new();
        {
            let mut s = tx.prepare(
                "SELECT a.id, a.storage, a.path FROM artwork a
                 WHERE a.item_id IN (SELECT id FROM item WHERE library_id = ?1)
                    OR a.person_id IN (
                       SELECT DISTINCT c.person_id FROM credit c JOIN item i ON i.id = c.item_id WHERE i.library_id = ?1
                       EXCEPT
                       SELECT DISTINCT c2.person_id FROM credit c2 JOIN item i2 ON i2.id = c2.item_id WHERE i2.library_id != ?1
                    )
                    OR a.collection_id IN (
                       SELECT DISTINCT ci.collection_id FROM collection_item ci JOIN item i ON i.id = ci.item_id WHERE i.library_id = ?1
                       EXCEPT
                       SELECT DISTINCT ci2.collection_id FROM collection_item ci2 JOIN item i2 ON i2.id = ci2.item_id WHERE i2.library_id != ?1
                    )",
            )?;
            let rows = s.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
            for row in rows {
                let (aid, storage, path) = row?;
                art_ids.push(aid);
                if storage == "managed" {
                    if let Some(p) = path {
                        managed.push(p);
                    }
                }
            }
        }
        tx.execute(
            "DELETE FROM search_index WHERE entity = 'item' AND entity_id IN (SELECT id FROM item WHERE library_id = ?1)",
            [id],
        )?;
        tx.execute("DELETE FROM library WHERE id = ?1", [id])?;
        // 清理不再被任何影片引用的人物和系列
        tx.execute_batch(
            "DELETE FROM person WHERE id NOT IN (SELECT DISTINCT person_id FROM credit);
             DELETE FROM search_index WHERE entity = 'person' AND entity_id NOT IN (SELECT id FROM person);
             DELETE FROM collection WHERE id NOT IN (SELECT DISTINCT collection_id FROM collection_item);
             DELETE FROM search_index WHERE entity = 'collection' AND entity_id NOT IN (SELECT id FROM collection);",
        )?;
        tx.commit()?;
        Ok((art_ids, managed))
    }

    /// (folder_id, library_id, path)
    pub fn library_folders(&self, library_id: Option<i64>) -> Result<Vec<(i64, i64, String)>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT f.id, f.library_id, f.path FROM library_folder f JOIN library l ON l.id = f.library_id
             WHERE (?1 IS NULL AND l.enabled = 1) OR f.library_id = ?1 ORDER BY f.library_id, f.id",
        )?;
        let rows = s.query_map([library_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ───────────────────────── 图片 ─────────────────────────

    pub fn artwork_source(&self, id: i64) -> Result<Option<ArtworkSource>> {
        Ok(self
            .reader()
            .prepare_cached("SELECT id, storage, path, source_mtime FROM artwork WHERE id = ?1")?
            .query_row([id], |r| Ok(ArtworkSource { id: r.get(0)?, storage: r.get(1)?, path: r.get(2)?, source_mtime: r.get(3)? }))
            .optional()?)
    }

    /// 待分析的图片：主海报、主背景、人物头像优先
    pub fn pending_artworks(&self, limit: i64) -> Result<Vec<PendingArtwork>> {
        let c = self.reader();
        let mut s = c.prepare_cached(
            "SELECT id, path, type, storage FROM artwork
             WHERE thumbs_ready = 0 AND analyze_error IS NULL AND storage <> 'remote' AND path IS NOT NULL
             ORDER BY is_primary DESC, type = 'poster' DESC, type = 'profile' DESC, id LIMIT ?1",
        )?;
        let rows = s.query_map([limit], |r| Ok(PendingArtwork { id: r.get(0)?, path: r.get(1)?, kind: r.get(2)?, storage: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn pending_artwork_count(&self) -> Result<i64> {
        Ok(self.reader().query_row(
            "SELECT count(*) FROM artwork WHERE thumbs_ready = 0 AND analyze_error IS NULL AND storage <> 'remote' AND path IS NOT NULL",
            [],
            |r| r.get(0),
        )?)
    }

    /// 写入分析结果。error 不为空表示失败（文件损坏等），之后不再重试。
    pub fn save_artwork_analysis(
        &self,
        results: &[(i64, std::result::Result<(i64, i64, String, String), String>)],
    ) -> Result<()> {
        let mut c = self.writer();
        let tx = c.transaction()?;
        for (id, r) in results {
            match r {
                Ok((w, h, hash, color)) => {
                    tx.prepare_cached(
                        "UPDATE artwork SET width = ?2, height = ?3, blurhash = ?4, dominant_color = ?5, thumbs_ready = 1 WHERE id = ?1",
                    )?
                    .execute(params![id, w, h, hash, color])?;
                }
                Err(e) => {
                    tx.prepare_cached("UPDATE artwork SET analyze_error = ?2 WHERE id = ?1")?.execute(params![id, e])?;
                }
            }
        }
        // 主图损坏时改用同类型的下一张
        tx.execute_batch(
            "UPDATE item SET poster_id = (SELECT a.id FROM artwork a WHERE a.item_id = item.id AND a.type = 'poster' AND a.analyze_error IS NULL AND a.hidden = 0 ORDER BY a.sort_order LIMIT 1)
               WHERE poster_id IN (SELECT id FROM artwork WHERE analyze_error IS NOT NULL);
             UPDATE item SET backdrop_id = (SELECT a.id FROM artwork a WHERE a.item_id = item.id AND a.type = 'backdrop' AND a.analyze_error IS NULL AND a.hidden = 0 ORDER BY a.sort_order LIMIT 1)
               WHERE backdrop_id IN (SELECT id FROM artwork WHERE analyze_error IS NOT NULL);
             UPDATE item SET logo_id = NULL WHERE logo_id IN (SELECT id FROM artwork WHERE analyze_error IS NOT NULL);
             UPDATE person SET photo_id = NULL WHERE photo_id IN (SELECT id FROM artwork WHERE analyze_error IS NOT NULL);",
        )?;
        tx.commit()?;
        Ok(())
    }

    // ───────────────────────── 设置 ─────────────────────────

    pub fn setting<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<String> =
            self.reader().query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(match v {
            Some(s) => Some(serde_json::from_str(&s)?),
            None => None,
        })
    }

    pub fn set_setting<T: serde::Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.writer().execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    /// 影片的播放文件：指定 file_id 时用它，否则用默认版本。分段影片返回全部分段。
    pub fn playable_files(&self, item_id: i64, file_id: Option<i64>) -> Result<Vec<(i64, String)>> {
        let c = self.reader();
        if let Some(fid) = file_id {
            return Ok(c
                .query_row("SELECT id, path FROM media_file WHERE id = ?1 AND item_id = ?2", params![fid, item_id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?
                .into_iter()
                .collect());
        }
        let mut s = c.prepare_cached(
            "SELECT id, path FROM media_file WHERE item_id = ?1 AND status = 'online'
               AND (part_number IS NOT NULL OR is_primary = 1)
               AND coalesce(version_label, '') = coalesce((SELECT version_label FROM media_file WHERE item_id = ?1 AND is_primary = 1), '')
             ORDER BY coalesce(part_number, 0), path",
        )?;
        let rows = s.query_map([item_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 媒体文件的视频画面宽高（用于播放器按视频比例打开窗口）
    pub fn file_dimensions(&self, file_id: i64) -> Result<Option<(i64, i64)>> {
        let c = self.reader();
        let row: Option<(Option<i64>, Option<i64>)> = c
            .query_row("SELECT width, height FROM media_file WHERE id = ?1", [file_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        Ok(row.and_then(|(w, h)| match (w, h) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
            _ => None,
        }))
    }

    pub fn item_folder(&self, item_id: i64) -> Result<Option<String>> {
        Ok(self.reader().query_row("SELECT folder_path FROM item WHERE id = ?1", [item_id], |r| r.get(0)).optional()?.flatten())
    }

    pub fn item_title(&self, item_id: i64) -> Result<String> {
        Ok(self.reader().query_row("SELECT title FROM item WHERE id = ?1", [item_id], |r| r.get(0))?)
    }
}
