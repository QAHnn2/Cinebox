//! IMDb 适配器。
//!
//! - 搜索：IMDb 的搜索建议接口（v3.sg.media-imdb.com/suggestion），返回片名、年份、类型、海报；
//! - 详情：IMDb 网站自己使用的 GraphQL 接口（api.graphql.imdb.com），一次取回全部字段；
//! - 中文片名：从各地区的又名（akas）里按语言设置选取（zh-CN 取中国大陆，zh-TW 取台湾，zh-HK 取香港）。
//!
//! 两个都是 IMDb 网页在用的非公开接口，没有接口密钥，也不保证长期稳定；结构变化时只需要改这个文件。
//! 使用时请遵守 IMDb 的使用条款，控制请求频率（默认每次请求间隔 0.8 秒）。

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::http::Http;
use crate::model::{Candidate, Query, ScrapedImage, ScrapedMovie, ScrapedPerson};
use crate::{Error, Result, Scraper};

const SUGGEST: &str = "https://v3.sg.media-imdb.com/suggestion/x";
const GRAPHQL: &str = "https://api.graphql.imdb.com/";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImdbSettings {
    /// 界面语言：zh-CN / zh-TW / zh-HK / en-US，决定中文片名、类型与国家名称
    pub language: String,
    /// 最多取多少位演员
    pub cast_limit: u32,
    /// 最多下载多少张剧照 / 背景图
    pub image_limit: u32,
}

impl Default for ImdbSettings {
    fn default() -> Self {
        Self { language: "zh-CN".into(), cast_limit: 15, image_limit: 8 }
    }
}

pub struct Imdb {
    http: Http,
    settings: ImdbSettings,
    name: String,
}

impl Imdb {
    pub fn new(name: String, http: Http, settings: ImdbSettings) -> Self {
        Self { http, settings, name }
    }

    fn country(&self) -> &'static str {
        match self.settings.language.as_str() {
            "zh-TW" => "TW",
            "zh-HK" => "HK",
            "en-US" => "US",
            _ => "CN",
        }
    }

    fn graphql(&self, query: &str, variables: Value) -> Result<Value> {
        let body = json!({ "query": query, "variables": variables });
        let lang = self.settings.language.clone();
        let country = self.country();
        let r = self.http.send(
            |c| {
                c.post(GRAPHQL)
                    .header("content-type", "application/json")
                    .header("origin", "https://www.imdb.com")
                    .header("referer", "https://www.imdb.com/")
                    .header("x-imdb-client-name", "imdb-web-next-localized")
                    .header("x-imdb-user-language", &lang)
                    .header("x-imdb-user-country", country)
                    .header("accept-language", &lang)
                    .json(&body)
            },
            true,
        )?;
        let v: Value = r.json().map_err(|e| Error::Parse(format!("IMDb 返回的数据无法解析：{e}")))?;
        if let Some(errs) = v.get("errors").and_then(|e| e.as_array()).filter(|e| !e.is_empty()) {
            // 部分字段出错时 data 仍可用；完全没有 data 才算失败
            if v.pointer("/data/title").is_none_or(|t| t.is_null()) {
                return Err(Error::Parse(format!("IMDb 接口错误：{}", errs[0]["message"].as_str().unwrap_or("未知"))));
            }
        }
        Ok(v)
    }
}

/// IMDb 图片地址可以通过改后缀取指定宽度：..._V1_.jpg → ..._V1_QL80_UX1000_.jpg
pub fn sized(url: &str, width: u32) -> String {
    match url.rfind("._V1_") {
        Some(i) => format!("{}._V1_QL80_UX{width}_.jpg", &url[..i]),
        None => url.to_string(),
    }
}

/// IMDb 类型 id → 系统内置类型能识别的英文名；不在表里的用本地化名称
fn genre(id: &str, text: &str) -> String {
    const KNOWN: &[&str] = &[
        "Drama", "Comedy", "Action", "Sci-Fi", "Mystery", "Thriller", "Romance", "Horror", "Adventure", "Fantasy", "Crime",
        "Animation", "Documentary", "War", "History", "Music", "Musical", "Family", "Western", "Biography", "Sport",
    ];
    if KNOWN.contains(&id) {
        id.to_string()
    } else {
        text.trim_end_matches('片').to_string()
    }
}

const TITLE_QUERY: &str = r#"
query Title($id: ID!, $cast: Int!, $images: Int!) {
  title(id: $id) {
    id
    titleType { id }
    titleText { text }
    originalTitleText { text }
    releaseYear { year }
    releaseDate { year month day }
    runtime { seconds }
    plot { plotText { plainText } }
    taglines(first: 1) { edges { node { text } } }
    genres { genres { id text } }
    ratingsSummary { aggregateRating voteCount }
    certificate { rating }
    primaryImage { url width height }
    countriesOfOrigin { countries { id text } }
    companyCredits(first: 3, filter: { categories: ["production"] }) { edges { node { company { companyText { text } } } } }
    directors: credits(first: 5, filter: { categories: ["director"] }) {
      edges { node { name { id nameText { text } primaryImage { url } } } }
    }
    writers: credits(first: 5, filter: { categories: ["writer"] }) {
      edges { node { name { id nameText { text } primaryImage { url } } } }
    }
    cast: credits(first: $cast, filter: { categories: ["actor", "actress"] }) {
      edges { node { name { id nameText { text } primaryImage { url } } ... on Cast { characters { name } } } }
    }
    images(first: $images) { edges { node { url width height } } }
    akas(first: 200) { edges { node { text country { id } language { id } } } }
  }
}"#;

fn text(v: &Value, ptr: &str) -> Option<String> {
    v.pointer(ptr).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn edges<'a>(v: &'a Value, ptr: &str) -> impl Iterator<Item = &'a Value> {
    v.pointer(ptr).and_then(|x| x.as_array()).into_iter().flatten().filter_map(|e| e.get("node"))
}

impl Scraper for Imdb {
    fn name(&self) -> &str {
        &self.name
    }

    fn http(&self) -> &Http {
        &self.http
    }

    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String> {
        ids.iter().find(|(p, v)| p == "imdb" && v.starts_with("tt")).map(|(_, v)| v.clone())
    }

    fn search(&self, q: &Query) -> Result<Vec<Candidate>> {
        let mut out: Vec<Candidate> = Vec::new();
        for title in q.titles.iter().filter(|t| !t.trim().is_empty()).take(2) {
            // 带上年份能明显提高命中率
            let term = match q.year {
                Some(y) => format!("{} {y}", title.trim()),
                None => title.trim().to_string(),
            };
            let url = format!("{SUGGEST}/{}.json", utf8_percent_encode(&term.to_lowercase(), NON_ALPHANUMERIC));
            let r = self.http.send(|c| c.get(&url), true)?;
            let v: Value = r.json().map_err(|e| Error::Parse(e.to_string()))?;
            for d in v.get("d").and_then(|x| x.as_array()).into_iter().flatten() {
                let Some(id) = d.get("id").and_then(|x| x.as_str()).filter(|i| i.starts_with("tt")) else { continue };
                if out.iter().any(|c| c.id == id) {
                    continue;
                }
                out.push(Candidate {
                    id: id.to_string(),
                    title: text(d, "/l").unwrap_or_default(),
                    year: d.get("y").and_then(|x| x.as_i64()),
                    kind: text(d, "/qid"),
                    poster: text(d, "/i/imageUrl").map(|u| sized(&u, 300)),
                    subtitle: text(d, "/s"),
                    score: 0.0,
                });
            }
        }
        Ok(out)
    }

    fn fetch(&self, id: &str) -> Result<ScrapedMovie> {
        if !id.starts_with("tt") || !id[2..].chars().all(|c| c.is_ascii_digit()) {
            return Err(Error::Config(format!("不是有效的 IMDb 编号：{id}")));
        }
        let v = self.graphql(
            TITLE_QUERY,
            json!({ "id": id, "cast": self.settings.cast_limit.clamp(1, 50), "images": self.settings.image_limit.clamp(0, 30) }),
        )?;
        let t = v.pointer("/data/title").filter(|t| !t.is_null()).ok_or_else(|| Error::NotFound(format!("IMDb 上找不到 {id}")))?;

        // 片名：本地化又名优先（按语言设置的地区），否则用 IMDb 的显示名
        let region = self.country();
        let akas: Vec<(String, Option<String>, Option<String>)> = edges(t, "/akas/edges")
            .map(|n| (text(n, "/text").unwrap_or_default(), text(n, "/country/id"), text(n, "/language/id")))
            .collect();
        let localized = akas.iter().find(|(_, c, _)| c.as_deref() == Some(region)).map(|(t, _, _)| t.clone());
        let display = text(t, "/titleText/text");
        let original = text(t, "/originalTitleText/text");
        let title = localized.clone().or(display.clone());
        let mut aliases: Vec<String> = akas
            .iter()
            .filter(|(_, c, l)| matches!(c.as_deref(), Some("CN" | "TW" | "HK" | "SG")) || l.as_deref().is_some_and(|l| l.starts_with("zh") || l == "cmn" || l == "yue"))
            .map(|(t, _, _)| t.clone())
            .chain(display.clone())
            .filter(|a| Some(a) != title.as_ref() && Some(a) != original.as_ref())
            .collect();
        aliases.dedup();

        let release_date = match (
            t.pointer("/releaseDate/year").and_then(|x| x.as_i64()),
            t.pointer("/releaseDate/month").and_then(|x| x.as_i64()),
            t.pointer("/releaseDate/day").and_then(|x| x.as_i64()),
        ) {
            (Some(y), Some(m), Some(d)) => Some(format!("{y:04}-{m:02}-{d:02}")),
            (Some(y), Some(m), None) => Some(format!("{y:04}-{m:02}")),
            _ => None,
        };

        let mut credits = Vec::new();
        for (ptr, role) in [("/directors/edges", "director"), ("/writers/edges", "writer"), ("/cast/edges", "actor")] {
            for n in edges(t, ptr) {
                let Some(name) = text(n, "/name/nameText/text") else { continue };
                credits.push(ScrapedPerson {
                    name,
                    role: role.into(),
                    character: text(n, "/characters/0/name"),
                    photo: text(n, "/name/primaryImage/url").map(|u| sized(&u, 400)),
                    external_id: text(n, "/name/id").map(|i| ("imdb".to_string(), i)),
                });
            }
        }

        let mut images = Vec::new();
        if let Some(u) = text(t, "/primaryImage/url") {
            images.push(ScrapedImage {
                kind: "poster".into(),
                url: sized(&u, 1000),
                width: t.pointer("/primaryImage/width").and_then(|x| x.as_i64()),
                height: t.pointer("/primaryImage/height").and_then(|x| x.as_i64()),
            });
        }
        // 横图：前两张作背景，其余作剧照；竖图多为其他海报，作为备选海报
        let mut backdrops = 0;
        for n in edges(t, "/images/edges") {
            let Some(u) = text(n, "/url") else { continue };
            let (w, h) = (n.get("width").and_then(|x| x.as_i64()), n.get("height").and_then(|x| x.as_i64()));
            let landscape = matches!((w, h), (Some(w), Some(h)) if w > h);
            let kind = if !landscape {
                "poster"
            } else if backdrops < 2 {
                backdrops += 1;
                "backdrop"
            } else {
                "still"
            };
            images.push(ScrapedImage { kind: kind.into(), url: sized(&u, if landscape { 1920 } else { 1000 }), width: w, height: h });
        }

        // 先绑定到变量：尾表达式里的临时值借用了 v，直接返回会超出 v 的生命周期
        let movie = ScrapedMovie {
            source: self.name.clone(),
            title,
            original_title: original.or(display),
            year: t.pointer("/releaseYear/year").and_then(|x| x.as_i64()),
            release_date,
            runtime_min: t.pointer("/runtime/seconds").and_then(|x| x.as_i64()).map(|s| (s + 30) / 60).filter(|m| *m > 0),
            overview: text(t, "/plot/plotText/plainText"),
            tagline: edges(t, "/taglines/edges").find_map(|n| text(n, "/text")),
            content_rating: text(t, "/certificate/rating"),
            genres: t
                .pointer("/genres/genres")
                .and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .map(|g| genre(g["id"].as_str().unwrap_or_default(), g["text"].as_str().unwrap_or_default()))
                .filter(|g| !g.is_empty())
                .collect(),
            countries: t
                .pointer("/countriesOfOrigin/countries")
                .and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .filter_map(|c| c["text"].as_str().map(str::to_string))
                .collect(),
            studios: edges(t, "/companyCredits/edges").filter_map(|n| text(n, "/company/companyText/text")).collect(),
            ratings: match (t.pointer("/ratingsSummary/aggregateRating").and_then(|x| x.as_f64()), t.pointer("/ratingsSummary/voteCount").and_then(|x| x.as_i64())) {
                (Some(r), votes) => vec![("imdb".into(), r, votes)],
                _ => vec![],
            },
            external_ids: vec![("imdb".into(), id.to_string())],
            aliases,
            credits,
            images,
        };
        Ok(movie)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn image_sizes() {
        assert_eq!(
            super::sized("https://m.media-amazon.com/images/M/MV5BMjhj@._V1_.jpg", 400),
            "https://m.media-amazon.com/images/M/MV5BMjhj@._V1_QL80_UX400_.jpg"
        );
        assert_eq!(super::sized("https://x/y.jpg", 400), "https://x/y.jpg");
    }

    /// 真实网络测试：cargo test -p cinebox-scrape -- --ignored
    #[test]
    #[ignore]
    fn live_metropolis() {
        let http = crate::http::Http::new(&Default::default()).unwrap();
        let imdb = super::Imdb::new("IMDb".into(), http, Default::default());
        use crate::Scraper;
        let c = imdb.search(&crate::Query { titles: vec!["Metropolis".into()], year: Some(1927), external_ids: vec![] }).unwrap();
        assert_eq!(c[0].id, "tt0017136");
        let m = imdb.fetch("tt0017136").unwrap();
        assert_eq!(m.year, Some(1927));
        assert!(m.genres.contains(&"Sci-Fi".to_string()));
        assert!(m.credits.iter().any(|p| p.role == "director" && p.name == "Fritz Lang"));
        let it = imdb.fetch("tt0816692").unwrap();
        assert_eq!(it.title.as_deref(), Some("星际穿越"));
        assert_eq!(it.original_title.as_deref(), Some("Interstellar"));
    }
}
