//! 一次性维护脚本：把指定媒体库里横版 DVD 展开拼接海报裁成右半边正面封面。
//!
//! 用法：
//!   cargo run -p cinebox-core --example crop_library_posters -- \
//!     <data_dir> <db_path> [--libraries 2,3] [--limit N] [--apply]
//!
//! 不带 `--apply` 时只统计会命中多少张，不写文件和数据库。
//! 裁剪逻辑直接复用 `cinebox_media::crop_landscape_cover`（与刮削器一致）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use rayon::prelude::*;

#[derive(Clone, Debug)]
struct Candidate {
    artwork_id: i64,
    item_id: i64,
    library_id: i64,
    path: String,
    width: u32,
    height: u32,
}

struct CropDone {
    artwork_id: i64,
    new_rel: String,
    hash: String,
    size: i64,
    width: u32,
    height: u32,
    blurhash: String,
    color: String,
}

struct CropErr {
    artwork_id: i64,
    path: String,
    error: String,
}

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

fn atomic_write(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if dest.exists() {
        return Ok(());
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dest.with_extension(format!("tmp{}-{}", std::process::id(), seq));
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, dest) {
        Ok(()) => Ok(()),
        Err(_) if dest.exists() => {
            let _ = std::fs::remove_file(&tmp);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法: crop_library_posters <data_dir> <db_path> [--libraries 2,3] [--limit N] [--apply]");
        std::process::exit(2);
    }
    let data_dir = PathBuf::from(&args[1]);
    let db_path = PathBuf::from(&args[2]);
    let thumbs_dir = data_dir.join("cache").join("thumbs");
    let apply = args.iter().any(|a| a == "--apply");
    let limit: Option<usize> = args
        .iter()
        .position(|a| a == "--limit")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok());
    let libs: Vec<i64> = args
        .iter()
        .position(|a| a == "--libraries")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.split(',').filter_map(|x| x.trim().parse::<i64>().ok()).collect())
        .unwrap_or_else(|| vec![2, 3]);
    if libs.is_empty() {
        eprintln!("没有有效的媒体库 ID");
        std::process::exit(2);
    }

    let db = cinebox_db::Db::open(&db_path).expect("打开数据库失败");
    let mut candidates: Vec<Candidate> = {
        let conn = db.reader();
        let mut out = Vec::new();
        let sql = "SELECT a.id, a.item_id, i.library_id, a.path, a.width, a.height
                   FROM artwork a JOIN item i ON i.id = a.item_id
                   WHERE i.library_id = ?1
                     AND a.type = 'poster'
                     AND a.storage = 'managed'
                     AND a.path IS NOT NULL
                     AND a.width IS NOT NULL AND a.height IS NOT NULL
                     AND a.width > a.height
                   ORDER BY a.id";
        let mut stmt = conn.prepare(sql).expect("准备查询失败");
        for lib in &libs {
            let rows = stmt
                .query_map([*lib], |r| {
                    Ok(Candidate {
                        artwork_id: r.get(0)?,
                        item_id: r.get(1)?,
                        library_id: r.get(2)?,
                        path: r.get(3)?,
                        width: r.get::<_, i64>(4)? as u32,
                        height: r.get::<_, i64>(5)? as u32,
                    })
                })
                .expect("查询失败");
            out.extend(rows.filter_map(|r| r.ok()));
        }
        out
    };

    // 只保留现有裁剪函数会命中的（1.25–2.2 横版）
    candidates.retain(|c| {
        let ratio = c.width as f64 / c.height.max(1) as f64;
        (1.25..=2.2).contains(&ratio)
    });
    if let Some(n) = limit {
        candidates.truncate(n);
    }
    println!("命中待裁剪封面：{} 张（媒体库 {:?}）", candidates.len(), libs);
    for c in candidates.iter().take(5) {
        println!("  示例 artwork={} item={} lib={} {}×{} {}", c.artwork_id, c.item_id, c.library_id, c.width, c.height, c.path);
    }
    if !apply {
        println!("当前为预览模式，未写入。加 --apply 执行。");
        return;
    }
    if candidates.is_empty() {
        return;
    }

    let done_count = Mutex::new(0usize);
    let results: Vec<Result<CropDone, CropErr>> = candidates
        .par_iter()
        .map(|c| -> Result<CropDone, CropErr> {
            let src = data_dir.join(&c.path);
            let bytes = std::fs::read(&src).map_err(|e| CropErr { artwork_id: c.artwork_id, path: c.path.clone(), error: format!("读取原图失败: {e}") })?;
            let cropped = cinebox_media::crop_landscape_cover(&bytes)
                .ok_or_else(|| CropErr { artwork_id: c.artwork_id, path: c.path.clone(), error: "不符合横版封面比例或解码失败".into() })?;
            let hash = blake3::hash(&cropped).to_hex().to_string();
            let rel = format!("artwork/{}/{}.jpg", &hash[..2], hash);
            let dest = data_dir.join(&rel);
            atomic_write(&dest, &cropped).map_err(|e| CropErr { artwork_id: c.artwork_id, path: c.path.clone(), error: format!("写入裁剪封面失败: {e}") })?;
            let analysis = cinebox_media::analyze_with_thumbs(&dest, &thumbs_dir, c.artwork_id, &[400])
                .map_err(|e| CropErr { artwork_id: c.artwork_id, path: c.path.clone(), error: format!("分析/生成缩略图失败: {e}") })?;
            let n = {
                let mut guard = done_count.lock().unwrap();
                *guard += 1;
                *guard
            };
            if n % 250 == 0 || n == candidates.len() {
                println!("已裁剪 {n}/{}", candidates.len());
            }
            Ok(CropDone {
                artwork_id: c.artwork_id,
                new_rel: rel,
                hash,
                size: cropped.len() as i64,
                width: analysis.width as u32,
                height: analysis.height as u32,
                blurhash: analysis.blurhash,
                color: analysis.color,
            })
        })
        .collect();

    let mut ok: Vec<CropDone> = Vec::new();
    let mut errs: Vec<CropErr> = Vec::new();
    for r in results {
        match r {
            Ok(v) => ok.push(v),
            Err(e) => errs.push(e),
        }
    }
    println!("裁剪完成：成功 {}，失败 {}", ok.len(), errs.len());
    if !errs.is_empty() {
        for e in errs.iter().take(10) {
            println!("  失败 artwork={} {}: {}", e.artwork_id, e.path, e.error);
        }
    }

    let mut conn = db.writer();
    let tx = conn.transaction().expect("开启事务失败");
    {
        let mut stmt = tx
            .prepare_cached(
                "UPDATE artwork SET path = ?2, content_hash = ?3, file_size = ?4,
                                    width = ?5, height = ?6, blurhash = ?7, dominant_color = ?8,
                                    thumbs_ready = 1, analyze_error = NULL, mime = 'image/jpeg', source_mtime = NULL
                 WHERE id = ?1",
            )
            .expect("准备更新失败");
        for v in &ok {
            stmt.execute((
                v.artwork_id,
                &v.new_rel,
                &v.hash,
                v.size,
                v.width as i64,
                v.height as i64,
                &v.blurhash,
                &v.color,
            ))
            .expect("更新 artwork 失败");
        }
    }
    tx.commit().expect("提交失败");
    println!("数据库已更新 {} 条主海报记录。", ok.len());
}