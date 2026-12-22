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
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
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
    // 单文件交付：守护进程就是自己，用 --guard 参数以极简模式跑
    let target = exe.clone();
    let args = format!("--guard {}", pid);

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

/// 守护进程主循环：盯着 pid，被杀就把它拉起来
pub fn run_guard(mut pid: u32, app: PathBuf) -> ! {
    let dir = app.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut quick = 0u32; // 连续短时间内被重启的次数，防止起不来时无限循环
    loop {
        let started = std::time::Instant::now();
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
