//! 刮削：刮削器管理、单部刮削（交互选择候选）、批量刮削（后台自动匹配）、截图生成海报。
//!
//! 数据流：影片标识名 → Query → 各刮削器（按用户指定的顺序）搜索 / 定位 → 取详情（标准格式）
//! → 按优先级合并 → 下载图片到数据目录 → ScrapeApply → 入库。

use std::path::Path;

use base64::Engine;
use cinebox_db::{ManagedImage, Owner, ScrapeApply, ScrapedCredit, ScraperRow};
use cinebox_scrape::{matching, Candidate, HttpConfig, Query, ScrapedMovie, Scraper};
use rayon::prelude::*;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{args, App, Error, Result};

const KEYRING_SERVICE: &str = "Cinebox";

fn keyring_entry(name: &str) -> std::result::Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new(KEYRING_SERVICE, name)
}

fn get_secret(name: &str) -> Option<String> {
    keyring_entry(name).ok()?.get_password().ok().filter(|p| !p.is_empty())
}

/// 写入或删除（None / 空字符串）一个凭据
fn set_secret(name: &str, value: Option<&str>) -> Result<()> {
    let e = keyring_entry(name).map_err(|e| Error::Other(format!("无法访问系统凭据管理器：{e}")))?;
    match value.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => e.set_password(p).map_err(|e| Error::Other(format!("保存到凭据管理器失败：{e}")))?,
        None => match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(err) => return Err(Error::Other(format!("删除凭据失败：{err}"))),
        },
    }
    Ok(())
}

fn proxy_secret(scraper_id: i64) -> String {
    format!("scraper-{scraper_id}-proxy")
}

fn field_secret(scraper_id: i64, key: &str) -> String {
    format!("scraper-{scraper_id}-secret-{key}")
}

/// 某类型刮削器里属于密钥的设置项（如 TMDB 的 apiKey）
fn secret_keys(kind: &str) -> Vec<&'static str> {
    cinebox_scrape::kinds().into_iter().find(|k| k.kind == kind).map(|k| k.fields.iter().filter(|f| f.r#type == "secret").map(|f| f.key).collect()).unwrap_or_default()
}

/// 保存前去掉密钥字段：密钥只进凭据管理器
fn strip_secrets(kind: &str, mut settings: Value) -> Value {
    if let Some(o) = settings.as_object_mut() {
        for k in secret_keys(kind) {
            o.remove(k);
        }
    }
    settings
}

fn save_secrets(id: i64, secrets: &std::collections::HashMap<String, String>) -> Result<()> {
    for (k, v) in secrets {
        set_secret(&field_secret(id, k), Some(v.as_str()))?;
    }
    Ok(())
}

/// 刮削器是程序内置的（各家协议差异太大，只能在程序里适配），用户不能新建或删除，
/// 只能启用 / 停用、调整优先级、修改设置。启动时按支持的类型补齐配置行。
pub(crate) fn ensure_builtin_scrapers(db: &cinebox_db::Db) -> Result<()> {
    let builtin: Vec<(&str, &str, Value)> = cinebox_scrape::kinds().into_iter().map(|k| (k.kind, k.name, k.defaults)).collect();
    for id in db.ensure_scrapers(&builtin)? {
        let _ = set_secret(&proxy_secret(id), None);
    }
    Ok(())
}

/// 成人向刮削器：未开启 NSFW 时在设置页隐藏且不参与刮削
fn is_nsfw_kind(kind: &str) -> bool {
    matches!(kind, "javbus" | "javdb" | "jav321" | "avwiki" | "fc2")
}

fn build(row: &ScraperRow) -> Result<Box<dyn Scraper>> {
    let mut http: HttpConfig = serde_json::from_value(row.http.clone()).unwrap_or_default();
    http.proxy.password = get_secret(&proxy_secret(row.id));
    // 运行时把凭据管理器里的密钥注入设置
    let mut settings = row.settings.clone();
    if let Some(o) = settings.as_object_mut() {
        for k in secret_keys(&row.kind) {
            if let Some(v) = get_secret(&field_secret(row.id, k)) {
                o.insert(k.to_string(), Value::String(v));
            }
        }
    }
    cinebox_scrape::build(&row.kind, &row.name, &settings, &http).map_err(|e| Error::Other(e.to_string()))
}

/// 用于界面展示的刮削器配置（不含密码，只告诉前端是否已设置）
fn public_row(row: &ScraperRow) -> Value {
    let mut v = serde_json::to_value(row).unwrap_or_default();
    let http: HttpConfig = serde_json::from_value(row.http.clone()).unwrap_or_default();
    v["http"] = serde_json::to_value(&http).unwrap_or_default();
    v["hasPassword"] = json!(!http.proxy.username.is_empty() && get_secret(&proxy_secret(row.id)).is_some());
    // 只告诉前端哪些密钥已设置，不返回内容
    let set: serde_json::Map<String, Value> =
        secret_keys(&row.kind).into_iter().map(|k| (k.to_string(), json!(get_secret(&field_secret(row.id, k)).is_some()))).collect();
    v["secretsSet"] = Value::Object(set);
    v
}

/// 影片 → 查询条件：标识名优先（这是专门为刮削准备的标准名称），其次原名、标题
fn query_for(app: &App, item: i64, override_title: Option<&str>) -> Result<Query> {
    let t = app.db.scrape_target(item)?;
    let mut titles = Vec::new();
    let mut year = None;
    let source = override_title.map(str::to_string).or(t.scrape_name.clone());
    if let Some(s) = source.filter(|s| !s.trim().is_empty()) {
        let p = cinebox_scanner::parse_name(&s);
        titles.extend(p.original_title.clone());
        titles.push(p.title.clone());
        year = p.year;
    }
    if override_title.is_none() {
        titles.extend(t.original_title.clone());
        titles.push(t.title.clone());
        year = year.or(t.year);
    }
    let mut seen = std::collections::HashSet::new();
    titles.retain(|x| !x.trim().is_empty() && seen.insert(x.to_lowercase()));
    Ok(Query { titles, year, external_ids: if override_title.is_some() { vec![] } else { t.external_ids } })
}

fn chrome_target_url(url: &str, kind: &str) -> String {
    if !url.trim().is_empty() {
        return url.to_string();
    }
    let fallback = match kind {
        "javbus" => "https://www.javsee.bond",
        "javdb" => "https://javdb.com",
        "jav321" => "https://www.jav321.com",
        "avwiki" => "https://av-wiki.net",
        "fc2" => "https://adult.contents.fc2.com",
        _ => "",
    };
    fallback.to_string()
}

/// serde 默认值：批量刮削默认匹配到一部就停止
fn default_true() -> bool {
    true
}

impl App {
    fn scraper_rows(&self, ids: Option<&[i64]>) -> Result<Vec<ScraperRow>> {
        let all = self.db.scrapers()?;
        let nsfw: bool = self.db.setting("nsfw")?.unwrap_or(false);
        let visible = |r: &ScraperRow| nsfw || !is_nsfw_kind(&r.kind);
        Ok(match ids {
            // 按调用方给的顺序（用户在弹窗里拖动后的顺序）
            Some(ids) => ids.iter().filter_map(|id| all.iter().find(|r| r.id == *id && visible(r)).cloned()).collect(),
            None => all.into_iter().filter(|r| r.enabled && visible(r)).collect(),
        })
    }

    fn save_image_bytes(&self, bytes: Vec<u8>, url: &str, kind: &str) -> Option<ManagedImage> {
        let (rel_path, hash, size) = self.store_image_bytes(&bytes, "jpg").ok()?;
        Some(ManagedImage { kind: kind.into(), rel_path, hash, size, remote_url: url.into() })
    }

    /// 下载图片到数据目录（按内容哈希命名，已有则不重复写）
    fn save_remote(&self, s: &dyn Scraper, url: &str, kind: &str) -> Option<ManagedImage> {
        let bytes = s.http().bytes(url).ok()?;
        self.save_image_bytes(bytes, url, kind)
    }

    /// 下载封面：
    /// - JAV 系刮削器（JavBus / JavDB / Jav321 / AVWIKI / FC2）的封面通常是正反面横版拼接：
    ///   裁出右半边作为海报，同时把未裁剪原图保存为 DVD 展开封面（dvdcover）。
    /// - 其他来源若是横版拼接封面，裁剪右半边作为主海报，同时保留原图作为普通海报。
    fn save_cover(&self, s: &dyn Scraper, url: &str, dvd_wrap: bool) -> Option<Vec<ManagedImage>> {
        let bytes = s.http().bytes(url).ok()?;
        if let Some(cropped) = cinebox_media::crop_landscape_cover(&bytes) {
            let cover = self.save_image_bytes(cropped, url, "poster")?;
            let mut out = vec![cover];
            // 保留未裁剪原图：普通来源仍作为普通海报，JAV 系同时作为海报与 dvdcover
            if let Some(original) = self.save_image_bytes(bytes.clone(), url, "poster") {
                out.push(original);
            }
            if dvd_wrap {
                if let Some(wrap) = self.save_image_bytes(bytes, url, "dvdcover") {
                    out.push(wrap);
                }
            }
            Some(out)
        } else {
            Some(vec![self.save_image_bytes(bytes, url, "poster")?])
        }
    }

    /// 合并后的标准结果 → 入库结构（下载图片）
    fn to_apply(&self, primary: &dyn Scraper, m: ScrapedMovie, replace_images: bool, force_overwrite_metadata: bool, confirmed: bool) -> ScrapeApply {
        // 只裁剪第一张海报（主封面），其余海报/背景等保持原图
        let cover_idx = m.images.iter().position(|img| img.kind == "poster");
        let dvd_wrap = matches!(primary.kind(), "javbus" | "javdb" | "jav321" | "avwiki" | "fc2");
        let batches: Vec<Vec<ManagedImage>> = m
            .images
            .par_iter()
            .enumerate()
            .map(|(i, img)| {
                if Some(i) == cover_idx {
                    self.save_cover(primary, &img.url, dvd_wrap).unwrap_or_default()
                } else {
                    self.save_remote(primary, &img.url, &img.kind).into_iter().collect()
                }
            })
            .collect();
        let images: Vec<ManagedImage> = batches.into_iter().flatten().collect();
        // 空字符串不当作有效元数据：避免把已有标题、简介等覆盖成空值
        let clean = |s: Option<String>| s.filter(|x| !x.trim().is_empty());
        let clean_list = |v: Vec<String>| v.into_iter().filter(|x| !x.trim().is_empty()).collect::<Vec<_>>();
        // 人物头像只取前 20 位，避免一次下载太多
        let credits: Vec<ScrapedCredit> = m
            .credits
            .par_iter()
            .enumerate()
            .map(|(i, c)| ScrapedCredit {
                name: c.name.clone(),
                role: c.role.clone(),
                character: c.character.clone(),
                external_id: c.external_id.clone(),
                photo: c.photo.as_ref().filter(|_| i < 20).and_then(|u| self.save_remote(primary, u, "profile")),
            })
            .collect();
        ScrapeApply {
            source: m.source,
            title: clean(m.title),
            original_title: clean(m.original_title),
            year: m.year,
            release_date: clean(m.release_date),
            runtime_min: m.runtime_min,
            overview: clean(m.overview),
            tagline: clean(m.tagline),
            content_rating: clean(m.content_rating),
            genres: clean_list(m.genres),
            countries: clean_list(m.countries),
            studios: clean_list(m.studios),
            ratings: m.ratings,
            external_ids: m.external_ids.into_iter().filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty()).collect(),
            aliases: clean_list(m.aliases),
            credits,
            images,
            replace_images,
            force_overwrite_metadata,
            confirmed,
        }
    }

    /// 刮削失败兜底：从视频里随机截一帧，裁成 2:3 竖版海报并设为主海报（不锁定字段）
    fn fallback_poster(&self, item: i64) -> std::result::Result<(), String> {
        let configured: Option<String> = self.db.setting::<Option<String>>("ffprobePath").ok().flatten().flatten();
        let ffmpeg = crate::probe::locate_ffmpeg(configured.as_deref()).ok_or_else(|| "没有找到 ffmpeg".to_string())?;
        let files = self.db.playable_files(item, None).map_err(|e| e.to_string())?;
        let (fid, path) = files.first().cloned().ok_or_else(|| "没有可用的视频文件".to_string())?;
        let mut duration = self.db.file_duration(fid).map_err(|e| e.to_string())?;
        if duration.is_none() {
            if let Some(fp) = crate::probe::locate(configured.as_deref()) {
                duration = crate::probe::probe(&fp, Path::new(&path)).ok().and_then(|p| p.duration_ms);
            }
        }
        let duration = duration.filter(|d| *d > 0).ok_or_else(|| "无法读取视频时长".to_string())?;
        // 避开片头片尾，在 10%–85% 之间随机取一个时间点
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let frac = 10 + (nanos.wrapping_add((item as u64).wrapping_mul(7919)) % 76);
        let at_ms = duration * frac as i64 / 100;
        let frame = crate::probe::frame(&ffmpeg, Path::new(&path), at_ms)?;
        let poster = cinebox_media::poster_from_frame(&frame).map_err(|e| e.to_string())?;
        let (rel, hash, size) = self.store_image_bytes(&poster, "jpg").map_err(|e| e.to_string())?;
        self.db.add_primary_poster_unlocked(item, &rel, &hash, size).map_err(|e| e.to_string())?;
        self.jobs.request_artwork();
        Ok(())
    }

    /// 自动刮削一部影片（批量用）：每个刮削器依次 外部 ID 直达 / 搜索 + 自动匹配；
    /// 用第一个刮削器找到的外部 ID 帮后面的刮削器定位。
    /// stop_on_first=true 时第一个命中并成功取到详情的刮削器就停止，不再请求后面的源。
    fn auto_scrape(&self, item: i64, scrapers: &[(ScraperRow, Box<dyn Scraper>)], replace_images: bool, force_overwrite_metadata: bool, stop_on_first: bool) -> std::result::Result<String, String> {
        let mut q = query_for(self, item, None).map_err(|e| e.to_string())?;
        let mut results = Vec::new();
        let mut errors = Vec::new();
        for (_, s) in scrapers {
            let id = match s.id_from_external(&q.external_ids) {
                Some(id) => Some(id),
                None => match s.search(&q) {
                    Ok(c) => matching::auto_pick(&matching::rank(&q, c)).map(|c| c.id.clone()),
                    Err(e) => {
                        errors.push(format!("{}：{e}", s.name()));
                        None
                    }
                },
            };
            if let Some(id) = id {
                match s.fetch(&id) {
                    Ok(m) if !m.has_content() => {
                        errors.push(format!("{}：未取到有效的刮削数据（可能需要登录、被验证拦截或页面结构已变化）", s.name()));
                    }
                    Ok(m) => {
                        for x in &m.external_ids {
                            if !q.external_ids.contains(x) {
                                q.external_ids.push(x.clone());
                            }
                        }
                        results.push(m);
                        if stop_on_first {
                            break;
                        }
                    }
                    Err(e) => errors.push(format!("{}：{e}", s.name())),
                }
            }
        }
        let primary = scrapers.iter().find(|(_, s)| results.iter().any(|r| r.source == s.name())).map(|(_, s)| s.as_ref());
        match (ScrapedMovie::merge(results), primary) {
            (Some(m), Some(p)) => {
                if !m.has_content() {
                    let note = format!("{}：未取到有效的刮削数据（可能需要登录、被验证拦截或页面结构已变化）", m.source);
                    let _ = self.db.set_scrape_failed(item, &note);
                    return Err(note);
                }
                let source = m.source.clone();
                let apply = self.to_apply(p, m, replace_images, force_overwrite_metadata, false);
                self.db.apply_scrape(item, &apply).map_err(|e| e.to_string())?;
                Ok(source)
            }
            _ => {
                let note = if errors.is_empty() { format!("没有找到匹配的影片（{}）", q.titles.join(" / ")) } else { errors.join("；") };
                let _ = self.db.set_scrape_failed(item, &note);
                Err(note)
            }
        }
    }

    pub(crate) fn scrape_call(&self, method: &str, a: Value) -> Result<Option<Value>> {
        let db = &self.db;
        let v = match method {
            "scrapers.kinds" => json!(cinebox_scrape::kinds()),
            "scrapers.list" => {
                let nsfw: bool = db.setting("nsfw")?.unwrap_or(false);
                json!(db.scrapers()?.iter().filter(|r| nsfw || !is_nsfw_kind(&r.kind)).map(public_row).collect::<Vec<_>>())
            }
            "scrapers.update" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                    name: Option<String>,
                    enabled: Option<bool>,
                    settings: Option<Value>,
                    http: Option<Value>,
                    /// 不传表示不修改，传空字符串表示清除
                    password: Option<String>,
                    /// 同上：键不在里面表示不修改，值为空字符串表示清除
                    #[serde(default)]
                    secrets: std::collections::HashMap<String, String>,
                }
                let A { id, name, enabled, settings, http, password, secrets } = args(a)?;
                let kind = db.scrapers()?.into_iter().find(|r| r.id == id).map(|r| r.kind).ok_or_else(|| Error::Args("刮削器不存在".into()))?;
                let settings = settings.map(|s| strip_secrets(&kind, s));
                let http = match http {
                    Some(h) => Some(serde_json::to_value(serde_json::from_value::<HttpConfig>(h).map_err(|e| Error::Args(e.to_string()))?)?),
                    None => None,
                };
                db.update_scraper(id, name.as_deref(), enabled, settings.as_ref(), http.as_ref())?;
                if let Some(p) = password {
                    set_secret(&proxy_secret(id), Some(&p))?;
                }
                save_secrets(id, &secrets)?;
                Value::Null
            }
            // 从本机 Chrome 读取指定域名的 Cookie（只返回结果给前端回填，不落库）
            "scrapers.chromeCookies" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    #[serde(default)]
                    url: String,
                    #[serde(default)]
                    kind: String,
                }
                let A { url, kind } = args(a)?;
                let target = chrome_target_url(&url, &kind);
                match crate::chrome_cookies::import_chrome_cookies(&target) {
                    Ok(r) => json!(r),
                    Err(e) => return Err(Error::Other(e)),
                }
            }
            // Chrome 扩展桥接：点击按钮后开启本地端口，等待扩展把 Cookie 发回来
            "scrapers.chromeCookiesBridgeStart" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    #[serde(default)]
                    url: String,
                    #[serde(default)]
                    kind: String,
                }
                let A { url, kind } = args(a)?;
                let target = chrome_target_url(&url, &kind);
                let dir = self.data_dir().join("chrome-cookie-extension");
                match crate::chrome_cookies::start_bridge(&target, &dir) {
                    Ok(info) => json!(info),
                    Err(e) => return Err(Error::Other(e)),
                }
            }
            "scrapers.chromeCookiesBridgePoll" => json!(crate::chrome_cookies::poll_bridge()),
            "scrapers.openChromeExtensionDir" => {
                let dir = self.data_dir().join("chrome-cookie-extension");
                crate::chrome_cookies::open_extension_dir(&dir).map_err(Error::Other)?;
                Value::Null
            }
            "scrapers.reorder" => {
                #[derive(Deserialize)]
                struct A {
                    ids: Vec<i64>,
                }
                let A { ids } = args(a)?;
                db.reorder_scrapers(&ids)?;
                Value::Null
            }
            "scrapers.test" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                }
                let A { id } = args(a)?;
                let row = self.scraper_rows(Some(&[id]))?.pop().ok_or_else(|| Error::Args("刮削器不存在或未启用".into()))?;
                let s = build(&row)?;
                let t = std::time::Instant::now();
                let r = s.search(&Query { titles: vec!["The Matrix".into()], year: Some(1999), external_ids: vec![] });
                let ms = t.elapsed().as_millis();
                match r {
                    Ok(c) => json!({ "ok": true, "ms": ms, "message": format!("连接正常，{ms} 毫秒，搜索“The Matrix 1999”得到 {} 个结果", c.len()) }),
                    Err(e) => json!({ "ok": false, "ms": ms, "message": e.to_string() }),
                }
            }

            // 单部：搜索候选
            "scrape.search" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    item_id: i64,
                    scraper_ids: Vec<i64>,
                    /// 手动输入的搜索词（覆盖标识名）
                    query: Option<String>,
                    /// 只要匹配到一部电影就停止（按刮削器顺序）；默认 true：命中即停
                    #[serde(default = "default_true")]
                    stop_on_first: bool,
                }
                let A { item_id, scraper_ids, query, stop_on_first } = args(a)?;
                let q = query_for(self, item_id, query.as_deref())?;
                let rows = self.scraper_rows(Some(&scraper_ids))?;
                let run_one = |row: &ScraperRow| -> (Value, bool) {
                    let out = build(row).and_then(|s| {
                        let known = s.id_from_external(&q.external_ids);
                        let ranked = matching::rank(&q, s.search(&q).map_err(|e| Error::Other(e.to_string()))?);
                        let auto = known.clone().or_else(|| matching::auto_pick(&ranked).map(|c| c.id.clone()));
                        Ok((ranked.into_iter().take(12).collect::<Vec<Candidate>>(), auto, known))
                    });
                    match out {
                        Ok((c, auto, known)) => {
                            let matched = auto.is_some();
                            (json!({ "scraperId": row.id, "name": row.name, "candidates": c, "suggested": auto, "known": known }), matched)
                        }
                        Err(e) => (json!({ "scraperId": row.id, "name": row.name, "candidates": [], "error": e.to_string() }), false),
                    }
                };
                let results: Vec<Value> = if stop_on_first {
                    // 按用户拖动的优先级顺序逐个搜索，第一个自动匹配到电影的刮削器就停止
                    let mut out = Vec::new();
                    for row in &rows {
                        let (v, matched) = run_one(row);
                        out.push(v);
                        if matched {
                            break;
                        }
                    }
                    out
                } else {
                    rows.par_iter().map(|row| run_one(row).0).collect()
                };
                json!({ "query": q, "results": results })
            }
            // 单部：按用户选定的候选取详情并入库
            "scrape.apply" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Pick {
                    scraper_id: i64,
                    id: String,
                }
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    item_id: i64,
                    picks: Vec<Pick>,
                    #[serde(default)]
                    replace_images: bool,
                    #[serde(default = "default_true")]
                    force_overwrite_metadata: bool,
                }
                let A { item_id, picks, replace_images, force_overwrite_metadata } = args(a)?;
                if picks.is_empty() {
                    return Err(Error::Args("没有选择任何候选".into()));
                }
                let rows = self.scraper_rows(Some(&picks.iter().map(|p| p.scraper_id).collect::<Vec<_>>()))?;
                let built: Vec<(i64, Box<dyn Scraper>)> = rows.iter().map(|r| build(r).map(|s| (r.id, s))).collect::<Result<_>>()?;
                let fetched: Vec<ScrapedMovie> = picks
                    .iter()
                    .map(|p| {
                        let s = built.iter().find(|(id, _)| *id == p.scraper_id).map(|(_, s)| s).ok_or_else(|| Error::Args("刮削器不存在".into()))?;
                        s.fetch(&p.id).map_err(|e| Error::Other(format!("{}：{e}", s.name())))
                    })
                    .collect::<Result<_>>()?;
                let primary = built.first().map(|(_, s)| s.as_ref()).ok_or_else(|| Error::Args("没有可用的刮削器".into()))?;
                let merged = ScrapedMovie::merge(fetched).ok_or_else(|| Error::Other("没有取到数据".into()))?;
                if !merged.has_content() {
                    return Err(Error::Other(format!("{}：没有取到有效的刮削数据（可能需要登录、被验证拦截或页面结构已变化），未修改影片信息", merged.source)));
                }
                let source = merged.source.clone();
                let apply = self.to_apply(primary, merged, replace_images, force_overwrite_metadata, true);
                let images = apply.images.len();
                db.apply_scrape(item_id, &apply)?;
                self.jobs.request_artwork();
                json!({ "source": source, "images": images })
            }
            // 批量：后台自动匹配
            "scrape.batch" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    ids: Vec<i64>,
                    scraper_ids: Vec<i64>,
                    #[serde(default)]
                    replace_images: bool,
                    #[serde(default = "default_true")]
                    force_overwrite_metadata: bool,
                    /// 默认 true：第一个命中并取到详情的刮削器就停；false：全部匹配后合并
                    #[serde(default = "default_true")]
                    stop_on_first: bool,
                    /// 刮削不到时，自动从视频随机截图裁成竖版海报
                    #[serde(default = "default_true")]
                    fallback_screenshot: bool,
                }
                let A { ids, scraper_ids, replace_images, force_overwrite_metadata, stop_on_first, fallback_screenshot } = args(a)?;
                let rows = self.scraper_rows(Some(&scraper_ids))?;
                if rows.is_empty() {
                    return Err(Error::Args("请至少选择一个刮削器".into()));
                }
                let scrapers: Vec<(ScraperRow, Box<dyn Scraper>)> = rows.into_iter().map(|r| build(&r).map(|s| (r, s))).collect::<Result<_>>()?;
                let me = self.self_arc().ok_or_else(|| Error::Other("应用正在关闭".into()))?;
                let total = ids.len() as u64;
                let single_title = if ids.len() == 1 {
                    db.movie_cards(&ids).ok().and_then(|mut v| v.pop()).map(|m| m.title)
                } else {
                    None
                };
                let title = match single_title {
                    Some(t) => format!("刮削《{t}》"),
                    None => format!("批量刮削（{total} 部）"),
                };
                let meta = json!({ "ids": ids });
                let ids_batch = ids.clone();
                let started = self.jobs.start_task("scrape", "scrape", &title, "正在刮削", total, true, meta, move |ctx| {
                    let (mut ok, mut failed, mut shot) = (0u64, 0u64, 0u64);
                    for (i, id) in ids_batch.iter().enumerate() {
                        if ctx.cancelled() {
                            break;
                        }
                        let movie_title = me
                            .db()
                            .movie_cards(&[*id])
                            .ok()
                            .and_then(|mut v| v.pop())
                            .map(|m| m.title)
                            .unwrap_or_else(|| format!("#{id}"));
                        let base_msg = if shot > 0 {
                            format!("成功 {ok}，失败 {failed}，随机截图 {shot}")
                        } else {
                            format!("成功 {ok}，失败 {failed}")
                        };
                        ctx.stage(format!("正在刮削《{movie_title}》（{}/{total}）", i + 1), Some(base_msg));
                        match me.auto_scrape(*id, &scrapers, replace_images, force_overwrite_metadata, stop_on_first) {
                            Ok(_) => ok += 1,
                            Err(_) => {
                                failed += 1;
                                if fallback_screenshot && me.fallback_poster(*id).is_ok() {
                                    shot += 1;
                                }
                            }
                        }
                        let msg = if shot > 0 {
                            format!("成功 {ok}，失败 {failed}，随机截图 {shot}")
                        } else {
                            format!("成功 {ok}，失败 {failed}")
                        };
                        ctx.progress(i as u64 + 1, Some(msg));
                    }
                    Ok(format!(
                        "成功 {ok}，失败 {failed}{}{}",
                        if shot > 0 { format!("（其中 {shot} 部已用随机截图作为海报）") } else { String::new() },
                        if failed > 0 { "（可用“刮削状态”筛选查看）" } else { "" }
                    ))
                });
                if !started {
                    return Err(Error::Other("已有批量刮削在进行中".into()));
                }
                Value::Null
            }
            "scrape.cancel" => {
                self.jobs.cancel_task();
                Value::Null
            }

            // 截图：在视频的若干时间点各截一帧，供用户挑选做海报
            "media.screenshots" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct A {
                    item_id: i64,
                    file_id: Option<i64>,
                    #[serde(default)]
                    count: Option<usize>,
                    /// 上一次已截过的时间点：本次重新截图会避开这些位置，保证每次拿到新画面
                    #[serde(default)]
                    avoid: Vec<i64>,
                }
                let A { item_id, file_id, count, avoid } = args(a)?;
                let configured: Option<String> = db.setting::<Option<String>>("ffprobePath")?.flatten();
                let ffmpeg = crate::probe::locate_ffmpeg(configured.as_deref())
                    .ok_or_else(|| Error::Other("没有找到 ffmpeg。请安装到 C:\\ffmpeg，或在设置 → 视频信息里指定 ffprobe 的位置（ffmpeg 需在同一目录）".into()))?;
                let files = db.playable_files(item_id, file_id)?;
                let (fid, path) = files.first().cloned().ok_or_else(|| Error::Other("这部影片没有可用的视频文件".into()))?;
                let mut duration = db.file_duration(fid)?;
                if duration.is_none() {
                    if let Some(fp) = crate::probe::locate(configured.as_deref()) {
                        duration = crate::probe::probe(&fp, Path::new(&path)).ok().and_then(|p| p.duration_ms);
                    }
                }
                let duration = duration.filter(|d| *d > 0).ok_or_else(|| Error::Other("无法读取视频时长，文件可能已损坏或不是视频".into()))?;
                let n = count.unwrap_or(8).clamp(1, 16);
                // 避开片头片尾：在 6%–92% 之间分槽随机取点；每次调用随机种子不同，
                // 并避开上一次（avoid）附近的位置，保证点「重新截图」能换一批画面
                let mut seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0)
                    ^ ((std::process::id() as u64) << 32)
                    ^ (fid as u64).wrapping_mul(0x9e3779b97f4a7c15);
                if seed == 0 {
                    seed = 0x2545F4914F6CDD1D;
                }
                let mut rnd = move || {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    seed
                };
                let lo = duration * 6 / 100;
                let hi = duration * 92 / 100;
                let span = (hi - lo).max(1);
                let gap = (duration / 40).max(1500);
                let mut points: Vec<i64> = (0..n)
                    .map(|i| {
                        let slot_start = lo + span * i as i64 / n as i64;
                        let slot_end = lo + span * (i as i64 + 1) / n as i64;
                        let slot_len = (slot_end - slot_start).max(1);
                        let mut t = slot_start + (rnd() % slot_len as u64) as i64;
                        for _ in 0..12 {
                            if !avoid.iter().any(|a| (a - t).abs() < gap) {
                                break;
                            }
                            t = slot_start + (rnd() % slot_len as u64) as i64;
                        }
                        t.clamp(0, (duration - 1000).max(0))
                    })
                    .collect();
                points.sort_unstable();
                points.dedup();
                let frames: Vec<Value> = points
                    .par_iter()
                    .filter_map(|t| {
                        crate::probe::frame(&ffmpeg, Path::new(&path), *t).ok().map(|b| {
                            json!({ "timeMs": t, "dataUrl": format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)) })
                        })
                    })
                    .collect();
                if frames.is_empty() {
                    return Err(Error::Other("无法从视频中截图".into()));
                }
                json!({ "durationMs": duration, "frames": frames })
            }
            // 前端生成的图片（如截图裁成的海报）直接上传
            "artworks.addBytes" => {
                #[derive(Deserialize)]
                struct A {
                    owner: cinebox_db::Owner,
                    #[serde(rename = "type")]
                    kind: String,
                    /// data:image/jpeg;base64,... 或纯 base64
                    data: String,
                    #[serde(default)]
                    primary: bool,
                }
                let A { owner, kind, data, primary } = args(a)?;
                let b64 = data.split_once(',').map(|(_, d)| d).unwrap_or(&data);
                let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| Error::Args(format!("图片数据无效：{e}")))?;
                let ext = if data.starts_with("data:image/png") { "png" } else { "jpg" };
                let (rel, hash, size) = self.store_image_bytes(&bytes, ext)?;
                let id = db.add_managed_artwork(owner, &kind, &rel, &hash, size)?;
                if primary {
                    db.set_primary_artwork(id)?;
                }
                db.push_undo("添加图片", &json!([{ "method": "artworks.setHidden", "args": { "id": id, "hidden": true } }]))?;
                self.jobs.request_artwork();
                json!({ "id": id })
            }
            // 单独刮削人物：按姓名在 JAV 刮削器里找演员页/头像
            "people.scrape" => {
                #[derive(Deserialize)]
                struct A {
                    id: i64,
                }
                let A { id } = args(a)?;
                let (name, ids) = db.person_scrape_target(id)?;
                let (source, aid) = self.tracked(
                    "person.scrape",
                    "scrape",
                    format!("刮削演员「{name}」头像"),
                    json!({ "personId": id }),
                    || {
                        let rows = self.scraper_rows(None)?;
                        let mut errors = Vec::new();
                        let mut found: Option<(Vec<u8>, &'static str, Option<(String, String)>)> = None;
                        let mut source = String::new();
                        for row in &rows {
                            let Ok(s) = build(row) else { continue };
                            match s.fetch_person(&name, &ids) {
                                Ok(Some(p)) => {
                                    let Some(photo_url) = p.photo.clone() else { continue };
                                    match s.http().bytes(&photo_url) {
                                        Ok(bytes) if !bytes.is_empty() => {
                                            let ext = if photo_url.to_lowercase().contains(".png") { "png" } else { "jpg" };
                                            found = Some((bytes, ext, p.external_id.clone()));
                                            source = s.name().to_string();
                                            break;
                                        }
                                        Ok(_) => errors.push(format!("{}：头像为空", s.name())),
                                        Err(e) => errors.push(format!("{}：{e}", s.name())),
                                    }
                                }
                                Ok(None) => {}
                                Err(e) => errors.push(format!("{}：{e}", s.name())),
                            }
                        }
                        let Some((bytes, ext, ext_id)) = found else {
                            return Err(Error::Other(if errors.is_empty() {
                                "没有找到这位演员的头像（请确认已启用 JavBus 或 JavDB 刮削器）".into()
                            } else {
                                errors.join("；")
                            }));
                        };
                        let (rel, hash, size) = self.store_image_bytes(&bytes, ext)?;
                        let aid = db.add_managed_artwork(Owner::Person(id), "profile", &rel, &hash, size)?;
                        db.set_primary_artwork(aid)?;
                        if let Some((provider, value)) = ext_id {
                            db.set_person_external_id(id, &provider, &value)?;
                        }
                        self.jobs.request_artwork();
                        Ok((source, aid))
                    },
                )?;
                json!({ "source": source, "artworkId": aid })
            }
            _ => return Ok(None),
        };
        Ok(Some(v))
    }
}
