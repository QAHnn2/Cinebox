//! 网络共享（SMB / WebDAV）接入。
//!
//! Windows 上 SMB 与 WebDAV 都通过系统重定向器访问，扫描、ffprobe、封面读取、VLC 播放、
//! 打开所在文件夹可以完全复用本地文件路径。因此这里不另造虚拟文件系统，而是负责：
//! - 保存 SMB / WebDAV 配置（密码存 Windows 凭据管理器，不写数据库）；
//! - 用 `net use` 把共享挂载为固定盘符，供媒体库直接引用；
//! - 启动时自动重挂、断线后后台重连、移除配置时断开盘符；
//! - WebDAV 挂载前检查并（在用户主动操作时）提权启动 Windows WebClient 服务。
//!
//! 挂载盘符会固定保存在配置中，保证重启后媒体库路径（如 `Z:\`）仍然一致。

use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{args, App, Error, Result};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const KEYRING_SERVICE: &str = "Cinebox";
const SETTING_KEY: &str = "remoteMounts";
const NET_TIMEOUT: Duration = Duration::from_secs(25);
const AUTO_RETRY: Duration = Duration::from_secs(60);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RemoteConfig {
    pub id: String,
    /// smb / webdav
    pub protocol: String,
    pub name: String,
    /// SMB：主机名/IP；WebDAV：主机名或完整 URL（如 https://nas.local:5006）
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// SMB：共享名及子目录（如 movies 或 movies/4K）；WebDAV：URL 路径（如 /dav/movies）
    pub path: String,
    pub username: String,
    /// 仅 WebDAV：是否使用 HTTPS
    pub secure: bool,
    pub auto_mount: bool,
    /// 固定挂载盘符，如 "Z:"；首次连接时分配
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteView {
    pub id: String,
    pub protocol: String,
    pub name: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
    pub username: String,
    pub secure: bool,
    pub auto_mount: bool,
    pub has_password: bool,
    pub drive: Option<String>,
    pub root: Option<String>,
    pub target: String,
    pub mounted: bool,
    pub accessible: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MountResult {
    pub id: String,
    pub protocol: String,
    pub drive: String,
    pub root: String,
    pub target: String,
}

#[derive(Default)]
pub(crate) struct RemoteManager {
    /// 配置 id → 当前进程挂载的盘符
    mounted: Mutex<HashMap<String, String>>,
    /// 串行化挂载操作，避免启动自动重连与用户点击同时抢盘符
    op: Mutex<()>,
    last_auto_attempt: Mutex<HashMap<String, Instant>>,
}

fn now_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("r{ms:x}{seq:x}")
}

fn password_key(id: &str) -> String {
    format!("remote-{id}")
}

fn get_password(id: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, &password_key(id)).ok()?.get_password().ok().filter(|p| !p.is_empty())
}

fn set_password(id: &str, value: Option<&str>) -> Result<()> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &password_key(id))
        .map_err(|e| Error::Other(format!("无法访问 Windows 凭据管理器：{e}")))?;
    match value {
        Some(p) => entry
            .set_password(p)
            .map_err(|e| Error::Other(format!("保存网络共享密码到 Windows 凭据管理器失败：{e}")))?,
        None => match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(Error::Other(format!("从 Windows 凭据管理器删除网络共享密码失败：{e}"))),
        },
    }
    Ok(())
}

fn load_configs(db: &cinebox_db::Db) -> Result<Vec<RemoteConfig>> {
    Ok(db.setting::<Vec<RemoteConfig>>(SETTING_KEY)?.unwrap_or_default())
}

fn save_configs(db: &cinebox_db::Db, configs: &[RemoteConfig]) -> Result<()> {
    db.set_setting(SETTING_KEY, &configs)?;
    Ok(())
}

/// 解析 SMB 目标地址，返回规范化的 `\\host\share\...`。
///
/// 支持：

/// - 主机 + 路径：`192.168.1.10` + `movies/4K`
/// - 完整 UNC：`\\192.168.1.10\movies\4K`（此时 path 若重复共享名会自动去重）
/// - `smb://192.168.1.10/movies`
pub(crate) fn smb_target(host: &str, port: Option<u16>, path: &str) -> Result<String> {
    let host = host.trim();
    if host.is_empty() {
        return Err(Error::Args("请填写 SMB 服务器地址".into()));
    }
    if port.is_some() && port != Some(445) {
        return Err(Error::Args("Windows SMB 共享不支持自定义端口，请使用默认 445 端口".into()));
    }
    let stripped = host
        .strip_prefix("smb://")
        .or_else(|| host.strip_prefix("\\\\"))
        .or_else(|| host.strip_prefix("//"))
        .unwrap_or(host);
    let split = |s: &str| -> Vec<String> {
        s.split(['\\', '/']).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()
    };
    let host_parts = split(stripped);
    if host_parts.is_empty() {
        return Err(Error::Args("请填写 SMB 服务器地址".into()));
    }
    let mut path_parts = split(path);
    let mut parts = host_parts;
    let has_share_in_host = parts.len() >= 2;
    if has_share_in_host {
        // host 已经带了共享名：若 path 以同一段开头则跳过，避免 \nas\movies\movies
        let last = parts.last().cloned().unwrap_or_default();
        if path_parts.first().is_some_and(|p| p.eq_ignore_ascii_case(&last)) {
            path_parts.remove(0);
        }
    }
    parts.extend(path_parts);
    if parts.len() < 2 {
        return Err(Error::Args(
            "SMB 地址需要包含共享名，例如服务器填 192.168.1.10、共享路径填 movies".into(),
        ));
    }
    Ok(format!("\\\\{}", parts.join("\\")))
}

/// 解析 WebDAV 目标地址，返回 Windows WebClient 重定向器使用的 UNC 路径。
///
/// 例如：
/// - `https://nas.local:5006/dav/movies` → `\\nas.local@SSL@5006\DavWWWRoot\dav\movies`
/// - `http://nas.local:5005/dav` → `\\nas.local@5005\DavWWWRoot\dav`
/// - `https://nas.local` → `\\nas.local@SSL\DavWWWRoot`
pub(crate) fn webdav_target(host: &str, port: Option<u16>, path: &str, secure: bool) -> Result<String> {
    let input = host.trim();
    if input.is_empty() {
        return Err(Error::Args("请填写 WebDAV 服务器地址".into()));
    }
    let (scheme_secure, rest) = if let Some(r) = input.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = input.strip_prefix("http://") {
        (false, r)
    } else {
        (secure, input)
    };
    let (authority, url_path) = match rest.split_once('/') {
        Some((a, p)) => (a.trim(), format!("/{}", p.trim_matches('/'))),
        None => (rest.trim(), String::new()),
    };
    if authority.is_empty() {
        return Err(Error::Args("WebDAV 地址格式不正确".into()));
    }
    // 拆出主机与端口（跳过 IPv6 方括号）
    let (hostname, embedded_port) = if authority.starts_with('[') {
        match authority.find(']') {
            Some(end) => {
                let h = &authority[..=end];
                let tail = &authority[end + 1..];
                let p = tail.strip_prefix(':').and_then(|x| x.parse::<u16>().ok());
                (h, p)
            }
            None => (authority, None),
        }
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        match p.parse::<u16>() {
            Ok(port) => (h, Some(port)),
            Err(_) => (authority, None),
        }
    } else {
        (authority, None)
    };
    let hostname = hostname.trim().trim_end_matches('/');
    if hostname.is_empty() {
        return Err(Error::Args("WebDAV 主机名为空".into()));
    }
    let effective_port = port.or(embedded_port);
    let mut full_path = url_path;
    let extra = path.trim().trim_matches('/');
    if !extra.is_empty() {
        if full_path.is_empty() {
            full_path = format!("/{extra}");
        } else {
            full_path = format!("{full_path}/{extra}");
        }
    }
    let segments: Vec<String> = full_path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('\\', ""))
        .collect();
    let path_part = if segments.is_empty() {
        "DavWWWRoot".to_string()
    } else {
        format!("DavWWWRoot\\{}", segments.join("\\"))
    };
    let default_port = if scheme_secure { 443 } else { 80 };
    let host_suffix = match (scheme_secure, effective_port) {
        (true, Some(p)) if p != default_port => format!("{hostname}@SSL@{p}"),
        (true, Some(_)) | (true, None) => format!("{hostname}@SSL"),
        (false, Some(p)) if p != default_port => format!("{hostname}@{p}"),
        (false, Some(_)) | (false, None) => hostname.to_string(),
    };
    Ok(format!("\\\\{host_suffix}\\{path_part}"))
}

fn config_target(cfg: &RemoteConfig) -> Result<String> {
    match cfg.protocol.as_str() {
        "smb" => smb_target(&cfg.host, cfg.port, &cfg.path),
        "webdav" => webdav_target(&cfg.host, cfg.port, &cfg.path, cfg.secure),
        other => Err(Error::Args(format!("不支持的网络协议：{other}"))),
    }
}

fn normalize_name(cfg: &RemoteConfig, target: &str) -> String {
    if !cfg.name.trim().is_empty() {
        return cfg.name.trim().to_string();
    }
    if cfg.protocol == "smb" {
        target.trim_start_matches("\\\\").split('\\').filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" / ")
    } else {
        let secure = if cfg.secure || cfg.host.starts_with("https://") { "https" } else { "http" };
        format!("{secure}://{}", cfg.host.trim().trim_start_matches("http://").trim_start_matches("https://"))
    }
}
// ───────────────────────── 系统命令与盘符 ─────────────────────────

struct CmdOut {
    success: bool,
    code: Option<i32>,
    text: String,
}

fn decode_output(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.trim().to_string(),
        Err(_) => {
            let (s, _, _) = encoding_rs::GB18030.decode(bytes);
            s.trim().to_string()
        }
    }
}

fn run_cmd(program: &str, args: &[String], timeout: Duration) -> Result<CmdOut> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| Error::Other(format!("无法执行 {program}：{e}")))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error::Other(format!("{program} 执行超时（{} 秒），请检查网络或共享地址", timeout.as_secs())));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(Error::Other(format!("等待 {program} 执行结果失败：{e}"))),
        }
    }
    let out = child.wait_with_output().map_err(|e| Error::Other(format!("读取 {program} 输出失败：{e}")))?;
    let mut text = decode_output(&out.stdout);
    let err = decode_output(&out.stderr);
    if !err.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&err);
    }
    Ok(CmdOut { success: out.status.success(), code: out.status.code(), text })
}

#[cfg(windows)]
fn used_drives_mask() -> u32 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
    }
    unsafe { GetLogicalDrives() }
}

#[cfg(not(windows))]
fn used_drives_mask() -> u32 {
    0
}

fn drive_in_use(letter: char) -> bool {
    let idx = letter.to_ascii_uppercase() as u32 - 'A' as u32;
    if cfg!(windows) {
        (used_drives_mask() & (1 << idx)) != 0
    } else {
        Path::new(&format!("{letter}:\\")).exists()
    }
}

fn normalize_drive(input: &str) -> Result<String> {
    let s = input.trim().to_ascii_uppercase();
    let s = s.trim_end_matches('\\');
    let mut chars = s.chars();
    let c = chars.next().ok_or_else(|| Error::Args(format!("无效盘符：{input}")))?;
    let rest = chars.as_str();
    if !c.is_ascii_uppercase() || (rest != "" && rest != ":") {
        return Err(Error::Args(format!("无效盘符：{input}")));
    }
    Ok(format!("{c}:"))
}

fn choose_drive(reserved: &[String], prefer: Option<&str>) -> Result<String> {
    if let Some(d) = prefer.filter(|s| !s.trim().is_empty()) {
        let d = normalize_drive(d)?;
        if !drive_in_use(d.chars().next().unwrap_or('Z')) {
            return Ok(d);
        }
        // 盘符已被占用：可能是上次运行遗留的同一映射，交给调用方先尝试复用；否则明确报错，
        // 避免静默换盘符导致已建立的媒体库路径失效。
        return Err(Error::Other(format!("盘符 {d} 已被占用，请先断开该盘符或修改配置")));
    }
    for c in ('M'..='Z').rev() {
        if !drive_in_use(c) {
            let d = format!("{c}:");
            if !reserved.iter().any(|r| r.eq_ignore_ascii_case(&d)) {
                return Ok(d);
            }
        }
    }
    Err(Error::Other("没有可用的空闲盘符（M:–Z:）".into()))
}

fn root_of(drive: &str) -> String {
    format!("{drive}\\")
}

fn folder_ok(root: &str) -> bool {
    cinebox_db::folder_accessible(root)
}

fn success_output(out: &CmdOut) -> bool {
    out.success
}

fn net_error(out: &CmdOut, protocol: &str) -> String {
    let text = out.text.trim();
    let code_hint = [1326, 1219, 5, 53, 67, 1231, 1232, 1200].iter().find_map(|c| {
        let s = c.to_string();
        text.contains(&s).then_some(*c)
    });
    let hint = match code_hint {
        Some(1326) => "用户名或密码错误",
        Some(1219) => "同一服务器已存在其它账号的连接，请先断开该服务器的旧连接或重启后再试",
        Some(5) => "没有访问权限，请检查账号权限或共享设置",
        Some(53) | Some(67) => "找不到网络路径或共享名，请检查地址、端口和服务是否开启",
        Some(1231) | Some(1232) | Some(1200) => "网络不可达或地址无效",
        None if protocol == "webdav" => "WebDAV 挂载失败，请确认地址、账号密码以及 Windows WebClient 服务已启用；HTTP 地址通常需要在 Windows 中允许基本认证，建议使用 HTTPS",
        _ => "请检查服务器地址、共享名、账号密码以及网络连通性",
    };
    if text.is_empty() {
        format!("{hint}（退出码 {:?}）", out.code)
    } else {
        format!("{hint}\n系统输出：{text}")
    }
}

fn webclient_running() -> bool {
    let out = run_cmd("sc.exe", &["query".into(), "WebClient".into()], Duration::from_secs(8));
    match out {
        Ok(o) => o.text.contains("RUNNING") || o.text.contains("运行"),
        Err(_) => false,
    }
}

fn ensure_webclient(allow_elevate: bool) -> Result<()> {
    if webclient_running() {
        return Ok(());
    }
    if !allow_elevate {
        return Err(Error::Other("Windows WebClient 服务未启动".into()));
    }
    let script = "Start-Process -FilePath 'sc.exe' -ArgumentList 'start','WebClient' -Verb RunAs -WindowStyle Hidden -Wait";
    let out = run_cmd(
        "powershell.exe",
        &["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-Command".into(), script.into()],
        Duration::from_secs(90),
    )?;
    if !out.success {
        return Err(Error::Other(format!(
            "无法启动 Windows WebClient 服务（可能取消了管理员授权或服务被禁用）。WebDAV 需要启用“WebClient”服务：\n{}",
            out.text
        )));
    }
    for _ in 0..10 {
        if webclient_running() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(Error::Other(
        "WebClient 服务仍未运行。请在 Windows“服务”中启用 WebClient，或在“启用或关闭 Windows 功能”中安装 WebDAV 重定向器后重试".into(),
    ))
}

// ───────────────────────── 挂载 / 卸载 ─────────────────────────

fn delete_mapping(drive: &str) -> Result<()> {
    let out = run_cmd("net.exe", &["use".into(), drive.to_string(), "/delete".into(), "/y".into()], Duration::from_secs(15))?;
    // 本来就没有映射时 net use 会报错，这里忽略，让调用方按实际可访问性判断
    let _ = out;
    Ok(())
}

impl RemoteManager {
    fn mount_one(&self, db: &cinebox_db::Db, cfg: &RemoteConfig, allow_elevate: bool) -> Result<MountResult> {
        let _guard = self.op.lock();
        let target = config_target(cfg)?;
        let existing = self.mounted.lock().get(&cfg.id).cloned().or_else(|| cfg.drive.clone());

        // 盘符仍可访问：视为已挂载（例如上次运行留下的映射，或刚挂载完成）
        if let Some(drive) = &existing {
            let root = root_of(drive);
            if folder_ok(&root) {
                self.mounted.lock().insert(cfg.id.clone(), drive.clone());
                return Ok(MountResult {
                    id: cfg.id.clone(),
                    protocol: cfg.protocol.clone(),
                    drive: drive.clone(),
                    root,
                    target,
                });
            }
        }

        if cfg.protocol == "webdav" {
            ensure_webclient(allow_elevate)?;
        }

        let reserved: Vec<String> = {
            let configs = load_configs(db)?;
            configs.into_iter().filter_map(|c| c.drive).chain(self.mounted.lock().values().cloned()).collect()
        };
        // 如果旧盘符不可访问但仍被占用，先尝试删除旧映射再重用（仅限该配置自己保存的盘符）
        if let Some(old) = existing.as_deref() {
            if drive_in_use(old.chars().next().unwrap_or('Z')) {
                delete_mapping(old)?;
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        let drive = choose_drive(&reserved, existing.as_deref())?;
        let root = root_of(&drive);

        let mut net_args: Vec<String> = vec!["use".into(), drive.clone(), target.clone()];
        let username = cfg.username.trim();
        let password = get_password(&cfg.id);
        if !username.is_empty() {
            if let Some(p) = password {
                net_args.push(p);
            }
            net_args.push(format!("/user:{username}"));
        }
        net_args.push("/persistent:no".into());
        let out = run_cmd("net.exe", &net_args, NET_TIMEOUT)?;
        if !success_output(&out) {
            return Err(Error::Other(format!("挂载失败：{}", net_error(&out, &cfg.protocol))));
        }

        // 有些重定向器在 net use 返回后需要一点时间才能枚举目录
        let mut ok = false;
        for _ in 0..8 {
            if folder_ok(&root) {
                ok = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        if !ok {
            let _ = delete_mapping(&drive);
            return Err(Error::Other(format!(
                "挂载命令已执行，但无法读取 {drive}。请检查共享权限或凭据；同一台服务器若已使用其它账号连接，也可能导致访问失败"
            )));
        }

        // 固定盘符：首次挂载后写入配置，保证重启后媒体库路径不变
        if cfg.drive.as_deref() != Some(drive.as_str()) {
            let mut configs = load_configs(db)?;
            if let Some(c) = configs.iter_mut().find(|c| c.id == cfg.id) {
                c.drive = Some(drive.clone());
                save_configs(db, &configs)?;
            }
        }
        self.mounted.lock().insert(cfg.id.clone(), drive.clone());
        Ok(MountResult { id: cfg.id.clone(), protocol: cfg.protocol.clone(), drive, root, target })
    }

    fn unmount_one(&self, cfg: &RemoteConfig, drive_override: Option<&str>) -> Result<()> {
        let _guard = self.op.lock();
        let drive = self
            .mounted
            .lock()
            .remove(&cfg.id)
            .or_else(|| drive_override.map(str::to_string))
            .or_else(|| cfg.drive.clone());
        if let Some(drive) = drive {
            let drive = normalize_drive(&drive)?;
            delete_mapping(&drive)?;
        }
        Ok(())
    }

    fn auto_mount(&self, db: &cinebox_db::Db) -> Result<()> {
        let configs = load_configs(db)?;
        for cfg in configs.iter().filter(|c| c.auto_mount) {
            let Some(drive) = cfg.drive.as_deref() else {
                // 首次连接需要由用户主动触发，自动流程不抢盘符
                continue;
            };
            if folder_ok(&root_of(drive)) {
                self.mounted.lock().insert(cfg.id.clone(), drive.to_string());
                continue;
            }
            let now = Instant::now();
            {
                let mut last = self.last_auto_attempt.lock();
                if last.get(&cfg.id).is_some_and(|t| now.duration_since(*t) < AUTO_RETRY) {
                    continue;
                }
                last.insert(cfg.id.clone(), now);
            }
            if let Err(e) = self.mount_one(db, cfg, false) {
                self.mounted.lock().remove(&cfg.id);
                tracing::warn!(id = %cfg.id, name = %cfg.name, error = %e, "自动挂载网络共享失败");
            }
        }
        Ok(())
    }
}

// ───────────────────────── App 集成 ─────────────────────────

fn view_of(cfg: &RemoteConfig, mounted: &HashMap<String, String>) -> RemoteView {
    let target = config_target(cfg).unwrap_or_default();
    let is_mounted = mounted.contains_key(&cfg.id);
    let drive = mounted.get(&cfg.id).cloned().or_else(|| cfg.drive.clone());
    let root = drive.as_deref().map(root_of);
    RemoteView {
        id: cfg.id.clone(),
        protocol: cfg.protocol.clone(),
        name: normalize_name(cfg, &target),
        host: cfg.host.clone(),
        port: cfg.port,
        path: cfg.path.clone(),
        username: cfg.username.clone(),
        secure: cfg.secure,
        auto_mount: cfg.auto_mount,
        has_password: get_password(&cfg.id).is_some(),
        drive,
        root,
        target,
        mounted: is_mounted,
        accessible: is_mounted,
    }
}

impl App {
    /// 启动网络共享自动重挂线程：启动后立即尝试一次，之后每 60 秒检查断线重连。
    pub(crate) fn start_remote_mounts(self: &std::sync::Arc<Self>) {
        let weak = std::sync::Arc::downgrade(self);
        if let Err(e) = std::thread::Builder::new().name("cinebox-remote".into()).spawn(move || loop {
            let Some(app) = weak.upgrade() else { break };
            match app.remote.auto_mount(&app.db) {
                Ok(()) => {}
                Err(e) => tracing::warn!(error = %e, "自动挂载网络共享失败"),
            }
            drop(app);
            std::thread::sleep(AUTO_RETRY);
        }) {
            tracing::warn!(error = %e, "无法启动网络共享重连线程");
        }
    }

    pub(crate) fn remote_list(&self) -> Result<Vec<RemoteView>> {
        let configs = load_configs(&self.db)?;
        let mounted = self.remote.mounted.lock().clone();
        Ok(configs.iter().map(|c| view_of(c, &mounted)).collect())
    }

    pub(crate) fn remote_save(&self, a: Value) -> Result<RemoteView> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct A {
            id: Option<String>,
            protocol: String,
            #[serde(default)]
            name: String,
            host: String,
            port: Option<u16>,
            #[serde(default)]
            path: String,
            #[serde(default)]
            username: String,
            #[serde(default)]
            password: Option<String>,
            #[serde(default)]
            secure: bool,
            #[serde(default = "default_true")]
            auto_mount: bool,
        }
        fn default_true() -> bool {
            true
        }
        let a = args::<A>(a)?;
        let protocol = a.protocol.trim().to_ascii_lowercase();
        if protocol != "smb" && protocol != "webdav" {
            return Err(Error::Args("仅支持 SMB 和 WebDAV 协议".into()));
        }
        let id = a.id.filter(|s| !s.trim().is_empty()).unwrap_or_else(now_id);
        let mut configs = load_configs(&self.db)?;
        let existing = configs.iter().find(|c| c.id == id).cloned();
        let cfg = RemoteConfig {
            id: id.clone(),
            protocol,
            name: a.name.trim().to_string(),
            host: a.host.trim().to_string(),
            port: a.port,
            path: a.path.trim().to_string(),
            username: a.username.trim().to_string(),
            secure: a.secure || a.host.trim().starts_with("https://"),
            auto_mount: a.auto_mount,
            drive: existing.as_ref().and_then(|c| c.drive.clone()),
        };
        // 校验地址格式
        config_target(&cfg)?;
        if let Some(old) = &existing {
            if old.drive.is_some() || self.remote.mounted.lock().contains_key(&id) {
                let _ = self.remote.unmount_one(old, None);
            }
            configs.retain(|c| c.id != id);
        }
        if let Some(p) = a.password.as_deref().filter(|p| !p.is_empty()) {
            set_password(&id, Some(p))?;
        }
        configs.push(cfg.clone());
        save_configs(&self.db, &configs)?;
        let mounted = self.remote.mounted.lock().clone();
        Ok(view_of(&cfg, &mounted))
    }

    pub(crate) fn remote_remove(&self, a: Value) -> Result<()> {
        #[derive(Deserialize)]
        struct A {
            id: String,
        }
        let A { id } = args(a)?;
        let configs = load_configs(&self.db)?;
        let Some(cfg) = configs.iter().find(|c| c.id == id).cloned() else {
            return Err(Error::Args("网络共享不存在".into()));
        };
        // 先断开映射，避免远端仍占用凭据会话
        let _ = self.remote.unmount_one(&cfg, None);
        let _ = set_password(&id, None);
        let next: Vec<RemoteConfig> = configs.into_iter().filter(|c| c.id != id).collect();
        save_configs(&self.db, &next)?;
        let _ = self.check_library_disks();
        Ok(())
    }

    pub(crate) fn remote_mount(&self, a: Value) -> Result<MountResult> {
        #[derive(Deserialize)]
        struct A {
            id: String,
        }
        let A { id } = args(a)?;
        let configs = load_configs(&self.db)?;
        let cfg = configs.iter().find(|c| c.id == id).cloned().ok_or_else(|| Error::Args("网络共享不存在".into()))?;
        let res = self.remote.mount_one(&self.db, &cfg, true)?;
        // 更新前端列表里的盘符/挂载状态，并让磁盘巡检尽快把离线影片恢复在线
        let _ = self.check_library_disks();
        Ok(res)
    }

    pub(crate) fn remote_unmount(&self, a: Value) -> Result<()> {
        #[derive(Deserialize)]
        struct A {
            id: String,
        }
        let A { id } = args(a)?;
        let configs = load_configs(&self.db)?;
        let cfg = configs.iter().find(|c| c.id == id).cloned().ok_or_else(|| Error::Args("网络共享不存在".into()))?;
        self.remote.unmount_one(&cfg, None)?;
        let _ = self.check_library_disks();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smb_targets() {
        assert_eq!(smb_target("192.168.1.10", None, "movies").unwrap(), r"\\192.168.1.10\movies");
        assert_eq!(smb_target("192.168.1.10", None, "movies/4K").unwrap(), r"\\192.168.1.10\movies\4K");
        assert_eq!(smb_target(r"\\192.168.1.10\movies", None, "").unwrap(), r"\\192.168.1.10\movies");
        assert_eq!(smb_target(r"\\192.168.1.10\movies", None, "movies").unwrap(), r"\\192.168.1.10\movies");
        assert_eq!(smb_target(r"\\192.168.1.10\movies", None, "4K").unwrap(), r"\\192.168.1.10\movies\4K");
        assert_eq!(smb_target("smb://nas/share/子目录", None, "").unwrap(), r"\\nas\share\子目录");
        assert!(smb_target("192.168.1.10", None, "").is_err());
        assert!(smb_target("nas", Some(139), "movies").is_err());
    }

    #[test]
    fn webdav_targets() {
        assert_eq!(
            webdav_target("https://nas.local:5006", None, "/dav/movies", false).unwrap(),
            r"\\nas.local@SSL@5006\DavWWWRoot\dav\movies"
        );
        assert_eq!(
            webdav_target("https://nas.local", None, "dav", true).unwrap(),
            r"\\nas.local@SSL\DavWWWRoot\dav"
        );
        assert_eq!(
            webdav_target("http://nas.local:5005", None, "/dav/", false).unwrap(),
            r"\\nas.local@5005\DavWWWRoot\dav"
        );
        assert_eq!(
            webdav_target("nas.local", Some(80), "", false).unwrap(),
            r"\\nas.local\DavWWWRoot"
        );
        assert_eq!(
            webdav_target("https://nas.local/dav", None, "movies", true).unwrap(),
            r"\\nas.local@SSL\DavWWWRoot\dav\movies"
        );
        assert!(webdav_target("", None, "", true).is_err());
    }
}
