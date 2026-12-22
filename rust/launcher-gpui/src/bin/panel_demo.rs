#![windows_subsystem = "windows"]
//! 原生液态玻璃面板 demo：纯 Win32 分层窗口 + 逐像素 alpha，真·透明，不抓屏。
//! 690×580，圆角，白玻璃渐变，图标白片，底部胶囊，文字走 GDI+。
//!
//! 环境变量：GLASS_X / GLASS_Y / GLASS_W / GLASS_H / GLASS_R / GLASS_A

#![cfg(windows)]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::Graphics::GdiPlus::{
    GdipCreateBitmapFromScan0, GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateSolidFill,
    GdipDeleteBrush, GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDisposeImage,
    GdipDrawString, GdipGetImageGraphicsContext, GdipSetSmoothingMode, GdipSetTextRenderingHint,
    GdiplusStartup, GdiplusStartupInput, GpBitmap, GpBrush, GpFont, GpFontFamily, GpGraphics,
    GpStringFormat, RectF, SmoothingModeAntiAlias, TextRenderingHintAntiAlias, UnitPixel,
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

struct Canvas {
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Canvas {
    /// 在像素上叠一层颜色（颜色已是直通 alpha，这里做预乘 + over 合成）
    unsafe fn over(&self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32, cov: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let a = (a * cov).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let i = ((y * self.w + x) * 4) as isize;
        let p = self.bits.offset(i);
        let da = *p.add(3) as f32 / 255.0;
        let db = *p as f32;
        let dg = *p.add(1) as f32;
        let dr = *p.add(2) as f32;
        let na = a + da * (1.0 - a);
        let nr = r * a + dr * (1.0 - a);
        let ng = g * a + dg * (1.0 - a);
        let nb = b * a + db * (1.0 - a);
        *p = nb.clamp(0.0, 255.0) as u8;
        *p.add(1) = ng.clamp(0.0, 255.0) as u8;
        *p.add(2) = nr.clamp(0.0, 255.0) as u8;
        *p.add(3) = (na * 255.0) as u8;
    }

    /// 圆角矩形填充；color = (r,g,b,a)，可选竖向渐变（a_top → a_bottom）
    unsafe fn round_rect(
        &self,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
        radius: f32,
        col: (f32, f32, f32, f32),
        a_bottom: f32,
    ) {
        let ys = y0.floor() as i32;
        let ye = (y0 + h).ceil() as i32;
        let xs = x0.floor() as i32;
        let xe = (x0 + w).ceil() as i32;
        for y in ys..ye {
            let t = ((y as f32 - y0) / h).clamp(0.0, 1.0);
            let a = col.3 + (a_bottom - col.3) * t;
            for x in xs..xe {
                // 像素中心到矩形边缘的圆角覆盖
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let cx = (x0 + radius).max((x0 + w - radius).min(px));
                let cy = (y0 + radius).max((y0 + h - radius).min(py));
                let dx = px - cx;
                let dy = py - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = (radius + 0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let inside = px >= x0 && px <= x0 + w && py >= y0 && py <= y0 + h;
                if !inside {
                    continue;
                }
                self.over(x, y, col.0, col.1, col.2, a, cov);
            }
        }
    }

    /// 1px 描边（沿圆角）
    unsafe fn round_stroke(
        &self,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
        radius: f32,
        col: (f32, f32, f32, f32),
    ) {
        let steps = ((w + h) * 4.0) as i32;
        for side in 0..4 {
            for s in 0..steps / 4 {
                let t = s as f32 / (steps / 4) as f32;
                let (px, py) = match side {
                    0 => (x0 + radius + (w - 2.0 * radius) * t, y0 + 0.5),
                    1 => (x0 + radius + (w - 2.0 * radius) * t, y0 + h - 0.5),
                    2 => (x0 + 0.5, y0 + radius + (h - 2.0 * radius) * t),
                    _ => (x0 + w - 0.5, y0 + radius + (h - 2.0 * radius) * t),
                };
                self.over(px as i32, py as i32, col.0, col.1, col.2, col.3, 1.0);
            }
        }
        // 四个圆角
        for c in 0..4 {
            let (cx, cy, a0) = match c {
                0 => (x0 + radius, y0 + radius, 180.0f32),
                1 => (x0 + w - radius, y0 + radius, 270.0),
                2 => (x0 + w - radius, y0 + h - radius, 0.0),
                _ => (x0 + radius, y0 + h - radius, 90.0),
            };
            for i in 0..40 {
                let ang = (a0 + 90.0 * i as f32 / 39.0).to_radians();
                let px = cx + radius * ang.cos();
                let py = cy + radius * ang.sin();
                self.over(px as i32, py as i32, col.0, col.1, col.2, col.3, 1.0);
            }
        }
    }
}

unsafe fn draw_text(
    bmp: *mut GpBitmap,
    g: *mut GpGraphics,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    argb: u32,
) {
    let mut fam: *mut GpFontFamily = null_mut();
    let name: Vec<u16> = "Microsoft YaHei UI\0".encode_utf16().collect();
    if GdipCreateFontFamilyFromName(PCWSTR(name.as_ptr()), null_mut(), &mut fam).0 != 0 {
        return;
    }
    let mut font: *mut GpFont = null_mut();
    let _ = GdipCreateFont(fam, size, 0, UnitPixel, &mut font);
    let mut brush: *mut GpBrush = null_mut();
    let _ = GdipCreateSolidFill(argb, (&mut brush) as *mut *mut GpBrush as *mut *mut _);
    let wide: Vec<u16> = text.encode_utf16().collect();
    let rect = RectF {
        X: x,
        Y: y,
        Width: 400.0,
        Height: size * 2.0,
    };
    let _ = GdipDrawString(
        g,
        PCWSTR(wide.as_ptr()),
        wide.len() as i32,
        font,
        &rect,
        null_mut::<GpStringFormat>(),
        brush,
    );
    let _ = GdipDeleteBrush(brush);
    let _ = GdipDeleteFont(font);
    let _ = GdipDeleteFontFamily(fam);
    let _ = bmp;
}

fn main() {
    let x = envf("GLASS_X", 615.0) as i32;
    let y = envf("GLASS_Y", 226.0) as i32;
    let w = envf("GLASS_W", 690.0) as i32;
    let h = envf("GLASS_H", 580.0) as i32;
    let r = envf("GLASS_R", 30.0);
    let a = envf("GLASS_A", 0.30);

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let class_name = w!("GlassPanelDemo");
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
            w!("启动器"),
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

        let c = Canvas {
            bits: bits as *mut u8,
            w,
            h,
        };
        let wf = w as f32;
        let hf = h as f32;

        // 玻璃本体：上亮下暗的竖向渐变
        c.round_rect(0.0, 0.0, wf, hf, r, (255.0, 255.0, 255.0, a), a * 0.72);
        // 顶边高光
        c.round_stroke(0.5, 0.5, wf - 1.0, hf - 1.0, r, (255.0, 255.0, 255.0, 0.55));
        // 底部一点点厚度阴影
        c.round_rect(0.0, hf - 90.0, wf, 90.0, 0.0, (26.0, 33.0, 48.0, 0.0), 0.0);

        // 图标白片 4×3
        let (pad, tile, gap) = (34.0f32, 64.0f32, 26.0f32);
        for row in 0..3 {
            for col in 0..4 {
                let tx = pad + col as f32 * (tile + gap);
                let ty = 96.0 + row as f32 * (tile + gap + 18.0);
                c.round_rect(tx, ty, tile, tile, 17.0, (255.0, 255.0, 255.0, 0.52), 0.52);
                c.round_stroke(tx + 0.5, ty + 0.5, tile - 1.0, tile - 1.0, 17.0, (255.0, 255.0, 255.0, 0.75));
            }
        }
        // 底部胶囊
        let cap_x = pad;
        let cap_w = wf - pad * 2.0;
        let cap_y = hf - 96.0;
        c.round_rect(cap_x, cap_y, cap_w, 56.0, 28.0, (255.0, 255.0, 255.0, 0.55), 0.55);
        c.round_stroke(cap_x + 0.5, cap_y + 0.5, cap_w - 1.0, 55.0, 28.0, (255.0, 255.0, 255.0, 0.85));

        // 文字（GDI+，带抗锯齿 alpha）
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        if GdiplusStartup(&mut token, &input, null_mut()).0 == 0 {
            let mut bmp: *mut GpBitmap = null_mut();
            if GdipCreateBitmapFromScan0(
                w,
                h,
                w * 4,
                925707,
                Some(bits as *mut u8),
                &mut bmp,
            )
            .0 == 0
            {
                let mut g: *mut GpGraphics = null_mut();
                if GdipGetImageGraphicsContext(bmp as *mut _, &mut g).0 == 0 {
                    let _ = GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
                    let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                    draw_text(bmp, g, "启动器", pad, 34.0, 20.0, 0xE61A2130);
                    draw_text(bmp, g, "共 91 个应用", wf - 150.0, 40.0, 13.0, 0x8C1A2130);
                    let names = ["微信", "Chrome", "VSCode", "终端"];
                    for (i, n) in names.iter().enumerate() {
                        let tx = pad + i as f32 * (tile + gap);
                        draw_text(bmp, g, n, tx + 4.0, 96.0 + tile + 14.0, 12.0, 0xB41A2130);
                    }
                    let _ = GdipDeleteGraphics(g);
                }
                let _ = GdipDisposeImage(bmp as *mut _);
            }
        }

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



