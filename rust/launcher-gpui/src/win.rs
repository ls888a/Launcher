//! 少量 Windows 原生调用：找窗口句柄、圆角/置顶、启动程序、移动窗口。
//! GPUI 目前没暴露这些能力，只能自己动手。

#![cfg(target_os = "windows")]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsZoomed, PostMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW,
    GWL_EXSTYLE, HTCAPTION, SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WM_NCLBUTTONDOWN, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::Foundation::RECT;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

// ---------------- 系统级毛玻璃（真·实时模糊） ----------------

#[repr(C)]
struct AccentPolicy {
    state: i32,
    flags: i32,
    gradient_color: u32,
    animation_id: i32,
}

#[repr(C)]
struct WinCompAttrData {
    attrib: u32,
    data: *mut std::ffi::c_void,
    size: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_BLURBEHIND: i32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: i32 = 4;

type SetWca = unsafe extern "system" fn(HWND, *mut WinCompAttrData) -> i32;

/// `SetWindowCompositionAttribute` 是没导出的私有接口，链接器里没有它的导入符号，
/// 只能运行时从 user32.dll 摸地址。
fn set_wca() -> Option<SetWca> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    unsafe {
        let name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        let module = GetModuleHandleW(PCWSTR(name.as_ptr())).ok()?;
        let proc = GetProcAddress(module, windows::core::PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            SetWca,
        >(proc))
    }
}

/// 让 DWM 自己在窗口背后做实时模糊，返回是否成功。
///
/// 这是唯一能拿到「真的跟着底下的画面动」的毛玻璃的办法（QQ 音乐那种），
/// 但用 DirectComposition + `WS_EX_NOREDIRECTIONBITMAP` 的窗口（GPUI 就是）
/// 系统常常直接忽略，所以调用方拿它当「有就用、没有就靠自绘霜化」。
pub fn enable_acrylic(hwnd: HWND, dark: bool) -> bool {
    unsafe {
        // Win11：把系统背景材质设成 Acrylic（3）
        let kind: u32 = 3; // DWMSBT_TRANSIENTWINDOW
        let ok_dwm = DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(38), // DWMWA_SYSTEMBACKDROP_TYPE
            &kind as *const _ as *const _,
            std::mem::size_of_val(&kind) as u32,
        )
        .is_ok();

        // Win10 1803+ / 老的 acrylic 接口
        // gradient_color 是 AABBGGRR
        let tint: u32 = if dark { 0x60_14_0C_08 } else { 0x60_FF_F8_F2 };
        let mut policy = AccentPolicy {
            state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            flags: 0,
            gradient_color: tint,
            animation_id: 0,
        };
        let mut data = WinCompAttrData {
            attrib: WCA_ACCENT_POLICY,
            data: &mut policy as *mut _ as *mut std::ffi::c_void,
            size: std::mem::size_of::<AccentPolicy>(),
        };
        let ok_comp = match set_wca() {
            Some(f) => f(hwnd, &mut data) != 0,
            None => false,
        };
        ok_dwm || ok_comp
    }
}

/// 退回到普通的「背景模糊」（不成功也无所谓）
pub fn enable_blur_behind(hwnd: HWND) -> bool {
    unsafe {
        let mut policy = AccentPolicy {
            state: ACCENT_ENABLE_BLURBEHIND,
            flags: 0,
            gradient_color: 0,
            animation_id: 0,
        };
        let mut data = WinCompAttrData {
            attrib: WCA_ACCENT_POLICY,
            data: &mut policy as *mut _ as *mut std::ffi::c_void,
            size: std::mem::size_of::<AccentPolicy>(),
        };
        match set_wca() {
            Some(f) => f(hwnd, &mut data) != 0,
            None => false,
        }
    }
}

/// 按标题在「本进程」里找主窗口句柄。
pub fn find_own_window(title: &str) -> Option<HWND> {
    unsafe {
        let me = std::process::id();
        let target: Vec<u16> = title.encode_utf16().collect();
        let mut found: Option<HWND> = None;

        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut (u32, Vec<u16>, Option<HWND>));
            let (pid, target, found) = ctx;
            let mut wpid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut wpid));
            if wpid == *pid {
                let mut buf = [0u16; 256];
                let n = GetWindowTextW(hwnd, &mut buf);
                if n > 0 && &buf[..n as usize] == target.as_slice() {
                    *found = Some(hwnd);
                    return BOOL(0); // 找到就停
                }
            }
            BOOL(1)
        }

        let mut ctx = (me, target, None);
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
        found = ctx.2;
        found
    }
}

/// 圆角 + 亮/暗边框（Win11 才有效，Win10 上会被忽略）
pub fn apply_window_chrome(hwnd: HWND, dark: bool) {
    hide_from_taskbar(hwnd);
    unsafe {
        // 圆角我们自己画（26px），别再让 DWM 叠一层，否则四角会出现两道弧
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
        let dark_mode: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const _ as *const _,
            std::mem::size_of_val(&dark_mode) as u32,
        );
        // 关掉 DWM 自己画的那圈 1px 边框（它在圆角外面画成方框，看起来就是「方角套圆角」）
        let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &no_border as *const _ as *const _,
            std::mem::size_of_val(&no_border) as u32,
        );
    }
    // 试着让系统在窗口背后做实时模糊（QQ 音乐那种质感）；失败就算了，主程序会退回自绘
    ACRYLIC_OK.store(enable_acrylic(hwnd, dark), std::sync::atomic::Ordering::Relaxed);
}

/// 系统毛玻璃是否真的生效（主渲染按它决定要用多少自绘霜化）
pub static ACRYLIC_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 最大化 / 还原：gpui 的 zoom_window 只会 SW_MAXIMIZE，再点不会还原
pub fn toggle_maximize(hwnd: HWND) {
    unsafe {
        let zoomed = IsZoomed(hwnd).as_bool();
        let _ = ShowWindow(hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
    }
}

pub fn is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd).as_bool() }
}

/// 在资源管理器里定位到某个文件
pub fn reveal(path: &std::path::Path) {
    let arg = format!("/select,\"{}\"", path.display());
    let _ = std::process::Command::new("explorer")
        .arg(arg)
        .spawn();
}

/// 复制文本到剪贴板
pub fn set_clipboard(text: &str) -> bool {
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    if text.is_empty() {
        return false;
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(handle) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(handle) as *mut u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(handle);
        let ok = SetClipboardData(13, Some(windows::Win32::Foundation::HANDLE(handle.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}

/// 系统是不是深色（跟随系统主题用）
pub fn system_is_dark() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };
    unsafe {
        let mut key = HKEY::default();
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            Some(0),
            KEY_READ,
            &mut key,
        );
        if rc.is_err() {
            return false;
        }
        let mut data: u32 = 1;
        let mut size = 4u32;
        let mut ty = REG_DWORD;
        let ok = RegQueryValueExW(
            key,
            w!("AppsUseLightTheme"),
            None,
            Some(&mut ty),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(key);
        ok && data == 0
    }
}

/// 不在任务栏显示（只留托盘图标）：加 WS_EX_TOOLWINDOW 并清掉 WS_EX_APPWINDOW
pub fn hide_from_taskbar(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = (style | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        if new_style != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
            // 样式改完要让系统重新评估一次任务栏按钮：先藏再显示
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

/// 跑外部命令时别弹出控制台窗口（CREATE_NO_WINDOW）
pub fn hidden(command: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000)
}

/// 拖窗口时把窗口夹在工作区内（C# 版是这么做的，不然能整个拖出屏幕）
pub fn install_move_clamp(hwnd: HWND) {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass, SUBCLASSPROC};
    unsafe extern "system" fn proc_(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == crate::win::WM_MOVING_MSG {
            let r = &mut *(lp.0 as *mut RECT);
            let (l, t, rr, b) = work_area();
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            if r.left < l {
                r.left = l;
                r.right = l + w;
            }
            if r.top < t {
                r.top = t;
                r.bottom = t + h;
            }
            if r.right > rr {
                r.right = rr;
                r.left = rr - w;
            }
            if r.bottom > b {
                r.bottom = b;
                r.top = b - h;
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }
    let cb: SUBCLASSPROC = Some(proc_);
    unsafe {
        let _ = SetWindowSubclass(hwnd, cb, 1, 0);
    }
}

pub const WM_MOVING_MSG: u32 = 0x0216;
/// 托盘通知（NOTIFYICON_VERSION_4）里可能收到的消息码
pub const NIN_SELECT: u32 = 0x0400;
pub const WM_CONTEXTMENU_MSG: u32 = 0x007B;
pub const WM_RBUTTONDOWN_MSG: u32 = 0x0204;
pub const WM_LBUTTONUP_MSG: u32 = 0x0202;

pub fn show_normal(hwnd: HWND) {    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    }
}

/// 置顶开/关。
/// 注意：取消置顶必须用 HWND_NOTOPMOST(-2)，以前传的是 HWND::default()（=0 = HWND_TOP），
/// 那样是「放到最上层」而不是「取消置顶」，所以勾掉后仍然盖在别的窗口上。
pub fn set_topmost(hwnd: HWND, on: bool) {
    unsafe {
        let after = HWND(if on { -1isize } else { -2isize } as *mut core::ffi::c_void);
        let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        // 再直接改一次扩展样式，双保险（有些壳窗口会忽略 SWP 路径）
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let target = if on {
            style | WS_EX_TOPMOST.0 as isize
        } else {
            style & !(WS_EX_TOPMOST.0 as isize)
        };
        if target != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, target);
            let _ = SetWindowPos(
                hwnd,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

/// 主屏缩放比（96 DPI = 1.0）
pub fn primary_scale() -> f32 {
    unsafe {
        let dc = windows::Win32::Graphics::Gdi::GetDC(None);
        if dc.is_invalid() {
            return 1.0;
        }
        let dpi = windows::Win32::Graphics::Gdi::GetDeviceCaps(
            Some(dc),
            windows::Win32::Graphics::Gdi::LOGPIXELSX,
        ) as f32;
        windows::Win32::Graphics::Gdi::ReleaseDC(
            Some(windows::Win32::Foundation::HWND(std::ptr::null_mut())),
            dc,
        );
        if dpi > 0.0 { dpi / 96.0 } else { 1.0 }
    }
}

/// 用 ShellExecute 打开文件（快捷方式会走系统解析，和双击一致）
pub fn shell_open(path: &Path) -> bool {
    unsafe {
        let op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let file = wide(path.as_os_str());
        let h = ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        h.0 as isize > 32
    }
}

/// 直接执行命令（系统页里的 ms-settings: 之类）
pub fn shell_open_raw(target: &str) -> bool {
    unsafe {
        let op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let t: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
        let h = ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(t.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        h.0 as isize > 32
    }
}

/// 让系统接管「按住标题栏拖动窗口」：等价于在非客户区按了一下标题栏。
/// GPUI 0.3 的 Windows 后端没有实现 start_window_move，只能自己发消息。
pub fn begin_window_drag() {
    if let Some(hwnd) = find_own_window("菜单") {
        unsafe {
            let _ = ReleaseCapture();
            let _ = PostMessageW(
                Some(hwnd),
                WM_NCLBUTTONDOWN,
                WPARAM(HTCAPTION as usize),
                LPARAM(0),
            );
        }
    }
}

// ---------------- 几何 / 光标 / 移动窗口 ----------------

/// 主屏工作区（扣掉任务栏）：(left, top, right, bottom)
pub fn work_area() -> (i32, i32, i32, i32) {
    unsafe {
        let mut rect = RECT::default();
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_ok() {
            (rect.left, rect.top, rect.right, rect.bottom)
        } else {
            (0, 0, 1920, 1040)
        }
    }
}

pub fn cursor_pos() -> (i32, i32) {
    unsafe {
        let mut p = windows::Win32::Foundation::POINT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
        (p.x, p.y)
    }
}

/// 窗口的屏幕矩形：(left, top, width, height)
pub fn window_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

pub fn move_window(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        // 挪窗口后强制重画一次：不然滑出屏幕只留 3px 时，DWM 会继续显示旧帧，
        // 于是能看到半条标题栏和一个红色 ✕ 的残影
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub fn is_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd).as_bool() }
}

/// 用 reg.exe 操作 HKCU 的 Run 项（不需要管理员，也不用额外依赖）
fn reg(args: &[&str]) -> bool {
    std::process::Command::new("reg")
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", "Launcher"]).then_some(true).unwrap_or(false)
}

pub fn set_autostart(exe: &std::path::Path, on: bool) -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    let sub = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = w!("Launcher");
    unsafe {
        let mut key = HKEY::default();
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub,
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        );
        if rc.is_err() {
            return false;
        }
        let ok = if on {
            // 直接写注册表：以前是起一个 reg.exe，进程启动就要 200~400ms，
            // 菜单点完要等它跑完才收起来（表现为「迟钝」）
            let value = format!("\"{}\" --silent", exe.display());
            let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            RegSetValueExW(
                key,
                name,
                Some(0),
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * 2,
                )),
            )
            .is_ok()
        } else {
            let _ = RegDeleteValueW(key, name);
            true
        };
        let _ = RegCloseKey(key);
        ok
    }
}

/// 调 PowerShell 干活（本机 PATH 里可能没有 powershell，所以先试全路径）
pub fn powershell(script: &str) -> Option<std::process::Output> {
    let full = std::env::var("SystemRoot")
        .map(|root| {
            format!(
                "{}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
                root
            )
        })
        .ok();
    let script = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;$OutputEncoding=[System.Text.Encoding]::UTF8;{}",
        script
    );
    let script = script.as_str();
    let args = ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script];

    if let Some(path) = full {
        if std::path::Path::new(&path).exists() {
            let mut cmd = std::process::Command::new(path);
            cmd.args(args);
            if let Ok(out) = hidden(&mut cmd).output() {
                return Some(out);
            }
        }
    }
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(args);
    hidden(&mut cmd).output().ok()
}