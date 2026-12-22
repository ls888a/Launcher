//! Launcher 的 Rust + GPUI 重写版（第三阶段：把 C# 版的功能补齐）。
//!
//! 与 C# 版的对应关系：
//!   config.rs     <- panel.cfg 读写（与 C# 版共用同一份）
//!   apps.rs       <- ShortcutPanel.GroupGuess / 扫 Apps 目录
//!   startmenu.rs  <- 系统页：开始菜单 + UWP AUMID
//!   icons.rs      <- 壳图标提取
//!   edge.rs       <- EdgeTick：贴边自动收起（3px 细线 + 动画 + 保持区）
//!   tray.rs       <- SetupTray：托盘图标 + 右键菜单
//!   guard.rs      <- StartWatchdog / WatchLoop / 单实例互斥体
//!   update.rs     <- 联网检查 GitHub 最新版本
//!   win.rs        <- 其余原生调用（置顶、圆角、拖动、开机自启…）
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod backdrop;
mod config;
mod edge;
mod guard;
mod icons;
mod startmenu;
mod tray;
mod update;
mod win;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, ease_in_out, img, linear_color_stop, linear_gradient, point, px, rgba, size, Animation,
    AnimationExt, AnyElement, App, Bounds, BoxShadow, Context, FocusHandle, Hsla, ImageSource,
    MouseButton, MouseDownEvent, ObjectFit, Render, SharedString, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions,
};

// ---------------- 配色（液态玻璃：苹果 HUD 那种亮色奶白玻璃） ----------------

const C_TEXT: u32 = 0x1A2130F5;
const C_MUTED: u32 = 0x1A21309C;
const C_FAINT: u32 = 0x1A213064;
/// 玻璃本体的奶白 tint（压在霜化底图上）
/// 苹果的液态玻璃是「透」的，之前的 C2（76% 不透明）太奶了，降到 55% 左右
const GLASS_TINT: u32 = 0xFFFFFF12;
/// 面板圆角：苹果 HUD 是大圆角，16 太方了
const PANEL_R: f32 = 30.0;

/// 当前是不是深色（跟随系统时启动按注册表定一次，切主题时重算）
static THEME_DARK: AtomicBool = AtomicBool::new(false);

fn theme_dark() -> bool {
    THEME_DARK.load(Ordering::Relaxed)
}

/// 亮色里写的颜色，深色模式自动换成对应的深色一套。
/// 这样整个界面只有一份颜色表，加主题不用把几十处字面量再抄一遍。
fn shade(hex: u32) -> u32 {
    if !theme_dark() {
        return hex;
    }
    match hex {
        0x1A2130F5 => 0xFFFFFFF2,
        0x1A21309C => 0xFFFFFF8C,
        0x1A213064 => 0xFFFFFF52,
        0xF2F6FFB4 => 0x0A1020B8, // 玻璃 tint
        0xF6F9FFC4 => 0x101A2EC4, // 面板玻璃 tint（奶白）
        0xF4F7FEC0 => 0x101A2EBE, // 面板玻璃 tint（奶白）
        0xFFFFFF3C => 0x0A10203C, // 纯透明玻璃 tint
        0xFFFFFF52 => 0x0A102052,
        0xFFFFFF5E => 0xFFFFFF1E, // 图标白玻璃片
        0xFFFFFF9E => 0xFFFFFF34, // 图标白玻璃描边
        0x1A213012 => 0x00000012,
        0xFFFFFFAE => 0xFFFFFF9C, // tint 顶部
        0x1A213016 => 0xFFFFFF1A, // 左右柔边
        0xFFFFFF42 => 0xFFFFFF30, // 面板柔和描边
        0xFFFFFF4E => 0xFFFFFF30, // 图标 hover 玻璃片
        0xF7FAFF3C => 0x0A102038, // 系统毛玻璃模式下的淡 tint
        0xF6F9FFEF => 0x1C2436EE, // 菜单玻璃底
        0xFFFFFF8C => 0xFFFFFF6E, // 菜单玻璃描边
        0xFFFFFF30 => 0xFFFFFF1A, // 图标玻璃底
        0xFFFFFF55 => 0xFFFFFF2C, // 图标玻璃描边
        0xFFFFFF5A => 0xFFFFFF30, // 图标玻璃 hover
        0xFBFCFEF4 => 0x1A2233F2, // 菜单底
        0x66000000 => 0x66000000,
        0x66D8FF44 => 0x66D8FF3A, // 色散（青）
        0xFF9BD83A => 0xFF9BD832, // 色散（粉）
        0xFFFFFF1E => 0xFFFFFF18,
        0xFFFFFF6E => 0xFFFFFF66, // 玻璃主描边
        0xFFFFFFA8 => 0xFFFFFF8A, // 顶边高光
        0xFFFFFF10 => 0xFFFFFF0E, // 内侧高光晕
        0xFFFFFF38 => 0xFFFFFF22, // 左上镜面 bloom
        0x1A213014 => 0xFFFFFF12, // 玻璃内侧暗边
        0x1A21300F => 0xFFFFFF10,
        0x1A21301C => 0xFFFFFF16,
        0x1A21301E => 0xFFFFFF14,
        0x1A21302E => 0xFFFFFF1C,
        0x1A21300A => 0xFFFFFF12,
        0x1A213018 => 0xFFFFFF18,
        0x1A213020 => 0xFFFFFF1A,
        0x1A213024 => 0xFFFFFF22,
        0x1A213028 => 0xFFFFFF24,
        0x1A213034 => 0xFFFFFF2E,
        0x1A213048 => 0xFFFFFF3A,
        0x1A213008 => 0xFFFFFF0C,
        0x1A213000 => 0xFFFFFF00,
        0x1A21302A => 0x00000070,
        0x1A21301A => 0x00000038,
        0x1A21302C => 0x00000040,
        0xD8483F20 => 0xE0575A33, // 关闭悬停
        0xB4432EAA => 0xFF9B7A99,
        0x2F7BFF22 => 0x5FA8FF33,
        0x2F7BFF3A => 0x5FA8FF55,
        0x2F7BFF4C => 0x5FA8FF66,
        0x1F5FD8FF => 0x9CCBFFF0,
        0x2F7BFFDD => 0x7FB6FFD0,
        0x4E8CFFCC => 0x7FB6FFAA,
        0x4E8CFFAA => 0x9FC8FF66,
        0x7FB6FF1C => 0x7FB6FF32, // 左上蓝光球
        0xB48CFF18 => 0x9A7BFF2C, // 右下紫光球
        0x7FB6FF3A => 0x7FB6FF38,
        0xB48CFF36 => 0x9A7BFF2E,
        0xFFFFFF7A => 0xDCEBFF30,
        0x2F7BFF2C => 0x5FA8FF40,
        other => other,
    }
}

fn c(hex: u32) -> Hsla {
    rgba(shade(hex)).into()
}

/// 鼠标当前在窗口内的位置（右键菜单跟着它弹）
fn ctx_point() -> (f32, f32) {
    let (cx, cy) = win::cursor_pos();
    match main_hwnd().and_then(win::window_rect) {
        Some((wx, wy, _, _)) => ((cx - wx) as f32, (cy - wy) as f32),
        None => (120.0, 120.0),
    }
}

/// 把「归类到」的结果盖到扫描结果上：先按显示名，再按文件名（跟 C# 版的键一致）
fn apply_group_overrides(cfg: &config::Config, items: &mut [apps::Item]) {
    for it in items.iter_mut() {
        let by_name = format!("group|{}|", it.name);
        if let Some(g) = cfg.get_bar(&by_name) {
            it.group = g;
            continue;
        }
        if let Some(file) = it.path.file_name().and_then(|s| s.to_str()) {
            let by_file = format!("group|{}|", file.replace('|', "_"));
            if let Some(g) = cfg.get_bar(&by_file) {
                it.group = g;
            }
        }
    }
}

const PANEL_W: f32 = 690.0;
const PANEL_H: f32 = 580.0;
const APP_DIR_NAME: &str = "Apps";

/// 系统页顶部的固定入口
const SYSTEM_ITEMS: &[(&str, &str)] = &[
    ("设置", "ms-settings:"),
    ("控制面板", "control.exe"),
    ("任务管理器", "taskmgr.exe"),
    ("命令提示符", "cmd.exe"),
    ("PowerShell", "powershell.exe"),
    ("注册表编辑器", "regedit.exe"),
    ("服务", "services.msc"),
    ("设备管理器", "devmgmt.msc"),
    ("磁盘管理", "diskmgmt.msc"),
    ("程序和功能", "appwiz.cpl"),
    ("系统信息", "msinfo32.exe"),
    ("资源监视器", "resmon.exe"),
    ("计算机管理", "compmgmt.msc"),
    ("系统配置", "msconfig.exe"),
    ("网络连接", "ncpa.cpl"),
    ("声音", "mmsys.cpl"),
    ("电源选项", "powercfg.cpl"),
    ("日期和时间", "timedate.cpl"),
    ("截图工具", "ms-screenclip:"),
    ("任务计划程序", "taskschd.msc"),
    ("事件查看器", "eventvwr.msc"),
    ("存储设置", "ms-settings:storagesense"),
    ("Windows 更新", "ms-settings:windowsupdate"),
    ("默认应用", "ms-settings:defaultapps"),
];

/// 托盘/原生线程回传的主窗口句柄（HWND 不是 Send，只能存成 isize）
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

fn main_hwnd() -> Option<windows::Win32::Foundation::HWND> {
    let raw = MAIN_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        None
    } else {
        Some(unsafe { windows::Win32::Foundation::HWND(raw as *mut _) })
    }
}

// ---------------- 状态 ----------------

/// 排布方式，对应 C# 的 视图：类别 / 字母 / 网格 / 列表
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Category,
    Letter,
    Grid,
    List,
}

impl View {
    fn label(self) -> &'static str {
        match self {
            View::Category => "类别",
            View::Letter => "字母",
            View::Grid => "网格",
            View::List => "列表",
        }
    }

    fn all() -> [View; 4] {
        [View::Category, View::Letter, View::Grid, View::List]
    }

    fn as_key(self) -> &'static str {
        match self {
            View::Category => "group",
            View::Letter => "letter",
            View::Grid => "grid",
            View::List => "list",
        }
    }

    fn from_key(key: &str) -> View {
        match key {
            "letter" => View::Letter,
            "grid" => View::Grid,
            "list" => View::List,
            _ => View::Category,
        }
    }
}

/// 当前弹出的下拉
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Menu {
    #[default]
    None,
    View,
    Settings,
    Theme,
    StartPos,
    IconSize,
    /// 打开方式：单击 / 双击
    OpenMode,
    /// 启动后：自动最小化面板 / 保持不动
    AfterLaunch,
    /// 右键点某个图标（idx + 是不是系统页）
    Ctx { idx: usize, sys: bool },
}

/// 外观三档：液态玻璃（亮）/ 深色 / 跟随系统
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemeMode {
    Liquid,
    Dark,
    System,
}

impl ThemeMode {
    fn label(self) -> &'static str {
        match self {
            ThemeMode::Liquid => "浅色（液态玻璃）",
            ThemeMode::Dark => "深色",
            ThemeMode::System => "跟随系统",
        }
    }

    fn as_key(self) -> &'static str {
        match self {
            ThemeMode::Liquid => "liquid",
            ThemeMode::Dark => "dark",
            ThemeMode::System => "system",
        }
    }

    /// 菜单里显示用的短名（跟 C# 的 浅色/深色/跟随系统 对齐）
    fn short(self) -> &'static str {
        match self {
            ThemeMode::Liquid => "浅色",
            ThemeMode::Dark => "深色",
            ThemeMode::System => "跟随系统",
        }
    }

    fn from_key(key: &str) -> ThemeMode {
        match key.trim().to_lowercase().as_str() {
            "dark" => ThemeMode::Dark,
            "system" => ThemeMode::System,
            // 老配置里 theme=light 也归到液态玻璃
            _ => ThemeMode::Liquid,
        }
    }

    fn all() -> [ThemeMode; 3] {
        [ThemeMode::Liquid, ThemeMode::Dark, ThemeMode::System]
    }

    fn dark(self) -> bool {
        match self {
            ThemeMode::Liquid => false,
            ThemeMode::Dark => true,
            ThemeMode::System => win::system_is_dark(),
        }
    }
}

/// 启动位置 8 档，跟 C# 的 ApplyStartPos 一致
const START_POS: &[(&str, &str)] = &[
    ("top", "顶部"),
    ("bottom", "底部"),
    ("topleft", "左上"),
    ("topright", "右上"),
    ("bottomleft", "左下"),
    ("bottomright", "右下"),
    ("center", "居中"),
    ("last", "记住上次位置"),
];

/// 图标尺寸三档，跟 C# 的 32/48/64 一致
const ICON_SIZES: &[(f32, &str)] = &[(32.0, "小"), (48.0, "中"), (64.0, "大")];

/// 系统页扫出来的条目（图标在后台线程里补）
struct SysItem {
    name: String,
    /// 快捷方式路径，或 shell:AppsFolder\<AUMID>
    target: String,
    uwp: bool,
    icon: Option<Arc<gpui::RenderImage>>,
}

enum UpdateState {
    Checking,
    Available(String, String),
    Latest,
    Failed,
}

struct Launcher {
    items: Vec<apps::Item>,
    icons: Vec<Option<Arc<gpui::RenderImage>>>,
    groups: Vec<String>,
    page: usize,
    apps_dir: PathBuf,
    /// 窗口背后的「霜化」截图
    frost: Option<Arc<gpui::RenderImage>>,
    view: View,
    sys_view: View,
    search_open: bool,
    query: String,
    menu: Menu,
    /// 菜单弹出的时刻：用来忽略「打开菜单那次点击自己的 mouse_up」，
    /// 否则菜单刚画出来就被遮罩收走（表现为闪一下就没了）
    menu_since: std::time::Instant,
    theme: ThemeMode,
    start_pos: String,
    icon_size: f32,
    /// 单击打开（true，默认）/ 双击打开（false）
    open_single: bool,
    /// 启动后自动把面板最小化（收起到边上）
    min_launch: bool,
    /// 系统页排在第一页
    sys_first: bool,
    /// 右键菜单在该坐标弹出（窗口内相对坐标）
    ctx_at: (f32, f32),
    topmost: bool,
    focus: FocusHandle,

    cfg: config::Config,
    edge_hide: bool,
    autostart: bool,
    tray_on: bool,
    edge: Arc<Mutex<edge::EdgeController>>,

    sys_items: Vec<SysItem>,
    sys_loading: bool,
    update: UpdateState,
    /// 手动「检查更新」用：起后台线程去查，结果仍回到 update 通道
    kick_update: Arc<dyn Fn() + Send + Sync>,
    /// 窗口尺寸防抖落盘的代号（只有最后一次改动才真正写 cfg）
    save_gen: u64,
    /// 上一次看到的窗口矩形，用来过滤重复的 bounds 通知
    last_rect: Option<(i32, i32, i32, i32)>,
}

impl Launcher {
    fn new(
        apps_dir: PathBuf,
        cfg: config::Config,
        frost: Option<Arc<gpui::RenderImage>>,
        edge: Arc<Mutex<edge::EdgeController>>,
        update: UpdateState,
        kick_update: Arc<dyn Fn() + Send + Sync>,
        cx: &mut Context<Self>,
    ) -> Self {
        let groups = cfg.groups();
        let mut items = apps::scan(&apps_dir, &groups);
        apply_group_overrides(&cfg, &mut items);
        let icons = items.iter().map(|it| icons::load_icon(&it.path)).collect();

        let edge_hide = cfg.edge_hide();
        let autostart = win::autostart_enabled();
        let tray_on = cfg.tray_icon();
        let view = View::from_key(&cfg.get("myview").unwrap_or_else(|| "group".into()));
        let sys_view = View::from_key(&cfg.get("sysview").unwrap_or_else(|| "letter".into()));
        let theme = ThemeMode::from_key(&cfg.get("theme").unwrap_or_else(|| "liquid".into()));
        let start_pos = cfg.start_pos();
        let icon_size = cfg
            .get("iconsize")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| (32.0..=72.0).contains(v))
            .unwrap_or(48.0);
        // C# 的 open= 是 single / double
        let open_single = cfg.get("open").map(|v| v != "double").unwrap_or(true);
        let min_launch = cfg.get("minlaunch").map(|v| v == "1").unwrap_or(false);
        let sys_first = cfg.get("sysfirst").map(|v| v == "1").unwrap_or(false);
        let topmost = cfg.get("topmost").map(|v| v != "0").unwrap_or(true);

        Self {
            items,
            icons,
            groups,
            // 调试用：LAUNCHER_PAGE=1 直接开在「系统」页（本机鼠标注入被环境锁住，只能这样验界面）
            page: if std::env::var("LAUNCHER_PAGE").ok().as_deref() == Some("1") {
                1
            } else {
                0
            },
            apps_dir,
            frost,
            view,
            sys_view,
            search_open: false,
            query: String::new(),
            menu: match std::env::var("LAUNCHER_MENU").ok().as_deref() {
                Some("view") => Menu::View,
                Some("settings") => Menu::Settings,
                Some("theme") => Menu::Theme,
                Some("startpos") => Menu::StartPos,
                Some("iconsize") => Menu::IconSize,
                Some("openmode") => Menu::OpenMode,
                Some("afterlaunch") => Menu::AfterLaunch,
                Some("ctx") => Menu::Ctx { idx: 0, sys: false },
                _ => Menu::None,
            },
            menu_since: std::time::Instant::now(),
            theme,
            start_pos,
            icon_size,
            open_single,
            min_launch,
            sys_first,
            ctx_at: (0.0, 0.0),
            topmost,
            focus: cx.focus_handle(),
            cfg,
            edge_hide,
            autostart,
            tray_on,
            edge,
            sys_items: Vec::new(),
            sys_loading: true,
            update,
            kick_update,
            save_gen: 0,
            last_rect: None,
        }
    }

    /// 窗口被拖动/拉伸之后：防抖 700ms 把大小和位置落盘，下次启动照旧
    fn on_window_bounds_changed(&mut self, cx: &mut Context<Self>) {
        let Some(hwnd) = main_hwnd() else { return };
        let Some(rect) = win::window_rect(hwnd) else { return };
        if win::is_maximized(hwnd) || win::is_minimized(hwnd) {
            return;
        }
        if self.last_rect == Some(rect) {
            return;
        }
        self.last_rect = Some(rect);
        // 贴边控制器记的「展开矩形」也要跟着更新，不然收起动作会按旧尺寸算
        {
            let mut e = self.edge.lock().unwrap();
            if !e.collapsed {
                e.open_rect = Some(edge::Rect {
                    x: rect.0,
                    y: rect.1,
                    w: rect.2,
                    h: rect.3,
                });
            }
        }
        self.save_gen = self.save_gen.wrapping_add(1);
        let gen = self.save_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(700))
                .await;
            let _ = this.update(cx, |this, _| {
                if this.save_gen == gen {
                    this.save_cfg();
                }
            });
        })
        .detach();
    }

    fn reload_items(&mut self) {
        let mut items = apps::scan(&self.apps_dir, &self.groups);
        apply_group_overrides(&self.cfg, &mut items);
        let icons = items.iter().map(|it| icons::load_icon(&it.path)).collect();
        self.items = items;
        self.icons = icons;
    }

    /// 把「归类到」的结果盖到扫描结果上（先按 名称，再按 文件名）
    fn apply_groups_now(&mut self) {
        apply_group_overrides(&self.cfg, &mut self.items);
    }

    /// 切外观：算一次真实亮暗，改全局旗标，再让窗口/底图跟上
    fn set_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.theme = mode;
        THEME_DARK.store(mode.dark(), Ordering::Relaxed);
        self.cfg.set("theme", mode.as_key());
        self.save_cfg();
        if let Some(hwnd) = main_hwnd() {
            win::apply_window_chrome(hwnd, theme_dark());
        }
        self.rebuild_frost();
        cx.notify();
    }

    /// 重新抓屏做霜化底图（切主题后底图的冷暖要跟着变）
    fn rebuild_frost(&mut self) {
        let Some(hwnd) = main_hwnd() else { return };
        let Some((x, y, w, h)) = win::window_rect(hwnd) else { return };
        let e = self.edge.lock().unwrap();
        let collapsed = e.collapsed;
        drop(e);
        if collapsed {
            return;
        }
        let scale = win::primary_scale();
        if let Some(shot) = backdrop::capture(
            (x as f32 * scale) as i32,
            (y as f32 * scale) as i32,
            (w as f32 * scale) as i32,
            (h as f32 * scale) as i32,
        ) {
            self.frost = Some(backdrop::to_render_image(backdrop::frost(&shot)));
        }
    }

    /// 配置回盘（顺手把窗口位置也记住，下次「记住上次位置」用得上）
    fn save_cfg(&mut self) {
        self.cfg.set("edgehide", if self.edge_hide { 1 } else { 0 });
        self.cfg.set("trayicon", if self.tray_on { 1 } else { 0 });
        self.cfg.set("autostart", if self.autostart { 1 } else { 0 });
        self.cfg.set("topmost", if self.topmost { 1 } else { 0 });
        self.cfg.set("open", if self.open_single { "single" } else { "double" });
        self.cfg.set("minlaunch", if self.min_launch { 1 } else { 0 });
        self.cfg.set("sysfirst", if self.sys_first { 1 } else { 0 });
        self.cfg.set("myview", self.view.as_key());
        self.cfg.set("sysview", self.sys_view.as_key());
        if let Some(hwnd) = main_hwnd() {
            let collapsed = self.edge.lock().map(|e| e.collapsed).unwrap_or(false);
            // 最大化时窗口矩形是整屏，记下来下次启动就成大屏了，所以跳过
            if !collapsed && !win::is_maximized(hwnd) {
                if let Some(rect) = win::window_rect(hwnd) {
                    self.cfg.set_bounds(rect);
                }
            }
        }
        self.cfg.save();
    }

    /// 当前页是不是「系统」页（page 存的是页签位置，勾了「系统页排在第一页」位置 0 就是系统）
    fn on_sys(&self) -> bool {
        if self.sys_first {
            self.page == 0
        } else {
            self.page == 1
        }
    }

    fn visible(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return (0..self.items.len()).collect();
        }
        self.items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                it.name.to_lowercase().contains(&q)
                    || it.path.to_string_lossy().to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn visible_sys(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        self.sys_items
            .iter()
            .enumerate()
            .filter(|(_, it)| q.is_empty() || it.name.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }

    fn grouped(&self, idxs: &[usize]) -> Vec<(String, Vec<usize>)> {
        let mut out: Vec<(String, Vec<usize>)> = Vec::new();
        for &idx in idxs {
            let group = &self.items[idx].group;
            match out.iter_mut().find(|(g, _)| g == group) {
                Some((_, v)) => v.push(idx),
                None => out.push((group.clone(), vec![idx])),
            }
        }
        out.sort_by_key(|(g, _)| {
            self.groups
                .iter()
                .position(|x| x == g)
                .unwrap_or(self.groups.len())
        });
        out
    }

    fn by_letter(&self, idxs: &[usize], sys: bool) -> Vec<(String, Vec<usize>)> {
        let mut out: Vec<(String, Vec<usize>)> = Vec::new();
        for &idx in idxs {
            let name = if sys {
                &self.sys_items[idx].name
            } else {
                &self.items[idx].name
            };
            let key = match name.chars().next() {
                Some(ch) if ch.is_ascii_alphabetic() => ch.to_ascii_uppercase().to_string(),
                _ => "#".to_string(),
            };
            match out.iter_mut().find(|(g, _)| *g == key) {
                Some((_, v)) => v.push(idx),
                None => out.push((key, vec![idx])),
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    // ---------------- 液态玻璃背景层 ----------------

    fn backdrop(&self) -> AnyElement {
        let mut layer = div().absolute().inset_0().overflow_hidden();

        // 系统毛玻璃生效时（QQ 音乐那种真·实时模糊），就别再压自绘霜化图了，
        // 只留一层很淡的 tint，让 DWM 的模糊直接透上来。
        let acrylic = win::ACRYLIC_OK.load(Ordering::Relaxed)
            || std::env::var("LAUNCHER_FORCE_ACRYLIC").is_ok();

        // 底图是「重霜化」的：底下的东西被糊成色块，只剩环境色调，
        // 这样既不会看着像在「折射另一个应用的画面」，又是真正的玻璃底色
        if !acrylic {
            if let Some(shot) = self.frost.clone() {
                layer = layer.child(
                    img(ImageSource::Render(shot))
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full()
                        .object_fit(ObjectFit::Cover),
                );
            }
        }

        if acrylic {
            layer = layer.child(div().absolute().inset_0().bg(c(0xF7FAFF3C)));
        } else {
            // tint 不能是平板一块白（那看着就是张纸）：顶部更亮更透，
            // 往下压一点点冷调，光有方向才像玻璃
            layer = layer.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(c(0xFFFFFF26), 0.0),
                        linear_color_stop(c(GLASS_TINT), 1.0),
                    )),
            );
        }

        layer
            // 顶部冷光（按窗口高度取比例，窗口可大可小）
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(232.))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(c(0xFFFFFF66), 0.0),
                        linear_color_stop(c(0xFFFFFF00), 1.0),
                    )),
            )
            // 底部内阴影：玻璃有厚度，底边会压暗一点
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(104.))
                    .bg(linear_gradient(
                        0.0,
                        linear_color_stop(c(0x1A213022), 0.0),
                        linear_color_stop(c(0x1A213000), 1.0),
                    )),
            )
            // 左上角高光球：缓慢漂移，制造"液体"流动感
            .child(
                div()
                    .absolute()
                    .left(px(-140.0))
                    .top(px(-180.0))
                    .w(px(560.0))
                    .h(px(560.0))
                    .rounded_full()
                    .shadow(vec![BoxShadow::new(px(0.), px(0.), c(0x7FB6FF1C))
                        .blur_radius(px(210.))
                        .spread_radius(px(70.))])
                    .with_animation(
                        "blob-a",
                        Animation::new(Duration::from_secs(13))
                            .repeat()
                            .with_easing(ease_in_out),
                        |el, t| el.left(px(-140.0 - 70.0 * t)),
                    ),
            )
            // 右下角冷紫光球
            .child(
                div()
                    .absolute()
                    .right(px(-180.0))
                    .bottom(px(-240.0))
                    .w(px(600.0))
                    .h(px(600.0))
                    .rounded_full()
                    .shadow(vec![BoxShadow::new(px(0.), px(0.), c(0xB48CFF18))
                        .blur_radius(px(220.))
                        .spread_radius(px(80.))])
                    .with_animation(
                        "blob-b",
                        Animation::new(Duration::from_secs(17))
                            .repeat()
                            .with_easing(ease_in_out),
                        |el, t| el.right(px(-180.0 - 90.0 * t)),
                    ),
            )
            // 斜向流光：一道柔白高光缓缓扫过整块玻璃（亮玻璃上的光是白的）
            .child(div().absolute().inset_0().with_animation(
                "sheen",
                Animation::new(Duration::from_secs(18)).repeat(),
                |el, t| {
                    el.bg(linear_gradient(
                        30.0 + 360.0 * t,
                        linear_color_stop(c(0xFFFFFF26), 0.0),
                        linear_color_stop(c(0xFFFFFF00), 0.45),
                    ))
                },
            ))
            // 左上镜面 bloom：静的一团柔光，玻璃上「有一层反光」的关键
            .child(
                div()
                    .absolute()
                    .left(px(-90.))
                    .top(px(-130.))
                    .w(px(420.))
                    .h(px(300.))
                    .rounded_full()
                    .shadow(vec![BoxShadow::new(px(0.), px(0.), c(0xFFFFFF38))
                        .blur_radius(px(130.))
                        .spread_radius(px(20.))]),
            )
            // 玻璃边缘（分四边画，才有苹果那种「上亮下暗」的厚度感）
            // 主体 1px 描边（比四边统一高光弱一点，避免像贴了张白边纸）
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(PANEL_R))
                    .border_1()
                    .border_color(c(0xFFFFFF24)),
            )
            // 左右两侧的柔和收边：不用硬线，用一条窄渐变把边缘压暗一点点，
            // 苹果那个 HUD 的边就是这样「化」进去的，没有一条看得见的白线
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(PANEL_R * 0.5))
                    .bottom(px(PANEL_R * 0.5))
                    .w(px(56.))
                    .bg(linear_gradient(
                        90.0,
                        linear_color_stop(c(0x1A213016), 0.0),
                        linear_color_stop(c(0x1A213000), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .right_0()
                    .top(px(PANEL_R * 0.5))
                    .bottom(px(PANEL_R * 0.5))
                    .w(px(56.))
                    .bg(linear_gradient(
                        270.0,
                        linear_color_stop(c(0x1A213016), 0.0),
                        linear_color_stop(c(0x1A213000), 1.0),
                    )),
            )
            // 顶边高光：中间最亮，两头淡出（光从上方打下来）
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(PANEL_R * 0.7))
                    .right(px(PANEL_R * 0.7))
                    .h(px(1.))
                    .bg(linear_gradient(
                        90.0,
                        linear_color_stop(c(0xFFFFFF00), 0.0),
                        linear_color_stop(c(0xFFFFFF7A), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(PANEL_R * 0.7))
                    .right(px(PANEL_R * 0.7))
                    .h(px(1.))
                    .bg(linear_gradient(
                        270.0,
                        linear_color_stop(c(0xFFFFFF00), 0.0),
                        linear_color_stop(c(0xFFFFFF7A), 1.0),
                    )),
            )
            // 底边暗线：玻璃下方的厚度阴影
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left(px(PANEL_R * 0.7))
                    .right(px(PANEL_R * 0.7))
                    .h(px(1.))
                    .bg(c(0x1A213016)),
            )
            .into_any_element()
    }

    // ---------------- 通用小部件 ----------------

    fn magnifier(&self) -> AnyElement {
        div()
            .w(px(14.))
            .h(px(14.))
            .relative()
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(px(9.))
                    .h(px(9.))
                    .rounded_full()
                    .border_1()
                    .border_color(c(C_MUTED)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(8.))
                    .top(px(8.))
                    .w(px(4.))
                    .h(px(2.))
                    .bg(c(C_MUTED)),
            )
            .into_any_element()
    }

    fn pill(&self) -> gpui::Div {
        div()
            .h(px(30.))
            .flex()
            .items_center()
            .rounded_full()
            .bg(c(0x1A21300F))
            .border_1()
            .border_color(c(0x1A21301C))
    }

    fn round_button(
        &self,
        id: &'static str,
        glyph: &'static str,
        action: impl Fn(&mut Launcher, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .h(px(30.))
            .w(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(c(0x1A21300F))
            .border_1()
            .border_color(c(0x1A21301C))
            .text_size(px(13.))
            .text_color(c(C_MUTED))
            .cursor_pointer()
            .hover(|s| s.bg(c(0x1A21302E)).text_color(c(C_TEXT)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, window, cx| action(this, window, cx)),
            )
            .child(glyph)
            .into_any_element()
    }

    // ---------------- 标题栏 ----------------

    fn tab(&self, label: &'static str, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let active = idx == self.page;
        div()
            .id(SharedString::from(format!("tab-{idx}")))
            .px(px(14.))
            .h(px(30.))
            .flex()
            .items_center()
            .rounded(px(9.))
            .text_size(px(13.))
            .text_color(if active { c(C_TEXT) } else { c(C_MUTED) })
            .when(active, |d| {
                d.bg(c(0x1A213018))
                    .border_1()
                    .border_color(c(0x1A213028))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(1.), c(0x1A21301E)).blur_radius(px(8.))
                    ])
            })
            .cursor_pointer()
            .hover(|s| s.text_color(c(C_TEXT)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    this.page = idx;
                    this.menu = Menu::None;
                    cx.notify();
                }),
            )
            .child(label)
            .into_any_element()
    }

    /// 标题栏上的更新胶囊：有新版本就显示，点一下打开发行页
    fn update_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match &self.update {
            UpdateState::Available(tag, url) => {
                let tag = tag.clone();
                let url = url.clone();
                Some(
                    div()
                        .id("update-pill")
                        .h(px(24.))
                        .px(px(10.))
                        .mr(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .rounded_full()
                        .bg(c(0x2F7BFF22))
                        .border_1()
                        .border_color(c(0x2F7BFF4C))
                        .text_size(px(11.))
                        .text_color(c(0x1F5FD8FF))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(0x2F7BFF3A)).text_color(c(C_TEXT)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_this, _ev, _w, _cx| {
                                win::shell_open_raw(&url);
                            }),
                        )
                        .child("↑")
                        .child(format!("新版本 {tag}"))
                        .into_any_element(),
                )
            }
            UpdateState::Checking => Some(
                div()
                    .h(px(24.))
                    .mr(px(6.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .text_size(px(11.))
                    .text_color(c(C_FAINT))
                    .child("检查更新…")
                    .into_any_element(),
            ),
            UpdateState::Latest => Some(
                div()
                    .h(px(24.))
                    .mr(px(6.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .text_size(px(11.))
                    .text_color(c(C_FAINT))
                    .child("已是最新")
                    .into_any_element(),
            ),
            UpdateState::Failed => Some(
                div()
                    .h(px(24.))
                    .mr(px(6.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .text_size(px(11.))
                    .text_color(c(0xB4432EAA))
                    .child("更新检查失败")
                    .into_any_element(),
            ),
        }
    }

    fn titlebar(&self, cx: &mut Context<Self>) -> AnyElement {
        // 中间这条空白既当拖动手柄，也用来关掉下拉
        let grip = div()
            .id("titlebar-grip")
            .flex_1()
            .h_full()
            .cursor_move()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    this.menu = Menu::None;
                    win::begin_window_drag();
                    cx.notify();
                }),
            );

        let mut inner = div()
            .h(px(48.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.tab(if self.sys_first { "系统" } else { "我的" }, 0, cx))
            .child(self.tab(if self.sys_first { "我的" } else { "系统" }, 1, cx))
            .child(grip);

        if let Some(pill) = self.update_pill(cx) {
            inner = inner.child(pill);
        }

        inner
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(C_FAINT))
                    .mr(px(8.))
                    .child(format!("Rust {}", update::VERSION)),
            )
            .child(self.window_button("—", |window, _cx| window.minimize_window()))
            .child(self.window_button("□", |_window, _cx| {
                if let Some(hwnd) = main_hwnd() {
                    win::toggle_maximize(hwnd);
                }
            }))
            // 关闭 = 收起（贴边收成细线），真退出在托盘和设置菜单里
            .child(
                div()
                    .id("btn-close")
                    .w(px(34.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .text_color(c(C_MUTED))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(0xD8483F20)).text_color(c(C_TEXT)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.hide_to_edge(cx);
                            cx.notify();
                        }),
                    )
                    .child("✕"),
            )
            .into_any_element()
    }

    fn window_button(
        &self,
        glyph: &'static str,
        action: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        div()
            .id(SharedString::from(format!("wbtn-{glyph}")))
            .w(px(34.))
            .h(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(px(12.))
            .text_color(c(C_MUTED))
            .cursor_pointer()
            .hover(|s| s.bg(c(0x1A21301C)).text_color(c(C_TEXT)))
            .on_mouse_down(MouseButton::Left, move |_ev, window, cx| action(window, cx))
            .child(glyph)
            .into_any_element()
    }

    /// 收起：先挪到最近的边，再缩成细线
    fn hide_to_edge(&mut self, _cx: &mut Context<Self>) {
        let Some(hwnd) = main_hwnd() else { return };
        let Some(rect) = win::window_rect(hwnd) else {
            return;
        };
        let (l, t, r, b) = win::work_area();

        let candidates = [
            (edge::Rect { x: l, y: rect.1, w: rect.2, h: rect.3 }, (rect.0 - l).abs()),
            (
                edge::Rect { x: r - rect.2, y: rect.1, w: rect.2, h: rect.3 },
                (r - (rect.0 + rect.2)).abs(),
            ),
            (edge::Rect { x: rect.0, y: t, w: rect.2, h: rect.3 }, (rect.1 - t).abs()),
            (
                edge::Rect { x: rect.0, y: b - rect.3, w: rect.2, h: rect.3 },
                (b - (rect.1 + rect.3)).abs(),
            ),
        ];
        let mut best = candidates[0];
        for cand in candidates {
            if cand.1 < best.1 {
                best = cand;
            }
        }
        let target = best.0;

        let mut e = self.edge.lock().unwrap();
        e.enabled = self.edge_hide;
        win::move_window(hwnd, target.x, target.y, target.w, target.h);
        e.set_target(target);
        e.collapse_now(hwnd);
    }

    fn show_panel(&mut self, _cx: &mut Context<Self>) {
        let Some(hwnd) = main_hwnd() else { return };
        win::show_normal(hwnd);
        let mut e = self.edge.lock().unwrap();
        if e.collapsed {
            e.expand_now(hwnd);
        }
        drop(e);
        win::set_topmost(hwnd, self.topmost);
    }

    // ---------------- 工具条 ----------------

    fn search_area(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.search_open {
            let placeholder = self.query.is_empty();
            let shown = if placeholder {
                "输入名称筛选（英文/数字）".to_string()
            } else {
                self.query.clone()
            };
            let focus = self.focus.clone();

            return self
                .pill()
                .id("search-field")
                .flex_1()
                .px(px(12.))
                .gap(px(8.))
                .cursor(gpui::CursorStyle::IBeam)
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.as_str();
                    match key {
                        "backspace" => {
                            this.query.pop();
                        }
                        "escape" => {
                            this.search_open = false;
                            this.query.clear();
                        }
                        _ => {
                            // 后端还不支持 IME，这里只能收英文/数字/符号
                            if let Some(ch) = ev.keystroke.key_char.as_ref() {
                                if !ev.keystroke.modifiers.control
                                    && !ev.keystroke.modifiers.platform
                                {
                                    this.query.push_str(ch);
                                }
                            }
                        }
                    }
                    cx.notify();
                }))
                .child(self.magnifier())
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .text_color(if placeholder { c(C_FAINT) } else { c(C_TEXT) })
                        .child(shown),
                )
                .child(
                    div()
                        .id("search-close")
                        .w(px(18.))
                        .h(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_size(px(11.))
                        .text_color(c(C_FAINT))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(0x1A21302E)).text_color(c(C_TEXT)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, window, cx| {
                                this.search_open = false;
                                this.query.clear();
                                focus.focus(window, cx);
                                cx.notify();
                            }),
                        )
                        .child("✕"),
                )
                .into_any_element();
        }

        // 收起状态：一个放大镜按钮，点开才变成输入框（跟 C# 版一致）
        self.pill()
            .id("search-toggle")
            .w(px(34.))
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(c(0x1A21302E)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, window, cx| {
                    this.search_open = true;
                    this.menu = Menu::None;
                    this.focus.focus(window, cx);
                    cx.notify();
                }),
            )
            .child(self.magnifier())
            .into_any_element()
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (shown, total) = if self.on_sys() {
            (self.visible_sys().len(), self.sys_items.len())
        } else {
            (self.visible().len(), self.items.len())
        };
        let count_text = if shown == total {
            format!("{total}")
        } else {
            format!("{shown}/{total}")
        };
        let view = if self.on_sys() { self.sys_view } else { self.view };

        let mut bar = div()
            .h(px(44.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().when(self.search_open, |d| d.w(px(0.))).child(""))
            .child(self.search_area(cx))
            .child(
                // 视图按钮 + 下拉
                div()
                    .id("view-btn")
                    .h(px(30.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded_full()
                    .bg(c(0x1A21300F))
                    .border_1()
                    .border_color(c(0x1A21301C))
                    .text_size(px(12.))
                    .text_color(c(C_MUTED))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(0x1A21302E)).text_color(c(C_TEXT)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            let next = if this.menu == Menu::View {
                                Menu::None
                            } else {
                                Menu::View
                            };
                            this.set_menu(next);
                            cx.notify();
                        }),
                    )
                    .child(format!("视图：{}", view.label()))
                    .child(div().text_color(c(C_FAINT)).child(count_text))
                    .child(div().text_size(px(9.)).text_color(c(C_FAINT)).child("▾")),
            )
            .child(self.round_button(
                "open-folder",
                "▤",
                |this, _w, _cx| {
                    win::shell_open(&this.apps_dir);
                },
                cx,
            ))
            .child(self.round_button(
                "refresh",
                "⟳",
                |this, _w, cx| {
                    this.reload_items();
                    this.sys_loading = true;
                    cx.notify();
                },
                cx,
            ));

        bar = bar.child(self.round_button(
            "settings-btn",
            "⋯",
            |this, _w, cx| {
                let next = if this.menu == Menu::Settings {
                    Menu::None
                } else {
                    Menu::Settings
                };
                this.set_menu(next);
                cx.notify();
            },
            cx,
        ));

        bar.into_any_element()
    }

    // ---------------- 下拉菜单 ----------------

    /// 切换下拉：记下时间戳，好让遮罩忽略「打开菜单这一下」自己的 mouse_up
    fn set_menu(&mut self, m: Menu) {
        if m != Menu::None && m != self.menu {
            self.menu_since = std::time::Instant::now();
        }
        self.menu = m;
    }

    /// 菜单弹出来还不到 220ms 就当这记点击是「打开菜单那一下」的余波，不处理
    fn menu_settled(&self) -> bool {
        self.menu_since.elapsed() > Duration::from_millis(220)
    }

    fn menu_row(
        &self,
        label: &str,
        checked: bool,
        enabled: bool,
        action: impl Fn(&mut Launcher, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let color = if enabled { c(C_MUTED) } else { c(0x1A213048) };
        let mut row = div()
            .id(SharedString::from(format!("mi-{label}")))
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(7.))
            .text_size(px(12.))
            .text_color(color)
            .child(
                div()
                    .w(px(12.))
                    .text_size(px(11.))
                    .text_color(c(0x2F7BFFDD))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().flex_1().child(label.to_string()));

        if enabled {
            row = row
                .cursor_pointer()
                .occlude()
                .hover(|s| s.bg(c(0x1A21301E)).text_color(c(C_TEXT)))
                // 用 mouse_up 而不是 mouse_down：down 一按下就关菜单的话，
                // 随后的 up 会落到已经露出来的图标格子上，变成误启动应用
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, window, cx| {
                        this.menu = Menu::None;
                        action(this, window, cx);
                        cx.notify();
                    }),
                );
        }
        row.into_any_element()
    }

    /// 所有菜单共用的液态玻璃底：半透明 + 顶亮底暗的玻璃切边
    fn menu_glass(&self, el: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
        el.rounded(px(14.))
            .bg(c(0xF6F9FFEF))
            .border_1()
            .border_color(c(0xFFFFFF8C))
            .shadow(vec![
                BoxShadow::new(px(0.), px(10.), c(0x1A213038)).blur_radius(px(28.))
            ])
    }

    fn menu_shell(&self, right: f32, width: f32, children: Vec<AnyElement>) -> AnyElement {
        let mut panel = self
            .menu_glass(
                div()
                    .id("menu-shell")
                    .occlude()
                    .absolute()
                    .top(px(96.))
                    .right(px(right))
                    .w(px(width))
                    .p(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(1.)),
            );
        for child in children {
            panel = panel.child(child);
        }
        panel.into_any_element()
    }

    fn separator(&self) -> AnyElement {
        div()
            .h(px(1.))
            .my(px(4.))
            .mx(px(4.))
            .bg(c(0x1A213020))
            .into_any_element()
    }

    /// 右键菜单：跟在鼠标位置弹
    fn menu_at(&self, x: f32, y: f32, w: f32, children: Vec<AnyElement>) -> AnyElement {
        // 窗口尺寸是可变的（默认 690×580，用户能拖大拖小），要按实际宽度夹住
        let win_w = main_hwnd()
            .and_then(win::window_rect)
            .map(|r| r.2 as f32)
            .unwrap_or(PANEL_W);
        let max_x = (win_w - w - 10.0).max(10.0);
        let x = x.min(max_x).max(10.0);
        let mut panel = self.menu_glass(
            div()
                .id("ctx-shell")
                .occlude()
                .absolute()
                .top(px(y))
                .left(px(x))
                .w(px(w))
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(1.)),
        );
        for child in children {
            panel = panel.child(child);
        }
        panel.into_any_element()
    }

    /// 菜单分组标题（右键菜单里「归类到」那一行）
    fn menu_caption(&self, text: &str) -> AnyElement {
        div()
            .px(px(10.))
            .pt(px(4.))
            .pb(px(2.))
            .text_size(px(10.))
            .text_color(c(C_FAINT))
            .child(text.to_string())
            .into_any_element()
    }

    fn menu_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let shell = self.menu_content(cx);
        if self.menu == Menu::None {
            return shell;
        }
        // 整窗铺一层「遮罩」接住点击：这样菜单外的点击不会漏到底下的图标上（会误启动应用）
        div()
            .id("menu-layer")
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("menu-scrim")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            // 打开菜单的那次按下自带的 mouse_up 会落在这层遮罩上，
                            // 不拦的话菜单刚出现就被关掉（闪一下就没了）
                            if !this.menu_settled() {
                                return;
                            }
                            this.set_menu(Menu::None);
                            cx.notify();
                        }),
                    ),
            )
            .child(shell)
            .into_any_element()
    }

    fn menu_content(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.menu {
            Menu::None => div().into_any_element(),
            Menu::View => {
                let current = if self.on_sys() { self.sys_view } else { self.view };
                let mut rows = Vec::new();
                for v in View::all() {
                    rows.push(self.menu_row(
                        v.label(),
                        v == current,
                        true,
                        move |this, _w, cx| {
                            if this.on_sys() {
                                this.sys_view = v;
                            } else {
                                this.view = v;
                            }
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ));
                }
                self.menu_shell(120., 120., rows)
            }
            Menu::Settings => {
                let topmost = self.topmost;
                let edge_on = self.edge_hide;
                let boot = self.autostart;
                let tray_on = self.tray_on;
                let sys_first = self.sys_first;
                let open_label: String = format!(
                    "打开方式（{}）…",
                    if self.open_single { "单击打开" } else { "双击打开" }
                );
                let after_label: String = format!(
                    "启动后（{}）…",
                    if self.min_launch {
                        "自动最小化面板"
                    } else {
                        "面板保持不动"
                    }
                );
                let size_label: String = format!("图标大小（{}px）…", self.icon_size as i32);
                let pos_label: String = START_POS
                    .iter()
                    .find(|(k, _)| *k == self.start_pos)
                    .map(|(_, l)| (*l).to_string())
                    .unwrap_or_else(|| "底部".into());
                let pos_label: String = format!("启动位置（{pos_label}）…");
                let theme_label: String = format!("主题（{}）…", self.theme.short());
                let update_text: String = match &self.update {
                    UpdateState::Available(tag, _) => format!("有新版本 {tag}，去下载…"),
                    UpdateState::Latest => format!("检查更新（当前 v{}，已是最新）", update::VERSION),
                    UpdateState::Checking => "正在检查更新…".to_string(),
                    UpdateState::Failed => format!("检查更新（当前 v{}，检查失败）", update::VERSION),
                };
                let rows = vec![
                    self.menu_row(
                        &update_text,
                        false,
                        true,
                        move |this, _w, cx| {
                            let url = match &this.update {
                                UpdateState::Available(_, u) => Some(u.clone()),
                                _ => None,
                            };
                            match url {
                                Some(u) => {
                                    win::shell_open_raw(&u);
                                }
                                None => {
                                    this.update = UpdateState::Checking;
                                    (this.kick_update)();
                                    cx.notify();
                                }
                            }
                        },
                        cx,
                    ),
                    self.separator(),
                    self.menu_row(
                        &open_label,
                        false,
                        true,
                        |this, _w, cx| {
                            this.set_menu(Menu::OpenMode);
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        &after_label,
                        false,
                        true,
                        |this, _w, cx| {
                            this.set_menu(Menu::AfterLaunch);
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        &size_label,
                        false,
                        true,
                        |this, _w, cx| {
                            this.set_menu(Menu::IconSize);
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        &pos_label,
                        false,
                        true,
                        |this, _w, cx| {
                            this.set_menu(Menu::StartPos);
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        &theme_label,
                        false,
                        true,
                        |this, _w, cx| {
                            this.set_menu(Menu::Theme);
                            cx.notify();
                        },
                        cx,
                    ),
                    self.separator(),
                    self.menu_row(
                        "贴边自动收起",
                        edge_on,
                        true,
                        move |this, _w, cx| {
                            this.edge_hide = !this.edge_hide;
                            {
                                let mut e = this.edge.lock().unwrap();
                                e.enabled = this.edge_hide;
                                if !this.edge_hide && e.collapsed {
                                    if let Some(hwnd) = main_hwnd() {
                                        e.expand_now(hwnd);
                                    }
                                }
                            }
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        "开机启动",
                        boot,
                        true,
                        move |this, _w, cx| {
                            let on = !this.autostart;
                            let exe = guard::self_exe();
                            if win::set_autostart(&exe, on) {
                                this.autostart = on;
                                this.save_cfg();
                            }
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        "在任务栏通知区域显示",
                        tray_on,
                        true,
                        move |this, _w, cx| {
                            // 关掉之后就只剩进程，别把用户关死：留个气泡提醒（C# 同款行为）
                            this.tray_on = !this.tray_on;
                            tray::set_visible(this.tray_on);
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        "系统页排在第一页",
                        sys_first,
                        true,
                        move |this, _w, cx| {
                            this.sys_first = !this.sys_first;
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        "保持置顶",
                        topmost,
                        true,
                        move |this, _w, cx| {
                            this.topmost = !this.topmost;
                            if let Some(hwnd) = main_hwnd() {
                                win::set_topmost(hwnd, this.topmost);
                            }
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                    self.separator(),
                    self.menu_row(
                        "打开 Apps 文件夹",
                        false,
                        true,
                        move |this, _w, _cx| {
                            win::shell_open(&this.apps_dir);
                        },
                        cx,
                    ),
                    self.menu_row(
                        "重新扫描",
                        false,
                        true,
                        move |this, _w, cx| {
                            this.reload_items();
                            this.sys_loading = true;
                            cx.notify();
                        },
                        cx,
                    ),
                    self.separator(),
                    self.menu_row(
                        "退出",
                        false,
                        true,
                        |this, _w, cx| {
                            this.save_cfg();
                            guard::mark_normal_quit();
                            tray::remove();
                            cx.quit();
                        },
                        cx,
                    ),
                ];
                self.menu_shell(16., 268., rows)
            }
            Menu::Theme => {
                let cur = self.theme;
                let mut rows = Vec::new();
                for m in ThemeMode::all() {
                    rows.push(self.menu_row(
                        m.label(),
                        m == cur,
                        true,
                        move |this, _w, cx| {
                            this.set_theme(m, cx);
                        },
                        cx,
                    ));
                }
                self.menu_shell(16., 190., rows)
            }
            Menu::StartPos => {
                let cur = self.start_pos.clone();
                let mut rows = Vec::new();
                for (key, label) in START_POS {
                    let key = *key;
                    rows.push(self.menu_row(
                        label,
                        cur == key,
                        true,
                        move |this, _w, cx| {
                            this.start_pos = key.to_string();
                            this.cfg.set("startpos", key);
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ));
                }
                self.menu_shell(16., 190., rows)
            }
            Menu::IconSize => {
                let cur = self.icon_size;
                let mut rows = Vec::new();
                for (px_size, label) in ICON_SIZES {
                    let size = *px_size;
                    rows.push(self.menu_row(
                        label,
                        (cur - size).abs() < 1.0,
                        true,
                        move |this, _w, cx| {
                            this.icon_size = size;
                            this.cfg.set("iconsize", size as i32);
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ));
                }
                self.menu_shell(16., 190., rows)
            }
            Menu::OpenMode => {
                let cur = self.open_single;
                let rows = vec![
                    self.menu_row(
                        "单击打开",
                        cur,
                        true,
                        |this, _w, cx| {
                            this.open_single = true;
                            this.cfg.set("open", "single");
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        "双击打开",
                        !cur,
                        true,
                        |this, _w, cx| {
                            this.open_single = false;
                            this.cfg.set("open", "double");
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                ];
                self.menu_shell(16., 190., rows)
            }
            Menu::AfterLaunch => {
                let cur = self.min_launch;
                let rows = vec![
                    self.menu_row(
                        "自动最小化面板",
                        cur,
                        true,
                        |this, _w, cx| {
                            this.min_launch = true;
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                    self.menu_row(
                        "面板保持不动",
                        !cur,
                        true,
                        |this, _w, cx| {
                            this.min_launch = false;
                            this.save_cfg();
                            cx.notify();
                        },
                        cx,
                    ),
                ];
                self.menu_shell(16., 190., rows)
            }
            Menu::Ctx { idx, sys } => {
                let mut rows: Vec<AnyElement> = Vec::new();
                if sys {
                    let target = match self.sys_items.get(idx) {
                        Some(it) => it.target.clone(),
                        None => return div().into_any_element(),
                    };
                    let t2 = target.clone();
                    rows.push(self.menu_row(
                        "打开",
                        false,
                        true,
                        move |_this, _w, _cx| { win::shell_open_raw(&target); },
                        cx,
                    ));
                    let t3 = t2.clone();
                    rows.push(self.menu_row(
                        "打开所在位置",
                        false,
                        true,
                        move |_this, _w, _cx| win::reveal(std::path::Path::new(&t3)),
                        cx,
                    ));
                    let t4 = t2;
                    rows.push(self.menu_row(
                        "复制路径",
                        false,
                        true,
                        move |_this, _w, _cx| {
                            let _ = win::set_clipboard(&t4);
                        },
                        cx,
                    ));
                    rows.push(self.menu_caption("系统应用，只读"));
                } else {
                    let Some(item) = self.items.get(idx) else {
                        return div().into_any_element();
                    };
                    let path = item.path.clone();
                    let name = item.name.clone();
                    let group = item.group.clone();

                    let p = path.clone();
                    rows.push(self.menu_row(
                        "打开",
                        false,
                        true,
                        move |_this, _w, _cx| { win::shell_open(&p); },
                        cx,
                    ));
                    let p = path.clone();
                    rows.push(self.menu_row(
                        "打开所在位置",
                        false,
                        true,
                        move |_this, _w, _cx| win::reveal(&p),
                        cx,
                    ));
                    let p = path.clone();
                    rows.push(self.menu_row(
                        "复制路径",
                        false,
                        true,
                        move |_this, _w, _cx| {
                            let _ = win::set_clipboard(&p.display().to_string());
                        },
                        cx,
                    ));
                    rows.push(self.separator());
                    rows.push(self.menu_caption("归类到"));
                    for g in self.groups.clone() {
                        let g2 = g.clone();
                        let name2 = name.clone();
                        rows.push(self.menu_row(
                            &g,
                            g == group,
                            true,
                            move |this, _w, cx| {
                                this.cfg.set_bar(
                                    &format!("group|{name2}|"),
                                    &g2,
                                );
                                this.apply_groups_now();
                                this.save_cfg();
                                cx.notify();
                            },
                            cx,
                        ));
                    }
                }
                let (x, y) = self.ctx_at;
                self.menu_at(x, y, 200., rows)
            }
        }
    }

    // ---------------- 图标格 / 列表行 ----------------

    fn section_header(&self, name: &str, count: usize) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .mt(px(14.))
            .mb(px(8.))
            .child(
                div()
                    .w(px(10.))
                    .h(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(9.))
                    .text_color(c(C_FAINT))
                    .child("▾"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(C_MUTED))
                    .child(name.to_string()),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(C_FAINT))
                    .child(format!("{count}")),
            )
            .into_any_element()
    }

    fn icon_el(&self, idx: usize, size_px: f32) -> AnyElement {
        let item = &self.items[idx];
        match self.icons.get(idx).cloned().flatten() {
            Some(img_data) => img(ImageSource::Render(img_data))
                .w(px(size_px))
                .h(px(size_px))
                .into_any_element(),
            None => {
                let ch = item.name.chars().next().unwrap_or('?').to_string();
                div()
                    .w(px(size_px))
                    .h(px(size_px))
                    .rounded(px(size_px * 0.24))
                    .bg(c(0x1A21302E))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(size_px * 0.42))
                    .text_color(c(C_MUTED))
                    .child(ch)
                    .into_any_element()
            }
        }
    }

    fn sys_icon_el(&self, idx: usize, size_px: f32) -> AnyElement {
        let item = &self.sys_items[idx];
        match item.icon.clone() {
            Some(img_data) => img(ImageSource::Render(img_data))
                .w(px(size_px))
                .h(px(size_px))
                .into_any_element(),
            None => {
                let ch = item.name.chars().next().unwrap_or('?').to_string();
                let color = if item.uwp { 0x2F7BFF2C } else { 0x1A213018 };
                div()
                    .w(px(size_px))
                    .h(px(size_px))
                    .rounded(px(size_px * 0.24))
                    .bg(c(color))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(size_px * 0.42))
                    .text_color(c(C_MUTED))
                    .child(ch)
                    .into_any_element()
            }
        }
    }

    /// 打开一个应用：先看「打开方式」是不是要等第二下，再看「启动后」要不要收拾面板
    fn open_item(&mut self, path: &str, clicks: usize, cx: &mut Context<Self>) {
        if !self.open_single && clicks < 2 {
            return;
        }
        win::shell_open_raw(path);
        if self.min_launch {
            self.menu = Menu::None;
            self.hide_to_edge(cx);
        }
    }

    fn tile(&self, idx: usize, box_px: f32, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.items[idx];
        let path = item.path.clone();
        let icon_px = self.icon_size;
        let box_px = box_px.max(icon_px + 30.0);

        div()
            .id(SharedString::from(format!("tile-{idx}")))
            .w(px(box_px))
            .h(px(box_px))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(14.))
            .cursor_pointer()
            // 面板本身是纯透明玻璃，白色只加在「图标底下」：一块圆角白玻璃托着图标，
            // 名字直接浮在透明玻璃上 —— 这样才不是一格一格的卡片墙
            .hover(|s| s.bg(c(0xFFFFFF26)).rounded(px(14.)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    this.open_item(&path.to_string_lossy(), ev.click_count, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _ev, _w, cx| {
                    this.ctx_at = ctx_point();
                    this.set_menu(Menu::Ctx { idx, sys: false });
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(icon_px + 16.))
                    .h(px(icon_px + 16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(17.))
                    .bg(c(0xFFFFFF66))
                    .border_1()
                    .border_color(c(0xFFFFFF9E))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(2.), c(0x1A213014)).blur_radius(px(8.))
                    ])
                    .child(self.icon_el(idx, icon_px)),
            )
            .child(
                div()
                    .w(px(box_px - 10.))
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .text_color(c(C_MUTED))
                    .text_align(gpui::TextAlign::Center)
                    .truncate()
                    .child(item.name.clone()),
            )
            .into_any_element()
    }

    fn sys_tile(&self, idx: usize, box_px: f32, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.sys_items[idx];
        let target = item.target.clone();
        let name = item.name.clone();
        let icon_px = self.icon_size;
        let box_px = box_px.max(icon_px + 30.0);

        div()
            .id(SharedString::from(format!("sys-tile-{idx}")))
            .w(px(box_px))
            .h(px(box_px))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(14.))
            .cursor_pointer()
            .hover(|s| s.bg(c(0xFFFFFF26)).rounded(px(14.)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    this.open_item(&target, ev.click_count, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _ev, _w, cx| {
                    this.ctx_at = ctx_point();
                    this.set_menu(Menu::Ctx { idx, sys: true });
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(icon_px + 16.))
                    .h(px(icon_px + 16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(17.))
                    .bg(c(0xFFFFFF66))
                    .border_1()
                    .border_color(c(0xFFFFFF9E))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(2.), c(0x1A213014)).blur_radius(px(8.))
                    ])
                    .child(self.sys_icon_el(idx, icon_px)),
            )
            .child(
                div()
                    .w(px(box_px - 10.))
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .text_color(c(C_MUTED))
                    .text_align(gpui::TextAlign::Center)
                    .truncate()
                    .child(name),
            )
            .into_any_element()
    }

    fn list_row(&self, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.items[idx];
        let path = item.path.clone();

        div()
            .id(SharedString::from(format!("row-{idx}")))
            .h(px(36.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c(0x1A21301E)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    this.open_item(&path.to_string_lossy(), ev.click_count, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _ev, _w, cx| {
                    this.ctx_at = ctx_point();
                    this.set_menu(Menu::Ctx { idx, sys: false });
                    cx.notify();
                }),
            )
            .child(self.icon_el(idx, 22.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(c(C_MUTED))
                    .truncate()
                    .child(item.name.clone()),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(C_FAINT))
                    .child(item.group.clone()),
            )
            .into_any_element()
    }

    fn sys_list_row(&self, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.sys_items[idx];
        let target = item.target.clone();
        let name = item.name.clone();
        let kind = if item.uwp { "商店应用" } else { "桌面应用" };

        div()
            .id(SharedString::from(format!("sys-row-{idx}")))
            .h(px(36.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c(0x1A21301E)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    this.open_item(&target, ev.click_count, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _ev, _w, cx| {
                    this.ctx_at = ctx_point();
                    this.set_menu(Menu::Ctx { idx, sys: true });
                    cx.notify();
                }),
            )
            .child(self.sys_icon_el(idx, 22.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(c(C_MUTED))
                    .truncate()
                    .child(name),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(C_FAINT))
                    .child(kind),
            )
            .into_any_element()
    }

    // ---------------- 我的页 ----------------

    fn my_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.visible();
        let mut body = div().flex().flex_col().px(px(16.)).pb(px(20.));

        if self.items.is_empty() {
            return body
                .child(
                    div()
                        .mt(px(40.))
                        .text_size(px(13.))
                        .text_color(c(C_MUTED))
                        .child(format!("Apps 目录是空的：{}", self.apps_dir.display())),
                )
                .into_any_element();
        }

        if visible.is_empty() {
            return body
                .child(
                    div()
                        .mt(px(40.))
                        .text_size(px(13.))
                        .text_color(c(C_MUTED))
                        .child(format!("没有匹配「{}」的应用", self.query)),
                )
                .into_any_element();
        }

        match self.view {
            View::Category => {
                for (name, idxs) in self.grouped(&visible) {
                    body = body.child(self.section_header(&name, idxs.len()));
                    let mut grid = div().flex().flex_wrap().gap(px(6.));
                    for idx in idxs {
                        grid = grid.child(self.tile(idx, 84., cx));
                    }
                    body = body.child(grid);
                }
            }
            View::Letter => {
                for (name, idxs) in self.by_letter(&visible, false) {
                    body = body.child(self.section_header(&name, idxs.len()));
                    let mut grid = div().flex().flex_wrap().gap(px(4.));
                    for idx in idxs {
                        grid = grid.child(self.tile(idx, 76., cx));
                    }
                    body = body.child(grid);
                }
            }
            View::Grid => {
                let mut grid = div().flex().flex_wrap().gap(px(4.)).pt(px(10.));
                for idx in visible {
                    grid = grid.child(self.tile(idx, 76., cx));
                }
                body = body.child(grid);
            }
            View::List => {
                let mut list = div().flex().flex_col().gap(px(1.)).pt(px(10.));
                for idx in visible {
                    list = list.child(self.list_row(idx, cx));
                }
                body = body.child(list);
            }
        }

        body.into_any_element()
    }

    // ---------------- 系统页 ----------------

    fn system_tools(&self) -> AnyElement {
        let mut grid = div().flex().flex_wrap().gap(px(6.));
        for (name, target) in SYSTEM_ITEMS {
            let target = target.to_string();
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("ztool-{name}")))
                    .w(px(120.))
                    .h(px(40.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(12.))
                    .bg(c(0x1A213008))
                    .border_1()
                    .border_color(c(0x1A21301E))
                    .text_size(px(12.))
                    .text_color(c(C_MUTED))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(0x1A213020)).text_color(c(C_TEXT)))
                    .on_mouse_down(MouseButton::Left, move |_ev, _w, _cx| {
                        win::shell_open_raw(&target);
                    })
                    .child(name.to_string()),
            );
        }
        grid.into_any_element()
    }

    fn system_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.visible_sys();
        let mut body = div().flex().flex_col().px(px(16.)).pt(px(6.)).pb(px(20.));

        if self.query.trim().is_empty() {
            body = body.child(self.section_header("系统工具", SYSTEM_ITEMS.len()));
            body = body.child(self.system_tools());
        }

        if self.sys_loading && self.sys_items.is_empty() {
            return body
                .child(
                    div()
                        .mt(px(24.))
                        .text_size(px(12.))
                        .text_color(c(C_FAINT))
                        .child("正在读取开始菜单…"),
                )
                .into_any_element();
        }

        match self.sys_view {
            View::Letter => {
                for (name, idxs) in self.by_letter(&visible, true) {
                    body = body.child(self.section_header(&name, idxs.len()));
                    let mut grid = div().flex().flex_wrap().gap(px(4.));
                    for idx in idxs {
                        grid = grid.child(self.sys_tile(idx, 76., cx));
                    }
                    body = body.child(grid);
                }
            }
            View::List => {
                body = body.child(self.section_header("开始菜单应用", visible.len()));
                let mut list = div().flex().flex_col().gap(px(1.));
                for idx in visible {
                    list = list.child(self.sys_list_row(idx, cx));
                }
                body = body.child(list);
            }
            _ => {
                body = body.child(self.section_header("开始菜单应用", visible.len()));
                let mut grid = div().flex().flex_wrap().gap(px(4.));
                for idx in visible {
                    grid = grid.child(self.sys_tile(idx, 76., cx));
                }
                body = body.child(grid);
            }
        }

        body.into_any_element()
    }
}

impl Render for Launcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (collapsed, side) = self
            .edge
            .lock()
            .map(|e| (e.collapsed, e.side))
            .unwrap_or((false, 0));

        // 收起后窗口大半滑出了屏幕，只有贴边的那 3px 还看得见，
        // 所以把「细线」画在对应的那条边上。
        if collapsed {
            let horizontal_bar = side == 2 || side == -2;
            let mut strip = div().absolute().bg(linear_gradient(
                if horizontal_bar { 90.0 } else { 0.0 },
                linear_color_stop(c(0x4E8CFFAA), 0.0),
                linear_color_stop(c(0x4E8CFFCC), 1.0),
            ));
            strip = match side {
                2 => strip.top_0().left_0().right_0().h(px(3.)),
                -2 => strip.bottom_0().left_0().right_0().h(px(3.)),
                -1 => strip.top_0().right_0().bottom_0().w(px(3.)),
                1 => strip.top_0().left_0().bottom_0().w(px(3.)),
                _ => strip.top_0().left_0().right_0().h(px(3.)),
            };

            return div()
                .id("strip")
                .size_full()
                .relative()
                .overflow_hidden()
                .child(strip)
                .child(
                    div()
                        .id("strip-hit")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.show_panel(cx);
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element();
        }

        let page = if self.on_sys() {
            self.system_page(cx)
        } else {
            self.my_page(cx)
        };

        let body = div()
            .id("body")
            .flex_1()
            .overflow_y_scroll()
            // 留一圈内边距：GPUI 的裁剪是按矩形裁的，圆角处的图标/文字会顶到
            // 面板圆角外面去（看起来就是「外面还有个方角」），这里把内容挡回来
            .px(px(6.))
            .pb(px(14.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    if this.menu != Menu::None {
                        this.menu = Menu::None;
                        cx.notify();
                    }
                }),
            )
            .child(page);

        div()
            .id("root")
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(PANEL_R))
            .text_color(c(C_TEXT))
            .font_family("Microsoft YaHei UI")
            .child(self.backdrop())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(self.titlebar(cx))
                    .child(self.toolbar(cx))
                    .child(body),
            )
            .child(self.menu_overlay(cx))
            .with_animation(
                "panel-in",
                Animation::new(Duration::from_millis(280)).with_easing(ease_in_out),
                |el, t| el.opacity(t),
            )
            .into_any_element()
    }
}

// ---------------- 启动位置 ----------------

/// 8 档启动位置（跟 C# 的 ApplyStartPos 一致）
///
/// 尺寸规则：有 `window=` 记录就用记录（用户改过的大小），首次启动用 690×580。
fn start_bounds(startpos: &str, cfg_bounds: Option<(i32, i32, i32, i32)>) -> (i32, i32, i32, i32) {
    let (l, t, r, b) = win::work_area();
    let (w, h) = match cfg_bounds {
        Some((_, _, w, h)) if w > 300 && h > 300 => (w.min(r - l), h.min(b - t)),
        // 首次启动：690×580 的默认面板
        _ => ((PANEL_W as i32).min(r - l), (PANEL_H as i32).min(b - t)),
    };
    let (mut x, mut y) = (l + (r - l - w) / 2, t + (b - t - h) / 2);
    match startpos {
        "top" => y = t,
        "bottom" => y = b - h,
        "topleft" => {
            x = l;
            y = t;
        }
        "topright" => {
            x = r - w;
            y = t;
        }
        "bottomleft" => {
            x = l;
            y = b - h;
        }
        "bottomright" => {
            x = r - w;
            y = b - h;
        }
        "center" => {}
        _ => {
            // "last" / 未知值 = 记住上次位置：位置和大小都用 cfg 里的记录
            if let Some((bx, by, _, _)) = cfg_bounds {
                x = bx;
                y = by;
            }
        }
    }
    x = x.clamp(l, (r - w).max(l));
    y = y.clamp(t, (b - h).max(t));
    (x, y, w, h)
}

fn main() {
    // GUI 子系统没有控制台，panic 信息要自己落盘（追加，别把第一条冲掉），不然出问题完全没线索
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let path = std::env::temp_dir().join("launcher_panic.log");
        let backtrace = std::backtrace::Backtrace::force_capture();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "==== {}\n{info}\n{backtrace}\n", std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0));
        }
        default_hook(info);
    }));

    let args: Vec<String> = std::env::args().collect();

    // 守护模式：等主进程退出，再把它拉起来
    if let Some(pos) = args.iter().position(|a| a == "--watch") {
        if let Some(pid) = args.get(pos + 1).and_then(|s| s.parse::<u32>().ok()) {
            guard::watch_loop(pid);
        }
        return;
    }

    let silent = args.iter().any(|a| a == "--silent");
    let check_update_only = args.iter().any(|a| a == "--checkupdate");

    let _single = guard::SingleInstance::acquire();
    if _single.is_none() {
        // 已经有面板在跑，把它叫出来
        if let Some(hwnd) = win::find_own_window("菜单") {
            win::show_normal(hwnd);
            win::set_topmost(hwnd, true);
        }
        return;
    }

    let exe = guard::self_exe();
    let base_dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    if check_update_only {
        match update::check("ls888a/Launcher") {
            Some((tag, _)) => println!("latest={tag} current={}", update::VERSION),
            None => println!("check failed"),
        }
        return;
    }

    let apps_dir = base_dir.join(APP_DIR_NAME);
    let cfg = config::Config::load(&base_dir);
    let startpos = cfg.start_pos();
    let rect = start_bounds(&startpos, cfg.bounds());
    let edge_hide = cfg.edge_hide();
    let tray_on = cfg.tray_icon();

    // 先把主题定下来：后面的抓屏霜化、窗口边框都要按亮/暗走
    let boot_theme = match std::env::var("LAUNCHER_THEME").ok().as_deref() {
        Some(v) => ThemeMode::from_key(v),
        None => ThemeMode::from_key(&cfg.get("theme").unwrap_or_else(|| "liquid".into())),
    };
    THEME_DARK.store(boot_theme.dark(), Ordering::Relaxed);
    if std::env::var("LAUNCHER_DEBUG").is_ok() {
        let _ = std::fs::write(
            std::env::temp_dir().join("launcher_theme.log"),
            format!(
                "cfg_theme={:?} boot_dark={} env={:?} dir={}\n",
                cfg.get("theme"),
                theme_dark(),
                std::env::var("LAUNCHER_THEME").ok(),
                base_dir.display()
            ),
        );
    }

    guard::start_watchdog();

    // 后台查更新，结果经 channel 回 UI 线程
    let (update_tx, update_rx) = mpsc::channel::<UpdateState>();
    let run_check = {
        let tx = update_tx.clone();
        move || {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let state = match update::check("ls888a/Launcher") {
                    Some((tag, url))
                        if update::is_rust_tag(&tag) && update::is_newer(&tag, update::VERSION) =>
                    {
                        UpdateState::Available(tag, url)
                    }
                    Some(_) => UpdateState::Latest,
                    None => UpdateState::Failed,
                };
                let _ = tx.send(state);
            });
        }
    };
    run_check();
    let kick_update: Arc<dyn Fn() + Send + Sync> = {
        let run_check = Arc::new(run_check);
        Arc::new(move || run_check())
    };

    let edge = Arc::new(Mutex::new(edge::EdgeController::new(edge_hide)));
    let edge_state = Arc::new(AtomicBool::new(edge_hide));
    let boot_state = Arc::new(AtomicBool::new(win::autostart_enabled()));
    let top_state = Arc::new(AtomicBool::new(cfg.get("topmost").map(|v| v != "0").unwrap_or(true)));
    let tray_state_flag = Arc::new(AtomicBool::new(tray_on));

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds {
            origin: point(px(rect.0 as f32), px(rect.1 as f32)),
            size: size(px(rect.2 as f32), px(rect.3 as f32)),
        };

        // 窗口还没显示，先把面板背后的桌面抓下来做霜化底图
        let scale = win::primary_scale();
        let frost = backdrop::capture(
            (rect.0 as f32 * scale) as i32,
            (rect.1 as f32 * scale) as i32,
            (rect.2 as f32 * scale) as i32,
            (rect.3 as f32 * scale) as i32,
        )
        .map(|shot| backdrop::to_render_image(backdrop::frost(&shot)));

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("菜单".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            is_resizable: true,
            is_minimizable: true,
            focus: true,
            show: true,
            kind: gpui::WindowKind::Normal,
            // 贴边收起要把窗口压成 3px 细线，所以不能设最小尺寸（设了会被系统钳住）
            window_min_size: None,
            ..Default::default()
        };

        let launcher = cx.new(|cx| {
            Launcher::new(
                apps_dir.clone(),
                config::Config::load(&base_dir),
                frost,
                edge.clone(),
                UpdateState::Checking,
                kick_update.clone(),
                cx,
            )
        });
        let weak = launcher.downgrade();

        cx.open_window(options, move |window, _cx| {
            // 有些后端会按 DPI/工作区改尺寸，这里强制定死
            window.resize(size(px(rect.2 as f32), px(rect.3 as f32)));
            launcher
        })
        .detach();

        // 托盘
        let (tray_tx, tray_rx) = mpsc::channel::<tray::TrayEvent>();
        if tray_on {
            tray::spawn(tray::TrayState {
                tx: tray_tx.clone(),
                edge: edge_state.clone(),
                boot: boot_state.clone(),
                topmost: top_state.clone(),
                tray: tray_state_flag.clone(),
            });
        }

        // 后台扫开始菜单（含 UWP AUMID）
        let (sys_tx, sys_rx) = mpsc::channel::<Vec<SysItem>>();
        std::thread::spawn(move || {
            let items: Vec<SysItem> = startmenu::scan()
                .into_iter()
                .map(|e| {
                    let icon = if e.is_uwp {
                        let aumid = e
                            .target
                            .strip_prefix("shell:AppsFolder\\")
                            .unwrap_or(&e.target)
                            .to_string();
                        icons::load_uwp_icon(&aumid)
                            .or_else(|| icons::load_icon(std::path::Path::new(&e.target)))
                    } else {
                        icons::load_icon(std::path::Path::new(&e.target))
                    };
                    SysItem {
                        name: e.name,
                        target: e.target,
                        uwp: e.is_uwp,
                        icon,
                    }
                })
                .collect();
            let _ = sys_tx.send(items);
        });

        // 找句柄：圆角 + 置顶 + 记下 HWND（贴边收起要用）
        let edge_boot = edge.clone();
        let startpos_boot = startpos.clone();
        let weak_boot = weak.clone();
        let top_boot = top_state.clone();
        cx.spawn(async move |cx| {
            for _ in 0..80 {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if let Some(hwnd) = win::find_own_window("菜单") {
                    MAIN_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
                    win::apply_window_chrome(hwnd, theme_dark());
                    win::install_move_clamp(hwnd);
                    // 尊重上次保存的「保持置顶」，不要每次都无条件压到最上层
                    win::set_topmost(hwnd, top_boot.load(Ordering::Relaxed));

                    if silent {
                        // --silent：开机自启时贴着边收好，不弹脸
                        if let Some(rect) = win::window_rect(hwnd) {
                            let mut e = edge_boot.lock().unwrap();
                            e.set_target(edge::Rect {
                                x: rect.0,
                                y: rect.1,
                                w: rect.2,
                                h: rect.3,
                            });
                            e.side = match startpos_boot.as_str() {
                                "top" | "topleft" | "topright" => -2,
                                _ => 2,
                            };
                            e.collapse_now(hwnd);
                        }
                        let _ = weak_boot.update(cx, |_this, cx| cx.notify());
                    }
                    break;
                }
            }
        })
        .detach();

        // 主循环：贴边收起 + 托盘事件 + 后台扫描结果 + 更新结果
        let tick_edge = edge.clone();
        cx.spawn(async move |cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;

            if std::env::var("LAUNCHER_DEBUG").is_ok() {
                let _ = std::fs::write(
                    std::env::temp_dir().join("launcher_pump.log"),
                    format!("hwnd={} alive", MAIN_HWND.load(Ordering::Relaxed)),
                );
            }

            let mut need_render = false;

            if let Some(hwnd) = main_hwnd() {
                if tick_edge.lock().unwrap().tick(hwnd).is_some() {
                    need_render = true;
                }
            }

            // 窗口被拖动/拉伸后记住大小和位置（内部有去重，50ms 一次很便宜）
            let _ = weak.update(cx, |this, cx| this.on_window_bounds_changed(cx));

            while let Ok(event) = tray_rx.try_recv() {
                let _ = weak.update(cx, |this, cx| {
                    match event {
                        tray::TrayEvent::Show => this.show_panel(cx),
                        tray::TrayEvent::Quit => {
                            guard::mark_normal_quit();
                            this.save_cfg();
                            tray::remove();
                            cx.quit();
                        }
                        tray::TrayEvent::ToggleEdge => {
                            this.edge_hide = !this.edge_hide;
                            edge_state.store(this.edge_hide, Ordering::Relaxed);
                            this.edge.lock().unwrap().enabled = this.edge_hide;
                            this.save_cfg();
                        }
                        tray::TrayEvent::ToggleAutoStart => {
                            let on = !this.autostart;
                            let exe = guard::self_exe();
                            if win::set_autostart(&exe, on) {
                                this.autostart = on;
                                boot_state.store(on, Ordering::Relaxed);
                                this.save_cfg();
                            }
                        }
                        tray::TrayEvent::ToggleTopmost => {
                            this.topmost = !this.topmost;
                            top_state.store(this.topmost, Ordering::Relaxed);
                            if let Some(hwnd) = main_hwnd() {
                                win::set_topmost(hwnd, this.topmost);
                            }
                        }
                        tray::TrayEvent::ToggleTray => {
                            let on = !this.tray_on;
                            this.tray_on = on;
                            tray::set_visible(on);
                            this.save_cfg();
                        }
                    }
                    cx.notify();
                });
                need_render = true;
            }

            while let Ok(items) = sys_rx.try_recv() {
                let _ = weak.update(cx, |this, cx| {
                    this.sys_items = items;
                    this.sys_loading = false;
                    cx.notify();
                });
                need_render = true;
            }

            while let Ok(state) = update_rx.try_recv() {
                let _ = weak.update(cx, |this, cx| {
                    this.update = state;
                    cx.notify();
                });
                need_render = true;
            }

            if need_render {
                let _ = weak.update(cx, |_this, cx| cx.notify());
            }
        })
        .detach();

        cx.activate(true);
    });
}

