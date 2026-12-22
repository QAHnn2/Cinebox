//! BitLocker 自动解锁工具。
//!
//! - 配置（每个盘符是否自动解锁）保存在数据库 setting 表的 `bitlocker` 键；
//! - 解锁密码保存在 Windows 凭据管理器（keyring），不会写入数据库或日志；
//! - 系统巡检（[`crate::disk::App::check_library_disks`] 每 5 秒）发现已配置自动解锁的磁盘
//!   处于锁定状态时，记录到待解锁列表并通知前端；必须由用户确认后才调用
//!   `manage-bde -unlock`，并通过 UAC 提权（Windows 会弹出权限确认）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use cinebox_db::folder_accessible;
use crate::{args, App, Error, Result};

const KEYRING_SERVICE: &str = "Cinebox";
const SETTING_KEY: &str = "bitlocker";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct DriveConfig {
    auto_unlock: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    drives: BTreeMap<String, DriveConfig>,
}

#[derive(Default)]
pub(crate) struct BitLockerManager {
    state: Mutex<PendingState>,
    unlocking: AtomicBool,
}

#[derive(Default)]
struct PendingState {
    /// 当前锁定的、已开启自动解锁、未被用户暂时忽略的磁盘
    pending: BTreeSet<String>,
    /// 用户点击「暂不解锁」后暂时忽略的磁盘；磁盘解锁后自动清除
    suppressed: BTreeSet<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiskInfo {
    /// 盘符，如 "K:"
    drive: String,
    /// 根路径，如 "K:\\"
    root: String,
    label: String,
    filesystem: Option<String>,
    drive_type: String,
    accessible: bool,
    locked: bool,
    total_bytes: Option<u64>,
    free_bytes: Option<u64>,
    configured: bool,
    auto_unlock: bool,
    has_password: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UnlockDriveResult {
    drive: String,
    ok: bool,
    message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UnlockOutcome {
    results: Vec<UnlockDriveResult>,
    unlocked: Vec<String>,
    failed: Vec<UnlockDriveResult>,
}

// ───────────────────────── 盘符与凭据 ─────────────────────────

fn normalize_drive(input: &str) -> Result<String> {
    let s = input.trim().to_ascii_uppercase();
    let s = s.strip_suffix('\\').unwrap_or(&s);
    let bytes = s.as_bytes();
    let letter = match bytes {
        [c] if c.is_ascii_uppercase() => *c as char,
        [c, b':'] if c.is_ascii_uppercase() => *c as char,
        _ => return Err(Error::Args(format!("无效的磁盘盘符：{input}"))),
    };
    Ok(format!("{letter}:"))
}

fn drive_root(drive: &str) -> String {
    format!("{drive}\\")
}

fn keyring_entry(drive: &str) -> std::result::Result<keyring::Entry, keyring::Error> {
    let name = format!("bitlocker-{}", drive.trim_end_matches(':'));
    keyring::Entry::new(KEYRING_SERVICE, &name)
}

fn get_drive_password(drive: &str) -> Option<String> {
    keyring_entry(drive).ok()?.get_password().ok().filter(|p| !p.is_empty())
}

fn set_drive_password(drive: &str, value: Option<&str>) -> Result<()> {
    let e = keyring_entry(drive).map_err(|e| Error::Other(format!("无法访问 Windows 凭据管理器：{e}")))?;
    match value {
        Some(p) => e.set_password(p).map_err(|e| Error::Other(format!("保存密码到 Windows 凭据管理器失败：{e}")))?,
        None => match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(Error::Other(format!("从 Windows 凭据管理器删除密码失败：{e}"))),
        },
    }
    Ok(())
}

fn load_settings(db: &cinebox_db::Db) -> Result<Settings> {
    Ok(db.setting::<Settings>(SETTING_KEY)?.unwrap_or_default())
}

fn save_settings(db: &cinebox_db::Db, settings: &Settings) -> Result<()> {
    db.set_setting(SETTING_KEY, settings)?;
    Ok(())
}

// ───────────────────────── 磁盘状态（Windows） ─────────────────────────

#[cfg(windows)]
mod win {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(lp_root_path_name: *const u16) -> u32;
        fn GetVolumeInformationW(
            lp_root_path_name: *const u16,
            lp_volume_name_buffer: *mut u16,
            n_volume_name_size: u32,
            lp_volume_serial_number: *mut u32,
            lp_maximum_component_length: *mut u32,
            lp_file_system_flags: *mut u32,
            lp_file_system_name_buffer: *mut u16,
            n_file_system_name_size: u32,
        ) -> i32;
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn drive_type(root: &str) -> u32 {
        let w = wide(root);
        unsafe { GetDriveTypeW(w.as_ptr()) }
    }

    fn from_wide(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    pub fn volume_info(root: &str) -> (String, Option<String>) {
        let w = wide(root);
        let mut vol = vec![0u16; 261];
        let mut fs = vec![0u16; 261];
        let ok = unsafe {
            GetVolumeInformationW(
                w.as_ptr(),
                vol.as_mut_ptr(),
                vol.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        if ok == 0 {
            (String::new(), None)
        } else {
            let label = from_wide(&vol);
            let fs = from_wide(&fs);
            (label, (!fs.is_empty()).then_some(fs))
        }
    }

    pub fn free_space(root: &str) -> Option<(u64, u64)> {
        let w = wide(root);
        let (mut available, mut total, mut total_free) = (0u64, 0u64, 0u64);
        let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut available, &mut total, &mut total_free) };
        if ok == 0 || total == 0 {
            None
        } else {
            Some((total, available))
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub fn drive_type(_root: &str) -> u32 {
        1
    }
    pub fn volume_info(_root: &str) -> (String, Option<String>) {
        (String::new(), None)
    }
    pub fn free_space(_root: &str) -> Option<(u64, u64)> {
        None
    }
}

/// 盘符存在且是本地/可移动磁盘，但当前不可访问（典型情况：BitLocker 已锁定）。
fn is_drive_locked(drive: &str) -> bool {
    let root = drive_root(drive);
    let t = win::drive_type(&root);
    if t != 2 && t != 3 {
        return false;
    }
    !folder_accessible(&root)
}

fn disk_infos(cfg: &Settings) -> Vec<DiskInfo> {
    let mut out = Vec::new();
    for letter in b'A'..=b'Z' {
        let drive = format!("{}:", letter as char);
        let root = drive_root(&drive);
        let t = win::drive_type(&root);
        if t != 2 && t != 3 {
            continue;
        }
        let accessible = folder_accessible(&root);
        let (label, filesystem) = win::volume_info(&root);
        let (total_bytes, free_bytes) = match win::free_space(&root) {
            Some((total, free)) => (Some(total), Some(free)),
            None => (None, None),
        };
        let (configured, auto_unlock) = cfg
            .drives
            .get(&drive)
            .map(|c| (true, c.auto_unlock))
            .unwrap_or((false, false));
        out.push(DiskInfo {
            drive: drive.clone(),
            root,
            label,
            filesystem,
            drive_type: if t == 2 { "removable".into() } else { "fixed".into() },
            accessible,
            locked: !accessible,
            total_bytes,
            free_bytes,
            configured,
            auto_unlock,
            has_password: get_drive_password(&drive).is_some(),
        });
    }
    out
}

// ───────────────────────── 待解锁状态与巡检 ─────────────────────────

impl BitLockerManager {
    fn clear_suppressed(&self, drive: &str) {
        self.state.lock().suppressed.remove(drive);
    }

    fn suppress(&self, drives: &[String]) {
        let mut s = self.state.lock();
        for d in drives {
            s.suppressed.insert(d.clone());
            s.pending.remove(d);
        }
    }
}

impl App {
    /// 重新计算锁定的自动解锁磁盘，并记录到待解锁列表。
    /// `notify` 为 true 且列表变化时通过 `bitlocker:unlock-required` 通知前端。
    fn update_bitlocker_pending(&self, notify: bool) -> Result<Vec<String>> {
        let cfg = load_settings(&self.db)?;
        let mut current = BTreeSet::new();
        for (drive, c) in &cfg.drives {
            if c.auto_unlock && get_drive_password(drive).is_some() && is_drive_locked(drive) {
                current.insert(drive.clone());
            }
        }
        let (pending, changed) = {
            let mut st = self.bitlocker.state.lock();
            // 磁盘已经解锁（或移除）后清除暂不提醒记录，下次再锁定时会重新提醒
            st.suppressed.retain(|d| current.contains(d));
            let pending: BTreeSet<String> = current.difference(&st.suppressed).cloned().collect();
            let changed = pending != st.pending;
            st.pending = pending.clone();
            (pending, changed)
        };
        let drives: Vec<String> = pending.into_iter().collect();
        if notify && changed {
            self.jobs.emit_event("bitlocker:unlock-required", json!({ "drives": drives }));
        }
        Ok(drives)
    }

    /// 系统巡检调用：检查所有配置了自动解锁的磁盘是否已锁。
    pub(crate) fn check_bitlocker_pending(&self) -> Result<()> {
        self.update_bitlocker_pending(true)?;
        Ok(())
    }

    pub(crate) fn bitlocker_pending(&self) -> Result<Value> {
        let drives = self.update_bitlocker_pending(false)?;
        Ok(json!({ "drives": drives }))
    }

    pub(crate) fn bitlocker_disks(&self) -> Result<Value> {
        // 打开 BitLocker 工具时会每 5 秒刷新磁盘列表，顺手执行一次媒体库巡检：
        // 即使后台巡检线程恰好阻塞在移动硬盘 I/O 上，也能在这里把已恢复的磁盘及时恢复在线。
        if let Err(e) = self.check_library_disks() {
            tracing::warn!(error = %e, "BitLocker 磁盘列表刷新时检查媒体库状态失败");
        }
        let cfg = load_settings(&self.db)?;
        let disks = disk_infos(&cfg);
        Ok(json!({ "disks": disks, "supported": cfg!(windows) }))
    }

    pub(crate) fn bitlocker_save(&self, a: Value) -> Result<Value> {
        #[derive(Deserialize, Default)]
        #[serde(rename_all = "camelCase", default)]
        struct A {
            drive: String,
            auto_unlock: bool,
            password: Option<String>,
            clear_password: bool,
        }
        let A { drive, auto_unlock, password, clear_password } = args(a)?;
        let drive = normalize_drive(&drive)?;
        ensure_drive_exists(&drive)?;

        let existing_password = get_drive_password(&drive).is_some();
        let new_password = password.filter(|p| !p.is_empty());
        if new_password.as_deref().is_some_and(|p| p.contains('\0')) {
            return Err(Error::Args("密码包含无效字符".into()));
        }
        let has_password_after = if clear_password {
            false
        } else if new_password.is_some() {
            true
        } else {
            existing_password
        };
        if auto_unlock && !has_password_after {
            return Err(Error::Other(format!("请先为磁盘 {drive} 配置解锁密码，再开启自动解锁")));
        }

        if clear_password {
            set_drive_password(&drive, None)?;
        } else if let Some(p) = new_password.as_deref() {
            set_drive_password(&drive, Some(p))?;
        }

        let mut cfg = load_settings(&self.db)?;
        if !auto_unlock && !has_password_after {
            cfg.drives.remove(&drive);
        } else {
            cfg.drives.insert(drive.clone(), DriveConfig { auto_unlock });
        }
        save_settings(&self.db, &cfg)?;
        // 修改配置后允许重新提醒该磁盘（特别是刚开启自动解锁且磁盘已锁）
        self.bitlocker.clear_suppressed(&drive);
        self.update_bitlocker_pending(true)?;
        Ok(json!({ "saved": true, "drive": drive }))
    }

    pub(crate) fn bitlocker_delete(&self, a: Value) -> Result<Value> {
        #[derive(Deserialize)]
        struct A {
            drive: String,
        }
        let A { drive } = args(a)?;
        let drive = normalize_drive(&drive)?;
        let mut cfg = load_settings(&self.db)?;
        cfg.drives.remove(&drive);
        save_settings(&self.db, &cfg)?;
        set_drive_password(&drive, None)?;
        self.bitlocker.clear_suppressed(&drive);
        self.update_bitlocker_pending(true)?;
        Ok(json!({ "deleted": true, "drive": drive }))
    }

    pub(crate) fn bitlocker_dismiss(&self, a: Value) -> Result<Value> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct A {
            drives: Option<Vec<String>>,
        }
        let A { drives } = args(a)?;
        let list: Vec<String> = match drives {
            Some(list) => list
                .iter()
                .filter_map(|d| normalize_drive(d).ok())
                .collect(),
            None => self.bitlocker.state.lock().pending.iter().cloned().collect(),
        };
        self.bitlocker.suppress(&list);
        Ok(json!({ "dismissed": list }))
    }

    pub(crate) fn bitlocker_unlock(&self, a: Value) -> Result<Value> {
        #[derive(Deserialize, Default)]
        #[serde(rename_all = "camelCase", default)]
        struct A {
            drive: Option<String>,
            drives: Option<Vec<String>>,
        }
        let A { drive, drives } = args(a)?;
        let raw: Vec<String> = match (drive, drives) {
            (Some(d), _) => vec![d],
            (None, Some(list)) => list,
            (None, None) => Vec::new(),
        };
        let mut seen = BTreeSet::new();
        let mut list = Vec::new();
        for d in raw {
            let d = normalize_drive(&d)?;
            if seen.insert(d.clone()) {
                list.push(d);
            }
        }
        if list.is_empty() {
            return Err(Error::Args("请选择要解锁的磁盘".into()));
        }
        if self.bitlocker.unlocking.swap(true, Ordering::SeqCst) {
            return Err(Error::Other("正在等待另一个解锁操作完成，请先处理系统权限确认窗口".into()));
        }
        let result = self.unlock_drives_inner(&list);
        self.bitlocker.unlocking.store(false, Ordering::SeqCst);
        result
    }

    fn unlock_drives_inner(&self, drives: &[String]) -> Result<Value> {
        // 仅处理当前确实处于锁定状态的磁盘；已经可以访问的直接算成功
        let mut to_unlock = Vec::new();
        let mut already: Vec<UnlockDriveResult> = Vec::new();
        for drive in drives {
            if is_drive_locked(drive) {
                to_unlock.push(drive.clone());
            } else {
                already.push(UnlockDriveResult {
                    drive: drive.clone(),
                    ok: true,
                    message: "磁盘已处于解锁状态".into(),
                });
            }
        }
        if to_unlock.is_empty() {
            // 磁盘可能已经在 Windows 或资源管理器里解锁，但媒体库仍被标记为离线；
            // 这里也刷新一次在线状态，避免「磁盘明明已解锁，影片却一直离线」。
            if let Err(e) = self.check_library_disks() {
                tracing::warn!(error = %e, "解锁后刷新媒体库状态失败");
            }
            let outcome = UnlockOutcome {
                results: already.clone(),
                unlocked: drives.to_vec(),
                failed: Vec::new(),
            };
            return Ok(json!(outcome));
        }

        let mut pairs: Vec<(String, String)> = Vec::new();
        for drive in &to_unlock {
            let Some(password) = get_drive_password(drive) else {
                return Err(Error::Other(format!("磁盘 {drive} 尚未配置解锁密码，请先在 BitLocker 自动解锁工具中配置")));
            };
            pairs.push((drive.clone(), password));
        }

        let results = match run_elevated_unlock(&pairs) {
            Ok(r) => r,
            Err(e) => {
                // 即使用户取消了 UAC 或解锁进程异常，也刷新一次媒体库状态
                if let Err(e2) = self.check_library_disks() {
                    tracing::warn!(error = %e2, "解锁失败后刷新媒体库状态失败");
                }
                return Err(e);
            }
        };
        // 等待卷挂载完成（最多 15 秒，移动硬盘重新挂载可能比固定盘慢）
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let all_ready = results
                .iter()
                .filter(|r| r.code == 0)
                .all(|r| !is_drive_locked(&r.drive));
            if all_ready || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }

        let mut out: Vec<UnlockDriveResult> = already;
        for r in results {
            // 以磁盘实际是否可访问为准：用户可能在 UAC 期间已在资源管理器里解锁，
            // 或 Windows 自动解锁已经生效，此时 WMI 可能返回错误码（如卷已解锁），
            // 不应误报「解锁失败」。
            let accessible = !is_drive_locked(&r.drive) && folder_accessible(&drive_root(&r.drive));
            let ok = accessible;
            let mut message = if ok {
                "解锁成功".to_string()
            } else if r.code == 0 {
                let detail = r.output.trim();
                if detail.is_empty() {
                    "命令已执行，但磁盘仍不可访问（可能仍在挂载，稍后会自动重试）".to_string()
                } else {
                    format!("命令已执行，但磁盘仍不可访问：{detail}")
                }
            } else {
                let detail = r.output.trim();
                let code_hex = if r.code > 0 { format!("0x{:08X}", r.code as u32) } else { r.code.to_string() };
                let hint = unlock_error_hint(r.code);
                match (hint, detail.is_empty()) {
                    (Some(h), true) => format!("解锁失败（{h}，错误码 {code_hex}）"),
                    (Some(h), false) => format!("解锁失败（{h}，错误码 {code_hex}）：{detail}"),
                    (None, false) if r.code < 0 => format!("解锁失败：{detail}"),
                    (None, false) => format!("解锁失败（错误码 {code_hex}）：{detail}"),
                    (None, true) => format!("解锁失败（错误码 {code_hex}）"),
                }
            };
            if message.len() > 400 {
                message = format!("{}…", message.chars().take(240).collect::<String>());
            }
            out.push(UnlockDriveResult { drive: r.drive, ok, message });
        }

        let unlocked: Vec<String> = out.iter().filter(|r| r.ok).map(|r| r.drive.clone()).collect();
        let failed: Vec<UnlockDriveResult> = out.iter().filter(|r| !r.ok).cloned().collect();
        // 刷新在线状态与待解锁列表；解锁成功的磁盘会自动恢复离线影片并触发扫描
        if let Err(e) = self.check_library_disks() {
            tracing::warn!(error = %e, "解锁后刷新媒体库状态失败");
        }
        Ok(json!(UnlockOutcome { results: out, unlocked, failed }))
    }
}

fn ensure_drive_exists(drive: &str) -> Result<()> {
    let root = drive_root(drive);
    let t = win::drive_type(&root);
    if t != 2 && t != 3 {
        return Err(Error::Args(format!("找不到磁盘 {drive}")));
    }
    Ok(())
}

// ───────────────────────── 提权解锁进程 ─────────────────────────

fn unlock_error_hint(code: i64) -> Option<&'static str> {
    match code as u32 {
        0x8031_0027 => Some("密码错误或凭据不正确"),
        0x8031_0008 => Some("该磁盘未启用 BitLocker"),
        0x8031_0033 => Some("该磁盘没有匹配的密码保护器"),
        _ => None,
    }
}

struct ManageBdeResult {
    drive: String,
    code: i64,
    output: String,
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// 生成提权执行的 PowerShell 脚本内容（单独拆分便于测试转义）。
/// 通过 BitLocker 的 WMI 提供程序 `Win32_EncryptableVolume.UnlockWithPassphrase` 解锁：
/// `manage-bde -unlock -Password` 只会交互式提示输入密码，不接受命令行密码参数。
fn build_unlock_script(pairs: &[(String, String)], result_path: &Path) -> String {
    let mut s = String::from(
        "$ErrorActionPreference = 'Continue'\n\
         try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}\n\
         $namespace = 'root\\CIMV2\\Security\\MicrosoftVolumeEncryption'\n\
         $vols = @()\n\
         $queryError = ''\n\
         try {\n\
           $vols = @(Get-WmiObject -Namespace $namespace -Class Win32_EncryptableVolume -ErrorAction Stop)\n\
         } catch {\n\
           $queryError = $_.Exception.Message\n\
         }\n\
         $results = @()\n",
    );
    for (drive, password) in pairs {
        s.push_str(&format!(
            "$drive = {drive}\n\
             $pw = {pw}\n\
             $code = 0\n\
             $out = ''\n\
             try {{\n\
               $vol = $null\n\
               foreach ($v in $vols) {{ if ($v.DriveLetter -eq $drive) {{ $vol = $v; break }} }}\n\
               if ($null -eq $vol) {{\n\
                 $code = -1\n\
                 if ($queryError -ne '') {{ $out = '无法访问 BitLocker 服务：' + $queryError }} else {{ $out = '未找到该盘符对应的 BitLocker 卷（可能不是 BitLocker 加密磁盘）' }}\n\
               }} else {{\n\
                 $r = $vol.UnlockWithPassphrase($pw)\n\
                 if ($null -ne $r -and $null -ne $r.ReturnValue) {{ $code = [int64]$r.ReturnValue }} else {{ $code = -1; $out = 'BitLocker 解锁方法未返回结果' }}\n\
               }}\n\
             }} catch {{\n\
               $code = -1\n\
               $out = $_.Exception.Message\n\
             }}\n\
             $results += [pscustomobject]@{{ drive = $drive; code = [int64]$code; output = [string]$out }}\n",
            drive = ps_quote(drive),
            pw = ps_quote(password),
        ));
    }
    s.push_str(&format!(
        "$json = ConvertTo-Json -InputObject @($results) -Compress -Depth 4\n\
         [System.IO.File]::WriteAllText({result}, $json, (New-Object System.Text.UTF8Encoding($false)))\n\
         exit 0\n",
        result = ps_quote(&result_path.to_string_lossy()),
    ));
    s
}

fn build_wrapper_script(inner: &Path, result: &Path) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         $script = {script}\n\
         $result = {result}\n\
         try {{\n\
           $ps = \"$env:SystemRoot\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\"\n\
           $argLine = '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"' + $script + '\"'\n\
           $p = Start-Process -FilePath $ps -ArgumentList $argLine -Verb RunAs -Wait -PassThru\n\
           exit $p.ExitCode\n\
         }} catch {{\n\
           try {{ [System.IO.File]::WriteAllText($result, 'CANCELLED|' + $_.Exception.Message, [System.Text.Encoding]::UTF8) }} catch {{}}\n\
           exit 1223\n\
         }}\n",
        script = ps_quote(&inner.to_string_lossy()),
        result = ps_quote(&result.to_string_lossy()),
    )
}

fn parse_unlock_results(raw: &str, passwords: &[String]) -> Result<Vec<ManageBdeResult>> {
    let text = raw.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(Error::Other("解锁进程没有返回结果".into()));
    }
    let value: Value = serde_json::from_str(text).map_err(|e| Error::Other(format!("解析解锁结果失败：{e}")))?;
    let items = match value {
        Value::Array(a) => a,
        Value::Object(_) => vec![value],
        _ => return Err(Error::Other("解锁结果格式异常".into())),
    };
    let mut out = Vec::new();
    for item in items {
        let drive = item.get("drive").and_then(Value::as_str).unwrap_or("").to_string();
        let code = item.get("code").and_then(Value::as_i64).unwrap_or(-1);
        let mut output = item.get("output").and_then(Value::as_str).unwrap_or("").trim().to_string();
        for p in passwords {
            if !p.is_empty() {
                output = output.replace(p, "***");
            }
        }
        out.push(ManageBdeResult { drive, code, output });
    }
    Ok(out)
}

fn powershell_exe() -> std::path::PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let p = Path::new(&root).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    if p.is_file() {
        p
    } else {
        std::path::PathBuf::from("powershell.exe")
    }
}

/// Windows PowerShell 5.1 会按系统 ANSI 代码页读取无 BOM 的脚本，写入 UTF-8 BOM 才能正确传递中文密码。
fn write_ps1(path: &Path, text: &str) -> Result<()> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(text.as_bytes());
    std::fs::write(path, bytes)?;
    Ok(())
}

fn run_elevated_unlock(pairs: &[(String, String)]) -> Result<Vec<ManageBdeResult>> {
    let dir = std::env::temp_dir().join(format!("cinebox-bitlocker-{}-{}", std::process::id(), cinebox_db::now_ms()));
    std::fs::create_dir_all(&dir)?;
    let inner = dir.join("unlock.ps1");
    let wrapper = dir.join("run.ps1");
    let result = dir.join("result.json");
    let run = || -> Result<Vec<ManageBdeResult>> {
        write_ps1(&inner, &build_unlock_script(pairs, &result))?;
        write_ps1(&wrapper, &build_wrapper_script(&inner, &result))?;

        let mut child = std::process::Command::new(powershell_exe())
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&wrapper)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let started = Instant::now();
        let status = loop {
            if let Some(st) = child.try_wait()? {
                break st;
            }
            if started.elapsed() > Duration::from_secs(180) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Other("等待 Windows 权限确认或解锁超时，已取消".into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        };

        let raw = std::fs::read_to_string(&result).unwrap_or_default();
        let text = raw.trim_start_matches('\u{feff}');
        if status.code() == Some(1223) || text.starts_with("CANCELLED|") {
            let detail = text.strip_prefix("CANCELLED|").unwrap_or("").trim();
            return Err(Error::Other(if detail.is_empty() {
                "已取消 Windows 权限确认，磁盘未解锁".into()
            } else {
                format!("已取消 Windows 权限确认（{detail}），磁盘未解锁")
            }));
        }
        if text.trim().is_empty() {
            return Err(Error::Other(format!(
                "解锁进程未返回结果（退出码 {}）",
                status.code().map(|c| c.to_string()).unwrap_or_else(|| "未知".into())
            )));
        }
        parse_unlock_results(text, &pairs.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>())
    };
    let out = run();
    let _ = std::fs::remove_dir_all(&dir);
    out
}

// 让 disk.rs 的巡检可以使用待解锁检查；这里仅保留测试
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_drive_and_extracts_library_drive() {
        assert_eq!(normalize_drive("k").unwrap(), "K:");
        assert_eq!(normalize_drive(" k: ").unwrap(), "K:");
        assert_eq!(normalize_drive("K:\\").unwrap(), "K:");
        assert!(normalize_drive("KK").is_err());
    }

    #[test]
    fn powershell_quotes_and_script_escape() {
        assert_eq!(ps_quote("a'b"), "'a''b'");
        let script = build_unlock_script(&[("K:".into(), "p'a ss".into())], Path::new(r"C:\tmp\result.json"));
        assert!(script.contains("$vol.UnlockWithPassphrase($pw)"));
        assert!(script.contains("$drive = 'K:'"));
        assert!(script.contains("$pw = 'p''a ss'"));
        assert!(!script.contains("manage-bde"));
        assert!(!script.contains("p'a ss'"));
        assert!(script.contains(r"C:\tmp\result.json"));
    }

    #[test]
    fn parses_and_sanitizes_unlock_results() {
        let raw = "\u{feff}[{\"drive\":\"K:\",\"code\":2150694951,\"output\":\"bad password secret123\"}]";
        let r = parse_unlock_results(raw, &["secret123".into()]).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].drive, "K:");
        assert_eq!(r[0].code, 2150694951);
        assert_eq!(unlock_error_hint(r[0].code), Some("密码错误或凭据不正确"));
        assert!(!r[0].output.contains("secret123"));
        assert!(r[0].output.contains("***"));
    }
}