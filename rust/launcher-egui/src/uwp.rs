//! 枚举 UWP / MSIX 打包应用（AppsFolder 里带 `!` 的激活入口）。
//!
//! 这些应用在开始菜单里没有 .lnk，只能从 shell:AppsFolder 拿到
//! AppUserModelID（形如 `Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`）。
//! 启动用 `ShellExecuteW("shell:AppsFolder\\<aumid>")`，图标同样用
//! `SHCreateItemFromParsingName` 解析这个伪路径。

#![cfg(target_os = "windows")]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{GUID, Interface, PWSTR};
use windows::core::w;
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IEnumIDList, IShellFolder, IShellItem, IShellItem2, SHCreateItemWithParent, SHGetDesktopFolder,
    SHParseDisplayName, SHCONTF_FOLDERS, SHCONTF_NONFOLDERS, SIGDN_NORMALDISPLAY,
};


/// PKEY_AppUserModel_ID = {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5
const PKEY_AUMID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 5,
};

/// 返回 (显示名, AppUserModelID)
pub fn scan() -> Vec<(String, String)> {
    let mut out = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let mut pidl: *mut ITEMIDLIST = null_mut();
        if SHParseDisplayName(w!("shell:AppsFolder"), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
            return out;
        }
        let desktop: IShellFolder = match SHGetDesktopFolder() {
            Ok(d) => d,
            Err(_) => {
                CoTaskMemFree(Some(pidl as *const c_void));
                return out;
            }
        };
        let apps: IShellFolder = match desktop.BindToObject(pidl, None) {
            Ok(a) => a,
            Err(_) => {
                CoTaskMemFree(Some(pidl as *const c_void));
                return out;
            }
        };

        let mut list: Option<IEnumIDList> = None;
        if apps
            .EnumObjects(HWND::default(), SHCONTF_FOLDERS.0 as u32 | SHCONTF_NONFOLDERS.0 as u32, &mut list)
            .is_err()
        {
            CoTaskMemFree(Some(pidl as *const c_void));
            return out;
        }
        let Some(list) = list else {
            CoTaskMemFree(Some(pidl as *const c_void));
            return out;
        };

        loop {
            let mut child: *mut ITEMIDLIST = null_mut();
            let mut got = 0u32;
            if list
                .Next(std::slice::from_mut(&mut child), Some(&mut got as *mut u32))
                .is_err()
                || got == 0
            {
                break;
            }
            if child.is_null() {
                continue;
            }

            let item: windows::core::Result<IShellItem> =
                SHCreateItemWithParent(Some(pidl), &apps, child);
            if let Ok(item) = item {
                if let Ok(i2) = item.cast::<IShellItem2>() {
                    if let Ok(aumid_pw) = i2.GetString(&PKEY_AUMID) {
                        let aumid = pwstr_to_string(aumid_pw);
                        // 只收真正的打包应用：AUMID 带 `!` 激活入口。
                        // 纯 win32 应用在 AppsFolder 里也可能有 AUMID（如
                        // `ai.opencode.desktop`），那些开始菜单已扫过，跳过避免重复。
                        if aumid.contains('!') {
                            if let Ok(name_pw) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                                let name = pwstr_to_string(name_pw);
                                if !name.trim().is_empty() {
                                    out.push((name.trim().to_string(), aumid));
                                }
                            }
                        }
                    }
                }
            }
            CoTaskMemFree(Some(child as *const c_void));
        }
        CoTaskMemFree(Some(pidl as *const c_void));
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

unsafe fn pwstr_to_string(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}


