#![windows_subsystem = "windows"]
//! Win11 系统背景材质（DWM SystemBackdrop）探针。
//! 依次尝试 Mica(2) / Acrylic(3) / MicaAlt(4)，把 HRESULT 写日志，最后保留可用的那个。

#![cfg(windows)]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, ShowWindow,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, MSG, SW_SHOW, WNDCLASSW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

type DwmSet = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        0x000F => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        0x0010 => {
            windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let class_name = w!("BackdropProbe");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(null_mut()),
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            eprintln!("RegisterClass failed");
            return;
        }

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name,
            w!("背景材质探针"),
            WS_POPUP | WS_VISIBLE,
            400,
            200,
            440,
            560,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();

        let dwm = LoadLibraryW(w!("dwmapi.dll")).unwrap();
        let p = GetProcAddress(dwm, windows::core::PCSTR(b"DwmSetWindowAttribute\0".as_ptr())).unwrap();
        let set: DwmSet = std::mem::transmute(p);

        let mut log = String::new();
        let mut applied = 0i32;
        let only: i32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        for (name, v) in [("mica2", 2i32), ("acrylic3", 3), ("micaalt4", 4), ("automatic1", 1)] {
            if only != 0 && v != only { continue; }
            let vv = v;
            let hr = set(hwnd, 38, &vv as *const i32 as *const c_void, 4);
            log.push_str(&format!("{name} hr=0x{:08X}\n", hr));
            if hr == 0 {
                applied = v;
            }
        }
        // 圆角偏好 2 = 圆
        let round = 2i32;
        let hr = set(hwnd, 33, &round as *const i32 as *const c_void, 4);
        log.push_str(&format!("corner hr=0x{:08X}\napplied={applied}\n", hr));

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = std::fs::write(std::env::temp_dir().join("backdrop_probe.log"), log);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
    }
}




