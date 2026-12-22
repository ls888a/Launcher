#![windows_subsystem = "windows"]
//! 玻璃底板：一个纯粹的「液态玻璃板」窗口，逐像素透明，自己画渐变白玻璃。
//! 只负责好看，不负责交互 —— 交互在它上面那层 GPUI 窗口里。
//!
//! 环境变量：GLASS_X / GLASS_Y / GLASS_W / GLASS_H / GLASS_R / GLASS_A（总体不透明度 0-1）

#![cfg(windows)]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, MSG, SW_SHOW, ULW_ALPHA,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        0x0010 => {
            windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn envf(k: &str, d: f32) -> f32 {
    std::env::var(k)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(d)
}

/// 画玻璃：竖向渐变白 + 顶部更亮 + 四周 1px 高光 + 圆角抗锯齿
unsafe fn paint(bits: *mut c_void, w: i32, h: i32, radius: f32, base_a: f32) {
    let px = bits as *mut u8;
    for y in 0..h {
        let t = y as f32 / (h - 1).max(1) as f32;
        // 顶部亮一点（像玻璃上沿的厚度），往下略收
        let a_top = base_a * (1.0 - 0.18 * t);
        for x in 0..w {
            // 圆角覆盖率
            let cx = if (x as f32) < radius {
                radius - x as f32
            } else if (x as f32) >= (w as f32 - radius) {
                x as f32 - (w as f32 - radius - 1.0)
            } else {
                0.0
            };
            let cy = if (y as f32) < radius {
                radius - y as f32
            } else if (y as f32) >= (h as f32 - radius) {
                y as f32 - (h as f32 - radius - 1.0)
            } else {
                0.0
            };
            let mut cov = 1.0f32;
            if cx > 0.0 && cy > 0.0 {
                let d = (cx * cx + cy * cy).sqrt();
                cov = (radius + 0.5 - d).clamp(0.0, 1.0);
            }
            if cov <= 0.0 {
                continue;
            }
            // 边缘 1px 更亮（高光描边）
            let edge = (cx > 0.0 || cy > 0.0) as i32 as f32
                + if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                    1.0
                } else {
                    0.0
                };
            let mut a = a_top;
            if edge > 0.0 {
                a = (a + 0.22).min(1.0);
            }
            let a8 = (a * cov * 255.0) as u8;
            // 预乘：颜色 * alpha
            let v = 255.0 * a8 as f32 / 255.0;
            let i = ((y * w + x) * 4) as isize;
            *px.offset(i) = v as u8;
            *px.offset(i + 1) = v as u8;
            *px.offset(i + 2) = (v * 0.995).min(255.0) as u8;
            *px.offset(i + 3) = a8;
        }
    }
}

fn main() {
    let x = envf("GLASS_X", 770.0) as i32;
    let y = envf("GLASS_Y", 236.0) as i32;
    let w = envf("GLASS_W", 380.0) as i32;
    let h = envf("GLASS_H", 560.0) as i32;
    let r = envf("GLASS_R", 30.0);
    let a = envf("GLASS_A", 0.40);

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let class_name = w!("GlassPlate");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(null_mut()),
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name,
            w!("玻璃"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();

        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut c_void = null_mut();
        let hbm = CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old = SelectObject(mem, HGDIOBJ(hbm.0));
        paint(bits, w, h, r, a);

        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            Some(screen),
            Some(&POINT { x, y }),
            Some(&SIZE { cx: w, cy: h }),
            Some(mem),
            Some(&POINT { x: 0, y: 0 }),
            windows::Win32::Foundation::COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );

        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
    }
}

