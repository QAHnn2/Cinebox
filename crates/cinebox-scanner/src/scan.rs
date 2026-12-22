//! 目录遍历与影片归组。
//!
//! 两个阶段：
//! 1. 顺序遍历目录树，每个目录读一次，得到"目录清单"（特殊子目录如 extrafanart、.actors 的内容附在父目录上）；
//! 2. 用 rayon 并行处理各目录清单：识别视频、归组成影片、关联 NFO / 图片 / 字幕 / 花絮，读取 NFO。
//!
//! 只读文件系统，不写任何东西。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::name::{group_key, parse_folder_title_year, parse_name, ParsedName};
use crate::nfo::{parse_nfo, Nfo};

pub const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "avi", "mov", "wmv", "flv", "webm", "m4v", "ts", "m2ts", "mts", "mpg", "mpeg", "vob", "rmvb", "rm", "3gp",
    "ogv", "iso", "divx", "f4v",
];
const SUB_EXTS: &[&str] = &["srt", "ass", "ssa", "sub", "idx", "vtt", "sup"];
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp"];

/// 跳过的目录（小写）
const SKIP_DIRS: &[&str] =
    &["$recycle.bin", "system volume information", "@eadir", "#recycle", "#snapshot", "lost+found", "recycler", ".trash"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Special {
    ExtraFanart,
    ExtraThumbs,
    Actors,
    Extra(&'static str),
    /// 字幕目录（Subs/）
    Subs,
}

fn special_dir(name: &str) -> Option<Special> {
    Some(match name.to_lowercase().as_str() {
        "extrafanart" => Special::ExtraFanart,
        "extrathumbs" => Special::ExtraThumbs,
        ".actors" => Special::Actors,
        "trailers" | "trailer" => Special::Extra("trailer"),
        "extras" | "featurettes" | "featurette" | "shorts" | "other" => Special::Extra("featurette"),
        "behind the scenes" | "behindthescenes" => Special::Extra("behind_the_scenes"),
        "deleted scenes" | "deletedscenes" => Special::Extra("deleted_scene"),
        "interviews" | "interview" => Special::Extra("interview"),
        "scenes" | "samples" | "sample" => Special::Extra("other"),
        "subs" | "subtitles" => Special::Subs,
        _ => return None,
    })
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: i64,
}

impl FileEntry {
    fn ext(&self) -> String {
        Path::new(&self.name).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
    }
    fn stem(&self) -> &str {
        Path::new(&self.name).file_stem().and_then(|e| e.to_str()).unwrap_or(&self.name)
    }
}

#[derive(Debug, Default)]
struct DirListing {
    path: PathBuf,
    is_root: bool,
    files: Vec<FileEntry>,
    special: Vec<(Special, FileEntry)>,
    /// 蓝光 / DVD 原盘：(入口文件, 目录内总大小)
    disc: Option<FileEntry>,
}

#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: i64,
    pub parsed: ParsedName,
    pub subtitles: Vec<ScannedSubtitle>,
    pub is_disc: bool,
}

#[derive(Debug, Clone)]
pub struct ScannedSubtitle {
    pub path: PathBuf,
    pub language: Option<String>,
    pub forced: bool,
    pub codec: String,
}

#[derive(Debug, Clone)]
pub struct ScannedImage {
    /// artwork.type：poster / backdrop / still / logo / clearart / banner / disc / thumb
    pub kind: &'static str,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Debug, Clone)]
pub struct ScannedExtra {
    pub kind: &'static str,
    pub title: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ScannedMovie {
    pub folder: PathBuf,
    /// 从文件夹名或文件名解析出的信息（NFO 缺失时的回退）
    pub parsed: ParsedName,
    pub files: Vec<ScannedFile>,
    pub nfo: Option<Nfo>,
    pub nfo_path: Option<PathBuf>,
    pub nfo_error: Option<String>,
    pub images: Vec<ScannedImage>,
    /// 小写姓名 → 头像路径（.actors 目录）
    pub actor_photos: HashMap<String, PathBuf>,
    pub extras: Vec<ScannedExtra>,
    /// 影片相关文件（视频、NFO、图片、字幕）的名称、大小、修改时间的摘要；不变则可跳过元数据导入
    pub signature: String,
    /// 签名与上次扫描相同：没有解析 NFO，nfo 为空，只需刷新文件状态
    pub unchanged: bool,
}

#[derive(Debug, Default)]
pub struct ScanOutput {
    pub movies: Vec<ScannedMovie>,
    pub warnings: Vec<String>,
    pub dirs: usize,
}

pub struct ScanOptions<'a> {
    pub cancel: &'a AtomicBool,
    /// 已遍历目录数，供进度显示
    pub dirs_seen: &'a AtomicUsize,
    /// 上次扫描记录的影片签名；命中的影片跳过 NFO 解析
    pub known: &'a HashSet<String>,
    /// 扫描起点就是媒体库根目录。扫描子文件夹时为 false：子文件夹本身可能就是一部影片的专属目录
    pub root_is_library: bool,
}

fn mtime_ms(md: &std::fs::Metadata) -> i64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn list_files(dir: &Path) -> Vec<FileEntry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            md.is_file().then(|| FileEntry {
                name: e.file_name().to_string_lossy().into_owned(),
                path: e.path(),
                size: md.len(),
                mtime: mtime_ms(&md),
            })
        })
        .collect()
}

/// 递归遍历。子目录用 rayon 并行读取，结果按路径顺序拼接，保证输出稳定。
fn walk(dir: &Path, is_root: bool, opts: &ScanOptions) -> (Vec<DirListing>, Vec<String>) {
    if opts.cancel.load(Ordering::Relaxed) {
        return (Vec::new(), Vec::new());
    }
    opts.dirs_seen.fetch_add(1, Ordering::Relaxed);
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => return (Vec::new(), vec![format!("无法读取目录 {}：{e}", dir.display())]),
    };
    let mut listing = DirListing { path: dir.to_path_buf(), is_root, ..Default::default() };
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if md.is_dir() {
            let lower = name.to_lowercase();
            if SKIP_DIRS.contains(&lower.as_str()) {
                continue;
            }
            if let Some(sp) = special_dir(&name) {
                for f in list_files(&e.path()) {
                    listing.special.push((sp, f));
                }
                continue;
            }
            if lower == "bdmv" {
                let idx = e.path().join("index.bdmv");
                if let Ok(m) = std::fs::metadata(&idx) {
                    listing.disc = Some(FileEntry { name: "index.bdmv".into(), path: idx, size: m.len(), mtime: mtime_ms(&m) });
                }
                continue;
            }
            if lower == "video_ts" {
                let ifo = e.path().join("VIDEO_TS.IFO");
                if let Ok(m) = std::fs::metadata(&ifo) {
                    listing.disc = Some(FileEntry { name: "VIDEO_TS.IFO".into(), path: ifo, size: m.len(), mtime: mtime_ms(&m) });
                }
                continue;
            }
            if name.starts_with('.') {
                continue;
            }
            subdirs.push(e.path());
        } else if md.is_file() {
            listing.files.push(FileEntry { name, path: e.path(), size: md.len(), mtime: mtime_ms(&md) });
        }
    }
    subdirs.sort();
    let children: Vec<(Vec<DirListing>, Vec<String>)> = subdirs.par_iter().map(|s| walk(s, false, opts)).collect();
    let mut out = vec![listing];
    let mut warnings = Vec::new();
    for (l, w) in children {
        out.extend(l);
        warnings.extend(w);
    }
    (out, warnings)
}

fn is_sample(stem: &str) -> bool {
    let l = stem.to_lowercase();
    l == "sample" || l.ends_with("-sample") || l.ends_with(".sample") || l.ends_with(" sample") || l.starts_with("sample-")
}

/// `<stem>-trailer` → 预告片；返回 (正片 stem, 类型)
fn extra_suffix(stem: &str) -> Option<(&str, &'static str)> {
    let l = stem.to_lowercase();
    for (suf, kind) in [("-trailer", "trailer"), ("-teaser", "teaser"), ("-featurette", "featurette"), ("-behindthescenes", "behind_the_scenes"), ("-deleted", "deleted_scene"), ("-interview", "interview")] {
        if l.ends_with(suf) {
            return Some((&stem[..stem.len() - suf.len()], kind));
        }
    }
    None
}

fn subtitle_language(tokens: &[&str]) -> (Option<String>, bool) {
    let mut lang = None;
    let mut forced = false;
    for t in tokens {
        let l = t.to_lowercase();
        match l.as_str() {
            "forced" | "foreign" => forced = true,
            "zh" | "chs" | "cht" | "chi" | "zho" | "sc" | "tc" | "gb" | "big5" | "zh-cn" | "zh-tw" | "zh-hans" | "zh-hant"
            | "简体" | "繁体" | "中文" | "简体中文" | "繁体中文" | "简中" | "繁中" | "中英" | "简英" => {
                lang = Some("chi".into())
            }
            "en" | "eng" | "english" | "英文" => lang = Some("eng".into()),
            "ja" | "jp" | "jpn" | "日文" => lang = Some("jpn".into()),
            "ko" | "kor" | "韩文" => lang = Some("kor".into()),
            "fr" | "fre" | "fra" => lang = Some("fre".into()),
            "de" | "ger" | "deu" => lang = Some("ger".into()),
            "es" | "spa" => lang = Some("spa".into()),
            _ => {}
        }
    }
    (lang, forced)
}

fn image_kind(stem_lower: &str) -> Option<&'static str> {
    Some(match stem_lower {
        "poster" | "folder" | "cover" | "movie" => "poster",
        "fanart" | "backdrop" | "background" | "art" => "backdrop",
        "clearlogo" | "logo" => "logo",
        "clearart" => "clearart",
        "banner" => "banner",
        "disc" | "discart" | "cdart" => "disc",
        "landscape" | "thumb" => "thumb",
        "keyart" => "keyart",
        _ => return None,
    })
}

const IMAGE_ORDER: &[&str] = &["poster", "keyart", "backdrop", "thumb", "logo", "clearart", "banner", "disc", "still"];

fn process_dir(d: &DirListing, known: &HashSet<String>) -> (Vec<ScannedMovie>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut videos: Vec<&FileEntry> = Vec::new();
    let mut subs: Vec<&FileEntry> = Vec::new();
    let mut images: Vec<&FileEntry> = Vec::new();
    let mut nfos: Vec<&FileEntry> = Vec::new();
    let mut stem_extras: Vec<(&str, &'static str, &FileEntry)> = Vec::new();

    for f in &d.files {
        let ext = f.ext();
        if VIDEO_EXTS.contains(&ext.as_str()) {
            let stem = f.stem();
            if is_sample(stem) {
                continue;
            }
            if let Some((base, kind)) = extra_suffix(stem) {
                stem_extras.push((base, kind, f));
                continue;
            }
            videos.push(f);
        } else if SUB_EXTS.contains(&ext.as_str()) {
            subs.push(f);
        } else if IMAGE_EXTS.contains(&ext.as_str()) {
            images.push(f);
        } else if ext == "nfo" {
            nfos.push(f);
        }
    }
    for (sp, f) in &d.special {
        if *sp == Special::Subs && SUB_EXTS.contains(&f.ext().as_str()) {
            subs.push(f);
        }
    }

    // 原盘目录：整个目录是一部影片
    let disc_movie = d.disc.as_ref().filter(|_| videos.is_empty());
    if videos.is_empty() && disc_movie.is_none() {
        return (Vec::new(), warnings);
    }

    let folder_name = d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let folder_ty = parse_folder_title_year(&folder_name);

    // 每个视频文件原样作为一部独立影片，不按标题/年份/版本自动合并（重复/多版本交给去重工具处理）。
    let parsed_videos: Vec<(&FileEntry, ParsedName)> = {
        let mut vv = videos.clone();
        vv.sort_by_key(|f| natural_key(&f.path));
        vv.into_iter().map(|f| (f, parse_name(f.stem()))).collect()
    };
    // 目录级通用文件（poster.jpg / movie.nfo / .actors 等）只在“目录里是同一部影片”时归属使用；
    // 这里仅用于判断通用文件能否归属，不会合并影片条目。
    let distinct_keys: HashSet<String> = parsed_videos.iter().map(|(_, p)| group_key(p)).collect();
    let dedicated = !d.is_root && (disc_movie.is_some() || distinct_keys.len() <= 1);
    let single_video = disc_movie.is_none() && parsed_videos.len() == 1;

    let mut units: Vec<Vec<(&FileEntry, ParsedName, bool)>> = Vec::new();
    if let Some(disc) = disc_movie {
        // 目录名解析：原盘目录没有单独文件名，使用文件夹名
        units.push(vec![(disc, parse_name(&folder_name), true)]);
    }
    for (f, p) in parsed_videos {
        units.push(vec![(f, p, false)]);
    }

    let mut movies = Vec::new();
    for members in units {
        let stems: Vec<String> = members.iter().map(|(f, _, _)| f.stem().to_lowercase()).collect();
        let matches_stem = |name_stem: &str| stems.iter().any(|s| name_stem.starts_with(s.as_str()));

        // 回退信息：专属目录优先用 "标题 (年份)" 形式的文件夹名
        let mut parsed = members[0].1.clone();
        if dedicated {
            if let Some((t, y)) = &folder_ty {
                let from_folder = parse_name(t);
                parsed.title = from_folder.title;
                parsed.original_title = from_folder.original_title.or(parsed.original_title);
                parsed.year = Some(*y);
            } else if members[0].2 {
                parsed = parse_name(&folder_name);
            }
        }

        // NFO
        let nfo_file = nfos
            .iter()
            .find(|n| matches_stem(&n.stem().to_lowercase()))
            .or_else(|| if dedicated { nfos.iter().find(|n| n.stem().eq_ignore_ascii_case("movie")) } else { None })
            .or_else(|| if dedicated && nfos.len() == 1 { nfos.first() } else { None });

        // 图片
        let mut imgs: Vec<ScannedImage> = Vec::new();
        for img in &images {
            let stem = img.stem().to_lowercase();
            let kind = if let Some(k) = image_kind(&stem).filter(|_| dedicated) {
                Some(k)
            } else {
                // <文件名>-poster.jpg / <文件名>.jpg
                stems.iter().find_map(|s| {
                    let rest = stem.strip_prefix(s.as_str())?;
                    let rest = rest.trim_start_matches(['-', '.', '_']);
                    if rest.is_empty() {
                        Some("poster")
                    } else {
                        image_kind(rest)
                    }
                })
            };
            if let Some(k) = kind {
                imgs.push(ScannedImage { kind: k, path: img.path.clone(), size: img.size, mtime: img.mtime });
            }
        }
        let mut actor_photos = HashMap::new();
        let mut extras = Vec::new();
        if dedicated {
            for (sp, f) in &d.special {
                let ext = f.ext();
                match sp {
                    Special::ExtraFanart if IMAGE_EXTS.contains(&ext.as_str()) => {
                        imgs.push(ScannedImage { kind: "backdrop", path: f.path.clone(), size: f.size, mtime: f.mtime })
                    }
                    Special::ExtraThumbs if IMAGE_EXTS.contains(&ext.as_str()) => {
                        imgs.push(ScannedImage { kind: "still", path: f.path.clone(), size: f.size, mtime: f.mtime })
                    }
                    Special::Actors if IMAGE_EXTS.contains(&ext.as_str()) => {
                        actor_photos.insert(f.stem().replace('_', " ").to_lowercase(), f.path.clone());
                    }
                    Special::Extra(kind) if VIDEO_EXTS.contains(&ext.as_str()) => {
                        extras.push(ScannedExtra { kind, title: f.stem().to_string(), path: f.path.clone() })
                    }
                    _ => {}
                }
            }
        }
        for (base, kind, f) in &stem_extras {
            if stems.iter().any(|s| s == &base.to_lowercase()) || dedicated {
                extras.push(ScannedExtra { kind, title: f.stem().to_string(), path: f.path.clone() });
            }
        }
        // 稳定顺序：按类型，再按文件名（poster.jpg 排在 <stem>-poster.jpg 之前无所谓，取第一个有效的）
        imgs.sort_by(|a, b| {
            let ia = IMAGE_ORDER.iter().position(|k| *k == a.kind).unwrap_or(99);
            let ib = IMAGE_ORDER.iter().position(|k| *k == b.kind).unwrap_or(99);
            let main_a = a.path.parent() == Some(d.path.as_path());
            let main_b = b.path.parent() == Some(d.path.as_path());
            (ia, !main_a, natural_key(&a.path)).cmp(&(ib, !main_b, natural_key(&b.path)))
        });

        // 文件与字幕
        let mut files = Vec::new();
        for (f, p, is_disc) in &members {
            let stem_l = f.stem().to_lowercase();
            let mut subtitles = Vec::new();
            for s in &subs {
                let sstem = s.stem().to_lowercase();
                let attach = if let Some(rest) = sstem.strip_prefix(&stem_l) {
                    rest.is_empty() || rest.starts_with('.') || rest.starts_with('-') || rest.starts_with('_')
                } else {
                    // 专属目录里只有一个视频时，名称不匹配的字幕也归它
                    dedicated && single_video
                };
                if attach {
                    let tokens: Vec<&str> = s.name.split('.').skip(1).collect();
                    let (language, forced) = subtitle_language(&tokens);
                    subtitles.push(ScannedSubtitle { path: s.path.clone(), language, forced, codec: s.ext() });
                }
            }
            files.push(ScannedFile { path: f.path.clone(), size: f.size, mtime: f.mtime, parsed: p.clone(), subtitles, is_disc: *is_disc });
        }

        // 目录签名：只看文件名、大小、修改时间。与数据库中的一致时跳过 NFO 解析与元数据导入
        let mut h = Fnv::new();
        let mut sig_items: Vec<(String, u64, i64)> = Vec::new();
        for f in &files {
            sig_items.push((f.path.to_string_lossy().into_owned(), f.size, f.mtime));
            for s in &f.subtitles {
                sig_items.push((s.path.to_string_lossy().into_owned(), 0, 0));
            }
        }
        for i in &imgs {
            sig_items.push((i.path.to_string_lossy().into_owned(), i.size, i.mtime));
        }
        if let Some(n) = nfo_file {
            sig_items.push((n.path.to_string_lossy().into_owned(), n.size, n.mtime));
        }
        for p in actor_photos.values() {
            sig_items.push((p.to_string_lossy().into_owned(), 0, 0));
        }
        for e in &extras {
            sig_items.push((e.path.to_string_lossy().into_owned(), 0, 0));
        }
        sig_items.sort();
        h.write_u32(SCANNER_VERSION);
        for (p, size, mtime) in &sig_items {
            h.write(p.as_bytes());
            h.write_u64(*size);
            h.write_u64(*mtime as u64);
        }
        let signature = format!("{:016x}", h.0);
        let unchanged = known.contains(&signature);

        let (nfo, nfo_error) = match nfo_file.filter(|_| !unchanged) {
            Some(f) => match parse_nfo(&f.path) {
                Ok(n) => (Some(n), None),
                Err(e) => {
                    warnings.push(format!("{}：{e}", f.path.display()));
                    (None, Some(e.to_string()))
                }
            },
            None => (None, None),
        };

        movies.push(ScannedMovie {
            unchanged,
            folder: d.path.clone(),
            parsed,
            files,
            nfo,
            nfo_path: nfo_file.map(|f| f.path.clone()),
            nfo_error,
            images: imgs,
            actor_photos,
            extras,
            signature,
        });
    }
    (movies, warnings)
}

/// 扫描规则变化时加一，使所有影片重新导入
const SCANNER_VERSION: u32 = 2;

/// FNV-1a：跨版本、跨平台稳定的签名哈希（std 的 DefaultHasher 不保证稳定）
struct Fnv(u64);
impl Fnv {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    fn write(&mut self, b: &[u8]) {
        for x in b {
            self.0 ^= *x as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
        // 分隔符，避免 "ab"+"c" 与 "a"+"bc" 相同
        self.0 ^= 0xff;
        self.0 = self.0.wrapping_mul(0x100000001b3);
    }
    fn write_u64(&mut self, v: u64) {
        self.write(&v.to_le_bytes());
    }
    fn write_u32(&mut self, v: u32) {
        self.write(&v.to_le_bytes());
    }
}

/// 文件名里的数字按数值排序：fanart2 < fanart10
fn natural_key(p: &Path) -> Vec<(String, u64)> {
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut out = Vec::new();
    let mut text = String::new();
    let mut digits = String::new();
    for c in name.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                out.push((std::mem::take(&mut text), digits.parse().unwrap_or(0)));
                digits.clear();
            }
            text.push(c);
        }
    }
    out.push((text, digits.parse().unwrap_or(0)));
    out
}

/// 扫描一个媒体库文件夹
pub fn scan_folder(root: &Path, opts: &ScanOptions) -> ScanOutput {
    let (listings, mut warnings) = walk(root, opts.root_is_library, opts);
    let dirs = listings.len();
    if opts.cancel.load(Ordering::Relaxed) {
        return ScanOutput { movies: Vec::new(), warnings, dirs };
    }
    let results: Vec<(Vec<ScannedMovie>, Vec<String>)> = listings.par_iter().map(|d| process_dir(d, opts.known)).collect();
    let mut movies = Vec::new();
    for (m, w) in results {
        movies.extend(m);
        warnings.extend(w);
    }
    ScanOutput { movies, warnings, dirs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_video_file_becomes_its_own_movie() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("阿甘正传.mkv"), b"a").unwrap();
        std::fs::write(dir.path().join("阿甘正传 - 重复.mkv"), b"b").unwrap();
        std::fs::write(dir.path().join("阿甘正传 - 副本.mkv"), b"c").unwrap();
        std::fs::write(dir.path().join("阿甘正传 - 4K.mkv"), b"d").unwrap();
        let cancel = AtomicBool::new(false);
        let dirs = AtomicUsize::new(0);
        let known = HashSet::new();
        let out = scan_folder(
            dir.path(),
            &ScanOptions { cancel: &cancel, dirs_seen: &dirs, known: &known, root_is_library: true },
        );
        // 4 个视频文件 = 4 部独立影片，不自动合并版本或副本
        assert_eq!(out.movies.len(), 4);
        assert!(out.movies.iter().all(|m| m.files.len() == 1));
    }
}
