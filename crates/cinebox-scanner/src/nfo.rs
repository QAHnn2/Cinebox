//! 读取影片目录中的 movie.nfo（Kodi / Jellyfin 格式）。
//! 支持 UTF-8 / UTF-16（带 BOM）/ GBK；只含一行 IMDb 链接的 NFO 也能识别。

use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Clone, Default)]
pub struct NfoActor {
    pub name: String,
    pub role: Option<String>,
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NfoVideo {
    pub codec: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_s: Option<i64>,
    pub hdr: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NfoAudio {
    pub codec: Option<String>,
    pub language: Option<String>,
    pub channels: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct Nfo {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub year: Option<i64>,
    pub premiered: Option<String>,
    pub runtime: Option<i64>,
    pub mpaa: Option<String>,
    pub tagline: Option<String>,
    pub plot: Option<String>,
    pub ratings: Vec<(String, f64, Option<i64>)>,
    pub user_rating: Option<f64>,
    pub play_count: Option<i64>,
    pub last_played: Option<String>,
    pub ids: Vec<(String, String)>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub countries: Vec<String>,
    pub studios: Vec<String>,
    pub directors: Vec<String>,
    pub writers: Vec<String>,
    pub actors: Vec<NfoActor>,
    pub set: Option<(String, Option<String>)>,
    pub video: Option<NfoVideo>,
    pub audio: Vec<NfoAudio>,
    pub subtitles: Vec<String>,
}

#[derive(Debug)]
pub enum NfoError {
    Io(std::io::Error),
    Xml(String),
}

impl std::fmt::Display for NfoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NfoError::Io(e) => write!(f, "读取失败：{e}"),
            NfoError::Xml(e) => write!(f, "XML 无效：{e}"),
        }
    }
}

static IMDB_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"tt\d{7,9}").unwrap());
static XML_ENCODING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)<\?xml[^>]*encoding\s*=\s*["']([^"']+)["']"#).unwrap());

/// 按 BOM / XML 声明 / 内容猜测编码并转成 UTF-8
fn decode(bytes: &[u8]) -> String {
    if let Some((enc, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc.decode_without_bom_handling(&bytes[bom_len..]).0.into_owned();
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]);
    if let Some(c) = XML_ENCODING.captures(&head) {
        if let Some(enc) = encoding_rs::Encoding::for_label(c[1].as_bytes()) {
            if enc != encoding_rs::UTF_8 {
                return enc.decode_without_bom_handling(bytes).0.into_owned();
            }
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // 没声明编码又不是 UTF-8：中文环境下最可能是 GBK
        Err(_) => encoding_rs::GBK.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

fn text(n: roxmltree::Node) -> Option<String> {
    let t: String = n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn child_text(n: roxmltree::Node, name: &str) -> Option<String> {
    n.children().find(|c| c.has_tag_name(name)).and_then(text)
}

fn num<T: std::str::FromStr>(s: Option<String>) -> Option<T> {
    s.and_then(|v| v.trim().parse().ok())
}

/// Kodi 允许一个标签里用 " / " 写多个值
fn multi(n: roxmltree::Node, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for c in n.children().filter(|c| c.has_tag_name(name)) {
        if let Some(t) = text(c) {
            for part in t.split(" / ") {
                let p = part.trim();
                if !p.is_empty() && !out.iter().any(|x: &String| x == p) {
                    out.push(p.to_string());
                }
            }
        }
    }
    out
}

pub fn parse_nfo_bytes(bytes: &[u8]) -> Result<Nfo, NfoError> {
    let s = decode(bytes);
    // 去掉 XML 声明：roxmltree 只接受 UTF-8 声明，这里已经转成 UTF-8 了
    let body = match s.find("?>") {
        Some(i) if s.trim_start().starts_with("<?xml") => &s[i + 2..],
        _ => &s[..],
    };
    let trimmed = body.trim();

    // 只含链接的 NFO
    if !trimmed.starts_with('<') {
        let mut nfo = Nfo::default();
        if let Some(m) = IMDB_ID.find(trimmed) {
            nfo.ids.push(("imdb".into(), m.as_str().into()));
            return Ok(nfo);
        }
        return Err(NfoError::Xml("既不是 XML 也不含 IMDb 链接".into()));
    }

    // NFO 末尾常附带一行链接（Kodi 的"混合 NFO"）
    let (xml, trailing) = match trimmed.rfind("</movie>") {
        Some(i) => (&trimmed[..i + 8], &trimmed[i + 8..]),
        None => (trimmed, ""),
    };
    let doc = roxmltree::Document::parse(xml).map_err(|e| NfoError::Xml(e.to_string()))?;
    let root = doc.root_element();
    if !root.has_tag_name("movie") {
        return Err(NfoError::Xml(format!("根节点是 <{}>，不是 <movie>", root.tag_name().name())));
    }

    let mut nfo = Nfo {
        title: child_text(root, "title"),
        original_title: child_text(root, "originaltitle"),
        sort_title: child_text(root, "sorttitle"),
        year: num(child_text(root, "year")),
        premiered: child_text(root, "premiered").or_else(|| child_text(root, "releasedate")),
        runtime: num(child_text(root, "runtime")),
        mpaa: child_text(root, "mpaa").or_else(|| child_text(root, "certification")),
        tagline: child_text(root, "tagline"),
        plot: child_text(root, "plot").or_else(|| child_text(root, "outline")),
        user_rating: num(child_text(root, "userrating")),
        play_count: num(child_text(root, "playcount")),
        last_played: child_text(root, "lastplayed"),
        genres: multi(root, "genre"),
        tags: multi(root, "tag"),
        countries: multi(root, "country"),
        studios: multi(root, "studio"),
        directors: multi(root, "director"),
        writers: multi(root, "credits"),
        ..Default::default()
    };
    if nfo.year.is_none() {
        nfo.year = nfo.premiered.as_deref().and_then(|p| p.get(..4)).and_then(|y| y.parse().ok());
    }

    // 评分：新格式 <ratings><rating name= max=><value/><votes/></rating></ratings>，旧格式 <rating>8.1</rating>
    if let Some(rs) = root.children().find(|c| c.has_tag_name("ratings")) {
        for r in rs.children().filter(|c| c.has_tag_name("rating")) {
            let name = r.attribute("name").unwrap_or("nfo").to_lowercase();
            let max: f64 = r.attribute("max").and_then(|m| m.parse().ok()).unwrap_or(10.0);
            if let Some(v) = num::<f64>(child_text(r, "value")) {
                let v = if max > 0.0 { v * 10.0 / max } else { v };
                nfo.ratings.push((name, (v * 10.0).round() / 10.0, num(child_text(r, "votes"))));
            }
        }
    } else if let Some(v) = num::<f64>(child_text(root, "rating")) {
        nfo.ratings.push(("nfo".into(), v, num(child_text(root, "votes"))));
    }

    for u in root.children().filter(|c| c.has_tag_name("uniqueid")) {
        if let Some(v) = text(u) {
            nfo.ids.push((u.attribute("type").unwrap_or("unknown").to_lowercase(), v));
        }
    }
    if let Some(id) = child_text(root, "imdbid").or_else(|| child_text(root, "id")).filter(|v| v.starts_with("tt")) {
        if !nfo.ids.iter().any(|(p, _)| p == "imdb") {
            nfo.ids.push(("imdb".into(), id));
        }
    }
    if let Some(m) = IMDB_ID.find(trailing) {
        if !nfo.ids.iter().any(|(p, _)| p == "imdb") {
            nfo.ids.push(("imdb".into(), m.as_str().into()));
        }
    }

    for a in root.children().filter(|c| c.has_tag_name("actor")) {
        if let Some(name) = child_text(a, "name") {
            nfo.actors.push(NfoActor { name, role: child_text(a, "role"), thumb: child_text(a, "thumb") });
        }
    }

    // <set><name>…</name></set> 或旧格式 <set>名称</set>
    if let Some(set) = root.children().find(|c| c.has_tag_name("set")) {
        let name = child_text(set, "name").or_else(|| if set.children().any(|c| c.is_element()) { None } else { text(set) });
        if let Some(n) = name {
            nfo.set = Some((n, child_text(set, "overview")));
        }
    }

    if let Some(sd) = root.descendants().find(|c| c.has_tag_name("streamdetails")) {
        if let Some(v) = sd.children().find(|c| c.has_tag_name("video")) {
            nfo.video = Some(NfoVideo {
                codec: child_text(v, "codec").map(|c| c.to_lowercase()),
                width: num(child_text(v, "width")),
                height: num(child_text(v, "height")),
                duration_s: num(child_text(v, "durationinseconds")),
                hdr: child_text(v, "hdrtype").map(|h| match h.to_lowercase().as_str() {
                    "dolbyvision" => "DV".to_string(),
                    "hdr10" => "HDR10".to_string(),
                    "hlg" => "HLG".to_string(),
                    _ => h.to_uppercase(),
                }),
            });
        }
        for a in sd.children().filter(|c| c.has_tag_name("audio")) {
            nfo.audio.push(NfoAudio {
                codec: child_text(a, "codec"),
                language: child_text(a, "language"),
                channels: num(child_text(a, "channels")),
            });
        }
        for s in sd.children().filter(|c| c.has_tag_name("subtitle")) {
            if let Some(l) = child_text(s, "language") {
                nfo.subtitles.push(l);
            }
        }
    }

    Ok(nfo)
}

pub fn parse_nfo(path: &std::path::Path) -> Result<Nfo, NfoError> {
    let bytes = std::fs::read(path).map_err(NfoError::Io)?;
    parse_nfo_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_nfo() {
        let x = r#"<?xml version="1.0" encoding="UTF-8"?>
<movie>
  <title>大都会</title><originaltitle>Metropolis</originaltitle><year>1927</year><runtime>153</runtime>
  <plot>在未来的大都会……</plot>
  <ratings><rating name="imdb" max="10" default="true"><value>8.3</value><votes>190000</votes></rating></ratings>
  <uniqueid type="imdb" default="true">tt0017136</uniqueid>
  <genre>科幻</genre><genre>剧情 / 爱情</genre>
  <director>弗里茨·朗</director><credits>Thea von Harbou</credits>
  <set><name>测试系列</name><overview>说明</overview></set>
  <actor><name>布丽吉特·赫尔姆</name><role>玛丽亚</role><order>0</order></actor>
  <fileinfo><streamdetails><video><codec>hevc</codec><width>3840</width><height>2160</height><hdrtype>hdr10</hdrtype></video>
  <audio><codec>flac</codec><language>eng</language><channels>1</channels></audio><subtitle><language>chi</language></subtitle>
  </streamdetails></fileinfo>
</movie>"#;
        let n = parse_nfo_bytes(x.as_bytes()).unwrap();
        assert_eq!(n.title.as_deref(), Some("大都会"));
        assert_eq!(n.year, Some(1927));
        assert_eq!(n.genres, vec!["科幻", "剧情", "爱情"]);
        assert_eq!(n.ratings[0], ("imdb".into(), 8.3, Some(190000)));
        assert_eq!(n.ids[0], ("imdb".into(), "tt0017136".into()));
        assert_eq!(n.set.as_ref().unwrap().0, "测试系列");
        assert_eq!(n.actors[0].role.as_deref(), Some("玛丽亚"));
        let v = n.video.unwrap();
        assert_eq!((v.height, v.hdr.as_deref()), (Some(2160), Some("HDR10")));
        assert_eq!(n.subtitles, vec!["chi"]);
    }

    #[test]
    fn gbk_and_url_only() {
        let gbk = b"<?xml version=\"1.0\" encoding=\"GBK\"?><movie><title>\xb0\xd4\xcd\xf5\xb1\xf0\xbc\xa7</title><year>1993</year></movie>";
        let n = parse_nfo_bytes(gbk).unwrap();
        assert_eq!(n.title.as_deref(), Some("霸王别姬"));
        let n = parse_nfo_bytes(b"https://www.imdb.com/title/tt0120338/\n").unwrap();
        assert_eq!(n.ids, vec![("imdb".to_string(), "tt0120338".to_string())]);
    }

    #[test]
    fn broken_xml_errors() {
        assert!(parse_nfo_bytes("<movie><title>坏".as_bytes()).is_err());
    }
}
