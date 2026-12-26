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
/// GitHub 的镜像加速前缀：api.github.com / github.com 在这台机器上经常连不上，
/// 匿名接口还有「每小时 60 次、按 IP 算」的限流（家里宽带是共享 IP，很容易被用光）
const PROXY: &str = "https://gh-proxy.com/";
/// 查过一次成功结果后多久内不再打扰接口
const CACHE_TTL: u64 = 6 * 3600;
/// 兜底来源（镜像 / github.com 跳转）可能拿到旧数据，只缓存几分钟
const CACHE_TTL_SHORT: u64 = 10 * 60;

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Latest(String),
    /// 有新版本发布，但里面没有本程序对应的安装包
    NoAsset(String),
    Downloading(String),
    Ready(String),
    /// GitHub 接口被限流了，附带「还有多少秒恢复」
    Limited(u64),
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
        Phase::Limited(s) => {
            let m = ((s + 59) / 60).max(1);
            format!("GitHub 接口限流，约 {} 分钟后可再查", m)
        }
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
    // 6 小时内查过一次就不再打接口：匿名只有 60 次/小时，按 IP 算，
    // 家里宽带是共享 IP，反复重启程序很容易把额度耗尽（这时界面会显示「更新检查失败」）
    if !force {
        if let Some((tag, ts, ttl)) = cache_read() {
            let fresh = now_secs().saturating_sub(ts) < ttl;
            let latest = normalize(&tag);
            if fresh && !latest.is_empty() && compare(&latest, &normalize(VERSION)) <= 0 {
                set_phase(Phase::Latest(latest));
                return;
            }
        }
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
    // 1) 正路：api.github.com；2) 直连不通/被限流就换镜像；3) 都不行再问 github.com 的跳转。
    // 只有第 1 条是「刚出炉」的结果，后两条走的是别人的缓存/CDN，可能晚几个版本，缓存时间给短一点。
    let mut limited: Option<u64> = None;
    for (i, url) in api_sources().iter().enumerate() {
        match fetch_json(url) {
            Ok(json) => {
                finish(&json, None, i == 0);
                return Ok(());
            }
            Err(FetchErr::Limited(secs)) => limited = Some(secs),
            Err(FetchErr::Other) => {}
        }
    }
    if let Some(tag) = fetch_tag_by_redirect() {
        finish("", Some(tag), false);
        return Ok(());
    }
    match limited {
        Some(secs) => set_phase(Phase::Limited(secs)),
        None => set_phase(Phase::Failed),
    }
    Ok(())
}

enum FetchErr {
    Limited(u64),
    Other,
}

fn api_sources() -> Vec<String> {
    let base = format!("https://api.github.com/repos/{}/releases/latest", REPO);
    // 镜像会缓存上游响应（自己刚发的版都能读到上一版），加个时间戳把缓存冲掉；
    // api.github.com 会忽略不认识的查询参数，加上也不影响
    let bust = format!("{}?cb={}", base, now_secs());
    vec![base, format!("{}{}", PROXY, bust)]
}

/// 拿到 tag 之后的公共流程：比版本、挑附件、下载
fn finish(json: &str, tag_opt: Option<String>, trusted: bool) {
    let had_json = !json.trim().is_empty();
    let tag = match tag_opt.or_else(|| pick(json, "tag_name")) {
        Some(t) => t,
        None => {
            set_phase(Phase::Failed);
            return;
        }
    };
    let latest = normalize(&tag);
    if latest.is_empty() {
        set_phase(Phase::Failed);
        return;
    }
    if compare(&latest, &normalize(VERSION)) <= 0 {
        cache_write(&latest, if trusted { CACHE_TTL } else { CACHE_TTL_SHORT });
        set_phase(Phase::Latest(latest));
        return;
    }
    // 只认和当前程序同一条版本线的附件（例如 Launcher-egui-v0.3.20.exe）
    let want = exe_family();
    let mut chosen: Option<String> = None;
    for u in asset_urls(json) {
        let name = u.rsplit('/').next().unwrap_or("");
        if family_of(name) == want {
            chosen = Some(u);
            break;
        }
    }
    let dl = match chosen {
        Some(u) => u,
        None => {
            // 走的是「只拿到 tag」的兜底：发行版里一定有按约定命名的包，按当前 exe 名字推出来
            if !had_json {
                match guess_asset_url(&latest) {
                    Some(u) => u,
                    None => {
                        set_phase(Phase::NoAsset(latest));
                        return;
                    }
                }
            } else {
                set_phase(Phase::NoAsset(latest));
                return;
            }
        }
    };

    set_phase(Phase::Downloading(format!("v{}", latest)));
    let dest = std::env::temp_dir().join(format!("launcher_update_v{}.exe", latest));
    let _ = std::fs::remove_file(&dest);
    if !download(&dl, &dest) {
        set_phase(Phase::Failed);
        return;
    }
    set_phase(Phase::Ready(format!("v{}", latest)));
}

/// 直连下载失败就走镜像（github.com 上的 release 下载地址在这台机器上经常连不上）
fn download(url: &str, dest: &PathBuf) -> bool {
    let ok = |p: &PathBuf| {
        std::fs::metadata(p).map(|m| m.len() >= 10000).unwrap_or(false)
    };
    if curl_file(url, dest).is_ok() && ok(dest) {
        return true;
    }
    let alt = format!("{}{}", PROXY, url);
    if curl_file(&alt, dest).is_ok() && ok(dest) {
        return true;
    }
    let _ = std::fs::remove_file(dest);
    false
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

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn cache_path() -> PathBuf {
    // 放用户数据目录，别在程序目录（exe 旁边）生文件；
    // 老版本写在 exe 旁边的 update-cache.txt 自动搬一次
    let p = crate::config::data_dir().join("update-cache.txt");
    if !p.is_file() {
        if let Some(old) = crate::config::exe_dir().map(|d| d.join("update-cache.txt")) {
            if old.is_file() && std::fs::copy(&old, &p).is_ok() {
                let _ = std::fs::remove_file(&old);
            }
        }
    }
    p
}

fn cache_read() -> Option<(String, u64, u64)> {
    let text = std::fs::read_to_string(cache_path()).ok()?;
    let mut tag = String::new();
    let mut ts = 0u64;
    let mut ttl = CACHE_TTL;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("tag=") {
            tag = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("ts=") {
            ts = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("ttl=") {
            ttl = v.trim().parse().unwrap_or(CACHE_TTL);
        }
    }
    if tag.is_empty() {
        None
    } else {
        Some((tag, ts, ttl))
    }
}

/// ttl 决定这份缓存能用多久：正路（api 直连）查到的结果给 6 小时；
/// 镜像 / 跳转兜底拿到的可能本身就是旧的，只给几分钟，免得把「没更新」这个
/// 错误结论缓存半天，导致新版本迟迟发现不了
fn cache_write(tag: &str, ttl: u64) {
    let text = format!("tag={}\nts={}\nttl={}\n", tag, now_secs(), ttl);
    let _ = std::fs::write(cache_path(), text);
}

/// curl 取文本：返回 (HTTP 状态码, 正文)。status 只代表 curl 自己跑没跑起来，
/// 403（限流）也是 exit 0，所以必须把状态码单独抠出来，否则会被当成「拿到内容了」
fn curl_text(url: &str) -> Option<(u32, String)> {
    let out = Command::new("curl.exe")
        .args([
            "-sSL",
            "--max-time",
            "20",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "Cache-Control: no-cache",
            "-A",
            "Launcher-Updater",
            "-w",
            "\n__HTTP__%{http_code}",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let i = text.rfind("__HTTP__")?;
    let code = text[i + "__HTTP__".len()..].trim().parse::<u32>().ok()?;
    Some((code, text[..i].to_string()))
}

fn fetch_json(url: &str) -> Result<String, FetchErr> {
    let (code, body) = curl_text(url).ok_or(FetchErr::Other)?;
    if (200..300).contains(&code) && body.contains("tag_name") {
        return Ok(body);
    }
    if code == 403 || code == 429 {
        let secs = if body.contains("rate limit") {
            rate_reset_secs()
        } else {
            600
        };
        return Err(FetchErr::Limited(secs));
    }
    Err(FetchErr::Other)
}

/// 匿名限流还剩多久恢复：rate_limit 这个端点本身不占配额，可以放心问
fn rate_reset_secs() -> u64 {
    let out = Command::new("curl.exe")
        .args([
            "-sS",
            "-D",
            "-",
            "-o",
            "NUL",
            "--max-time",
            "10",
            "-A",
            "Launcher-Updater",
            "https://api.github.com/rate_limit",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    if let Ok(o) = out {
        let text = String::from_utf8_lossy(&o.stdout).to_lowercase();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("x-ratelimit-reset:") {
                if let Ok(reset) = v.trim().parse::<u64>() {
                    return reset.saturating_sub(now_secs());
                }
            }
        }
    }
    600
}

/// 兜底：直接访问 github.com/.../releases/latest，让它 302 到 /releases/tag/vX.Y.Z，
/// 从最终地址里把 tag 抠出来（不消耗 API 配额）
fn fetch_tag_by_redirect() -> Option<String> {
    let url = format!(
        "https://github.com/{}/releases/latest?cb={}",
        REPO,
        now_secs()
    );
    let out = Command::new("curl.exe")
        .args([
            "-sSL",
            "--max-time",
            "15",
            "-H",
            "Cache-Control: no-cache",
            "-A",
            "Launcher-Updater",
            "-o",
            "NUL",
            "-w",
            "%{url_effective}",
            &url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let i = s.rfind("/releases/tag/")?;
    let tag = s[i + "/releases/tag/".len()..]
        .trim()
        .trim_end_matches('/')
        .to_string();
    if tag.starts_with('v') && tag.len() > 1 {
        Some(tag)
    } else {
        None
    }
}

/// 只有 tag、没有附件清单时，按约定从当前 exe 名字推出附件名：
/// Launcher-egui-v0.7.23.exe + tag v0.7.24 → .../download/v0.7.24/Launcher-egui-v0.7.24.exe
fn guess_asset_url(latest: &str) -> Option<String> {
    let p = std::env::current_exe().ok()?;
    let stem = p.file_stem()?.to_string_lossy().to_string();
    // 名字里带版本（Launcher-v0.7.39.exe）就取版本前面那段当产品线；
    // 不带版本的（Launcher.exe）就直接用整名当产品线。
    let head = match stem.rfind("-v") {
        Some(i) if stem[i + 2..]
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false) =>
        {
            &stem[..i]
        }
        _ => stem.as_str(),
    };
    Some(format!(
        "https://github.com/{}/releases/download/v{}/{}-v{}.exe",
        REPO, latest, head, latest
    ))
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
