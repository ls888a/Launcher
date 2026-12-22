//! 单实例 + 守护进程（被任务管理器结束任务后自动拉起来）。
//!
//! 关键点和 C# 版一样：守护进程不能是我们的子进程，否则「结束任务」会把整棵进程树一起杀掉。
//! 做法是先在临时目录生成一个 .lnk，再让 explorer.exe 去启动它 —— 它的父进程是资源管理器，
//! 不在我们的进程树里，就能活下来把我们重新拉起来。
//! 正常退出（托盘「退出」/ 更新重启）会先写一个 LauncherQuit.flag，守护看到标记就不重启了。

use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn self_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("launcher-gpui.exe"))
}

fn quit_flag() -> PathBuf {
    std::env::temp_dir().join("LauncherQuit.flag")
}

/// 正常退出：打个标记，守护进程看到就不重启
pub fn mark_normal_quit() {
    let _ = std::fs::write(quit_flag(), "1");
}

/// 生成 .lnk（借 PowerShell 的 WScript.Shell，和自己手写 COM 等价但代码少很多）
fn make_shortcut(lnk: &Path, target: &Path, args: &str, workdir: &Path) -> bool {
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='{}';$s.WorkingDirectory='{}';$s.Save()",
        lnk.display(),
        target.display(),
        args,
        workdir.display()
    );
    let ok = crate::win::powershell(&script)
        .map(|o| o.status.success())
        .unwrap_or(false);
    ok && lnk.exists()
}

/// 启动守护：成功返回 true
pub fn start_watchdog() -> bool {
    let pid = std::process::id();
    let exe = self_exe();
    let dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();

    let _ = std::fs::remove_file(quit_flag());

    // 首选 WMI：Win32_Process.Create 起的进程，父进程是 WmiPrvSE.exe，
    // 不在我们的进程树里，任务管理器「结束任务」杀不到它。
    let cmdline = format!("\"{}\" --watch {}", exe.display(), pid);
    let script = format!(
        "try{{$r=(Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{{CommandLine='{}';CurrentDirectory='{}'}});if($r.ReturnValue -eq 0){{$r.ProcessId}}}}catch{{}}",
        cmdline.replace('\'', "''"),
        dir.display().to_string().replace('\'', "''")
    );
    if let Some(out) = crate::win::powershell(&script) {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if text.parse::<u32>().map(|p| p > 0).unwrap_or(false) {
            return true;
        }
    }

    // 兜底：资源管理器帮忙起
    let lnk = std::env::temp_dir().join(format!("LauncherWatch_{pid}.lnk"));
    if make_shortcut(&lnk, &exe, &format!("--watch {pid}"), &dir) {
        let ok = std::process::Command::new("explorer.exe")
            .arg(&lnk)
            .spawn()
            .is_ok();
        let to_delete = lnk.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            let _ = std::fs::remove_file(to_delete);
        });
        if ok {
            return true;
        }
    }

    // 再兜底：直接当子进程起（会被进程树一起杀，但总比没有强）
    std::process::Command::new(&exe)
        .arg("--watch")
        .arg(pid.to_string())
        .current_dir(&dir)
        .spawn()
        .is_ok()
}

/// 守护进程主体：等主进程退出，然后（除非是正常退出）把它拉起来
pub fn watch_loop(pid: u32) {
    wait_process_exit(pid);

    if quit_flag().exists() {
        let _ = std::fs::remove_file(quit_flag());
        return;
    }

    let exe = self_exe();
    let dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    for _ in 0..3 {
        // 被杀掉后重新拉起来时用普通启动（不用 --silent），这样面板会重新显示出来
        let spawned = std::process::Command::new(&exe)
            .current_dir(&dir)
            .spawn();
        if let Ok(mut child) = spawned {
            std::thread::sleep(Duration::from_millis(1800));
            if child.try_wait().ok().flatten().is_none() {
                return; // 还活着，说明拉起来了
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[cfg(target_os = "windows")]
fn wait_process_exit(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
    };
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, INFINITE);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn wait_process_exit(_pid: u32) {}

/// 单实例锁：已经有面板在跑就不开第二个
pub struct SingleInstance(windows::Win32::Foundation::HANDLE);

#[cfg(target_os = "windows")]
impl SingleInstance {
    pub fn acquire() -> Option<Self> {
        use windows::core::PCWSTR;
        use windows::Win32::System::Threading::CreateMutexW;
        let name: Vec<u16> = "Local\\LauncherGpuiSingle"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let handle = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
            // 已经存在同名互斥体 → GetLastError 是 ERROR_ALREADY_EXISTS
            if windows::Win32::Foundation::GetLastError().0 == 183 {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
                return None;
            }
            Some(SingleInstance(handle))
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
