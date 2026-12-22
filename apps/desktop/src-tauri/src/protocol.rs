//! `cbx://` 自定义协议：把图片直接流给 WebView，绕过 IPC 的 JSON 序列化。
//!
//! Windows 上 WebView2 看到的地址形如 `http://cbx.localhost/img/<artworkId>/<w400|orig>`。
//! 宽度会向上取整到固定档位（200 / 400 / 800 / 1280 / 1920），缩略图不存在时即时生成并缓存。

use std::sync::Arc;

use cinebox_core::App;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry};

pub fn handle(ctx: UriSchemeContext<'_, Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let Some(app) = ctx.app_handle().try_state::<Arc<App>>().map(|s| s.inner().clone()) else {
        responder.respond(status(StatusCode::SERVICE_UNAVAILABLE));
        return;
    };
    let path = request.uri().path().to_owned();
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    // 解码、缩放放到阻塞线程池，不占用 WebView 线程
    tauri::async_runtime::spawn_blocking(move || responder.respond(serve(&app, &path, range.as_deref())));
}

/// 解析 `/img/<id>/<size>`
fn parse(path: &str) -> Option<(i64, Option<u32>)> {
    let mut it = path.trim_start_matches('/').split('/');
    if it.next()? != "img" {
        return None;
    }
    let id: i64 = it.next()?.parse().ok()?;
    let size = it.next().unwrap_or("orig");
    let width = match size {
        "orig" => None,
        s => Some(s.strip_prefix('w')?.parse().ok()?),
    };
    Some((id, width))
}

fn serve(app: &App, path: &str, range: Option<&str>) -> Response<Vec<u8>> {
    if let Some(name) = parse_clip(path) {
        return serve_clip(app, name, range);
    }
    let Some((id, width)) = parse(path) else { return status(StatusCode::NOT_FOUND) };
    let file = match app.image_path(id, width) {
        Ok(Some(p)) => p,
        Ok(None) => return status(StatusCode::NOT_FOUND),
        Err(e) => {
            tracing::warn!(id, error = %e, "图片查询失败");
            return status(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };
    let ext = file.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    match std::fs::read(&file) {
        Ok(bytes) if !bytes.is_empty() => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime(&ext))
            // URL 中带 artwork id，原图变化时 id 不变，因此只缓存 1 小时；缩略图本身另有磁盘缓存
            .header(header::CACHE_CONTROL, "public, max-age=3600")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(bytes)
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        _ => status(StatusCode::NOT_FOUND),
    }
}

/// 解析 `/clip/<16位hex>.mp4`（高光预览片段）
fn parse_clip(path: &str) -> Option<&str> {
    let name = path.trim_start_matches('/').strip_prefix("clip/")?;
    let stem = name.strip_suffix(".mp4")?;
    (stem.len() == 16 && stem.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}

fn serve_clip(app: &App, name: &str, range: Option<&str>) -> Response<Vec<u8>> {
    let file = app.data_dir().join("cache").join("previews").join(name);
    let Ok(bytes) = std::fs::read(&file) else { return status(StatusCode::NOT_FOUND) };
    let total = bytes.len();
    if total == 0 {
        return status(StatusCode::NOT_FOUND);
    }
    let (code, start, end) = match range.and_then(parse_range) {
        Some((s, e)) if s < total => {
            let e = e.unwrap_or(total - 1).min(total - 1);
            (StatusCode::PARTIAL_CONTENT, s, e)
        }
        Some(_) => return status(StatusCode::RANGE_NOT_SATISFIABLE),
        None => (StatusCode::OK, 0, total - 1),
    };
    let body = bytes[start..=end].to_vec();
    let mut b = Response::builder()
        .status(code)
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, body.len().to_string())
        .header(header::CACHE_CONTROL, "public, max-age=3600")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "Content-Range, Content-Length, Accept-Ranges");
    if code == StatusCode::PARTIAL_CONTENT {
        b = b.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{total}"));
    }
    b.body(body).unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

fn parse_range(v: &str) -> Option<(usize, Option<usize>)> {
    let spec = v.trim().strip_prefix("bytes=")?;
    let (a, b) = spec.split_once('-')?;
    let start: usize = a.trim().parse().ok()?;
    let end = if b.trim().is_empty() { None } else { Some(b.trim().parse().ok()?) };
    Some((start, end))
}

fn mime(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    Response::builder().status(code).body(Vec::new()).expect("构造响应失败")
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_paths() {
        assert_eq!(parse("/img/12/w400"), Some((12, Some(400))));
        assert_eq!(parse("/img/12/orig"), Some((12, None)));
        assert_eq!(parse("/img/12"), Some((12, None)));
        assert_eq!(parse("/img/x/w400"), None);
        assert_eq!(parse("/img/12/400"), None);
        assert_eq!(parse("/file/C:/Windows/win.ini"), None);
    }
}
