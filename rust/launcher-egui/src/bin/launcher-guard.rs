#![windows_subsystem = "windows"]

//! 瘦身版守护进程：`launcher-guard.exe <主进程pid> <主程序exe路径>`
//! 只做一件事——等主进程退出，不是点「退出」退出的话就把它重新拉起来。

#[path = "../guard.rs"]
mod guard;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pid = a.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let app = a.get(2).map(std::path::PathBuf::from).unwrap_or_default();
    if pid == 0 || app.as_os_str().is_empty() {
        return;
    }
    guard::run_guard(pid, app);
}
