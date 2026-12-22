//! 联网检查更新：直接问 GitHub 的 releases/latest。
//!
//! 不引 HTTP 依赖，借用系统自带的 PowerShell 取 tag（WinHTTP 走系统代理也更省事），
//! 拿回来跟当前版本比一下。

use crate::win;

pub const VERSION: &str = "0.8.0";

/// Rust 移植版单独用 `rust-v*` 标签发版，避免跟 C# 版的 v1.0.x 混在一起
pub fn is_rust_tag(tag: &str) -> bool {
    tag.trim().to_lowercase().starts_with("rust-v")
}

/// 返回 (最新 tag, 下载页/发行页地址)
pub fn check(repo: &str) -> Option<(String, String)> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let script = format!(
        "try{{$r=Invoke-RestMethod -Uri '{url}' -Headers @{{'User-Agent'='launcher-gpui'}} -TimeoutSec 12; Write-Output $r.tag_name}}catch{{}}"
    );
    let out = win::powershell(&script)?;
    let tag = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if tag.is_empty() {
        return None;
    }
    Some((
        tag.clone(),
        format!("https://github.com/{repo}/releases/tag/{tag}"),
    ))
}

fn parse(v: &str) -> Vec<u32> {
    v.trim()
        .trim_start_matches("rust-")
        .trim_start_matches(['v', 'V'])
        .split('.')
        .filter_map(|s| {
            s.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .ok()
        })
        .collect()
}

/// 远端版本是否比本机新
pub fn is_newer(remote: &str, local: &str) -> bool {
    let a = parse(remote);
    let b = parse(local);
    for i in 0..a.len().max(b.len()) {
        let x = *a.get(i).unwrap_or(&0);
        let y = *b.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}
