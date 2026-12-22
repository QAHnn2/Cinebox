//! 系统标准的刮削数据格式。每个刮削源的适配器都把自己的数据转换成这里的结构，
//! 合并、写库、下载图片由上层统一处理，与具体来源无关。

use serde::{Deserialize, Serialize};

/// 查询条件：来自影片的标识名（解析出片名与年份）以及已知的外部 ID
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    /// 依次尝试的片名（例如英文原名、中文名）
    pub titles: Vec<String>,
    pub year: Option<i64>,
    /// 已知的外部 ID：[("imdb", "tt0017136")]
    #[serde(default)]
    pub external_ids: Vec<(String, String)>,
}

/// 搜索结果中的一条候选
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    /// 刮削源内的 ID，如 IMDb 的 tt0017136
    pub id: String,
    pub title: String,
    pub year: Option<i64>,
    /// movie / tvMovie / tvSeries / video …
    pub kind: Option<String>,
    pub poster: Option<String>,
    /// 补充说明，如主演
    pub subtitle: Option<String>,
    /// 与查询的匹配度 0–1，由 matching 计算
    #[serde(default)]
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrapedPerson {
    pub name: String,
    /// actor / director / writer
    pub role: String,
    pub character: Option<String>,
    pub photo: Option<String>,
    /// 刮削源内的人物 ID，如 IMDb 的 nm0000485
    pub external_id: Option<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrapedImage {
    /// poster / backdrop / still
    pub kind: String,
    pub url: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

/// 一部影片的完整刮削结果（标准格式）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrapedMovie {
    /// 刮削器名称，写入 scrape_sources 与图片来源
    pub source: String,
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub release_date: Option<String>,
    pub runtime_min: Option<i64>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub content_rating: Option<String>,
    /// 类型：尽量用英文标准名（Drama、Sci-Fi），入库时映射到系统类型
    pub genres: Vec<String>,
    pub countries: Vec<String>,
    pub studios: Vec<String>,
    /// (来源, 10 分制, 票数)
    pub ratings: Vec<(String, f64, Option<i64>)>,
    pub external_ids: Vec<(String, String)>,
    pub aliases: Vec<String>,
    pub credits: Vec<ScrapedPerson>,
    pub images: Vec<ScrapedImage>,
}

impl ScrapedMovie {
    /// 是否解析到了真正可用的影片信息。像登录页、验证码页、改版后的空页面，
    /// 解析器可能仍会构造出一个只带默认国家/分级的结果；这种结果不能写入影片覆盖原元数据。
    pub fn has_content(&self) -> bool {
        let non_empty = |s: &Option<String>| s.as_deref().is_some_and(|x| !x.trim().is_empty());
        non_empty(&self.title)
            || non_empty(&self.original_title)
            || non_empty(&self.release_date)
            || non_empty(&self.overview)
            || non_empty(&self.tagline)
            || self.year.is_some()
            || self.runtime_min.is_some()
            || !self.images.is_empty()
            || !self.credits.is_empty()
            || !self.genres.is_empty()
            || !self.studios.is_empty()
            || !self.ratings.is_empty()
    }

    /// 按优先级合并多个刮削结果：单值字段取第一个有值的；评分、外部 ID、别名、图片累加去重；
    /// 演职员与类型取第一个非空的来源（不同来源的人名写法不同，混合会出现重复）
    pub fn merge(results: Vec<ScrapedMovie>) -> Option<ScrapedMovie> {
        let mut it = results.into_iter();
        let mut out = it.next()?;
        let mut sources = vec![out.source.clone()];
        for r in it {
            sources.push(r.source.clone());
            macro_rules! fill {
                ($($f:ident),*) => { $( if out.$f.is_none() { out.$f = r.$f.clone(); } )* };
            }
            fill!(title, original_title, year, release_date, runtime_min, overview, tagline, content_rating);
            if out.genres.is_empty() {
                out.genres = r.genres.clone();
            }
            if out.countries.is_empty() {
                out.countries = r.countries.clone();
            }
            if out.studios.is_empty() {
                out.studios = r.studios.clone();
            }
            if out.credits.is_empty() {
                out.credits = r.credits.clone();
            }
            for x in r.ratings {
                if !out.ratings.iter().any(|y| y.0 == x.0) {
                    out.ratings.push(x);
                }
            }
            for x in r.external_ids {
                if !out.external_ids.contains(&x) {
                    out.external_ids.push(x);
                }
            }
            for x in r.aliases {
                if !out.aliases.contains(&x) {
                    out.aliases.push(x);
                }
            }
            for x in r.images {
                if !out.images.iter().any(|y| y.url == x.url) {
                    out.images.push(x);
                }
            }
        }
        out.source = sources.join(" + ");
        Some(out)
    }
}
