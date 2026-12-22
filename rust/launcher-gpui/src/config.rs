//! panel.cfg 的读写，跟 C# 版共用同一份文件。
//!
//! 为了不破坏 C# 版写进去的其它键（图标大小、分组归属、sysview 等），
//! 这里保留原始行序：已知的键就地改值，未知的键原样写回。

use std::path::{Path, PathBuf};

pub const DEFAULT_GROUPS: &[&str] = &[
    "聊天", "AI", "编程", "下载", "通讯", "网络", "系统", "办公", "设计", "影音", "工具", "其他",
];

pub struct Config {
    path: PathBuf,
    lines: Vec<String>,
}

impl Config {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("panel.cfg");
        let lines = std::fs::read_to_string(&path)
            .map(|text| text.lines().map(|s| s.to_string()).collect())
            .unwrap_or_default();
        let mut cfg = Self { path, lines };
        if cfg.lines.is_empty() {
            cfg.lines.push("# 快捷启动面板配置".to_string());
        }
        cfg
    }

    fn find(&self, key: &str) -> Option<usize> {
        let prefix = format!("{key}=");
        self.lines
            .iter()
            .position(|line| line.trim_start().starts_with(&prefix))
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let prefix = format!("{key}=");
        let idx = self.find(key)?;
        Some(
            self.lines[idx]
                .trim_start()
                .trim_start_matches(&prefix)
                .trim()
                .to_string(),
        )
    }

    pub fn set(&mut self, key: &str, value: impl ToString) {
        let value = value.to_string();
        match self.find(key) {
            Some(idx) => {
                let prefix = format!("{key}=");
                let trimmed = self.lines[idx].trim_start().to_string();
                if let Some(rest) = trimmed.strip_prefix(&prefix) {
                    let _ = rest;
                }
                self.lines[idx] = format!("{prefix}{value}");
            }
            None => self.lines.push(format!("{key}={value}")),
        }
    }

    pub fn save(&self) {
        let body = self.lines.join("\r\n") + "\r\n";
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.path, body);
    }

    /// `group|名称|分类`、`sysgroup|名称|分类` 这种「|」分隔的行
    pub fn get_bar(&self, prefix: &str) -> Option<String> {
        self.lines
            .iter()
            .find(|line| line.trim_start().starts_with(prefix))
            .map(|line| line.trim_start().trim_start_matches(prefix).trim().to_string())
    }

    /// 写入一条「|」分隔的行：整行替换，没有就追加
    pub fn set_bar(&mut self, prefix: &str, value: &str) {
        let line = format!("{prefix}{value}");
        match self
            .lines
            .iter()
            .position(|l| l.trim_start().starts_with(prefix))
        {
            Some(idx) => self.lines[idx] = line,
            None => self.lines.push(line),
        }
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        match self.get(key).as_deref() {
            Some("1") | Some("true") | Some("True") => true,
            Some("0") | Some("false") | Some("False") => false,
            _ => default,
        }
    }

    pub fn start_pos(&self) -> String {
        let v = self.get("startpos").unwrap_or_default().trim().to_lowercase();
        if v.is_empty() {
            // 默认「记住上次位置」：用户拖过/改过的窗口大小和位置下次照旧
            "last".to_string()
        } else {
            v
        }
    }

    pub fn edge_hide(&self) -> bool {
        self.get_bool("edgehide", true)
    }

    pub fn tray_icon(&self) -> bool {
        self.get_bool("trayicon", true)
    }

    pub fn autostart(&self) -> bool {
        self.get_bool("autostart", false)
    }

    pub fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let raw = self.get("window")?;
        let parts: Vec<i32> = raw
            .split(',')
            .filter_map(|s| s.trim().parse::<i32>().ok())
            .collect();
        if parts.len() == 4 {
            let (x, y, w, h) = (parts[0], parts[1], parts[2], parts[3]);
            if w > 300 && h > 300 {
                return Some((x, y, w, h));
            }
        }
        None
    }

    pub fn set_bounds(&mut self, rect: (i32, i32, i32, i32)) {
        self.set("window", format!("{},{},{},{}", rect.0, rect.1, rect.2, rect.3));
    }

    pub fn groups(&self) -> Vec<String> {
        let list: Vec<String> = self
            .get("groups")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if list.is_empty() {
            DEFAULT_GROUPS.iter().map(|s| s.to_string()).collect()
        } else if list.len() == 7 {
            // C# 版早期 7 分类，读到就升级成 12 类（跟原版 EnsureGroups 一致）
            DEFAULT_GROUPS.iter().map(|s| s.to_string()).collect()
        } else {
            list
        }
    }
}
