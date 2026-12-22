//! 刮削中间层。
//!
//! 每种刮削源实现 [`Scraper`]：搜索候选、按 ID 取详情，并把自己的数据格式转换成 [`model`] 里的标准结构。
//! 上层只面对标准结构，不关心数据来自哪里。新增刮削源 = 新增一个适配器 + 在 [`kinds`] / [`build`] 里登记。
//! 将来插件（M3）提供的刮削器也实现同样的接口。

pub mod http;
pub mod imdb;
pub mod jav;
pub mod matching;
pub mod model;
pub mod tmdb;

use serde::Serialize;
use serde_json::Value;

pub use http::{Http, HttpConfig, ProxyConfig, ProxyMode};
pub use model::{Candidate, Query, ScrapedImage, ScrapedMovie, ScrapedPerson};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Config(String),
    #[error("网络错误：{0}")]
    Http(String),
    #[error("{0}")]
    Parse(String),
    #[error("{0}")]
    NotFound(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub trait Scraper: Send + Sync {
    fn name(&self) -> &str;
    /// 刮削器类型标识（如 javbus / tmdb），与用户可自定义的显示名无关
    fn kind(&self) -> &'static str {
        ""
    }
    /// 搜索候选（未排序；排序与自动匹配见 matching）
    fn search(&self, q: &Query) -> Result<Vec<Candidate>>;
    /// 按刮削源内的 ID 取完整信息，转换成标准格式
    fn fetch(&self, id: &str) -> Result<ScrapedMovie>;
    /// 已知外部 ID 时直接定位，跳过搜索（例如 NFO 里已有 IMDb 编号）
    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String>;
    /// 单独刮削人物（主要用于获取头像）；不支持的源返回 None
    fn fetch_person(&self, _name: &str, _ids: &[(String, String)]) -> Result<Option<ScrapedPerson>> {
        Ok(None)
    }
    /// 下载图片用同一个客户端（同样的代理）
    fn http(&self) -> &Http;
}

/// 刮削器类型的说明与可配置项，前端据此生成设置表单
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KindInfo {
    pub kind: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub fields: Vec<Field>,
    pub defaults: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    /// select / number / text / secret（密钥：存系统凭据管理器，不进数据库，不回显）
    pub r#type: &'static str,
    pub options: Vec<(&'static str, &'static str)>,
    pub hint: &'static str,
}

/// 支持的刮削器类型
pub fn kinds() -> Vec<KindInfo> {
    let mut list = vec![
        KindInfo {
            kind: "tmdb",
            name: "TMDB",
            description: "The Movie Database，官方接口。中文片名、中文简介与标语、评分、演职员、海报与背景图；需要在 themoviedb.org 免费申请接口密钥。",
            fields: vec![
                Field { key: "apiKey", label: "接口密钥", r#type: "secret", options: vec![], hint: "API Key（v3，32 位）或 API 读取令牌（v4）。保存在 Windows 凭据管理器中。" },
                Field {
                    key: "language",
                    label: "语言",
                    r#type: "select",
                    options: vec![("zh-CN", "简体中文"), ("zh-TW", "繁体中文（台湾）"), ("zh-HK", "繁体中文（香港）"), ("en-US", "英文")],
                    hint: "片名、简介、类型的语言；该语言没有内容时 TMDB 会返回原文。",
                },
                Field {
                    key: "baseUrl",
                    label: "接口地址",
                    r#type: "select",
                    options: vec![("https://api.tmdb.org", "api.tmdb.org（国内一般可直连）"), ("https://api.themoviedb.org", "api.themoviedb.org")],
                    hint: "两个都是 TMDB 官方地址。连不上时可换另一个，或在下方配置代理。",
                },
                Field { key: "castLimit", label: "演员数量", r#type: "number", options: vec![], hint: "每部影片最多获取的演员数，1–50" },
                Field { key: "imageLimit", label: "图片数量", r#type: "number", options: vec![], hint: "除主海报、主背景外最多获取的图片数，0–30" },
            ],
            defaults: serde_json::json!({ "language": "zh-CN", "baseUrl": "https://api.tmdb.org", "castLimit": 15, "imageLimit": 8 }),
        },
        KindInfo {
        kind: "imdb",
        name: "IMDb",
        description: "互联网电影数据库。提供片名（含中文又名）、简介、评分、演职员、海报与剧照，无需接口密钥。",
        fields: vec![
            Field {
                key: "language",
                label: "语言",
                r#type: "select",
                options: vec![("zh-CN", "简体中文（中国大陆片名）"), ("zh-TW", "繁体中文（台湾片名）"), ("zh-HK", "繁体中文（香港片名）"), ("en-US", "英文")],
                hint: "决定使用哪个地区的片名，以及类型、国家的显示语言。简介目前只有英文。",
            },
            Field { key: "castLimit", label: "演员数量", r#type: "number", options: vec![], hint: "每部影片最多获取的演员数，1–50" },
            Field { key: "imageLimit", label: "图片数量", r#type: "number", options: vec![], hint: "除主海报外最多获取的剧照与背景图，0–30" },
        ],
        defaults: serde_json::json!({ "language": "zh-CN", "castLimit": 15, "imageLimit": 8 }),
        },
    ];
    list.extend(jav_kinds());
    list
}

fn jav_fields(base_hint: &'static str) -> Vec<Field> {
    vec![
        Field { key: "baseUrl", label: "镜像地址", r#type: "text", options: vec![], hint: base_hint },
        Field { key: "cookie", label: "Cookie", r#type: "text", options: vec![], hint: "可选。浏览器通过年龄验证/登录后的 Cookie，留空使用默认值。JavDB 详情页目前要求登录，请填写已登录账号的 Cookie。" },
        Field { key: "headers", label: "额外请求头", r#type: "text", options: vec![], hint: "可选。多个请求头用分号分隔，例如：Referer: https://example.com; Accept-Language: zh-CN" },
    ]
}

fn jav_defaults(base: &str) -> Value {
    serde_json::json!({ "baseUrl": base, "cookie": "", "headers": "" })
}

fn jav_kinds() -> Vec<KindInfo> {
    vec![
        KindInfo {
            kind: "javbus",
            name: "JavBus",
            description: "JavBus（Javsee 镜像）。按番号搜索，获取片名、演员、类型、片商、封面与剧照。",
            fields: jav_fields("默认 https://www.javsee.bond；可替换为可用镜像。"),
            defaults: jav_defaults("https://www.javsee.bond"),
        },
        KindInfo {
            kind: "javdb",
            name: "JavDB",
            description: "JavDB。按番号搜索，获取中/日文片名、评分、演员、类型、片商、封面与剧照。",
            fields: jav_fields("默认 https://javdb.com；可替换为可用镜像。"),
            defaults: jav_defaults("https://javdb.com"),
        },
        KindInfo {
            kind: "jav321",
            name: "Jav321",
            description: "Jav321。按番号搜索，获取片名、演员、类型、片商、封面与简介。",
            fields: jav_fields("默认 https://www.jav321.com；可替换为可用镜像。"),
            defaults: jav_defaults("https://www.jav321.com"),
        },
        KindInfo {
            kind: "avwiki",
            name: "AVWIKI",
            description: "AVWIKI。按番号搜索，获取片名、演员、片商、配信日期与封面。",
            fields: jav_fields("默认 https://av-wiki.net；可替换为可用镜像。"),
            defaults: jav_defaults("https://av-wiki.net"),
        },
        KindInfo {
            kind: "fc2",
            name: "FC2",
            description: "FC2 内容市场。从文件名里的 FC2-PPV 编号直达商品页，获取标题、日期、时长、标签、封面与样品图。",
            fields: jav_fields("默认 https://adult.contents.fc2.com；可替换为可用镜像。"),
            defaults: jav_defaults("https://adult.contents.fc2.com"),
        },
    ]
}

/// 按类型与配置创建刮削器实例
pub fn build(kind: &str, name: &str, settings: &Value, http: &HttpConfig) -> Result<Box<dyn Scraper>> {
    let client = Http::new(http)?;
    match kind {
        "imdb" => {
            let s: imdb::ImdbSettings = serde_json::from_value(settings.clone()).unwrap_or_default();
            Ok(Box::new(imdb::Imdb::new(name.to_string(), client, s)))
        }
        "tmdb" => {
            let s: tmdb::TmdbSettings = serde_json::from_value(settings.clone()).unwrap_or_default();
            Ok(Box::new(tmdb::Tmdb::new(name.to_string(), client, s)))
        }
        "javbus" => {
            let s: jav::SiteSettings = serde_json::from_value(settings.clone()).unwrap_or_default();
            Ok(Box::new(jav::JavBus::new(name.to_string(), client, s)))
        }
        "javdb" => {
            let s: jav::SiteSettings = serde_json::from_value(settings.clone()).unwrap_or_default();
            Ok(Box::new(jav::JavDB::new(name.to_string(), client, s)))
        }
        "jav321" => {
            let s: jav::SiteSettings = serde_json::from_value(settings.clone()).unwrap_or_default();
            Ok(Box::new(jav::Jav321::new(name.to_string(), client, s)))
        }
        "avwiki" => {
            let s: jav::SiteSettings = serde_json::from_value(settings.clone()).unwrap_or_default();
            Ok(Box::new(jav::Avwiki::new(name.to_string(), client, s)))
        }
        "fc2" => {
            let s: jav::SiteSettings = serde_json::from_value(settings.clone()).unwrap_or_default();
            Ok(Box::new(jav::Fc2::new(name.to_string(), client, s)))
        }
        other => Err(Error::Config(format!("不支持的刮削器类型：{other}"))),
    }
}
