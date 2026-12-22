//! 从本机 Chrome 读取指定域名的 Cookie。
//!
//! Windows 上新版 Chrome 的 Cookie 数据库在浏览器运行时是独占锁定的，而且 Cookie 使用
//! App-Bound 加密（v20），普通 DPAPI 无法离线解密。这里不碰加密细节：把 Chrome 的
//! `Local State` 与对应配置目录的 Cookies 文件复制到临时目录，启动一个只读用途的
//! 无头 Chrome，通过本地 DevTools 协议让 Chrome 自己解密并返回 Cookie。
//! 因为复制不能绕过文件锁，Chrome 正在运行时会明确提示用户先退出 Chrome。

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeCookieResult {
    pub cookie: String,
    pub count: usize,
    pub profile: String,
    pub domain: String,
}

const LOCKED_MESSAGE: &str =
    "Chrome 正在运行并锁定了本地 Cookie 数据库。请完全退出 Chrome（包括托盘和后台进程）后重试";
const NO_COOKIE_MESSAGE: &str = "Chrome 中没有找到该域名的 Cookie，请先在 Chrome 中打开并登录该网站";

// ═══════════════════════════ Chrome 扩展桥接 ═══════════════════════════
//
// Chrome 127+ 的 Cookie 使用 App-Bound 加密（v20），并且和默认用户数据目录绑定；
// Chrome 136+ 又禁止对默认用户数据目录开启调试端口。所以外部程序无法离线解密或复制后解密。
// 可行且合规的方式是让 Chrome 自己通过扩展 API（chrome.cookies）读取 Cookie，再发给本机
// Cinebox。扩展只需加载一次，之后点一下工具栏图标即可自动回填（Chrome 运行中也行）。

const BRIDGE_PORT: u16 = 47653;
const BRIDGE_TIMEOUT_SECS: u64 = 180;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeBridgeInfo {
    pub session: u64,
    pub port: u16,
    pub domain: String,
    pub extension_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeBridgePoll {
    pub session: u64,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cookie: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgePayload {
    #[serde(default)]
    domain: String,
    cookie: String,
    #[serde(default)]
    count: usize,
    #[serde(default)]
    user_agent: String,
}

struct BridgeState {
    generation: u64,
    status: String,
    domain: String,
    req_path: String,
    result: Option<BridgePayload>,
    message: Option<String>,
}

static BRIDGE: OnceLock<Mutex<BridgeState>> = OnceLock::new();

fn bridge_state() -> &'static Mutex<BridgeState> {
    BRIDGE.get_or_init(|| {
        Mutex::new(BridgeState {
            generation: 0,
            status: "idle".into(),
            domain: String::new(),
            req_path: "/".into(),
            result: None,
            message: None,
        })
    })
}

const EXTENSION_FILES: [(&str, &str); 3] = [
    ("manifest.json", include_str!("../../../chrome-cookie-extension/manifest.json")),
    ("popup.html", include_str!("../../../chrome-cookie-extension/popup.html")),
    ("popup.js", include_str!("../../../chrome-cookie-extension/popup.js")),
];

fn write_extension_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("创建扩展目录失败（{}）：{e}", dir.display()))?;
    for (name, content) in EXTENSION_FILES {
        let path = dir.join(name);
        if fs::read_to_string(&path).ok().as_deref() != Some(content) {
            fs::write(&path, content).map_err(|e| format!("写入扩展文件失败（{}）：{e}", path.display()))?;
        }
    }
    Ok(())
}

pub fn open_extension_dir(dir: &Path) -> Result<(), String> {
    write_extension_dir(dir)?;
    Command::new("explorer.exe").arg(dir).spawn().map_err(|e| format!("打开扩展目录失败：{e}"))?;
    Ok(())
}

fn bind_bridge_port() -> Result<TcpListener, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], BRIDGE_PORT));
    let mut last_err = String::new();
    for i in 0..25 {
        match TcpListener::bind(addr) {
            Ok(l) => return Ok(l),
            Err(e) => {
                last_err = e.to_string();
                if i < 24 {
                    std::thread::sleep(Duration::from_millis(60));
                }
            }
        }
    }
    Err(format!("本地桥接端口 {BRIDGE_PORT} 启动失败：{last_err}"))
}

pub fn start_bridge(base_url: &str, extension_dir: &Path) -> Result<ChromeBridgeInfo, String> {
    let (domain, req_path) = parse_target(base_url)?;
    write_extension_dir(extension_dir)?;
    let generation = {
        let mut st = bridge_state().lock();
        let g = st.generation.wrapping_add(1);
        st.generation = g;
        st.status = "pending".into();
        st.domain = domain.clone();
        st.req_path = req_path.clone();
        st.result = None;
        st.message = None;
        g
    };
    let listener = match bind_bridge_port() {
        Ok(l) => l,
        Err(e) => {
            let mut st = bridge_state().lock();
            if st.generation == generation {
                st.status = "error".into();
                st.message = Some(e.clone());
            }
            return Err(e);
        }
    };
    listener.set_nonblocking(true).map_err(|e| format!("设置桥接端口失败：{e}"))?;
    let d = domain.clone();
    let rp = req_path.clone();
    std::thread::spawn(move || serve_bridge(listener, generation, d, rp));
    Ok(ChromeBridgeInfo {
        session: generation,
        port: BRIDGE_PORT,
        domain,
        extension_dir: extension_dir.to_string_lossy().to_string(),
    })
}

pub fn poll_bridge() -> ChromeBridgePoll {
    let st = bridge_state().lock();
    match st.status.as_str() {
        "ok" => {
            if let Some(r) = st.result.clone() {
                return ChromeBridgePoll {
                    session: st.generation,
                    status: "ok".into(),
                    cookie: Some(r.cookie),
                    count: Some(r.count),
                    domain: Some(if r.domain.is_empty() { st.domain.clone() } else { r.domain }),
                    user_agent: (!r.user_agent.trim().is_empty()).then_some(r.user_agent),
                    message: None,
                };
            }
            ChromeBridgePoll { session: st.generation, status: "error".into(), cookie: None, count: None, domain: None, user_agent: None, message: Some("没有收到 Cookie".into()) }
        }
        s => ChromeBridgePoll {
            session: st.generation,
            status: s.to_string(),
            cookie: None,
            count: None,
            domain: (!st.domain.is_empty()).then_some(st.domain.clone()),
            user_agent: None,
            message: st.message.clone(),
        },
    }
}

fn serve_bridge(listener: TcpListener, generation: u64, domain: String, req_path: String) {
    let deadline = Instant::now() + Duration::from_secs(BRIDGE_TIMEOUT_SECS);
    loop {
        let active = {
            let st = bridge_state().lock();
            st.generation == generation && st.status == "pending"
        };
        if !active {
            break;
        }
        if Instant::now() >= deadline {
            let mut st = bridge_state().lock();
            if st.generation == generation && st.status == "pending" {
                st.status = "timeout".into();
                st.message = Some("等待 Chrome 扩展发送超时".into());
            }
            break;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = handle_bridge_conn(stream, generation, &domain, &req_path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(80)),
        }
    }
}

fn handle_bridge_conn(mut stream: TcpStream, generation: u64, domain: &str, req_path: &str) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("连接已关闭".into());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 64 * 1024 {
            return Err("请求头过大".into());
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    let content_length = lines
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten()
        })
        .unwrap_or(0)
        .min(1024 * 1024);
    while buf.len() < header_end + content_length {
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body_end = (header_end + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[header_end..body_end]).to_string();

    if method == "OPTIONS" {
        let _ = write_http_response(&mut stream, 204, "");
        return Ok(());
    }
    if method == "GET" && path.starts_with("/domain") {
        let json = serde_json::json!({ "domain": domain, "path": req_path });
        let _ = write_http_response(&mut stream, 200, &json.to_string());
    } else if method == "POST" && path.starts_with("/result") {
        match serde_json::from_str::<BridgePayload>(&body) {
            Ok(mut p) if !p.cookie.trim().is_empty() => {
                if p.domain.trim().is_empty() {
                    p.domain = domain.to_string();
                }
                if p.count == 0 {
                    p.count = p.cookie.split(';').filter(|s| !s.trim().is_empty()).count();
                }
                let accepted = {
                    let mut st = bridge_state().lock();
                    if st.generation == generation && st.status == "pending" {
                        tracing::info!(domain = %p.domain, count = p.count, "收到 Chrome 扩展发送的 Cookie");
                        st.result = Some(p);
                        st.status = "ok".into();
                        true
                    } else {
                        false
                    }
                };
                if accepted {
                    let _ = write_http_response(&mut stream, 200, r#"{"ok":true}"#);
                } else {
                    let _ = write_http_response(&mut stream, 409, r#"{"ok":false,"error":"session expired"}"#);
                }
            }
            _ => {
                let _ = write_http_response(&mut stream, 400, r#"{"ok":false,"error":"invalid payload"}"#);
            }
        }
    } else {
        let _ = write_http_response(&mut stream, 404, r#"{"error":"not found"}"#);
    }
    Ok(())
}

fn write_http_response(stream: &mut TcpStream, code: u16, body: &str) -> Result<(), String> {
    let reason = match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        409 => "Conflict",
        _ => "OK",
    };
    let bytes = body.as_bytes();
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: content-type\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    stream.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    if !bytes.is_empty() {
        stream.write_all(bytes).map_err(|e| e.to_string())?;
    }
    stream.flush().map_err(|e| e.to_string())
}

pub fn import_chrome_cookies(base_url: &str) -> Result<ChromeCookieResult, String> {
    let user_data = chrome_user_data_dir().ok_or_else(|| "没有找到 Chrome 的用户数据目录，可能未安装 Chrome".to_string())?;
    let chrome = find_chrome_exe().ok_or_else(|| "没有找到 chrome.exe，可能未安装 Chrome".to_string())?;
    import_from_user_data(&user_data, &chrome, base_url)
}

fn import_from_user_data(user_data: &Path, chrome: &Path, base_url: &str) -> Result<ChromeCookieResult, String> {
    let (domain, req_path) = parse_target(base_url)?;
    let local_state = user_data.join("Local State");
    if !local_state.is_file() {
        return Err("Chrome 用户数据目录中没有 Local State 文件，请先启动一次 Chrome 并登录网站".into());
    }

    let mut profiles = list_profiles(user_data);
    if profiles.is_empty() {
        return Err("没有找到 Chrome 的 Cookie 数据库".into());
    }

    let mut notes: Vec<String> = Vec::new();
    for (name, cookie_db) in profiles.drain(..) {
        match cookies_from_profile(chrome, &local_state, &cookie_db, &name, &domain, &req_path) {
            Ok(pr) => {
                if let Some(result) = pr.result {
                    return Ok(result);
                }
                notes.push(format!("{} 中读取到 {} 条 Cookie", name, pr.total));
            }
            Err(e) if e == LOCKED_MESSAGE => return Err(LOCKED_MESSAGE.into()),
            Err(e) => {
                // 某个配置目录损坏时继续尝试其他配置
                tracing::debug!(profile = %name, error = %e, "读取 Chrome 配置目录失败");
                notes.push(format!("{name} 读取失败：{e}"));
            }
        }
    }
    let detail = if notes.is_empty() { String::new() } else { format!("；{}", notes.join("，")) };
    Err(format!("{NO_COOKIE_MESSAGE}（域名：{domain}{detail}）"))
}

/// 从 baseUrl 或完整地址解析出域名与请求路径；默认当作 https。
fn parse_target(raw: &str) -> Result<(String, String), String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("没有配置刮削器地址，无法确定要读取哪个域名的 Cookie".into());
    }
    let (scheme, rest) = match raw.split_once("://") {
        Some((s, r)) => (s, r),
        None => ("https", raw),
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(format!("不支持的地址协议：{scheme}"));
    }
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let host = authority.split('@').next_back().unwrap_or(authority);
    // 去掉端口（IPv6 字面量不适用于刮削站点，这里按普通主机处理）
    let host = if host.starts_with('[') {
        host.split(']').next().unwrap_or(host).trim_start_matches('[')
    } else {
        host.split(':').next().unwrap_or(host)
    };
    let host = host.trim_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Err("无法从刮削器地址中解析出域名".into());
    }
    Ok((host, path))
}

fn chrome_user_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local")))?;
    let dir = base.join("Google").join("Chrome").join("User Data");
    dir.is_dir().then_some(dir)
}

fn find_chrome_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("Google").join("Chrome").join("Application").join("chrome.exe"));
    }
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(pf86).join("Google").join("Chrome").join("Application").join("chrome.exe"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Google").join("Chrome").join("Application").join("chrome.exe"));
    }
    if let Some(p) = candidates.into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    // 兜底：查询注册表 App Paths
    let out = Command::new("reg")
        .args(["query", r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe", "/ve"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(idx) = line.find("REG_SZ") {
            let path = line[idx + "REG_SZ".len()..].trim().trim_matches('"');
            let p = PathBuf::from(path);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// 列出所有包含 Cookies 数据库的 Chrome 配置目录（Default、Profile 1…），Default 优先。
fn list_profiles(user_data: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(user_data) else { return out };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name != "Default" && !name.starts_with("Profile ") {
            continue;
        }
        let dir = entry.path();
        let candidates = [dir.join("Network").join("Cookies"), dir.join("Cookies")];
        if let Some(db) = candidates.into_iter().find(|p| p.is_file()) {
            out.push((name, db));
        }
    }
    out.sort_by_key(|(name, _)| (name != "Default", name.clone()));
    out
}

fn is_locked_error(e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(32)
        || e.kind() == std::io::ErrorKind::PermissionDenied
        || e.to_string().contains("being used by another process")
        || e.to_string().contains("另一个程序正在使用")
}

fn copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建临时目录失败：{e}"))?;
    }
    fs::copy(src, dst).map_err(|e| {
        if is_locked_error(&e) {
            LOCKED_MESSAGE.to_string()
        } else {
            format!("读取 Chrome 数据文件失败（{}）：{e}", src.display())
        }
    })?;
    Ok(())
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..5 {
            if !self.0.exists() || fs::remove_dir_all(&self.0).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    }
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

struct ProfileRead {
    result: Option<ChromeCookieResult>,
    total: usize,
}

fn cookies_from_profile(
    chrome: &Path,
    local_state: &Path,
    cookie_db: &Path,
    profile_name: &str,
    domain: &str,
    req_path: &str,
) -> Result<ProfileRead, String> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = TempDir(std::env::temp_dir().join(format!("cinebox-chrome-{}-{stamp}", std::process::id())));
    fs::create_dir_all(&tmp.0).map_err(|e| format!("创建临时目录失败：{e}"))?;

    // 先复制 Cookies，Chrome 正在运行时这里会最先撞上文件锁
    let dst_db = tmp.0.join("Default").join("Network").join("Cookies");
    copy_file(cookie_db, &dst_db)?;
    // WAL/SHM 一起复制，避免丢失尚未合并的最新 Cookie（不存在则忽略）
    for ext in ["-wal", "-shm"] {
        let src = PathBuf::from(format!("{}{ext}", cookie_db.display()));
        if src.is_file() {
            let _ = copy_file(&src, &PathBuf::from(format!("{}{ext}", dst_db.display())));
        }
    }
    copy_file(local_state, &tmp.0.join("Local State"))?;

    let mut cmd = Command::new(chrome);
    cmd.arg("--headless=new")
        .arg("--remote-debugging-port=0")
        .arg(format!("--user-data-dir={}", tmp.0.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-background-networking")
        .arg("--disable-component-update")
        .arg("--disable-sync")
        .arg("--disable-extensions")
        .arg("--disable-gpu")
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd.spawn().map_err(|e| format!("启动 Chrome 读取 Cookie 失败：{e}"))?;
    let mut guard = ChildGuard(child);

    let port_file = tmp.0.join("DevToolsActivePort");
    let deadline = Instant::now() + Duration::from_secs(15);
    let port: u16 = loop {
        if let Ok(text) = fs::read_to_string(&port_file) {
            if let Some(p) = text.lines().next().and_then(|l| l.trim().parse::<u16>().ok()) {
                break p;
            }
        }
        if let Ok(Some(status)) = guard.0.try_wait() {
            return Err(format!("Chrome 启动后立即退出（{status}），无法读取 Cookie"));
        }
        if Instant::now() >= deadline {
            return Err("等待 Chrome 启动超时，无法读取 Cookie".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };

    let ws_url = wait_page_ws(port)?;
    let mut stream = ws_connect(&ws_url)?;
    let cookies_json = cdp_get_all_cookies(&mut stream)?;
    // 主动关闭 Chrome，避免留下临时进程
    let _ = ws_send_text(&mut stream, r#"{"id":999,"method":"Browser.close"}"#);
    drop(stream);

    let (cookies, total) = parse_cookie_list(&cookies_json, domain, req_path)?;
    tracing::info!(profile = %profile_name, total, matched = cookies.len(), domain = %domain, "读取 Chrome Cookie 完成");
    if cookies.is_empty() {
        return Ok(ProfileRead { result: None, total });
    }
    let count = cookies.len();
    let cookie = cookies.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; ");
    Ok(ProfileRead {
        result: Some(ChromeCookieResult { cookie, count, profile: profile_name.to_string(), domain: domain.to_string() }),
        total,
    })
}

fn wait_page_ws(port: u16) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        match http_get(port, "/json/list") {
            Ok(body) => {
                if let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(&body) {
                    if let Some(ws) = list
                        .iter()
                        .find(|x| x.get("type").and_then(|v| v.as_str()) == Some("page"))
                        .and_then(|x| x.get("webSocketDebuggerUrl"))
                        .and_then(|v| v.as_str())
                    {
                        return Ok(ws.to_string());
                    }
                }
            }
            Err(_) if Instant::now() < deadline => {}
            Err(e) => return Err(e),
        }
        if Instant::now() >= deadline {
            return Err("Chrome 调试端口没有返回可用页面，无法读取 Cookie".into());
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

fn http_get(port: u16, path: &str) -> Result<String, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|e| format!("连接 Chrome 调试端口失败：{e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).map_err(|e| format!("请求 Chrome 调试端口失败：{e}"))?;
    // Chrome 的调试端口不一定遵守 Connection: close，按 Content-Length 判断响应是否读完
    let mut buf = Vec::new();
    let mut header_end: Option<usize> = None;
    let mut content_length: Option<usize> = None;
    let mut tmp = [0u8; 4096];
    loop {
        match s.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let head = String::from_utf8_lossy(&buf[..pos]);
                        content_length = head.lines().find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten()
                        });
                    }
                }
                if let (Some(he), Some(len)) = (header_end, content_length) {
                    if buf.len() >= he + len {
                        break;
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                // 已读到完整响应头时容忍末尾超时
                if header_end.is_some() {
                    break;
                }
                return Err(format!("读取 Chrome 调试端口失败：{e}"));
            }
        }
    }
    let he = header_end.ok_or_else(|| "Chrome 调试端口返回了无效响应".to_string())?;
    let head = String::from_utf8_lossy(&buf[..he]);
    let status = head.lines().next().unwrap_or("");
    if !status.contains(" 200 ") {
        return Err(format!("Chrome 调试端口返回异常：{status}"));
    }
    let body_len = content_length.unwrap_or(buf.len() - he).min(buf.len() - he);
    Ok(String::from_utf8_lossy(&buf[he..he + body_len]).to_string())
}

fn ws_connect(ws_url: &str) -> Result<TcpStream, String> {
    let rest = ws_url.strip_prefix("ws://").ok_or_else(|| "Chrome 返回了不支持的调试地址".to_string())?;
    let (hostport, path) = rest.split_once('/').ok_or_else(|| "Chrome 返回了无效的调试地址".to_string())?;
    let port: u16 = hostport.rsplit_once(':').and_then(|(_, p)| p.parse().ok()).ok_or_else(|| "Chrome 调试地址缺少端口".to_string())?;
    // 只连接本机回环地址，避免被远程调试地址误导
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| format!("连接 Chrome 调试页面失败：{e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));

    let mut key_bytes = [0u8; 16];
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0) ^ ((std::process::id() as u64) << 32);
    let mut x = seed | 1;
    for b in &mut key_bytes {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = x as u8;
    }
    let key = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let req = format!(
        "GET /{path} HTTP/1.1\r\nHost: {hostport}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    s.write_all(req.as_bytes()).map_err(|e| format!("与 Chrome 调试页面握手失败：{e}"))?;
    // 逐字节读响应头，避免把随后的 WebSocket 帧一起吞进缓冲区
    let mut header = Vec::new();
    let mut b = [0u8; 1];
    while !header.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut b).map_err(|e| format!("读取 Chrome 调试握手响应失败：{e}"))?;
        header.push(b[0]);
        if header.len() > 16 * 1024 {
            return Err("Chrome 调试握手响应过长".into());
        }
    }
    let head = String::from_utf8_lossy(&header);
    if !head.lines().next().unwrap_or("").contains(" 101 ") {
        return Err("Chrome 调试页面拒绝了 WebSocket 连接".into());
    }
    Ok(s)
}

fn ws_send_text(s: &mut TcpStream, text: &str) -> Result<(), String> {
    let payload = text.as_bytes();
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x81);
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | len as u8);
    } else if len < 65536 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mask = [0xA5u8, 0x5Au8, 0x3Cu8, 0xC3u8];
    frame.extend_from_slice(&mask);
    for (i, byte) in payload.iter().enumerate() {
        frame.push(byte ^ mask[i % 4]);
    }
    s.write_all(&frame).map_err(|e| format!("发送 Chrome 调试请求失败：{e}"))
}

fn ws_read_message(s: &mut TcpStream) -> Result<String, String> {
    let mut message = Vec::new();
    loop {
        let mut head = [0u8; 2];
        s.read_exact(&mut head).map_err(|e| format!("读取 Chrome 调试响应失败：{e}"))?;
        let fin = head[0] & 0x80 != 0;
        let opcode = head[0] & 0x0f;
        let masked = head[1] & 0x80 != 0;
        let mut len = (head[1] & 0x7f) as usize;
        if len == 126 {
            let mut ext = [0u8; 2];
            s.read_exact(&mut ext).map_err(|e| format!("读取 Chrome 调试响应失败：{e}"))?;
            len = u16::from_be_bytes(ext) as usize;
        } else if len == 127 {
            let mut ext = [0u8; 8];
            s.read_exact(&mut ext).map_err(|e| format!("读取 Chrome 调试响应失败：{e}"))?;
            len = u64::from_be_bytes(ext) as usize;
        }
        let mut mask = [0u8; 4];
        if masked {
            s.read_exact(&mut mask).map_err(|e| format!("读取 Chrome 调试响应失败：{e}"))?;
        }
        let mut payload = vec![0u8; len];
        if len > 0 {
            s.read_exact(&mut payload).map_err(|e| format!("读取 Chrome 调试响应失败：{e}"))?;
        }
        if masked {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
        }
        match opcode {
            0x8 => return Err("Chrome 调试连接已关闭".into()),
            0x9 | 0xA => continue, // ping/pong：忽略，继续等待文本响应
            0x1 | 0x0 => message.extend_from_slice(&payload),
            _ => continue,
        }
        if fin {
            return String::from_utf8(message).map_err(|e| format!("Chrome 调试响应不是有效文本：{e}"));
        }
    }
}

fn cdp_get_all_cookies(s: &mut TcpStream) -> Result<String, String> {
    // 先 enable Network 再取全部 Cookie（部分 Chrome 版本需要先启用域）
    ws_send_text(s, r#"{"id":1,"method":"Network.enable"}"#)?;
    loop {
        let msg = ws_read_message(s)?;
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&msg) {
            if v.get("id").and_then(|x| x.as_i64()) == Some(1) {
                if let Some(err) = v.get("error") {
                    return Err(format!("Chrome 调试命令失败：{err}"));
                }
                break;
            }
        }
    }
    ws_send_text(s, r#"{"id":2,"method":"Network.getAllCookies"}"#)?;
    loop {
        let msg = ws_read_message(s)?;
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&msg) {
            if v.get("id").and_then(|x| x.as_i64()) == Some(2) {
                if let Some(err) = v.get("error") {
                    return Err(format!("Chrome 读取 Cookie 失败：{err}"));
                }
                return Ok(v.get("result").cloned().unwrap_or_default().to_string());
            }
        }
    }
}

fn domain_matches(host: &str, cookie_domain: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    let d = cookie_domain.trim_start_matches('.').trim_end_matches('.').to_ascii_lowercase();
    if d.is_empty() {
        return false;
    }
    h == d || h.ends_with(&format!(".{d}"))
}

fn path_matches(req_path: &str, cookie_path: &str) -> bool {
    if cookie_path.is_empty() || cookie_path == "/" {
        return true;
    }
    if req_path == cookie_path {
        return true;
    }
    match req_path.strip_prefix(cookie_path) {
        Some(rest) => rest.starts_with('/') || cookie_path.ends_with('/'),
        None => false,
    }
}

/// 从 Network.getAllCookies 的 JSON 中筛出适用于目标域名/路径的 Cookie，按路径长的优先并去重。
fn parse_cookie_list(result_json: &str, domain: &str, req_path: &str) -> Result<(Vec<(String, String)>, usize), String> {
    let v: serde_json::Value = serde_json::from_str(result_json).map_err(|e| format!("解析 Chrome Cookie 数据失败：{e}"))?;
    let arr = v.get("cookies").and_then(|x| x.as_array()).ok_or_else(|| "Chrome 没有返回 Cookie 列表".to_string())?;
    let total = arr.len();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let mut items: Vec<(String, String, String)> = Vec::new(); // (name, value, path)
    for c in arr {
        let name = c.get("name").and_then(|x| x.as_str()).unwrap_or("");
        let value = c.get("value").and_then(|x| x.as_str()).unwrap_or("");
        let cdomain = c.get("domain").and_then(|x| x.as_str()).unwrap_or("");
        let cpath = c.get("path").and_then(|x| x.as_str()).unwrap_or("/");
        if name.is_empty() || !domain_matches(domain, cdomain) || !path_matches(req_path, cpath) {
            continue;
        }
        let session = c.get("session").and_then(|x| x.as_bool()).unwrap_or(false);
        let expires = c.get("expires").and_then(|x| x.as_f64()).unwrap_or(-1.0);
        if !session && expires > 0.0 && expires < now {
            continue;
        }
        items.push((name.to_string(), value.to_string(), cpath.to_string()));
    }
    // 路径更具体的 Cookie 优先（RFC 6265 的顺序），同名 Cookie 只保留最具体的那个
    items.sort_by(|a, b| b.2.len().cmp(&a.2.len()));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (name, value, _) in items {
        if seen.insert(name.clone()) {
            out.push((name, value));
        }
    }
    Ok((out, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_targets() {
        assert_eq!(parse_target("https://javdb.com").unwrap(), ("javdb.com".into(), "/".into()));
        assert_eq!(parse_target("https://javdb.com/v/rPREk").unwrap(), ("javdb.com".into(), "/v/rPREk".into()));
        assert_eq!(parse_target("www.javsee.bond").unwrap(), ("www.javsee.bond".into(), "/".into()));
        assert!(parse_target("").is_err());
    }

    #[test]
    fn cookie_domain_match() {
        assert!(domain_matches("javdb.com", ".javdb.com"));
        assert!(domain_matches("www.javdb.com", ".javdb.com"));
        assert!(!domain_matches("notjavdb.com", ".javdb.com"));
        assert!(domain_matches("javdb.com", "javdb.com"));
        assert!(!domain_matches("javdb.com", ".other.com"));
        assert!(path_matches("/v/rPREk", "/"));
        assert!(path_matches("/v/rPREk", "/v"));
        assert!(!path_matches("/v/rPREk", "/user"));
    }

    #[test]
    fn bridge_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cinebox-ext-test-{}", std::process::id()));
        let info = start_bridge("https://javdb.com/v/rPREk", &dir).expect("start bridge");
        assert_eq!(info.domain, "javdb.com");
        assert!(dir.join("manifest.json").is_file());

        // 模拟扩展请求域名
        let mut s = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
        s.write_all(b"GET /domain HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("200 OK"), "{resp}");
        assert!(resp.contains(r#""domain":"javdb.com""#), "{resp}");

        // 模拟扩展提交 Cookie
        let body = r#"{"domain":"javdb.com","cookie":"a=1; _jdb_session=abc","count":2,"userAgent":"TestUA/1.0"}"#;
        let req = format!(
            "POST /result HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let mut s = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("200 OK"), "{resp}");

        let polled = poll_bridge();
        assert_eq!(polled.session, info.session);
        assert_eq!(polled.status, "ok");
        assert_eq!(polled.cookie.as_deref(), Some("a=1; _jdb_session=abc"));
        assert_eq!(polled.count, Some(2));
        assert_eq!(polled.user_agent.as_deref(), Some("TestUA/1.0"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_cookie_list() {
        let json = r#"{"cookies":[
            {"name":"a","value":"1","domain":".javdb.com","path":"/","expires":-1,"session":true},
            {"name":"b","value":"2","domain":"javdb.com","path":"/v","expires":-1,"session":true},
            {"name":"a","value":"3","domain":".javdb.com","path":"/v","expires":9999999999.0,"session":false},
            {"name":"other","value":"x","domain":".example.com","path":"/","expires":-1,"session":true},
            {"name":"expired","value":"x","domain":".javdb.com","path":"/","expires":1.0,"session":false}
        ]}"#;
        let (out, _) = parse_cookie_list(json, "javdb.com", "/v/rPREk").unwrap();
        assert_eq!(out, vec![("b".into(), "2".into()), ("a".into(), "3".into())]);
    }
}