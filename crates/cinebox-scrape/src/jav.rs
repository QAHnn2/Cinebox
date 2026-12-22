//! 内置 JAV 刮削器（JavBus / JavDB / Jav321 / AVWIKI / FC2）与公共番号猜测逻辑。
//!
//! 番号猜测规则从 PowerJavScraper 同步而来，全部写死在代码里，不需要用户在页面配置。
//! 同一个文件名会按固定顺序得到多个候选番号，刮削时逐个尝试，命中即返回。

use std::collections::HashSet;
use std::sync::LazyLock;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use reqwest::header::{HeaderName, HeaderValue, COOKIE};
use serde::{Deserialize, Serialize};

use crate::{Candidate, Error, Http, Query, Result, ScrapedImage, ScrapedMovie, ScrapedPerson, Scraper};

// ═══════════════════════════ 公共番号猜测 ═══════════════════════════

static RE_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-zA-Z]{2,5}-\d{2,5})").unwrap());
static RE_N_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([nN]\d{4})").unwrap());
static RE_ALPHA_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-zA-Z]+)\s*(\d{1,5})").unwrap());
static RE_DIGIT_DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)-(\d+)$").unwrap());
static RE_DASH_NUM_TEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^.*?(\d+-\d+).*$").unwrap());
static RE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)").unwrap());
static RE_FC2: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)fc2[-_ ]?(?:ppv[-_ ]?)?(\d{5,8})").unwrap());
const MAX_QUERY_LEN: usize = 10;

fn is_numeric(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}
fn is_alpha(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic())
}
fn all_chinese(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}
fn contains_ignore_case(s: &str, needle: &str) -> bool {
    s.to_lowercase().contains(&needle.to_lowercase())
}
fn pad_left_zero(v: &str, len: usize) -> String {
    let mut s = v.to_string();
    while s.len() < len {
        s.insert(0, '0');
    }
    s
}

/// 原始查询是否无效（纯数字/纯字母/纯中文/没有字母数字组合）
pub fn invalid_query(query: &str) -> bool {
    if query.is_empty() || is_numeric(query) || is_alpha(query) || all_chinese(query) {
        return true;
    }
    !RE_CODE.is_match(query)
        && !RE_ALPHA_NUM.is_match(query)
        && !RE_DIGIT_DASH.is_match(query)
        && !RE_DASH_NUM_TEXT.is_match(query)
}

/// 给第一个 字母-数字 番号的数字部分补足三位，如 AB-12 -> AB-012；找不到返回空串
pub fn fill_zero(title: &str) -> String {
    if let Some(c) = RE_CODE.captures(title) {
        let full = c[1].to_uppercase();
        if let Some((prefix, num)) = full.split_once('-') {
            return format!("{prefix}-{}", pad_left_zero(num, 3));
        }
    }
    String::new()
}

/// 基础番号：智能模式处理 carib / Tora-Tora 等固定规则；否则取第一个 字母-数字 转大写
pub fn guess(title: &str, use_smart_mode: bool) -> String {
    if title.is_empty() {
        return String::new();
    }
    if use_smart_mode {
        if contains_ignore_case(title, "carib-whole") {
            let prefix = title.split("carib-whole").next().unwrap_or("");
            return prefix.strip_suffix('-').unwrap_or(prefix).to_string();
        } else if contains_ignore_case(title, "carib") {
            if let Some(c) = RE_DASH_NUM_TEXT.captures(title) {
                return c[1].to_lowercase();
            }
        } else if contains_ignore_case(title, "Tora-Tora Gold") {
            if let Some(c) = RE_NUMBER.captures(title) {
                return format!("TRG-{}", pad_left_zero(&c[1], 3));
            }
        } else if contains_ignore_case(title, "Tora Tora Platinum") {
            if let Some(c) = RE_NUMBER.captures(title) {
                return format!("TRP-{}", pad_left_zero(&c[1], 3));
            }
        }
    }
    if let Some(c) = RE_CODE.captures(title) {
        return c[1].to_uppercase();
    }
    title.to_string()
}

/// 特殊厂商固定改写规则（FDD / Tokyo-Hot / Kamikaze 等），其他走 字母+数字 补零
pub fn special_guess(encoded_query: &str) -> String {
    if encoded_query.starts_with("FDD-") {
        return encoded_query.replace('-', "");
    }
    if contains_ignore_case(encoded_query, "tokyo-hot")
        || (contains_ignore_case(encoded_query, "tokyo") && contains_ignore_case(encoded_query, "hot"))
    {
        if let Some(c) = RE_N_CODE.captures(encoded_query) {
            return c[1].to_lowercase();
        }
    }
    if contains_ignore_case(encoded_query, "Kamikaze") {
        if contains_ignore_case(encoded_query, "Premium") {
            if let Some(c) = RE_NUMBER.captures(encoded_query) {
                return format!("KP-{}", pad_left_zero(&c[1], 3));
            }
        } else if contains_ignore_case(encoded_query, "Street") {
            if let Some(c) = RE_NUMBER.captures(encoded_query) {
                return format!("KST-{}", pad_left_zero(&c[1], 3));
            }
        } else if contains_ignore_case(encoded_query, "Girls") {
            if let Some(c) = RE_NUMBER.captures(encoded_query) {
                return format!("KG-{}", pad_left_zero(&c[1], 2));
            }
        }
    }
    if let Some(c) = RE_ALPHA_NUM.captures(encoded_query) {
        return format!("{}-{}", c[1].to_uppercase(), pad_left_zero(&c[2], 3));
    }
    encoded_query.to_string()
}

/// 按固定顺序返回同一文件名的所有番号猜测（去重、去空、<=10 字符）
pub fn guess_candidates(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |s: String| {
        if !s.trim().is_empty() && s.chars().count() <= MAX_QUERY_LEN && seen.insert(s.clone()) {
            out.push(s);
        }
    };
    if query.trim().is_empty() || invalid_query(query) {
        return out;
    }
    let base = guess(query, false);
    add(base.clone());
    let smart = guess(query, true);
    add(smart.clone());
    add(fill_zero(&smart));
    add(special_guess(&base));
    let cleaned = Regex::new(r"[^\p{L}\p{N}\s]")
        .unwrap()
        .replace_all(query, " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    add(cleaned);
    out
}

/// 从标题里找 FC2 编号（纯数字部分）
pub fn fc2_id(text: &str) -> Option<String> {
    RE_FC2.captures(text).map(|c| c[1].to_string())
}

fn query_candidates(q: &Query) -> Vec<String> {
    let mut out = Vec::new();
    for t in &q.titles {
        for c in guess_candidates(t) {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

fn query_fc2_id(q: &Query) -> Option<String> {
    q.titles.iter().find_map(|t| fc2_id(t))
}

// ═══════════════════════════ 通用工具 ═══════════════════════════

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SiteSettings {
    pub base_url: String,
    pub cookie: String,
    pub headers: String,
}

impl SiteSettings {
    fn base(&self, default: &str) -> String {
        let b = if self.base_url.trim().is_empty() { default } else { self.base_url.trim() };
        let b = if b.starts_with("http://") || b.starts_with("https://") { b.to_string() } else { format!("https://{b}") };
        b.trim_end_matches('/').to_string()
    }
}

const URL_SET: &percent_encoding::AsciiSet =
    &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

fn enc(s: &str) -> String {
    utf8_percent_encode(s, URL_SET).to_string()
}

fn parse_headers(raw: &str) -> Result<Vec<(HeaderName, HeaderValue)>> {
    let mut out = Vec::new();
    for line in raw.lines() {
        for part in line.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let Some((k, v)) = part.split_once(':') else { continue };
            let name = HeaderName::from_bytes(k.trim().as_bytes()).map_err(|_| Error::Config(format!("请求头名称无效：{}", k.trim())))?;
            let val = HeaderValue::from_str(v.trim()).map_err(|_| Error::Config(format!("请求头内容无效：{}", k.trim())))?;
            out.push((name, val));
        }
    }
    Ok(out)
}

fn get_text(http: &Http, url: &str, cookie: &str, headers: &str) -> Result<String> {
    let extra = parse_headers(headers)?;
    let ck = cookie.trim().to_string();
    let resp = http.send(
        |c| {
            let mut rb = c.get(url);
            if !ck.is_empty() {
                rb = rb.header(COOKIE, ck.clone());
            }
            for (k, v) in &extra {
                rb = rb.header(k.clone(), v.clone());
            }
            rb
        },
        true,
    )?;
    resp.text().map_err(|e| Error::Http(e.to_string()))
}

fn post_form_text(http: &Http, url: &str, form: String, cookie: &str, headers: &str) -> Result<String> {
    let extra = parse_headers(headers)?;
    let ck = cookie.trim().to_string();
    let resp = http.send(
        |c| {
            let mut rb = c
                .post(url)
                .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(form.clone());
            if !ck.is_empty() {
                rb = rb.header(COOKIE, ck.clone());
            }
            for (k, v) in &extra {
                rb = rb.header(k.clone(), v.clone());
            }
            rb
        },
        true,
    )?;
    resp.text().map_err(|e| Error::Http(e.to_string()))
}

fn decode_html(s: &str) -> String {
    static RE_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#(x?)([0-9a-fA-F]+);").unwrap());
    let mut out = s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&nbsp;", " ");
    out = RE_NUM
        .replace_all(&out, |c: &regex::Captures| {
            let v = u32::from_str_radix(&c[2], if &c[1] == "x" || &c[1] == "X" { 16 } else { 10 }).ok();
            v.and_then(char::from_u32).map(|ch| ch.to_string()).unwrap_or_default()
        })
        .into_owned();
    out
}

fn strip_tags(s: &str) -> String {
    static RE_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]+>").unwrap());
    static RE_WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    let plain = RE_TAG.replace_all(s, " ");
    let decoded = decode_html(&plain);
    RE_WS.replace_all(decoded.trim(), " ").trim().to_string()
}

fn cap(pat: &str, s: &str) -> Option<String> {
    Regex::new(pat).ok()?.captures(s)?.get(1).map(|m| m.as_str().to_string())
}

fn attr(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(i) = tag.find(&needle) {
            let rest = &tag[i + needle.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(decode_html(&rest[..end]));
            }
        }
    }
    None
}

fn abs_url(base: &str, href: &str) -> String {
    let href = decode_html(href.trim());
    if href.starts_with("http://") || href.starts_with("https://") {
        href
    } else if let Some(rest) = href.strip_prefix("//") {
        format!("https://{rest}")
    } else if href.starts_with('/') {
        format!("{base}{href}")
    } else {
        format!("{base}/{href}")
    }
}

fn first_int(s: &str) -> Option<i64> {
    RE_NUMBER.captures(s).and_then(|c| c[1].parse().ok())
}

fn year_of(date: &str) -> Option<i64> {
    Regex::new(r"(19|20)\d{2}").ok()?.find(date).and_then(|m| m.as_str().parse().ok())
}

fn make_movie(source: &str, title: String, original_title: Option<String>, year: Option<i64>) -> ScrapedMovie {
    ScrapedMovie {
        source: source.to_string(),
        title: (!title.trim().is_empty()).then_some(title),
        original_title,
        year,
        countries: vec!["日本".into()],
        content_rating: Some("R18".into()),
        ..Default::default()
    }
}

fn add_person(movie: &mut ScrapedMovie, name: &str, role: &str) {
    add_person_full(movie, name, role, None, None);
}

fn add_person_full(
    movie: &mut ScrapedMovie,
    name: &str,
    role: &str,
    photo: Option<String>,
    external_id: Option<(String, String)>,
) {
    let name = strip_tags(name);
    if name.is_empty() || name.chars().count() > 30 {
        return;
    }
    if let Some(p) = movie.credits.iter_mut().find(|p| p.name == name) {
        if p.photo.is_none() {
            p.photo = photo;
        }
        if p.external_id.is_none() {
            p.external_id = external_id;
        }
        return;
    }
    movie.credits.push(ScrapedPerson { name, role: role.to_string(), character: None, photo, external_id });
}

fn add_poster(movie: &mut ScrapedMovie, url: Option<String>) {
    if let Some(u) = url.filter(|u| !u.trim().is_empty()) {
        if !movie.images.iter().any(|i| i.url == u) {
            movie.images.push(ScrapedImage { kind: "poster".into(), url: u, width: None, height: None });
        }
    }
}

fn add_still(movie: &mut ScrapedMovie, url: &str, limit: usize) {
    let u = url.trim().to_string();
    if u.is_empty() || movie.images.iter().filter(|i| i.kind == "still").count() >= limit {
        return;
    }
    if !movie.images.iter().any(|i| i.url == u) {
        movie.images.push(ScrapedImage { kind: "still".into(), url: u, width: None, height: None });
    }
}

fn collect_links_re(html: &str, pat: &str) -> Vec<String> {
    let re = match Regex::new(pat) {
        Ok(r) => r,
        Err(_) => return vec![],
    };
    let mut out = Vec::new();
    for c in re.captures_iter(html) {
        let name = strip_tags(&c[1]);
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// JavDB 对未登录访客可能把详情页重定向到登录/验证页。这种页面仍然返回 200，
/// 若不识别会被当成“抓取成功但所有字段为空”，进而把影片原有元数据清空。
fn is_javdb_login_page(html: &str) -> bool {
    html.contains("auth-captcha")
        || html.contains("data-auth-captcha-url-value")
        || html.contains("/rucaptcha/")
        || html.contains("name=\"_rucaptcha\"")
        || html.contains("name=\"user[email]\"")
        || html.contains("name=\"user[password]\"")
        || html.contains("登入 | JavDB")
        || html.contains("<title>登入")
}

fn first_error_or_empty(results: Vec<Result<Vec<Candidate>>>) -> Result<Vec<Candidate>> {
    let mut last_err = None;
    for r in results {
        match r {
            Ok(v) if !v.is_empty() => return Ok(v),
            Ok(_) => {}
            Err(e) => last_err = Some(e),
        }
    }
    if let Some(e) = last_err {
        Err(e)
    } else {
        Ok(vec![])
    }
}

// ═══════════════════════════ JavBus ═══════════════════════════

const JAVBUS_DEFAULT: &str = "https://www.javsee.bond";

pub struct JavBus {
    name: String,
    http: Http,
    s: SiteSettings,
}

impl JavBus {
    pub fn new(name: String, http: Http, s: SiteSettings) -> Self {
        Self { name, http, s }
    }
    fn cookie(&self) -> String {
        let u = self.s.cookie.trim();
        if u.contains("dv=") || u.contains("existmag=") {
            u.to_string()
        } else if u.is_empty() {
            "existmag=all; dv=1".into()
        } else {
            format!("existmag=all; dv=1; {u}")
        }
    }
    fn parse_search(base: &str, html: &str) -> Vec<Candidate> {
        let re = match Regex::new(r#"(?s)<a class="movie-box" href="([^"]+)"[^>]*>(.*?)</a>"#) {
            Ok(r) => r,
            Err(_) => return vec![],
        };
        let mut out = Vec::new();
        for c in re.captures_iter(html) {
            let href = abs_url(base, &c[1]);
            let block = &c[2];
            let poster = Regex::new(r#"<img[^>]+src="([^"]+)""#).ok().and_then(|r| r.captures(block)).map(|x| abs_url(base, &x[1]));
            let title = Regex::new(r#"<img[^>]+title="([^"]+)""#).ok().and_then(|r| r.captures(block)).map(|x| strip_tags(&x[1]))
                .or_else(|| cap(r#"<span class="photo-info">.*?</span>"#, block).map(|x| strip_tags(&x)));
            let dates: Vec<String> = Regex::new(r"<date>([^<]+)</date>").ok().map(|r| r.captures_iter(block).map(|x| x[1].to_string()).collect()).unwrap_or_default();
            let code = dates.first().cloned().unwrap_or_default();
            let rel = dates.get(1).cloned().unwrap_or_default();
            let real_title = title.unwrap_or_default();
            let full_title = if real_title.to_uppercase().contains(&code.to_uppercase()) || code.is_empty() {
                real_title
            } else {
                format!("{code} {real_title}").trim().to_string()
            };
            out.push(Candidate {
                id: href,
                title: full_title,
                year: year_of(&rel),
                kind: Some("movie".into()),
                poster,
                subtitle: Some(format!("{code} · {rel}").trim_matches(|ch| ch == ' ' || ch == '·').to_string()),
                score: 0.0,
            });
            if out.len() >= 10 {
                break;
            }
        }
        out
    }
}

fn jb_info(html: &str, label: &str) -> Option<String> {
    let marker = format!("<span class=\"header\">{label}:</span>");
    let i = html.find(&marker)?;
    let rest = &html[i + marker.len()..];
    let end = rest.find("</p>").unwrap_or(rest.len().min(800));
    let v = strip_tags(&rest[..end]);
    let v = v.trim().trim_start_matches(':').trim().to_string();
    if v.is_empty() { None } else { Some(v) }
}

impl Scraper for JavBus {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind(&self) -> &'static str {
        "javbus"
    }
    fn search(&self, q: &Query) -> Result<Vec<Candidate>> {
        let base = self.s.base(JAVBUS_DEFAULT);
        let ck = self.cookie();
        let candidates = query_candidates(q);
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let mut results = Vec::new();
        for code in candidates.iter().take(6) {
            let url = format!("{base}/search/{}&type=&parent=ce", enc(code));
            results.push((|| -> Result<Vec<Candidate>> {
                let html = get_text(&self.http, &url, &ck, &self.s.headers)?;
                if html.contains("Age Verification") {
                    return Err(Error::Http("JavBus 触发年龄验证，请在刮削器设置里填写 Cookie（含 dv=1）".into()));
                }
                Ok(Self::parse_search(&base, &html))
            })());
        }
        first_error_or_empty(results)
    }
    fn fetch(&self, id: &str) -> Result<ScrapedMovie> {
        let base = self.s.base(JAVBUS_DEFAULT);
        let url = abs_url(&base, id);
        let ck = self.cookie();
        let html = get_text(&self.http, &url, &ck, &self.s.headers)?;
        if html.contains("Age Verification") {
            return Err(Error::Http("JavBus 触发年龄验证，请在刮削器设置里填写 Cookie（含 dv=1）".into()));
        }
        let full = cap(r#"(?s)<div class="container">\s*<h3>(.*?)</h3>"#, &html)
            .map(|x| strip_tags(&x))
            .or_else(|| cap(r"(?s)<title>(.*?)</title>", &html).map(|x| strip_tags(&x).replace("- JavBus", "")))
            .unwrap_or_default();
        let code = jb_info(&html, "識別碼").or_else(|| RE_CODE.find(&full).map(|m| m.as_str().to_uppercase())).unwrap_or_default();
        let title = full.strip_prefix(&code).unwrap_or(&full).trim_start_matches([' ', '-', '：', ':']).to_string();
        let mut movie = make_movie(&self.name, if title.is_empty() { full.clone() } else { title.clone() }, if code.is_empty() { None } else { Some(format!("{code} {title}").trim().to_string()) }, None);
        movie.release_date = jb_info(&html, "發行日期");
        movie.year = movie.release_date.as_deref().and_then(year_of);
        movie.runtime_min = jb_info(&html, "長度").and_then(|v| first_int(&v));
        for label in ["製作商", "發行商"] {
            if let Some(v) = jb_info(&html, label) {
                if !movie.studios.contains(&v) {
                    movie.studios.push(v);
                }
            }
        }
        movie.genres = collect_links_re(&html, r#"(?s)<span class="genre">.*?<a[^>]*>(.*?)</a>"#);
        for a in Regex::new(r#"(?s)<a class="avatar-box[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap().captures_iter(&html) {
            let inner = &a[2];
            let name = cap(r#"<img[^>]+title="([^"]+)""#, inner)
                .or_else(|| cap(r"<span[^>]*>([^<]+)", inner))
                .unwrap_or_else(|| strip_tags(inner));
            let img = cap(r#"<img[^>]+src="([^"]+)""#, inner).unwrap_or_default();
            let photo = (!img.is_empty() && !img.contains("nowprinting")).then(|| abs_url(&base, &img));
            let star_url = abs_url(&base, &a[1]);
            add_person_full(&mut movie, &name, "actor", photo, Some(("javbus-star".into(), star_url)));
        }
        if movie.credits.iter().all(|p| p.role != "actor") {
            for n in collect_links_re(&html, r#"<a class="star-name"[^>]*>(.*?)</a>"#) {
                add_person(&mut movie, &n, "actor");
            }
        }
        let poster = cap(r#"<a class="bigImage" href="([^"]+)""#, &html).or_else(|| cap(r#"(?s)<a class="bigImage"[^>]*>\s*<img[^>]+src="([^"]+)""#, &html));
        add_poster(&mut movie, poster.map(|p| abs_url(&base, &p)));
        for s in Regex::new(r#"<a class="sample-box" href="([^"]+)""#).unwrap().captures_iter(&html) {
            add_still(&mut movie, &abs_url(&base, &s[1]), 8);
        }
        movie.external_ids.push(("javbus".into(), url));
        Ok(movie)
    }
    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String> {
        ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("javbus")).map(|(_, v)| v.clone())
    }
    fn fetch_person(&self, name: &str, ids: &[(String, String)]) -> Result<Option<ScrapedPerson>> {
        let base = self.s.base(JAVBUS_DEFAULT);
        let ck = self.cookie();
        let known = ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("javbus-star")).map(|(_, v)| v.clone());
        let url = format!("{base}/searchstar/{}", enc(name));
        let html = get_text(&self.http, &url, &ck, &self.s.headers)?;
        let re = Regex::new(r#"(?s)<a[^>]*class="avatar-box[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap();
        let target_name = strip_tags(name);
        let mut fallback: Option<ScrapedPerson> = None;
        for c in re.captures_iter(&html) {
            let inner = &c[2];
            let n = cap(r#"<img[^>]+title="([^"]+)""#, inner)
                .or_else(|| cap(r"<span[^>]*>([^<]+)", inner))
                .unwrap_or_default();
            let img = cap(r#"<img[^>]+src="([^"]+)""#, inner).unwrap_or_default();
            if img.is_empty() || img.contains("nowprinting") {
                continue;
            }
            let star_url = abs_url(&base, &c[1]);
            let cand = ScrapedPerson {
                name: strip_tags(&n),
                role: "actor".into(),
                character: None,
                photo: Some(abs_url(&base, &img)),
                external_id: Some(("javbus-star".into(), star_url.clone())),
            };
            if known.as_deref() == Some(star_url.as_str()) || cand.name == target_name {
                return Ok(Some(cand));
            }
            if fallback.is_none() {
                fallback = Some(cand);
            }
        }
        // 搜索没结果时，若已有女优页地址则直接读取该页
        if let Some(u) = known {
            if let Ok(page) = get_text(&self.http, &u, &ck, &self.s.headers) {
                if let Some(img) = cap(r#"(?s)class="photo-frame"[^>]*>.*?<img[^>]+src="([^"]+)""#, &page)
                    .filter(|x| !x.contains("nowprinting"))
                {
                    return Ok(Some(ScrapedPerson {
                        name: target_name,
                        role: "actor".into(),
                        character: None,
                        photo: Some(abs_url(&base, &img)),
                        external_id: Some(("javbus-star".into(), u)),
                    }));
                }
            }
        }
        Ok(fallback)
    }
    fn http(&self) -> &Http {
        &self.http
    }
}

// ═══════════════════════════ JavDB ═══════════════════════════

const JAVDB_DEFAULT: &str = "https://javdb.com";

pub struct JavDB {
    name: String,
    http: Http,
    s: SiteSettings,
}

impl JavDB {
    pub fn new(name: String, http: Http, s: SiteSettings) -> Self {
        Self { name, http, s }
    }
    fn actor_photo(http: &Http, actor_url: &str, cookie: &str, headers: &str) -> Option<String> {
        let page = get_text(http, actor_url, cookie, headers).ok()?;
        let raw = cap(r#"(?s)class="avatar"[^>]*style="[^"]*background-image:\s*url\(([^)]+)\)"#, &page)
            .or_else(|| cap(r#"(?s)class="actor-avatar".*?background-image:\s*url\(([^)]+)\)"#, &page))?;
        let u = raw.trim().trim_matches(['"', '\'']).trim().to_string();
        if u.is_empty() { None } else { Some(u) }
    }
    fn parse_search(base: &str, html: &str) -> Vec<Candidate> {
        let re = match Regex::new(r#"(?s)<a[^>]*href="(/v/[^"]+)"[^>]*class="box"[^>]*>(.*?)</a>"#) {
            Ok(r) => r,
            Err(_) => return vec![],
        };
        let mut out = Vec::new();
        for c in re.captures_iter(html) {
            let href = abs_url(base, &c[1]);
            let block = &c[2];
            let code = cap(r"<strong>([^<]+)</strong>", block).map(|x| strip_tags(&x)).unwrap_or_default();
            let rest = cap(r#"(?s)<div class="video-title">.*?<strong>.*?</strong>(.*?)</div>"#, block).map(|x| strip_tags(&x)).unwrap_or_default();
            let title = if code.is_empty() { rest.clone() } else if rest.to_uppercase().contains(&code.to_uppercase()) { rest.clone() } else { format!("{code} {rest}").trim().to_string() };
            let poster = Regex::new(r#"<img[^>]+src="([^"]+)""#).ok().and_then(|r| r.captures(block)).map(|x| abs_url(base, &x[1]));
            let rating = cap(r"([\d.]+)分", block);
            let date = cap(r"(\d{4}-\d{2}-\d{2})", block);
            out.push(Candidate {
                id: href,
                title,
                year: date.as_deref().and_then(year_of),
                kind: Some("movie".into()),
                poster,
                subtitle: Some(format!("{code}{} · {}", if date.is_some() { format!(" · {}", date.as_deref().unwrap_or("")) } else { String::new() }, rating.map(|r| format!("{r}分")).unwrap_or_default())),
                score: 0.0,
            });
            if out.len() >= 10 {
                break;
            }
        }
        out
    }
}

fn jd_panel_fields(html: &str) -> Vec<(String, String)> {
    let start = html.find("movie-panel-info").unwrap_or(0);
    let end = html[start..].find("</nav>").map(|i| start + i).unwrap_or(html.len());
    let panel = &html[start..end];
    let mut out = Vec::new();
    if let Ok(re) = Regex::new(r#"(?s)<div class="panel-block[^"]*">(.*?)</div>"#) {
        for c in re.captures_iter(panel) {
            let line = strip_tags(&c[1]);
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim().to_string();
                let v = v.trim().to_string();
                if !k.is_empty() && !v.is_empty() {
                    out.push((k, v));
                }
            }
        }
    }
    out
}

impl Scraper for JavDB {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind(&self) -> &'static str {
        "javdb"
    }
    fn search(&self, q: &Query) -> Result<Vec<Candidate>> {
        let base = self.s.base(JAVDB_DEFAULT);
        let candidates = query_candidates(q);
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let mut results = Vec::new();
        for code in candidates.iter().take(6) {
            let url = format!("{base}/search?q={}&f=all", enc(code));
            results.push((|| -> Result<Vec<Candidate>> {
                let html = get_text(&self.http, &url, &self.s.cookie, &self.s.headers)?;
                Ok(Self::parse_search(&base, &html))
            })());
        }
        first_error_or_empty(results)
    }
    fn fetch(&self, id: &str) -> Result<ScrapedMovie> {
        let base = self.s.base(JAVDB_DEFAULT);
        let url = abs_url(&base, id);
        let html = get_text(&self.http, &url, &self.s.cookie, &self.s.headers)?;
        if is_javdb_login_page(&html) {
            return Err(Error::Parse("JavDB 详情页要求登录（或触发了人机验证），请在「设置 → 刮削器 → JavDB」填写已登录账号的 Cookie 后重试".into()));
        }
        let h2 = cap(r#"(?s)<h2 class="title is-4">(.*?)</h2>"#, &html).unwrap_or_default();
        let code = cap(r"<strong>([^<]+)</strong>", &h2).map(|x| strip_tags(&x)).unwrap_or_default();
        let current = cap(r#"<strong class="current-title">(.*?)</strong>"#, &h2).map(|x| strip_tags(&x)).unwrap_or_default();
        let origin = cap(r#"<span[^>]*class="origin-title"[^>]*>(.*?)</span>"#, &h2).map(|x| strip_tags(&x)).unwrap_or_default();
        let title = if !current.is_empty() { current.clone() } else if !origin.is_empty() { origin.clone() } else { strip_tags(&h2) };
        if title.trim().is_empty() {
            return Err(Error::Parse("JavDB 详情页没有解析到影片标题：页面可能需要登录、被验证拦截或结构已变化，未修改影片信息".into()));
        }
        let mut movie = make_movie(&self.name, title.clone(), if origin.is_empty() || origin == title { Some(format!("{code} {title}").trim().to_string()) } else { Some(origin) }, None);
        let fields = jd_panel_fields(&html);
        let get = |keys: &[&str]| -> Option<String> {
            fields.iter().find(|(k, _)| keys.iter().any(|x| k.contains(x))).map(|(_, v)| v.clone())
        };
        movie.release_date = get(&["日期", "發行日期", "发布日期"]).and_then(|v| {
            Regex::new(r"\d{4}-\d{2}-\d{2}").ok().and_then(|r| r.find(&v)).map(|m| m.as_str().to_string())
        });
        movie.year = movie.release_date.as_deref().and_then(year_of);
        movie.runtime_min = get(&["時長", "时长"]).and_then(|v| first_int(&v));
        if let Some(v) = get(&["片商", "制作商"]) {
            movie.studios.push(v);
        }
        if let Some(v) = get(&["發行", "发行"]) {
            if !movie.studios.contains(&v) {
                movie.studios.push(v);
            }
        }
        let panel_start = html.find("movie-panel-info").unwrap_or(0);
        let panel_end = html[panel_start..].find("</nav>").map(|i| panel_start + i).unwrap_or(html.len().min(panel_start + 8000));
        let panel = &html[panel_start..panel_end];
        movie.genres = collect_links_re(panel, r#"<a href="/tags[^"]*"[^>]*>(.*?)</a>"#);
        if let Some(raw) = cap(r#"(?s)<strong>演員\s*[:：]\s*</strong>.*?<span class="value">(.*?)</span>"#, panel) {
            for c in Regex::new(r#"href="(/actors/[^"]+)"[^>]*>(.*?)</a>"#).unwrap().captures_iter(&raw) {
                let actor_url = abs_url(&base, &c[1]);
                let photo = Self::actor_photo(&self.http, &actor_url, &self.s.cookie, &self.s.headers);
                add_person_full(
                    &mut movie,
                    &strip_tags(&c[2]),
                    "actor",
                    photo,
                    Some(("javdb-actor".into(), actor_url)),
                );
            }
        }
        if let Some(raw) = cap(r#"(?s)<strong>導演\s*[:：]\s*</strong>.*?<span class="value">(.*?)</span>"#, panel) {
            for c in Regex::new(r#"href="/directors/[^"]*"[^>]*>(.*?)</a>"#).unwrap().captures_iter(&raw) {
                add_person(&mut movie, &c[1], "director");
            }
        }
        let full_panel_text = strip_tags(panel);
        if let Some(c) = Regex::new(r"([\d.]+)分[，,]\s*由\s*(\d+)\s*人").ok().and_then(|r| r.captures(&full_panel_text)) {
            if let Ok(score) = c[1].parse::<f64>() {
                let votes = c[2].parse::<i64>().ok();
                movie.ratings.push(("javdb".into(), (score * 2.0 * 10.0).round() / 10.0, votes));
            }
        }
        let poster = cap(r#"<img[^>]+class="video-cover"[^>]*src="([^"]+)""#, &html)
            .or_else(|| Regex::new(r#"<img[^>]+class="video-cover""#).ok().and_then(|r| r.find(&html)).and_then(|m| attr(&html[m.start()..html.len().min(m.start() + 400)], "src")));
        add_poster(&mut movie, poster.map(|p| abs_url(&base, &p)));
        for c in Regex::new(r#"class="tile-item"[^>]+href="(https://[^"]+)""#).unwrap().captures_iter(&html) {
            add_still(&mut movie, &decode_html(&c[1]), 8);
        }
        movie.external_ids.push(("javdb".into(), url));
        Ok(movie)
    }
    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String> {
        ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("javdb")).map(|(_, v)| v.clone())
    }
    fn fetch_person(&self, name: &str, ids: &[(String, String)]) -> Result<Option<ScrapedPerson>> {
        let Some(actor_url) = ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("javdb-actor")).map(|(_, v)| v.clone()) else {
            return Ok(None);
        };
        let page = get_text(&self.http, &actor_url, &self.s.cookie, &self.s.headers)?;
        let shown = cap(r#"<span class="actor-section-name">(.*?)</span>"#, &page).map(|x| strip_tags(&x)).filter(|x| !x.is_empty()).unwrap_or_else(|| strip_tags(name));
        let photo = cap(r#"(?s)class="avatar"[^>]*style="[^"]*background-image:\s*url\(([^)]+)\)"#, &page)
            .or_else(|| cap(r#"(?s)class="actor-avatar".*?background-image:\s*url\(([^)]+)\)"#, &page))
            .map(|x| x.trim().trim_matches(['"', '\'']).trim().to_string())
            .filter(|x| !x.is_empty());
        Ok(Some(ScrapedPerson {
            name: shown,
            role: "actor".into(),
            character: None,
            photo,
            external_id: Some(("javdb-actor".into(), actor_url)),
        }))
    }
    fn http(&self) -> &Http {
        &self.http
    }
}

// ═══════════════════════════ Jav321 ═══════════════════════════

const JAV321_DEFAULT: &str = "https://www.jav321.com";

pub struct Jav321 {
    name: String,
    http: Http,
    s: SiteSettings,
}

impl Jav321 {
    pub fn new(name: String, http: Http, s: SiteSettings) -> Self {
        Self { name, http, s }
    }
    fn video_id_from_html(html: &str) -> Option<String> {
        cap(r#"/(?:digital/video/)?([0-9a-z]+)/[0-9a-z]+ps\.jpg"#, html)
            .or_else(|| cap(r#"/([0-9a-z]+)ps\.jpg"#, html))
    }
    fn heading_title(html: &str) -> Option<(String, String)> {
        let raw = cap(r#"(?s)<div class="panel-heading">\s*<h3>(.*?)</h3>"#, html)?;
        let small = raw
            .split_once("<small>")
            .and_then(|(_, rest)| rest.split_once("</small>"))
            .map(|(s, _)| strip_tags(s))
            .unwrap_or_default();
        let heading = strip_tags(raw.split("<small>").next().unwrap_or(&raw));
        Some((heading, small))
    }
}

fn j321_segment(html: &str, label: &str) -> Option<String> {
    let marker = format!("<b>{label}</b>:");
    let i = html.find(&marker)?;
    let rest = &html[i + marker.len()..];
    let end = rest.find("<br>").unwrap_or(rest.len().min(1200));
    Some(rest[..end].to_string())
}

impl Scraper for Jav321 {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind(&self) -> &'static str {
        "jav321"
    }
    fn search(&self, q: &Query) -> Result<Vec<Candidate>> {
        let base = self.s.base(JAV321_DEFAULT);
        let candidates = query_candidates(q);
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let mut results = Vec::new();
        for code in candidates.iter().take(6) {
            let url = format!("{base}/search");
            results.push((|| -> Result<Vec<Candidate>> {
                let html = post_form_text(&self.http, &url, format!("sn={}", enc(code)), &self.s.cookie, &self.s.headers)?;
                if let Some((heading, small)) = Self::heading_title(&html) {
                    let vid = Self::video_id_from_html(&html);
                    let id = vid.map(|v| format!("{base}/video/{v}")).unwrap_or(url.clone());
                    let poster = cap(r#"<img[^>]+src="([^"]+ps\.jpg)""#, &html).map(|p| p.replace("http://", "https://"));
                    let full_title = if heading.to_uppercase().contains(&code.to_uppercase()) { heading.clone() } else { format!("{code} {heading}").trim().to_string() };
                    return Ok(vec![Candidate { id, title: full_title, year: None, kind: Some("movie".into()), poster, subtitle: Some(if small.is_empty() { code.clone() } else { format!("{code} · {small}") }), score: 0.0 }]);
                }
                let mut out = Vec::new();
                for c in Regex::new(r#"(?s)<a[^>]+href="(/video/[^"]+)"[^>]*>(.*?)</a>"#).unwrap().captures_iter(&html) {
                    let t = strip_tags(&c[2]);
                    if t.is_empty() {
                        continue;
                    }
                    out.push(Candidate { id: abs_url(&base, &c[1]), title: format!("{code} {t}").trim().to_string(), year: None, kind: Some("movie".into()), poster: None, subtitle: Some(code.clone()), score: 0.0 });
                    if out.len() >= 10 {
                        break;
                    }
                }
                Ok(out)
            })());
        }
        first_error_or_empty(results)
    }
    fn fetch(&self, id: &str) -> Result<ScrapedMovie> {
        let base = self.s.base(JAV321_DEFAULT);
        let url = abs_url(&base, id);
        let html = get_text(&self.http, &url, &self.s.cookie, &self.s.headers)?;
        let (heading, small) = Self::heading_title(&html).unwrap_or_else(|| (cap(r"(?s)<title>(.*?)</title>", &html).map(|x| strip_tags(&x)).unwrap_or_default(), String::new()));
        let code = j321_segment(&html, "品番").map(|x| strip_tags(&x).to_uppercase()).or_else(|| RE_CODE.find(&format!("{heading} {small}")).map(|m| m.as_str().to_uppercase())).unwrap_or_default();
        let title = heading.strip_prefix(&code).unwrap_or(&heading).trim_start_matches([' ', '-', '：', ':']).to_string();
        let mut movie = make_movie(&self.name, if title.is_empty() { heading.clone() } else { title }, if code.is_empty() { None } else { Some(format!("{code} {heading}").trim().to_string()) }, None);
        movie.release_date = j321_segment(&html, "配信開始日").map(|x| strip_tags(&x)).and_then(|v| Regex::new(r"\d{4}-\d{2}-\d{2}").ok().and_then(|r| r.find(&v)).map(|m| m.as_str().to_string()));
        movie.year = movie.release_date.as_deref().and_then(year_of);
        movie.runtime_min = j321_segment(&html, "収録時間").map(|x| strip_tags(&x)).and_then(|v| first_int(&v));
        if let Some(maker) = j321_segment(&html, "メーカー").map(|x| strip_tags(&x)).filter(|x| !x.is_empty()) {
            movie.studios.push(maker);
        }
        if let Some(raw) = j321_segment(&html, "ジャンル") {
            movie.genres = collect_links_re(&raw, r"<a[^>]*>(.*?)</a>");
        }
        if let Some(raw) = j321_segment(&html, "出演者") {
            let names = collect_links_re(&raw, r"<a[^>]*>(.*?)</a>");
            if names.is_empty() {
                for n in strip_tags(&raw).split([',', '、', '/', ' ']).filter(|s| !s.trim().is_empty()) {
                    add_person(&mut movie, n, "actor");
                }
            } else {
                for n in names {
                    add_person(&mut movie, &n, "actor");
                }
            }
        }
        if let Some(raw) = j321_segment(&html, "平均評価") {
            let raw_plain = strip_tags(&raw);
            if let Some(c) = Regex::new(r"([\d.]+)").ok().and_then(|r| r.captures(&raw_plain)) {
                if let Ok(score) = c[1].parse::<f64>() {
                    movie.ratings.push(("jav321".into(), (score * 2.0 * 10.0).round() / 10.0, None));
                }
            }
        }
        let overview = cap(r#"(?s)<div class="row">\s*<div class="col-md-12">\s*</div>\s*</div>\s*<div class="row">\s*<div class="col-md-12">(.*?)</div>"#, &html)
            .map(|x| strip_tags(&x)).filter(|x| !x.is_empty());
        movie.overview = overview;
        let poster = cap(r#"<img[^>]+src="([^"]+ps\.jpg)""#, &html).map(|p| p.replace("http://", "https://"));
        add_poster(&mut movie, poster);
        movie.external_ids.push(("jav321".into(), url));
        Ok(movie)
    }
    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String> {
        ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("jav321")).map(|(_, v)| v.clone())
    }
    fn http(&self) -> &Http {
        &self.http
    }
}

// ═══════════════════════════ AVWIKI ═══════════════════════════

const AVWIKI_DEFAULT: &str = "https://av-wiki.net";

pub struct Avwiki {
    name: String,
    http: Http,
    s: SiteSettings,
}

impl Avwiki {
    pub fn new(name: String, http: Http, s: SiteSettings) -> Self {
        Self { name, http, s }
    }
    fn parse_search(base: &str, html: &str) -> Vec<Candidate> {
        let mut out = Vec::new();
        for part in html.split(r#"<article class="archive-list">"#).skip(1) {
            let block = part.split("</article>").next().unwrap_or(part);
            let block = block.split("<article").next().unwrap_or(block);
            let code = cap(r#"<i class="fa fa-circle-o"></i>([^<]+)</li>"#, block).map(|x| strip_tags(&x)).unwrap_or_default();
            let title = cap(r#"(?s)<h2 class="archive-header-title">.*?<a[^>]*>(.*?)</a>"#, block).map(|x| strip_tags(&x))
                .or_else(|| cap(r#"<img[^>]+alt="([^"]+)""#, block).map(|x| strip_tags(&x)))
                .unwrap_or_default();
            let img_tag = Regex::new(r#"<img[^>]*>"#).unwrap().find(block).map(|m| m.as_str().to_string()).unwrap_or_default();
            let src = attr(&img_tag, "data-src").or_else(|| attr(&img_tag, "src")).unwrap_or_default();
            let fanza_id = cap(r#"/digital/video/([0-9a-z]+)/[0-9a-z]+p[stl]\.jpg"#, &src);
            let href = cap(r#"(?s)<div class="read-more">.*?<a[^>]+href="([^"]+)""#, block).or_else(|| fanza_id.as_ref().map(|id| format!("/{id}/")));
            let Some(href) = href else { continue };
            let poster_base = src.split('?').next().unwrap_or("").to_string();
            let poster = if poster_base.is_empty() {
                fanza_id.as_ref().map(|id| {
                    let plain = id.trim_start_matches(|ch: char| ch.is_ascii_digit());
                    format!("https://awsimgsrc.dmm.co.jp/pics_dig/digital/video/{id}/{plain}pt.jpg")
                })
            } else if poster_base.starts_with("//") {
                Some(format!("https:{poster_base}"))
            } else {
                Some(abs_url(base, &poster_base))
            };
            let full_title = if code.is_empty() || title.to_uppercase().contains(&code.to_uppercase()) { title.clone() } else { format!("{code} {title}").trim().to_string() };
            out.push(Candidate { id: abs_url(base, &href), title: full_title, year: None, kind: Some("movie".into()), poster, subtitle: Some(code), score: 0.0 });
            if out.len() >= 10 {
                break;
            }
        }
        out
    }
}

fn avwiki_dl(html: &str, label: &str) -> Option<String> {
    let pat = format!(r#"(?s)<dt>\s*{}\s*</dt>\s*<dd>(.*?)</dd>"#, regex::escape(label));
    cap(&pat, html).map(|x| strip_tags(&x)).filter(|x| !x.is_empty())
}

impl Scraper for Avwiki {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind(&self) -> &'static str {
        "avwiki"
    }
    fn search(&self, q: &Query) -> Result<Vec<Candidate>> {
        let base = self.s.base(AVWIKI_DEFAULT);
        let candidates = query_candidates(q);
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let mut results = Vec::new();
        for code in candidates.iter().take(6) {
            let url = format!("{base}/?s={}", enc(code));
            results.push((|| -> Result<Vec<Candidate>> {
                let html = get_text(&self.http, &url, &self.s.cookie, &self.s.headers)?;
                Ok(Self::parse_search(&base, &html))
            })());
        }
        first_error_or_empty(results)
    }
    fn fetch(&self, id: &str) -> Result<ScrapedMovie> {
        let base = self.s.base(AVWIKI_DEFAULT);
        let url = abs_url(&base, id);
        let html = get_text(&self.http, &url, &self.s.cookie, &self.s.headers)?;
        let code = avwiki_dl(&html, "メーカー品番").or_else(|| avwiki_dl(&html, "FANZA品番")).map(|v| v.to_uppercase()).unwrap_or_default();
        let block_title = cap(r#"(?s)<div class="blockquote-like">\s*<p>(.*?)</p>"#, &html).map(|x| strip_tags(&x)).unwrap_or_default();
        let title = block_title
            .strip_prefix(&format!("【{code}】"))
            .map(|s| s.to_string())
            .or_else(|| block_title.strip_prefix(&format!("[{code}]")).map(|s| s.to_string()))
            .unwrap_or_else(|| {
                cap(r#"(?s)<h1 class="entry-title">(.*?)<span class="entry-subtitle">"#, &html)
                    .map(|x| strip_tags(&x.trim_end_matches("まとめ")))
                    .unwrap_or_else(|| block_title)
            });
        let mut movie = make_movie(&self.name, title.clone(), (!code.is_empty()).then(|| format!("{code} {title}").trim().to_string()), None);
        movie.release_date = avwiki_dl(&html, "配信開始日").and_then(|v| Regex::new(r"\d{4}-\d{2}-\d{2}").ok().and_then(|r| r.find(&v)).map(|m| m.as_str().to_string()));
        movie.year = movie.release_date.as_deref().and_then(year_of);
        if let Some(v) = avwiki_dl(&html, "メーカー") {
            movie.studios.push(v);
        }
        if let Some(raw) = cap(r#"(?s)<dt>\s*AV女優名\s*</dt>\s*<dd>(.*?)</dd>"#, &html) {
            for c in Regex::new(r"<a[^>]*>(.*?)</a>").unwrap().captures_iter(&raw) {
                add_person(&mut movie, &strip_tags(&c[1]), "actor");
            }
        }
        let fanza = avwiki_dl(&html, "FANZA品番").unwrap_or_default();
        let fanza_lower = fanza.to_lowercase();
        if !fanza_lower.is_empty() {
            let plain = fanza_lower.trim_start_matches(|c: char| c.is_ascii_digit());
            add_poster(&mut movie, Some(format!("https://awsimgsrc.dmm.co.jp/pics_dig/digital/video/{fanza_lower}/{plain}pt.jpg")));
            add_still(&mut movie, &format!("https://pics.dmm.co.jp/digital/video/{fanza_lower}/{fanza_lower}pl.jpg"), 1);
        }
        if let Some(img) = cap(r#"(?s)<div class="article-thumbnail".*?<img[^>]+src="([^"]+)""#, &html) {
            add_poster(&mut movie, Some(abs_url(&base, &img)));
        }
        movie.external_ids.push(("avwiki".into(), url));
        Ok(movie)
    }
    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String> {
        ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("avwiki")).map(|(_, v)| v.clone())
    }
    fn http(&self) -> &Http {
        &self.http
    }
}

// ═══════════════════════════ FC2 ═══════════════════════════

const FC2_DEFAULT: &str = "https://adult.contents.fc2.com";

pub struct Fc2 {
    name: String,
    http: Http,
    s: SiteSettings,
}

impl Fc2 {
    pub fn new(name: String, http: Http, s: SiteSettings) -> Self {
        Self { name, http, s }
    }
}

impl Scraper for Fc2 {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind(&self) -> &'static str {
        "fc2"
    }
    fn search(&self, q: &Query) -> Result<Vec<Candidate>> {
        let base = self.s.base(FC2_DEFAULT);
        let Some(id) = query_fc2_id(q) else {
            return Ok(vec![]);
        };
        let url = format!("{base}/article/{id}/");
        Ok(vec![Candidate {
            id: url,
            title: format!("FC2-PPV-{id}"),
            year: None,
            kind: Some("movie".into()),
            poster: None,
            subtitle: Some(format!("FC2-PPV-{id}")),
            score: 0.0,
        }])
    }
    fn fetch(&self, id: &str) -> Result<ScrapedMovie> {
        let base = self.s.base(FC2_DEFAULT);
        let url = abs_url(&base, id);
        let html = get_text(&self.http, &url, &self.s.cookie, &self.s.headers)?;
        let id_num = fc2_id(&url).or_else(|| cap(r"商品ID\s*:\s*FC2\s*PPV\s*(\d+)", &html)).unwrap_or_default();
        let raw_title = cap(r"(?s)<title>(.*?)</title>", &html).map(|x| strip_tags(&x)).unwrap_or_default();
        let title = Regex::new(r"(?i)^FC2[-_ ]?PPV[-_ ]?\d+\s*")
            .unwrap()
            .replace(&raw_title, "")
            .split(" | ")
            .next()
            .unwrap_or(&raw_title)
            .trim()
            .to_string();
        let mut movie = make_movie(&self.name, title.clone(), if id_num.is_empty() { None } else { Some(format!("FC2-PPV-{id_num} {title}").trim().to_string()) }, None);
        if let Some(c) = Regex::new(r"販売日\s*:\s*(\d{4})/(\d{1,2})/(\d{1,2})").unwrap().captures(&html) {
            movie.release_date = Some(format!("{:04}-{:02}-{:02}", c[1].parse::<i64>().unwrap_or(0), c[2].parse::<i64>().unwrap_or(0), c[3].parse::<i64>().unwrap_or(0)));
            movie.year = year_of(&c[1]);
        }
        if let Some(v) = cap(r#"(?s)<p class="items_article_info">(\d+):(\d+)</p>"#, &html) {
            let _ = v;
            let mins = cap(r#"(?s)<p class="items_article_info">(\d+):"#, &html).and_then(|x| x.parse::<i64>().ok());
            movie.runtime_min = mins;
        }
        let poster = cap(r#"<meta[^>]+property="og:image"[^>]+content="([^"]+)""#, &html)
            .or_else(|| cap(r#"<meta[^>]+content="([^"]+)"[^>]+property="og:image""#, &html))
            .map(|x| abs_url(&base, &x));
        add_poster(&mut movie, poster);
        for c in Regex::new(r#"(?s)<a[^>]+href="(//[^"]+)"[^>]*data-image-slideshow="sample-images""#).unwrap().captures_iter(&html) {
            add_still(&mut movie, &abs_url(&base, &c[1]), 8);
        }
        for c in Regex::new(r#"<a class="tag tagTag"[^>]*data-tag="([^"]+)""#).unwrap().captures_iter(&html) {
            let tag = decode_html(&c[1]);
            if !tag.is_empty() && !movie.genres.contains(&tag) {
                movie.genres.push(tag);
            }
        }
        if let Some(seller) = cap(r#"data-article-seller-name[^>]*>(.*?)</a>"#, &html).map(|x| strip_tags(&x)).filter(|x| !x.is_empty()) {
            movie.studios.push(seller);
        }
        if let Some(desc) = cap(r#"<meta[^>]+name="description"[^>]+content="([^"]+)""#, &html) {
            movie.overview = Some(decode_html(&desc));
        }
        movie.external_ids.push(("fc2".into(), id_num));
        Ok(movie)
    }
    fn id_from_external(&self, ids: &[(String, String)]) -> Option<String> {
        ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("fc2")).map(|(_, v)| {
            if v.starts_with("http") {
                v.clone()
            } else {
                let n = v.rsplit(['/', ' ']).next().unwrap_or(v);
                format!("{FC2_DEFAULT}/article/{n}/")
            }
        })
    }
    fn http(&self) -> &Http {
        &self.http
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jav_code_candidates() {
        let c = guess_candidates("dcv-007 在家办公.mp4");
        assert_eq!(c.first().map(|s| s.as_str()), Some("DCV-007"));

        let c = guess_candidates("abp 123 标题");
        assert!(c.contains(&"ABP-123".to_string()));

        let c = guess_candidates("ab-12 title");
        assert_eq!(c.first().map(|s| s.as_str()), Some("AB-12"));
        assert!(c.contains(&"AB-012".to_string()));

        let c = guess_candidates("FDD-1234 title");
        assert!(c.contains(&"FDD1234".to_string()));

        let c = guess_candidates("Tokyo-Hot n1234");
        assert!(c.contains(&"n1234".to_string()));

        let c = guess_candidates("Kamikaze Premium 45");
        assert!(c.contains(&"KP-045".to_string()));

        let c = guess_candidates("carib-123-456 标题");
        assert!(c.contains(&"123-456".to_string()));

        assert!(guess_candidates("12345").is_empty());
        assert!(guess_candidates("中文标题").is_empty());
    }

    #[test]
    fn fc2_code() {
        assert_eq!(fc2_id("FC2-PPV-2364487 标题.mp4").as_deref(), Some("2364487"));
        assert_eq!(fc2_id("fc2ppv1234567.mp4").as_deref(), Some("1234567"));
    }

    #[test]
    fn javdb_login_page_and_empty_title() {
        let login = r#"<title> 登入 | JavDB 成人影片數據庫 </title><input type="email" name="user[email]"><div class="auth-captcha" data-auth-captcha-url-value="/rucaptcha/"></div>"#;
        assert!(is_javdb_login_page(login));
        assert!(!is_javdb_login_page(r#"<h2 class="title is-4"><strong>N0638</strong><strong class="current-title">标题</strong></h2>"#));

        let empty = make_movie("JavDB", "   ".into(), None, None);
        assert!(empty.title.is_none());
        assert!(!empty.has_content());
    }
}