//! 扫描「Apps」目录并按关键词自动分类（对应 C# 版的 GroupGuess / ShortcutPanel）。
//!
//! 和旧版保持一致：只看文件名，不解析快捷方式目标，避免启动变慢。

use std::path::{Path, PathBuf};

/// 12 个默认分类，顺序即界面上的展示顺序。
pub const DEFAULT_GROUPS: &[&str] = &[
    "聊天", "AI", "编程", "下载", "通讯", "网络", "系统", "办公", "设计", "影音", "工具", "其他",
];

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub group: String,
}

fn hit(s: &str, keys: &[&str]) -> bool {
    keys.iter().any(|k| s.contains(k))
}

/// 文件名 -> 分类名
pub fn guess(file_name: &str) -> &'static str {
    let s = file_name.to_lowercase();

    if hit(
        &s,
        &[
            "qq", "wechat", "weixin", "微信", "dingtalk", "钉钉", "telegram", "discord", "whatsapp",
            "飞书", "lark", "skype", "yy", "聊天", "会议", "meeting", "zoom", "kook",
        ],
    ) {
        return "聊天";
    }

    if hit(
        &s,
        &[
            "豆包", "doubao", "chatgpt", "gpt", "copilot", "claude", "gemini", "kimi", "通义",
            "文心", "元宝", "ollama", "comfyui", "midjourney", "stable-diffusion", "sd-webui",
            "chatbox", "lmstudio", "大模型", "智能体",
        ],
    ) {
        return "AI";
    }

    if hit(
        &s,
        &[
            "code", "编程", "winhex", "hex", "block", "harness", "git", "python", "idea", "pycharm",
            "sublime", "dev_", "notepad", "navicat", "xshell", "putty", "studio", "编译器",
            "opencode", "串口调试助手",
        ],
    ) {
        return "编程";
    }

    if hit(
        &s,
        &[
            "迅雷", "thunder", "idm", "夸克", "网盘", "云盘", "115网盘", "天翼云", "motrix",
            "aria2", "qbittorrent", "utorrent", "比特彗星", "bitcomet", "下载", "磁力", "种子",
            "netdisk",
        ],
    ) {
        return "下载";
    }

    if hit(
        &s,
        &[
            "远程", "mstsc", "手机助手", "向日葵", "teamviewer", "anydesk", "易共享", "蓝牙",
            "bluetooth", "串口", "serial", "投屏",
        ],
    ) {
        return "通讯";
    }

    if hit(
        &s,
        &[
            "wireshark", "tp-link", "tplink", "网络", "网速", "ping", "路由", "抓包", "vpn",
            "fiddler", "代理", "加速器", "浏览器", "chrome", "firefox", "edge",
        ],
    ) {
        return "网络";
    }

    if hit(
        &s,
        &[
            "windows", "win11", "win10", "win7", "轻松设置", "winhance", "优化", "驱动", "固件",
            "磁盘", "分区", "dism", "注册表", "regworkshop", "设备管理", "控制面板",
            "control panel", "系统", "修复", "引导", "rufus", "wintool", "程序和功能", "服务",
            "计算机管理", "命令提示符", "cmd", "powershell", "声音", "关机", "重启", "注销",
            "用户账户", "运行", "任务管理器", "组策略", "火绒", "安全", "杀毒",
        ],
    ) {
        return "系统";
    }

    if hit(
        &s,
        &[
            "office", "word", "excel", "powerpoint", "ppt", "wps", "pdf", "notion", "印象笔记",
            "思维导图", "xmind", "有道", "翻译", "文档", "表格", "onenote", "markitdown",
            "workbuddy",
        ],
    ) {
        return "办公";
    }

    if hit(
        &s,
        &[
            "photoshop", "photo", "corel", "cad", "altium", "protel", "proe", "pro/e",
            "solidworks", "edrawmax", "绘图", "图形", "设计", "图像", "illustrator", "figma",
            "eda", "三维", "3d",
        ],
    ) {
        return "设计";
    }

    if hit(
        &s,
        &[
            "优酷", "影视", "爱奇艺", "腾讯视频", "网易云", "音乐", "player", "vlc", "漫剧",
            "动漫", "bilibili", "哔哩", "视频", "potplayer", "播放器", "剪映", "jianying", "剪辑",
            "audition", "aimp", "kwmusic", "mp3", "foobar", "音频", "audio",
        ],
    ) {
        return "影音";
    }

    if hit(
        &s,
        &[
            "clean", "清理", "管家", "geek", "卸载", "精灵", "升级", "图件", "wsapp", "测试", "工具",
            "压缩", "解压", "截图", "计算器", "录屏", "二维码", "autohotkey", "cheat engine",
            "beyond compare", "管理器", "burner", "efftool", "fab", "copy lnk", "del lnk",
        ],
    ) {
        return "工具";
    }

    "其他"
}

/// 递归扫描（开始菜单用），只收 .lnk/.url，深度最多 4 层。
pub fn scan_deep(dir: &Path, groups: &[String]) -> Vec<Item> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
        if depth > 4 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path.is_symlink() {
                    walk(&path, depth + 1, out);
                }
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let ext = ext.to_lowercase();
            if !matches!(ext.as_str(), "lnk" | "url") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let n = stem.trim();
            // 跳过卸载/帮助之类的条目
            let low = n.to_lowercase();
            if low.contains("卸载") || low.contains("uninstall") || n.is_empty() {
                continue;
            }
            out.push((n.to_string(), path));
        }
    }
    let mut raw = Vec::new();
    walk(dir, 0, &mut raw);
    let mut items: Vec<Item> = raw
        .into_iter()
        .map(|(name, path)| Item {
            group: guess(&name).to_string(),
            name,
            path,
        })
        .collect();
    let rank = |g: &str| {
        groups
            .iter()
            .position(|x| x == g)
            .unwrap_or(groups.len())
    };
    items.sort_by(|a, b| {
        rank(&a.group)
            .cmp(&rank(&b.group))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items
}

/// 扫描目录，返回按「分类顺序 + 名称」排好序的条目。
pub fn scan(dir: &Path, groups: &[String]) -> Vec<Item> {
    let mut items = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return items;
    };

    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let ext = ext.to_lowercase();
        if !matches!(ext.as_str(), "lnk" | "exe" | "url" | "bat" | "cmd" | "msc") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let group = guess(stem).to_string();
        items.push(Item {
            name: stem.to_string(),
            path,
            group,
        });
    }

    let rank = |g: &str| {
        groups
            .iter()
            .position(|x| x == g)
            .unwrap_or(groups.len())
    };
    items.sort_by(|a, b| {
        rank(&a.group)
            .cmp(&rank(&b.group))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items
}
