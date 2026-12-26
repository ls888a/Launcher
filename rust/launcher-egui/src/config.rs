//! 配置读写：`%LOCALAPPDATA%\Launcher\panel-egui.cfg`（key=value），
//! 不碰 C# 版的 panel.cfg；程序目录（exe 旁边）不留文件。

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// 玻璃底色不透明度（0.15 ~ 0.95）
    pub glass: f32,
    /// 视图：grid / category / alpha / list（「我的」页）
    pub view: String,
    /// 视图（「系统」页，两页各记各的）
    pub view_sys: String,
    /// 图标尺寸 32 / 48 / 64
    pub icon: i32,
    /// light / dark
    pub theme: String,
    /// single / double
    pub click: String,
    pub topmost: bool,
    pub edge_hide: bool,
    pub autostart: bool,
    /// 启动应用后自动收起
    pub start_hide: bool,
    /// 启动位置：bottom / top / center / topleft / bottomleft / topright / bottomright / remember
    pub startpos: String,
    /// 系统页排在第一页
    pub sys_first: bool,
    /// 任务栏通知区域显示托盘图标
    pub tray: bool,
    /// 显示样式：panel（完整面板）/ dock（胶囊条）
    pub style: String,
    /// 「菜单显示」每屏几列（0 = 自动，按窗口宽度排）
    pub gcols: i32,
    /// 「菜单显示」每屏几行（0 = 自动，内容多了就滚）
    pub grows: i32,
    /// 胶囊条里固定的应用名（最多 5 个，按顺序从左到右）
    pub pins: Vec<String>,
    /// DockUi 保持：胶囊条一直显示，鼠标离开也不自动收成把手
    pub dock_keep: bool,
    /// 胶囊条弹出的那块面板自己的位置（左上角）。i32::MIN = 还没摆过，开面板时居中
    pub px: i32,
    pub py: i32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            x: i32::MIN,
            y: i32::MIN,
            w: 690,
            h: 580,
            glass: 0.95,
            view: "grid".to_string(),
            view_sys: "list".to_string(),
            icon: 48,
            theme: "dark".to_string(),
            click: "single".to_string(),
            topmost: false,
            edge_hide: true,
            autostart: true,
            start_hide: true,
            startpos: "bottom".to_string(),
            sys_first: false,
            tray: true,
            style: "dock".to_string(),
            gcols: 0,
            grows: 0,
            pins: Vec::new(),
            dock_keep: false,
            px: i32::MIN,
            py: i32::MIN,
        }
    }
}

/// exe 所在目录（配置搬走后只剩程序本身，不再往里写东西）
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
}

/// 用户数据目录：`%LOCALAPPDATA%\Launcher`。
/// 配置、更新缓存、Apps 目录都放这儿 —— 程序目录（exe 旁边）保持干净，
/// 免安装程序放在任何位置都不会在它旁边生成文件。
/// 调试可以用 `LC_DATA=<目录>` 覆盖，免得测试把真实配置改花。
pub fn data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("LC_DATA") {
        let p = PathBuf::from(v.trim());
        if !p.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(&p);
            return p;
        }
    }
    let base = std::env::var("LOCALAPPDATA")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var("APPDATA").ok().map(PathBuf::from));
    let d = match base {
        Some(b) => b.join("Launcher"),
        None => return exe_dir().unwrap_or_else(|| PathBuf::from(".")),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}

/// 老版本把配置写在 exe 旁边：首次运行时搬一份到用户目录，并把 exe 旁边那份删掉
/// （它是程序自己生成的，不是用户的文件）。
fn migrate_from_exe_dir(name: &str, dest: &PathBuf) -> bool {
    if dest.is_file() {
        return true;
    }
    let Some(old) = exe_dir().map(|d| d.join(name)) else {
        return false;
    };
    if !old.is_file() {
        return false;
    }
    if std::fs::copy(&old, dest).is_err() {
        return false;
    }
    let _ = std::fs::remove_file(&old);
    true
}

pub fn cfg_path() -> PathBuf {
    let p = data_dir().join("panel-egui.cfg");
    migrate_from_exe_dir("panel-egui.cfg", &p);
    p
}

impl Config {
    pub fn load() -> Self {
        let mut c = Config::default();
        let Ok(text) = std::fs::read_to_string(cfg_path()) else {
            return c;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let num = || v.parse::<f32>().ok();
            match k {
                "x" => {
                    if let Some(n) = num() {
                        c.x = n as i32
                    }
                }
                "y" => {
                    if let Some(n) = num() {
                        c.y = n as i32
                    }
                }
                "w" => {
                    if let Some(n) = num() {
                        c.w = (n as i32).clamp(480, 1600)
                    }
                }
                "h" => {
                    if let Some(n) = num() {
                        c.h = (n as i32).clamp(380, 1200)
                    }
                }
                "glass" => {
                    if let Some(n) = num() {
                        c.glass = n.clamp(0.15, 0.95)
                    }
                }
                "view" => c.view = v.to_string(),
                "viewsys" => c.view_sys = v.to_string(),
                "icon" => {
                    if let Some(n) = num() {
                        c.icon = match n as i32 {
                            32 => 32,
                            48 => 48,
                            _ => 64,
                        }
                    }
                }
                "theme" => c.theme = v.to_string(),
                "click" => c.click = v.to_string(),
                "topmost" => c.topmost = v == "1" || v == "true",
                "edgehide" => c.edge_hide = v == "1" || v == "true",
                "autostart" => c.autostart = v == "1" || v == "true",
                "starthide" => c.start_hide = v == "1" || v == "true",
                "startpos" => c.startpos = v.to_string(),
                "sysfirst" => c.sys_first = v == "1" || v == "true",
                "tray" => c.tray = v == "1" || v == "true",
                "style" => c.style = v.to_string(),
                "gcols" => {
                    if let Some(n) = num() {
                        c.gcols = (n as i32).clamp(0, 16)
                    }
                }
                "grows" => {
                    if let Some(n) = num() {
                        c.grows = (n as i32).clamp(0, 12)
                    }
                }
                "px" => {
                    if let Some(n) = num() {
                        c.px = n as i32
                    }
                }
                "py" => {
                    if let Some(n) = num() {
                        c.py = n as i32
                    }
                }
                "dockkeep" => c.dock_keep = v == "1" || v == "true",
                "pins" => {
                    // 以前这里写死 .take(5)：胶囊条最多只能存 5 个图标，
                    // 第 6 个开始「这次能用、下次启动就没了」——用户加一堆图标时分不清是自己没加上
                    c.pins = v
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                }
                _ => {}
            }
        }
        if c.style != "dock" {
            c.style = "panel".into();
        }
        // 「启动位置」里的四个角（topleft/bottomleft/topright/bottomright）已经从菜单里去掉，
        // 老配置里要是还留着这几个值，菜单会显示成「记住上次位置」但实际还摆在角上，
        // 看着像菜单没生效。这里统一归到底部，和菜单里能选的值保持一致。
        if !matches!(
            c.startpos.as_str(),
            "bottom" | "top" | "center" | "remember"
        ) {
            c.startpos = "bottom".into();
        }
        c
    }

    pub fn save(&self) {
        let text = format!(
            "[panel]\n\
             x={}\ny={}\nw={}\nh={}\n\
             glass={:.2}\nview={}\nviewsys={}\nicon={}\ntheme={}\nclick={}\n\
             topmost={}\nedgehide={}\nautostart={}\nstarthide={}\n\
             startpos={}\nsysfirst={}\ntray={}\nstyle={}\ngcols={}\ngrows={}\n\
             px={}\npy={}\ndockkeep={}\npins={}\n",
            self.x,
            self.y,
            self.w,
            self.h,
            self.glass,
            self.view,
            self.view_sys,
            self.icon,
            self.theme,
            self.click,
            self.topmost as u8,
            self.edge_hide as u8,
            self.autostart as u8,
            self.start_hide as u8,
            self.startpos,
            self.sys_first as u8,
            self.tray as u8,
            self.style,
            self.gcols,
            self.grows,
            self.px,
            self.py,
            self.dock_keep as u8,
            self.pins.join(",")
        );
        let _ = std::fs::write(cfg_path(), text);
    }
}



