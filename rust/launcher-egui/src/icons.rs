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
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO,
};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn is_exe(path: &Path) -> bool {
    path.extension()
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
}

/// (宽, 高, BGRA)
pub fn load_icon_bgra(path: &Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    // 1) .exe：先直接从这个可执行文件自己的图标资源里取。
    //    shell 的 IShellItemImageFactory 对某些 exe（实测 geek.exe / kuaiya.exe）
    //    会返回「通用应用」那张白页图标，看着就像图标丢了；而图标资源明明是在的。
    // 0) .lnk：先把快捷方式解析到它指向的 exe，再按 .exe 的规矩取
    //    （只问 shell 的话，很多快捷方式也只会给那张通用白页）
    let target = if is_lnk(path) {
        let t = lnk_target(path);
        if t.is_none() {
            log(&format!("LNKFAIL {:?}", path));
        }
        t
    } else {
        None
    };
    if let Some(t) = &target {
        if let Some(out) = from_exe_resource(t, size) {
            log(&format!("LNK+RES {:?} -> {:?} -> {}x{}", path, t, out.0, out.1));
            return Some(out);
        }
    }
    if is_exe(path) {
        if let Some(out) = from_exe_resource(path, size) {
            log(&format!("RES  {:?} -> {}x{}", path, out.0, out.1));
            return Some(out);
        }
    }
    // 2) 走系统 shell：.url / shell:AppsFolder 的 AUMID / 没有图标资源的 exe 只能靠它
    if let Some(out) = shell_image(path, size) {
        log(&format!("SHL  {:?} -> {}x{}", path, out.0, out.1));
        return Some(out);
    }
    let out = from_exe_resource(path, size);
    log(&format!(
        "NONE {:?} -> {}",
        path,
        if out.is_some() { "res" } else { "fail" }
    ));
    out
}

fn is_lnk(path: &Path) -> bool {
    path.extension()
        .map(|e| e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
}

/// 快捷方式 → 它指向的目标文件（拿不到就返回 None）
fn lnk_target(path: &Path) -> Option<std::path::PathBuf> {
    use windows::core::Interface;
    use windows::Win32::System::Com::{
        CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = match CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) {
            Ok(l) => l,
            Err(e) => {
                log(&format!("LNK cocreate fail {:?} {}", path, e.code().0));
                return None;
            }
        };
        let pf: IPersistFile = link.cast().ok()?;
        let w = wide(path.as_os_str());
        if let Err(e) = pf.Load(PCWSTR(w.as_ptr()), STGM_READ) {
            log(&format!("LNK load fail {:?} {:#x}", path, e.code().0 as u32));
            return None;
        }
        let mut buf = [0u16; 1024];
        // 【有些 .lnk 明明指向存在的 exe，图标却是白页的根因】
        // 原来这里 flags 传 0 = SLGP_SHORTPATH，要的是 8.3 短路径。
        // 目标盘（E:\、C:\jltools 这类）如果关掉了 8.3 名字生成，
        // GetPath 直接失败，于是整条链掉到 shell_image() → 白页/通用图标。
        // 先按 SLGP_RAWPATH(4) 要原始路径，失败再退回旧行为。
        let r4 = link.GetPath(&mut buf[..], std::ptr::null_mut(), 4);
        let e4 = r4.as_ref().err().map(|e| e.code().0 as u32);
        let mut ok = r4.is_ok();
        if !ok {
            let r0 = link.GetPath(&mut buf[..], std::ptr::null_mut(), 0);
            let e0 = r0.as_ref().err().map(|e| e.code().0 as u32);
            log(&format!(
                "LNK getpath {:?} raw={:#x} short={:#x}",
                path,
                e4.unwrap_or(0),
                e0.unwrap_or(0)
            ));
            ok = r0.is_ok();
        }
        if !ok {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if len == 0 {
            return None;
        }
        Some(std::path::PathBuf::from(String::from_utf16_lossy(
            &buf[..len],
        )))
    }
}

fn log(line: &str) {
    if std::env::var("LC_DEBUG").is_err() {
        return;
    }
    use std::io::Write;
    let _ = std::fs::create_dir_all(std::env::temp_dir().join("lc"));
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::temp_dir().join("lc").join("icons.txt"))
    {
        let _ = writeln!(f, "{}", line);
    }
}

/// 直接从 PE 的图标资源里抠：能指定要多大就多大，也不会受文件关联影响
fn from_exe_resource(path: &Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    let mut buf = [0u16; 260];
    let w = wide(path.as_os_str());
    if w.len() > buf.len() {
        return None;
    }
    buf[..w.len()].copy_from_slice(&w);
    unsafe {
        let mut icons = [HICON::default(); 1];
        let n = PrivateExtractIconsW(
            &buf,
            0,
            size.max(16),
            size.max(16),
            Some(&mut icons),
            None,
            0,
        );
        if n == 0 || icons[0].is_invalid() {
            return None;
        }
        let out = hicon_to_bgra(icons[0]);
        let _ = DestroyIcon(icons[0]);
        out.map(|(w, h, b)| shrink(w, h, b, size as u32))
    }
}

unsafe fn hicon_to_bgra(h: HICON) -> Option<(u32, u32, Vec<u8>)> {
    let mut ii = ICONINFO::default();
    if GetIconInfo(h, &mut ii).is_err() {
        return None;
    }
    let out = hbitmap_to_bgra(ii.hbmColor);
    let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
    let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
    out
}

fn shell_image(path: &Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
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
