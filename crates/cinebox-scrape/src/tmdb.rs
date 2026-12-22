//! TMDB（The Movie Database）适配器，使用官方 API v3。
//!
//! - 需要接口密钥：在 themoviedb.org 免费申请。支持 v3 API Key（32 位）与 v4 读取令牌（长字符串，走 Bearer）。
//! - 中文：language=zh-CN 时片名、简介、标语、类型都是中文，这是 IMDb 没有的。
//! - 网络：默认用 TMDB 官方的备用域名 api.tmdb.org；国内网络通常连不上 api.themoviedb.org，可在设置里切换或配置代理。

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use serde_json::Value;

use crate::http::Http;
use crate::model::{Candidate, Query, ScrapedImage, ScrapedMovie, ScrapedPerson};
use crate::{Error, Result, Scraper};

const IMAGE_BASE: &str = "https://image.tmdb.org/t/p";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TmdbSettings {
    pub language: String,
    /// 接口密钥（由上层从系统凭据管理器取出后注入，不保存在数据库）
    pub api_key: String,
    pub base_url: String,
    pub cast_limit: u32,
    pub image_limit: u32,
}

impl Default for TmdbSettings {
    fn default() -> Self {
        Self { language: "zh-CN".into(), api_key: String::new(), base_url: "https://api.tmdb.org".into(), cast_limit: 15, image_limit: 8 }
    }
}

pub struct Tmdb {
    http: Http,
    s: TmdbSettings,
    name: String,
}

/// TMDB 类型 id → 系统内置类型能识别的英文名
fn genre(id: i64, name: &str) -> String {
    match id {
        28 => "Action",
        12 => "Adventure",
        16 => "Animation",
        35 => "Comedy",
        80 => "Crime",
        99 => "Documentary",
        18 => "Drama",
        10751 => "Family",
        14 => "Fantasy",
        36 => "History",
        27 => "Horror",
        10402 => "Music",
        9648 => "Mystery",
        10749 => "Romance",
        878 => "Sci-Fi",
        53 => "Thriller",
        10752 => "War",
        37 => "Western",
        _ => return name.trim_end_matches('片').to_string(),
    }
    .to_string()
}

/// 常见国家代码 → 中文名（与 NFO、IMDb 中文结果保持一致）；其他用 TMDB 给的英文名
fn country(iso: &str, name: &str) -> String {
    let zh = match iso {
        "CN" => "中国大陆",
        "HK" => "中国香港",
        "TW" => "中国台湾",
        "US" => "美国",
        "GB" => "英国",
        "FR" => "法国",
        "DE" => "德国",
        "JP" => "日本",
        "KR" => "韩国",
        "IT" => "意大利",
        "ES" => "西班牙",
        "IN" => "印度",
        "CA" => "加拿大",
        "AU" => "澳大利亚",
        "RU" | "SU" => "苏联",
        "SE" => "瑞典",
        "DK" => "丹麦",
        "NO" => "挪威",
        "BR" => "巴西",
        "MX" => "墨西哥",
        "TH" => "泰国",
        "NZ" => "新西兰",
        "IE" => "爱尔兰",
        "BE" => "比利时",
        "NL" => "荷兰",
        "AT" => "奥地利",
        "PL" => "波兰",
        _ => return name.to_string(),
    };
    zh.to_string()
}

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn year_of(date: Option<&str>) -> Option<i64> {
    date.and_then(|d| d.get(..4)).and_then(|y| y.parse().ok())
}

impl Tmdb {
    pub fn new(name: String, http: Http, s: TmdbSettings) -> Self {
        Self { http, s, name }
    }

    fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        let key = self.s.api_key.trim();
        if key.is_empty() {
            return Err(Error::Config("还没有填写 TMDB 接口密钥（设置 → 刮削器 → 修改）".into()));
        }
        let base = self.s.base_url.trim().trim_end_matches('/');
        let base = if base.is_empty() { "https://api.tmdb.org" } else { base };
        // v4 读取令牌很长，用 Bearer；v3 密钥放在参数里
        let bearer = key.len() > 40;
        let mut q: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", utf8_percent_encode(v, NON_ALPHANUMERIC))).collect();
        if !bearer {
            q.push(format!("api_key={key}"));
        }
        let url = format!("{base}/3{path}?{}", q.join("&"));
        let r = self.http.send(
            |c| {
                let b = c.get(&url).header("accept", "application/json");
                if bearer { b.bearer_auth(key) } else { b }
            },
            true,
        );
        let r = match r {
            Err(Error::Http(m)) if m.contains("401") => return Err(Error::Config("TMDB 接口密钥无效".into())),
            other => other?,
        };
        r.json().map_err(|e| Error::Parse(format!("TMDB 返回的数据无法解析：{e}")))
    }

    fn image(path: &str, size: &str) -> String {
        format!("{IMAGE_BASE}/{size}{path}")
    }
}

impl Scraper for Tmdb {
    fn name(&self) -> &str {
        &self.name
    }

    fn http(&self) -> &Http {
        &self.http
    }

    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String> {
        if let Some((_, v)) = ids.iter().find(|(p, v)| p == "tmdb" && v.chars().all(|c| c.is_ascii_digit())) {
            return Some(v.clone());
        }
        // 已知 IMDb 编号时用 TMDB 的 find 接口换成 TMDB 编号
        let (_, imdb) = ids.iter().find(|(p, v)| p == "imdb" && v.starts_with("tt"))?;
        let v = self.get(&format!("/find/{imdb}"), &[("external_source", "imdb_id".into())]).ok()?;
        v.pointer("/movie_results/0/id").and_then(|x| x.as_i64()).map(|i| i.to_string())
    }

    fn search(&self, q: &Query) -> Result<Vec<Candidate>> {
        let mut out: Vec<Candidate> = Vec::new();
        for title in q.titles.iter().filter(|t| !t.trim().is_empty()).take(2) {
            let mut params = vec![("query", title.trim().to_string()), ("language", self.s.language.clone()), ("include_adult", "false".into())];
            if let Some(y) = q.year {
                params.push(("year", y.to_string()));
            }
            let mut v = self.get("/search/movie", &params)?;
            // 带年份没结果时去掉年份再搜一次（年份可能不准）
            if q.year.is_some() && v.get("results").and_then(|r| r.as_array()).is_none_or(|r| r.is_empty()) {
                params.retain(|(k, _)| *k != "year");
                v = self.get("/search/movie", &params)?;
            }
            for r in v.get("results").and_then(|x| x.as_array()).into_iter().flatten() {
                let Some(id) = r.get("id").and_then(|x| x.as_i64()) else { continue };
                let id = id.to_string();
                if out.iter().any(|c| c.id == id) {
                    continue;
                }
                let title = text(r, "title").unwrap_or_default();
                let original = text(r, "original_title").filter(|o| *o != title);
                out.push(Candidate {
                    id,
                    // 打分时也要能用原名匹配：把原名放进副标题，标题用于展示
                    title,
                    year: year_of(r.get("release_date").and_then(|x| x.as_str())),
                    kind: Some("movie".into()),
                    poster: text(r, "poster_path").map(|p| Self::image(&p, "w342")),
                    subtitle: original,
                    score: 0.0,
                });
            }
        }
        Ok(out)
    }

    fn fetch(&self, id: &str) -> Result<ScrapedMovie> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return Err(Error::Config(format!("不是有效的 TMDB 编号：{id}")));
        }
        let lang = self.s.language.clone();
        let primary_lang = lang.split('-').next().unwrap_or("zh").to_string();
        let v = self.get(
            &format!("/movie/{id}"),
            &[
                ("language", lang),
                ("append_to_response", "credits,images,release_dates,external_ids".into()),
                // 图片：所选语言、英文、无文字
                ("include_image_language", format!("{primary_lang},en,null")),
            ],
        )?;
        if v.get("success").and_then(|x| x.as_bool()) == Some(false) {
            return Err(Error::NotFound(format!("TMDB 上找不到 {id}")));
        }

        let title = text(&v, "title");
        let original = text(&v, "original_title");
        let mut credits = Vec::new();
        let crew = v.pointer("/credits/crew").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        for (job, role) in [("Director", "director"), ("Screenplay", "writer"), ("Writer", "writer")] {
            for c in crew.iter().filter(|c| c["job"].as_str() == Some(job)) {
                let Some(name) = text(c, "name") else { continue };
                if credits.iter().any(|x: &ScrapedPerson| x.name == name && x.role == role) {
                    continue;
                }
                credits.push(ScrapedPerson {
                    name,
                    role: role.into(),
                    character: None,
                    photo: text(c, "profile_path").map(|p| Self::image(&p, "h632")),
                    external_id: c.get("id").and_then(|x| x.as_i64()).map(|i| ("tmdb".to_string(), i.to_string())),
                });
            }
        }
        for c in v.pointer("/credits/cast").and_then(|x| x.as_array()).into_iter().flatten().take(self.s.cast_limit.clamp(1, 50) as usize) {
            let Some(name) = text(c, "name") else { continue };
            credits.push(ScrapedPerson {
                name,
                role: "actor".into(),
                character: text(c, "character"),
                photo: text(c, "profile_path").map(|p| Self::image(&p, "h632")),
                external_id: c.get("id").and_then(|x| x.as_i64()).map(|i| ("tmdb".to_string(), i.to_string())),
            });
        }

        // 图片：主海报（按语言设置选的）+ 背景 + 其他海报，按 TMDB 的评分排序
        let limit = self.s.image_limit.clamp(0, 30) as usize;
        let mut images = Vec::new();
        if let Some(p) = text(&v, "poster_path") {
            images.push(ScrapedImage { kind: "poster".into(), url: Self::image(&p, "w780"), width: None, height: None });
        }
        if let Some(p) = text(&v, "backdrop_path") {
            images.push(ScrapedImage { kind: "backdrop".into(), url: Self::image(&p, "w1280"), width: None, height: None });
        }
        let mut extra = Vec::new();
        for (key, kind, size) in [("backdrops", "backdrop", "w1280"), ("posters", "poster", "w780")] {
            for i in v.pointer(&format!("/images/{key}")).and_then(|x| x.as_array()).into_iter().flatten() {
                let Some(p) = text(i, "file_path") else { continue };
                let url = Self::image(&p, size);
                if images.iter().any(|x| x.url == url) {
                    continue;
                }
                extra.push((
                    i.get("vote_average").and_then(|x| x.as_f64()).unwrap_or(0.0),
                    ScrapedImage {
                        kind: kind.into(),
                        url,
                        width: i.get("width").and_then(|x| x.as_i64()),
                        height: i.get("height").and_then(|x| x.as_i64()),
                    },
                ));
            }
        }
        extra.sort_by(|a, b| b.0.total_cmp(&a.0));
        images.extend(extra.into_iter().take(limit).map(|(_, i)| i));

        // 分级：优先美国
        let cert = v
            .pointer("/release_dates/results")
            .and_then(|x| x.as_array())
            .and_then(|r| r.iter().find(|x| x["iso_3166_1"].as_str() == Some("US")))
            .and_then(|x| x["release_dates"].as_array())
            .and_then(|d| d.iter().find_map(|x| text(x, "certification")));

        let mut external_ids = vec![("tmdb".to_string(), id.to_string())];
        if let Some(imdb) = text(&v, "imdb_id").or_else(|| v.pointer("/external_ids/imdb_id").and_then(|x| x.as_str()).map(str::to_string)) {
            external_ids.push(("imdb".into(), imdb));
        }

        let movie = ScrapedMovie {
            source: self.name.clone(),
            year: year_of(v.get("release_date").and_then(|x| x.as_str())),
            release_date: text(&v, "release_date"),
            runtime_min: v.get("runtime").and_then(|x| x.as_i64()).filter(|m| *m > 0),
            overview: text(&v, "overview"),
            tagline: text(&v, "tagline"),
            content_rating: cert,
            genres: v
                .get("genres")
                .and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .map(|g| genre(g["id"].as_i64().unwrap_or(0), g["name"].as_str().unwrap_or_default()))
                .filter(|g| !g.is_empty())
                .collect(),
            countries: v
                .get("production_countries")
                .and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .map(|c| country(c["iso_3166_1"].as_str().unwrap_or_default(), c["name"].as_str().unwrap_or_default()))
                .collect(),
            studios: v.get("production_companies").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|c| text(c, "name")).take(3).collect(),
            ratings: match (v.get("vote_average").and_then(|x| x.as_f64()), v.get("vote_count").and_then(|x| x.as_i64())) {
                (Some(r), Some(n)) if n > 0 => vec![("tmdb".into(), (r * 10.0).round() / 10.0, Some(n))],
                _ => vec![],
            },
            external_ids,
            aliases: original.iter().filter(|o| Some(*o) != title.as_ref()).cloned().collect(),
            original_title: original,
            title,
            credits,
            images,
        };
        Ok(movie)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps() {
        assert_eq!(genre(878, "科幻"), "Sci-Fi");
        assert_eq!(genre(10770, "电视电影"), "电视电影");
        assert_eq!(country("DE", "Germany"), "德国");
        assert_eq!(country("IS", "Iceland"), "Iceland");
    }

    /// 真实网络：CINEBOX_TMDB_KEY=… cargo test -p cinebox-scrape -- --ignored tmdb
    #[test]
    #[ignore]
    fn live_tmdb() {
        let Ok(key) = std::env::var("CINEBOX_TMDB_KEY") else { return };
        let t = Tmdb::new("TMDB".into(), Http::new(&Default::default()).unwrap(), TmdbSettings { api_key: key, ..Default::default() });
        let c = t.search(&Query { titles: vec!["Metropolis".into()], year: Some(1927), external_ids: vec![] }).unwrap();
        assert_eq!(c[0].id, "19");
        assert_eq!(t.id_from_external(&[("imdb".into(), "tt0816692".into())]).as_deref(), Some("157336"));
        let m = t.fetch("19").unwrap();
        assert_eq!(m.title.as_deref(), Some("大都会"));
        assert!(m.overview.is_some_and(|o| o.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))), "中文简介");
        assert!(m.genres.contains(&"Sci-Fi".to_string()));
        assert!(m.countries.contains(&"德国".to_string()));
        assert!(m.external_ids.contains(&("imdb".into(), "tt0017136".into())));
        assert!(m.images.iter().any(|i| i.kind == "poster"));
    }
}
