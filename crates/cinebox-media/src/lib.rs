//! 图片处理。
//!
//! - [`analyze`]：读取尺寸、计算 BlurHash 与主色，扫描后在后台批量执行；
//! - [`ensure_thumb`]：按需生成指定宽度的 WebP 缩略图并缓存，图片协议调用。
//!
//! 缩略图宽度只有固定几档（[`THUMB_WIDTHS`]），请求的宽度向上取整到最近一档，保证缓存命中率。

use std::path::{Path, PathBuf};

use fast_image_resize::{images::Image, ResizeOptions, Resizer};
use image::{DynamicImage, GenericImageView};

pub const THUMB_WIDTHS: &[u32] = &[200, 400, 800, 1280, 1920];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("读取图片失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("图片无法解码：{0}")]
    Decode(#[from] image::ImageError),
    #[error("图片缩放失败：{0}")]
    Resize(String),
    #[error("文件为空")]
    Empty,
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone)]
pub struct Analysis {
    pub width: u32,
    pub height: u32,
    pub blurhash: String,
    /// #RRGGBB
    pub color: String,
}

/// 把随机截取的一帧裁成 2:3 竖版海报（800×1200 JPEG）
pub fn poster_from_frame(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes)?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err(Error::Empty);
    }
    let sw = ((h as f64) * 2.0 / 3.0).min(w as f64).max(1.0).round() as u32;
    let sx = (w.saturating_sub(sw)) / 2;
    let cropped = img.crop_imm(sx, 0, sw, h);
    let out = cropped.resize_exact(800, 1200, image::imageops::FilterType::CatmullRom);
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90);
    enc.encode_image(&out).map_err(Error::Decode)?;
    Ok(buf)
}

/// 检测 DVD 展开封套的书脊占比（书脊宽度 / 整图宽度）。
/// 在图片中线偏左 4%–10% 区域滑动，找相邻像素列 RGB 差异最小处作为封底/书脊分界，
/// 书脊宽度按中线对称估算；结果不合理时返回 None（前端会退回默认比例）。
pub fn detect_dvd_spine(path: &Path) -> Option<f32> {
    let img = open(path).ok()?;
    let (ow, oh) = img.dimensions();
    if ow < 80 || oh == 0 {
        return None;
    }
    let w = 360u32;
    let h = ((w as f64 * oh as f64) / ow as f64).round().max(1.0) as u32;
    let small = img.resize_exact(w, h, image::imageops::FilterType::Triangle).to_rgb8();
    let raw = small.as_raw();
    let cx = (w / 2) as i64;
    let min_x = ((w as f64) * 0.42) as u32;
    let max_x = (((w as f64) * 0.495) as u32).max(min_x + 2).min(w - 2);
    let mut best_x = ((w as f64) * 0.465) as u32;
    let mut min_var = f64::MAX;
    for x in min_x..max_x {
        let mut sum = 0f64;
        for y in 0..h {
            let i = ((y * w + x) * 3) as usize;
            let j = i + 3;
            for c in 0..3 {
                let d = raw[i + c] as f64 - raw[j + c] as f64;
                sum += d * d;
            }
        }
        if sum < min_var {
            min_var = sum;
            best_x = x;
        }
    }
    let ratio = 2.0 * (cx - best_x as i64) as f64 / w as f64;
    if (0.04..=0.11).contains(&ratio) {
        Some(ratio as f32)
    } else {
        None
    }
}

/// 刮削到的封面若是横版（常见为左右拼接的 16:9 或 3:2 封面图），
/// 裁出右半边作为正面封面，返回重新编码的 JPEG；不符合条件或解码失败返回 None。
pub fn crop_landscape_cover(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.is_empty() {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = img.dimensions();
    if w <= h {
        return None;
    }
    let ratio = w as f64 / h as f64;
    // 16:9 ≈ 1.78，常见拼接封面 800×536 ≈ 1.49；只处理明确的横版，避免误裁接近方形的图
    if !(1.25..=2.2).contains(&ratio) {
        return None;
    }
    let left = w / 2;
    let right = w - left;
    let cropped = img.crop_imm(left, 0, right, h);
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
    enc.encode_image(&cropped).ok()?;
    Some(out)
}

/// 读取本地图片生成缩小版 JPEG 预览（用于上传裁剪界面），返回 (JPEG 字节, 原图宽, 原图高)
pub fn preview_jpeg(path: &Path, max_dim: u32) -> Result<(Vec<u8>, u32, u32)> {
    let img = open(path)?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err(Error::Empty);
    }
    let max_dim = max_dim.max(64);
    let out = if w > max_dim || h > max_dim {
        img.resize(max_dim, max_dim, image::imageops::FilterType::CatmullRom)
    } else {
        img
    };
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 88);
    enc.encode_image(&out.to_rgb8()).map_err(Error::Decode)?;
    Ok((buf, w, h))
}

/// 按归一化矩形（x/y/w/h 均为 0–1，相对于原图尺寸）裁剪本地图片，返回 (JPEG 字节, 裁剪后宽, 裁剪后高)
pub fn crop_jpeg(path: &Path, x: f64, y: f64, w: f64, h: f64) -> Result<(Vec<u8>, u32, u32)> {
    if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        return Err(Error::Invalid("裁剪区域无效".into()));
    }
    let img = open(path)?;
    let (iw, ih) = img.dimensions();
    if iw == 0 || ih == 0 {
        return Err(Error::Empty);
    }
    let x0 = ((x.clamp(0.0, 1.0) * iw as f64).floor() as u32).min(iw.saturating_sub(1));
    let y0 = ((y.clamp(0.0, 1.0) * ih as f64).floor() as u32).min(ih.saturating_sub(1));
    let x1 = (((x + w).clamp(0.0, 1.0) * iw as f64).ceil() as u32).clamp(x0 + 1, iw);
    let y1 = (((y + h).clamp(0.0, 1.0) * ih as f64).ceil() as u32).clamp(y0 + 1, ih);
    let cw = (x1 - x0).max(1);
    let ch = (y1 - y0).max(1);
    let cropped = img.crop_imm(x0, y0, cw, ch);
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 94);
    enc.encode_image(&cropped.to_rgb8()).map_err(Error::Decode)?;
    Ok((buf, cw, ch))
}

fn open(path: &Path) -> Result<DynamicImage> {
    let bytes = std::fs::read(path)?;
    if bytes.is_empty() {
        return Err(Error::Empty);
    }
    Ok(image::load_from_memory(&bytes)?)
}

fn resize_rgba(img: &DynamicImage, w: u32, h: u32) -> Result<Vec<u8>> {
    let src = img.to_rgba8();
    let mut dst = Image::new(w, h, fast_image_resize::PixelType::U8x4);
    Resizer::new()
        .resize(&src, &mut dst, &ResizeOptions::new())
        .map_err(|e| Error::Resize(e.to_string()))?;
    Ok(dst.into_vec())
}

/// 主色：在 24×24 缩略图上按"饱和度 × 亮度"加权平均，偏向画面中鲜明的颜色，
/// 再把亮度压到适合做深色背景氛围的范围。
fn dominant_color(rgba: &[u8]) -> String {
    let (mut r, mut g, mut b, mut wsum) = (0f64, 0f64, 0f64, 0f64);
    for px in rgba.chunks_exact(4) {
        let (pr, pg, pb) = (px[0] as f64 / 255.0, px[1] as f64 / 255.0, px[2] as f64 / 255.0);
        let max = pr.max(pg).max(pb);
        let min = pr.min(pg).min(pb);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        // 过暗、过亮的像素权重低
        let w = 0.05 + sat * (1.0 - (max - 0.6).abs());
        r += pr * w;
        g += pg * w;
        b += pb * w;
        wsum += w;
    }
    if wsum == 0.0 {
        return "#2a2f3a".into();
    }
    let (mut r, mut g, mut b) = (r / wsum, g / wsum, b / wsum);
    let max = r.max(g).max(b);
    if max > 0.55 {
        let k = 0.55 / max;
        r *= k;
        g *= k;
        b *= k;
    }
    format!("#{:02x}{:02x}{:02x}", (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

pub fn analyze(path: &Path) -> Result<Analysis> {
    let img = open(path)?;
    let (width, height) = img.dimensions();
    // BlurHash：竖图 3×4，横图 4×3 个分量；在 32 像素宽的小图上计算，耗时可忽略
    let (cx, cy) = if height > width { (3, 4) } else { (4, 3) };
    let sw = 32u32;
    let sh = ((height as f64 / width.max(1) as f64) * sw as f64).round().clamp(1.0, 64.0) as u32;
    let small = resize_rgba(&img, sw, sh)?;
    let blurhash = blurhash::encode(cx, cy, sw, sh, &small).map_err(|e| Error::Resize(e.to_string()))?;
    let tiny = resize_rgba(&img, 24, 24)?;
    Ok(Analysis { width, height, blurhash, color: dominant_color(&tiny) })
}

/// 把请求宽度向上取整到固定档位
pub fn snap_width(w: u32) -> u32 {
    THUMB_WIDTHS.iter().copied().find(|t| *t >= w).unwrap_or(*THUMB_WIDTHS.last().unwrap_or(&1920))
}

pub fn thumb_path(cache_dir: &Path, artwork_id: i64, width: u32) -> PathBuf {
    cache_dir.join(format!("{:02x}", artwork_id & 0xff)).join(format!("{artwork_id}_w{width}.webp"))
}

/// WebP（VP8）单边最大 16383 像素；极端长条图按比例缩进上限，避免编码器 panic
const WEBP_MAX_DIM: u32 = 16383;

fn webp_dims(tw: u32, th: u32) -> (u32, u32) {
    if tw <= WEBP_MAX_DIM && th <= WEBP_MAX_DIM {
        return (tw.max(1), th.max(1));
    }
    let scale = WEBP_MAX_DIM as f64 / tw.max(th).max(1) as f64;
    (
        (tw as f64 * scale).round().clamp(1.0, WEBP_MAX_DIM as f64) as u32,
        (th as f64 * scale).round().clamp(1.0, WEBP_MAX_DIM as f64) as u32,
    )
}

/// 返回缩略图路径；缓存不存在或比原图旧时重新生成。原图比目标宽度还小时不放大。
pub fn ensure_thumb(src: &Path, cache_dir: &Path, artwork_id: i64, width: u32) -> Result<PathBuf> {
    let width = snap_width(width);
    let dest = thumb_path(cache_dir, artwork_id, width);
    let src_mtime = std::fs::metadata(src)?.modified().ok();
    if let Ok(m) = std::fs::metadata(&dest) {
        if m.len() > 0 && src_mtime.is_none_or(|s| m.modified().is_ok_and(|d| d >= s)) {
            return Ok(dest);
        }
    }
    let img = open(src)?;
    let (w, h) = img.dimensions();
    let tw_raw = width.min(w);
    let th_raw = ((h as f64) * (tw_raw as f64) / (w.max(1) as f64)).round().max(1.0) as u32;
    let (tw, th) = webp_dims(tw_raw, th_raw);
    let rgba = if tw == w && th == h { img.to_rgba8().into_raw() } else { resize_rgba(&img, tw, th)? };
    let encoded = webp::Encoder::from_rgba(&rgba, tw, th).encode(80.0);

    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // 先写临时文件再改名，避免并发请求读到半个文件
    let tmp = dest.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, &*encoded)?;
    std::fs::rename(&tmp, &dest).or_else(|_| {
        let _ = std::fs::remove_file(&tmp);
        if dest.exists() {
            Ok(())
        } else {
            Err(std::io::Error::other("写入缩略图失败"))
        }
    })?;
    Ok(dest)
}

/// 分析图片，并顺便生成指定宽度的缩略图（只解码一次）。扫描后的后台任务使用。
pub fn analyze_with_thumbs(path: &Path, cache_dir: &Path, artwork_id: i64, widths: &[u32]) -> Result<Analysis> {
    let img = open(path)?;
    let (width, height) = img.dimensions();
    let (cx, cy) = if height > width { (3, 4) } else { (4, 3) };
    let sw = 32u32;
    let sh = ((height as f64 / width.max(1) as f64) * sw as f64).round().clamp(1.0, 64.0) as u32;
    let small = resize_rgba(&img, sw, sh)?;
    let blurhash = blurhash::encode(cx, cy, sw, sh, &small).map_err(|e| Error::Resize(e.to_string()))?;
    let tiny = resize_rgba(&img, 24, 24)?;
    for w in widths {
        let tw_raw = snap_width(*w).min(width);
        let dest = thumb_path(cache_dir, artwork_id, snap_width(*w));
        let th_raw = ((height as f64) * (tw_raw as f64) / (width.max(1) as f64)).round().max(1.0) as u32;
        let (tw, th) = webp_dims(tw_raw, th_raw);
        let rgba = if tw == width && th == height { img.to_rgba8().into_raw() } else { resize_rgba(&img, tw, th)? };
        let encoded = webp::Encoder::from_rgba(&rgba, tw, th).encode(80.0);
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = dest.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&tmp, &*encoded)?;
        let _ = std::fs::rename(&tmp, &dest);
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(Analysis { width, height, blurhash, color: dominant_color(&tiny) })
}

/// 生成一张纯色 PNG（测试用）
pub fn write_test_png(path: &Path, w: u32, h: u32) {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 3) as u8, (y * 2) as u8, 120]));
    let _ = img.save_with_format(path, image::ImageFormat::Png);
}

/// 删除某张图片的全部缩略图（原图被替换时）
pub fn purge_thumbs(cache_dir: &Path, artwork_id: i64) {
    for w in THUMB_WIDTHS {
        let _ = std::fs::remove_file(thumb_path(cache_dir, artwork_id, *w));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyze_and_thumb() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("poster.png");
        let img = image::RgbImage::from_fn(600, 900, |x, y| image::Rgb([(x % 255) as u8, 40, (y % 255) as u8]));
        img.save(&src).unwrap();

        let a = analyze(&src).unwrap();
        assert_eq!((a.width, a.height), (600, 900));
        assert!(a.blurhash.len() > 10);
        assert!(a.color.starts_with('#') && a.color.len() == 7);

        let t = ensure_thumb(&src, dir.path(), 42, 300).unwrap();
        assert!(t.to_string_lossy().ends_with("42_w400.webp"));
        let thumb = image::open(&t).unwrap();
        assert_eq!(thumb.dimensions(), (400, 600));
        // 第二次直接命中缓存
        assert_eq!(ensure_thumb(&src, dir.path(), 42, 400).unwrap(), t);
    }

    #[test]
    fn empty_file_is_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.jpg");
        std::fs::write(&p, b"").unwrap();
        assert!(matches!(analyze(&p), Err(Error::Empty)));
    }

    #[test]
    fn preview_and_crop() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.png");
        image::RgbImage::from_fn(400, 300, |x, y| image::Rgb([x as u8, y as u8, 120]))
            .save(&src)
            .unwrap();
        let (bytes, w, h) = preview_jpeg(&src, 150).unwrap();
        assert_eq!((w, h), (400, 300));
        let pv = image::load_from_memory(&bytes).unwrap();
        assert!(pv.width() <= 150 && pv.height() <= 150);

        let (cbytes, cw, ch) = crop_jpeg(&src, 0.5, 0.25, 0.5, 0.5).unwrap();
        assert_eq!((cw, ch), (200, 150));
        let c = image::load_from_memory(&cbytes).unwrap();
        assert_eq!(c.dimensions(), (200, 150));
        assert!(crop_jpeg(&src, 0.0, 0.0, 0.0, 1.0).is_err());
    }

    #[test]
    fn snapping() {
        assert_eq!(snap_width(1), 200);
        assert_eq!(snap_width(400), 400);
        assert_eq!(snap_width(401), 800);
        assert_eq!(snap_width(5000), 1920);
    }

    #[test]
    fn crops_near_16_9_cover() {
        let img = DynamicImage::new_rgb8(160, 90);
        let mut bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let cropped = crop_landscape_cover(&bytes).expect("16:9 应裁剪");
        let out = image::load_from_memory(&cropped).unwrap();
        assert_eq!(out.dimensions(), (80, 90));
        // 3:2 横版拼接封面（如 800×536）同样裁右半边
        let composite = DynamicImage::new_rgb8(800, 536);
        let mut cbytes = Vec::new();
        composite.write_to(&mut std::io::Cursor::new(&mut cbytes), image::ImageFormat::Png).unwrap();
        let cout = crop_landscape_cover(&cbytes).expect("3:2 横版应裁剪");
        let decoded = image::load_from_memory(&cout).unwrap();
        assert_eq!(decoded.dimensions(), (400, 536));
        // 竖版海报不裁剪
        let portrait = DynamicImage::new_rgb8(400, 600);
        let mut pbytes = Vec::new();
        portrait.write_to(&mut std::io::Cursor::new(&mut pbytes), image::ImageFormat::Png).unwrap();
        assert!(crop_landscape_cover(&pbytes).is_none());
    }
}
