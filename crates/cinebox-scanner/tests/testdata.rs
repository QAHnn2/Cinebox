//! 用 `pnpm testdata` 生成的测试库验证扫描结果。测试库不存在时跳过。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize};

use cinebox_scanner::{scan_folder, ScanOptions, ScannedMovie};

fn testdata(name: &str) -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata").join(name);
    p.is_dir().then_some(p)
}

fn scan(root: &Path) -> Vec<ScannedMovie> {
    let cancel = AtomicBool::new(false);
    let seen = AtomicUsize::new(0);
    scan_folder(root, &ScanOptions { cancel: &cancel, dirs_seen: &seen, known: &HashSet::new(), root_is_library: true }).movies
}

fn in_folder<'a>(movies: &'a [ScannedMovie], folder: &str) -> Vec<&'a ScannedMovie> {
    movies.iter().filter(|m| m.folder.file_name().is_some_and(|n| n == folder)).collect()
}

#[test]
fn edge_cases() {
    let Some(root) = testdata("edge-cases") else { return };
    let movies = scan(&root);

    let br = in_folder(&movies, "Blade Runner 2049 (2017)");
    assert_eq!(br.len(), 2, "每个视频文件各自成为一部影片");
    assert!(br.iter().all(|m| m.files.len() == 1));
    assert!(br.iter().all(|m| m.parsed.title == "Blade Runner 2049"));

    let av = in_folder(&movies, "Avatar (2009)");
    assert_eq!(av.len(), 2, "CD1 / CD2 不再自动合并");
    let mut parts: Vec<i64> = av.iter().filter_map(|m| m.files[0].parsed.part).collect();
    parts.sort();
    assert_eq!(parts, vec![1, 2]);

    let tr = in_folder(&movies, "Trailers (2019)");
    assert_eq!(tr.len(), 1, "预告片、花絮不能识别成影片");
    assert_eq!(tr[0].extras.len(), 4);

    assert_eq!(in_folder(&movies, "Sample Ignore (2012)").len(), 1);
    assert_eq!(in_folder(&movies, "Sample Ignore (2012)")[0].files.len(), 1);
    assert_eq!(in_folder(&movies, "Two Movies Same Folder").len(), 2);
    assert!(in_folder(&movies, "junk").is_empty());
    assert!(movies.iter().all(|m| !m.folder.to_string_lossy().contains("$RECYCLE.BIN")));
    assert!(movies.iter().all(|m| !m.folder.to_string_lossy().contains("@eaDir")));

    let bd = in_folder(&movies, "BDMV Disc (2010)");
    assert_eq!(bd.len(), 1, "蓝光原盘是一部影片");
    assert!(bd[0].files[0].is_disc);
    assert_eq!(in_folder(&movies, "DVD Disc (2005)").len(), 1);

    let subs = in_folder(&movies, "Subs (2018)");
    assert_eq!(subs[0].files[0].subtitles.len(), 4);
    assert!(subs[0].files[0].subtitles.iter().any(|s| s.forced && s.language.as_deref() == Some("eng")));

    let gbk = in_folder(&movies, "Gbk Nfo (1993)");
    assert_eq!(gbk[0].nfo.as_ref().and_then(|n| n.title.as_deref()), Some("霸王别姬"));
    let broken = in_folder(&movies, "Broken Nfo (2014)");
    assert!(broken[0].nfo.is_none() && broken[0].nfo_error.is_some());
    assert_eq!(broken[0].parsed.title, "Broken Nfo");

    let posters = in_folder(&movies, "Poster Test (2015)");
    let kinds: Vec<&str> = posters[0].images.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, vec!["poster", "backdrop", "backdrop", "backdrop", "logo"]);

    assert_eq!(in_folder(&movies, "Formats").len(), 10);
    assert_eq!(in_folder(&movies, "Deep Movie (2013)").len(), 1);
    assert_eq!(in_folder(&movies, "Long Path Movie (2022)").len(), 1, "超长路径");
}

#[test]
fn showcase() {
    let Some(root) = testdata("showcase") else { return };
    let movies = scan(&root);
    assert!(movies.len() >= 30);
    let metros = in_folder(&movies, "Metropolis (1927)");
    assert_eq!(metros.len(), 2, "两个版本各自成为一部影片");
    let metro = &metros[0];
    assert_eq!(metro.nfo.as_ref().and_then(|n| n.title.as_deref()), Some("大都会"));
    assert!(metro.images.iter().any(|i| i.kind == "poster"));
    assert!(metro.images.iter().any(|i| i.kind == "still"));
    assert!(!metro.actor_photos.is_empty());
    let intol = in_folder(&movies, "Intolerance (1916)");
    assert_eq!(intol.len(), 2, "CD1 / CD2 各自成为一部影片");
    assert!(intol.iter().all(|m| m.files.len() == 1));
}

#[test]
fn bulk_1k() {
    let Some(root) = testdata("bulk-1k") else { return };
    let t = std::time::Instant::now();
    let movies = scan(&root);
    eprintln!("bulk-1k 扫描 {} 部，用时 {:?}", movies.len(), t.elapsed());
    assert_eq!(movies.len(), 1000);
}
