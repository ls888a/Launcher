//! 背景抓屏 + 模糊：GPUI 在 Windows 上没有真正的"背景模糊"，
//! 我们在窗口显示之前把面板那块屏幕抓下来，做一次降采样 + 盒式模糊，
//! 再当作玻璃后面的「霜化」底图贴回去 —— 效果接近 Win11 亚克力。

#![cfg(target_os = "windows")]

use std::sync::Arc;

use gpui::RenderImage;
use image::{imageops, RgbaImage};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    SRCCOPY,
};

/// 抓屏幕上一块区域（物理像素），返回 RGBA。
pub fn capture(x: i32, y: i32, w: i32, h: i32) -> Option<RgbaImage> {
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, HGDIOBJ(bmp.0));

        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok();
        let mut out: Option<RgbaImage> = None;

        if ok {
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
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let lines = GetDIBits(
                mem,
                bmp,
                0,
                h as u32,
                Some(buf.as_mut_ptr() as *mut _),
                &mut bi,
                DIB_RGB_COLORS,
            );
            if lines > 0 {
                for px in buf.chunks_exact_mut(4) {
                    px[3] = 255; // 保持 BGRA，GPUI 就是这么吃像素的
                }
                out = RgbaImage::from_raw(w as u32, h as u32, buf);
            }
        }

        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem);
        ReleaseDC(Some(HWND(std::ptr::null_mut())), screen);
        out
    }
}

/// 降采样 -> 多次盒式模糊 -> 放大回来，得到大面积的霜化效果。
pub fn frost(src: &RgbaImage) -> RgbaImage {
    frost_themed(src, crate::theme_dark())
}

pub fn frost_themed(src: &RgbaImage, dark: bool) -> RgbaImage {
    let (w, h) = src.dimensions();
    // 小实验（glass_demo）可以不改代码直接调参
    let div = std::env::var("GLASS_DIV")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(5)
        .clamp(2, 40);
    let passes = std::env::var("GLASS_PASSES").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(2)
        .clamp(0, 6);
    let sat = std::env::var("GLASS_SAT")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(1.70)
        .clamp(0.0, 4.0);
    let sw = (w / div).max(12);
    let sh = (h / div).max(12);
    let mut small = imageops::resize(src, sw, sh, imageops::FilterType::Triangle);

    // 三轮：底下的文字/线条要彻底糊掉，只留下「一片颜色」——
    // 苹果那个音量 HUD 后面就是这种感觉，能看出有东西，但一个字都认不出
    for _ in 0..passes {
        blur_pass(&mut small);
    }

    // 只放大到一半分辨率：玻璃层本来就是被 tint + 高光压住的，
    // 半分辨率肉眼看不出差别，但纹理内存和重扫成本都只剩 1/4
    let mut out = imageops::resize(&small, (w / 2).max(1), (h / 2).max(1), imageops::FilterType::Triangle);

    if dark {
        // 深色玻璃：偏冷、压暗，但保留色相，别洗成灰
        for px in out.pixels_mut() {
            let p = px.0;
            // 传进去的顺序是 R,G,B（底图是 BGRA）
            let c = saturate3(p[2] as f32, p[1] as f32, p[0] as f32, 1.30, 0.0);
            px.0 = [
                (c[2] * 1.06 + 5.0).min(255.0) as u8, // B
                (c[1] * 0.95).min(255.0) as u8,       // G
                (c[0] * 0.90).min(255.0) as u8,       // R
                255,
            ];
        }
        edge_light(&mut out, 0.22);
        return out;
    }

    // 亮色玻璃：最关键的一点是「别把画面提亮」。
    // 之前是 v*0.96+6，背景本来就白（文档、Excel），一提就顶到 255 全白，
    // 对比全丢了，看着就是一块不透明的白板。这里反过来：加饱和 + 轻微加对比
    // + 略微压暗，让背后的结构即使被糊也还留得下深浅。
    for px in out.pixels_mut() {
        let p = px.0;
        let c = saturate3(p[2] as f32, p[1] as f32, p[0] as f32, sat, 0.0);
        let keep = |v: f32| (((v - 128.0) * 1.18 + 128.0) * 0.97).clamp(0.0, 255.0);
        px.0 = [
            keep(c[2]) as u8, // B
            keep(c[1]) as u8, // G
            keep(c[0]) as u8, // R
            255,
        ];
    }
    edge_light(&mut out, 0.20);
    out
}

/// 边缘折射（伪）。t 是折射带宽占短边的比例。
///
/// 真实玻璃的边是一圈「透镜」，透过它看到的背景会被压扁/放大；
/// 这里把靠边一圈的采样点朝内推，产生同样的挤压感 —— 这是让面板
/// 看起来「像一块有厚度的玻璃」而不是「贴了层磨砂纸」的关键。
#[allow(dead_code)]
fn lens_warp(img: &mut RgbaImage, t: f32) {
    let (w, h) = img.dimensions();
    if w < 16 || h < 16 {
        return;
    }
    let band = (w.min(h) as f32 * t).max(6.0);
    let src = img.clone();
    for y in 0..h {
        for x in 0..w {
            let dxl = x as f32;
            let dxr = (w - 1 - x) as f32;
            let dyt = y as f32;
            let dyb = (h - 1 - y) as f32;
            let d = dxl.min(dxr).min(dyt).min(dyb);
            if d >= band {
                continue;
            }
            let k = 1.0 - d / band;
            let push = k * k * band * 0.9;
            // 朝「更靠近的那条边」的反方向推
            let mut sx = x as f32;
            let mut sy = y as f32;
            if dxl <= dxr {
                sx += push;
            } else {
                sx -= push;
            }
            if dyt <= dyb {
                sy += push;
            } else {
                sy -= push;
            }
            let sx = sx.clamp(0.0, (w - 1) as f32);
            let sy = sy.clamp(0.0, (h - 1) as f32);
            // 双线性采样
            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let x1 = (x0 + 1).min(w - 1);
            let y1 = (y0 + 1).min(h - 1);
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;
            let p00 = src.get_pixel(x0, y0).0;
            let p10 = src.get_pixel(x1, y0).0;
            let p01 = src.get_pixel(x0, y1).0;
            let p11 = src.get_pixel(x1, y1).0;
            let mut o = [0u8; 4];
            for ch in 0..3 {
                let a = p00[ch] as f32 * (1.0 - fx) + p10[ch] as f32 * fx;
                let b = p01[ch] as f32 * (1.0 - fx) + p11[ch] as f32 * fx;
                o[ch] = (a * (1.0 - fy) + b * fy).clamp(0.0, 255.0) as u8;
            }
            o[3] = 255;
            img.put_pixel(x, y, image::Rgba(o));
        }
    }
}

/// 提亮 + 加饱和（保持色相）。lift 是整体提亮量（0-255）。
fn saturate3(r: f32, g: f32, b: f32, amount: f32, lift: f32) -> [f32; 3] {
    let lum = r * 0.299 + g * 0.587 + b * 0.114;
    [
        ((lum + (r - lum) * amount) + lift).clamp(0.0, 255.0),
        ((lum + (g - lum) * amount) + lift).clamp(0.0, 255.0),
        ((lum + (b - lum) * amount) + lift).clamp(0.0, 255.0),
    ]
}

/// 边缘透镜感：靠近边框的一圈提亮，像光被玻璃边缘折射聚起来
fn edge_light(img: &mut RgbaImage, strength: f32) {
    let (w, h) = img.dimensions();
    if w < 8 || h < 8 {
        return;
    }
    let band = (w.min(h) as f32 * 0.18).max(12.0);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32).min((w - 1 - x) as f32);
            let dy = (y as f32).min((h - 1 - y) as f32);
            let d = dx.min(dy);
            if d >= band {
                continue;
            }
            // 越贴边越亮，二次方衰减，四角再压一点（圆角处不该发光）
            let mut k = 1.0 - d / band;
            k *= k;
            let cx = (x as f32 / w as f32 - 0.5).abs() * 2.0;
            let cy = (y as f32 / h as f32 - 0.5).abs() * 2.0;
            let corner = (cx * cx + cy * cy).sqrt();
            let k = k * (1.0 - 0.55 * corner.powf(3.0)) * strength;
            let px = img.get_pixel_mut(x, y);
            let p = px.0;
            px.0 = [
                (p[0] as f32 + 255.0 * k).min(255.0) as u8,
                (p[1] as f32 + 255.0 * k).min(255.0) as u8,
                (p[2] as f32 + 255.0 * k).min(255.0) as u8,
                255,
            ];
        }
    }
}

/// 一次可分离的盒式模糊（横竖各一遍）
fn blur_pass(img: &mut RgbaImage) {
    let (w, h) = img.dimensions();
    let radius: i32 = 3;
    let mut tmp = img.clone();

    // 横向
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for dx in -radius..=radius {
                let sx = (x as i32 + dx).clamp(0, w as i32 - 1) as u32;
                let p = tmp.get_pixel(sx, y).0;
                for i in 0..4 {
                    acc[i] += p[i] as u32;
                }
                n += 1;
            }
            let out = [
                (acc[0] / n) as u8,
                (acc[1] / n) as u8,
                (acc[2] / n) as u8,
                255,
            ];
            img.put_pixel(x, y, image::Rgba(out));
        }
    }

    tmp = img.clone();
    // 纵向
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for dy in -radius..=radius {
                let sy = (y as i32 + dy).clamp(0, h as i32 - 1) as u32;
                let p = tmp.get_pixel(x, sy).0;
                for i in 0..4 {
                    acc[i] += p[i] as u32;
                }
                n += 1;
            }
            let out = [
                (acc[0] / n) as u8,
                (acc[1] / n) as u8,
                (acc[2] / n) as u8,
                255,
            ];
            img.put_pixel(x, y, image::Rgba(out));
        }
    }
}

pub fn to_render_image(img: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(img)]))
}





