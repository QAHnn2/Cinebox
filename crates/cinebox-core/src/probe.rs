//! 调用 ffprobe 读取视频技术信息（时长、编码、分辨率、HDR、音轨、字幕轨）。
//!
//! ffprobe 是外部程序，不随应用打包（体积与许可证考虑）。查找顺序：
//! 设置里指定的路径 → 常见安装位置（C:\ffmpeg、%USERPROFILE%\ffmpeg 等） → PATH。
//! 找不到时跳过，不影响其他功能。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use cinebox_db::{ProbeResult, StreamIn};
use serde_json::Value;

const TIMEOUT: Duration = Duration::from_secs(20);

fn find_in(dir: &Path, depth: usize) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let direct = dir.join(exe);
    if direct.is_file() {
        return Some(direct);
    }
    if depth == 0 {
        return None;
    }
    std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_dir()).find_map(|e| find_in(&e.path(), depth - 1))
}

/// 找到可用的 ffprobe
pub fn locate(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = configured.filter(|p| !p.trim().is_empty()) {
        let p = PathBuf::from(p.trim());
        return p.is_file().then_some(p);
    }
    consider_candidates()
}

fn default_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from(r"C:\ffmpeg"), PathBuf::from(r"C:\Program Files\ffmpeg")];
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        // 用户手动解压到用户目录（如 %USERPROFILE%\ffmpeg\bin）以及 scoop 的 shim 目录
        dirs.push(home.join("ffmpeg"));
        dirs.push(home.join("scoop").join("shims"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        // winget 安装的便携包会在 Links 下生成 shim；也有安装到 Programs\ffmpeg 的情况
        dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
        dirs.push(local.join("Programs").join("ffmpeg"));
    }
    if let Some(program_data) = std::env::var_os("ProgramData") {
        dirs.push(PathBuf::from(program_data).join("chocolatey").join("bin"));
    }
    dirs
}

fn consider_candidates() -> Option<PathBuf> {
    for base in default_dirs() {
        if let Some(p) = find_in(&base, 3) {
            return Some(p);
        }
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).find_map(|d| find_in(&d, 0)))
}

/// ffmpeg 与 ffprobe 在同一目录（截图用）
pub fn locate_ffmpeg(configured_ffprobe: Option<&str>) -> Option<PathBuf> {
    let probe = locate(configured_ffprobe)?;
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let p = probe.parent()?.join(exe);
    p.is_file().then_some(p)
}

/// 截取一帧（JPEG，最宽 1280）。-ss 放在 -i 之前用关键帧快速定位
pub fn frame(ffmpeg: &Path, file: &Path, at_ms: i64) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-ss"])
        .arg(format!("{:.3}", at_ms as f64 / 1000.0))
        .arg("-i")
        .arg(file)
        .args(["-frames:v", "1", "-vf", "scale='min(1280,iw)':-2", "-q:v", "3", "-f", "image2pipe", "-c:v", "mjpeg", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("无法启动 ffmpeg：{e}"))?;
    if !out.status.success() || out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().next().unwrap_or("无法从视频截图").to_string());
    }
    Ok(out.stdout)
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(str::to_string).filter(|x| !x.is_empty())
}

fn n(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_str().and_then(|s| s.parse::<f64>().ok()).map(|f| f as i64)))
}

/// "24000/1001" → 23.976
fn rate(v: &str) -> Option<f64> {
    let (a, b) = v.split_once('/')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (b > 0.0 && a > 0.0).then(|| (a / b * 1000.0).round() / 1000.0)
}

/// 解析 ffprobe -print_format json -show_format -show_streams 的输出
pub fn parse(json: &str) -> Result<ProbeResult, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("ffprobe 输出无法解析：{e}"))?;
    let streams = v.get("streams").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let format = v.get("format").cloned().unwrap_or(Value::Null);
    // 封面图在 MKV/MP4 里也是 video 流（attached_pic），要排除
    let video = streams.iter().find(|st| {
        s(st, "codec_type").as_deref() == Some("video")
            && st.pointer("/disposition/attached_pic").and_then(|x| x.as_i64()) != Some(1)
    });
    if video.is_none() && !streams.iter().any(|st| s(st, "codec_type").as_deref() == Some("audio")) {
        return Err("文件中没有音视频流".into());
    }
    let mut r = ProbeResult {
        container: s(&format, "format_name").map(|f| f.split(',').next().unwrap_or(&f).to_string()),
        duration_ms: s(&format, "duration").and_then(|d| d.parse::<f64>().ok()).map(|d| (d * 1000.0) as i64),
        bitrate: n(&format, "bit_rate"),
        ..Default::default()
    };
    if let Some(vs) = video {
        r.video_codec = s(vs, "codec_name");
        r.width = n(vs, "width");
        r.height = n(vs, "height");
        r.frame_rate = s(vs, "avg_frame_rate").as_deref().and_then(rate).or_else(|| s(vs, "r_frame_rate").as_deref().and_then(rate));
        let dovi = vs
            .get("side_data_list")
            .and_then(|x| x.as_array())
            .is_some_and(|l| l.iter().any(|sd| s(sd, "side_data_type").is_some_and(|t| t.contains("DOVI"))));
        r.hdr_format = if dovi {
            Some("DV".into())
        } else {
            match s(vs, "color_transfer").as_deref() {
                Some("smpte2084") => Some("HDR10".into()),
                Some("arib-std-b67") => Some("HLG".into()),
                _ => None,
            }
        };
    }
    for st in &streams {
        let kind = match s(st, "codec_type").as_deref() {
            Some("audio") => "audio",
            Some("subtitle") => "subtitle",
            _ => continue,
        };
        r.streams.push(StreamIn {
            kind: kind.into(),
            codec: s(st, "codec_name"),
            language: st.pointer("/tags/language").and_then(|x| x.as_str()).filter(|l| *l != "und").map(str::to_string),
            title: st.pointer("/tags/title").and_then(|x| x.as_str()).map(str::to_string),
            channels: n(st, "channels"),
            is_forced: st.pointer("/disposition/forced").and_then(|x| x.as_i64()) == Some(1),
            external_path: None,
        });
    }
    Ok(r)
}

/// 对一个文件运行 ffprobe（不弹出控制台窗口，超时强制结束）
pub fn probe(ffprobe: &Path, file: &Path) -> Result<ProbeResult, String> {
    let mut cmd = Command::new(ffprobe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("无法启动 ffprobe：{e}"))?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                return Err("ffprobe 超时".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().next().unwrap_or("ffprobe 失败").to_string());
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// 截取一小段视频转成 WebView 可直接播放的 H.264/AAC MP4（详情页高光预览用）。
/// 输出带 faststart，循环播放无需等待整段加载；音频可选（源没有音轨也能成功）。
pub fn preview_clip(
    ffmpeg: &Path,
    file: &Path,
    start_ms: i64,
    duration_ms: i64,
    out: &Path,
) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-ss"])
        .arg(format!("{:.3}", start_ms.max(0) as f64 / 1000.0))
        .arg("-i")
        .arg(file)
        .args(["-t", &format!("{:.3}", duration_ms.max(1000) as f64 / 1000.0)])
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-sn"])
        .args(["-vf", "scale='min(1024,iw)':-2", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "26"])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k", "-ac", "2"])
        .args(["-movflags", "+faststart", "-max_muxing_queue_size", "1024"])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("无法启动 ffmpeg：{e}"))?;
    // 最长等待 60 秒，避免损坏文件卡死后台线程
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if started.elapsed() > Duration::from_secs(60) => {
                let _ = child.kill();
                let _ = out_file_cleanup(out);
                return Err("生成高光预览超时".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(e.to_string()),
        }
    };
    if !status.success() {
        let mut buf = Vec::new();
        if let Some(mut se) = child.stderr.take() {
            use std::io::Read;
            let _ = se.read_to_end(&mut buf);
        }
        let err = String::from_utf8_lossy(&buf);
        let _ = out_file_cleanup(out);
        let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("生成高光预览失败");
        return Err(line.to_string());
    }
    if !out.is_file() || std::fs::metadata(out).map(|m| m.len()).unwrap_or(0) < 256 {
        let _ = out_file_cleanup(out);
        return Err("生成高光预览失败：没有输出视频".into());
    }
    Ok(())
}

fn out_file_cleanup(p: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_hdr_and_streams() {
        let j = r#"{"streams":[
          {"codec_type":"video","codec_name":"hevc","width":3840,"height":2160,"avg_frame_rate":"24000/1001","color_transfer":"smpte2084"},
          {"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}},
          {"codec_type":"audio","codec_name":"truehd","channels":8,"tags":{"language":"eng","title":"Atmos"}},
          {"codec_type":"subtitle","codec_name":"hdmv_pgs_subtitle","tags":{"language":"chi"},"disposition":{"forced":1}}],
          "format":{"format_name":"matroska,webm","duration":"7200.5","bit_rate":"60000000"}}"#;
        let r = super::parse(j).unwrap();
        assert_eq!((r.video_codec.as_deref(), r.height, r.hdr_format.as_deref()), (Some("hevc"), Some(2160), Some("HDR10")));
        assert_eq!(r.frame_rate, Some(23.976));
        assert_eq!(r.container.as_deref(), Some("matroska"));
        assert_eq!(r.duration_ms, Some(7_200_500));
        assert_eq!(r.streams.len(), 2);
        assert!(r.streams[1].is_forced);
    }
}
