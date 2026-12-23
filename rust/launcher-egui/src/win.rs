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
use windows::Win32::Graphics::Dwm::{
    DwmEnableBlurBehindWindow, DwmSetWindowAttribute, DWM_BLURBEHIND, DWM_BB_BLURREGION,
    DWM_BB_ENABLE, DWMWINDOWATTRIBUTE,
};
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
    WS_EX_TOOLWINDOW, SHOW_WINDOW_CMD, EnumWindows, GetClassNameW, GetWindowTextLengthW,
    SetForegroundWindow,
    GWL_STYLE, WS_CAPTION, WS_CHILD, WS_POPUP, WS_THICKFRAME, WS_SYSMENU, WS_MINIMIZEBOX,
    WS_MAXIMIZEBOX,
    GWLP_WNDPROC, WNDPROC, CallWindowProcW, DefWindowProcW, GetWindowThreadProcessId, FindWindowW,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW,
};

/// 用 GDI 直接往窗口表面刷一层深色。
/// DWM 在「窗口刚显示 / 区域刚变大 / 刚取消隐身」那一帧摆的白底占位，其实就是
/// 窗口表面里还没有画面的部分（默认是白的）。这里提前把整块表面用深色填掉，
/// 那一下占位就变成深色块，贴在深色胶囊/面板上肉眼基本看不出来。
pub fn prefill_dark(hwnd: HWND) {
    unsafe {
        use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, HBRUSH};
        use windows::Win32::Graphics::Gdi::GetDC;
        use windows::Win32::Foundation::RECT as FRECT;
        let mut rc = FRECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let dc = GetDC(Some(hwnd));
        if dc.is_invalid() {
            return;
        }
        let br: HBRUSH = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001E160E));
        let fill = FRECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        let _ = FillRect(dc, &fill, br);
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(br.0));
        let _ = windows::Win32::Graphics::Gdi::ReleaseDC(Some(hwnd), dc);
        trace("PREFILL dark");
    }
}

/// 把窗口类的背景刷换成深色。
/// 起因：DWM 在「窗口刚显示 / 区域刚变大 / 刚取消 DWM 隐身」的那一帧，
/// 会先用窗口类的背景刷（默认是白色）填一遍占位画面 —— 用户看到的就是白块/白窗。
/// 换成和胶囊同一档深色之后，这一帧占位就是深色块，贴在胶囊/面板上几乎看不出来。
pub fn set_dark_class_brush(hwnd: HWND) {
    unsafe {
        let r = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001E160E)); // RGB(14,22,30)
        if !r.is_invalid() {
            // GCLP_HBRBACKGROUND = -10
            let _ = windows::Win32::UI::WindowsAndMessaging::SetClassLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GET_CLASS_LONG_INDEX(-10),
                r.0 as isize,
            );
            trace("DARK CLASS BRUSH set");
        }
    }
}

/// 显示窗口但不抢焦点（启动完成后再露出来用）
pub fn show_no_activate(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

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
    trace(&format!("SETRECTFRESH {x},{y} {w}x{h} vis={}", unsafe {
        IsWindowVisible(hwnd).as_bool()
    }));
    unsafe {
        let mut old = RECT::default();
        let had_old = GetWindowRect(hwnd, &mut old).is_ok();
        // 位置尺寸都没变就别折腾：hide/show 一次会让 DWM 丢掉已合成内容，闪一帧白
        if old.left == x && old.top == y && old.right - old.left == w && old.bottom - old.top == h {
            return;
        }
        // 关键：启动阶段窗口还是隐藏的（预热中），这里绝不能顺手把它显示出来，
        // 否则会先闪一个「白底 + 原生标题栏」的空窗口
        let was_vis = IsWindowVisible(hwnd).as_bool();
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
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
        }
        // 只有本来就在屏幕上的窗口才需要重新显示；隐藏中的（启动预热）保持隐藏，
        // 等 ui() 里画完第一帧、把区域设好之后再 show_no_activate
        if was_vis {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            // 不带 RDW_ERASE：一擦背景就会走 WM_ERASEBKGND，那一下就是白块
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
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

static OUR_WNDPROC: AtomicIsize = AtomicIsize::new(0);
/// 每个自己窗口的原窗口过程（现在有菜单/胶囊/把手三个窗口，不能只存一个）
static OLDS: std::sync::Mutex<Vec<(isize, isize)>> = std::sync::Mutex::new(Vec::new());

fn old_proc_of(hwnd: isize) -> isize {
    OLDS
        .lock()
        .ok()
        .and_then(|v| v.iter().find(|(h, _)| *h == hwnd).map(|(_, p)| *p))
        .unwrap_or(0)
}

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

static TRACE_T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// 调试追踪：LC_TRACE=<文件> 时把窗口消息/关键动作按毫秒记下来
pub fn trace(msg: &str) {
    use std::io::Write;
    let path = match std::env::var("LC_TRACE") {
        Ok(v) => v,
        Err(_) => return,
    };
    let t0 = TRACE_T0.get_or_init(std::time::Instant::now);
    let ms = t0.elapsed().as_millis();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "[{ms:6}] {msg}");
    }
}

/// 显示闸门：0 = 还没准备好，任何「显示窗口」的请求都挡回去；
/// 1 = 允许显示。winit/eframe 在建好窗口后会自己 ShowWindow 一次，
/// 那时第一帧还没画，屏幕上就是一个白底空窗（还带原生标题栏）。用闸门挡住。
static SHOW_GATE: AtomicIsize = AtomicIsize::new(0);

static SEEDED: AtomicIsize = AtomicIsize::new(0);

/// 建窗线程把区域缩成 1×1 时置 1；ui() 侧取走这个标记后把真形状再设一遍。
/// 这是个竞态：建窗线程和第一帧谁后跑不一定，之前只有「区域变了才重设」，
/// 建窗线程后跑就会把窗口永远停在 1×1（窗口「在」但屏幕上什么都没有、也点不到）。
static SEED_PENDING: AtomicIsize = AtomicIsize::new(0);

pub fn take_seed_pending() -> bool {
    SEED_PENDING.swap(0, Ordering::SeqCst) != 0
}

pub fn seed_pending() -> bool {
    SEED_PENDING.load(Ordering::SeqCst) != 0
}

/// 建窗时的「先藏住」处理（只做一次）。
///
/// 老做法是把窗口区域缩成 1×1，等 ui() 画过几帧再放大回真形状。这套方案在
/// Win10/11 上有个副作用：区域放大那一瞬间，新露出来的那一大块在 DWM 里还没有
/// 已合成的画面，会先摆一帧白底 —— 用户看到的就是「启动时一块白板闪一下就没了」。
/// （和当年「打开菜单闪一下亮白边」是同一类毛病。）
///
/// 现在窗口是 WS_POPUP + 分层窗口，整体 alpha 压到 1/255 就已经完全看不见了，
/// 不需要再靠区域去剪。所以这里只确认一遍 alpha，**不动区域**：区域自始至终
/// 等于整窗，启动过程中就不会有「新露出来的那块」。
pub fn seed_tiny_region(hwnd: HWND) {
    if SEEDED.swap(1, Ordering::SeqCst) != 0 {
        return;
    }
    set_alpha(hwnd, 1);
    trace("SEED alpha-only (no region shrink)");
}

pub fn open_show_gate() {
    SHOW_GATE.store(1, Ordering::SeqCst);
}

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
const WM_ERASEBKGND_MSG: u32 = 0x0014;
const WM_NCPAINT_MSG: u32 = 0x0085;
const WM_NCLBUTTONDOWN_MSG: u32 = 0x00A1;
const WM_NCACTIVATE_MSG: u32 = 0x0086;
/// Win10/11 的 UAH（User Access Helper）在窗口被激活时会单独发这两条消息，
/// 让窗口「用自己的主题画标题栏 / 边框」。它们**不看样式位**，就算 WS_CAPTION
/// 早被摘掉也照画不误 —— 这就是「点一下标题栏/田字，窗口上方冒出一条带
/// 『启动器』『LC-Capsule』字样的浅色条、还多一圈方框」的真正来源。
const WM_NCUAHDRAWCAPTION_MSG: u32 = 0x0AE3;
const WM_NCUAHDRAWFRAME_MSG: u32 = 0x0AE4;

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
            // winit 每帧都会把自己的样式重新套一遍，套的时候不带 WS_POPUP。
            // 在这里顺手补上（而不是等下一帧再去补），DWM 算非客户区的那个瞬间
            // 看到的就已经是 POPUP 样式，不会有机会画出一圈边框。
            if new & WS_POPUP.0 == 0 {
                new = (new & !WS_CHILD.0) | WS_POPUP.0;
                std::ptr::write_unaligned(p.add(1), new);
            }
        }
        if msg == 0x0018 && w.0 != 0 && SHOW_GATE.load(Ordering::SeqCst) == 0 {
            // 闸门关着：先把整体 alpha 压到看不见，再把窗口藏回去，等于没显示过
            trace("GATE hide (blocked show)");
            set_alpha(hwnd, 1);
            let _ = ShowWindow(hwnd, SW_HIDE);
            return LRESULT(0);
        }
        match msg {
            0x0018 => trace(&format!("MSG SHOWWINDOW w={}", w.0)),
            0x0014 => trace("MSG ERASEBKGND"),
            0x0085 => trace("MSG NCPAINT"),
            0x0047 => trace("MSG WINDOWPOSCHANGED"),
            0x007C => trace(&format!("MSG STYLECHANGING styleNew=0x{:08X}", std::ptr::read_unaligned((l.0 as *const u32).add(1)))),
            0x007D => trace(&format!("MSG STYLECHANGED styleNew=0x{:08X}", std::ptr::read_unaligned((l.0 as *const u32).add(1)))),
            0x0083 => trace("MSG NCCALCSIZE"),
            0x0005 => trace("MSG SIZE"),
            0x000F => trace("MSG PAINT"),
            0x0010 => trace("MSG CLOSE"),
            0x0086 => trace("MSG ACTIVATE"),
            _ => {}
        }
        if msg == WM_NCUAHDRAWCAPTION_MSG || msg == WM_NCUAHDRAWFRAME_MSG {
            // UAH 要求「把标题栏/边框画出来」：一律拒绝，屏幕上一个像素都不给它画。
            // 这是激活瞬间那条浅色标题条的直接来源，必须在这里拦掉。
            trace(if msg == WM_NCUAHDRAWCAPTION_MSG {
                "BLOCK NCUAHDRAWCAPTION"
            } else {
                "BLOCK NCUAHDRAWFRAME"
            });
            return LRESULT(0);
        }
        if msg == WM_NCACTIVATE_MSG {
            // 激活/失活不让系统重画非客户区（DefWindowProc 会顺手画标题栏）。
            // 返回 TRUE = 已经处理好，系统就不再画边框；内容我们自己每帧重画。
            trace("BLOCK NCACTIVATE repaint");
            return LRESULT(1);
        }
        if msg == WM_ERASEBKGND_MSG {
            // 背景一律不擦：窗口类的背景刷是白色的，交给它擦就是用户看到的白块/白窗
            return LRESULT(1);
        }
        if msg == WM_NCLBUTTONDOWN_MSG || msg == WM_NCPAINT_MSG {
            // 非客户区（理论上没有，但 DWM 偶尔还是会走一趟）也不用系统画
            if msg == WM_NCPAINT_MSG {
                return LRESULT(0);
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
        let old = old_proc_of(hwnd.0 as isize);
        let ours = OUR_WNDPROC.load(Ordering::Relaxed);
        if old != 0 && old != ours {
            let f: WNDPROC = std::mem::transmute(old);
            return CallWindowProcW(f, hwnd, msg, w, l);
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

/// 按标题找本进程自己创建的窗口（每个 UI 都是独立窗口，靠标题区分）
pub fn find_by_title(title: &str) -> Option<HWND> {
    unsafe {
        let t = HSTRING::from(title);
        let h = FindWindowW(None, &t).ok()?;
        // 必须是自己进程的窗口（同标题别的进程也可能有）
        let mut pid: u32 = 0;
        let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
            h,
            Some(&mut pid),
        );
        if pid == windows::Win32::System::Threading::GetCurrentProcessId() {
            Some(h)
        } else {
            None
        }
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
                    // winit 在同一个类名下还会建一个隐藏的「事件目标」窗口（16×16、没标题）。
                    // 它排在前面，不能把它当成主窗口去改样式，否则真正的窗口反而没人管。
                    // 这里只认「有标题 + 面积像个真窗口」的那个。
                    if GetWindowTextLengthW(h) > 0 {
                        let mut r = RECT::default();
                        if GetWindowRect(h, &mut r).is_ok()
                            && r.right - r.left >= 64
                            && r.bottom - r.top >= 24
                        {
                            *out = h.0 as isize;
                            return BOOL(0);
                        }
                    }
                }
            }
        }
        BOOL(1)
    }
}

/// 装一次窗口过程钩子（只装一次；多线程同时调用也安全）
pub fn hook_style(hwnd: HWND) {
    unsafe {
        // 三个窗口（菜单/胶囊/把手）各自装一次；同一个窗口重复调用不重复挂接
        OUR_WNDPROC.store(launcher_wndproc as usize as isize, Ordering::SeqCst);
        let ours = OUR_WNDPROC.load(Ordering::SeqCst);
        let cur = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur == 0 || cur == ours {
            return;
        }
        // 先把原窗口过程记下来（按窗口分别记），再挂自己的
        if let Ok(mut v) = OLDS.lock() {
            if let Some(e) = v.iter_mut().find(|(h, _)| *h == hwnd.0 as isize) {
                e.1 = cur;
            } else {
                v.push((hwnd.0 as isize, cur));
            }
        }
        let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ours);
        set_dark_class_brush(hwnd);
        // 装钩子的这一刻就把窗口做成「不可见的分层窗口」+ 1×1 区域：
        // 这是我们在自己线程上能拿到 hwnd 的最早时刻，之后无论 winit 还是别的
        // 东西去 ShowWindow，屏幕上都不会先冒出一块白底
        set_alpha(hwnd, 1);
        seed_tiny_region(hwnd);
        dbg(&format!("HOOK installed old=0x{cur:08X}"));
    }
}

/// 把窗口样式里的「标题栏 / 厚边框」位彻底摘掉。
/// winit 只是靠 WM_NCCALCSIZE 让客户区盖满整个窗口，样式里其实还留着 WS_CAPTION，
/// 所以一旦 DWM 重新算一次非客户区（改尺寸、显示窗口、改扩展样式都可能触发），
/// 它就会照着 WS_CAPTION 把原生标题栏和那圈方框画出来 —— 用户看到的就是
/// 「窗口外面多一圈方框、还带个『启动器』标题栏」。摘掉这些位之后，
/// 就算重新算，也没有标题栏可画。
/// 让 DWM 彻底不渲染这个窗口的非客户区（标题栏 / 边框 / 圆角阴影）。
/// 只靠摘样式位不够：DWM 建窗那一刻会缓存一份「frame 样式」，窗口被激活时
/// 会照缓存再画一遍标题栏。这条属性把 NC 渲染整个关掉（同一个 hwnd 只设一次）。
pub fn no_nc_rendering(hwnd: HWND) {
    static DONE: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(Vec::new());
    let key = hwnd.0 as isize;
    if let Ok(mut v) = DONE.lock() {
        if v.contains(&key) {
            return;
        }
        v.push(key);
    }
    unsafe {
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
        // DWMWA_NCRENDERING_POLICY = 2, DWMNCRP_DISABLED = 1
        let disabled: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(2),
            &disabled as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// 强制 DWM 把这个窗口的 frame 按「现在」的样式重新生成一遍。
/// 光把 WS_CAPTION 摘掉不够：DWM 在建窗那一刻就把带标题栏的 frame 缓存下来了，
/// 之后窗口第一次真正显示时它照缓存摆一遍 —— 用户看到的就是启动时/切换样式时
/// 屏幕上多出来一条浅色「启动器」标题条。改 1 像素尺寸 + FRAMECHANGED 会让 DWM
/// 丢掉旧 frame 重算，此时样式里已经没有标题栏，重算出来就是干净的。
/// 调用时机必须是在窗口「还看不见」的时候（alpha=1 + 区域 1×1），否则会闪。
pub fn rebuild_frame(hwnd: HWND) {
    if let Some((x, y, w, hh)) = get_rect(hwnd) {
        unsafe {
            use windows::Win32::Graphics::Dwm::DwmFlush;
            use windows::Win32::Graphics::Gdi::{
                RedrawWindow, RDW_FRAME, RDW_INVALIDATE, RDW_UPDATENOW,
            };
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                w + 1,
                hh,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                w,
                hh,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW);
            let _ = DwmFlush();
        }
        trace("REBUILD frame");
    }
}

pub fn force_popup_style(hwnd: HWND) {
    // 只改我们自己的三个顶层窗口：winit 的隐藏「事件目标」窗口没有标题，
    // 给它加 WS_POPUP 没有意义，还可能影响它自己的消息处理，直接跳过
    if unsafe { GetWindowTextLengthW(hwnd) } == 0 {
        return;
    }
    no_nc_rendering(hwnd);
    unsafe {
        let st = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let frame = (WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0) as isize;
        // 只摘位还不够：只要窗口不是 WS_POPUP，DWM 就会把它当成「带边框的顶层窗口」，
        // 给它合成一圈细边框，而且建窗那一瞬间的 NC frame（含标题凭条）会被缓存下来，
        // 之后显示时照缓存摆一遍 —— 用户看到的就是「启动/点一下冒出一条带『启动器』
        // 字样的浅色条 + 一圈外框」。把窗口真正改成 WS_POPUP，DWM 就不再给它画任何
        // 非客户区，连缓存里也不会有。
        let mut want = st & !frame;
        if want & WS_POPUP.0 as isize == 0 {
            want &= !(WS_CHILD.0 as isize);
            want |= WS_POPUP.0 as isize;
        }
        if want != st {
            trace(&format!("STRIPSTYLE old=0x{:08X} new=0x{:08X}", st, want));
            SetWindowLongPtrW(hwnd, GWL_STYLE, want);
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
            // 只有已经显示过的窗口才需要再确认一次显示状态。
            // 隐藏中的（启动预热阶段）绝不能在这里被显示出来，否则第一帧还没画，
            // 屏幕上就是一个「白底 + 原生标题栏」的空窗口
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(8)); // SW_SHOWNA
            }
            trace("ENSURE_TOOL_WINDOW style/ex changed");
        }
    }
}


/// DWM 隐身（cloak）：窗口照常绘制、照常合成，但屏幕上完全不显示。
/// 用来在「搬到位、把内容画好」的过程中藏住窗口，搬完再取消隐身，
/// 屏幕上第一眼看到的就是画好的内容（不会先闪一帧白底占位）。
pub fn set_cloak(hwnd: HWND, on: bool) {
    unsafe {
        let v: i32 = if on { 1 } else { 0 };
        // DWMWA_CLOAK = 13
        let _ = DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(13),
            &v as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        trace(&format!("CLOAK {on}"));
    }
}


/// 鼠标穿透开关（WS_EX_TRANSPARENT）：开着的窗口完全不接收鼠标消息，
/// 点击直接落到下面的窗口/桌面上。用于「窗口还在、内容也画着，但这一刻不该被点到」。
pub fn set_click_through(hwnd: HWND, on: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let want = 0x20isize; // WS_EX_TRANSPARENT
        let ex2 = if on { ex | want } else { ex & !want };
        if ex2 != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex2);
        }
    }
}
/// 用「分层窗口 + 整窗 alpha」当作显示开关。
///
/// 为什么不用 DWM cloak：实测 cloak 期间 DWM 根本不去取窗口的新画面，一取消隐身
/// 它把**建窗那一刻**缓存的旧快照摆出来 —— 用户看到的就是一块白色、还带着原生
/// 「启动器」标题栏的空窗，而且能挂 100 多毫秒才被新帧顶掉。
/// 分层窗口不一样：alpha 一直是有效属性，窗口每帧都照常被合成，只是整体乘一个
/// 把工作集还给系统（只在「彻底空闲」时用一次）。
/// 常驻的托盘类小工具都这么干：任务管理器里看到的「内存」会立刻从几十 MB 掉到
/// 个位数，下次真要画东西时系统再按需把这些页换回来，功能一点不受影响。
pub fn trim_working_set() {
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// 等 DWM 把当前这轮的合成真正做完（设完 alpha / 摆完窗口后调一次，
/// 避免「状态已经改了、屏幕还是上一帧」的那一瞬）
pub fn dwm_flush() {
    unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmFlush();
    }
}

/// 透明系数。alpha 很小时屏幕上完全看不见（但画面在正常刷新），等画好了把 alpha
/// 提到 255，屏幕上出现的就是当前这一帧真实内容，不存在旧快照。
pub fn set_alpha(hwnd: HWND, a: u8) {
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            SetLayeredWindowAttributes, LWA_ALPHA, WS_EX_LAYERED,
        };
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if a >= 255 {
            // 预热结束：把分层属性摘掉。LWA_ALPHA 会让系统忽略逐像素 alpha，
            // 窗口里没画到的地方就变成一块浅色底（胶囊上下的浅灰带/白块）。
            // 摘掉之后恢复 GL 表面的逐像素透明，跟以前一样。
            if ex & (WS_EX_LAYERED.0 as isize) != 0 {
                let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
                // 扩展样式改完要作废一次边框缓存才会真正生效（这里样式位里已经没有
                // 标题栏可画，FRAMECHANGED 不会让原生标题栏回来）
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
            trace("ALPHA restore (layered off)");
            return;
        }
        if ex & (WS_EX_LAYERED.0 as isize) == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        }
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), a, LWA_ALPHA);
        trace(&format!("ALPHA {a}"));
    }
}

/// 让窗口回到「纯逐像素透明」：不要背景模糊、也不要亚克力/毛玻璃。
///
/// 关键点（微软 DWM 文档）：给 DwmEnableBlurBehindWindow 传一个**有效的模糊区域**时，
/// 只有那块区域被模糊，其余部分走窗口自己的 alpha 通道 —— 也就是真正的逐像素透明。
/// 所以这里传一个 1x1 的极小区域：没有可见的模糊，但 alpha 通道完全生效，
/// 透明像素显示的就是桌面原样（而不是被糊成一层白/灰）。
/// 之前试过 0x0 的区域，那等于无效区域，系统按「整窗模糊」处理，所以反而更灰。
pub fn no_blur_frost(hwnd: HWND) {
    unsafe {
        let tiny = CreateRectRgn(0, 0, 1, 1);
        let bb = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: BOOL(1),
            hRgnBlur: tiny,
            fTransitionOnMaximized: BOOL(0),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
        if !tiny.is_invalid() {
            let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(tiny.0));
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
    trace(&format!("SETRGN win={w}x{h} rects={rects:?} vis={}", unsafe {
        IsWindowVisible(hwnd).as_bool()
    }));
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
    // 调试用：LC_FAKECUR="x,y" 假装鼠标停在那个屏幕坐标上。
    // 本机在某些情况下 SetCursorPos 会失败（光标被锁住），自动截图验收
    // 就靠这个把「鼠标在胶囊里」的状态造出来
    if let Ok(v) = std::env::var("LC_FAKECUR") {
        // "@文件" 形式：每帧从文件读坐标，测试时就能「后台移动鼠标」而不用动真实光标
        if let Some(p) = v.strip_prefix('@') {
            if let Ok(t) = std::fs::read_to_string(p) {
                let n: Vec<i32> = t
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter_map(|s| s.trim().parse().ok())
                    .collect();
                if n.len() >= 2 {
                    return (n[0], n[1]);
                }
            }
        }
        let p: Vec<i32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if p.len() == 2 {
            return (p[0], p[1]);
        }
    }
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
    fn OpenMutexW(dwDesiredAccess: u32, bInheritHandle: i32, lpName: *const u16) -> isize;
}

/// 守护进程在不在？（它启动时占着 `Local\LauncherGuard-Alive` 这个命名互斥体）
/// 主进程每秒问一次：万一守护进程真没了（崩溃、被强杀），就再派一个。
pub fn guard_alive() -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let mut w: Vec<u16> = "Local\\LauncherGuard-Alive".encode_utf16().collect();
    w.push(0);
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, w.as_ptr());
        if h == 0 {
            return false;
        }
        let _ = windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(
            h as *mut core::ffi::c_void,
        ));
        true
    }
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
pub fn already_running(name: &str) -> bool {    unsafe {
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

// ---------- 自检：窗口是不是真的在屏幕上 ----------
// 显示器休眠/唤醒、DWM 重置、窗口被 winit 重建之后，分层 alpha 和窗口区域都可能
// 被系统丢掉，而我们的状态机自认为「已经显示好了」就再也不动它 —— 屏幕上就是
// 什么都没有（把手不见了 / 面板不见了）。这里只查真实状态，不猜。

/// 点击穿透 / 透明这些样式都是加在 HWND 上的，句柄死了就什么都没意义
pub fn alive(hwnd: HWND) -> bool {
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)).as_bool() }
}

/// 该窗口当前的分层 alpha：None = 没启用 LWA_ALPHA（逐像素透明，正常可见）
pub fn alpha_of(hwnd: HWND) -> Option<u8> {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if ex & 0x0008_0000 /* WS_EX_LAYERED */ == 0 {
            return None;
        }
        let mut key = windows::Win32::Foundation::COLORREF(0);
        let mut a: u8 = 0;
        let mut flags = windows::Win32::UI::WindowsAndMessaging::LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        let ok = windows::Win32::UI::WindowsAndMessaging::GetLayeredWindowAttributes(
            hwnd,
            Some(&mut key),
            Some(&mut a),
            Some(&mut flags),
        )
        .is_ok();
        if ok {
            Some(a)
        } else {
            Some(255)
        }
    }
}

/// 窗口区域是不是空的（NULLREGION = 屏幕上绝对什么都看不到、鼠标也点不到）
pub fn region_empty(hwnd: HWND) -> bool {
    unsafe {
        let rgn = CreateRectRgn(0, 0, 0, 0);
        if rgn.is_invalid() {
            return false;
        }
        let t = windows::Win32::Graphics::Gdi::GetWindowRgn(hwnd, rgn);
        let _ = DeleteObject(rgn.into());
        // 1 = NULLREGION, 2 = SIMPLEREGION, 3 = COMPLEXREGION, 0 = ERROR
        t == windows::Win32::Graphics::Gdi::GDI_REGION_TYPE(1)
    }
}

