//! 用 Shell API 取快捷方式的系统图标，转成 GPUI 能直接画的 RenderImage。

#![cfg(target_os = "windows")]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use gpui::RenderImage;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// 取文件（快捷方式 / exe / url）的大图标，失败返回 None。
pub fn load_icon(path: &Path) -> Option<Arc<RenderImage>> {
    unsafe {
        let mut info = SHFILEINFOW::default();
        let w = wide(path.as_os_str());
        let flags = SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES;
        let ok = SHGetFileInfoW(PCWSTR(w.as_ptr()), Default::default(), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, flags);
        if ok == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let hicon = info.hIcon;
        let rgba = hicon_to_rgba(hicon);
        let _ = DestroyIcon(hicon);
        let (w_px, h_px, data) = rgba?;
        let buf = image::RgbaImage::from_raw(w_px, h_px, data)?;
        let frame = image::Frame::new(buf);
        Some(Arc::new(RenderImage::new(vec![frame])))
    }
}

/// 取 UWP 应用的图标：走 shell:AppsFolder\<AUMID> 的 IShellItemImageFactory
pub fn load_uwp_icon(aumid: &str) -> Option<Arc<RenderImage>> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let path = format!("shell:AppsFolder\\{aumid}");
        let w = wide(OsStr::new(&path));
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
        let hbm = factory
            .GetImage(SIZE { cx: 48, cy: 48 }, SIIGBF_ICONONLY)
            .ok()?;
        let rgba = hbitmap_to_bgra(hbm);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        let (w_px, h_px, data) = rgba?;
        let buf = image::RgbaImage::from_raw(w_px, h_px, data)?;
        let frame = image::Frame::new(buf);
        Some(Arc::new(RenderImage::new(vec![frame])))
    }
}

unsafe fn hicon_to_rgba(hicon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    let mut ii = ICONINFO::default();
    GetIconInfo(hicon, &mut ii).ok()?;
    let _guard = scopeguard(ii);
    if ii.hbmColor.is_invalid() {
        return None;
    }
    unsafe { hbitmap_to_bgra(ii.hbmColor) }
}

unsafe fn hbitmap_to_bgra(ii_hbm: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm = BITMAP::default();
    let got = GetObjectW(
        HGDIOBJ(ii_hbm.0),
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
        biHeight: -(h as i32), // 负数 = 自上而下
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut buf = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        dc,
        ii_hbm,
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

    // 保持 BGRA（GPUI 的 RenderImage 就是这么吃像素的），只补 alpha
    let mut has_alpha = false;
    for px in buf.chunks_exact_mut(4) {
        if px[3] != 0 {
            has_alpha = true;
        }
    }
    if !has_alpha {
        // 退化成「非黑即不透明」，聊胜于无
        for px in buf.chunks_exact_mut(4) {
            let lum = px[0] as u32 + px[1] as u32 + px[2] as u32;
            px[3] = if lum > 12 { 255 } else { 0 };
        }
    }

    Some((w, h, buf))
}

/// 简单的资源回收包裹：出作用域时释放位图
struct IconRes {
    hbm_color: windows::Win32::Graphics::Gdi::HBITMAP,
    hbm_mask: windows::Win32::Graphics::Gdi::HBITMAP,
}

impl Drop for IconRes {
    fn drop(&mut self) {
        unsafe {
            if !self.hbm_color.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.hbm_color.0));
            }
            if !self.hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.hbm_mask.0));
            }
        }
    }
}

fn scopeguard(ii: ICONINFO) -> IconRes {
    let _ = HWND::default();
    IconRes {
        hbm_color: ii.hbmColor,
        hbm_mask: ii.hbmMask,
    }
}


/// 给原生绘制层用：取任意路径的图标，返回 (w, h, BGRA 像素)
pub fn load_icon_bgra(path: &Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    };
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
        let rgba = hbitmap_to_bgra(hbm);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        rgba
    }
}
