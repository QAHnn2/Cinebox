//! 筛选与排序：前端筛选状态（JSON）→ 参数化 SQL。字段名走白名单，值全部绑定参数。
//! 格式见 docs/04-数据模型.md §5。

use rusqlite::types::Value;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    #[serde(default)]
    pub all: Vec<FilterCond>,
    #[serde(default)]
    pub any: Vec<FilterCond>,
    #[serde(default)]
    pub library_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterCond {
    pub field: String,
    pub op: String,
    pub value: serde_json::Value,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SortField {
    #[default]
    Added,
    Title,
    Year,
    Rating,
    UserRating,
    Runtime,
    LastPlayed,
    PlayCount,
    Size,
    Random,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SortDir {
    Asc,
    #[default]
    Desc,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sort {
    #[serde(default)]
    pub field: SortField,
    #[serde(default)]
    pub dir: SortDir,
}

pub(crate) struct SqlParts {
    pub where_sql: String,
    pub params: Vec<Value>,
}

fn as_i64(v: &serde_json::Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

fn list_values(v: &serde_json::Value) -> Vec<Value> {
    match v {
        serde_json::Value::Array(a) => a
            .iter()
            .filter_map(|x| match x {
                serde_json::Value::String(s) => Some(Value::Text(s.clone())),
                serde_json::Value::Number(n) => n.as_i64().map(Value::Integer),
                _ => None,
            })
            .collect(),
        serde_json::Value::String(s) => vec![Value::Text(s.clone())],
        serde_json::Value::Number(n) => n.as_i64().map(Value::Integer).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// 生成 `op value` 比较；返回 None 表示条件无效而被忽略
fn compare(col: &str, op: &str, v: &serde_json::Value, params: &mut Vec<Value>) -> Option<String> {
    match op {
        "=" | "!=" | ">" | ">=" | "<" | "<=" => {
            let n = v.as_f64()?;
            params.push(Value::Real(n));
            Some(format!("{col} {op} ?"))
        }
        "between" => {
            let a = v.get(0).and_then(|x| x.as_f64())?;
            let b = v.get(1).and_then(|x| x.as_f64())?;
            params.push(Value::Real(a));
            params.push(Value::Real(b));
            Some(format!("{col} BETWEEN ? AND ?"))
        }
        _ => None,
    }
}

fn bool_cond(expr_true: &str, v: &serde_json::Value) -> Option<String> {
    let b = v.as_bool()?;
    Some(if b { expr_true.to_string() } else { format!("NOT ({expr_true})") })
}

/// 多值条件。`sub` 形如 "SELECT x.item_id FROM … WHERE <匹配列>"，后面会接 `IN (json_each(?))`。
/// - `in`：命中任意一个
/// - `all`：全部命中（仅用于类型、标签这类一部影片对每个值至多一行的关联）
/// - `notIn`：一个都不命中
fn in_subquery(sub: &str, v: &serde_json::Value, op: &str, params: &mut Vec<Value>) -> Option<String> {
    let vals = list_values(v);
    if vals.is_empty() {
        return None;
    }
    let json = serde_json::to_string(&vals.iter().map(value_to_json).collect::<Vec<_>>()).ok()?;
    params.push(Value::Text(json));
    let matched = format!("{sub} IN (SELECT value FROM json_each(?))");
    Some(match op {
        "all" => format!(
            "i.id IN (SELECT item_id FROM ({matched}) GROUP BY item_id HAVING count(*) = {})",
            vals.len()
        ),
        "notIn" => format!("i.id NOT IN ({matched})"),
        _ => format!("i.id IN ({matched})"),
    })
}

fn value_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Integer(i) => serde_json::Value::from(*i),
        Value::Text(s) => serde_json::Value::from(s.clone()),
        Value::Real(f) => serde_json::Value::from(*f),
        _ => serde_json::Value::Null,
    }
}

fn cond_sql(c: &FilterCond, params: &mut Vec<Value>) -> Option<String> {
    let v = &c.value;
    match c.field.as_str() {
        "year" => compare("i.year", &c.op, v, params),
        "rating" => compare("i.rating", &c.op, v, params),
        "userRating" => compare("u.user_rating", &c.op, v, params),
        "runtime" => compare("i.runtime_min", &c.op, v, params),
        "resolution" => compare("i.best_video_height", &c.op, v, params),
        "decade" => {
            let d = as_i64(v)?;
            params.push(Value::Integer(d));
            params.push(Value::Integer(d + 9));
            Some("i.year BETWEEN ? AND ?".into())
        }
        "played" => bool_cond("coalesce(u.played, 0) = 1", v),
        "lastPlayed" => compare("u.last_played_at", &c.op, v, params),
        // 刮削状态：none / success / failed，可多选
        "scrapeState" => {
            let vals = list_values(v);
            if vals.is_empty() {
                return None;
            }
            params.push(Value::Text(serde_json::to_string(&vals.iter().map(value_to_json).collect::<Vec<_>>()).ok()?));
            Some("i.scrape_state IN (SELECT value FROM json_each(?))".into())
        }
        "favorite" => bool_cond("coalesce(u.favorite, 0) = 1", v),
        "offline" => bool_cond("i.online_file_count = 0", v),
        "hdr" => bool_cond("i.hdr_format IS NOT NULL", v),
        "hasPoster" => bool_cond("i.poster_id IS NOT NULL", v),
        // 是否有元数据（刮削成功的简介/评分等）
        "hasMetadata" => bool_cond("i.scrape_state = 'success'", v),
        // 文件状态：ok 正常（至少有一个在线文件）/ missing 文件缺失
        "fileStatus" => {
            let s = v.as_str()?;
            match s {
                "ok" => Some("i.online_file_count > 0".into()),
                "missing" => Some("i.online_file_count = 0".into()),
                _ => None,
            }
        }
        // 演员名称模糊匹配（姓名 / 原名 / 拼音 / 别名）
        "actorName" => {
            let raw = v.as_str()?.trim();
            if raw.is_empty() {
                return None;
            }
            let p = crate::text::fuzzy_like(raw).unwrap_or_else(|| format!("%{}%", raw.to_lowercase()));
            for _ in 0..4 {
                params.push(Value::Text(p.clone()));
            }
            Some(
                "EXISTS (SELECT 1 FROM credit c JOIN person p ON p.id = c.person_id \
                 WHERE c.item_id = i.id AND c.role = 'actor' AND \
                 (p.name LIKE ? OR p.original_name LIKE ? OR p.pinyin LIKE ? \
                  OR EXISTS (SELECT 1 FROM person_alias pa WHERE pa.person_id = p.id AND pa.name LIKE ?)))"
                    .to_string(),
            )
        }
        "unmatched" => bool_cond("i.match_state = 'unmatched'", v),
        "genre" => in_subquery(
            "SELECT ig.item_id FROM item_genre ig JOIN genre g ON g.id = ig.genre_id WHERE g.slug",
            v,
            &c.op,
            params,
        ),
        "tag" => in_subquery("SELECT it.item_id FROM item_tag it JOIN tag t ON t.id = it.tag_id WHERE t.name", v, &c.op, params),
        "country" => in_subquery("SELECT item_id FROM item_country WHERE country", v, &c.op, params),
        "collection" => in_subquery("SELECT item_id FROM collection_item WHERE collection_id", v, &c.op, params),
        // 关键词搜索：全文索引（标题 / 拼音 / 别名 / 演员）+ 跳字模糊匹配
        "keyword" => {
            let raw = v.as_str()?.trim();
            if raw.is_empty() {
                return None;
            }
            let Some(fts) = crate::text::fts_query(raw) else { return Some("0".into()) };
            params.push(Value::Text(fts));
            let mut ors = vec!["i.id IN (SELECT entity_id FROM search_index WHERE search_index MATCH ? AND entity = 'item')".to_string()];
            if let Some(p) = crate::text::fuzzy_like(raw) {
                // 与下面的占位符数量一一对应
                for _ in 0..6 {
                    params.push(Value::Text(p.clone()));
                }
                ors.push(
                    "(i.title LIKE ? OR i.original_title LIKE ? OR i.pinyin LIKE ? \
                      OR EXISTS (SELECT 1 FROM item_title t WHERE t.item_id = i.id AND t.title LIKE ?) \
                      OR EXISTS (SELECT 1 FROM credit c JOIN person p ON p.id = c.person_id \
                                 WHERE c.item_id = i.id AND p.name LIKE ?) \
                      OR EXISTS (SELECT 1 FROM collection_item ci JOIN collection co ON co.id = ci.collection_id \
                                 WHERE ci.item_id = i.id AND co.name LIKE ?))"
                        .to_string(),
                );
            } else if raw.chars().count() >= 2 {
                // 单字/纯符号不做模糊匹配，但系列名包含匹配仍有用（如「漫威」）
                params.push(Value::Text(format!("%{}%", raw.to_lowercase())));
                ors.push(
                    "i.id IN (SELECT ci.item_id FROM collection_item ci JOIN collection co ON co.id = ci.collection_id \
                     WHERE co.name LIKE ?)"
                        .to_string(),
                );
            }
            Some(format!("({})", ors.join(" OR ")))
        }
        "person" => {
            if list_values(v).is_empty() {
                return None;
            }
            let sub = match &c.role {
                Some(r) => {
                    // 职务参数在 SQL 里位于 json_each 参数之前，先绑定
                    params.push(Value::Text(r.clone()));
                    "SELECT item_id FROM credit WHERE role = ? AND person_id".to_string()
                }
                None => "SELECT item_id FROM credit WHERE person_id".to_string(),
            };
            // 同一人可在一部影片里担任多个职务，"all" 语义不成立，统一按 in 处理
            let op = if c.op == "notIn" { "notIn" } else { "in" };
            in_subquery(&sub, v, op, params)
        }
        _ => None,
    }
}

impl Filter {
    pub(crate) fn to_sql(&self) -> SqlParts {
        let mut params = Vec::new();
        let mut clauses = vec!["i.kind = 'movie'".to_string(), crate::query::ENABLED_ITEM.to_string()];
        if let Some(lib) = self.library_id {
            params.push(Value::Integer(lib));
            clauses.push("i.library_id = ?".into());
        }
        for c in &self.all {
            if let Some(s) = cond_sql(c, &mut params) {
                clauses.push(s);
            }
        }
        let any: Vec<String> = self.any.iter().filter_map(|c| cond_sql(c, &mut params)).collect();
        if !any.is_empty() {
            clauses.push(format!("({})", any.join(" OR ")));
        }
        SqlParts { where_sql: clauses.join(" AND "), params }
    }
}

impl Sort {
    pub(crate) fn order_sql(&self) -> String {
        let dir = if self.dir == SortDir::Asc { "ASC" } else { "DESC" };
        // 空值始终排在最后；同值按标题拼音、再按 id 保证顺序稳定
        let key = match self.field {
            SortField::Added => "i.added_at",
            SortField::Title => return format!("coalesce(i.sort_title, i.pinyin, i.title) COLLATE NOCASE {dir}, i.id"),
            // 有上映日期用日期，否则用年份；统一成文本比较（"1902-09-01" < "1903"）
            SortField::Year => "coalesce(i.release_date, printf('%04d', i.year))",
            SortField::Rating => "i.rating",
            SortField::UserRating => "u.user_rating",
            SortField::Runtime => "i.runtime_min",
            SortField::LastPlayed => "u.last_played_at",
            SortField::PlayCount => "coalesce(u.play_count, 0)",
            SortField::Size => "i.total_size",
            SortField::Random => return "random()".into(),
        };
        format!("{key} IS NULL, {key} {dir}, i.pinyin, i.id")
    }
}
