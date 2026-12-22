//! 托盘图标：Shell_NotifyIcon + 自己的隐藏消息窗口 + 右键菜单。
//!
//! GPUI 没有托盘能力，这里起一条独立的 win32 线程跑消息循环；
//! 菜单点击通过 mpsc 把命令发回 UI 线程处理。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc::Sender, Arc, Mutex, OnceLock};

use crate::win;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
    NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetMessageW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, TrackPopupMenu, TranslateMessage, IDI_APPLICATION, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Show,
    Quit,
    ToggleEdge,
    ToggleAutoStart,
    ToggleTopmost,
    ToggleTray,
}

pub struct TrayState {
    pub tx: Sender<TrayEvent>,
    pub edge: Arc<AtomicBool>,
    pub boot: Arc<AtomicBool>,
    pub topmost: Arc<AtomicBool>,
    pub tray: Arc<AtomicBool>,
}

static STATE: OnceLock<Mutex<Option<TrayState>>> = OnceLock::new();
/// 托盘窗口句柄 + 图标句柄（动态显示/隐藏要用）。存 isize 因为 HWND 不是 Send
static ICON: OnceLock<Mutex<Option<(isize, isize)>>> = OnceLock::new();
const WM_TRAY: u32 = WM_APP + 1;
const WM_TRAY_VISIBLE: u32 = WM_APP + 2;

fn icon_cell() -> &'static Mutex<Option<(isize, isize)>> {
    ICON.get_or_init(|| Mutex::new(None))
}

/// 按当前保存的句柄造一份托盘图标数据
unsafe fn icon_data() -> Option<NOTIFYICONDATAW> {
    let (hwnd, hicon) = (*icon_lock())?;
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(hwnd as *mut core::ffi::c_void),
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: windows::Win32::UI::WindowsAndMessaging::HICON(hicon as *mut core::ffi::c_void),
        ..Default::default()
    };
    let tip = wide("快捷启动面板");
    for (i, unit) in tip.iter().take(127).enumerate() {
        data.szTip[i] = *unit;
    }
    Some(data)
}

/// 动态显示/隐藏托盘图标（设置里关掉「在通知区域显示图标」时用）
pub fn set_visible(visible: bool) {
    if let Some((hwnd, _)) = *icon_lock() {
        let _ = unsafe {
            PostMessageW(
                Some(HWND(hwnd as *mut core::ffi::c_void)),
                WM_TRAY_VISIBLE,
                WPARAM(visible as usize),
                LPARAM(0),
            )
        };
    }
}

fn state() -> &'static Mutex<Option<TrayState>> {
    STATE.get_or_init(|| Mutex::new(None))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // 回调函数里 panic 会直接 abort 整个进程，这里兜一层
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        wndproc_inner(hwnd, msg, wparam, lparam)
    }));
    result.unwrap_or(LRESULT(0))
}

/// 锁被毒掉也别 panic，直接拿里面的值
fn state_lock() -> std::sync::MutexGuard<'static, Option<TrayState>> {
    state().lock().unwrap_or_else(|e| e.into_inner())
}

fn icon_lock() -> std::sync::MutexGuard<'static, Option<(isize, isize)>> {
    icon_cell().lock().unwrap_or_else(|e| e.into_inner())
}

unsafe fn wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            // NOTIFYICON_VERSION_4 下，鼠标事件放在 lParam 的低 16 位里，
            // 右键给的是 WM_CONTEXTMENU（不是 WM_RBUTTONUP），左右键单击则是 NIN_SELECT
            let event = (lparam.0 as u32) & 0xFFFF;
            if event == WM_LBUTTONDBLCLK
                || event == win::NIN_SELECT
                || event == win::WM_LBUTTONUP_MSG
            {
                if let Some(s) = state_lock().as_ref() {
                    let _ = s.tx.send(TrayEvent::Show);
                }
            } else if event == WM_RBUTTONUP
                || event == win::WM_CONTEXTMENU_MSG
                || event == win::WM_RBUTTONDOWN_MSG
            {
                unsafe { show_menu(hwnd) };
            }
            LRESULT(0)
        }
        WM_TRAY_VISIBLE => {
            let visible = wparam.0 != 0;
            if let Some(data) = unsafe { icon_data() } {
                let cmd = if visible { NIM_ADD } else { NIM_DELETE };
                let _ = unsafe { Shell_NotifyIconW(cmd, &data) };
                if visible {
                    let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
                }
            }
            if let Some(s) = state_lock().as_ref() {
                s.tray.store(visible, Ordering::Relaxed);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if let Some(s) = state_lock().as_ref() {
                let ev = match id {
                    1 => Some(TrayEvent::Show),
                    2 => Some(TrayEvent::ToggleEdge),
                    3 => Some(TrayEvent::ToggleAutoStart),
                    4 => Some(TrayEvent::ToggleTopmost),
                    5 => Some(TrayEvent::ToggleTray),
                    6 => Some(TrayEvent::Quit),
                    _ => None,
                };
                if let Some(ev) = ev {
                    let _ = s.tx.send(ev);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 右键菜单：每次现建现删，勾选状态直接读原子变量
unsafe fn show_menu(hwnd: HWND) {
    let (edge, boot, topmost, tray_on) = match state_lock().as_ref() {
        Some(s) => (
            s.edge.load(Ordering::Relaxed),
            s.boot.load(Ordering::Relaxed),
            s.topmost.load(Ordering::Relaxed),
            s.tray.load(Ordering::Relaxed),
        ),
        None => return,
    };

    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };

    let texts = [
        (1u32, "显示面板", false, false),
        (2u32, "贴边自动收起", edge, false),
        (3u32, "开机启动", boot, false),
        (4u32, "保持置顶", topmost, false),
        (5u32, "在通知区域显示图标", tray_on, false),
        (0u32, "", false, true),
        (6u32, "退出", false, false),
    ];

    for (id, label, checked, sep) in texts {
        if sep {
            let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
            continue;
        }
        let mut flags = MF_STRING;
        if checked {
            flags |= MF_CHECKED;
        }
        let w = wide(label);
        let _ = unsafe { AppendMenuW(menu, flags, id as usize, PCWSTR(w.as_ptr())) };
    }

    unsafe { SetForegroundWindow(hwnd) };
    // 菜单要弹在鼠标那儿，不能固定 0,0
    let (cxp, cyp) = win::cursor_pos();
    let cmd = unsafe {
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            cxp,
            cyp,
            Some(0),
            hwnd,
            None,
        )
    };
    // 关掉菜单后补一条空消息，否则菜单会「粘」在屏幕上
    let _ = unsafe { PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(cmd.0 as usize), LPARAM(0)) };
    let _ = unsafe { DestroyMenu(menu) };
    let _ = unsafe { PostMessageW(Some(hwnd), 0, WPARAM(0), LPARAM(0)) };
}

/// 在独立线程里常驻托盘；返回 false 表示创建失败（不影响主界面）
pub fn spawn(state_in: TrayState) -> bool {
    *state().lock().unwrap() = Some(state_in);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();

    std::thread::Builder::new()
        .name("tray".into())
        .spawn(move || unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let class_name = wide("LauncherTrayWnd");

            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                let _ = ready_tx.send(false);
                return;
            }

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
            .unwrap_or_default();

            if hwnd.is_invalid() {
                let _ = ready_tx.send(false);
                return;
            }

            let icon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
            let tip = wide("快捷启动面板");

            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAY,
                hIcon: icon,
                ..Default::default()
            };
            for (i, unit) in tip.iter().take(127).enumerate() {
                data.szTip[i] = *unit;
            }

            if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                let _ = ready_tx.send(false);
                return;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
            *icon_lock() = Some((hwnd.0 as isize, icon.0 as isize));
            let _ = ready_tx.send(true);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            let _ = DestroyWindow(hwnd);
        })
        .ok();

    ready_rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or(false)
}

/// 退出前把图标从通知区域摘掉，别留个死图标
pub fn remove() {
    // 托盘线程里的消息循环会在进程退出时一起结束，这里只清状态
    *state().lock().unwrap() = None;
}
