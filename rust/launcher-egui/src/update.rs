// 自动更新：照 C# 原项目 Updater 的做法
//  - 从 GitHub releases/latest 取 tag_name 与 .exe 附件
//  - 版本号比当前新就自动下载到 %TEMP%，再写一个 cmd 等本进程退出后覆盖并重启
//  - 网络走系统自带 curl.exe（Win10 1803+ 就有），不必引第三方 HTTP 库
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::VERSION;

const REPO: &str = "ls888a/Launcher";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Latest(String),
    /// 有新版本发布，但里面没有本程序对应的安装包
    NoAsset(String),
    Downloading(String),
    Ready(String),
    Failed,
}

static PHASE: Mutex<Phase> = Mutex::new(Phase::Idle);
static STARTED: AtomicBool = AtomicBool::new(false);
static APPLIED: AtomicBool = AtomicBool::new(false);

fn set_phase(p: Phase) {
    if let Ok(mut g) = PHASE.lock() {
        *g = p;
    }
}

pub fn phase() -> Phase {
    PHASE.lock().map(|g| g.clone()).unwrap_or(Phase::Idle)
}

/// 标题栏右侧那一行字（空串表示只显示版本号）
pub fn status_text() -> String {
    match phase() {
        Phase::Checking => "检查更新…".into(),
        Phase::Downloading(v) => format!("正在下载 {}", v),
        Phase::Ready(v) => format!("{} 已就绪，重启生效", v),
        Phase::Failed => "更新检查失败".into(),
        _ => String::new(),
    }
}

/// 首次调用后启动后台检查；force=true 时即使跑过也重新查一次
pub fn check(force: bool) {
    if !force && STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    if force {
        STARTED.store(true, Ordering::SeqCst);
    }
    set_phase(Phase::Checking);
    std::thread::spawn(|| {
        if let Err(e) = run() {
            let _ = e;
            set_phase(Phase::Failed);
        }
    });
}

fn run() -> Result<(), ()> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", REPO);
    let json = curl_text(&url).ok_or(())?;
    let tag = pick(&json, "tag_name").ok_or(())?;
    let latest = normalize(&tag);
    if latest.is_empty() {
        return Err(());
    }
    if compare(&latest, &normalize(VERSION)) <= 0 {
        set_phase(Phase::Latest(latest));
        return Ok(());
    }
    // 只认和当前程序同一条版本线的附件（例如 Launcher-egui-v0.3.20.exe）
    let want = exe_family();
    let mut chosen: Option<String> = None;
    for u in asset_urls(&json) {
        let name = u.rsplit('/').next().unwrap_or("");
        if family_of(name) == want {
            chosen = Some(u);
            break;
        }
    }
    let Some(dl) = chosen else {
        set_phase(Phase::NoAsset(latest));
        return Ok(());
    };

    set_phase(Phase::Downloading(format!("v{}", latest)));
    let dest = std::env::temp_dir().join(format!("launcher_update_v{}.exe", latest));
    let _ = std::fs::remove_file(&dest);
    if curl_file(&dl, &dest).is_err() {
        set_phase(Phase::Failed);
        return Ok(());
    }
    let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    if size < 10000 {
        let _ = std::fs::remove_file(&dest);
        set_phase(Phase::Failed);
        return Ok(());
    }
    set_phase(Phase::Ready(format!("v{}", latest)));
    Ok(())
}

/// 已经下载好就写替换脚本、拉起它并返回 true（调用方随后关闭自己）
pub fn apply_if_ready() -> bool {
    let Phase::Ready(v) = phase() else {
        return false;
    };
    if APPLIED.swap(true, Ordering::SeqCst) {
        return false;
    }
    let ver = v.trim_start_matches('v').to_string();
    let new_exe = std::env::temp_dir().join(format!("launcher_update_v{}.exe", ver));
    if !new_exe.is_file() {
        return false;
    }
    let self_exe = std::env::current_exe().unwrap_or_default();
    if !self_exe.is_file() {
        return false;
    }
    launch_installer(&new_exe, &self_exe)
}

fn launch_installer(new_exe: &Path, self_exe: &Path) -> bool {
    let dir = new_exe.parent().unwrap_or(Path::new("."));
    let bat = dir.join("apply_update.cmd");
    let self_name = self_exe
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let script = format!(
        "@echo off\r\n\
         :wait\r\n\
         tasklist /fi \"imagename eq {name}\" 2>nul | find /i \"{name}\" >nul\r\n\
         if not errorlevel 1 (\r\n  ping -n 2 127.0.0.1 >nul\r\n  goto wait\r\n)\r\n\
         copy /y \"{new}\" \"{cur}\" >nul\r\n\
         start \"\" \"{cur}\"\r\n\
         del \"%~f0\"\r\n",
        name = self_name,
        new = new_exe.display(),
        cur = self_exe.display()
    );
    if std::fs::write(&bat, script).is_err() {
        return false;
    }
    Command::new("cmd.exe")
        .arg("/c")
        .arg(&bat)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .is_ok()
}

// ---------- 小工具 ----------

fn curl_text(url: &str) -> Option<String> {
    let out = Command::new("curl.exe")
        .args([
            "-sSL",
            "--max-time",
            "20",
            "-H",
            "Accept: application/vnd.github+json",
            "-A",
            "Launcher-Updater",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn curl_file(url: &str, dest: &PathBuf) -> Result<(), ()> {
    let st = Command::new("curl.exe")
        .args([
            "-sSL",
            "--max-time",
            "300",
            "-A",
            "Launcher-Updater",
            "-o",
            &dest.to_string_lossy(),
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|_| ())?;
    if st.success() {
        Ok(())
    } else {
        Err(())
    }
}

fn pick(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\"", key);
    let i = json.find(&pat)?;
    let rest = &json[i + pat.len()..];
    let colon = rest.find(':')?;
    let rest = &rest[colon + 1..];
    let q = rest.find('"')?;
    let rest = &rest[q + 1..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn asset_urls(json: &str) -> Vec<String> {
    let mut out = Vec::new();
    let pat = "\"browser_download_url\":\"";
    let mut s = json;
    while let Some(i) = s.find(pat) {
        let rest = &s[i + pat.len()..];
        if let Some(end) = rest.find('"') {
            let u = rest[..end].replace("\\/", "/");
            if u.to_lowercase().ends_with(".exe") {
                out.push(u);
            }
            s = &rest[end..];
        } else {
            break;
        }
    }
    out
}

/// 去掉扩展名、去掉版本号后剩下“是哪一条产品线”，例如 launcher-egui
fn family_of(name: &str) -> String {
    let stem = name
        .rsplit('/')
        .next()
        .unwrap_or(name)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE");
    let bytes: Vec<char> = stem.chars().collect();
    let mut keep = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if (c == 'v' || c == 'V') && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            let mut dot = false;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == '.') {
                if bytes[j] == '.' {
                    dot = true;
                }
                j += 1;
            }
            if dot {
                i = j;
                continue;
            }
        }
        keep.push(c);
        i += 1;
    }
    keep.trim_matches(|c: char| c == '-' || c == '_' || c == ' ')
        .to_lowercase()
}

fn exe_family() -> String {
    let p = std::env::current_exe().unwrap_or_default();
    family_of(&p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
}

pub fn normalize(v: &str) -> String {
    let v = v.trim();
    let v = v.strip_prefix('v').or_else(|| v.strip_prefix('V')).unwrap_or(v);
    let mut out = String::new();
    for c in v.chars() {
        if c.is_ascii_digit() || c == '.' {
            out.push(c);
        } else {
            break;
        }
    }
    out.trim_end_matches('.').to_string()
}

pub fn compare(a: &str, b: &str) -> i32 {
    let x: Vec<i64> = normalize(a)
        .split('.')
        .map(|s| s.parse::<i64>().unwrap_or(0))
        .collect();
    let y: Vec<i64> = normalize(b)
        .split('.')
        .map(|s| s.parse::<i64>().unwrap_or(0))
        .collect();
    let n = x.len().max(y.len());
    for i in 0..n {
        let xi = *x.get(i).unwrap_or(&0);
        let yi = *y.get(i).unwrap_or(&0);
        if xi != yi {
            return if xi < yi { -1 } else { 1 };
        }
    }
    0
}
