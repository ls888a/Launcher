#![windows_subsystem = "windows"]
//! 纯 Win32 探针：验证这台机器上「真·实时毛玻璃」（DWM Acrylic）到底能不能用。
//!
//! 不带 GPUI，只开一个没有背景刷子的窗口，交给 DWM 去画亚克力背景。
//! 如果窗口里能看见背后被模糊的画面 —— 说明这条路可行，启动器可以照这个做。

#![cfg(windows)]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, MSG, SW_SHOW, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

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
    data: *mut c_void,
    size: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_BLURBEHIND: i32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: i32 = 4;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;

type SetWca = unsafe extern "system" fn(HWND, *mut WinCompAttrData) -> i32;

fn set_wca() -> Option<SetWca> {
    unsafe {
        let module = GetModuleHandleW(w!("user32.dll")).ok()?;
        let p = GetProcAddress(
            module,
            windows::core::PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()),
        )?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            SetWca,
        >(p))
    }
}

unsafe fn set_accent(hwnd: HWND, state: i32, color: u32) -> bool {
    let Some(f) = set_wca() else { return false };
    let mut policy = AccentPolicy {
        state,
        flags: 0,
        gradient_color: color,
        animation_id: 0,
    };
    let mut data = WinCompAttrData {
        attrib: WCA_ACCENT_POLICY,
        data: &mut policy as *mut _ as *mut c_void,
        size: std::mem::size_of::<AccentPolicy>(),
    };
    f(hwnd, &mut data) != 0
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        0x000F => {
            // WM_PAINT：什么都不画，让 DWM 的亚克力露出来
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        0x0010 => {
            // WM_CLOSE
            windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();

        let class_name = w!("GlassProbe");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            // 关键：不要背景刷子，否则 GDI 会把地DWM画的东西盖住
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(null_mut()),
            lpszClassName: class_name,
            ..Default::default()
        };
        let atom = RegisterClassW(&wc);
        if atom == 0 {
            eprintln!("RegisterClass failed");
            return;
        }

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name,
            w!("玻璃探针"),
            WS_POPUP | WS_VISIBLE,
            300,
            200,
            460,
            560,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();

        // 先试 Win11 的系统背景材质（TransientWindow = 3），再退回 Win10 的亚克力
        let mut ok = false;
        let m = GetModuleHandleW(w!("dwmapi.dll")).ok();
        if let Some(m) = m {
            type DwmSet = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;
            if let Some(p) =
                GetProcAddress(m, windows::core::PCSTR(b"DwmSetWindowAttribute\0".as_ptr()))
            {
                let f: DwmSet = std::mem::transmute(p);
                let v: i32 = 3;
                let hr = f(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &v as *const i32 as *const c_void,
                    4,
                );
                ok = hr == 0;
            }
        }

        // 亚克力：白色 tint 一点点，靠 DWM 做真模糊
        let acc = set_accent(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND, 0x30FFFFFF);
        if !acc {
            let _ = set_accent(hwnd, ACCENT_ENABLE_BLURBEHIND, 0);
        }

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = COLORREF(0);

        // 把结果写日志，方便不看屏幕也能确认
        let _ = std::fs::write(
            std::env::temp_dir().join("glass_probe.log"),
            format!(
                "hwnd={:?}\ndwm_backdrop={}\naccent={}\n",
                hwnd.0, ok, acc
            ),
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
        let _ = PCWSTR::null();
    }
}


