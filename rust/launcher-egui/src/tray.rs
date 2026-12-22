//! 托盘图标：独立线程建一个消息窗口，右键菜单「显示面板 / 退出」。

#![cfg(target_os = "windows")]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetMessageW, LoadIconW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetTimer, TrackPopupMenu, TranslateMessage, MF_STRING, MSG, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPED,
};

pub static SHOW_REQ: AtomicBool = AtomicBool::new(false);
pub static QUIT_REQ: AtomicBool = AtomicBool::new(false);
/// 主窗口句柄：托盘菜单点了「退出/显示面板」要把主窗口叫醒一次，
/// 否则程序空闲时根本不跑帧，标志位没人看，点了退出就像没反应
pub static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);

pub fn set_main(hwnd: usize) {
    MAIN_HWND.store(hwnd, Ordering::SeqCst);
}

fn wake_main() {
    let v = MAIN_HWND.load(Ordering::SeqCst);
    if v == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(v as *mut _);
        if !hwnd.is_invalid() {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}
/// 托盘图标是否显示（对应「在任务栏通知区域显示」开关）
pub static VISIBLE: AtomicBool = AtomicBool::new(true);
static ICON_ADDED: AtomicBool = AtomicBool::new(false);
/// 托盘图标文件（程序启动时写入的 ico 临时文件）
static ICON_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub fn set_icon(path: std::path::PathBuf) {
    let _ = ICON_PATH.set(path);
}

/// 由主线程调用：设置托盘图标显隐
pub fn set_visible(on: bool) {
    VISIBLE.store(on, Ordering::SeqCst);
}

fn build_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = ID_ICON;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = ICON_PATH
        .get()
        .and_then(|p| crate::win::load_icon(p))
        .unwrap_or_else(|| unsafe { LoadIconW(None, w!("IDI_APPLICATION")) }.unwrap_or_default());
    let tip: Vec<u16> = "启动器".encode_utf16().collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

fn sync_icon(hwnd: HWND) {
    let want = VISIBLE.load(Ordering::SeqCst);
    let have = ICON_ADDED.load(Ordering::SeqCst);
    if want == have {
        return;
    }
    let nid = build_nid(hwnd);
    unsafe {
        let _ = Shell_NotifyIconW(if want { NIM_ADD } else { NIM_DELETE }, &nid);
    }
    ICON_ADDED.store(want, Ordering::SeqCst);
}

const WM_TRAY: u32 = 0x0400 + 1; // WM_APP + 1
const ID_ICON: u32 = 1;
const CMD_SHOW: usize = 1001;
const CMD_QUIT: usize = 1002;

pub fn start() {
    std::thread::spawn(|| unsafe { run() });
}

pub fn take_show() -> bool {
    SHOW_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_quit() -> bool {
    QUIT_REQ.swap(false, Ordering::SeqCst)
}

/// 退出前把托盘图标摘掉，别留一个点不动的幽灵图标
pub fn remove() {
    if !ICON_ADDED.swap(false, Ordering::SeqCst) {
        return;
    }
    unsafe {
        // 托盘窗口句柄由 run() 线程持有，这里直接广播一次 NIM_DELETE
        let hwnd = HWND(ICON_HWND.load(Ordering::SeqCst) as *mut _);
        if !hwnd.is_invalid() {
            let nid = build_nid(hwnd);
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
}

/// 托盘消息窗口句柄（run() 建好后写进来，退出时用来摘图标）
pub static ICON_HWND: AtomicUsize = AtomicUsize::new(0);

unsafe fn run() {
    let log = |m: &str| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::env::temp_dir().join("launcher-tray.log"))
        {
            let _ = writeln!(f, "{}", m);
        }
    };
    let hinst = match GetModuleHandleW(None) {
        Ok(h) => h,
        Err(_) => {
            log("no hinst");
            return;
        }
    };
    let class = w!("LauncherEguiTray");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: hinst.into(),
        lpszClassName: class,
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        log("register failed");
        return;
    }
    let hwnd = match CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        class,
        WS_OVERLAPPED,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(hinst.into()),
        None,
    ) {
        Ok(h) => h,
        Err(_) => {
            log("create failed");
            return;
        }
    };
    let _ = log;
    ICON_HWND.store(hwnd.0 as usize, Ordering::SeqCst);

    let nid = build_nid(hwnd);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    ICON_ADDED.store(true, Ordering::SeqCst);
    // 定时检查显隐开关（150ms 一次，开销可忽略）
    let _ = SetTimer(Some(hwnd), 1, 150, None);

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
        let _ = TranslateMessage(&msg);
        let _ = DispatchMessageW(&msg);
    }
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TRAY {
        // 只有左键点了才「显示面板」；右键只弹菜单，不要把胶囊/面板顶出来
        match lp.0 as u32 {
            0x0202 => {
                SHOW_REQ.store(true, Ordering::SeqCst);
                wake_main();
            }
            0x0205 => {
                wake_main();
                popup_menu(hwnd);
            }
            _ => {}
        }
        return LRESULT(0);
    }
    if msg == 0x0113 {
        // WM_TIMER：同步托盘显隐
        sync_icon(hwnd);
        return LRESULT(0);
    }
    if msg == 0x0010 {
        PostQuitMessage(0);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn popup_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let s_show: Vec<u16> = "显示面板\0".encode_utf16().collect();
    let s_quit: Vec<u16> = "退出\0".encode_utf16().collect();
    let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, windows::core::PCWSTR(s_show.as_ptr()));
    let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, windows::core::PCWSTR(s_quit.as_ptr()));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        Some(0),
        hwnd,
        None,
    );
    let _ = DestroyMenu(menu);
    match cmd.0 as usize {
        CMD_SHOW => {
            SHOW_REQ.store(true, Ordering::SeqCst);
            wake_main();
        }
        CMD_QUIT => {
            QUIT_REQ.store(true, Ordering::SeqCst);
            wake_main();
        }
        _ => {}
    }
}

