//! Win32 杂项：拿 HWND、窗口位置、工作区、开机自启、启动程序。

#![cfg(target_os = "windows")]

use std::path::Path;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::UI::WindowsAndMessaging::{
    LoadImageW, SendMessageW, HICON, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, SWP_FRAMECHANGED,
    SW_SHOW, WM_SETICON, WS_EX_APPWINDOW,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, REG_SZ,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromPoint,
    MonitorFromWindow, SetWindowRgn, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, RGN_OR,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_LBUTTON,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowRect, GetCursorPos, IsWindowVisible, SetWindowLongPtrW, SetWindowPos,
    ShowWindow,
    SystemParametersInfoW, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNOACTIVATE,
    SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNORMAL, SW_SHOWMINIMIZED, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WS_EX_TOOLWINDOW, SHOW_WINDOW_CMD, EnumWindows, GetClassNameW, SetForegroundWindow,
    GWL_STYLE, WS_CAPTION, WS_THICKFRAME, WS_SYSMENU, WS_MINIMIZEBOX, WS_MAXIMIZEBOX,
    GWLP_WNDPROC, WNDPROC, CallWindowProcW, DefWindowProcW, GetWindowThreadProcessId,
};
use windows::Win32::Graphics::Gdi::{
    RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW,
};

pub fn show(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    }
}

/// 直接摆位置 + 改尺寸（拖动边缘缩放用）
pub fn set_rect(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// 收起/展开切换用：先隐藏、再改尺寸（带 SWP_NOCOPYBITS），再显示并强制整窗重绘，
/// 同时让旧位置那块桌面重画一遍。
/// 不这么做的话，窗口从小把手放大成胶囊条时，屏幕上会残留原来那条把手
/// （分层窗口挪走/改尺寸后，它让出来的那块桌面不一定马上重画，就留下「鬼影」；
/// 用户看到的现象就是「胶囊条显示时底下还有一条把手」）。
pub fn set_rect_fresh(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let mut old = RECT::default();
        let had_old = GetWindowRect(hwnd, &mut old).is_ok();
        // 先藏起来再改尺寸：尺寸是一步步改的，藏着改就不会出现「胶囊先被拉成新
        // 宽度、内容还没跟上」的中间帧（用户看到的就是胶囊条在抖）。
        // 标题栏样式位已经在 force_popup_style 里摘干净了，所以这一步不会再
        // 让 DWM 把原生标题栏/窗框画出来
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            w,
            h,
            // 这里绝对不能带 SWP_FRAMECHANGED：它会作废 winit 的「无边框」非客户区计算
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
        if had_old {
            // 桌面窗口（hwnd = None）按旧矩形重画，抹掉原来的把手残影
            let _ = RedrawWindow(
                None,
                Some(&old),
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
    }
}

/// 拖动缩放时抓住鼠标，指针移到窗口外也还能收到位置
pub fn set_capture(hwnd: HWND) {
    unsafe {
        SetCapture(hwnd);
    }
}

pub fn release_capture() {
    unsafe {
        ReleaseCapture();
    }
}

/// 左键还按着吗
pub fn lbutton_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0 }
}

pub fn hwnd_of(frame: &eframe::Frame) -> Option<HWND> {
    let h = frame.window_handle().ok()?;
    match h.as_raw() {
        RawWindowHandle::Win32(w) => Some(HWND(w.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// 不进任务栏（只留托盘）：改完扩展样式再刷新一次，任务栏按钮立刻消失
pub fn set_tool_window(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize),
        );
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        taskbar_delete_tab(hwnd);
    }
}

/// 把这个窗口从任务栏按钮里摘掉（比样式更直接，且不改变可见性）
pub fn taskbar_delete_tab(hwnd: HWND) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
        if let Ok(tbl) = windows::Win32::System::Com::CoCreateInstance::<
            _,
            windows::Win32::UI::Shell::ITaskbarList,
        >(
            &windows::Win32::UI::Shell::TaskbarList,
            None,
            windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
        ) {
            let _ = tbl.HrInit();
            let _ = tbl.DeleteTab(hwnd);
        }
    }
}

use std::sync::atomic::{AtomicIsize, Ordering};

static OLD_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static OUR_WNDPROC: AtomicIsize = AtomicIsize::new(0);

/// 「这层窗口里哪一块能点」：屏幕坐标 (x, y, w, h)。
/// 胶囊条窗口常驻「面板 + 胶囊」的叠放尺寸，面板收起来时上面那一大片是透明的，
/// 这里让透明的地方在系统层面直接穿透给下面的窗口，既不挡桌面点击，
/// 也不会因为「点哪儿都算点在我的窗户上」而误触发拖动。
static HIT_X: AtomicIsize = AtomicIsize::new(i32::MIN as isize);
static HIT_Y: AtomicIsize = AtomicIsize::new(0);
static HIT_W: AtomicIsize = AtomicIsize::new(0);
static HIT_H: AtomicIsize = AtomicIsize::new(0);

pub fn set_hit_rect(x: i32, y: i32, w: i32, h: i32) {
    HIT_X.store(x as isize, Ordering::Relaxed);
    HIT_Y.store(y as isize, Ordering::Relaxed);
    HIT_W.store(w as isize, Ordering::Relaxed);
    HIT_H.store(h as isize, Ordering::Relaxed);
}

const WM_NCHITTEST_MSG: u32 = 0x0084;
/// HTTRANSPARENT：这一下不归我，交给下面的窗口
const HT_TRANSPARENT: isize = -1;

#[repr(C)]
struct StyleStruct {
    style_old: u32,
    style_new: u32,
}

#[repr(C)]
struct StyleChanging {
    cb_size: u32,
    style: StyleStruct,
}

const WM_STYLECHANGING_MSG: u32 = 0x007C;

fn dbg(msg: &str) {
    use std::io::Write;
    if std::env::var("LC_STYLEDBG").is_err() {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::temp_dir().join("lc_style.txt"))
    {
        let _ = writeln!(f, "{msg}");
    }
}

/// 自己的窗口过程：只干一件事 —— 拦住所有「给窗口加回标题栏/厚边框样式位」的改动。
/// 之前是每帧事后摘掉，但改尺寸那一帧里 Windows 已经先按带标题栏的样式把
/// 非客户区算/画了一遍（用户看到的就是点一次「田」字，窗口抖一下、上面冒出一条
/// 『启动器』标题栏）。这里在样式还没落地时就把位抹掉，那一帧就不会有标题栏。
unsafe extern "system" fn launcher_wndproc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_STYLECHANGING_MSG && w.0 as i32 == GWL_STYLE.0 {
            // 实测这个结构体里：偏移 0 = styleOld，偏移 4 = styleNew
            // （cbSize 等字段在它后面）。只读改写 styleNew 这 4 个字节，别碰别处
            let p = l.0 as *mut u32;
            let old = std::ptr::read_unaligned(p);
            let mut new = std::ptr::read_unaligned(p.add(1));
            let frame = WS_CAPTION.0
                | WS_THICKFRAME.0
                | WS_SYSMENU.0
                | WS_MINIMIZEBOX.0
                | WS_MAXIMIZEBOX.0;
            if new & frame != 0 {
                dbg(&format!("STRIP old=0x{old:08X} new=0x{new:08X}"));
                new &= !frame;
                std::ptr::write_unaligned(p.add(1), new);
            }
        }
        if msg == WM_NCHITTEST_MSG {
            // 透明区点击穿透：窗口比实际画出来的东西大得多，别把下面窗口的鼠标吃掉
            let hx = HIT_X.load(Ordering::Relaxed) as i32;
            if hx != i32::MIN {
                let hy = HIT_Y.load(Ordering::Relaxed) as i32;
                let hw = HIT_W.load(Ordering::Relaxed) as i32;
                let hh = HIT_H.load(Ordering::Relaxed) as i32;
                let lv = l.0 as i32;
                let sx = (lv & 0xFFFF) as u16 as i16 as i32;
                let sy = ((lv >> 16) & 0xFFFF) as u16 as i16 as i32;
                let inside = sx >= hx && sx < hx + hw && sy >= hy && sy < hy + hh;
                if !inside {
                    return LRESULT(HT_TRANSPARENT);
                }
            }
        }
        let old = OLD_WNDPROC.load(Ordering::Relaxed);
        let ours = OUR_WNDPROC.load(Ordering::Relaxed);
        if old != 0 && old != ours {
            let f: WNDPROC = std::mem::transmute(old);
            return CallWindowProcW(f, hwnd, msg, w, l);
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

/// 按窗口类名找到本进程自己的主窗口（给启动时的样式监视线程用）
pub fn find_own_window() -> Option<HWND> {
    unsafe {
        let mut found: isize = 0;
        let _ = EnumWindows(
            Some(enum_cb_find),
            LPARAM((&mut found as *mut isize) as isize),
        );
        if found != 0 {
            Some(HWND(found as *mut _))
        } else {
            None
        }
    }
}

unsafe extern "system" fn enum_cb_find(h: HWND, l: LPARAM) -> BOOL {
    unsafe {
        let out = &mut *(l.0 as *mut isize);
        let mut buf = [0u16; 256];
        let n = GetClassNameW(h, &mut buf);
        if n > 0 {
            let name = String::from_utf16_lossy(&buf[..n as usize]);
            if name == "Window Class" {
                let mut wpid: u32 = 0;
                let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                    h,
                    Some(&mut wpid),
                );
                if wpid == windows::Win32::System::Threading::GetCurrentProcessId() {
                    *out = h.0 as isize;
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }
}

/// 装一次窗口过程钩子（只装一次；多线程同时调用也安全）
pub fn hook_style(hwnd: HWND) {
    static INSTALLING: AtomicIsize = AtomicIsize::new(0);
    unsafe {
        // 只允许一个线程进来装；装过就直接返回，绝不重复链式挂接
        if INSTALLING
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        OUR_WNDPROC.store(launcher_wndproc as usize as isize, Ordering::SeqCst);
        let ours = OUR_WNDPROC.load(Ordering::SeqCst);
        let cur = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur == 0 || cur == ours {
            return;
        }
        // 先把原窗口过程记下来，再挂自己的，避免中间有消息进来时找不到下游
        OLD_WNDPROC.store(cur, Ordering::SeqCst);
        let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ours);
        dbg(&format!("HOOK installed old=0x{cur:08X}"));
    }
}

/// 把窗口样式里的「标题栏 / 厚边框」位彻底摘掉。
/// winit 只是靠 WM_NCCALCSIZE 让客户区盖满整个窗口，样式里其实还留着 WS_CAPTION，
/// 所以一旦 DWM 重新算一次非客户区（改尺寸、显示窗口、改扩展样式都可能触发），
/// 它就会照着 WS_CAPTION 把原生标题栏和那圈方框画出来 —— 用户看到的就是
/// 「窗口外面多一圈方框、还带个『启动器』标题栏」。摘掉这些位之后，
/// 就算重新算，也没有标题栏可画。
pub fn force_popup_style(hwnd: HWND) {
    unsafe {
        let st = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let frame = (WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0) as isize;
        if st & frame != 0 {
            SetWindowLongPtrW(hwnd, GWL_STYLE, st & !frame);
            // 只在真的改了样式位时刷一次非客户区；改完就不再有标题栏可画
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// 每帧校正一次：winit/eframe 之后会把 WS_EX_APPWINDOW 加回来，这里强制压掉
pub fn ensure_tool_window(hwnd: HWND) {
    unsafe {
        hook_style(hwnd);
        force_popup_style(hwnd);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let want = (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        if want != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            // 这里也不带 SWP_FRAMECHANGED：每帧都刷一次非客户区，会把原生的
            // 标题栏/窗框重新画出来。扩展样式本身改完就生效，不需要重算边框
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            // 这里不隐藏窗口，避免偶发把面板藏起来；摘按钮交给 ITaskbarList
            taskbar_delete_tab(hwnd);
            let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(8)); // SW_SHOWNA
        }
    }
}

/// 去掉 DWM 给窗口自己画的那圈边框和圆角
/// （否则窗口的方形边框会在四角露出一条和面板圆角不同半径的弧线）
pub fn no_dwm_frame(hwnd: HWND) {
    unsafe {
        // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_DONOTROUND = 1
        let pref: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33),
            &pref as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        // DWMWA_BORDER_COLOR = 34, DWMWA_COLOR_NONE = 0xFFFFFFFE
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(34),
            &none as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// 用圆角窗口区域把 DWM 自己画的那圈 1px 方形边框裁掉。
/// DWM 的边框永远贴在窗口矩形的最外一圈、而且是直角，和我们画的圆角对不上，
/// 于是四角会多出一层“方角层”。把窗口本体的形状改成圆角矩形后，那圈边线就跟着圆角走了。
/// 把「这一帧真正画了东西的地方」设成窗口区域（窗口坐标，单位像素）。
///
/// 为什么不用 WM_NCHITTEST 返回 HTTRANSPARENT：那个只在**同一个线程**的窗口之间
/// 传递，跨进程根本不管用 —— 实测点在透明区上按一下，下面的资源管理器收不到消息。
/// 改成给窗口设区域之后，鼠标落在区域外面时系统根本不把这一下算给本窗口，
/// 点击就直接落到下面的窗口去了。
///
/// rects 为空 = 整个窗口都算（面板打开时用）。
pub fn set_window_region(hwnd: HWND, w: i32, h: i32, rects: &[(i32, i32, i32, i32)], r: i32) {
    unsafe {
        if rects.is_empty() {
            let r = r.max(0).min(w.min(h) / 2);
            // 从 y=1 起算：DWM 会在窗口最上一行画一条 1px 边框，这一行我们画不上去
            let rgn = CreateRoundRectRgn(0, 1, w + 1, h + 1, r * 2, r * 2);
            if !rgn.is_invalid() {
                let _ = SetWindowRgn(hwnd, Some(rgn), true);
            }
            return;
        }
        let acc = CreateRectRgn(0, 0, 0, 0);
        if acc.is_invalid() {
            return;
        }
        for (x, y, rw, rh) in rects {
            let rr = r.max(0).min((*rw).min(*rh) / 2);
            let part = CreateRoundRectRgn(*x, *y, x + rw, y + rh, rr * 2, rr * 2);
            if part.is_invalid() {
                continue;
            }
            let _ = CombineRgn(Some(acc), Some(acc), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        if SetWindowRgn(hwnd, Some(acc), true) == 0 {
            let _ = DeleteObject(acc.into());
        }
    }
}

/// 设置窗口图标（Alt+Tab / 任务管理器里看到的那个）
pub fn set_app_icon(hwnd: HWND, ico: &Path) {
    unsafe {
        let f = HSTRING::from(ico.as_os_str());
        if let Ok(h) = LoadImageW(
            None,
            &f,
            IMAGE_ICON,
            0,
            0,
            LR_LOADFROMFILE | LR_DEFAULTSIZE,
        ) {
            let icon = HICON(h.0);
            SendMessageW(hwnd, WM_SETICON, Some(WPARAM(1)), Some(LPARAM(icon.0 as isize)));
            SendMessageW(hwnd, WM_SETICON, Some(WPARAM(0)), Some(LPARAM(icon.0 as isize)));
        }
    }
}

/// 从 ico 文件加载 HICON（给托盘用）
pub fn load_icon(ico: &Path) -> Option<HICON> {
    unsafe {
        let f = HSTRING::from(ico.as_os_str());
        LoadImageW(
            None,
            &f,
            IMAGE_ICON,
            32,
            32,
            LR_LOADFROMFILE,
        )
        .ok()
        .map(|h| HICON(h.0))
    }
}

pub fn get_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

pub fn move_to(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// 置顶开关。关掉置顶要用 HWND_NOTOPMOST（正常层次），
/// 不能用 HWND_BOTTOM——后者会把窗口塞到所有窗口最底下，看起来就像应用消失了
pub fn set_topmost(hwnd: HWND, on: bool) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// 屏幕工作区（不含任务栏）：(l, t, r, b)
pub fn work_area() -> (i32, i32, i32, i32) {
    unsafe {
        let mut r = RECT::default();
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut r as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_ok() && r.right > r.left {
            (r.left, r.top, r.right, r.bottom)
        } else {
            (0, 0, 1920, 1080)
        }
    }
}

/// 窗口当前所在那块显示器的工作区（多屏时不能再用主屏的工作区去夹窗口，
/// 否则拖到副屏会被拽回主屏）
pub fn work_area_of(hwnd: HWND) -> (i32, i32, i32, i32) {
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        monitor_work_area(mon).unwrap_or_else(work_area)
    }
}

/// 某个屏幕坐标点所在那块显示器的工作区
pub fn work_area_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
    unsafe {
        let p = POINT { x, y };
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        monitor_work_area(mon).unwrap_or_else(work_area)
    }
}

fn monitor_work_area(mon: HMONITOR) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        if mon.0.is_null() {
            return None;
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let r = mi.rcWork;
            if r.right > r.left && r.bottom > r.top {
                return Some((r.left, r.top, r.right, r.bottom));
            }
        }
        None
    }
}

/// 6= minimizes, 3= maximize, 9= restore, 0= hide
pub fn show_window(hwnd: HWND, cmd: i32) {
    unsafe {
        let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(cmd));
    }
}

pub fn maximize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MAXIMIZE);
    }
}

pub fn restore(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    }
}

pub fn minimize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

/// 隐藏到通知区域（不是最小化，避免系统把窗口缩成一条）
pub fn hide(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn is_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

/// 屏幕坐标下的鼠标位置
pub fn cursor_pos() -> (i32, i32) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        (p.x, p.y)
    }
}
pub fn system_dark() -> bool {
    const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, KEY, Some(0), KEY_QUERY_VALUE, &mut key).is_err() {
            return false;
        }
        let mut val: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut ty = windows::Win32::System::Registry::REG_VALUE_TYPE::default();
        let ok = RegQueryValueExW(
            key,
            w!("AppsUseLightTheme"),
            None,
            Some(&mut ty),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        ok.is_ok() && ty == REG_DWORD && val == 0
    }
}

/// 按启动位置算窗口坐标；remember 用配置里的坐标，其余按工作区算。
/// flush=true 用于胶囊条：贴着工作区边（不留 40px 内缩），面板才留内缩
pub fn place(hwnd: HWND, pos: &str, w: i32, h: i32, cfg_x: i32, cfg_y: i32, flush: bool) {
    // 按窗口当前所在的那块屏幕摆，多屏时不会跑到主屏去
    let (wl, wt, wr, wb) = work_area_of(hwnd);
    let pad = 40.0;
    let (x, y) = match pos {
        "bottom" => ((wl + wr - w) / 2, wb - h - if flush { 0 } else { 40 }),
        "top" => ((wl + wr - w) / 2, wt + if flush { 0 } else { 40 }),
        "topleft" => (wl + 24, wt + if flush { 0 } else { 24 }),
        "bottomleft" => (wl + 24, wb - h - if flush { 0 } else { 24 }),
        "topright" => (wr - w - 24, wt + if flush { 0 } else { 24 }),
        "bottomright" => (wr - w - 24, wb - h - if flush { 0 } else { 24 }),
        "remember" if cfg_x != i32::MIN => (cfg_x, cfg_y),
        _ => ((wl + wr - w) / 2, (wt + wb - h) / 2),
    };
    let _ = pad;
    move_to(hwnd, x, y);
}

pub fn launch(path: &Path) {
    unsafe {
        let f = HSTRING::from(path.as_os_str());
        let _ = ShellExecuteW(None, w!("open"), &f, None, None, SW_SHOWNORMAL);
    }
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("LauncherPanelEgui");

pub fn set_autostart(enable: bool) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            Some(0),
            KEY_SET_VALUE,
            &mut key,
        )
        .is_err()
        {
            return;
        }
        if enable {
            let exe = std::env::current_exe().unwrap_or_default();
            let mut val: Vec<u16> = format!("\"{}\"", exe.display())
                .encode_utf16()
                .collect();
            val.push(0);
            let bytes = std::slice::from_raw_parts(
                val.as_ptr() as *const u8,
                val.len() * std::mem::size_of::<u16>(),
            );
            let _ = RegSetValueExW(key, RUN_NAME, Some(0), REG_SZ, Some(bytes));
        } else {
            let _ = RegDeleteValueW(key, RUN_NAME);
        }
        let _ = RegCloseKey(key);
    }
}

// ---------- 单实例（不允许开第二个） ----------

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        lpMutexAttributes: *const core::ffi::c_void,
        bInitialOwner: i32,
        lpName: *const u16,
    ) -> isize;
}

unsafe extern "system" fn find_cb(h: HWND, _l: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(h, &mut buf);
    if n > 0 && &buf[..n as usize] == "Window Class".encode_utf16().collect::<Vec<_>>().as_slice()
    {
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_ok() {
            let _ = ShowWindow(h, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(h);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            return BOOL(0);
        }
    }
    BOOL(1)
}

/// 已经有一个实例在跑吗？是的话把那个窗口叫到前台，返回 false 让本进程退出。
pub fn already_running(name: &str) -> bool {
    unsafe {
        let mut wname: Vec<u16> = name.encode_utf16().collect();
        wname.push(0);
        let h = CreateMutexW(std::ptr::null(), 1, wname.as_ptr());
        if h == 0 {
            return false;
        }
        // 句柄故意不关：进程活着就一直占着这个名字
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        let _ = EnumWindows(Some(find_cb), LPARAM(0));
        true
    }
}

