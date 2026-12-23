//! 守护进程：主程序被外部杀掉（任务管理器 / 进程结束）时把它重新拉起来。
//! 只有点界面里的「退出」才会真正结束（主进程以 EXIT_QUIT 退出，守护进程看到就散）。
//!
//! 正式形态是独立的小 exe（`launcher-guard.exe`，几百 KB、内存 2~3MB）；
//! 如果旁边没有它，就退回用主 exe 自己的 `--guard <pid>` 形态。

#![cfg(target_os = "windows")]

use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    SetEntriesInAclW, SetSecurityInfo, DENY_ACCESS, EXPLICIT_ACCESS_W, SE_KERNEL_OBJECT,
    TRUSTEE_IS_SID, TRUSTEE_IS_USER,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, ACL, DACL_SECURITY_INFORMATION, NO_INHERITANCE, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken, SetProcessWorkingSetSize,
    WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, PROCESS_WRITE_DAC,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

/// 用户点了「退出」时主进程用的退出码，守护进程看到它就不再重启
pub const EXIT_QUIT: i32 = 77;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 主进程启动时调用：派生守护进程盯着自己
///
/// 关键：守护进程必须是「不是我们的子进程」。任务管理器「结束任务」会连进程树一起
/// 结束，子进程必死。所以照 C# 版的做法——写一个临时 .lnk，交给 explorer.exe 打开，
/// 这样守护进程的父进程是 explorer，不在我们的进程树里，就能活下来把我们拉回来。
pub fn spawn_guard(pid: u32) {
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    // 旁边有小号的 launcher-guard.exe 就用它：250KB 的瘦身版，内存 2~3MB，
    // 不必让一个 13MB 的主 exe 镜像再起一份（那份要占 8~10MB 工作集）。
    // 没有它才退回「自己 + --guard」的单文件形态。
    let slim = dir.join("Launcher-Guard.exe");
    let slim_old = dir.join("launcher-guard.exe");
    let (target, args) = if slim.is_file() {
        (slim, format!("{} {}", pid, exe.display()))
    } else if slim_old.is_file() {
        (slim_old, format!("{} {}", pid, exe.display()))
    } else {
        (exe.clone(), format!("--guard {}", pid))
    };

    // 清掉上次留下的临时快捷方式
    if let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("LauncherEgui") && n.ends_with(".lnk") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    let lnk = std::env::temp_dir().join(format!("LauncherEguiWatch_{}.lnk", pid));
    if make_shortcut(&lnk, &target, &args, &dir)
        && Command::new("explorer.exe").arg(&lnk).spawn().is_ok()
    {
        // 快捷方式用完就删，别在临时目录留垃圾
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(4));
            let _ = std::fs::remove_file(lnk);
        });
        return;
    }

    // 兜底：explorer 叫不动就直接当子进程起（被结束进程树时会一起死）
    let _ = Command::new(&target)
        .current_dir(&dir)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn wide(s: &Path) -> Vec<u16> {
    s.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn make_shortcut(lnk: &Path, target: &Path, args: &str, dir: &Path) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            match CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) {
                Ok(l) => l,
                Err(_) => return false,
            };
        let tw = wide(target);
        if link.SetPath(PCWSTR(tw.as_ptr())).is_err() {
            return false;
        }
        let aw: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = link.SetArguments(PCWSTR(aw.as_ptr()));
        let dw = wide(dir);
        let _ = link.SetWorkingDirectory(PCWSTR(dw.as_ptr()));
        let pf: IPersistFile = match link.cast() {
            Ok(p) => p,
            Err(_) => return false,
        };
        let lw = wide(lnk);
        pf.Save(PCWSTR(lw.as_ptr()), true).is_ok()
    }
}

/// 同一时间只允许一个守护进程：用命名互斥体占坑
mod win_mutex {
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const core::ffi::c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> isize;
        fn GetLastError() -> u32;
    }
    /// 抢到坑返回 true；已经有人占了返回 false
    pub fn claim(name: &str) -> bool {
        let mut w: Vec<u16> = name.encode_utf16().collect();
        w.push(0);
        unsafe {
            let h = CreateMutexW(core::ptr::null(), 1, w.as_ptr());
            if h == 0 {
                return true; // 建不出来就放行，别把守护进程卡死
            }
            GetLastError() != 183 // ERROR_ALREADY_EXISTS
        }
    }
}

/// 把自己锁死：给本进程加一条 DACL，**拒绝当前用户对本进程的 PROCESS_TERMINATE**。
///
/// 效果：任务管理器 / `Stop-Process` / `taskkill` 想结束 `Launcher-Guard` 时一律
/// 「拒绝访问」，只有守护进程自己退（主程序点「退出」→ 退出码 77 → 守护进程 exit）
/// 才真正结束。锁只针对「结束」，其余权限照旧，所以同一个用户仍然能改回 DACL
/// （需要救急时用带 WRITE_DAC 的脚本把 DACL 清空即可）。
fn protect_self() {
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return;
        }
        let mut need = 0u32;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut need);
        if need == 0 {
            let _ = CloseHandle(tok);
            return;
        }
        let mut buf = vec![0u8; need as usize];
        if GetTokenInformation(
            tok,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            need,
            &mut need,
        )
        .is_err()
        {
            let _ = CloseHandle(tok);
            return;
        }
        let _ = CloseHandle(tok);
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);

        let mut ea = EXPLICIT_ACCESS_W::default();
        ea.grfAccessPermissions = PROCESS_TERMINATE.0;
        ea.grfAccessMode = DENY_ACCESS;
        ea.grfInheritance = NO_INHERITANCE;
        ea.Trustee.TrusteeForm = TRUSTEE_IS_SID;
        ea.Trustee.TrusteeType = TRUSTEE_IS_USER;
        // ptstrName 这里装的是 SID 指针（TRUSTEE_IS_SID 约定的用法）
        ea.Trustee.ptstrName = windows::core::PWSTR(tu.User.Sid.0 as *mut u16);

        let mut acl: *mut ACL = core::ptr::null_mut();
        if SetEntriesInAclW(Some(&[ea]), None, &mut acl).0 != 0 || acl.is_null() {
            return;
        }
        if let Ok(h) = OpenProcess(PROCESS_WRITE_DAC, false, std::process::id()) {
            let _ = SetSecurityInfo(
                h,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(acl as *const ACL),
                None,
            );
            let _ = CloseHandle(h);
        }
        let _ = LocalFree(Some(HLOCAL(acl as *mut core::ffi::c_void)));
    }
}

/// 守护进程主循环：盯着 pid，被杀就把它拉起来
pub fn run_guard(mut pid: u32, app: PathBuf) -> ! {
    // 同一时间只留一个守护进程：已经有一个在盯了，本进程直接退
    if !win_mutex::claim("Local\\LauncherGuard-Alive") {
        std::process::exit(0);
    }
    // 把自己锁死：拉起之后先给自己加一条「拒绝当前用户结束本进程」的 DACL
    protect_self();
    let dir = app.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut quick = 0u32; // 连续短时间内被重启的次数，防止起不来时无限循环
    loop {
        let started = std::time::Instant::now();
        // 守护进程本身只是「等主进程退出」，什么都不画。等之前先把自己的工作集
        // 还给系统：任务管理器里这个进程就从二三十 MB 掉到 2~3 MB，
        // 主进程 + 守护进程那一组的「内存」也就跟着小了。
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
        let code = unsafe {
            match OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                Ok(h) => {
                    let _ = WaitForSingleObject(h, INFINITE);
                    let mut code = 0u32;
                    let _ = GetExitCodeProcess(h, &mut code);
                    let _ = CloseHandle(h);
                    code
                }
                Err(_) => std::process::exit(0),
            }
        };

        // 正常退出（界面里的「退出」/ 更新后交接）→ 守护进程也跟着散
        if code == EXIT_QUIT as u32 {
            std::process::exit(0);
        }

        if started.elapsed().as_secs() < 5 {
            quick += 1;
        } else {
            quick = 0;
        }
        if quick > 5 {
            std::process::exit(0);
        }

        std::thread::sleep(std::time::Duration::from_millis(400));

        // 拉起新实例后自己就退休（新实例启动时会派它自己的守护进程）。
        // 优先借 explorer 拉起：新实例的父进程是 explorer，和守护进程没有父子关系，
        // 任务管理器就不会把两个进程折叠成 "xxx (2)" 一组，看起来和 C# 版一致。
        if relaunch_via_explorer(&app, &dir) {
            std::process::exit(0);
        }

        // 兜底：explorer 叫不动就直接当子进程起，然后继续守着它
        match Command::new(&app)
            .current_dir(&dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(child) => pid = child.id(),
            Err(_) => std::process::exit(0),
        }
    }
}

/// 写临时快捷方式 → 交给 explorer.exe 打开 → 删掉快捷方式
fn relaunch_via_explorer(app: &Path, dir: &Path) -> bool {
    let pid = std::process::id();
    let lnk = std::env::temp_dir().join(format!("LauncherEguiRun_{}.lnk", pid));
    if !make_shortcut(&lnk, app, "", dir) {
        return false;
    }
    if Command::new("explorer.exe").arg(&lnk).spawn().is_err() {
        let _ = std::fs::remove_file(&lnk);
        return false;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let _ = std::fs::remove_file(lnk);
    });
    true
}
