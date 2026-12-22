//! 「系统」页的数据源：扫开始菜单里的快捷方式 + 拿 UWP 的 AUMID。
//!
//! UWP 没法直接跑 exe，只能走 `shell:AppsFolder\<AUMID>`；
//! AUMID 通过系统自带的 `Get-StartApps` 拿（比自己写 IShellFolder 枚举省事且等价）。

use std::path::{Path, PathBuf};

pub struct SysEntry {
    pub name: String,
    /// 启动目标：快捷方式路径，或 shell:AppsFolder\AUMID
    pub target: String,
    pub is_uwp: bool,
    pub group: String,
}

fn start_menu_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Ok(base) = std::env::var(var) {
            let p = if var == "ProgramData" {
                PathBuf::from(base).join("Microsoft/Windows/Start Menu/Programs")
            } else {
                PathBuf::from(base).join("Microsoft/Windows/Start Menu/Programs")
            };
            if p.exists() {
                out.push(p);
            }
        }
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out, depth + 1);
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

fn skip_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["卸载", "uninstall", "readme", "帮助", "help", "更新日志", "changelog"]
        .iter()
        .any(|k| lower.contains(k))
}

/// 首字母分组：中文/其它都归到 #
fn letter_of(name: &str) -> String {
    match name.chars().next() {
        Some(ch) if ch.is_ascii_alphabetic() => ch.to_ascii_uppercase().to_string(),
        _ => "#".to_string(),
    }
}

/// 扫描开始菜单（阻塞，建议放后台线程跑）
pub fn scan() -> Vec<SysEntry> {
    let mut files = Vec::new();
    for dir in start_menu_dirs() {
        walk(&dir, &mut files, 0);
    }

    let mut out: Vec<SysEntry> = Vec::new();
    for path in files {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.trim().is_empty() || skip_name(&name) {
            continue;
        }
        if out.iter().any(|e| e.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        out.push(SysEntry {
            group: letter_of(&name),
            name,
            target: path.display().to_string(),
            is_uwp: false,
        });
    }

    // UWP：Get-StartApps 输出 "名称<TAB>AppID"
    if let Some(result) = crate::win::powershell(
        "Get-StartApps | ForEach-Object { \"$($_.Name)`t$($_.AppID)\" }",
    ) {
        let text = String::from_utf8_lossy(&result.stdout);
        for line in text.lines() {
            let mut parts = line.splitn(2, '\t');
            let name = parts.next().unwrap_or("").trim();
            let appid = parts.next().unwrap_or("").trim();
            // 只收 UWP（AUMID 形如 PackageFamily_xxx!App）；带路径的是普通 exe/bat，跳过
            let looks_like_path = appid.contains('\\')
                || appid.contains('/')
                || appid.to_lowercase().ends_with(".exe")
                || appid.to_lowercase().ends_with(".bat")
                || appid.to_lowercase().ends_with(".lnk");
            if name.is_empty() || !appid.contains('!') || looks_like_path {
                continue;
            }
            if out.iter().any(|e| e.name.eq_ignore_ascii_case(name)) {
                continue;
            }
            out.push(SysEntry {
                group: letter_of(name),
                name: name.to_string(),
                target: format!("shell:AppsFolder\\{appid}"),
                is_uwp: true,
            });
        }
    }

    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
    });

    // 调试：LAUNCHER_DUMP_SYS=1 把扫描结果写到 %TEMP%\launcher_sys_scan.txt
    if std::env::var("LAUNCHER_DUMP_SYS").is_ok() {
        let text: String = out
            .iter()
            .map(|e| format!("{}\t{}\t{}\n", e.name, if e.is_uwp { "uwp" } else { "lnk" }, e.target))
            .collect();
        let _ = std::fs::write(std::env::temp_dir().join("launcher_sys_scan.txt"), text);
    }
    out
}
