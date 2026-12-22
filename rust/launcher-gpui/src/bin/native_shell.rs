#![windows_subsystem = "windows"]
//! Launcher 原生自绘版（Rust + Win32，不依赖 GPUI）。
//!
//! - 逐像素透明的液态玻璃窗口（WS_EX_LAYERED + UpdateLayeredWindow）
//! - 真实应用图标（IShellItemImageFactory），单击启动
//! - 鼠标滚轮滚动全部应用，右侧浮动滚动条
//! - 顶部拖动窗口，悬停高亮

#![cfg(windows)]

#[path = "../apps.rs"]
mod apps;
#[path = "../icons.rs"]
mod icons;

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows::core::{w, PCWSTR, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::Graphics::GdiPlus::{
    GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateSolidFill, GdipDeleteBrush,
    GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDisposeImage, GdipDrawString,
    GdipCreateBitmapFromScan0, GdipGetImageGraphicsContext, GdipSetSmoothingMode,
    GdipSetTextRenderingHint, GdiplusStartup, GdiplusStartupInput, GpBitmap, GpBrush, GpFont,
    GpFontFamily, GpGraphics, GpStringFormat, RectF, SmoothingModeAntiAlias,
    TextRenderingHintAntiAlias, UnitPixel,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics,
    GetWindowRect, PostQuitMessage, RegisterClassW, SendMessageW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HTCAPTION, HWND_TOPMOST, MSG,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOW, SW_SHOWNORMAL,
    ULW_ALPHA, WM_NCLBUTTONDOWN, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

const PANEL_W: i32 = 690;
const PANEL_H: i32 = 580;
const RADIUS: f32 = 30.0;
const GLASS_A: f32 = 0.30;

const PAD: f32 = 34.0;
const HEADER_H: f32 = 96.0;
const CAPSULE_H: f32 = 56.0;
const BOTTOM: f32 = 26.0;
const COLS: usize = 7;
const TILE: f32 = 64.0;
const GAP: f32 = 18.0;
const ROW_H: f32 = 108.0;

struct AppEntry {
    name: String,
    path: PathBuf,
    icon: Option<(u32, u32, Vec<u8>)>,
    tried: bool,
}

struct Shell {
    hwnd: HWND,
    apps: Vec<AppEntry>,
    ox: i32,
    oy: i32,
    hover: Option<usize>,
    pressed: Option<(f32, f32, f32)>,
    scroll: f32,
    bits: *mut u8,
    mem_dc: windows::Win32::Graphics::Gdi::HDC,
    dib: windows::Win32::Graphics::Gdi::HBITMAP,
    gdiplus: bool,
}

static mut SHELL: *mut Shell = null_mut();

fn view_top() -> f32 {
    HEADER_H
}
fn view_bottom() -> f32 {
    PANEL_H as f32 - BOTTOM - CAPSULE_H - 8.0
}
fn grid_x0() -> f32 {
    (PANEL_W as f32 - (COLS as f32 * TILE + (COLS as f32 - 1.0) * GAP)) / 2.0
}
fn content_h(rows: usize) -> f32 {
    rows as f32 * ROW_H
}
fn max_scroll(rows: usize) -> f32 {
    (content_h(rows) - (view_bottom() - view_top())).max(0.0)
}

impl Shell {
    unsafe fn canvas(&self) -> Canvas<'_> {
        Canvas {
            bits: self.bits,
            w: PANEL_W,
            h: PANEL_H,
            clip_top: -1.0,
            clip_bottom: 1e9,
            _m: std::marker::PhantomData,
        }
    }

    unsafe fn flush(&self, x: i32, y: i32) {
        let screen = GetDC(None);
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let _ = UpdateLayeredWindow(
            self.hwnd,
            Some(screen),
            Some(&POINT { x, y }),
            Some(&SIZE {
                cx: PANEL_W,
                cy: PANEL_H,
            }),
            Some(self.mem_dc),
            Some(&POINT { x: 0, y: 0 }),
            windows::Win32::Foundation::COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(None, screen);
    }

    fn rows(&self) -> usize {
        (self.apps.len() + COLS - 1) / COLS
    }

    unsafe fn tile_pos(&self, idx: usize) -> (f32, f32) {
        let col = (idx % COLS) as f32;
        let row = (idx / COLS) as f32;
        (
            grid_x0() + col * (TILE + GAP),
            view_top() + row * ROW_H - self.scroll,
        )
    }

    unsafe fn hit(&mut self, mx: f32, my: f32) -> Option<usize> {
        if my < view_top() || my > view_bottom() {
            return None;
        }
        for i in 0..self.apps.len() {
            let (x, y) = self.tile_pos(i);
            if y + TILE + 20.0 < view_top() || y > view_bottom() {
                continue;
            }
            if mx >= x && mx <= x + TILE && my >= y && my <= y + TILE {
                return Some(i);
            }
        }
        None
    }

    /// 只为可见的格子取图标
    unsafe fn ensure_icons(&mut self) {
        for i in 0..self.apps.len() {
            let (_, y) = self.tile_pos(i);
            if y + TILE < view_top() - 80.0 || y > view_bottom() + 80.0 {
                continue;
            }
            if !self.apps[i].tried {
                self.apps[i].tried = true;
                let p = self.apps[i].path.clone();
                self.apps[i].icon = icons::load_icon_bgra(&p, 64);
            }
        }
    }

    unsafe fn paint(&mut self) {
        self.ensure_icons();
        std::ptr::write_bytes(self.bits, 0, (PANEL_W * PANEL_H * 4) as usize);
        let wf = PANEL_W as f32;
        let hf = PANEL_H as f32;
        let base = self.canvas();

        // 玻璃本体（上亮下暗）
        base.round_rect(0.0, 0.0, wf, hf, RADIUS, (255.0, 255.0, 255.0, GLASS_A), GLASS_A * 0.74);
        // 顶边高光
        base.round_stroke(0.5, 0.5, wf - 1.0, hf - 1.0, RADIUS, (255.0, 255.0, 255.0, 0.50));

        // 内容区裁剪
        let c = Canvas {
            bits: self.bits,
            w: PANEL_W,
            h: PANEL_H,
            clip_top: view_top(),
            clip_bottom: view_bottom(),
            _m: std::marker::PhantomData,
        };

        for i in 0..self.apps.len() {
            let (tx, ty) = self.tile_pos(i);
            if ty + TILE + 18.0 < view_top() || ty > view_bottom() {
                continue;
            }
            let hot = self.hover == Some(i);
            // 平时图标直接浮在玻璃上（不做卡片墙），只有悬停才浮起一块白
            if hot {
                c.round_rect(tx - 2.0, ty - 2.0, TILE + 4.0, TILE + 4.0, 19.0, (255.0, 255.0, 255.0, 0.34), 0.34);
                c.round_stroke(
                    tx - 1.5,
                    ty - 1.5,
                    TILE + 3.0,
                    TILE + 3.0,
                    19.0,
                    (255.0, 255.0, 255.0, 0.55),
                );
            }
            if let Some((iw, ih, px)) = &self.apps[i].icon {
                draw_icon(&c, *iw, *ih, px, tx + 9.0, ty + 9.0, TILE - 18.0);
            }
        }

        // 顶部渐隐遮罩：滚动时内容从标题区柔和消失
        let scrim_h = HEADER_H + 16.0;
        let mut y = 0.0f32;
        while y < scrim_h {
            let k = y / scrim_h;
            let a = 0.17 * (1.0 - k).powf(1.5);
            let inset = if y < RADIUS {
                RADIUS - (RADIUS * RADIUS - (RADIUS - y) * (RADIUS - y)).max(0.0).sqrt()
            } else {
                0.0
            };
            let mut x = inset as i32;
            while (x as f32) < wf - inset {
                base.over(x, y as i32, 255.0, 255.0, 255.0, a, 1.0);
                x += 1;
            }
            y += 1.0;
        }

        // 滚动条
        let rows = self.rows();
        let total = content_h(rows);
        let view = view_bottom() - view_top();
        if total > view {
            let track_y = view_top() + 6.0;
            let track_h = view - 12.0;
            let thumb_h = (track_h * view / total).max(36.0);
            let t = if max_scroll(rows) > 0.0 {
                self.scroll / max_scroll(rows)
            } else {
                0.0
            };
            let thumb_y = track_y + (track_h - thumb_h) * t;
            base.round_rect(wf - 12.0, thumb_y, 4.0, thumb_h, 2.0, (255.0, 255.0, 255.0, 0.55), 0.55);
        }

        // 底部胶囊
        let cap_y = hf - BOTTOM - CAPSULE_H;
        base.round_rect(PAD, cap_y, wf - PAD * 2.0, CAPSULE_H, CAPSULE_H / 2.0, (255.0, 255.0, 255.0, 0.50), 0.50);
        base.round_stroke(
            PAD + 0.5,
            cap_y + 0.5,
            wf - PAD * 2.0 - 1.0,
            CAPSULE_H - 1.0,
            CAPSULE_H / 2.0,
            (255.0, 255.0, 255.0, 0.72),
        );
        // 胶囊里的四个圆点（视图切换的位置，先占位）
        let cx0 = wf / 2.0 - 3.0 * 26.0 - 5.0;
        for k in 0..4 {
            let cx = cx0 + k as f32 * 52.0 + 5.0;
            let a = if k == 0 { 0.85 } else { 0.35 };
            base.round_rect(cx - 5.0, cap_y + CAPSULE_H / 2.0 - 5.0, 10.0, 10.0, 5.0, (26.0, 33.0, 48.0, a), a);
        }

        // 文字
        if self.gdiplus {
            let mut bmp: *mut GpBitmap = null_mut();
            if GdipCreateBitmapFromScan0(
                PANEL_W,
                PANEL_H,
                PANEL_W * 4,
                925707,
                Some(self.bits as *mut u8),
                &mut bmp,
            )
            .0 == 0
            {
                let mut g: *mut GpGraphics = null_mut();
                if GdipGetImageGraphicsContext(bmp as *mut _, &mut g).0 == 0 {
                    let _ = GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
                    let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                    let mut td = TextDraw::new();
                    td.draw(g, "启动器", PAD, 32.0, 20.0, 0xF2141A26, Some(0xCCFFFFFF));
                    let count = format!("共 {} 个应用", self.apps.len());
                    td.draw(g, &count, wf - 142.0, 38.0, 13.0, 0xD0141A26, Some(0xAAFFFFFF));
                    for i in 0..self.apps.len() {
                        let (tx, ty) = self.tile_pos(i);
                        let label_y = ty + TILE + 5.0;
                        if ty < view_top() - 12.0 || label_y + 15.0 > view_bottom() - 2.0 {
                            continue;
                        }
                        let name = short_name(&self.apps[i].name, 7);
                        let lx = tx + (TILE - text_w(&name, 12.0)) / 2.0;
                        td.draw(g, &name, lx, label_y, 12.0, 0xF2141A26, Some(0xD0FFFFFF));
                    }
                    let _ = GdipDeleteGraphics(g);
                }
                let _ = GdipDisposeImage(bmp as *mut _);
            }
        }

        self.flush(self.ox, self.oy);
    }
}

fn short_name(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_string();
    }
    let mut out: String = chars.into_iter().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

struct Canvas<'a> {
    bits: *mut u8,
    w: i32,
    h: i32,
    clip_top: f32,
    clip_bottom: f32,
    _m: std::marker::PhantomData<&'a ()>,
}

impl<'a> Canvas<'a> {
    unsafe fn over(&self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32, cov: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let yf = y as f32;
        if yf < self.clip_top || yf > self.clip_bottom {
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
        let ye = y0.ceil() as i32 + h as i32;
        let xs = x0.floor() as i32;
        let xe = x0.ceil() as i32 + w as i32;
        for y in ys..ye {
            let t = ((y as f32 - y0) / h).clamp(0.0, 1.0);
            let a = col.3 + (a_bottom - col.3) * t;
            for x in xs..xe {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                if px < x0 || px > x0 + w || py < y0 || py > y0 + h {
                    continue;
                }
                let cx = (x0 + radius).max((x0 + w - radius).min(px));
                let cy = (y0 + radius).max((y0 + h - radius).min(py));
                let dx = px - cx;
                let dy = py - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = (radius + 0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                self.over(x, y, col.0, col.1, col.2, a, cov);
            }
        }
    }

    unsafe fn round_stroke(
        &self,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
        radius: f32,
        col: (f32, f32, f32, f32),
    ) {
        let seg = ((w - 2.0 * radius).max(1.0)) as i32;
        let segv = ((h - 2.0 * radius).max(1.0)) as i32;
        for s in 0..seg {
            self.over(x0 as i32 + radius as i32 + s, y0 as i32, col.0, col.1, col.2, col.3, 1.0);
            self.over(
                x0 as i32 + radius as i32 + s,
                (y0 + h) as i32 - 1,
                col.0,
                col.1,
                col.2,
                col.3,
                1.0,
            );
        }
        for s in 0..segv {
            self.over(x0 as i32, y0 as i32 + radius as i32 + s, col.0, col.1, col.2, col.3, 1.0);
            self.over(
                (x0 + w) as i32 - 1,
                y0 as i32 + radius as i32 + s,
                col.0,
                col.1,
                col.2,
                col.3,
                1.0,
            );
        }
        for k in 0..4 {
            let (cx, cy, a0) = match k {
                0 => (x0 + radius, y0 + radius, 180.0f32),
                1 => (x0 + w - radius, y0 + radius, 270.0),
                2 => (x0 + w - radius, y0 + h - radius, 0.0),
                _ => (x0 + radius, y0 + h - radius, 90.0),
            };
            let steps = (radius as i32 * 2).max(12);
            for i in 0..steps {
                let ang = (a0 + 90.0 * i as f32 / (steps - 1) as f32).to_radians();
                let px = cx + radius * ang.cos();
                let py = cy + radius * ang.sin();
                self.over(px as i32, py as i32, col.0, col.1, col.2, col.3, 1.0);
            }
        }
    }
}

unsafe fn draw_icon(c: &Canvas, iw: u32, ih: u32, px: &[u8], dx: f32, dy: f32, size: f32) {
    if iw == 0 || ih == 0 {
        return;
    }
    let dsize = size as i32;
    for oy in 0..dsize {
        for ox in 0..dsize {
            let sx = (ox as f32 + 0.5) / size * iw as f32 - 0.5;
            let sy = (oy as f32 + 0.5) / size * ih as f32 - 0.5;
            let x0 = sx.floor().max(0.0) as u32;
            let y0 = sy.floor().max(0.0) as u32;
            let x1 = (x0 + 1).min(iw - 1);
            let y1 = (y0 + 1).min(ih - 1);
            let fx = (sx - x0 as f32).clamp(0.0, 1.0);
            let fy = (sy - y0 as f32).clamp(0.0, 1.0);
            let at = |x: u32, y: u32| -> (f32, f32, f32, f32) {
                let i = ((y * iw + x) * 4) as usize;
                (
                    px[i + 2] as f32,
                    px[i + 1] as f32,
                    px[i] as f32,
                    px[i + 3] as f32,
                )
            };
            let (r00, g00, b00, a00) = at(x0, y0);
            let (r10, g10, b10, a10) = at(x1, y0);
            let (r01, g01, b01, a01) = at(x0, y1);
            let (r11, g11, b11, a11) = at(x1, y1);
            let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
            let r = lerp(lerp(r00, r10, fx), lerp(r01, r11, fx), fy);
            let g = lerp(lerp(g00, g10, fx), lerp(g01, g11, fx), fy);
            let b = lerp(lerp(b00, b10, fx), lerp(b01, b11, fx), fy);
            let a = lerp(lerp(a00, a10, fx), lerp(a01, a11, fx), fy) / 255.0;
            if a > 0.004 {
                c.over(dx as i32 + ox, dy as i32 + oy, r, g, b, a, 1.0);
            }
        }
    }
}

fn text_w(s: &str, size: f32) -> f32 {
    let mut w = 0.0f32;
    for ch in s.chars() {
        w += if ch.is_ascii() { size * 0.56 } else { size * 1.0 };
    }
    w
}

/// 复用字体与画刷的文字绘制器，带白描边保证在深浅背景上都看得清
struct TextDraw {
    fam: *mut GpFontFamily,
    fonts: Vec<(f32, *mut GpFont)>,
    brushes: Vec<(u32, *mut GpBrush)>,
}

impl TextDraw {
    unsafe fn new() -> Self {
        let mut fam: *mut GpFontFamily = null_mut();
        let name: Vec<u16> = "Microsoft YaHei UI\0".encode_utf16().collect();
        if GdipCreateFontFamilyFromName(PCWSTR(name.as_ptr()), null_mut(), &mut fam).0 != 0 {
            fam = null_mut();
        }
        TextDraw {
            fam,
            fonts: Vec::new(),
            brushes: Vec::new(),
        }
    }

    unsafe fn font(&mut self, size: f32) -> *mut GpFont {
        if let Some((_, f)) = self.fonts.iter().find(|(s, _)| (*s - size).abs() < 0.1) {
            return *f;
        }
        if self.fam.is_null() {
            return null_mut();
        }
        let mut f: *mut GpFont = null_mut();
        if GdipCreateFont(self.fam, size, 0, UnitPixel, &mut f).0 != 0 {
            return null_mut();
        }
        self.fonts.push((size, f));
        f
    }

    unsafe fn brush(&mut self, argb: u32) -> *mut GpBrush {
        if let Some((_, b)) = self.brushes.iter().find(|(c, _)| *c == argb) {
            return *b;
        }
        let mut b: *mut GpBrush = null_mut();
        if GdipCreateSolidFill(argb, &mut b as *mut *mut GpBrush as *mut *mut _).0 != 0 {
            return null_mut();
        }
        self.brushes.push((argb, b));
        b
    }

    unsafe fn raw(&mut self, g: *mut GpGraphics, text: &str, x: f32, y: f32, size: f32, argb: u32) {
        let f = self.font(size);
        let b = self.brush(argb);
        if f.is_null() || b.is_null() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rect = RectF {
            X: x,
            Y: y,
            Width: text_w(text, size) + 24.0,
            Height: size * 2.0,
        };
        let _ = GdipDrawString(
            g,
            PCWSTR(wide.as_ptr()),
            wide.len() as i32,
            f,
            &rect,
            null_mut::<GpStringFormat>(),
            b,
        );
    }

    unsafe fn draw(
        &mut self,
        g: *mut GpGraphics,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        argb: u32,
        halo: Option<u32>,
    ) {
        if let Some(h) = halo {
            for (dx, dy) in [(-1.0f32, 0.0f32), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                self.raw(g, text, x + dx, y + dy, size, h);
            }
        }
        self.raw(g, text, x, y, size, argb);
    }
}

impl Drop for TextDraw {
    fn drop(&mut self) {
        unsafe {
            for (_, b) in self.brushes.drain(..) {
                let _ = GdipDeleteBrush(b);
            }
            for (_, f) in self.fonts.drain(..) {
                let _ = GdipDeleteFont(f);
            }
            if !self.fam.is_null() {
                let _ = GdipDeleteFontFamily(self.fam);
            }
        }
    }
}

unsafe fn launch(path: &Path) {
    let file = HSTRING::from(path.as_os_str());
    let _ = ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let s = SHELL;
    match msg {
        0x0010 => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        0x0200 => {
            if !s.is_null() {
                let x = (lp.0 & 0xFFFF) as i16 as f32;
                let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
                let before = (*s).hover;
                (*s).hover = (*s).hit(x, y);
                if before != (*s).hover {
                    (*s).paint();
                }
            }
            LRESULT(0)
        }
        0x0201 => {
            if !s.is_null() {
                let x = (lp.0 & 0xFFFF) as i16 as f32;
                let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
                (*s).pressed = Some((x, y, (*s).scroll));
                if y < HEADER_H {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                    let _ = SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        Some(WPARAM(HTCAPTION as usize)),
                        Some(LPARAM(0)),
                    );
                }
            }
            LRESULT(0)
        }
        0x0202 => {
            if !s.is_null() {
                let x = (lp.0 & 0xFFFF) as i16 as f32;
                let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
                if let Some((px, py, _)) = (*s).pressed {
                    if (x - px).abs() + (y - py).abs() < 6.0 {
                        if let Some(i) = (*s).hit(x, y) {
                            let app = &(&*s).apps;
                            let p = app[i].path.clone();
                            launch(&p);
                            (*s).paint();
                        }
                    }
                }
                (*s).pressed = None;
            }
            LRESULT(0)
        }
        0x020A => {
            // WM_MOUSEWHEEL
            if !s.is_null() {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
                let step = -delta / 120.0 * 56.0;
                let rows = (*s).rows();
                let mx = max_scroll(rows);
                let before = (*s).scroll;
                (*s).scroll = ((*s).scroll + step).clamp(0.0, mx);
                if (before - (*s).scroll).abs() > 0.01 {
                    (*s).paint();
                }
            }
            LRESULT(0)
        }
        0x0003 => {
            if !s.is_null() {
                if let Some(r) = rect_of(hwnd) {
                    if r.left != (*s).ox || r.top != (*s).oy {
                        (*s).ox = r.left;
                        (*s).oy = r.top;
                        (*s).flush(r.left, r.top);
                        let _ = windows::Win32::Graphics::Gdi::RedrawWindow(
                            None,
                            None,
                            None,
                            windows::Win32::Graphics::Gdi::RDW_INVALIDATE
                                | windows::Win32::Graphics::Gdi::RDW_ALLCHILDREN
                                | windows::Win32::Graphics::Gdi::RDW_UPDATENOW,
                        );
                    }
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn rect_of(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok()? };
    Some(r)
}

fn main() {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let class_name = w!("LauncherNative");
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

        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let x = (sw - PANEL_W) / 2;
        let y = (sh - PANEL_H) / 2;

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class_name,
            w!("启动器"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            PANEL_W,
            PANEL_H,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();

        let apps_dir = PathBuf::from(r"F:\工具\Launcher\Apps");
        let groups: Vec<String> = apps::DEFAULT_GROUPS.iter().map(|s| s.to_string()).collect();
        let list = apps::scan(&apps_dir, &groups);
        let apps: Vec<AppEntry> = list
            .into_iter()
            .map(|it| AppEntry {
                name: it.name,
                path: it.path,
                icon: None,
                tried: false,
            })
            .collect();

        let mem_dc = CreateCompatibleDC(None);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: PANEL_W,
            biHeight: -PANEL_H,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(Some(mem_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        SelectObject(mem_dc, HGDIOBJ(dib.0));

        let mut token = 0usize;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let gdiplus = GdiplusStartup(&mut token, &input, null_mut()).0 == 0;

        let shell = Box::new(Shell {
            hwnd,
            apps,
            ox: x,
            oy: y,
            hover: None,
            pressed: None,
            scroll: 0.0,
            bits: bits as *mut u8,
            mem_dc,
            dib,
            gdiplus,
        });
        let sp = Box::into_raw(shell);
        SHELL = sp;

        (*sp).paint();
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }

        let _ = DeleteObject(HGDIOBJ((*sp).dib.0));
        let _ = DeleteDC((*sp).mem_dc);
        let _ = Box::from_raw(sp);
    }
}
