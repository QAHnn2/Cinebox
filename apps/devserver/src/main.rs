//! 开发用 HTTP 服务，只监听 127.0.0.1。
//!
//! 让前端在普通浏览器里（`pnpm dev:web`）使用真实的扫描、数据库与图片，便于调试和截图。
//! 与 Tauri 外壳调用同一个 `App::call`，接口一致：
//! - `POST /rpc/{method}`，请求体为 JSON 参数
//! - `GET  /img/{id}/{w400|orig}`
//! - `GET  /events`（Server-Sent Events）
//!
//! 用法：cargo run -p cinebox-devserver -- [数据目录] [端口]

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use cinebox_core::{ApiError, App, EventSink};
use futures_util::stream::{self, Stream};
use serde_json::Value;
use tokio::sync::broadcast;

struct Broadcast(broadcast::Sender<(String, Value)>);

impl EventSink for Broadcast {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.send((event.to_string(), payload));
    }
}

#[derive(Clone)]
struct Ctx {
    app: Arc<App>,
    events: broadcast::Sender<(String, Value)>,
}

async fn rpc(State(ctx): State<Ctx>, Path(method): Path<String>, body: Option<Json<Value>>) -> Response {
    let args = body.map(|Json(v)| v).unwrap_or(Value::Null);
    let app = ctx.app.clone();
    let res = tokio::task::spawn_blocking(move || app.call(&method, args)).await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => {
            let e: ApiError = e.into();
            let status = if e.code == "not_found" { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST };
            (status, Json(serde_json::to_value(e).unwrap_or_default())).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn image(State(ctx): State<Ctx>, Path((id, size)): Path<(i64, String)>) -> Response {
    let width = size.strip_prefix('w').and_then(|w| w.parse::<u32>().ok());
    let app = ctx.app.clone();
    let path = tokio::task::spawn_blocking(move || app.image_path(id, width)).await;
    let Ok(Ok(Some(path))) = path else { return StatusCode::NOT_FOUND.into_response() };
    match tokio::fs::read(&path).await {
        Ok(bytes) if !bytes.is_empty() => {
            let mime = match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
                Some("webp") => "image/webp",
                Some("png") => "image/png",
                Some("gif") => "image/gif",
                _ => "image/jpeg",
            };
            Response::builder()
                .header(header::CONTENT_TYPE, mime)
                .header(header::CACHE_CONTROL, "public, max-age=3600")
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// 高光预览片段（带 Range 支持，供 HTML5 video 循环/拖动）
async fn clip(State(ctx): State<Ctx>, Path(name): Path<String>, headers: HeaderMap) -> Response {
    let Some(stem) = name.strip_suffix(".mp4") else { return StatusCode::NOT_FOUND.into_response() };
    if stem.len() != 16 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let file = ctx.app.data_dir().join("cache").join("previews").join(&name);
    let Ok(bytes) = tokio::fs::read(&file).await else { return StatusCode::NOT_FOUND.into_response() };
    let total = bytes.len();
    if total == 0 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let parsed = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            let (a, b) = v.trim().strip_prefix("bytes=")?.split_once('-')?;
            let start: usize = a.trim().parse().ok()?;
            let end = if b.trim().is_empty() { None } else { Some(b.trim().parse::<usize>().ok()?) };
            Some((start, end))
        });
    let (code, start, end) = match parsed {
        Some((s, e)) if s < total => (StatusCode::PARTIAL_CONTENT, s, e.unwrap_or(total - 1).min(total - 1)),
        Some(_) => return StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
        None => (StatusCode::OK, 0, total - 1),
    };
    let mut builder = Response::builder()
        .status(code)
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, (end - start + 1).to_string())
        .header(header::CACHE_CONTROL, "public, max-age=3600");
    if code == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{total}"));
    }
    builder.body(Body::from(bytes[start..=end].to_vec())).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn events(State(ctx): State<Ctx>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = ctx.events.subscribe();
    let s = stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok((name, payload)) => {
                    let data = serde_json::json!({ "event": name, "payload": payload }).to_string();
                    return Some((Ok(Event::default().data(data)), rx));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(s).keep_alive(KeepAlive::default())
}

/// 只允许本机开发页面跨域访问
async fn cors(req: Request, next: Next) -> Response {
    let origin = req.headers().get(header::ORIGIN).cloned();
    let allowed = origin
        .as_ref()
        .and_then(|o| o.to_str().ok())
        .is_some_and(|o| o.starts_with("http://localhost:") || o.starts_with("http://127.0.0.1:"));
    let mut res = if req.method() == Method::OPTIONS { StatusCode::NO_CONTENT.into_response() } else { next.run(req).await };
    if allowed {
        let h = res.headers_mut();
        if let Some(o) = origin {
            h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o);
        }
        h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST, OPTIONS"));
        h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("content-type, range"));
        h.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("Content-Range, Content-Length, Accept-Ranges"),
        );
    }
    res
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let mut argv = std::env::args().skip(1);
    let data_dir = argv
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/_appdata"));
    let port: u16 = argv.next().and_then(|p| p.parse().ok()).unwrap_or(7341);

    let (tx, _) = broadcast::channel(256);
    let app = App::open(&data_dir, Arc::new(Broadcast(tx.clone()))).expect("打开数据目录失败");
    tracing::info!(data_dir = %data_dir.display(), "数据目录");

    let ctx = Ctx { app, events: tx };
    let router = Router::new()
        .route("/rpc/{method}", post(rpc))
        .route("/img/{id}/{size}", get(image))
        .route("/clip/{name}", get(clip))
        .route("/events", get(events))
        .layer(middleware::from_fn(cors))
        .with_state(ctx);

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await.expect("端口被占用");
    tracing::info!("Cinebox 开发服务：http://{addr}");
    axum::serve(listener, router).await.expect("服务异常退出");
}
