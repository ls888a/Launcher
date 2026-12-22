//! 用 Shell API 取任意路径（exe / .lnk）的系统图标，返回 BGRA 像素。

#![cfg(target_os = "windows")]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// (宽, 高, BGRA)
pub fn load_icon_bgra(path: &Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let w = wide(path.as_os_str());
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
        let hbm = factory
            .GetImage(
                SIZE { cx: size, cy: size },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        let out = hbitmap_to_bgra(hbm);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        // 系统有时会返回比请求大很多的位图（128/256），按请求尺寸缩下来，
        // 91 个应用每个都占 256² 太吃内存
        out.map(|(w, h, buf)| shrink(w, h, buf, size as u32))
    }
}

/// 最近邻缩到 target×target；已经更小就原样返回
fn shrink(w: u32, h: u32, buf: Vec<u8>, target: u32) -> (u32, u32, Vec<u8>) {
    if w <= target || h <= target || w == 0 || h == 0 {
        return (w, h, buf);
    }
    let mut out = vec![0u8; (target * target * 4) as usize];
    for y in 0..target {
        let sy = (y as u64 * h as u64 / target as u64) as u32;
        for x in 0..target {
            let sx = (x as u64 * w as u64 / target as u64) as u32;
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((y * target + x) * 4) as usize;
            out[di..di + 4].copy_from_slice(&buf[si..si + 4]);
        }
    }
    (target, target, out)
}

unsafe fn hbitmap_to_bgra(
    hbm: windows::Win32::Graphics::Gdi::HBITMAP,
) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm = BITMAP::default();
    let got = GetObjectW(
        HGDIOBJ(hbm.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    );
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }

    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    let dc = CreateCompatibleDC(None);
    if dc.is_invalid() {
        return None;
    }

    let mut bi = BITMAPINFO::default();
    bi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: -(h as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut buf = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        dc,
        hbm,
        0,
        h,
        Some(buf.as_mut_ptr() as *mut _),
        &mut bi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(dc);
    if lines == 0 {
        return None;
    }

    let mut has_alpha = false;
    for px in buf.chunks_exact_mut(4) {
        if px[3] != 0 {
            has_alpha = true;
            break;
        }
    }
    if !has_alpha {
        for px in buf.chunks_exact_mut(4) {
            let lum = px[0] as u32 + px[1] as u32 + px[2] as u32;
            px[3] = if lum > 12 { 255 } else { 0 };
        }
    }
    Some((w, h, buf))
}
