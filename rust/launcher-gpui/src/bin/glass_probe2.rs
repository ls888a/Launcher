#![windows_subsystem = "windows"]
//! 纯 Win32 探针：验证这台机器上「真·实时毛玻璃 / 真透明」能不能用。
//!
//! 两种模式：
//!   默认      普通窗口 + DWM 亚克力（ACCENT_ENABLE_ACRYLICBLURBEHIND）
//!   --layered 分层窗口 + UpdateLayeredWindow 画半透明圆角矩形（真正的逐像素透明）
//!   两种都加 = 分层窗口 + 亚克力（理论上是苹果那种玻璃）
//!
//! 结果同时写 %TEMP%\glass_probe.log，不看屏幕也能确认。

#![cfg(windows)]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, CS_HREDRAW,
    CS_VREDRAW, MSG, SW_SHOW, ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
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

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        0x0010 => {
            windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 画一块圆角、半透明白玻璃到 32 位 DIB 里（像素是 premultiplied BGRA）
unsafe fn paint_glass(bits: *mut c_void, w: i32, h: i32, radius: i32, alpha: f32) {
    let px = bits as *mut u8;
    for y in 0..h {
        for x in 0..w {
            // 圆角：四角用圆的距离算一个抗锯齿的覆盖率
            let cx = if x < radius {
                radius - x
            } else if x >= w - radius {
                x - (w - radius - 1)
            } else {
                0
            };
            let cy = if y < radius {
                radius - y
            } else if y >= h - radius {
                y - (h - radius - 1)
            } else {
                0
            };
            let mut cov = 1.0f32;
            if cx > 0 && cy > 0 {
                let d = ((cx * cx + cy * cy) as f32).sqrt();
                cov = (radius as f32 + 0.5 - d).clamp(0.0, 1.0);
            }
            if cov <= 0.0 {
                continue;
            }
            // 顶部亮一点、底部暗一点，做出玻璃的厚度感
            let t = y as f32 / h as f32;
            let base = 236.0 - 14.0 * t;
            let a = (alpha * cov * 255.0) as u8;
            let c = (base * a as f32 / 255.0) as u8;
            let i = ((y * w + x) * 4) as isize;
            *px.offset(i) = c; // B
            *px.offset(i + 1) = c; // G
            *px.offset(i + 2) = (c as f32 * 1.01).min(255.0) as u8; // R
            *px.offset(i + 3) = a; // A
        }
    }
}

fn main() {
    let layered = std::env::args().any(|a| a == "--layered");
    let want_acrylic = std::env::args().any(|a| a == "--acrylic");
    let want_blur = std::env::args().any(|a| a == "--blur");

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let class_name = w!("GlassProbe2");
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

        let (w, h) = (420i32, 540i32);
        let mut ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        if layered {
            ex |= WS_EX_LAYERED;
        }
        let hwnd = CreateWindowExW(
            ex,
            class_name,
            w!("玻璃探针"),
            WS_POPUP | WS_VISIBLE,
            380,
            180,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();

        let mut note = String::new();
        if layered {
            // 逐像素透明：自己画一张 ARGB 位图交给系统
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // 负数 = 自上而下
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut bits: *mut c_void = null_mut();
            let hbm = CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(mem, HGDIOBJ(hbm.0));
            paint_glass(bits, w, h, 56, 0.34);

            let blend = BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1, // AC_SRC_ALPHA
            };
            let ok = UpdateLayeredWindow(
                hwnd,
                Some(screen),
                Some(&POINT { x: 380, y: 180 }),
                Some(&SIZE { cx: w, cy: h }),
                Some(mem),
                Some(&POINT { x: 0, y: 0 }),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .is_ok();
            note.push_str(&format!("layered_update={ok}\n"));

            SelectObject(mem, old);
            let _ = DeleteObject(HGDIOBJ(hbm.0));
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
        }

        let acc = if want_blur {
            set_accent(hwnd, ACCENT_ENABLE_BLURBEHIND, 0)
        } else if want_acrylic {
            let a = set_accent(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND, 0x40FFFFFF);
            if !a {
                let _ = set_accent(hwnd, ACCENT_ENABLE_BLURBEHIND, 0);
            }
            a
        } else {
            false
        };
        note.push_str(&format!("accent={acc}\n"));

        let _ = ShowWindow(hwnd, SW_SHOW);

        let _ = std::fs::write(
            std::env::temp_dir().join("glass_probe.log"),
            format!("mode=layered:{layered} acrylic:{want_acrylic}\n{note}"),
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
        let _ = PCWSTR::null();
    }
}





