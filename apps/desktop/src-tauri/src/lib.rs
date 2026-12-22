mod player;
mod protocol;

use std::sync::{Arc, Mutex};

use cinebox_core::{ApiError, App, EventSink};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_window_state::StateFlags;

static PLAYER: Mutex<Option<player::Player>> = Mutex::new(None);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayerStatus {
    active: bool,
    time_ms: i64,
    length_ms: i64,
    playing: bool,
    state: i32,
}

fn no_player() -> PlayerStatus {
    PlayerStatus { active: false, time_ms: 0, length_ms: 0, playing: false, state: 0 }
}

#[tauri::command]
fn player_open(
    app: AppHandle,
    path: String,
    start_ms: Option<i64>,
    vlc_path: Option<String>,
) -> Result<PlayerStatus, String> {
    if path.trim().is_empty() || !std::path::Path::new(&path).is_file() {
        return Err("视频文件不存在或无法访问".into());
    }
    let owner = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    let mut guard = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut old) = guard.take() {
        old.close();
    }
    let p = player::Player::open(&path, start_ms, owner, vlc_path.as_deref())?;
    let st = PlayerStatus {
        active: true,
        time_ms: p.time().max(0),
        length_ms: p.length().max(0),
        playing: p.is_playing(),
        state: p.state(),
    };
    *guard = Some(p);
    Ok(st)
}

#[tauri::command]
fn player_set_bounds(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    visible: Option<bool>,
    clip_x: Option<i32>,
    clip_y: Option<i32>,
    clip_w: Option<i32>,
    clip_h: Option<i32>,
) -> Result<(), String> {
    if let Some(p) = PLAYER.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let clip = match (clip_x, clip_y, clip_w, clip_h) {
            (Some(cx), Some(cy), Some(cw), Some(ch)) => Some((cx, cy, cw, ch)),
            _ => None,
        };
        p.set_bounds(x, y, w, h, visible.unwrap_or(true), clip);
    }
    Ok(())
}

#[tauri::command]
fn player_close() -> Result<(), String> {
    let mut guard = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut old) = guard.take() {
        old.close();
    }
    Ok(())
}

#[tauri::command]
fn player_status() -> Result<PlayerStatus, String> {
    let mut guard = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_mut() {
        None => Ok(no_player()),
        Some(p) => {
            p.tick_pending_seek();
            Ok(PlayerStatus {
                active: true,
                time_ms: p.time().max(0),
                length_ms: p.length().max(0),
                playing: p.is_playing(),
                state: p.state(),
            })
        }
    }
}

#[tauri::command]
fn player_toggle() -> Result<bool, String> {
    if let Some(p) = PLAYER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let playing = p.is_playing();
        if playing {
            p.set_pause(true);
        } else if p.state() == 4 {
            p.set_pause(false);
        } else {
            if p.state() == 6 {
                p.seek(0);
            }
            p.play();
        }
        return Ok(!playing);
    }
    Ok(false)
}

#[tauri::command]
fn player_seek(ms: i64) -> Result<(), String> {
    if let Some(p) = PLAYER.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        p.pending_seek = None;
        p.seek(ms);
    }
    Ok(())
}

#[tauri::command]
fn player_set_volume(volume: i32) -> Result<(), String> {
    if let Some(p) = PLAYER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        p.set_volume(volume);
    }
    Ok(())
}

#[tauri::command]
fn player_check_vlc(vlc_path: Option<String>) -> bool {
    player::is_available(vlc_path.as_deref())
}

#[tauri::command]
fn cursor_pos() -> (i32, i32) {
    player::cursor_pos()
}

/// 后台任务事件 → 前端 `listen("cbx:event")`
struct TauriEvents(AppHandle);

impl EventSink for TauriEvents {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit("cbx:event", serde_json::json!({ "event": event, "payload": payload }));
    }
}

/// 数据目录的位置记录在应用配置目录下的这个小文件里（只有一行路径），数据本身全部在数据目录中
const LOCATION_FILE: &str = "data-location.json";

fn location_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join(LOCATION_FILE))
}

/// 数据目录：环境变量 CINEBOX_DATA_DIR > 用户在设置里选的目录 > 系统默认（%APPDATA%\app.cinebox.desktop）
fn resolve_data_dir(app: &AppHandle) -> tauri::Result<std::path::PathBuf> {
    if let Some(d) = std::env::var_os("CINEBOX_DATA_DIR") {
        return Ok(std::path::PathBuf::from(d));
    }
    if let Some(f) = location_file(app) {
        if let Ok(text) = std::fs::read_to_string(&f) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if let Some(p) = v.get("dataDir").and_then(|x| x.as_str()) {
                    return Ok(std::path::PathBuf::from(p));
                }
            }
        }
    }
    app.path().app_data_dir()
}

/// 更换数据目录：目标为空文件夹时把现有数据复制过去；已有 Cinebox 数据（library.db）时直接切换使用。
/// 完成后重启应用。原目录保留不动，确认无误后可手动删除。
#[tauri::command]
async fn set_data_dir(app: AppHandle, core: State<'_, Arc<App>>, path: String) -> Result<(), ApiError> {
    let err = |m: String| ApiError { code: "invalid", message: m };
    if std::env::var_os("CINEBOX_DATA_DIR").is_some() {
        return Err(err("当前通过环境变量 CINEBOX_DATA_DIR 指定了数据目录，无法在应用内更改".into()));
    }
    let dest = std::path::PathBuf::from(path.trim());
    if !dest.is_absolute() {
        return Err(err("请选择一个完整的文件夹路径".into()));
    }
    if dest == core.data_dir() {
        return Ok(());
    }
    let core = core.inner().clone();
    let d2 = dest.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if d2.join("library.db").is_file() {
            Ok(())
        } else {
            core.export_data(&d2).map_err(ApiError::from)
        }
    })
    .await
    .map_err(|e| err(e.to_string()))??;

    let f = location_file(&app).ok_or_else(|| err("找不到应用配置目录".into()))?;
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).map_err(|e| err(e.to_string()))?;
    }
    std::fs::write(&f, serde_json::json!({ "dataDir": dest.to_string_lossy() }).to_string()).map_err(|e| err(e.to_string()))?;
    tracing::info!(dest = %dest.display(), "数据目录已更换，重启应用");
    app.restart();
}

/// 唯一的 IPC 命令：转发到 App::call。方法清单见 crates/cinebox-core/src/lib.rs
#[tauri::command]
async fn rpc(app: State<'_, Arc<App>>, method: String, args: Option<Value>) -> Result<Value, ApiError> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || app.call(&method, args.unwrap_or(Value::Null)))
        .await
        .map_err(|e| ApiError { code: "internal", message: e.to_string() })?
        .map_err(Into::into)
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    tauri::Builder::default()
        // 单实例：再次启动时聚焦已有窗口（必须最先注册）
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        // 记住窗口位置与大小；不恢复"可见"状态，窗口由前端首帧渲染后显示
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("cbx", protocol::handle)
        .invoke_handler(tauri::generate_handler![
            rpc,
            set_data_dir,
            player_open,
            player_set_bounds,
            player_close,
            player_status,
            player_toggle,
            player_seek,
            player_set_volume,
            player_check_vlc,
            cursor_pos
        ])
        .setup(|app| {
            let data_dir = resolve_data_dir(app.handle())?;
            tracing::info!(data_dir = %data_dir.display(), "Cinebox 启动");
            let core = App::open(&data_dir, Arc::new(TauriEvents(app.handle().clone())))
                .map_err(|e| Box::new(std::io::Error::other(e.to_string())))?;
            app.manage(core);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("启动 Cinebox 失败");
}
