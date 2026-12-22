//! 扫描结果（cinebox-scanner）→ 入库结构（cinebox-db）。合并 NFO 与文件名解析的信息。

use std::path::Path;

use cinebox_db::{ArtworkIn, CreditIn, ExtraIn, FileIn, MovieImport, MovieMeta, NfoUserData, StreamIn};
use cinebox_scanner::{ScannedFile, ScannedMovie};

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// "2026-10-03 21:14:00" → Unix 毫秒（按 UTC 解释；只用于"最近播放"排序，精度足够）
fn parse_datetime(v: &str) -> Option<i64> {
    let v = v.trim();
    let date = v.get(..10)?;
    let mut it = date.split('-');
    let (y, m, d): (i64, i64, i64) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    let (hh, mm, ss) = match v.get(11..19) {
        Some(t) => {
            let mut it = t.split(':');
            (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?)
        }
        None => (0i64, 0i64, 0i64),
    };
    // 公历日期 → 自 1970-01-01 的天数（Howard Hinnant 算法）
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 86400) + hh * 3600 + mm * 60 + ss) * 1000)
}

fn file_in(f: &ScannedFile, folder_id: i64, root: &Path, nfo_video: Option<&cinebox_scanner::nfo::NfoVideo>, nfo: Option<&cinebox_scanner::Nfo>) -> FileIn {
    let p = &f.parsed;
    let ext = f.path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let height = nfo_video.and_then(|v| v.height).or(p.height);
    let width = nfo_video.and_then(|v| v.width).or(height.map(|h| (h * 16 / 9 + 1) / 2 * 2));
    let mut streams = Vec::new();
    if let Some(n) = nfo {
        for a in &n.audio {
            streams.push(StreamIn { kind: "audio".into(), codec: a.codec.clone(), language: a.language.clone(), channels: a.channels, ..Default::default() });
        }
        for l in &n.subtitles {
            streams.push(StreamIn { kind: "subtitle".into(), language: Some(l.clone()), ..Default::default() });
        }
    }
    for sub in &f.subtitles {
        streams.push(StreamIn {
            kind: "subtitle".into(),
            codec: Some(sub.codec.clone()),
            language: sub.language.clone(),
            is_forced: sub.forced,
            external_path: Some(s(&sub.path)),
            ..Default::default()
        });
    }
    FileIn {
        folder_id,
        path: s(&f.path),
        rel_path: f.path.strip_prefix(root).map(s).unwrap_or_else(|_| s(&f.path)),
        size: f.size as i64,
        mtime: f.mtime,
        edition: p.edition.clone(),
        part_number: p.part,
        version_label: p.version_label.clone().or_else(|| p.edition.clone()),
        container: if f.is_disc { Some(if ext.as_deref() == Some("bdmv") { "bluray".into() } else { "dvd".into() }) } else { ext },
        duration_ms: nfo_video.and_then(|v| v.duration_s).map(|d| d * 1000),
        video_codec: nfo_video.and_then(|v| v.codec.clone()).or_else(|| p.codec.clone()),
        width,
        height,
        hdr_format: nfo_video.and_then(|v| v.hdr.clone()).or_else(|| p.hdr.clone()),
        streams,
    }
}

pub fn to_import(m: &ScannedMovie, library_id: i64, folder_id: i64, root: &Path) -> MovieImport {
    let nfo = m.nfo.as_ref();
    let p = &m.parsed;

    let title = nfo.and_then(|n| n.title.clone()).unwrap_or_else(|| p.title.clone());
    let original_title = nfo
        .and_then(|n| n.original_title.clone())
        .or_else(|| p.original_title.clone())
        .filter(|o| *o != title);

    let mut credits = Vec::new();
    let photo = |name: &str| {
        m.actor_photos.get(&name.to_lowercase()).map(|p| s(p))
    };
    if let Some(n) = nfo {
        for d in &n.directors {
            credits.push(CreditIn { name: d.clone(), role: "director".into(), character: None, photo_path: photo(d) });
        }
        for w in &n.writers {
            credits.push(CreditIn { name: w.clone(), role: "writer".into(), character: None, photo_path: photo(w) });
        }
        for a in &n.actors {
            let thumb = a.thumb.as_ref().filter(|t| !t.starts_with("http") && Path::new(t).is_file()).cloned();
            credits.push(CreditIn { name: a.name.clone(), role: "actor".into(), character: a.role.clone(), photo_path: photo(&a.name).or(thumb) });
        }
    }

    // 多个文件时，NFO 里的技术信息只对应其中一个，按分辨率匹配；单文件直接用
    let nfo_video = nfo.and_then(|n| n.video.as_ref());
    let files: Vec<FileIn> = m
        .files
        .iter()
        .map(|f| {
            let v = nfo_video.filter(|v| m.files.len() == 1 || v.height.is_some_and(|h| f.parsed.height.is_none_or(|ph| ph == h)));
            let mut fi = file_in(f, folder_id, root, v, if v.is_some() { nfo } else { None });
            if m.files.len() > 1 && v.is_none() && fi.height.is_none() {
                fi.height = f.parsed.height;
            }
            fi
        })
        .collect();

    let runtime = nfo
        .and_then(|n| n.runtime)
        .or_else(|| nfo_video.and_then(|v| v.duration_s).map(|d| (d + 30) / 60));

    let meta = MovieMeta {
        title,
        original_title,
        sort_title: nfo.and_then(|n| n.sort_title.clone()),
        tagline: nfo.and_then(|n| n.tagline.clone()),
        overview: nfo.and_then(|n| n.plot.clone()),
        year: nfo.and_then(|n| n.year).or(p.year),
        release_date: nfo.and_then(|n| n.premiered.clone()),
        runtime_min: runtime,
        content_rating: nfo.and_then(|n| n.mpaa.clone()),
        ratings: nfo.map(|n| n.ratings.clone()).unwrap_or_default(),
        genres: nfo.map(|n| n.genres.clone()).unwrap_or_default(),
        tags: nfo.map(|n| n.tags.clone()).unwrap_or_default(),
        countries: nfo.map(|n| n.countries.clone()).unwrap_or_default(),
        studios: nfo.map(|n| n.studios.clone()).unwrap_or_default(),
        external_ids: nfo.map(|n| n.ids.clone()).unwrap_or_default(),
        aliases: Vec::new(),
        credits,
        collection: nfo.and_then(|n| n.set.clone()),
        from_nfo: nfo.is_some(),
    };

    MovieImport {
        library_id,
        folder_path: s(&m.folder),
        scan_sig: m.signature.clone(),
        metadata_skipped: m.unchanged,
        meta,
        files,
        artworks: m
            .images
            .iter()
            .map(|i| ArtworkIn { kind: i.kind.to_string(), path: s(&i.path), mtime: i.mtime, size: i.size as i64 })
            .collect(),
        extras: m.extras.iter().map(|e| ExtraIn { kind: e.kind.to_string(), title: Some(e.title.clone()), path: s(&e.path) }).collect(),
        user: NfoUserData {
            play_count: nfo.and_then(|n| n.play_count),
            last_played_at: nfo.and_then(|n| n.last_played.as_deref()).and_then(parse_datetime),
            user_rating: nfo.and_then(|n| n.user_rating),
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn datetime() {
        assert_eq!(super::parse_datetime("1970-01-01 00:00:00"), Some(0));
        assert_eq!(super::parse_datetime("2000-03-01"), Some(951_868_800_000));
    }
}
