//! 调用外部播放器、在资源管理器中显示文件。

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSettings {
    /// builtin：内置 VLC 播放器；system：系统默认程序；custom：指定播放器
    pub kind: String,
    /// 自定义播放器可执行文件，如 C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe
    pub path: Option<String>,
    /// 参数模板，`{files}` 替换为全部文件（分段影片多个），`{file}` 替换为第一个
    pub args: Option<String>,
    /// 内置 VLC 播放器目录或 vlc.exe 路径；留空自动探测常见安装位置
    #[serde(default)]
    pub vlc_path: Option<String>,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self { kind: "system".into(), path: None, args: None, vlc_path: None }
    }
}

impl PlayerSettings {
    pub fn label(&self) -> String {
        match (self.kind.as_str(), &self.path) {
            ("builtin", _) => "vlc".into(),
            ("custom", Some(p)) => Path::new(p).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_else(|| "custom".into()),
            _ => "system".into(),
        }
    }
}

/// 按空白拆分参数模板，双引号内的空白保留
fn split_args(t: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in t.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn play(settings: &PlayerSettings, files: &[String], start_ms: Option<i64>) -> std::io::Result<()> {
    let Some(first) = files.first() else {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "没有可播放的文件"));
    };
    if settings.kind == "custom" {
        if let Some(exe) = settings.path.as_deref().filter(|p| !p.is_empty()) {
            let template = settings.args.clone().unwrap_or_else(|| "{files}".into());
            let mut args = Vec::new();
            for a in split_args(&template) {
                match a.as_str() {
                    "{files}" => args.extend(files.iter().cloned()),
                    "{file}" => args.push(first.clone()),
                    _ => args.push(a.replace("{file}", first)),
                }
            }
            // 指定播放器是 VLC 时，支持从高光时刻开始播放
            if let Some(ms) = start_ms.filter(|m| *m > 0) {
                let is_vlc = Path::new(exe)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase().contains("vlc"))
                    .unwrap_or(false);
                if is_vlc {
                    args.insert(0, format!("--start-time={:.3}", ms as f64 / 1000.0));
                }
            }
            Command::new(exe).args(args).spawn()?;
            return Ok(());
        }
    }
    open_with_default(first)
}

/// 用系统默认程序打开。参数直接传给程序，不经过 shell，路径里的特殊字符不会被解释。
pub fn open_with_default(path: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        Command::new("explorer.exe").arg(path).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(path).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

/// 在资源管理器中显示并选中文件；传入目录则打开目录
pub fn reveal(path: &str) -> std::io::Result<()> {
    let p = Path::new(path);
    #[cfg(windows)]
    {
        if p.is_dir() {
            Command::new("explorer.exe").arg(path).spawn()?;
        } else {
            // /select, 与路径必须是同一个参数
            Command::new("explorer.exe").arg(format!("/select,{path}")).spawn()?;
        }
    }
    #[cfg(not(windows))]
    {
        let target = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
        open_with_default(&target.to_string_lossy())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn args() {
        assert_eq!(super::split_args(r#"/new "{file}" --x"#), vec!["/new", "{file}", "--x"]);
        assert_eq!(super::split_args(r#""a b" c"#), vec!["a b", "c"]);
    }
}
