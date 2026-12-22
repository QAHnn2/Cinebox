//! 内置播放器：通过动态加载 libvlc.dll，把视频直接渲染到 Win32 HWND 窗口上。
//! 视频画面由原生 VLC 渲染；播放控制与高光时刻由前端 UI 通过 Tauri 命令控制。
#![allow(non_camel_case_types, dead_code)]

use std::ffi::{c_void, CString};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

type HMODULE = *mut c_void;
type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HBRUSH = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HMENU = *mut c_void;
type BOOL = i32;
type UINT = u32;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type ATOM = u16;

const WS_POPUP: u32 = 0x80000000;
const WS_CLIPCHILDREN: u32 = 0x02000000;
const WS_CLIPSIBLINGS: u32 = 0x04000000;
const WS_EX_TOOLWINDOW: u32 = 0x00000080;
const WS_EX_NOACTIVATE: u32 = 0x08000000;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_HIDEWINDOW: u32 = 0x0080;
const HWND_TOP: HWND = 0 as HWND;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_PAINT: u32 = 0x000F;
const WM_NCHITTEST: u32 = 0x0084;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_USER_QUIT_SURFACE: u32 = 0x0400 + 77;
const CS_OWNDC: u32 = 0x0020;
const IDC_ARROW: usize = 32512;

#[repr(C)]
struct WndClassExW {
    cb_size: UINT,
    style: UINT,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: HICON,
    h_cursor: HCURSOR,
    hbr_background: HBRUSH,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: HICON,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Msg {
    hwnd: HWND,
    message: UINT,
    w_param: WPARAM,
    l_param: LPARAM,
    time: u32,
    pt: Point,
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> HMODULE;
    fn GetProcAddress(module: HMODULE, name: *const u8) -> *mut c_void;
    fn SetDllDirectoryW(path: *const u16) -> i32;
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(c: *const WndClassExW) -> ATOM;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: HMENU,
        inst: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(hwnd: HWND) -> BOOL;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> BOOL;
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> BOOL;
    fn DefWindowProcW(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT;
    fn GetMessageW(msg: *mut Msg, hwnd: HWND, min: UINT, max: UINT) -> BOOL;
    fn TranslateMessage(msg: *const Msg) -> BOOL;
    fn DispatchMessageW(msg: *const Msg) -> LRESULT;
    fn PostMessageW(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> BOOL;
    fn LoadCursorW(inst: HINSTANCE, name: usize) -> HCURSOR;
    fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    fn IsWindow(hwnd: HWND) -> BOOL;
    fn GetCursorPos(pt: *mut Point) -> BOOL;
    fn ClientToScreen(hwnd: HWND, pt: *mut Point) -> BOOL;
    fn SetWindowRgn(hwnd: HWND, rgn: *mut c_void, redraw: BOOL) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(index: i32) -> *mut c_void;
    fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> *mut c_void;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 当前鼠标屏幕坐标（用于全屏时原生视频窗口遮挡 WebView 的情况，前端轮询判断鼠标是否移动）
pub fn cursor_pos() -> (i32, i32) {
    unsafe {
        let mut pt = Point { x: 0, y: 0 };
        if GetCursorPos(&mut pt) != 0 {
            (pt.x, pt.y)
        } else {
            (0, 0)
        }
    }
}

fn client_css_to_screen(owner: HWND, x: i32, y: i32, w: i32, h: i32) -> (i32, i32, i32, i32) {
    if owner.is_null() {
        return (x, y, w.max(16), h.max(16));
    }
    unsafe {
        let mut pt = Point { x, y };
        let _ = ClientToScreen(owner, &mut pt);
        (pt.x, pt.y, w.max(16), h.max(16))
    }
}

unsafe extern "system" fn surface_wnd_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // 鼠标事件透传给下方 WebView，这样右键菜单和点击交互都能工作，同时不影响 VLC 渲染画面
        WM_NCHITTEST => -1, // HTTRANSPARENT
        WM_ERASEBKGND => 1,
        WM_PAINT => DefWindowProcW(hwnd, msg, w, l),
        WM_CLOSE => {
            ShowWindow(hwnd, 0);
            0
        }
        WM_DESTROY => 0,
        WM_USER_QUIT_SURFACE => {
            DestroyWindow(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

struct SurfaceHost {
    hwnd: HWND,
    owner: HWND,
    thread: Option<thread::JoinHandle<()>>,
}

unsafe impl Send for SurfaceHost {}

impl SurfaceHost {
    fn spawn(owner: Option<HWND>) -> Result<SurfaceHost, String> {
        let (tx, rx) = mpsc::channel::<Result<usize, String>>();
        let owner_bits = owner.map(|h| h as usize).unwrap_or(0);
        let thread = thread::Builder::new()
            .name("vlc-surface".into())
            .spawn(move || {
                let owner: HWND = if owner_bits == 0 {
                    std::ptr::null_mut()
                } else {
                    owner_bits as HWND
                };
                let class = wide("CineboxVlcSurface");
                let title = wide("Cinebox Video");
                unsafe {
                    let inst = GetModuleHandleW(std::ptr::null());
                    let wc = WndClassExW {
                        cb_size: std::mem::size_of::<WndClassExW>() as u32,
                        style: CS_OWNDC,
                        lpfn_wnd_proc: Some(surface_wnd_proc),
                        cb_cls_extra: 0,
                        cb_wnd_extra: 0,
                        h_instance: inst,
                        h_icon: std::ptr::null_mut(),
                        h_cursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                        hbr_background: GetStockObject(4) as HBRUSH,
                        lpsz_menu_name: std::ptr::null(),
                        lpsz_class_name: class.as_ptr(),
                        h_icon_sm: std::ptr::null_mut(),
                    };
                    let _ = RegisterClassExW(&wc);
                    let hwnd = CreateWindowExW(
                        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                        class.as_ptr(),
                        title.as_ptr(),
                        WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                        0,
                        0,
                        16,
                        16,
                        owner,
                        std::ptr::null_mut(),
                        inst,
                        std::ptr::null_mut(),
                    );
                    if hwnd.is_null() {
                        let _ = tx.send(Err("创建视频窗口失败".into()));
                        return;
                    }
                    ShowWindow(hwnd, 0);
                    let _ = tx.send(Ok(hwnd as usize));
                    loop {
                        let mut msg = std::mem::MaybeUninit::<Msg>::uninit();
                        let r = GetMessageW(msg.as_mut_ptr(), std::ptr::null_mut(), 0, 0);
                        if r == 0 || r == -1 {
                            break;
                        }
                        let m = msg.assume_init();
                        if m.message == WM_USER_QUIT_SURFACE {
                            if IsWindow(hwnd) != 0 {
                                DestroyWindow(hwnd);
                            }
                            break;
                        }
                        TranslateMessage(&m);
                        DispatchMessageW(&m);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let hwnd_bits = rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "视频窗口超时".to_string())??;
        let hwnd = hwnd_bits as HWND;
        let owner: HWND = if owner_bits == 0 {
            std::ptr::null_mut()
        } else {
            owner_bits as HWND
        };
        Ok(SurfaceHost { hwnd, owner, thread: Some(thread) })
    }

    fn set_bounds(&self, x: i32, y: i32, w: i32, h: i32, visible: bool, clip: Option<(i32, i32, i32, i32)>) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            let (sx, sy, ww, hh) = client_css_to_screen(self.owner, x, y, w, h);
            let flags = SWP_NOACTIVATE
                | if visible {
                    SWP_SHOWWINDOW
                } else {
                    SWP_HIDEWINDOW
                };
            SetWindowPos(self.hwnd, HWND_TOP, sx, sy, ww, hh, flags);
            if !visible {
                SetWindowRgn(self.hwnd, std::ptr::null_mut(), 1);
                return;
            }
            match clip {
                Some((cx, cy, cw, ch)) if cw > 1 && ch > 1 => {
                    if cx <= 0 && cy <= 0 && cx + cw >= ww && cy + ch >= hh {
                        SetWindowRgn(self.hwnd, std::ptr::null_mut(), 1);
                    } else {
                        let rgn = CreateRectRgn(cx, cy, cx + cw, cy + ch);
                        SetWindowRgn(self.hwnd, rgn, 1);
                    }
                }
                _ => {
                    SetWindowRgn(self.hwnd, std::ptr::null_mut(), 1);
                }
            }
        }
    }

    fn hwnd(&self) -> HWND {
        self.hwnd
    }

    fn shutdown(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                PostMessageW(self.hwnd, WM_USER_QUIT_SURFACE, 0, 0);
            }
            self.hwnd = std::ptr::null_mut();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for SurfaceHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Api {
    new: unsafe extern "C" fn(i32, *const *const u8) -> *mut c_void,
    release: unsafe extern "C" fn(*mut c_void),
    media_new_path: unsafe extern "C" fn(*mut c_void, *const u8) -> *mut c_void,
    media_release: unsafe extern "C" fn(*mut c_void),
    mp_new: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    mp_set_media: unsafe extern "C" fn(*mut c_void, *mut c_void),
    mp_release: unsafe extern "C" fn(*mut c_void),
    mp_play: unsafe extern "C" fn(*mut c_void) -> i32,
    mp_set_pause: unsafe extern "C" fn(*mut c_void, i32),
    mp_stop: unsafe extern "C" fn(*mut c_void),
    mp_is_playing: unsafe extern "C" fn(*mut c_void) -> i32,
    mp_get_time: unsafe extern "C" fn(*mut c_void) -> i64,
    mp_set_time: unsafe extern "C" fn(*mut c_void, i64),
    mp_get_length: unsafe extern "C" fn(*mut c_void) -> i64,
    mp_get_state: unsafe extern "C" fn(*mut c_void) -> i32,
    mp_set_hwnd: unsafe extern "C" fn(*mut c_void, *mut c_void),
    audio_set_volume: unsafe extern "C" fn(*mut c_void, i32) -> i32,
}

pub struct Player {
    api: Api,
    inst: *mut c_void,
    mp: *mut c_void,
    media: *mut c_void,
    surface: SurfaceHost,
    pub pending_seek: Option<i64>,
    visible: bool,
}
unsafe impl Send for Player {}

pub fn vlc_dir(configured: Option<&str>) -> Option<String> {
    let mut cands: Vec<String> = Vec::new();
    if let Some(c) = configured {
        let c = c.trim().to_string();
        if !c.is_empty() {
            let p = std::path::Path::new(&c);
            if p.is_dir() {
                cands.push(c.clone());
            } else if let Some(parent) = p.parent() {
                cands.push(parent.to_string_lossy().to_string());
            }
        }
    }
    cands.push(r"C:\Program Files\VideoLAN\VLC".into());
    cands.push(r"C:\Program Files (x86)\VideoLAN\VLC".into());
    cands.into_iter().find(|d| std::path::Path::new(d).join("libvlc.dll").is_file())
}

pub fn is_available(configured: Option<&str>) -> bool {
    vlc_dir(configured).is_some()
}

unsafe fn sym(m: HMODULE, name: &str) -> Result<*mut c_void, String> {
    let c = CString::new(name).unwrap();
    let p = GetProcAddress(m, c.as_ptr() as *const u8);
    if p.is_null() {
        Err(format!("libvlc 缺少函数 {name}"))
    } else {
        Ok(p)
    }
}

impl Player {
    pub fn open(
        path: &str,
        start_ms: Option<i64>,
        owner: Option<isize>,
        vlc_path: Option<&str>,
    ) -> Result<Player, String> {
        let dir = vlc_dir(vlc_path).ok_or_else(|| {
            "未找到 VLC（libvlc.dll）。请安装 64 位 VLC，或在 设置 → 播放 里填写 VLC 安装目录".to_string()
        })?;
        let owner_hwnd = owner.map(|h| h as HWND);
        let surface = SurfaceHost::spawn(owner_hwnd)?;
        unsafe {
            SetDllDirectoryW(wide(&dir).as_ptr());
            std::env::set_var("VLC_PLUGIN_PATH", std::path::Path::new(&dir).join("plugins"));
            let dll = std::path::Path::new(&dir).join("libvlc.dll");
            let m = LoadLibraryW(wide(&dll.to_string_lossy()).as_ptr());
            if m.is_null() {
                return Err("加载 libvlc.dll 失败".into());
            }
            macro_rules! f {
                ($n:expr, $t:ty) => {
                    std::mem::transmute::<*mut c_void, $t>(sym(m, $n)?)
                };
            }
            let api = Api {
                new: f!("libvlc_new", unsafe extern "C" fn(i32, *const *const u8) -> *mut c_void),
                release: f!("libvlc_release", unsafe extern "C" fn(*mut c_void)),
                media_new_path: f!(
                    "libvlc_media_new_path",
                    unsafe extern "C" fn(*mut c_void, *const u8) -> *mut c_void
                ),
                media_release: f!("libvlc_media_release", unsafe extern "C" fn(*mut c_void)),
                mp_set_media: f!(
                    "libvlc_media_player_set_media",
                    unsafe extern "C" fn(*mut c_void, *mut c_void)
                ),
                mp_new: f!("libvlc_media_player_new", unsafe extern "C" fn(*mut c_void) -> *mut c_void),
                mp_release: f!("libvlc_media_player_release", unsafe extern "C" fn(*mut c_void)),
                mp_play: f!("libvlc_media_player_play", unsafe extern "C" fn(*mut c_void) -> i32),
                mp_set_pause: f!(
                    "libvlc_media_player_set_pause",
                    unsafe extern "C" fn(*mut c_void, i32)
                ),
                mp_stop: f!("libvlc_media_player_stop", unsafe extern "C" fn(*mut c_void)),
                mp_is_playing: f!(
                    "libvlc_media_player_is_playing",
                    unsafe extern "C" fn(*mut c_void) -> i32
                ),
                mp_get_time: f!("libvlc_media_player_get_time", unsafe extern "C" fn(*mut c_void) -> i64),
                mp_set_time: f!(
                    "libvlc_media_player_set_time",
                    unsafe extern "C" fn(*mut c_void, i64)
                ),
                mp_get_length: f!(
                    "libvlc_media_player_get_length",
                    unsafe extern "C" fn(*mut c_void) -> i64
                ),
                mp_get_state: f!("libvlc_media_player_get_state", unsafe extern "C" fn(*mut c_void) -> i32),
                mp_set_hwnd: f!(
                    "libvlc_media_player_set_hwnd",
                    unsafe extern "C" fn(*mut c_void, *mut c_void)
                ),
                audio_set_volume: f!(
                    "libvlc_audio_set_volume",
                    unsafe extern "C" fn(*mut c_void, i32) -> i32
                ),
            };
            let a0 = CString::new("--no-video-title-show").unwrap();
            let a1 = CString::new("--quiet").unwrap();
            let a2 = CString::new("--avcodec-hw=any").unwrap();
            let args = [a0.as_ptr() as *const u8, a1.as_ptr() as *const u8, a2.as_ptr() as *const u8];
            let inst = (api.new)(args.len() as i32, args.as_ptr());
            if inst.is_null() {
                return Err("libvlc_new 失败".into());
            }
            let path_c = CString::new(path.replace('/', "\\")).map_err(|e| e.to_string())?;
            let media = (api.media_new_path)(inst, path_c.as_ptr() as *const u8);
            if media.is_null() {
                (api.release)(inst);
                return Err("无法打开媒体".into());
            }
            let mp = (api.mp_new)(inst);
            if mp.is_null() {
                (api.media_release)(media);
                (api.release)(inst);
                return Err("创建播放器失败".into());
            }
            (api.mp_set_hwnd)(mp, surface.hwnd());
            (api.mp_set_media)(mp, media);
            (api.audio_set_volume)(mp, 80);
            (api.mp_play)(mp);
            Ok(Player { api, inst, mp, media, surface, pending_seek: start_ms.filter(|s| *s > 0), visible: false })
        }
    }

    pub fn set_bounds(&mut self, x: i32, y: i32, w: i32, h: i32, visible: bool, clip: Option<(i32, i32, i32, i32)>) {
        self.visible = visible && w > 8 && h > 8;
        self.surface.set_bounds(x, y, w, h, self.visible, clip);
    }

    pub fn tick_pending_seek(&mut self) {
        unsafe {
            let len = (self.api.mp_get_length)(self.mp);
            if len <= 0 {
                return;
            }
            if let Some(s) = self.pending_seek.take() {
                (self.api.mp_set_time)(self.mp, s.min(len - 500).max(0));
            }
        }
    }

    pub fn play(&self) {
        unsafe {
            (self.api.mp_play)(self.mp);
        }
    }
    pub fn set_pause(&self, paused: bool) {
        unsafe {
            (self.api.mp_set_pause)(self.mp, if paused { 1 } else { 0 });
        }
    }
    pub fn is_playing(&self) -> bool {
        unsafe { (self.api.mp_is_playing)(self.mp) != 0 }
    }
    pub fn time(&self) -> i64 {
        unsafe { (self.api.mp_get_time)(self.mp) }
    }
    pub fn length(&self) -> i64 {
        unsafe { (self.api.mp_get_length)(self.mp) }
    }
    pub fn state(&self) -> i32 {
        unsafe { (self.api.mp_get_state)(self.mp) }
    }
    pub fn seek(&self, ms: i64) {
        unsafe {
            (self.api.mp_set_time)(self.mp, ms.max(0));
        }
    }
    pub fn set_volume(&self, v: i32) {
        unsafe {
            (self.api.audio_set_volume)(self.mp, v.clamp(0, 100));
        }
    }

    pub fn close(&mut self) {
        unsafe {
            if !self.mp.is_null() {
                (self.api.mp_stop)(self.mp);
                (self.api.mp_release)(self.mp);
                self.mp = std::ptr::null_mut();
            }
            if !self.media.is_null() {
                (self.api.media_release)(self.media);
                self.media = std::ptr::null_mut();
            }
            if !self.inst.is_null() {
                (self.api.release)(self.inst);
                self.inst = std::ptr::null_mut();
            }
        }
        self.surface.shutdown();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if !self.mp.is_null() || !self.inst.is_null() {
            self.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn open_vlc_smoke() {
        let path = std::env::var("CINEBOX_TEST_VIDEO").expect("设置 CINEBOX_TEST_VIDEO");
        let mut p = Player::open(&path, Some(0), None, None).expect("open vlc");
        thread::sleep(Duration::from_millis(1200));
        let len = p.length();
        println!("len={len} time={} playing={}", p.time(), p.is_playing());
        assert!(len > 0, "VLC 未读到时长");
        p.close();
    }
}