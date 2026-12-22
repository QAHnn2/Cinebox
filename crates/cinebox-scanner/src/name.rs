//! 文件名 / 文件夹名解析：标题、原名、年份、分辨率、编码、HDR、版本、分段。
//!
//! 测试用例对照 testdata/edge-cases/EXPECTED.md。

use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedName {
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub height: Option<i64>,
    pub codec: Option<String>,
    pub hdr: Option<String>,
    pub edition: Option<String>,
    pub part: Option<i64>,
    /// "电影名 - 4K" 中的 "4K"，用于区分同一影片的多个版本
    pub version_label: Option<String>,
}

/// 比这更大的四位数不当作年份（避免把 "Blade Runner 2049" 识别为年份）
const MAX_YEAR: i64 = 2027;

static LEADING_BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:\[[^\]]*\]|【[^】]*】)\s*").unwrap());
static VERSION_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+-\s+([^-]{1,24})$").unwrap());
static PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\s._\-\[(])(?:cd|part|disc|disk|pt)[\s._]?(\d{1,2})(?:$|[\s._\-\])])").unwrap()
});
static YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s(\[（._])((?:18|19|20)\d{2})(?:$|[\s)\]）._])").unwrap());
static FOLDER_TITLE_YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+?)\s*[(（]((?:18|19|20)\d{2})[)）]\s*$").unwrap());

/// 发布信息标记：遇到它们，标题就结束了
static TAGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)(?:^|[\s._\-\[(])(
            2160p|1080p|1080i|720p|576p|480p|4k|uhd|8k|
            blu-?ray|bdrip|brrip|bdremux|remux|web-?dl|webrip|hdtv|dvdrip|hdrip|hdtc|
            x264|x265|h\.?264|h\.?265|hevc|avc|av1|xvid|divx|10bit|
            hdr10\+|hdr10|hdr|dv|dovi|dolby[\s._]?vision|sdr|
            dts(?:-?hd)?|ac3|aac|truehd|atmos|ddp?5\.1|flac|
            extended|unrated|uncut|remastered|imax|theatrical|criterion|proper|repack|
            directors?[\s._]?cut|director'?s[\s._]?cut|the[\s._]final[\s._]cut|final[\s._]cut|special[\s._]edition|
            加长版|导演剪辑版|导演剪辑|未删减版|未删减|特别版|典藏版|重制版|国语|中字|双语
        )(?:$|[\s._\-\])])",
    )
    .unwrap()
});

static EDITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)(the[\s._]final[\s._]cut|final[\s._]cut|directors?[\s._]?cut|director'?s[\s._]?cut|extended(?:[\s._]edition)?|
            unrated|uncut|remastered|imax|theatrical|special[\s._]edition|criterion|
            加长版|导演剪辑版|导演剪辑|未删减版|特别版|典藏版|重制版)",
    )
    .unwrap()
});

/// 找出所有两侧是分隔符（或字符串边界）的四位数年份：返回 (起始字节位置, 年份)。
/// 手写扫描而不用正则，是因为相邻的两个数字（"1917 2019"）会共用中间的分隔符。
fn year_candidates(s: &str) -> Vec<(usize, i64)> {
    let is_delim = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || "()[]（）._-".contains(c));
    let bytes: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let run = &bytes[i..i + 4];
        if run.iter().all(|(_, c)| c.is_ascii_digit())
            && is_delim(i.checked_sub(1).map(|j| bytes[j].1))
            && is_delim(bytes.get(i + 4).map(|b| b.1))
        {
            let y: i64 = run.iter().map(|(_, c)| *c).collect::<String>().parse().unwrap_or(0);
            if (1880..=MAX_YEAR).contains(&y) {
                out.push((run[0].0, y));
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF)
}

fn normalize_edition(raw: &str) -> String {
    let k = raw.to_lowercase().replace(['.', '_', '\''], " ");
    let k = k.split_whitespace().collect::<Vec<_>>().join(" ");
    match k.as_str() {
        "the final cut" | "final cut" => "The Final Cut".into(),
        "directors cut" | "director s cut" | "director cut" | "directorscut" | "directorcut" => "Director's Cut".into(),
        "extended" | "extended edition" => "Extended".into(),
        "unrated" => "Unrated".into(),
        "uncut" => "Uncut".into(),
        "remastered" => "Remastered".into(),
        "imax" => "IMAX".into(),
        "theatrical" => "Theatrical".into(),
        "special edition" => "Special Edition".into(),
        "criterion" => "Criterion".into(),
        _ => raw.to_string(),
    }
}

fn tags_info(s: &str, out: &mut ParsedName) {
    let l = s.to_lowercase();
    let has = |t: &str| {
        l.split(|c: char| !c.is_ascii_alphanumeric() && c != '+').any(|w| w == t)
    };
    out.height = if has("2160p") || has("4k") || has("uhd") {
        Some(2160)
    } else if has("1080p") || has("1080i") {
        Some(1080)
    } else if has("720p") {
        Some(720)
    } else if has("576p") || has("480p") {
        Some(480)
    } else {
        None
    };
    out.codec = if has("x265") || has("h265") || has("hevc") || l.contains("h.265") {
        Some("hevc".into())
    } else if has("x264") || has("h264") || has("avc") || l.contains("h.264") {
        Some("h264".into())
    } else if has("av1") {
        Some("av1".into())
    } else if has("xvid") || has("divx") {
        Some("mpeg4".into())
    } else {
        None
    };
    out.hdr = if has("dv") || has("dovi") || l.contains("dolby vision") || l.contains("dolby.vision") {
        Some("DV".into())
    } else if l.contains("hdr10+") {
        Some("HDR10+".into())
    } else if has("hdr") || has("hdr10") {
        Some("HDR10".into())
    } else {
        None
    };
}

/// 去掉首尾分隔符、合并空白；全小写的英文标题转为首字母大写
fn clean_title(s: &str) -> String {
    let t = s.trim_matches(|c: char| c.is_whitespace() || "-_.,([{（【:：".contains(c));
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let letters: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
    if !letters.is_empty() && letters.iter().all(|c| c.is_ascii_lowercase()) {
        return t
            .split(' ')
            .map(|w| {
                let mut cs = w.chars();
                match cs.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + cs.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    t
}

/// 中英文混排的标题拆成"中文标题 + 原名"：「星际穿越 Interstellar」→ ("星际穿越", "Interstellar")
fn split_bilingual(title: &str) -> (String, Option<String>) {
    let words: Vec<&str> = title.split(' ').collect();
    if words.len() < 2 || !title.chars().any(is_cjk) {
        return (title.to_string(), None);
    }
    let last_cjk = words.iter().rposition(|w| w.chars().any(is_cjk));
    match last_cjk {
        Some(i) if i + 1 < words.len() => {
            let rest = words[i + 1..].join(" ");
            if rest.chars().any(|c| c.is_ascii_alphabetic()) {
                (words[..=i].join(" "), Some(clean_title(&rest)))
            } else {
                (title.to_string(), None)
            }
        }
        _ => (title.to_string(), None),
    }
}

/// 解析一个文件名（不含扩展名）或文件夹名
pub fn parse_name(stem: &str) -> ParsedName {
    let mut out = ParsedName::default();
    let mut s = LEADING_BRACKETS.replace(stem, "").to_string();

    // 版本标签 " - 4K"：标签里没有年份时才算
    if let Some(c) = VERSION_SUFFIX.captures(&s) {
        let label = c[1].trim().to_string();
        if !YEAR.is_match(&format!(" {label} ")) && !label.to_lowercase().starts_with("part ") {
            out.version_label = Some(label);
            s.truncate(c.get(0).map_or(s.len(), |m| m.start()));
        }
    }

    // 以点或下划线分词的文件名（The.Matrix.1999）先转成空格
    if s.matches(['.', '_']).count() > s.matches(' ').count() {
        s = s.replace(['.', '_'], " ");
    }

    // 分段 CD1 / part2
    if let Some(c) = PART.captures(&s) {
        out.part = c[1].parse().ok();
        if let Some(m) = c.get(0) {
            s = format!("{} {}", &s[..m.start()], &s[m.end()..]);
        }
    }

    tags_info(&s, &mut out);
    // 版本标签里的画质信息（"电影 - 1080p"、"电影 - 4K HDR"）
    if let Some(label) = out.version_label.clone() {
        let mut v = ParsedName::default();
        tags_info(&label, &mut v);
        out.height = out.height.or(v.height);
        out.codec = out.codec.or(v.codec);
        out.hdr = out.hdr.or(v.hdr);
    }
    if let Some(m) = EDITION.find(&s) {
        out.edition = Some(normalize_edition(m.as_str()));
    }

    // 年份：取最后一个不在开头、且不晚于明年的候选。
    // "1917 2019" → 2019；"Blade Runner 2049 (2017)" → 2017；"Blade Runner 2049" → 无年份
    let year_match = year_candidates(&s).into_iter().filter(|(start, _)| *start > 0).last();
    out.year = year_match.map(|(_, y)| y);

    // 标题在年份或第一个发布标记处结束，取更靠前的（"指环王1 加长版 2001" 在"加长版"处结束）
    let tag_start = TAGS.find(&s).map(|m| m.start()).filter(|t| *t > 0);
    let title_end = [year_match.map(|(start, _)| start), tag_start].into_iter().flatten().min().unwrap_or(s.len());

    let title = clean_title(&s[..title_end]);
    let title = if title.is_empty() { clean_title(&s) } else { title };
    let (t, orig) = split_bilingual(&title);
    out.title = t;
    out.original_title = orig;
    out
}

/// 文件夹名形如 "Title (Year)" 时返回 (标题, 年份)
pub fn parse_folder_title_year(name: &str) -> Option<(String, i64)> {
    let c = FOLDER_TITLE_YEAR.captures(name.trim())?;
    let year: i64 = c[2].parse().ok()?;
    let title = clean_title(&LEADING_BRACKETS.replace(&c[1], ""));
    if title.is_empty() {
        None
    } else {
        Some((title, year))
    }
}

/// 标题 + 年份键：仅用于判断同一目录下的文件是否属于同一部影片
/// （决定通用 poster.jpg / movie.nfo 能否归属），不再用于合并影片条目。
pub fn group_key(p: &ParsedName) -> String {
    let t: String = p.title.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    format!("{t}|{}", p.year.map(|y| y.to_string()).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(stem: &str) -> ParsedName {
        parse_name(stem)
    }

    #[test]
    fn bilingual_with_tags() {
        let p = t("星际穿越.Interstellar.2014.2160p.UHD.BluRay.x265.HDR");
        assert_eq!(p.title, "星际穿越");
        assert_eq!(p.original_title.as_deref(), Some("Interstellar"));
        assert_eq!(p.year, Some(2014));
        assert_eq!(p.height, Some(2160));
        assert_eq!(p.codec.as_deref(), Some("hevc"));
        assert_eq!(p.hdr.as_deref(), Some("HDR10"));
    }

    #[test]
    fn folder_style() {
        let p = t("The Matrix (1999)");
        assert_eq!((p.title.as_str(), p.year), ("The Matrix", Some(1999)));
        assert_eq!(parse_folder_title_year("The Matrix (1999)"), Some(("The Matrix".into(), 1999)));
        assert_eq!(parse_folder_title_year("2012 (2009)"), Some(("2012".into(), 2009)));
    }

    #[test]
    fn release_group_and_brackets() {
        let p = t("Inception.2010.1080p.BluRay.x264-SPARKS");
        assert_eq!((p.title.as_str(), p.year, p.height), ("Inception", Some(2010), Some(1080)));
        let p = t("[Movie] 千与千寻 Spirited.Away.2001.BDRip.1080p");
        assert_eq!(p.title, "千与千寻");
        assert_eq!(p.original_title.as_deref(), Some("Spirited Away"));
        assert_eq!(p.year, Some(2001));
    }

    #[test]
    fn versions_and_parts() {
        let a = t("Blade Runner 2049 (2017) - 4K");
        let b = t("Blade Runner 2049 (2017) - 1080p");
        assert_eq!(a.title, "Blade Runner 2049");
        assert_eq!(a.year, Some(2017));
        assert_eq!(a.version_label.as_deref(), Some("4K"));
        assert_eq!(group_key(&a), group_key(&b));

        let c1 = t("Avatar.2009.CD1");
        let c2 = t("Avatar.2009.CD2");
        assert_eq!((c1.title.as_str(), c1.year, c1.part), ("Avatar", Some(2009), Some(1)));
        assert_eq!(c2.part, Some(2));
        assert_eq!(group_key(&c1), group_key(&c2));
        assert_eq!(t("Kill.Bill.2003.part2").part, Some(2));

        let mi = t("Mission Impossible - Dead Reckoning Part One (2023)");
        assert_eq!(mi.part, None);
        assert_eq!(mi.version_label, None);
        assert_eq!(mi.year, Some(2023));
        assert_eq!(mi.title, "Mission Impossible - Dead Reckoning Part One");
    }

    #[test]
    fn editions() {
        let p = t("指环王1：护戒使者.加长版.2001");
        assert_eq!(p.title, "指环王1：护戒使者");
        assert_eq!(p.edition.as_deref(), Some("加长版"));
        assert_eq!(p.year, Some(2001));
        let p = t("Alien.1979.Directors.Cut.1080p");
        assert_eq!((p.title.as_str(), p.edition.as_deref()), ("Alien", Some("Director's Cut")));
        let p = t("Blade.Runner.1982.The.Final.Cut.2160p");
        assert_eq!((p.title.as_str(), p.year, p.edition.as_deref()), ("Blade Runner", Some(1982), Some("The Final Cut")));
    }

    #[test]
    fn numeric_titles() {
        let p = t("2001太空漫游.2001.A.Space.Odyssey.1968");
        assert_eq!(p.title, "2001太空漫游");
        assert_eq!(p.original_title.as_deref(), Some("2001 A Space Odyssey"));
        assert_eq!(p.year, Some(1968));
        let p = t("1917.2019.2160p");
        assert_eq!((p.title.as_str(), p.year), ("1917", Some(2019)));
        let p = t("2012");
        assert_eq!((p.title.as_str(), p.year), ("2012", None));
        assert_eq!(t("Se7en.1995").title, "Se7en");
    }

    #[test]
    fn misc() {
        assert_eq!(t("大闹天宫").title, "大闹天宫");
        assert_eq!(t("大闹天宫").year, None);
        let p = t("（全角括号）测试影片（2020）");
        assert_eq!(p.year, Some(2020));
        assert_eq!(p.title, "全角括号）测试影片");
        assert_eq!(t("Ocean's Eleven 2001").title, "Ocean's Eleven");
        assert_eq!(t("Ocean's Eleven 2001").year, Some(2001));
        assert_eq!(t("the.shawshank.redemption.1994.720p").title, "The Shawshank Redemption");
        assert_eq!(t("WALL·E.2008").title, "WALL·E");
        assert_eq!(t("The.Silent.Horizon.2008.1080p.BluRay.x264-CBX").title, "The Silent Horizon");
        let p = t("Metropolis (1927) - 2160p");
        assert_eq!((p.title.as_str(), p.year, p.version_label.as_deref()), ("Metropolis", Some(1927), Some("2160p")));
        assert_eq!(p.height, Some(2160));
        assert_eq!(t("Blade Runner 2049 (2017) - 1080p").height, Some(1080));
        assert_eq!(t("Blade Runner 2049 (2017) - 4K").height, Some(2160));
        let p = t("Intolerance (1916).CD1");
        assert_eq!((p.title.as_str(), p.year, p.part), ("Intolerance", Some(1916), Some(1)));
        assert_eq!(t("阿甘正传 - 重复").version_label.as_deref(), Some("重复"));
    }
}
