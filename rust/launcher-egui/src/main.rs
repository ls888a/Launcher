#![windows_subsystem = "windows"]
//! Launcher · egui/eframe 版
//!
//! 液态玻璃外壳，布局对齐 C# 原项目：
//! 标题栏（应用图标 / 我的·系统 页签 / 版本提示 / 最小化·最大化·关闭）
//! 工具栏（搜索框 / 视图下拉 / 刷新 / 打开目录 / ⋯ 菜单）
//! 内容区（网格·类别·字母·列表 四档视图）
//! 另外还有托盘、贴边收起、启动后收起、开机自启、记忆窗口、深浅主题、图标尺寸。

mod apps;
mod config;
mod guard;
mod icons;
mod tray;
mod update;
mod uwp;
mod win;

use std::path::PathBuf;

use config::Config;
use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Rect, RichText,
    Sense, Stroke, StrokeKind, TextEdit, TextureHandle, TextureOptions, ViewportBuilder,
    ViewportCommand,
};

const PANEL_MIN_W: i32 = 520;
const RADIUS: u8 = 12;
const TITLE_H: f32 = 38.0;
const HEAD_H: f32 = 46.0;
/// 工具栏那一行的控件高度（比标题栏按钮矮一点，整条更紧凑）
const HEAD_BTN: f32 = 30.0;
const PAD: f32 = 18.0;
const BTN: f32 = 34.0;
const GAP: f32 = 6.0;
const VERSION: &str = "v0.7.25";
/// 拖动缩放的最小尺寸
const RESIZE_MIN_W: i32 = PANEL_MIN_W;
const RESIZE_MIN_H: i32 = 320;
/// 边缘判定宽度（像素）
const EDGE_B: f32 = 7.0;

/// 主动退出（菜单「退出」/ 托盘退出 / 更新交接）。置位后进程以 guard::EXIT_QUIT 退出，
/// 守护进程看到这个退出码就不再把人拉起来。
static QUIT_INTENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn mark_quit() {
    QUIT_INTENT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// 正在拖动缩放的边：bit0 左、bit1 右、bit2 上、bit3 下
struct Rz {
    edge: u8,
    cx0: i32,
    cy0: i32,
    x0: i32,
    y0: i32,
    w0: i32,
    h0: i32,
}

/// 指针落在窗口哪条边/角上
fn edge_of(pos: egui::Pos2, w: f32, h: f32) -> u8 {
    let mut e = 0u8;
    if pos.x < EDGE_B {
        e |= 1;
    } else if pos.x > w - EDGE_B {
        e |= 2;
    }
    if pos.y < EDGE_B {
        e |= 4;
    } else if pos.y > h - EDGE_B {
        e |= 8;
    }
    e
}

/// 内嵌的应用图标（exe 资源同样是这张）
const APP_ICO: &[u8] = include_bytes!("../app.ico");

/// 把内嵌图标落到临时文件，供托盘 / 窗口图标 / 标题栏读取
fn app_icon_path() -> PathBuf {
    let p = std::env::temp_dir().join("launcher_panel_icon.ico");
    let need = match std::fs::metadata(&p) {
        Ok(m) => m.len() != APP_ICO.len() as u64,
        Err(_) => true,
    };
    if need {
        let _ = std::fs::write(&p, APP_ICO);
    }
    p
}
/// 收起到屏幕边缘后露出的厚度（像素）
const STRIP: i32 = 10;
/// 胶囊条高度与图标槽位（胶囊条做矮、四角小圆角）
const DOCK_H: i32 = 54;
const DOCK_SLOT: i32 = 46;
/// 胶囊条外侧留出来的透明「弹出区」：鼠标停住的那个图标抬起来时画在这里，
/// 高出胶囊条本体，不受胶囊条高度限制（名字也在这条里）
const DOCK_POP: i32 = 44;
/// 面板叠在胶囊条上时，两块之间留的缝：不留缝的话面板自己的底边和两个圆角
/// 会正好穿过胶囊条两侧，看起来就像「外面套了个方框把胶囊也框进去了」
const DOCK_GAP: i32 = 6;
const APPS_DIR: &str = r"F:\工具\Launcher\Apps";

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Grid,
    Category,
    Alpha,
    List,
}

impl View {
    fn from_str(s: &str) -> Self {
        match s {
            "category" => View::Category,
            "alpha" => View::Alpha,
            "list" => View::List,
            _ => View::Grid,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            View::Grid => "grid",
            View::Category => "category",
            View::Alpha => "alpha",
            View::List => "list",
        }
    }
    fn label(self) -> &'static str {
        match self {
            View::Grid => "网格",
            View::Category => "类别",
            View::Alpha => "字母",
            View::List => "列表",
        }
    }
}

struct Entry {
    name: String,
    path: PathBuf,
    group: String,
    tex: Option<TextureHandle>,
    tried: bool,
}

#[derive(Clone, Copy)]
struct CtxState {
    idx: usize,
    pos: egui::Pos2,
}

#[derive(Clone, Copy)]
struct Pal {
    text: Color32,
    sub: Color32,
    accent: Color32,
    accent_soft: Color32,
    hover: Color32,
    field: Color32,
    line: Color32,
}

const POS_LIST: [(&str, &str); 8] = [
    ("bottom", "屏幕底部"),
    ("top", "屏幕顶部"),
    ("center", "屏幕居中"),
    ("topleft", "左上角"),
    ("bottomleft", "左下角"),
    ("topright", "右上角"),
    ("bottomright", "右下角"),
    ("remember", "记住上次位置"),
];

fn pos_name(k: &str) -> &'static str {
    POS_LIST
        .iter()
        .find(|(a, _)| *a == k)
        .map(|(_, n)| *n)
        .unwrap_or("记住上次位置")
}

fn sub_items(si: usize, cfg: &Config) -> Vec<(String, bool)> {
    match si {
        0 => vec![
            ("双击打开".into(), cfg.click == "double"),
            ("单击打开".into(), cfg.click == "single"),
        ],
        1 => vec![
            ("自动最小化面板".into(), cfg.start_hide),
            ("面板保持不动".into(), !cfg.start_hide),
        ],
        2 => vec![
            ("小".into(), cfg.icon == 32),
            ("中".into(), cfg.icon == 48),
            ("大".into(), cfg.icon == 64),
        ],
        3 => POS_LIST
            .iter()
            .map(|(k, n)| (n.to_string(), cfg.startpos == *k))
            .collect(),
        4 => vec![
            ("浅色".into(), cfg.theme == "light"),
            ("深色".into(), cfg.theme == "dark"),
            ("跟随系统".into(), cfg.theme == "system"),
        ],
        6 => vec![
            ("完整面板".into(), cfg.style == "panel"),
            ("胶囊条".into(), cfg.style == "dock"),
        ],
        7 => vec![
            ("自动（按窗口排）".into(), cfg.gcols <= 0),
            ("5 × 5".into(), cfg.gcols == 5 && cfg.grows == 5),
            ("6 × 5".into(), cfg.gcols == 6 && cfg.grows == 5),
            ("7 × 5".into(), cfg.gcols == 7 && cfg.grows == 5),
            (
                "自定义…".into(),
                cfg.gcols > 0 && !(cfg.grows == 5 && (5..=7).contains(&cfg.gcols)),
            ),
        ],
        _ => vec![
            ("不透明".into(), cfg.glass >= 0.94),
            ("10%".into(), (cfg.glass - 0.90).abs() < 0.01),
            ("20%".into(), (cfg.glass - 0.80).abs() < 0.01),
            ("30%".into(), (cfg.glass - 0.70).abs() < 0.01),
        ],
    }
}

/// 「菜单显示」当前值（给设置菜单右侧显示用）
fn grid_label(cfg: &Config) -> String {
    if cfg.gcols <= 0 {
        "自动".into()
    } else if cfg.grows > 0 {
        format!("{}×{}", cfg.gcols, cfg.grows)
    } else {
        format!("{} 列", cfg.gcols)
    }
}

/// 「菜单显示 → 自定义…」输入框摆在哪：贴在「菜单显示」那一行左边（和子菜单同一侧）
fn grid_box_rect(anchor: Rect, panel: Rect) -> Rect {
    let gw = 196.0;
    let gh = 92.0;
    let gx = (anchor.left() - gw - 6.0)
        .max(6.0)
        .min((panel.width() - gw - 6.0).max(6.0));
    let gy = anchor
        .top()
        .min((panel.height() - gh - 6.0).max(TITLE_H + 2.0))
        .max(TITLE_H + 2.0);
    Rect::from_min_size(egui::pos2(gx, gy), egui::vec2(gw, gh))
}

/// 解析「7×5」「7x5」「7*5」「7,5」「7」（只填列数，行数默认 5）
fn parse_grid(s: &str) -> Option<(i32, i32)> {
    let t: String = s
        .chars()
        .map(|ch| match ch {
            '×' | '*' | ',' | 'x' | 'X' | '＊' | ' ' | '/' => ' ',
            _ => ch,
        })
        .collect();
    let mut it = t.split_whitespace().filter_map(|p| p.parse::<i32>().ok());
    let c = it.next()?;
    let r = it.next().unwrap_or(5);
    Some((c.clamp(1, 16), r.clamp(1, 12)))
}

fn pal(dark: bool) -> Pal {
    if dark {
        Pal {
            text: Color32::from_rgb(232, 235, 240),
            sub: Color32::from_rgba_unmultiplied(190, 198, 210, 190),
            accent: Color32::from_rgb(96, 160, 255),
            accent_soft: Color32::from_rgba_unmultiplied(96, 160, 255, 46),
            hover: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            field: Color32::from_rgba_unmultiplied(0, 0, 0, 34),
            line: Color32::from_rgba_unmultiplied(255, 255, 255, 34),
        }
    } else {
        Pal {
            text: Color32::from_rgb(38, 42, 50),
            sub: Color32::from_rgba_unmultiplied(90, 98, 112, 190),
            accent: Color32::from_rgb(43, 106, 246),
            accent_soft: Color32::from_rgba_unmultiplied(43, 106, 246, 28),
            hover: Color32::from_rgba_unmultiplied(255, 255, 255, 110),
            field: Color32::from_rgba_unmultiplied(255, 255, 255, 150),
            line: Color32::from_rgba_unmultiplied(255, 255, 255, 170),
        }
    }
}

struct Layout {
    tiles: Vec<(Rect, usize)>,
    labels: Vec<(Rect, usize)>,
    headers: Vec<(Rect, String)>,
    content_h: f32,
}

fn content_top() -> f32 {
    TITLE_H + HEAD_H
}
fn content_bottom(h: f32) -> f32 {
    h - 10.0
}

struct Launcher {
    cfg: Config,
    mine: Vec<Entry>,
    sys: Vec<Entry>,
    sys_loaded: bool,
    /// 「系统」页在后台线程里扫描，扫完了从这里取结果（不卡住界面）
    sys_rx: Option<std::sync::mpsc::Receiver<Vec<Entry>>>,
    sys_scanning: bool,
    /// 网格页悬停弹簧：鼠标压到哪个图标就只抬哪一个，跟胶囊条一致
    grid_s: Vec<f32>,
    grid_v: Vec<f32>,
    page: usize,
    query: String,
    scroll: f32,
    hover: Option<usize>,
    menu_open: bool,
    view_menu: bool,
    /// 当前展开的子菜单（0 打开方式 / 1 启动后 / 2 图标大小 / 3 启动位置 / 4 主题 / 5 通透度）
    submenu: Option<usize>,
    /// 子菜单的竖向锚点
    sub_y: f32,
    /// 胶囊条样式下，点了田字临时展开的完整面板
    dock_panel: bool,
    /// 展开面板前胶囊条自己的位置，收回胶囊条时要回到这里
    dock_pos: Option<(i32, i32, i32, i32)>,
    /// 右下角一闪而过的提示（固定/取消固定）
    toast: Option<(String, std::time::Instant)>,
    /// 应用图标的右键菜单
    ctx: Option<CtxState>,
    /// 多选：正在多选模式（左键点图标就是勾选，不启动）
    multi: bool,
    /// 多选：已勾选的应用名（跨两页共享，按名字记）
    sel: Vec<String>,
    /// 胶囊条里正在拖动排序的槽位（图标下标）
    pin_drag: Option<usize>,
    /// 抓取时鼠标相对格子左边的偏移
    pin_drag_grab: f32,
    /// 当前应该落到的槽位
    pin_drag_to: usize,
    /// 鼠标当前 x（用来把被拖的图标画在光标下）
    pin_drag_x: f32,
    /// 是否真的拖动过（超过 3px 才算，避免点一下就被判成拖动）
    pin_drag_moved: bool,
    /// 胶囊条里当前悬停的槽位（0=田字按钮，1..=图标）
    dock_hot: Option<usize>,
    /// 每个槽位的放大进度（弹簧动画，各自独立，只抬鼠标所在那一个）
    dock_s: Vec<f32>,
    /// 每个槽位的速度
    dock_v: Vec<f32>,
    /// 最近一次展开的时间，用来给「移开就收起」加一点缓冲，避免贴边时反复弹
    expanded_at: Option<std::time::Instant>,
    /// 最近一次点「田」字开/关面板的时间：连点时窗口一涨一缩很容易留下边框残影，
    /// 这么点时间内重复的点击直接忽略
    dock_switch_at: Option<std::time::Instant>,
    /// 待切换的「面板开/关」：窗口尺寸绝不能在一帧画到一半的时候改，
    /// 否则这一帧会按旧缓冲尺寸贴图，屏幕上就是四周多一圈方框、内容还错位的花屏。
    /// 所以点击只登记意图，下一帧开头先改尺寸、这一帧不画，再往后画新尺寸
    want_panel: Option<bool>,
    /// 切换尺寸后再补几帧重绘，保证新尺寸那次是完整画出来的
    settle: u8,
    /// 胶囊条弹出的面板「最大化」前的那套面板宽高（点还原时恢复回去）
    dock_zoom: Option<(i32, i32)>,
    /// 调试用：假装正在拖边缩放，值是 (dx, dy)，走和真拖一模一样的代码路径
    rz_dbg: Option<(i32, i32)>,
    /// 胶囊条拖动：按住时相对窗口左上角的抓取偏移
    drag_off: Option<(i32, i32)>,
    /// 按下时的鼠标屏幕坐标，用来区分「点一下」和「真的拖」
    drag_from: Option<(i32, i32)>,
    /// 图标解码放在后台线程池里做，界面线程只负责把像素贴成纹理，
    /// 这样切到「系统」页（几百个开始菜单项）也不会一卡一顿
    icon_tx: std::sync::mpsc::Sender<IconJob>,
    icon_rx: std::sync::mpsc::Receiver<IconDone>,
    /// 打开子菜单的那一行主菜单矩形，用来判断鼠标是否已经离开
    sub_row: Option<Rect>,
    /// 「菜单显示 → 自定义…」正在输入列×行
    grid_edit: bool,
    grid_input: String,
    focus_grid: bool,
    search_open: bool,
    focus_search: bool,
    hwnd: Option<isize>,
    collapsed: i8,
    /// 收起前的位置，展开时还原
    expand_pos: Option<(i32, i32)>,
    tex_size: i32,
    rect_snapshot: (i32, i32, i32, i32),
    /// 上次设置过的窗口圆角区域尺寸，变了才重设
    /// (窗口 w, 窗口 h, kind, 悬停块 x, y, w, h)
    reg_cache: (i32, i32, i32, i32, i32, i32, i32),
    /// 悬停抬起来的那一格「真正画了东西」的矩形（窗口坐标）。
    /// 只在图标真的抬起来时才给 Some —— 窗口区域贴着它走，
    /// 胶囊上方就不会凭空多出一块透明矩形，
    /// 系统/驱动也就没机会在那块地方画出「一块白色」
    hover_reg: Option<(i32, i32, i32, i32)>,
    shown: bool,
    shown_at: Option<std::time::Instant>,
    warm_stage: u8,
    warm_t0: Option<std::time::Instant>,
    frame_no: u64,
    dirty_at: Option<std::time::Instant>,
    last_save: std::time::Instant,
    size: [f32; 2],
    zoom_back: Option<[f32; 2]>,
    /// egui 上下文，收起/展开把窗口搬走之后要主动要求重绘，把手才画得出来
    egui_ctx: Option<egui::Context>,
    /// 鼠标从窗口里滑出去的时刻，用来兜底「鼠标离开一会儿就收起」
    outside_since: Option<std::time::Instant>,
    /// 这一次打开「田」面板之后，鼠标有没有进过面板/胶囊。
    /// 从托盘菜单打开时鼠标还在托盘那边，没进过之前不能判「鼠标走了」，
    /// 否则面板刚弹出来就自己收回去了
    panel_seen_inside: bool,
    app_ico: Option<TextureHandle>,
    rz: Option<Rz>,
}

struct IconJob {
    key: String,
    path: std::path::PathBuf,
    size: i32,
}
/// (标识, 请求尺寸, 宽, 高, BGRA)
type IconDone = (String, i32, u32, u32, Vec<u8>);

/// 图标缓存目录（%LOCALAPPDATA%\LauncherEgui\icons）：解一次存盘，
/// 下次启动直接读，切「系统」页也不会再一个个往外蹦
fn icon_cache_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var("LOCALAPPDATA").ok()?;
    let d = std::path::PathBuf::from(base).join("LauncherEgui").join("icons");
    let _ = std::fs::create_dir_all(&d);
    Some(d)
}

fn icon_cache_file(path: &std::path::Path, size: i32) -> Option<std::path::PathBuf> {
    let dir = icon_cache_dir()?;
    // FNV-1a：路径 + 尺寸 → 文件名
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_string_lossy().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for b in size.to_le_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    Some(dir.join(format!("{:016x}.bin", h)))
}

fn cache_get(path: &std::path::Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    let f = icon_cache_file(path, size)?;
    let data = std::fs::read(f).ok()?;
    if data.len() < 8 {
        return None;
    }
    let w = u32::from_le_bytes(data[0..4].try_into().ok()?);
    let h = u32::from_le_bytes(data[4..8].try_into().ok()?);
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let need = (w as usize) * (h as usize) * 4;
    if data.len() != 8 + need {
        return None;
    }
    Some((w, h, data[8..].to_vec()))
}

fn cache_put(path: &std::path::Path, size: i32, w: u32, h: u32, bgra: &[u8]) {
    let Some(f) = icon_cache_file(path, size) else { return };
    let mut out = Vec::with_capacity(8 + bgra.len());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(bgra);
    let _ = std::fs::write(f, out);
}

/// 起几个后台线程专门解图标（Shell API + GDI 都在这些线程里跑）
fn start_icon_workers(
    n: usize,
) -> (
    std::sync::mpsc::Sender<IconJob>,
    std::sync::mpsc::Receiver<IconDone>,
) {
    use std::collections::VecDeque;
    use std::sync::{Arc, Condvar, Mutex};
    let (jtx, jrx) = std::sync::mpsc::channel::<IconJob>();
    let (dtx, drx) = std::sync::mpsc::channel::<IconDone>();
    let q: Arc<(Mutex<VecDeque<IconJob>>, Condvar)> =
        Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
    // 派发线程：主线程只管往通道里塞，这里转进共享队列并通知工人
    {
        let q = q.clone();
        std::thread::spawn(move || {
            while let Ok(job) = jrx.recv() {
                let (m, cv) = &*q;
                if let Ok(mut g) = m.lock() {
                    g.push_back(job);
                }
                cv.notify_one();
            }
        });
    }
    for _ in 0..n.max(1) {
        let q = q.clone();
        let dtx = dtx.clone();
        std::thread::spawn(move || {
            let (m, cv) = &*q;
            loop {
                let job = {
                    let mut g = match m.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    loop {
                        if let Some(j) = g.pop_front() {
                            break Some(j);
                        }
                        g = match cv.wait(g) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                };
                let Some(job) = job else { return };
                // 先看磁盘缓存；没有才真的去问 Shell
                if let Some((w, h, bgra)) = cache_get(&job.path, job.size) {
                    let _ = dtx.send((job.key, job.size, w, h, bgra));
                    continue;
                }
                match icons::load_icon_bgra(&job.path, job.size) {
                    Some((w, h, bgra)) => {
                        cache_put(&job.path, job.size, w, h, &bgra);
                        let _ = dtx.send((job.key, job.size, w, h, bgra));
                    }
                    None => {
                        if std::env::var("LC_DEBUG").is_ok() {
                            use std::io::Write;
                            if let Ok(mut f) = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(std::env::temp_dir().join("lc_debug.txt"))
                            {
                                let _ = writeln!(f, "FAIL {:?}", job.path);
                            }
                        }
                        let _ = dtx.send((job.key, job.size, 0, 0, Vec::new()));
                    }
                }
            }
        });
    }
    (jtx, drx)
}

fn entry_of(it: apps::Item) -> Entry {
    Entry {
        name: it.name,
        path: it.path,
        group: it.group,
        tex: None,
        tried: false,
    }
}

fn scan_mine() -> Vec<Entry> {
    let groups: Vec<String> = apps::DEFAULT_GROUPS.iter().map(|s| s.to_string()).collect();
    apps::scan(&PathBuf::from(APPS_DIR), &groups)
        .into_iter()
        .map(entry_of)
        .collect()
}

fn scan_sys() -> Vec<Entry> {
    let groups: Vec<String> = apps::DEFAULT_GROUPS.iter().map(|s| s.to_string()).collect();
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(p) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut out: Vec<Entry> = Vec::new();
    for r in roots {
        for it in apps::scan_deep(&r, &groups) {
            if !out.iter().any(|e| e.name == it.name) {
                out.push(entry_of(it));
            }
        }
    }
    // UWP / MSIX 打包应用：开始菜单里没有 .lnk，只能从 AppsFolder 拿 AUMID。
    // path 存成 `shell:AppsFolder\<aumid>`，图标和启动都靠它解析。
    for (name, aumid) in uwp::scan() {
        if out.iter().any(|e| e.name == name) {
            continue;
        }
        out.push(Entry {
            group: apps::guess(&name).to_string(),
            name,
            path: PathBuf::from(format!(r"shell:AppsFolder\{aumid}")),
            tex: None,
            tried: false,
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

impl Launcher {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let cfg = Config::load();
        let (icon_tx, icon_rx) = start_icon_workers(10);
        let mut size = [cfg.w as f32, cfg.h as f32];
        if size[0] < PANEL_MIN_W as f32 || size[1] < 320.0 {
            size = [690.0, 600.0];
        }
        Launcher {
            mine: scan_mine(),
            sys: Vec::new(),
            icon_tx,
            icon_rx,
            sys_loaded: false,
            sys_rx: None,
            sys_scanning: false,
            grid_s: Vec::new(),
            grid_v: Vec::new(),
            cfg,
            page: 0,
            query: String::new(),
            scroll: 0.0,
            hover: None,
            menu_open: false,
            view_menu: false,
            submenu: None,
            sub_y: 0.0,
            dock_panel: false,
            dock_pos: None,
            toast: None,
            ctx: None,
            multi: false,
            sel: Vec::new(),
            pin_drag: None,
            pin_drag_grab: 0.0,
            pin_drag_to: 0,
            pin_drag_x: 0.0,
            pin_drag_moved: false,
            dock_hot: None,
            dock_s: Vec::new(),
            dock_v: Vec::new(),
            expanded_at: None,
            dock_switch_at: None,
            want_panel: None,
            settle: 0,
            dock_zoom: None,
            rz_dbg: None,
            drag_off: None,
            drag_from: None,
        sub_row: None,
            grid_edit: false,
            grid_input: String::new(),
            focus_grid: false,
            search_open: false,
            focus_search: false,
            hwnd: None,
            collapsed: 0,
            expand_pos: None,
            tex_size: 0,
            rect_snapshot: (0, 0, 0, 0),
            reg_cache: (0, 0, 0, 0, 0, 0, 0),
            hover_reg: None,
            shown: false,
            shown_at: None,
            warm_stage: 0,
            warm_t0: None,
            frame_no: 0,
            dirty_at: None,
            last_save: std::time::Instant::now(),
            size,
            zoom_back: None,
            egui_ctx: None,
            outside_since: None,
            panel_seen_inside: false,
            app_ico: None,
            rz: None,
        }
    }

    fn view(&self) -> View {
        // 两页各用各的视图设置
        if self.page == 1 {
            View::from_str(&self.cfg.view_sys)
        } else {
            View::from_str(&self.cfg.view)
        }
    }

    fn set_view(&mut self, v: View) {
        if self.page == 1 {
            self.cfg.view_sys = v.as_str().to_string();
        } else {
            self.cfg.view = v.as_str().to_string();
        }
        self.scroll = 0.0;
    }

    fn icon_px(&self) -> f32 {
        self.cfg.icon as f32
    }

    fn list(&self) -> &Vec<Entry> {
        if self.page == 1 {
            &self.sys
        } else {
            &self.mine
        }
    }

    fn visible(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let l = self.list();
        let mut idx: Vec<usize> = (0..l.len())
            .filter(|&i| q.is_empty() || l[i].name.to_lowercase().contains(&q))
            .collect();
        if self.view() == View::Alpha {
            idx.sort_by(|&a, &b| l[a].name.to_lowercase().cmp(&l[b].name.to_lowercase()));
        }
        idx
    }

    /// 网格一格的宽度：默认按设置的图标大小排，设了「菜单显示」的列数就按列数缩到刚好装下
    fn cell_w(&self) -> f32 {
        let base = self.icon_px() + 40.0;
        if self.cfg.gcols > 0 {
            let g = self.cfg.gcols.clamp(1, 16) as f32;
            let avail = (self.size[0] - PAD * 2.0).max(60.0);
            base.min(((avail - (g - 1.0) * GAP) / g).max(56.0))
        } else {
            base
        }
    }

    /// 网格一行的高度：设了「菜单显示」的行数就按行数缩到刚好一屏装下
    fn row_h(&self, cw: f32) -> f32 {
        let base = cw + 20.0;
        if self.cfg.grows > 0 {
            let r = self.cfg.grows.clamp(1, 12) as f32;
            // 可用高度 = 内容区顶边（content_top + 6 的起始空隙）到内容区底边，
            // 这样 rows 行正好把这一屏填满，下面不会露出第 N+1 行的一小截图标
            let avail = (content_bottom(self.size[1]) - (content_top() + 6.0)).max(70.0);
            base.min((avail / r).max(58.0))
        } else {
            base
        }
    }

    /// 格子里那个图标画多大：跟着格子一起缩（但不会比设置里选的图标更大）
    fn tile_px(&self) -> f32 {
        let cw = self.cell_w();
        let rh = self.row_h(cw);
        self.icon_px().min(cw - 28.0).min(rh - 26.0).max(20.0)
    }

    fn cols(&self) -> usize {
        if self.cfg.gcols > 0 {
            return (self.cfg.gcols as usize).clamp(1, 16);
        }
        let cw = self.cell_w();
        (((self.size[0] - PAD * 2.0 + GAP) / (cw + GAP)).floor() as usize).max(1)
    }

    fn layout(&self) -> Layout {
        let mut out = Layout {
            tiles: Vec::new(),
            labels: Vec::new(),
            headers: Vec::new(),
            content_h: 0.0,
        };
        let tile = self.tile_px();
        let cw = self.cell_w();
        let cols = self.cols();
        let grid_w = cols as f32 * cw + (cols - 1) as f32 * GAP;
        let x0 = (self.size[0] - grid_w) / 2.0;
        let items = self.visible();
        let l = self.list();
        let row_h = self.row_h(cw);
        let mut y = content_top() + 6.0 - self.scroll;

        match self.view() {
            View::List => {
                for &i in &items {
                    let r = Rect::from_min_size(
                        egui::pos2(PAD, y),
                        egui::vec2((self.size[0] - PAD * 2.0).max(10.0), 44.0),
                    );
                    out.tiles.push((
                        Rect::from_min_size(r.min + egui::vec2(6.0, 7.0), egui::vec2(30.0, 30.0)),
                        i,
                    ));
                    out.labels.push((r, i));
                    y += 46.0;
                }
                y += 6.0;
            }
            View::Category | View::Alpha => {
                let mut groups: Vec<String> = Vec::new();
                if self.view() == View::Category {
                    for &i in &items {
                        if !groups.contains(&l[i].group) {
                            groups.push(l[i].group.clone());
                        }
                    }
                } else {
                    for &i in &items {
                        let ch = letter_of(&l[i].name).to_string();
                        if !groups.contains(&ch) {
                            groups.push(ch);
                        }
                    }
                }
                for g in groups {
                    let hdr = Rect::from_min_size(
                        egui::pos2(PAD, y + 8.0),
                        egui::vec2((self.size[0] - PAD * 2.0).max(10.0), 20.0),
                    );
                    out.headers.push((hdr, g.clone()));
                    y += 34.0;
                    let list: Vec<usize> = items
                        .iter()
                        .copied()
                        .filter(|&i| {
                            if self.view() == View::Category {
                                l[i].group == g
                            } else {
                                letter_of(&l[i].name).to_string() == g
                            }
                        })
                        .collect();
                    let rows = list.len().div_ceil(cols);
                    for (k, &i) in list.iter().enumerate() {
                        let col = k % cols;
                        let row = k / cols;
                        let rx = x0 + col as f32 * (cw + GAP);
                        let ry = y + row as f32 * row_h;
                        let r = Rect::from_min_size(
                            egui::pos2(rx + (cw - tile) / 2.0, ry),
                            egui::vec2(tile, tile),
                        );
                        out.tiles.push((r, i));
                        out.labels.push((
                            Rect::from_min_size(egui::pos2(rx, ry), egui::vec2(cw, tile)),
                            i,
                        ));
                    }
                    y += rows as f32 * row_h + 8.0;
                }
                y += 4.0;
            }
            _ => {
                for (k, &i) in items.iter().enumerate() {
                    let col = k % cols;
                    let row = k / cols;
                    let rx = x0 + col as f32 * (cw + GAP);
                    let ry = y + row as f32 * row_h;
                    let r = Rect::from_min_size(
                        egui::pos2(rx + (cw - tile) / 2.0, ry),
                        egui::vec2(tile, tile),
                    );
                    out.tiles.push((r, i));
                    out.labels.push((
                        Rect::from_min_size(egui::pos2(rx, ry), egui::vec2(cw, tile)),
                        i,
                    ));
                }
                if !items.is_empty() {
                    y += items.len().div_ceil(cols) as f32 * row_h;
                }
                y += 6.0;
            }
        }

        out.content_h = (y + self.scroll - (content_top() + 6.0)).max(0.0);
        out
    }

    fn max_scroll(&self, content_h: f32) -> f32 {
        (content_h - (content_bottom(self.size[1]) - content_top())).max(0.0)
    }

    fn load_icons(&mut self, ctx: &egui::Context, budget: usize) {
        if std::env::var("LAUNCHER_NOICONS").is_ok() {
            return;
        }
        if self.tex_size != self.cfg.icon {
            for e in self.mine.iter_mut().chain(self.sys.iter_mut()) {
                e.tex = None;
                e.tried = false;
            }
            self.tex_size = self.cfg.icon;
        }
        let size = self.tex_size;
        let mut applied = 0usize;
        // 1) 收后台线程解好的图标，贴成纹理（尺寸对不上的是上一轮留下的，丢掉）
        while applied < budget * 6 {
            match self.icon_rx.try_recv() {
                Ok((key, sz, w, h, bgra)) => {
                    if std::env::var("LC_DEBUG").is_ok() {
                        use std::io::Write;
                        if let Ok(mut f) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(std::env::temp_dir().join("lc_debug.txt"))
                        {
                            let _ = writeln!(f, "RECV {} sz={} w={} h={}", key, sz, w, h);
                        }
                    }
                    if sz != size || w == 0 || h == 0 {
                        continue;
                    }
                    let mut rgba = bgra;
                    for px in chunks(&mut rgba) {
                        px.swap(0, 2);
                    }
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        &rgba,
                    );
                    let tex = ctx.load_texture(format!("i:{}:{}", key, size), img, TextureOptions::LINEAR);
                    // 两页可能有同名条目（同一个应用既在「我的」又在「系统」），都要贴上
                    for e in self.mine.iter_mut().filter(|e| e.name == key) {
                        e.tex = Some(tex.clone());
                    }
                    for e in self.sys.iter_mut().filter(|e| e.name == key) {
                        e.tex = Some(tex.clone());
                    }
                    applied += 1;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        // 2) 把还没解过的塞给后台线程（不用等它们回来）。
        // 先派当前这一页的，切到「系统」页时不会再被「我的」那批图标挤在后面
        let tx = self.icon_tx.clone();
        let order: [usize; 2] = if self.page == 1 { [1, 0] } else { [0, 1] };
        let mut sent = 0usize;
        for pass in order {
            let list = if pass == 1 { &mut self.sys } else { &mut self.mine };
            for e in list.iter_mut() {
                if sent >= budget {
                    break;
                }
                if e.tried {
                    continue;
                }
                e.tried = true;
                sent += 1;
                let _ = tx.send(IconJob {
                    key: e.name.clone(),
                    path: e.path.clone(),
                    size,
                });
            }
            if sent >= budget {
                break;
            }
        }
        if sent > 0 || applied > 0 {
            ctx.request_repaint();
        }
        if std::env::var("LC_DEBUG").is_ok() {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("lc_debug.txt"))
            {
                let _ = writeln!(
                    f,
                    "page={} sent={} applied={} mine={} sys={} size={}",
                    self.page,
                    sent,
                    applied,
                    self.mine.len(),
                    self.sys.len(),
                    size
                );
            }
        }
    }

    /// 收起：dir 3=顶部 1=左 2=右 4=底部，只留一条能悬停的边
    fn collapse_to(&mut self, dir: i8) {
        let Some(h) = self.hwnd else { return };
        let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
        let (wl, wt, wr, wb) = win::work_area_of(hwnd);
        let Some((x, y, w, hh)) = win::get_rect(hwnd) else { return };
        if self.collapsed == 0 {
            self.expand_pos = Some((
                x.clamp(wl, (wr - w).max(wl)),
                y.clamp(wt, (wb - hh).max(wt)),
            ));
        }
        let (ex, ey) = self.expand_pos.unwrap_or((x, y));
        // 收起后不再把整条窗口推到屏幕外（那样整条屏幕边都会触发展开，
        // 还会压住任务栏）。改成把窗口缩成一个「只有把手大小」的小窗，
        // 贴着那条边、并保持展开时的中心点不变。
        let hbw = 128;
        let hbh = 128;
        let (cx, cy) = (ex + w / 2, ey + hh / 2);
        let place_small = |nx: i32, ny: i32, nw: i32, nh: i32| {
            win::set_rect_fresh(hwnd, nx, ny, nw, nh);
        };
        match dir {
            1 => {
                let ny = (cy - hbh / 2).clamp(wt, (wb - hbh).max(wt));
                place_small(wl, ny, STRIP, hbh);
            }
            2 => {
                let ny = (cy - hbh / 2).clamp(wt, (wb - hbh).max(wt));
                place_small(wr - STRIP, ny, STRIP, hbh);
            }
            4 => {
                let nx = (cx - hbw / 2).clamp(wl, (wr - hbw).max(wl));
                place_small(nx, wb - STRIP, hbw, STRIP);
            }
            _ => {
                let nx = (cx - hbw / 2).clamp(wl, (wr - hbw).max(wl));
                place_small(nx, wt - hbh + STRIP, hbw, hbh);
            }
        }
        self.size = if dir == 4 || dir == 3 {
            [hbw as f32, STRIP as f32]
        } else {
            [STRIP as f32, hbh as f32]
        };
        self.reg_cache = (0, 0, 0, 0, 0, 0, 0);
        // 收起后的那条把手始终压在最上层，普通窗口盖不住它
        win::set_topmost(hwnd, true);
        self.collapsed = if dir == 0 { 3 } else { dir };
        // 窗口被搬到屏幕外只剩一条边，必须马上重绘一次，
        // 否则新露出来的那条边是旧的画面（看起来就像「收不回去、没有把手」）
        if let Some(c) = &self.egui_ctx {
            c.request_repaint();
        }
    }

    fn expand(&mut self) {
        let dir = self.collapsed;
        let Some(h) = self.hwnd else { return };
        let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
        let (wl, wt, wr, wb) = win::work_area_of(hwnd);
        // 收起时窗口被缩成把手大小了，展开必须用目标尺寸算，不能拿当前窗口尺寸
        // 胶囊条的窗口恒定是「面板 + 胶囊」的叠放尺寸
        let (w, hh) = if self.is_dock() {
            self.stack_size()
        } else {
            (self.cfg.w, self.cfg.h)
        };
        let (ex, ey) = self.expand_pos.unwrap_or((wl + 16, wt));
        // 展开后紧贴原来那条边，鼠标不用离开就能接着操作
        let (x, y) = match dir {
            1 => (wl, ey.clamp(wt, (wb - hh).max(wt))),
            2 => ((wr - w).max(wl), ey.clamp(wt, (wb - hh).max(wt))),
            4 => (ex.clamp(wl, (wr - w).max(wl)), (wb - hh).max(wt)),
            _ => (ex.clamp(wl, (wr - w).max(wl)), wt),
        };
        win::set_rect_fresh(hwnd, x, y, w, hh);
        self.size = [
            w as f32,
            if self.is_dock() {
                self.cfg.h as f32
            } else {
                hh as f32
            },
        ];
        self.rect_snapshot = (x, y, w, hh);
        if self.is_dock() {
            let (dw, _) = self.dock_size();
            self.dock_pos = Some((x + (w - dw) / 2, y + hh - DOCK_H, dw, DOCK_H));
        }
        self.reg_cache = (0, 0, 0, 0, 0, 0, 0);
        self.expanded_at = Some(std::time::Instant::now());
        // 展开成面板/胶囊条后按置顶策略：胶囊条（含它弹出的面板）永远压在最上层，
        // 整块面板样式才听「窗口置顶」这个开关
        win::set_topmost(hwnd, self.want_topmost());
        self.collapsed = 0;
        if let Some(c) = &self.egui_ctx {
            c.request_repaint();
        }
    }

    fn toggle_collapse(&mut self) {
        if self.collapsed != 0 {
            self.expand();
            return;
        }
        let Some(h) = self.hwnd else { return };
        let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
        let (wl, wt, wr, wb) = win::work_area_of(hwnd);
        let Some((x, y, w, hh)) = win::get_rect(hwnd) else { return };
        let d_top = y - wt;
        let d_left = x - wl;
        let d_right = wr - (x + w);
        let d_bottom = wb - (y + hh);
        let m = d_top.min(d_left).min(d_right).min(d_bottom);
        let dir = if m == d_top {
            3
        } else if m == d_left {
            1
        } else if m == d_right {
            2
        } else {
            4
        };
        self.collapse_to(dir);
    }

    /// 手动改了「启动位置」之后：窗口已经挪过去了，这里负责
    /// 收起态时把手立刻换到对应的那条边（选了屏幕底部，底部横把手当场出来），
    /// 展开态时刷新快照，让新坐标马上存进配置
    fn after_move_now(&mut self) {
        let Some(h) = self.hwnd else { return };
        let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
        let (wl, wt, wr, wb) = win::work_area_of(hwnd);
        let Some((x, y, w, hh)) = win::get_rect(hwnd) else { return };
        if self.collapsed != 0 {
            let d_top = y - wt;
            let d_left = x - wl;
            let d_right = wr - (x + w);
            let d_bottom = wb - (y + hh);
            let m = d_top.min(d_left).min(d_right).min(d_bottom);
            let dir = if m == d_top {
                3
            } else if m == d_left {
                1
            } else if m == d_right {
                2
            } else {
                4
            };
            // 先当成展开态，让 collapse_to 用新位置重算展开坐标
            self.collapsed = 0;
            self.expand_pos = None;
            self.collapse_to(dir);
            self.rect_snapshot = win::get_rect(hwnd).unwrap_or((x, y, w, hh));
            self.expanded_at = None;
            if self.is_dock() {
                if let Some((px, py)) = self.expand_pos {
                    // 收起态窗口只剩一条把手，胶囊本体的位置按「展开后那份叠放尺寸」推
                    let (sw, sh) = self.stack_size();
                    let (dw, _) = self.dock_size();
                    self.dock_pos = Some((px + (sw - dw) / 2, py + sh - DOCK_H, dw, DOCK_H));
                }
            }
        } else {
            self.rect_snapshot = (x, y, w, hh);
            self.size = [
                w as f32,
                if self.is_dock() {
                    self.cfg.h as f32
                } else {
                    hh as f32
                },
            ];
            self.dirty_at = Some(std::time::Instant::now());
            if self.is_dock() {
                let (dw, _) = self.dock_size();
                self.dock_pos = Some((x + (w - dw) / 2, y + hh - DOCK_H, dw, DOCK_H));
            }
        }
    }

    /// 「菜单显示」选了列×行之后，窗口跟着换成刚好装得下这么多格子的尺寸：
    /// 列数决定宽度、行数决定高度，格子保持当前「图标大小」那么大。
    /// 换尺寸之后用户还能手动拖边改，格子会自己缩，不会溢出。
    fn fit_to_grid(&mut self) {
        if self.cfg.gcols <= 0 || self.cfg.grows <= 0 {
            return;
        }
        let (wl, wt, wr, wb) = match self.hwnd {
            Some(h) => win::work_area_of(windows::Win32::Foundation::HWND(h as *mut _)),
            None => win::work_area(),
        };
        let cw = self.icon_px() + 40.0;
        let rh = cw + 20.0;
        let g = self.cfg.gcols.clamp(1, 16) as f32;
        let r = self.cfg.grows.clamp(1, 12) as f32;
        let want_w = (PAD * 2.0 + g * cw + (g - 1.0) * GAP).round() as i32;
        let want_h = (content_top() + 6.0 + r * rh + 10.0).round() as i32;
        self.cfg.w = want_w.clamp(PANEL_MIN_W, (wr - wl).max(PANEL_MIN_W));
        self.cfg.h = want_h.clamp(
            RESIZE_MIN_H,
            ((wb - wt) - DOCK_GAP - DOCK_H).max(RESIZE_MIN_H),
        );
        self.scroll = 0.0;
        self.sync_style();
    }

    fn apply_sub(&mut self, si: usize, i: usize) {
        match si {
            0 => {
                self.cfg.click = if i == 0 { "double".into() } else { "single".into() };
            }
            1 => self.cfg.start_hide = i == 0,
            2 => {
                self.cfg.icon = [32, 48, 64][i.min(2)];
                self.tex_size = 0;
                self.scroll = 0.0;
                // 改图标大小时，如果已经锁了列×行，窗口也跟着重算
                self.fit_to_grid();
            }
            3 => {
                self.cfg.startpos = POS_LIST[i.min(7)].0.to_string();
                // 选了就立刻生效，不用等下次启动
                if self.is_dock() {
                    // 胶囊条：当场收回胶囊、挪到新的启动位置，再按那条边收起
                    // （选屏幕底部 → 底部横把手立刻出来）
                    self.dock_panel = false;
                    self.menu_open = false;
                    self.submenu = None;
                    self.sync_style();
                    if let Some(h) = self.hwnd {
                        let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                        // 胶囊条窗口是「面板 + 胶囊」的叠放尺寸，摆位置要用这个高度
                        let (w, hh) = self.stack_size();
                        win::place(hwnd, &self.cfg.startpos, w, hh, self.cfg.x, self.cfg.y, true);
                        if let Some((x, y, w2, h2)) = win::get_rect(hwnd) {
                            self.rect_snapshot = (x, y, w2, h2);
                            let (dw, _) = self.dock_size();
                            self.dock_pos =
                                Some((x + (w2 - dw) / 2, y + h2 - DOCK_H, dw, DOCK_H));
                        }
                        self.dirty_at = Some(std::time::Instant::now());
                        if self.cfg.edge_hide {
                            self.toggle_collapse();
                        }
                    }
                } else if let Some(h) = self.hwnd {
                    let (w, hh) = (self.size[0] as i32, self.size[1] as i32);
                    win::place(
                        windows::Win32::Foundation::HWND(h as *mut _),
                        &self.cfg.startpos,
                        w,
                        hh,
                        self.cfg.x,
                        self.cfg.y,
                        false,
                    );
                    self.after_move_now();
                }
            }
            4 => {
                self.cfg.theme = ["light", "dark", "system"][i.min(2)].to_string();
            }
            5 => {
                self.cfg.glass = [0.95, 0.90, 0.80, 0.70][i.min(3)];
            }
            6 => {
                self.cfg.style = if i == 0 { "panel".into() } else { "dock".into() };
                self.dock_panel = false;
                self.sync_style();
            }
            // 「菜单显示」：一屏几列 × 几行。格子会按这个数自动缩到刚好装下
            7 => {
                match i {
                    0 => {
                        self.cfg.gcols = 0;
                        self.cfg.grows = 0;
                    }
                    1 => {
                        self.cfg.gcols = 5;
                        self.cfg.grows = 5;
                    }
                    2 => {
                        self.cfg.gcols = 6;
                        self.cfg.grows = 5;
                    }
                    3 => {
                        self.cfg.gcols = 7;
                        self.cfg.grows = 5;
                    }
                    _ => {
                        // 自定义：弹个输入框，填「列×行」
                        self.grid_edit = true;
                        self.focus_grid = true;
                        self.grid_input = if self.cfg.gcols > 0 {
                            format!("{}×{}", self.cfg.gcols, self.cfg.grows.max(1))
                        } else {
                            "7×5".to_string()
                        };
                    }
                }
                self.scroll = 0.0;
                self.fit_to_grid();
            }
            _ => {}
        }
        self.cfg.save();
    }

    fn launch(&mut self, i: usize) {
        let path = self.list()[i].path.clone();
        self.launch_path(&path);
    }

    fn launch_path(&mut self, path: &std::path::Path) {
        win::launch(path);
        if self.cfg.start_hide && self.collapsed == 0 {
            self.toggle_collapse();
        }
    }

    fn is_dock(&self) -> bool {
        self.cfg.style == "dock"
    }

    /// 这个窗口要不要压在最上层：胶囊条（以及它弹出的面板）永远置顶，
    /// 只有整块面板样式才跟随设置里的「窗口置顶」
    fn want_topmost(&self) -> bool {
        self.is_dock() || self.cfg.topmost
    }

    /// 胶囊条尺寸：左侧田字按钮 + 固定图标（个数不限，宽度跟着长，
    /// 最多不超过工作区宽度的 90%）
    fn dock_size(&self) -> (i32, i32) {
        let n = self.pinned_idx().len() as i32;
        // 宽度必须和 dock_ui 里的排版算式一模一样：2*pad + slot*(1格田字 + m格图标) + gap*m
        // m 最少按 1 算——一个图标都没有时右边那格要画「右键往这加」的淡圈，
        // 以前这里返回 DOCK_H+16=70，比排版需要的宽度窄，那个淡圈就被窗口右边缘切掉一半，
        // 看着就是胶囊屁股上挂了个半圆
        let m = n.max(1);
        let w = 10 + DOCK_SLOT + 10 * m + DOCK_SLOT * m + 10;
        let (wl, _, wr, _) = match self.hwnd {
            Some(h) => win::work_area_of(windows::Win32::Foundation::HWND(h as *mut _)),
            None => win::work_area(),
        };
        let max_w = ((wr - wl) as f32 * 0.9) as i32;
        (w.min(max_w.max(DOCK_SLOT * 3)), DOCK_H + DOCK_POP)
    }

    /// 从胶囊条点开的面板是「叠在胶囊条上面」的：一个窗口里，
    /// 上半截是完整面板，最下面露出那条胶囊，宽度取两者较宽的那个
    fn dock_stack(&self) -> bool {
        self.is_dock() && self.dock_panel
    }

    /// 叠放时窗口总尺寸（面板高 + 胶囊本体高；胶囊本体只有 DOCK_H 那么高，
    /// 不能把单独显示时那条放名字的弹层 DOCK_POP 也算进来，否则胶囊会被顶上去一截）
    fn stack_size(&self) -> (i32, i32) {
        let (dw, _) = self.dock_size();
        (
            self.cfg.w.max(dw).max(PANEL_MIN_W),
            self.cfg.h + DOCK_GAP + DOCK_H,
        )
    }

    /// 当前固定图标的位置：(是否来自系统页, 该页里的下标)
    fn pinned_idx(&self) -> Vec<(bool, usize)> {
        let mut out = Vec::new();
        for name in &self.cfg.pins {
            if let Some(i) = self.mine.iter().position(|e| &e.name == name) {
                out.push((false, i));
            } else if let Some(i) = self.sys.iter().position(|e| &e.name == name) {
                // UWP 之类的应用只出现在系统页，也允许固定到胶囊条
                out.push((true, i));
            }
        }
        out
    }

    fn sel_has(&self, name: &str) -> bool {
        self.sel.iter().any(|n| n == name)
    }

    /// 勾上/取消一个图标（多选）
    fn toggle_sel(&mut self, name: &str) {
        if let Some(p) = self.sel.iter().position(|n| n == name) {
            self.sel.remove(p);
        } else {
            self.sel.push(name.to_string());
        }
    }

    /// 把已勾选的都加进胶囊（已经在里面的跳过），加完退出多选
    fn add_selected_to_capsule(&mut self) {
        let mut added = 0;
        for name in self.sel.clone() {
            if !self.cfg.pins.iter().any(|n| n == &name) {
                self.cfg.pins.push(name);
                added += 1;
            }
        }
        let total = self.sel.len();
        self.cfg.save();
        self.sync_style();
        self.toast = Some((
            if added == 0 {
                format!("这 {} 个都已经在胶囊里了", total)
            } else {
                format!("已添加 {} 个到胶囊", added)
            },
            std::time::Instant::now(),
        ));
        self.sel.clear();
        self.multi = false;
    }

    /// 右键切换固定（不限个数，胶囊条宽度会跟着图标数量长）
    fn toggle_pin(&mut self, name: &str) {        if let Some(p) = self.cfg.pins.iter().position(|n| n == name) {
            self.cfg.pins.remove(p);
        } else {
            self.cfg.pins.push(name.to_string());
        }
        self.cfg.save();
    }

    /// 胶囊条弹出的面板：最大化 = 面板铺满工作区（下面那条胶囊留在原地），
    /// 再点一次还原回原来的面板宽高。不去 maximize 整个窗口，
    /// 否则胶囊会被甩到屏幕别处、Windows 还会顺手把原生边框画出来。
    fn dock_toggle_max(&mut self) {
        let Some(h) = self.hwnd else { return };
        let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
        let (wl, wt, wr, wb) = win::work_area_of(hwnd);
        match self.dock_zoom.take() {
            Some((w0, h0)) => {
                self.cfg.w = w0;
                self.cfg.h = h0;
            }
            None => {
                self.dock_zoom = Some((self.cfg.w, self.cfg.h));
                self.cfg.w = (wr - wl).max(PANEL_MIN_W);
                self.cfg.h = ((wb - wt) - DOCK_GAP - DOCK_H).max(RESIZE_MIN_H);
            }
        }
        self.sync_style();
    }

    /// 样式切换后把窗口尺寸换成对应的那种
    ///
    /// 胶囊条（dock）样式的窗口尺寸是**恒定**的：永远是「面板 + 6px 缝 + 胶囊本体」
    /// 那个叠放尺寸，开关「田」字面板只改这一帧画什么，一个像素都不搬窗口。
    /// 以前是「关的时候缩成胶囊大小、开的时候胀成面板大小」，每次都要
    /// SetWindowPos + 隐藏/显示，Windows 顺手重算非客户区、DWM 还会留一帧旧画面，
    /// 用户看到的就是「点一下整个应用抖一下、外面冒出边框」。
    fn sync_style(&mut self) {
        let Some(h) = self.hwnd else { return };
        let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
        if self.is_dock() && self.collapsed == 0 {
            let (sw, sh) = self.stack_size();
            let (dw, _) = self.dock_size();
            let (wl, wt, wr, wb) = win::work_area_of(hwnd);
            // 定位基准是「胶囊本体」：它的中心线和底边原地不动，面板往上长
            let (ccx, cbb) = match self.dock_pos {
                Some((dx, dy, dw0, dh0)) => (dx + dw0 / 2, dy + dh0),
                None => (self.cfg.x + dw / 2, wb),
            };
            let x = (ccx - sw / 2).clamp(wl, (wr - sw).max(wl));
            let y = (cbb - sh).clamp(wt, (wb - sh).max(wt));
            // 预热阶段（还在摆第一帧）绝对不能 hide/show：一隐藏再显示，DWM 会把
            // 已经合成好的内容丢掉，重新摆一帧白底占位——那一下就是用户看到的白块
            if self.warm_stage < 2 {
                win::set_rect(hwnd, x, y, sw, sh);
            } else {
                win::set_rect_fresh(hwnd, x, y, sw, sh);
            }
            // self.size 只记面板那一块，面板的绘制代码照旧按 (0,0)-(size) 排布
            self.size = [sw as f32, self.cfg.h as f32];
            self.rect_snapshot = (x, y, sw, sh);
            self.dock_pos = Some((x + (sw - dw) / 2, y + sh - DOCK_H, dw, DOCK_H));
            self.reg_cache = (0, 0, 0, 0, 0, 0, 0);
            return;
        }
        let cur = win::get_rect(hwnd);
        let (cur_x, cur_y) = cur.map(|(x, y, _, _)| (x, y)).unwrap_or((self.cfg.x, self.cfg.y));
        let cur_w = cur.map(|(_, _, w, _)| w).unwrap_or(self.size[0] as i32);
        let to_dock = self.is_dock() && !self.dock_panel;
        let stacked = self.is_dock() && self.dock_panel;
        // 从面板收回胶囊条时，用面板打开前胶囊条的位置，别拿面板当前坐标去推，
        // 否则收回后胶囊条会跑到屏幕中间（面板是按自己的宽高夹过的位置）
        let base = if to_dock {
            self.dock_pos
                .map(|(x, y, _, _)| (x, y))
                .or_else(|| Some((cur_x, cur_y)))
                .unwrap()
        } else {
            (cur_x, cur_y)
        };
        // 中心点要用「胶囊条自己的宽度」算。从面板收回胶囊条时当前窗口是面板宽度，
        // 拿它当中心会把整条往右推一段，每开关一次「田」字面板就右移一次。
        let base_w = if to_dock {
            self.dock_pos.map(|(_, _, w, _)| w).unwrap_or(cur_w)
        } else {
            cur_w
        };
        let (w, hh) = if to_dock {
            self.dock_size()
        } else if stacked {
            self.stack_size()
        } else {
            (self.cfg.w, self.cfg.h)
        };
        // 叠放时窗口比面板高一条胶囊，self.size 只记面板那一块，
        // 面板的绘制代码就还能按 (0,0)-(size) 正常排布
        let panel_h = if stacked { self.cfg.h } else { hh };
        let (wl, wt, wr, wb) = win::work_area_of(hwnd);
        // 胶囊条变宽/变窄时保持中心不动，图标往左右两边长，
        // 不会因为加了一个图标就整条往右挪
        let cx = if to_dock { base.0 + base_w / 2 } else { base.0 + w / 2 };
        // 叠放时定位的基准是「胶囊条本体」：单独显示那个窗口底下还含着一条
        // DOCK_POP 弹层，直接拿窗口底边当基准会把胶囊顶上去 44px
        let anchored = self
            .dock_pos
            .or_else(|| win::get_rect(hwnd))
            .unwrap_or((wl, wb - DOCK_H, self.dock_size().0, DOCK_H));
        let (adx, ady, adw, adh) = anchored;
        let body_bottom = if glued_low(ady, adh, wt, wb) {
            ady + adh
        } else {
            ady + DOCK_H
        };
        let (x, y) = if to_dock {
            (
                (cx - w / 2).clamp(wl, (wr - w).max(wl)),
                base.1.clamp(wt, (wb - hh).max(wt)),
            )
        } else if stacked {
            // 叠放：胶囊本体底边原地不动，面板往上长，跟胶囊同一个中心
            let mid = adx + adw / 2;
            (
                (mid - w / 2).clamp(wl, (wr - w).max(wl)),
                (body_bottom - hh).clamp(wt, (wb - hh).max(wt)),
            )
        } else {
            (
                base.0.clamp(wl, (wr - w).max(wl)),
                base.1.clamp(wt, (wb - hh).max(wt)),
            )
        };
        win::set_rect_fresh(hwnd, x, y, w, hh);
        self.size = [w as f32, panel_h as f32];
        self.rect_snapshot = (x, y, w, hh);
        if to_dock {
            self.dock_pos = Some((x, y, w, hh));
            self.expand_pos = Some((x, y));
        }
        // 叠放时窗口是「面板+胶囊」，这套坐标不能写进面板的配置里
        if !stacked {
            self.cfg.x = x;
            self.cfg.y = y;
        }
        self.reg_cache = (0, 0, 0, 0, 0, 0, 0);
    }

    fn highlight(&self, i: usize) -> Vec<(String, bool)> {
        let l = self.list();
        let n = l[i].name.clone();
        vec![
            (n, true),
            (String::new(), false),
        ]
    }
}

/// 胶囊条窗口是在屏幕下半边（名字/抬起弹层在窗口上方）还是上半边
fn glued_low(y: i32, h: i32, wt: i32, wb: i32) -> bool {
    (y + h / 2) >= (wt + wb) / 2
}

fn chunks(v: &mut [u8]) -> impl Iterator<Item = &mut [u8]> {
    v.chunks_exact_mut(4)
}

fn letter_of(s: &str) -> char {
    for c in s.chars() {
        if c.is_ascii_alphabetic() {
            return c.to_ascii_uppercase();
        }
        if c.is_alphanumeric() {
            return '#';
        }
    }
    '#'
}

impl eframe::App for Launcher {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame_no = self.frame_no.saturating_add(1);
        let ctx = &ctx;
        self.egui_ctx = Some(ctx.clone());

        // 整窗每帧先刷一层 alpha≈0 的底：保证窗口表面上每个像素每帧都被写过一遍。
        // 少数情况下（窗口区域刚变、DWM 合成分支、显卡驱动）没被写过的像素会被当成
        // 白色显示出来 —— 胶囊上方那块「白色一块」就是这么冒出来的。alpha=1/255
        // 肉眼完全看不出来，但足以让那块区域有确定的像素值。
        ui.painter().rect_filled(
            Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(
                    self.size[0].max(1.0),
                    (self.size[1] + DOCK_GAP as f32 + DOCK_H as f32).max(1.0),
                ),
            ),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(0, 0, 0, 1),
        );

        // 调试用：LC_PAGE=1 启动就落在「系统」页
        if let Ok(v) = std::env::var("LC_PAGE") {
            if let Ok(k) = v.trim().parse::<usize>() {
                if k == 1 {
                    self.page = 1;
                }
            }
        }

        if self.hwnd.is_none() {
            if let Some(h) = win::hwnd_of(frame) {
                self.hwnd = Some(h.0 as isize);
                // 先摘掉标题栏/厚边框样式位，再摘任务栏按钮：
                // 否则后面每次重算非客户区，Windows 都会照着 WS_CAPTION 把原生标题栏画出来
                win::force_popup_style(h);
                win::set_tool_window(h);
                win::no_dwm_frame(h);
                win::no_blur_frost(h);
                win::set_topmost(h, self.want_topmost());
                let ico = app_icon_path();
                win::set_app_icon(h, &ico);
                tray::set_icon(ico);
                let (wl, wt, wr, wb) = win::work_area_of(h);
                // 胶囊条样式启动时按「面板 + 胶囊」的叠放尺寸摆（窗口尺寸恒定），
                // 面板只是不画出来而已
                let (w, hh) = if self.cfg.style == "dock" {
                    self.stack_size()
                } else {
                    (self.size[0] as i32, self.size[1] as i32)
                };
                self.size = [
                    w as f32,
                    if self.cfg.style == "dock" {
                        self.cfg.h as f32
                    } else {
                        hh as f32
                    },
                ];
                let _ = (wl, wt, wr, wb);
                win::place(h, &self.cfg.startpos, w, hh, self.cfg.x, self.cfg.y, self.cfg.style == "dock");
                let (x, y, cw, ch) = win::get_rect(h).unwrap_or((0, 0, w, hh));
                if cw != w || ch != hh {
                    // place 只移动不缩放，胶囊条样式要顺手把窗口改成叠放大小
                    win::set_rect(h, x, y, w, hh);
                }
                self.rect_snapshot = (x, y, w, hh);
                if self.cfg.style == "dock" {
                    let (dw, _) = self.dock_size();
                    self.dock_pos = Some((x + (w - dw) / 2, y + hh - DOCK_H, dw, DOCK_H));
                }
                if self.cfg.autostart {
                    win::set_autostart(true);
                }
                tray::set_visible(self.cfg.tray);
                tray::set_main(h.0 as usize);
                tray::start();
                // 启动就收起：贴着当前位置最近的那条边收起，只留一条把手（默认位置在顶部
                // 就贴顶收起，把手显示在屏幕最上面）
                if self.cfg.edge_hide {
                    let (wl, wt, wr, wb) = win::work_area_of(h);
                    let (px, py, pw, ph) = win::get_rect(h).unwrap_or((x, y, w, hh));
                    let d_top = py - wt;
                    let d_left = px - wl;
                    let d_right = wr - (px + pw);
                    let d_bottom = wb - (py + ph);
                    let m = d_top.min(d_left).min(d_right).min(d_bottom);
                    let dir = if m == d_top {
                        3
                    } else if m == d_left {
                        1
                    } else if m == d_right {
                        2
                    } else {
                        4
                    };
                    self.collapse_to(dir);
                }
            }
        }

        // 调试用：LC_MENU=1 直接打开右侧设置菜单（不用挪真光标），
        // LC_SUB=<序号> 顺带展开某个子菜单并保持不自动收起
        if let Ok(v) = std::env::var("LC_MENU") {
            if v.trim() == "1" {
                self.menu_open = true;
                if let Ok(n) = std::env::var("LC_SUB")
                    .unwrap_or_default()
                    .trim()
                    .parse::<usize>()
                {
                    self.submenu = Some(n);
                    self.sub_y = (TITLE_H + HEAD_H + 30.0).min(self.size[1] - 160.0);
                }
                // 调试用：LC_GRIDEDIT=1 直接把「自定义」输入框弹出来截图看样式
                if std::env::var("LC_GRIDEDIT").is_ok() {
                    self.grid_edit = true;
                    if self.grid_input.is_empty() {
                        self.grid_input = "8×4".to_string();
                    }
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        // 调试用：LC_FIT="7,5" 直接按「菜单显示 7×5」应用一次（含窗口跟着改大小），
        // 走的和菜单里点 7×5 完全相同的路径
        if let Ok(v) = std::env::var("LC_FIT") {
            static DONE: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !DONE.load(std::sync::atomic::Ordering::Relaxed) {
                let p: Vec<i32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if p.len() >= 2 {
                    DONE.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.cfg.gcols = p[0];
                    self.cfg.grows = p[1];
                    self.fit_to_grid();
                    self.cfg.save();
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }

        // 「田」字/✕/鼠标移开登记下来的开关键：在这里先改窗口尺寸，然后这一帧直接不画。
        // 在一帧画到一半时改窗口尺寸，这一帧会按旧缓冲贴图，屏幕上就是四周一圈方框、
        // 胶囊和面板都套进去的花屏（连点时最容易碰到）
        if let Some(v) = self.want_panel.take() {
            self.dock_panel = v;
            // 只换「这一帧画什么」，不动窗口大小、不隐藏再显示 ——
            // 胶囊条窗口常驻「面板 + 胶囊」的叠放尺寸，所以点「田」字既不会抖、
            // 也不会闪、更不会让 Windows 重算非客户区把原生边框显出来
            self.expanded_at = Some(std::time::Instant::now());
            if v {
                // 新开的这一次面板：鼠标还没被确认进过面板
                self.panel_seen_inside = false;
            }
            ctx.request_repaint();
        }
        if self.settle > 0 {
            self.settle -= 1;
            ctx.request_repaint();
        }

        // 调试用：LC_CLICK=500,1500,2500 在这些毫秒点各「点一次田字」，
        // 用来复现「慢慢点」的场景（不用挪真光标）
        if let Ok(v) = std::env::var("LC_CLICK") {
            use std::sync::OnceLock;
            static T0: OnceLock<std::time::Instant> = OnceLock::new();
            static FIRED: OnceLock<std::sync::Mutex<Vec<u128>>> = OnceLock::new();
            let t0 = *T0.get_or_init(std::time::Instant::now);
            let fired = FIRED.get_or_init(|| std::sync::Mutex::new(Vec::new()));
            let now = t0.elapsed().as_millis();
            let mut due = false;
            if let Ok(mut f) = fired.lock() {
                for part in v.split(',') {
                    if let Ok(ms) = part.trim().parse::<u128>() {
                        if now >= ms && !f.contains(&ms) {
                            f.push(ms);
                            due = true;
                        }
                    }
                }
            }
            if due && self.is_dock() && self.collapsed == 0 {
                self.want_panel = Some(!self.dock_panel);
                self.expanded_at = Some(std::time::Instant::now());
                ctx.request_repaint();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(10));
        }

        // 调试用：LC_MAX=<毫秒> 到点按一次「□」最大化（胶囊条面板走 dock_toggle_max）
        if let Ok(v) = std::env::var("LC_MAX") {
            use std::sync::OnceLock;
            static T0: OnceLock<std::time::Instant> = OnceLock::new();
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            let t0 = *T0.get_or_init(std::time::Instant::now);
            if let Ok(ms) = v.trim().parse::<u128>() {
                if !DONE.load(std::sync::atomic::Ordering::Relaxed)
                    && t0.elapsed().as_millis() >= ms
                    && self.is_dock()
                    && self.dock_panel
                {
                    DONE.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.dock_toggle_max();
                    ctx.request_repaint();
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(10));
        }

        // 调试用：LC_RSZ="毫秒,边,dx,dy" 到点按「拖那条边 dx/dy」走一遍缩放逻辑
        // （边 1=左 2=右 4=上 8=下，5/6/9/10 是角），不用挪真光标
        if let Ok(v) = std::env::var("LC_RSZ") {
            use std::sync::OnceLock;
            static T0: OnceLock<std::time::Instant> = OnceLock::new();
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            let t0 = *T0.get_or_init(std::time::Instant::now);
            let parts: Vec<&str> = v.split(',').collect();
            if parts.len() == 4 {
                if let (Ok(ms), Ok(edge), Ok(dx), Ok(dy)) = (
                    parts[0].trim().parse::<u128>(),
                    parts[1].trim().parse::<u8>(),
                    parts[2].trim().parse::<i32>(),
                    parts[3].trim().parse::<i32>(),
                ) {
                    if !DONE.load(std::sync::atomic::Ordering::Relaxed)
                        && t0.elapsed().as_millis() >= ms
                        && self.collapsed == 0
                        && (!self.is_dock() || self.dock_panel)
                    {
                        DONE.store(true, std::sync::atomic::Ordering::Relaxed);
                        if let Some(h) = self.hwnd {
                            let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                            if let Some((x0, y0, _, _)) = win::get_rect(hwnd) {
                                let (cx, cy) = win::cursor_pos();
                                self.rz = Some(Rz {
                                    edge,
                                    cx0: cx,
                                    cy0: cy,
                                    x0,
                                    y0,
                                    w0: self.size[0] as i32,
                                    h0: self.size[1] as i32,
                                });
                                self.rz_dbg = Some((dx, dy));
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(10));
        } 
        // 调试用：LC_TOGGLE=n 让前 n 帧每帧都翻一次开/关（比手动连点快得多），
        // 用来压「连着开关会不会花屏/留框」
        if let Ok(v) = std::env::var("LC_TOGGLE") {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n: u32 = v.trim().parse().unwrap_or(0);
            let k = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if k < n {
                self.want_panel = Some(!self.dock_panel);
                ctx.request_repaint();
            }
        }

        // 调试用：LC_PANEL=1 启动就直接点开「田」字那个完整面板，
        // 用来验「面板叠在胶囊条上面」的样子（不用挪真光标去点）
        if std::env::var("LC_PANEL").is_ok() && self.is_dock() && !self.dock_panel && self.collapsed == 0
        {
            self.want_panel = Some(true);
            self.expanded_at = Some(std::time::Instant::now());
            ctx.request_repaint();
        }

        // 更新包已经下好：写替换脚本、拉起它，然后自己退出交给脚本覆盖
        if matches!(update::phase(), update::Phase::Ready(_)) && update::apply_if_ready() {
            self.cfg.save();
            tray::remove();
            mark_quit();
            std::process::exit(guard::EXIT_QUIT);
        }

        // 只在窗口样式可能被重置的时候校正：每帧调 DwmSetWindowAttribute /
        // SetWindowLongPtr 会触发 WM_STYLECHANGED / 重绘请求，导致静态时也一直刷帧
        if let Some(h) = self.hwnd {
            let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
            win::ensure_tool_window(hwnd);
            if let Some((_, _, w, hh)) = win::get_rect(hwnd) {
                // 窗口形状 = 这一帧真正画了东西的地方。胶囊条态只有那条胶囊（外加悬停
                // 抬起来的那一小片）算本窗口，上面那一大片透明区直接从窗口里挖掉：
                // 这样鼠标落在透明区时系统压根不会把点击给本窗口，而是交给下面的
                // 资源管理器/桌面 —— WM_NCHITTEST 的 HTTRANSPARENT 只在同线程有效，不行。
                let rr = 4;
                // 启动预热：窗口还在隐藏状态，先把区域设成**整窗**，让整块表面先被清一遍
                // （clear_color 是 alpha=0，等于把整块表面刷成「画过的透明」）。
                // 这一步是为了后面：开面板/最大化时区域要从胶囊变大一整块 —— 只要那块
                // 面积之前画过，变大时露出来的就是透明像素；没画过，露出来的就是这块
                // 表面分配时残留的旧桌面/白底（你看到的「底下还有一个底框闪一下」）。
                // 【白块根因·最终结论】窗口显示出来的那一瞬间，表面里还没有画过任何东西，
                // DWM 会先摆一帧「建窗时的白底 + 原生标题栏」，而 eframe 的第一帧真正画
                // 完要 200~300ms（编译着色器、传字体图集），这一帧白底就明显看得见。
                // 所以：显示窗口时把区域压成 1×1（屏幕上只有 1 个像素，等于看不见），
                // 让它在这期间把首帧画完、提交上去，并且盯够 450ms，再把区域放大成真形状。
                // 放大时表面上已经是画好的内容，白底根本不会出现。
                // 【白块根因·最终结论（外部逐帧取证得出）】
                // 窗口区域（SetWindowRgn）决定了 DWM 只合成那一小块；**区域一旦变大，
                // 新暴露的那块在 DWM 里根本没有已合成的画面，它会先摆一帧白底占位**
                // （就是用户看到的白块/白窗/底框闪一下），等 eframe 下一帧画上去才消失。
                // 而 eframe 的第一帧要 200~300ms（编译着色器 + 传字体图集），所以启动时
                // 那一下白得特别明显。
                // 解决办法：启动时先把窗口搬到**屏幕外**、区域给**整个窗口**，让它在这
                // 期间把整块表面都画成透明并让 DWM 完整合成一遍；然后搬回真实位置，再
                // 把区域缩成真实形状（缩小不会暴露新面积）。之后不管怎么放大区域
                //（点田开面板），露出的都是已经合成过的透明像素，白底从机制上不可能出现。
                // 【白块/白窗根因·最终结论（外部逐帧取证 + 时间线追踪得出）】
                // 1) 窗口区域（SetWindowRgn）决定 DWM 只合成那一小块；区域一变大，
                //    新暴露的那块在 DWM 里没有已合成的画面，它会先摆一帧白底占位
                //    （用户看到的「白块 / 底框闪一下 / 白窗」），下一帧画上去才消失。
                // 2) 窗口 hide 再 show、或者被搬到新位置，DWM 会丢掉已合成内容，
                //    同样重摆一帧白底。
                // 3) eframe 的第一帧要 200~300ms（编译着色器 + 传字体图集），启动时
                //    那一下白窗特别明显。
                // 所以：窗口建好后先 DWM 隐身（cloak，照常绘制但屏幕上看不见），区域
                // 给整窗，让它在隐身状态下把整块表面画成透明、让 DWM 完整合成一遍；
                // 然后把区域缩成真实形状（缩小不暴露新面积），最后才取消隐身 —— 屏幕
                // 上出现的第一眼就是已经画好、区域也正确的那一帧。之后无论怎么放大
                // 区域（点田开面板），露出的都是合成过的透明像素，白底不可能再出现。
                if self.warm_stage < 2 {
                    win::set_window_region(hwnd, w, hh, &[], 0);
                    win::no_dwm_frame(hwnd);
                    win::no_blur_frost(hwnd);
                    self.reg_cache = (w, hh, -9, -1, -1, -1, -1);
                    if !self.shown {
                        win::set_alpha(hwnd, 1);
                        win::open_show_gate();
                        win::show_no_activate(hwnd);
                        self.shown = true;
                        self.warm_t0 = Some(std::time::Instant::now());
                        win::trace("STAGE0 cloaked, painting transparent");
                    }
                    if self.warm_t0.map(|t| t.elapsed().as_millis() >= 600).unwrap_or(false) {
                        self.warm_stage = 2;
                        let kind2 = if self.collapsed != 0 {
                            2
                        } else if self.is_dock() && !self.dock_panel {
                            1
                        } else {
                            0
                        };
                        let mut reg2: Vec<(i32, i32, i32, i32)> = Vec::new();
                        if kind2 == 1 {
                            let (dw, _) = self.dock_size();
                            let cx = ((w - dw) / 2).max(0);
                            let cy = (hh - DOCK_H).max(0);
                            let band = 70;
                            let x1 = (cx - 2).max(0);
                            let y1 = (cy - band).max(0);
                            let x2 = (cx + dw.min(w) + 2).min(w);
                            let y2 = (cy + DOCK_H + 2).min(hh);
                            reg2.push((x1, y1, (x2 - x1).max(0), (y2 - y1).max(0)));
                        }
                        win::set_window_region(hwnd, w, hh, &reg2, rr);
                        self.reg_cache = (w, hh, kind2, -1, -1, -1, -1);
                        win::prefill_dark(hwnd);
                        win::set_alpha(hwnd, 255);
                        win::trace("STAGE2 region set + uncloak");
                    }
                    ctx.request_repaint();
                } else {
                let kind = if self.collapsed != 0 {
                    2
                } else if self.is_dock() && !self.dock_panel {
                    1
                } else {
                    0
                };
                // 【白块根因】窗口区域 = 「这一帧真正画了东西的地方」。区域一旦变大，
                // SetWindowRgn 会立刻把这块新面积暴露给 DWM，而这块面积在上一次提交的
                // 画面里根本没画过 —— 未初始化像素在这台机器上就是白色，于是闪一下白块，
                // 下一帧画上去就没了。
                // 所以：区域必须**恒定**。胶囊上方留一条固定高度、固定宽度的带子来托住
                // 「抬起的图标 + 头顶名字」，这条带子跟悬停哪一格无关，换图标时区域不变，
                // 不存在新暴露的像素，白块从机制上就不可能再出现。
                let key = (w, hh, kind, -1, -1, -1, -1);
                if key != self.reg_cache {
                    self.reg_cache = key;
                    let mut reg: Vec<(i32, i32, i32, i32)> = Vec::new();
                    if kind == 1 {
                        let (dw, _) = self.dock_size();
                        let cx = ((w - dw) / 2).max(0);
                        let cy = (hh - DOCK_H).max(0);
                        // 胶囊本体四周多留 2px：窗口区域是 1 位硬裁剪，区域边界跟实际绘制
                        // 之间会差 1px（DWM 内容有 1px 位移、GetRgnBox 又是开闭区间），
                        // 差出来那一行就被裁成透明，透出桌面
                        // 胶囊 + 上方固定 70px 带子（抬起 13px、放大 1.5 倍、头顶名字都在这条带子里）
                        let band = 70;
                        let x1 = (cx - 2).max(0);
                        let y1 = (cy - band).max(0);
                        let x2 = (cx + dw.min(w) + 2).min(w);
                        let y2 = (cy + DOCK_H + 2).min(hh);
                        reg.push((x1, y1, (x2 - x1).max(0), (y2 - y1).max(0)));
                    }
                    if let Ok(lp) = std::env::var("LC_LOG") {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() % 100000)
                            .unwrap_or(0);
                        let mut s = format!(
                            "[{}] frame={} win={}x{} kind={} reg={:?}",
                            now, self.frame_no, w, hh, kind, reg
                        );
                        s.push('\n');
                        use std::io::Write as _;
                        if let Ok(mut f) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&lp)
                        {
                            let _ = f.write_all(s.as_bytes());
                        }
                    }
                    // DWM 那圈方形边框会被 FRAMECHANGED 重置回来，这里跟着区域一起重压一次
                    win::no_dwm_frame(hwnd);
                    win::no_blur_frost(hwnd);
                    win::set_window_region(hwnd, w, hh, &reg, rr);
                    // 真正的形状设好之后还要等一帧：这一帧画完、提交上去，下一帧进来
                    // 才把窗口显示出来。显示出来的第一眼就是已经画好的内容，不会先露
                    // 一帧白底/原生标题栏（DWM 缓存里的建窗初始画面）
                    if !self.shown && self.frame_no >= 6 {
                        win::open_show_gate();
                        win::show_no_activate(hwnd);
                        self.shown = true;
                        win::trace("SHOW after first painted frame");
                    }
                    // 区域一变就让整窗重刷一帧，避免「新露出来的那块还是上一帧的像素」
                    ctx.request_repaint();
                }
                }
            }
        }

        // ---------- 拖拽四边/四角缩放 ----------
        let ptr = ctx.input(|i| i.pointer.hover_pos());
        if let Some(h) = self.hwnd {
            let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
            if let Some(ref rz) = self.rz {
                let (cx, cy) = match self.rz_dbg {
                    Some((ddx, ddy)) => (rz.cx0 + ddx, rz.cy0 + ddy),
                    None => win::cursor_pos(),
                };
                let dx = cx - rz.cx0;
                let dy = cy - rz.cy0;
                let (mut x, mut y, mut w, mut hh) = (rz.x0, rz.y0, rz.w0, rz.h0);
                if rz.edge & 1 != 0 {
                    x = rz.x0 + dx;
                    w = rz.w0 - dx;
                }
                if rz.edge & 2 != 0 {
                    w = rz.w0 + dx;
                }
                if rz.edge & 4 != 0 {
                    y = rz.y0 + dy;
                    hh = rz.h0 - dy;
                }
                if rz.edge & 8 != 0 {
                    hh = rz.h0 + dy;
                }
                if w < RESIZE_MIN_W {
                    if rz.edge & 1 != 0 {
                        x = rz.x0 + rz.w0 - RESIZE_MIN_W;
                    }
                    w = RESIZE_MIN_W;
                }
                if hh < RESIZE_MIN_H {
                    if rz.edge & 4 != 0 {
                        y = rz.y0 + rz.h0 - RESIZE_MIN_H;
                    }
                    hh = RESIZE_MIN_H;
                }
                if self.is_dock() {
                    // 胶囊条弹出的面板：窗口 = 面板 + 缝 + 胶囊，胶囊本体底边原地不动
                    let (wl, wt, wr, wb) = win::work_area_of(hwnd);
                    let wh = hh + DOCK_GAP + DOCK_H;
                    let bottom = (rz.y0 + rz.h0 + DOCK_GAP + DOCK_H).min(wb);
                    let wy = (bottom - wh).max(wt);
                    let wx = x.clamp(wl, (wr - w).max(wl));
                    win::set_rect(hwnd, wx, wy, w, wh);
                    self.rect_snapshot = (wx, wy, w, wh);
                    self.size = [w as f32, hh as f32];
                    let (dw, _) = self.dock_size();
                    self.dock_pos = Some((wx + (w - dw) / 2, wy + wh - DOCK_H, dw, DOCK_H));
                    self.cfg.w = w;
                    self.cfg.h = hh.max(RESIZE_MIN_H);
                    self.dirty_at = Some(std::time::Instant::now());
                } else {
                    win::set_rect(hwnd, x, y, w, hh);
                    self.rect_snapshot = (x, y, w, hh);
                    self.size = [w as f32, hh as f32];
                    self.dirty_at = Some(std::time::Instant::now());
                }
                if self.rz_dbg.is_some() {
                    // 调试钩子模拟的拖拽：应用一次就结束
                    self.rz_dbg = None;
                    win::release_capture();
                    self.rz = None;
                } else if !win::lbutton_down() {
                    win::release_capture();
                    self.rz = None;
                    self.cfg.save();
                }
                ctx.request_repaint();
            } else {
                let edge = match ptr {
                    Some(pos)
                        if self.collapsed == 0
                            && self.zoom_back.is_none()
                            && (!self.is_dock() || self.dock_panel) =>
                    {
                        let e = edge_of(pos, self.size[0], self.size[1]);
                        // 胶囊条弹出的面板：下面那截胶囊是固定的，底边不给拉
                        if self.is_dock() {
                            e & !8
                        } else {
                            e
                        }
                    }
                    _ => 0,
                };
                if edge != 0 {
                    ctx.set_cursor_icon(match edge {
                        5 | 10 => egui::CursorIcon::ResizeNwSe,
                        6 | 9 => egui::CursorIcon::ResizeNeSw,
                        1 | 2 => egui::CursorIcon::ResizeHorizontal,
                        _ => egui::CursorIcon::ResizeVertical,
                    });
                    let pressed = ctx.input(|i| i.pointer.primary_pressed());
                    let on_btn = ptr
                        .map(|pos| pos.y < TITLE_H + 2.0 && pos.x > self.size[0] - 44.0 * 3.0 - 8.0)
                        .unwrap_or(false);
                    if pressed && !on_btn && !self.menu_open && !self.view_menu {
                        if let Some((x0, y0, _, _)) = win::get_rect(hwnd) {
                            let (cx, cy) = win::cursor_pos();
                            self.rz = Some(Rz {
                                edge,
                                cx0: cx,
                                cy0: cy,
                                x0,
                                y0,
                                w0: self.size[0] as i32,
                                h0: self.size[1] as i32,
                            });
                            win::set_capture(hwnd);
                        }
                    }
                }
            }
        }

        if tray::take_quit() {
            self.cfg.save();
            tray::remove();
            mark_quit();
            std::process::exit(guard::EXIT_QUIT);
        }
        if tray::take_show() {
            if let Some(h) = self.hwnd {
                let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                win::show(hwnd);
                win::restore(hwnd);
                win::set_topmost(hwnd, self.want_topmost());
                self.zoom_back = None;
            }
            if self.collapsed != 0 {
                self.expand();
            }
            // 托盘里点「显示面板」打开的是完整面板，不是那条胶囊
            if self.is_dock() {
                self.dock_panel = true;
                self.sync_style();
                self.expanded_at = Some(std::time::Instant::now());
                self.panel_seen_inside = false;
            }
        }

        // 「系统」页几百个快捷方式，扫描和解析都扔到后台线程。
        // 一启动就开始扫 + 预解图标（不用等用户切过去），切「系统」页时才不会一个个往外蹦
        if !self.sys_loaded && !self.sys_scanning {
            let (tx, rx) = std::sync::mpsc::channel::<Vec<Entry>>();
            std::thread::spawn(move || {
                let v = scan_sys();
                let _ = tx.send(v);
            });
            self.sys_rx = Some(rx);
            self.sys_scanning = true;
            ctx.request_repaint();
        }
        if let Some(rx) = self.sys_rx.take() {
            match rx.try_recv() {
                Ok(v) => {
                    self.sys = v;
                    self.sys_loaded = true;
                    self.sys_scanning = false;
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.sys_rx = Some(rx);
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.sys_loaded = true;
                    self.sys_scanning = false;
                }
            }
        }

        self.load_icons(ctx, 64);

        if self.app_ico.is_none() {
            if let Some((w, h, bgra)) = icons::load_icon_bgra(&app_icon_path(), 32) {
                let mut rgba = bgra;
                for px in rgba.chunks_exact_mut(4) {
                    px.swap(0, 2);
                }
                let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                self.app_ico = Some(ctx.load_texture("app_ico", img, TextureOptions::LINEAR));
            }
        }

        // 调试用：LC_ADDPIN=<应用名> 启动时往胶囊里加一个，用来验证「加图标时中心不动」
        if let Ok(n) = std::env::var("LC_ADDPIN") {
            if !n.trim().is_empty() && !self.cfg.pins.iter().any(|x| x == n.trim()) {
                self.cfg.pins.push(n.trim().to_string());
                self.cfg.save();
                self.sync_style();
            }
        }

        // 调试用：LC_CYCLE=n 连续 n 次「打开田字面板→收回胶囊条」，把每步 rect 写盘，
        // 用来验证反复开关面板不会把胶囊条/把手一路往右推
        if let Ok(n) = std::env::var("LC_CYCLE") {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                let n: usize = n.trim().parse().unwrap_or(1);
                let mut log = String::new();
                let hw = self.hwnd;
                // 先把「胶囊条当前 rect」记进 dock_pos，等价于正常跑几帧后的状态
                if self.is_dock() && !self.dock_panel && self.collapsed == 0 {
                    if let Some(h) = hw {
                        if let Some((x, y, w, hh)) =
                            win::get_rect(windows::Win32::Foundation::HWND(h as *mut _))
                        {
                            self.dock_pos = Some((x, y, w, hh));
                        }
                    }
                }
                let rect = move |k: &str| {
                    if let Some(h) = hw {
                        if let Some((x, y, w, hh)) =
                            win::get_rect(windows::Win32::Foundation::HWND(h as *mut _))
                        {
                            return format!("{} {} {} {} {}\n", k, x, y, w, hh);
                        }
                    }
                    format!("{} none\n", k)
                };
                log += &rect("start");
                for i in 0..n {
                    self.dock_panel = true;
                    self.sync_style();
                    log += &rect(&format!("open{}", i));
                    self.dock_panel = false;
                    self.sync_style();
                    log += &rect(&format!("back{}", i));
                }
                // 再测一遍「开面板 → 收起把手 → 展开 → 关面板」
                log += &rect("s2start");
                for i in 0..n {
                    self.dock_panel = true;
                    self.sync_style();
                    log += &rect(&format!("o{}", i));
                    self.toggle_collapse();
                    log += &rect(&format!("c{}", i));
                    self.expand();
                    log += &rect(&format!("e{}", i));
                    self.dock_panel = false;
                    self.sync_style();
                    log += &rect(&format!("b{}", i));
                }
                let _ = std::fs::write(
                    std::env::temp_dir().join("lc_cycle.txt"),
                    log.as_bytes(),
                );
            });
        }

        // 胶囊条样式：窗口尺寸恒定是「面板 + 胶囊」的叠放尺寸，
        // 万一哪次被系统/DPI 改动过就重新摆一次（开关面板不再碰窗口，这里平时不动）
        if self.is_dock() && self.collapsed == 0 {
            let (sw, sh) = self.stack_size();
            let mismatched = self.size[0] as i32 != sw
                || (self.size[1] as i32) != self.cfg.h
                || self
                    .hwnd
                    .and_then(|h| win::get_rect(windows::Win32::Foundation::HWND(h as *mut _)))
                    .map(|(_, _, w, hh)| w != sw || hh != sh)
                    .unwrap_or(false);
            if mismatched {
                self.sync_style();
            }
        }

        // 调试用：LC_AUTOEXPAND=<毫秒> 启动这么多毫秒后，如果处于收起态就自动展开一次，
        // 用来复现「收起把手 → 展开胶囊条」这个切换过程（不用挪真光标）
        if let Ok(v) = std::env::var("LC_AUTOEXPAND") {
            static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            let t0 = *T0.get_or_init(std::time::Instant::now);
            if let Ok(ms) = v.trim().parse::<u64>() {
                if !DONE.load(std::sync::atomic::Ordering::Relaxed)
                    && t0.elapsed().as_millis() as u64 >= ms
                    && self.collapsed != 0
                {
                    DONE.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.expand();
                    return;
                }
            }
        }

        let dark = match self.cfg.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => win::system_dark(),
        };
        let c = pal(dark);
        let panel = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(self.size[0], self.size[1]));

        // 这一帧「能点」的区域（屏幕坐标）：收起态就是那条把手，胶囊条态是胶囊本体，
        // 面板打开时整块都算。透明的地方在系统层面直接穿透给下面的窗口。
        if let Some(h) = self.hwnd {
            let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
            if let Some((x, y, w, hh)) = win::get_rect(hwnd) {
                let (dw, _) = self.dock_size();
                let hit = if self.collapsed != 0 || !self.is_dock() || self.dock_panel {
                    (x, y, w, hh)
                } else {
                    (x + (w - dw) / 2, y + hh - DOCK_H, dw, DOCK_H)
                };
                win::set_hit_rect(hit.0, hit.1, hit.2, hit.3);
            }
        }

        // ---------- 收起态：只画贴边那条把手 ----------
        if self.collapsed != 0 {
            let p0 = ui.painter().clone();
            let s = STRIP as f32;
            // 收起态只按窗口自己的尺寸画这条把手，跟屏幕位置无关
            // 露出的是窗口贴边那一侧：顶边时可见部分在窗口底部，底边收起时在窗口顶部
            let bar = match self.collapsed {
                1 => Rect::from_min_size(egui::pos2(panel.width() - s, 0.0), egui::vec2(s, panel.height())),
                2 => Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(s, panel.height())),
                4 => Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(panel.width(), s)),
                _ => Rect::from_min_size(egui::pos2(0.0, panel.height() - s), egui::vec2(panel.width(), s)),
            };
            // 先判断鼠标是否真的停在这条把手上（以前写死 cfg.edge_hide，导致那条
            // 3px 握把线一直画着，看起来就是一条黑线）
            let mut hot = false;
            let mut on_strip = false;
            if let Some(h) = self.hwnd {
                let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                let cur = win::cursor_pos();
                if let Some((x, y, w, hh)) = win::get_rect(hwnd) {
                    let s2 = STRIP;
                    let (bx, by, bw, bh) = match self.collapsed {
                        1 => (x + w - s2, y, s2, hh),
                        2 => (x, y, s2, hh),
                        4 => (x, y, w, s2),
                        _ => (x, y + hh - s2, w, s2),
                    };
                    hot = cur.0 >= bx && cur.0 < bx + bw && cur.1 >= by && cur.1 < by + bh;
                    on_strip = cur.0 >= bx - 4
                        && cur.0 < bx + bw + 4
                        && cur.1 >= by - 4
                        && cur.1 < by + bh + 4;
                }
            }
            // 把手固定大小，不随窗口宽高拉伸（比原来粗一点、长一点，好找也好点）
            let (phw, phh) = if self.collapsed == 1 || self.collapsed == 2 {
                (6.0, 104.0)
            } else {
                (104.0, 6.0)
            };
            let pill = Rect::from_center_size(bar.center(), egui::vec2(phw, phh));
            if hot {
                // 悬停时略微放大一圈，给个「可以点」的反馈
                p0.rect_filled(pill.expand(2.0), CornerRadius::same(4), Color32::from_rgb(72, 72, 72));
            }
            // 收起那条把手固定纯黑，不跟随深浅主题、不跟随窗口尺寸
            p0.rect_filled(pill, CornerRadius::same(3), Color32::from_rgb(0, 0, 0));
            let _ = dark;
            // 鼠标移到这条把手上就展开
            if self.cfg.edge_hide && on_strip {
                self.expand();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
            return;
        }

        // ---------- 胶囊条样式 ----------
        // 窗口尺寸是恒定的叠放尺寸，胶囊本体永远画在窗口最下面那条上，
        // 所以这里和「面板打开」那条路径用的是同一套坐标（self.size[1] = 面板高）
        if self.is_dock() && !self.dock_panel {
            self.dock_ui(ui, ctx, dark, c, self.size[1] + DOCK_GAP as f32);
            self.housekeeping(ctx);

            return;
        }


        // ---------- 玻璃 ----------
        let p = ui.painter().clone();
        let base: Color32 = if dark {
            Color32::from_rgb(18, 22, 30)
        } else {
            Color32::WHITE
        };
        glass_gradient(
            &p,
            panel.width(),
            panel.height(),
            RADIUS as f32,
            base,
            (self.cfg.glass + 0.05).min(0.98),
            (self.cfg.glass - 0.06).max(0.12),
        );
        p.rect_stroke(
            panel,
            CornerRadius::same(RADIUS),
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, if dark { 46 } else { 150 }),
            ),
            StrokeKind::Inside,
        );

        let blocked = self.menu_open || self.view_menu || self.ctx.is_some();

        // ---------- 标题栏 ----------
        // 应用图标（有内嵌图标就直接画图标，取不到再退回方块）
        let icon = Rect::from_min_size(egui::pos2(12.0, (TITLE_H - 20.0) / 2.0), egui::vec2(20.0, 20.0));
        match &self.app_ico {
            Some(t) => {
                p.image(
                    t.id(),
                    icon,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                p.rect_filled(icon, CornerRadius::same(5), c.accent);
                p.rect_filled(
                    Rect::from_min_size(icon.min + egui::vec2(5.0, 5.0), egui::vec2(10.0, 10.0)),
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 230),
                );
            }
        }

        // 页签：我的 / 系统（「系统页排在第一页」时顺序互换）
        let tabs = ["我的", "系统"];
        let order: [usize; 2] = if self.cfg.sys_first { [1, 0] } else { [0, 1] };
        let tab_w = 56.0;
        let tab_h = 24.0;
        for (k, &pi) in order.iter().enumerate() {
            let r = Rect::from_min_size(
                egui::pos2(40.0 + k as f32 * (tab_w + GAP), (TITLE_H - tab_h) / 2.0),
                egui::vec2(tab_w, tab_h),
            );
            let on = self.page == pi;
            let resp = ui.interact(r, Id::new(("tab", k)), Sense::click());
            if on {
                p.rect_filled(r, CornerRadius::same(12), c.accent_soft);
                p.rect_stroke(
                    r,
                    CornerRadius::same(12),
                    Stroke::new(1.0, c.accent),
                    StrokeKind::Inside,
                );
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(12), c.hover);
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                tabs[pi],
                FontId::new(13.0, FontFamily::Proportional),
                if on { c.accent } else { c.sub },
            );
            if resp.clicked() && !blocked {
                self.page = pi;
                self.scroll = 0.0;
                self.hover = None;
            }
        }

        // 右侧：窗口按钮（— □ ✕）
        let bw = 44.0;
        let mut win_btn: Option<usize> = None;
        for k in 0..3 {
            let bx = panel.width() - bw * (3 - k) as f32;
            let r = Rect::from_min_size(egui::pos2(bx, 0.0), egui::vec2(bw, TITLE_H));
            let resp = ui.interact(r, Id::new(("wbtn", k)), Sense::click());
            let hov = resp.hovered();
            if hov {
                p.rect_filled(
                    r,
                    CornerRadius::same(0),
                    if k == 2 {
                        Color32::from_rgb(232, 17, 35)
                    } else {
                        c.hover
                    },
                );
            }
            let fg = if k == 2 && hov { Color32::WHITE } else { c.text };
            let cx = r.center().x;
            let cy = r.center().y;
            let d = 5.0;
            match k {
                0 => {
                    p.line_segment(
                        [egui::pos2(cx - d, cy), egui::pos2(cx + d, cy)],
                        Stroke::new(1.2, fg),
                    );
                }
                1 => {
                    // 胶囊条弹出的面板走 dock_zoom 记状态，整块面板走 zoom_back
                    if self.zoom_back.is_some() || self.dock_zoom.is_some() {
                        p.rect_stroke(
                            Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(d * 2.0 - 3.0, d * 2.0 - 3.0)),
                            CornerRadius::same(1),
                            Stroke::new(1.2, fg),
                            StrokeKind::Inside,
                        );
                        p.rect_stroke(
                            Rect::from_center_size(
                                egui::pos2(cx + 2.0, cy - 2.0),
                                egui::vec2(d * 2.0 - 3.0, d * 2.0 - 3.0),
                            ),
                            CornerRadius::same(1),
                            Stroke::new(1.2, fg),
                            StrokeKind::Inside,
                        );
                    } else {
                        p.rect_stroke(
                            Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(d * 2.0, d * 2.0)),
                            CornerRadius::same(1),
                            Stroke::new(1.2, fg),
                            StrokeKind::Inside,
                        );
                    }
                }
                _ => {
                    p.line_segment(
                        [egui::pos2(cx - d, cy - d), egui::pos2(cx + d, cy + d)],
                        Stroke::new(1.2, fg),
                    );
                    p.line_segment(
                        [egui::pos2(cx + d, cy - d), egui::pos2(cx - d, cy + d)],
                        Stroke::new(1.2, fg),
                    );
                }
            }
            if resp.clicked() && !blocked {
                win_btn = Some(k);
            }
        }
        // 版本号 + 更新状态，右对齐贴在窗口按钮左侧
        let st = update::status_text();
        let txt = if st.is_empty() {
            VERSION.to_string()
        } else {
            format!("{} · {}", VERSION, st)
        };
        p.text(
            egui::pos2(panel.width() - bw * 3.0 - 10.0, TITLE_H / 2.0),
            Align2::RIGHT_CENTER,
            txt,
            FontId::new(11.5, FontFamily::Proportional),
            c.sub,
        );
        p.line_segment(
            [egui::pos2(8.0, TITLE_H), egui::pos2(panel.width() - 8.0, TITLE_H)],
            Stroke::new(1.0, c.line),
        );

        // ---------- 工具栏 ----------
        let row_y = TITLE_H + (HEAD_H - HEAD_BTN) / 2.0;
        // 右侧按钮位置
        let mut right = panel.width() - PAD;
        let more_btn = Rect::from_min_size(egui::pos2(right - HEAD_BTN, row_y), egui::vec2(HEAD_BTN, HEAD_BTN));
        right -= HEAD_BTN + GAP;
        let folder_btn = Rect::from_min_size(egui::pos2(right - HEAD_BTN, row_y), egui::vec2(HEAD_BTN, HEAD_BTN));
        right -= HEAD_BTN + GAP;
        let refresh_btn = Rect::from_min_size(egui::pos2(right - HEAD_BTN, row_y), egui::vec2(HEAD_BTN, HEAD_BTN));
        right -= HEAD_BTN + GAP;
        let view_w = 108.0;
        let view_btn = Rect::from_min_size(
            egui::pos2(right - view_w, row_y + (HEAD_BTN - 26.0) / 2.0),
            egui::vec2(view_w, 26.0),
        );
        right -= view_w + GAP;
        // 搜索按钮（收起态才占位）
        let search_btn = if self.search_open {
            None
        } else {
            let r = Rect::from_min_size(egui::pos2(right - HEAD_BTN, row_y), egui::vec2(HEAD_BTN, HEAD_BTN));
            right -= HEAD_BTN + GAP;
            Some(r)
        };

        // 视图：网格 ▾
        let vr = ui.interact(view_btn, Id::new("view_btn"), Sense::click());
        p.rect_filled(
            view_btn,
            CornerRadius::same(13),
            if vr.hovered() { c.hover } else { c.field },
        );
        p.rect_stroke(
            view_btn,
            CornerRadius::same(13),
            Stroke::new(1.0, c.line),
            StrokeKind::Inside,
        );
        p.text(
            egui::pos2(view_btn.left() + 13.0, view_btn.center().y),
            Align2::LEFT_CENTER,
            format!("视图：{}", self.view().label()),
            FontId::new(12.5, FontFamily::Proportional),
            c.text,
        );
        let ax = view_btn.right() - 15.0;
        let ay = view_btn.center().y + 1.0;
        p.line_segment(
            [egui::pos2(ax - 4.0, ay - 2.0), egui::pos2(ax, ay + 2.0)],
            Stroke::new(1.2, c.sub),
        );
        p.line_segment(
            [egui::pos2(ax, ay + 2.0), egui::pos2(ax + 4.0, ay - 2.0)],
            Stroke::new(1.2, c.sub),
        );
        if vr.clicked() && !self.menu_open {
            self.view_menu = !self.view_menu;
        }

        // 刷新
        let rf = ui.interact(refresh_btn, Id::new("refresh_btn"), Sense::click());
        if rf.hovered() {
            p.rect_filled(refresh_btn, CornerRadius::same(10), c.hover);
        }
        {
            let cx = refresh_btn.center().x;
            let cy = refresh_btn.center().y;
            p.circle_stroke(egui::pos2(cx, cy), 6.5, Stroke::new(1.3, c.text));
            p.line_segment(
                [egui::pos2(cx + 4.0, cy - 5.0), egui::pos2(cx + 7.0, cy - 5.0)],
                Stroke::new(1.3, c.text),
            );
            p.line_segment(
                [egui::pos2(cx + 7.0, cy - 5.0), egui::pos2(cx + 7.0, cy - 1.5)],
                Stroke::new(1.3, c.text),
            );
        }
        if rf.clicked() && !blocked {
            self.mine = scan_mine();
            if self.sys_loaded {
                // 「系统」页照样走后台线程扫，别卡界面
                let (tx, rx) = std::sync::mpsc::channel::<Vec<Entry>>();
                std::thread::spawn(move || {
                    let v = scan_sys();
                    let _ = tx.send(v);
                });
                self.sys_rx = Some(rx);
                self.sys_scanning = true;
                self.sys_loaded = false;
            }
            self.scroll = 0.0;
            self.hover = None;
        }

        // 打开 Apps 目录
        let fd = ui.interact(folder_btn, Id::new("folder_btn"), Sense::click());
        if fd.hovered() {
            p.rect_filled(folder_btn, CornerRadius::same(10), c.hover);
        }
        {
            let cx = folder_btn.center().x;
            let cy = folder_btn.center().y;
            let r = Rect::from_center_size(egui::pos2(cx, cy + 1.0), egui::vec2(13.0, 10.0));
            p.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.2, c.text), StrokeKind::Inside);
            p.line_segment(
                [egui::pos2(cx - 6.0, cy - 4.0), egui::pos2(cx - 2.0, cy - 4.0)],
                Stroke::new(1.2, c.text),
            );
        }
        if fd.clicked() && !blocked {
            win::launch(&PathBuf::from(APPS_DIR));
        }

        // ⋯ 菜单
        let mb = ui.interact(more_btn, Id::new("more_btn"), Sense::click());
        if mb.hovered() || self.menu_open {
            p.rect_filled(more_btn, CornerRadius::same(10), c.hover);
        }
        for k in 0..3 {
            p.circle_filled(
                egui::pos2(more_btn.center().x, more_btn.center().y - 5.0 + k as f32 * 5.0),
                1.5,
                c.text,
            );
        }
        if mb.clicked() && !self.view_menu {
            self.menu_open = !self.menu_open;
            if !self.menu_open {
                self.submenu = None;
            }
        }

        // 搜索：平时只留一个放大镜按钮，点开才展开输入框
        if self.search_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search_open = false;
            self.query.clear();
            self.scroll = 0.0;
        }
        match search_btn {
            Some(sb) => {
                let sbtn = ui.interact(sb, Id::new("search_btn"), Sense::click());
                if sbtn.hovered() {
                    p.rect_filled(sb, CornerRadius::same(10), c.hover);
                }
                let cx = sb.center().x - 1.0;
                let cy = sb.center().y - 1.0;
                p.circle_stroke(egui::pos2(cx, cy), 5.0, Stroke::new(1.3, c.text));
                p.line_segment(
                    [egui::pos2(cx + 3.9, cy + 3.9), egui::pos2(cx + 6.9, cy + 6.9)],
                    Stroke::new(1.3, c.text),
                );
                if sbtn.clicked() && !blocked {
                    self.search_open = true;
                    self.focus_search = true;
                }
            }
            None => {
                let sb = Rect::from_min_size(
                    egui::pos2(PAD, row_y),
                    egui::vec2((right - PAD - GAP).max(120.0), HEAD_BTN),
                );
                p.rect_filled(sb, CornerRadius::same(15), c.field);
                p.rect_stroke(
                    sb,
                    CornerRadius::same(15),
                    Stroke::new(1.0, c.line),
                    StrokeKind::Inside,
                );
                {
                    let cx = sb.left() + 17.0;
                    let cy = sb.center().y;
                    p.circle_stroke(egui::pos2(cx, cy - 1.0), 4.6, Stroke::new(1.2, c.sub));
                    p.line_segment(
                        [egui::pos2(cx + 3.6, cy + 2.8), egui::pos2(cx + 6.6, cy + 5.6)],
                        Stroke::new(1.2, c.sub),
                    );
                }
                // 右侧 X：有内容就清空，空的时候点它收起搜索框
                let xr = Rect::from_center_size(
                    egui::pos2(sb.right() - 17.0, sb.center().y),
                    egui::vec2(22.0, 22.0),
                );
                let xresp = ui.interact(xr, Id::new("search_clear"), Sense::click());
                if xresp.hovered() {
                    p.circle_filled(
                        xr.center(),
                        11.0,
                        Color32::from_rgba_unmultiplied(120, 128, 140, if dark { 70 } else { 40 }),
                    );
                }
                let d = 4.2;
                let sx = xr.center().x;
                let sy = xr.center().y;
                let xc = if xresp.hovered() { c.text } else { c.sub };
                p.line_segment(
                    [egui::pos2(sx - d, sy - d), egui::pos2(sx + d, sy + d)],
                    Stroke::new(1.3, xc),
                );
                p.line_segment(
                    [egui::pos2(sx + d, sy - d), egui::pos2(sx - d, sy + d)],
                    Stroke::new(1.3, xc),
                );
                if xresp.clicked() && !blocked {
                    if self.query.is_empty() {
                        self.search_open = false;
                        self.focus_search = false;
                    } else {
                        self.query.clear();
                        self.scroll = 0.0;
                        self.focus_search = true;
                    }
                }

                let edit = TextEdit::singleline(&mut self.query)
                    .frame(egui::Frame::NONE)
                    .text_color(c.text)
                    .hint_text(RichText::new("搜索应用…").color(c.sub))
                    .font(FontId::new(13.0, FontFamily::Proportional));
                let inner = Rect::from_min_max(
                    egui::pos2(sb.left() + 30.0, sb.top() + 6.0),
                    egui::pos2(xr.left() - 4.0, sb.bottom() - 6.0),
                );
                let resp = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        ui.put(inner, edit)
                    })
                    .inner;
                if self.focus_search {
                    resp.request_focus();
                    self.focus_search = false;
                }
                if resp.changed() {
                    self.scroll = 0.0;
                }
            }
        }

        p.line_segment(
            [
                egui::pos2(8.0, TITLE_H + HEAD_H),
                egui::pos2(panel.width() - 8.0, TITLE_H + HEAD_H),
            ],
            Stroke::new(1.0, c.line),
        );

        // ---------- 内容 ----------
        let lay = self.layout();
        // 多选时底部那条「已选 N 个 / 添加到胶囊 / 取消」浮条占 52px，
        // 内容区要提前把这块让出来，否则最后一行图标的名字会被它压住看不见。
        let vb_all = content_bottom(self.size[1]);
        let vb = vb_all - if self.multi { 52.0 } else { 0.0 };
        let vtop = content_top();
        let clip = Rect::from_min_max(egui::pos2(0.0, vtop), egui::pos2(panel.width(), vb));
        let max_s = self.max_scroll(lay.content_h);

        // 滚动条几何：(轨道顶, 轨道高, 滑块高)。以前只画不响应鼠标，
        // 所以看着有滑块却点不动、拉不动。
        let sb_geo = if lay.content_h > vb - vtop {
            let track_y = vtop + 6.0;
            let track_h = (vb - vtop - 12.0).max(24.0);
            let thumb_h = (track_h * (vb - vtop) / lay.content_h).max(36.0).min(track_h);
            Some((track_y, track_h, thumb_h))
        } else {
            None
        };
        // 命中区比视觉上那根细线宽得多（右侧 16px），不然很难点中
        let sb_hit = sb_geo.map(|(ty, th, _)| {
            Rect::from_min_max(
                egui::pos2(panel.width() - 16.0, ty - 4.0),
                egui::pos2(panel.width(), ty + th + 4.0),
            )
        });

        let (pointer, clicked, pressed, wheel, dbl) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.primary_clicked(),
                i.pointer.primary_pressed(),
                i.smooth_scroll_delta.y,
                i.pointer.button_double_clicked(egui::PointerButton::Primary),
            )
        });
        let on_sb = sb_hit
            .map(|r| pointer.map(|q| r.contains(q)).unwrap_or(false))
            .unwrap_or(false);
        if let Some(pos) = pointer {
            self.hover = if clip.contains(pos) && !blocked && !on_sb {
                lay.tiles.iter().find(|(r, _)| r.contains(pos)).map(|(_, i)| *i)
            } else {
                None
            };
        }
        if wheel.abs() > 0.0 && pointer.map(|q| clip.contains(q)).unwrap_or(false) && !blocked {
            self.scroll = (self.scroll - wheel * 1.2).clamp(0.0, max_s);
        }
        // 拖动/点击滚动条：按下就把滑块中心对到鼠标位置，之后跟着拖
        let mut sb_hover = false;
        if let (Some(hit), Some((ty, th, thumb_h))) = (sb_hit, sb_geo) {
            if !blocked {
                let resp = ui.interact(hit, Id::new("vscroll"), Sense::click_and_drag());
                sb_hover = resp.hovered() || resp.dragged();
                if max_s > 0.0 && (resp.dragged() || resp.clicked()) {
                    if let Some(q) = resp.interact_pointer_pos() {
                        let space = (th - thumb_h).max(1.0);
                        let t = ((q.y - ty - thumb_h / 2.0) / space).clamp(0.0, 1.0);
                        self.scroll = t * max_s;
                        ctx.request_repaint();
                    }
                }
            }
        }
        if pressed && !blocked && self.rz.is_none() {
            if let Some(pos) = pointer {
                if pos.y < TITLE_H && pos.x < panel.width() - bw * 3.0 && pos.x > 32.0 {
                    // 标题栏空白处可拖动（页签区域除外）
                    let tab_end = 40.0 + 2.0 * (tab_w + GAP);
                    if pos.x > tab_end {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                }
            }
        }
        // 调试用：LC_SCROLL=1 直接滚到底（拍长列表尾部的图标）
        if let Ok(v) = std::env::var("LC_SCROLL") {
            if v.trim() == "1" {
                self.scroll = max_s;
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        // 调试用：LC_SEL=0,2,4 预勾选几个（不点鼠标也能截到多选状态）
        if let Ok(v) = std::env::var("LC_SEL") {
            let idxs: Vec<usize> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            let names = {
                let l = self.list();
                idxs.iter()
                    .filter_map(|k| l.get(*k).map(|e| e.name.clone()))
                    .collect::<Vec<_>>()
            };
            self.sel = names;
            self.multi = true;
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        // 调试用：LC_HOVER=<下标> 假装鼠标停在那个图标上（不挪真光标也能截图看抬起效果）
        if let Ok(v) = std::env::var("LC_HOVER") {            if let Ok(k) = v.trim().parse::<usize>() {
                self.hover = Some(k);
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        let hovered = self.hover;
        let ctrl = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        // 右键图标：多选模式下是「勾上/取消」，平时弹菜单
        if let (Some(i), true) = (hovered, ctx.input(|i| i.pointer.secondary_clicked())) {
            if self.multi {
                let n = self.list()[i].name.clone();
                self.toggle_sel(&n);
            } else if let Some(pos) = pointer {
                self.ctx = Some(CtxState { idx: i, pos });
                self.menu_open = false;
                self.view_menu = false;
                self.submenu = None;
            }
        }
        if clicked && !blocked {
            if let Some(i) = hovered {
                // 多选模式、或按着 Ctrl：点一下就勾上，不启动
                if self.multi || ctrl {
                    let n = self.list()[i].name.clone();
                    self.multi = true;
                    self.toggle_sel(&n);
                } else {
                    let go = if self.cfg.click == "double" { dbl } else { true };
                    if go {
                        self.launch(i);
                    }
                }
            }
        }

        // 悬停弹簧（跟胶囊条同一套）：只抬鼠标所在的那一个，换格时各自回弹
        let n_items = if self.page == 1 { self.sys.len() } else { self.mine.len() };
        if self.grid_s.len() < n_items {
            self.grid_s.resize(n_items, 0.0);
            self.grid_v.resize(n_items, 0.0);
        }
        let gdt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.033);
        let mut gbusy = false;
        for k in 0..n_items {
            let target = if self.hover == Some(k) { 1.0 } else { 0.0 };
            let mut x = self.grid_s[k];
            let mut v = self.grid_v[k];
            if target == 0.0 && x.abs() < 0.002 && v.abs() < 0.02 {
                self.grid_s[k] = 0.0;
                self.grid_v[k] = 0.0;
                continue;
            }
            let acc = (target - x) * 210.0 - v * 22.0;
            v += acc * gdt;
            x += v * gdt;
            if !x.is_finite() {
                x = 0.0;
                v = 0.0;
            }
            x = x.clamp(-0.12, 1.12);
            self.grid_s[k] = x;
            self.grid_v[k] = v;
            if (target - x).abs() > 0.004 || v.abs() > 0.02 {
                gbusy = true;
            }
        }
        if gbusy {
            ctx.request_repaint();
        }
        let gs: Vec<f32> = self.grid_s[..n_items].to_vec();
        let l = self.list();
        if std::env::var("LC_DEBUG").is_ok() {
            use std::io::Write;
            let with_tex = l.iter().filter(|e| e.tex.is_some()).count();
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("lc_debug.txt"))
            {
                let _ = writeln!(
                    f,
                    "DRAW page={} items={} with_tex={} tiles={}",
                    self.page,
                    l.len(),
                    with_tex,
                    lay.tiles.len()
                );
            }
        }
        let pc = p.with_clip_rect(clip);
        for (r, i) in lay.tiles.iter() {
            if r.max.y + 24.0 < vtop || r.min.y > vb {
                continue;
            }
            let hot = self.hover == Some(*i);
            let picked = self.sel_has(&l[*i].name);
            let f = gs.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.08);
            // 已勾选：淡蓝底 + 蓝框 + 右上角对勾角标，跟悬停底色区分开
            if picked {
                let br = if self.view() == View::List {
                    Rect::from_min_size(
                        egui::pos2(PAD, r.center().y - 21.0),
                        egui::vec2((self.size[0] - PAD * 2.0).max(10.0), 42.0),
                    )
                } else {
                    r.expand(5.0)
                };
                let blue = Color32::from_rgb(72, 140, 255);
                pc.rect_filled(
                    br,
                    CornerRadius::same(11),
                    Color32::from_rgba_unmultiplied(72, 140, 255, if dark { 66 } else { 46 }),
                );
                pc.rect_stroke(
                    br,
                    CornerRadius::same(11),
                    Stroke::new(1.8, blue),
                    StrokeKind::Inside,
                );
                let b = egui::pos2(br.right() - 7.0, br.top() + 7.0);
                pc.circle_filled(b, 8.5, blue);
                pc.line_segment(
                    [egui::pos2(b.x - 4.0, b.y - 0.4), egui::pos2(b.x - 1.2, b.y + 2.6)],
                    Stroke::new(1.8, Color32::WHITE),
                );
                pc.line_segment(
                    [egui::pos2(b.x - 1.2, b.y + 2.6), egui::pos2(b.x + 4.2, b.y - 3.0)],
                    Stroke::new(1.8, Color32::WHITE),
                );
            }
            if self.view() == View::List {
                if hot {
                    pc.rect_filled(
                        Rect::from_min_size(
                            egui::pos2(PAD, r.center().y - 21.0),
                            egui::vec2((self.size[0] - PAD * 2.0).max(10.0), 42.0),
                        ),
                        CornerRadius::same(10),
                        c.hover,
                    );
                }
            } else if hot {
                pc.rect_filled(r.expand(5.0), CornerRadius::same(12), c.hover);
            }
            // 网格页也做「抬起来」：鼠标压到哪个就只放大抬高那一个
            let gscale = 1.0 + 0.21 * f;
            let glift = 6.0 * f;
            let irect = Rect::from_center_size(
                egui::pos2(r.center().x, r.center().y - glift),
                egui::vec2(r.width() * gscale, r.height() * gscale),
            );
            if f > 0.02 {
                for k2 in 0..3 {
                    let e = 1.0 + k2 as f32 * 1.6;
                    pc.rect_filled(
                        irect.translate(egui::vec2(0.0, 2.0 + k2 as f32)).expand(e * 0.6),
                        CornerRadius::same((9.0 + e) as u8),
                        Color32::from_rgba_unmultiplied(0, 0, 0, (14.0 * f) as u8),
                    );
                }
            }
            if let Some(t) = &l[*i].tex {
                pc.image(
                    t.id(),
                    irect,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
        for (r, i) in lay.labels.iter() {
            if r.max.y + 44.0 < vtop || r.min.y > vb {
                continue;
            }
            if self.view() == View::List {
                pc.text(
                    egui::pos2(r.min.x + 44.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &l[*i].name,
                    FontId::new(13.5, FontFamily::Proportional),
                    c.text,
                );
                pc.text(
                    egui::pos2(r.max.x - 10.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    &l[*i].group,
                    FontId::new(12.5, FontFamily::Proportional),
                    c.sub,
                );
            } else {
                let (l1, l2) = wrap_lines(&l[*i].name, r.width() - 4.0, 12.5);
                let cx = r.center().x;
                let ty = r.max.y + 6.0;
                pc.text(
                    egui::pos2(cx, ty),
                    Align2::CENTER_TOP,
                    l1,
                    FontId::new(12.5, FontFamily::Proportional),
                    c.text,
                );
                if !l2.is_empty() {
                    pc.text(
                        egui::pos2(cx, ty + 13.0),
                        Align2::CENTER_TOP,
                        l2,
                        FontId::new(12.5, FontFamily::Proportional),
                        c.text,
                    );
                }
            }
        }
        for (r, g) in lay.headers.iter() {
            if r.max.y < vtop || r.min.y > vb {
                continue;
            }
            pc.text(
                egui::pos2(r.min.x, r.center().y),
                Align2::LEFT_CENTER,
                g,
                FontId::new(13.0, FontFamily::Proportional),
                c.sub,
            );
        }

        if let Some((track_y, track_h, thumb_h)) = sb_geo {
            let t = if max_s > 0.0 { (self.scroll / max_s).clamp(0.0, 1.0) } else { 0.0 };
            let hot = sb_hover;
            let tw = if hot { 5.0 } else { 3.5 };
            let thumb = Rect::from_min_size(
                egui::pos2(panel.width() - 8.0 - (tw - 3.5) / 2.0, track_y + (track_h - thumb_h) * t),
                egui::vec2(tw, thumb_h),
            );
            p.rect_filled(
                thumb,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(
                    150,
                    155,
                    165,
                    if hot {
                        if dark { 200 } else { 210 }
                    } else if dark {
                        120
                    } else {
                        150
                    },
                ),
            );
        }

        // ---------- 多选工具条 ----------
        if self.multi {
            // Esc 退出多选
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.multi = false;
                self.sel.clear();
            }
            let bw2 = 286.0;
            let bar_bg = if dark {
                Color32::from_rgba_unmultiplied(44, 47, 52, 253)
            } else {
                Color32::from_rgba_unmultiplied(251, 251, 253, 253)
            };
            let bar_bd = if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 34)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 28)
            };
            let bar = Rect::from_center_size(
                egui::pos2(self.size[0] / 2.0, vb_all - 30.0),
                egui::vec2(bw2, 40.0),
            );
            p.rect_filled(bar, CornerRadius::same(12), bar_bg);
            p.rect_stroke(
                bar,
                CornerRadius::same(12),
                Stroke::new(1.0, bar_bd),
                StrokeKind::Inside,
            );
            p.text(
                egui::pos2(bar.left() + 14.0, bar.center().y),
                Align2::LEFT_CENTER,
                format!("已选 {} 个", self.sel.len()),
                FontId::new(12.5, FontFamily::Proportional),
                c.text,
            );
            let ok_btn = Rect::from_min_size(
                egui::pos2(bar.right() - 190.0, bar.center().y - 13.0),
                egui::vec2(110.0, 26.0),
            );
            let cancel_btn = Rect::from_min_size(
                egui::pos2(bar.right() - 76.0, bar.center().y - 13.0),
                egui::vec2(62.0, 26.0),
            );
            let okl = self.sel.len() > 0;
            let okhot = okl && pointer.map(|q| ok_btn.contains(q)).unwrap_or(false);
            p.rect_filled(
                ok_btn,
                CornerRadius::same(8),
                if okhot {
                    Color32::from_rgb(64, 132, 255)
                } else if okl {
                    Color32::from_rgb(52, 112, 226)
                } else {
                    c.field
                },
            );
            p.text(
                ok_btn.center(),
                Align2::CENTER_CENTER,
                "添加到胶囊",
                FontId::new(12.5, FontFamily::Proportional),
                if okl { Color32::WHITE } else { c.sub },
            );
            let chot = pointer.map(|q| cancel_btn.contains(q)).unwrap_or(false);
            if chot {
                p.rect_filled(cancel_btn, CornerRadius::same(8), c.hover);
            }
            p.text(
                cancel_btn.center(),
                Align2::CENTER_CENTER,
                "取消",
                FontId::new(12.5, FontFamily::Proportional),
                c.text,
            );
            if clicked {
                if okhot && okl {
                    self.add_selected_to_capsule();
                    ctx.request_repaint();
                } else if chot {
                    self.multi = false;
                    self.sel.clear();
                    ctx.request_repaint();
                }
            }
        }

        // ---------- 固定提示 ----------
        if let Some((txt, t0)) = &self.toast {
            if t0.elapsed().as_millis() < 1500 {
                let tw = txt.chars().count() as f32 * 12.5 + 28.0;
                let tr = Rect::from_center_size(
                    egui::pos2(panel.width() / 2.0, panel.height() - 44.0),
                    egui::vec2(tw, 30.0),
                );
                p.rect_filled(tr, CornerRadius::same(15), Color32::from_rgba_unmultiplied(28, 30, 36, 238));
                p.text(
                    tr.center(),
                    Align2::CENTER_CENTER,
                    txt,
                    FontId::new(12.5, FontFamily::Proportional),
                    Color32::WHITE,
                );
            } else {
                self.toast = None;
            }
        }

        // ---------- 下拉菜单配色（跟随主题） ----------
        let menu_bg = if dark {
            Color32::from_rgba_unmultiplied(44, 47, 52, 253)
        } else {
            Color32::from_rgba_unmultiplied(251, 251, 253, 253)
        };
        let menu_bd = if dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 34)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 28)
        };
        let m_hover = if dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 12)
        };

        // ---------- 视图下拉 ----------
        if self.view_menu {
            let rows = [View::Grid, View::Category, View::Alpha, View::List];
            let mw = 140.0;
            let mh = 12.0 + rows.len() as f32 * 32.0;
            let mr = Rect::from_min_size(
                egui::pos2((view_btn.left()).min(panel.width() - mw - 8.0), view_btn.bottom() + 6.0),
                egui::vec2(mw, mh),
            );
            p.rect_filled(mr, CornerRadius::same(12), menu_bg);
            p.rect_stroke(
                mr,
                CornerRadius::same(12),
                Stroke::new(1.0, menu_bd),
                StrokeKind::Inside,
            );
            for (k, v) in rows.iter().enumerate() {
                let r = Rect::from_min_size(
                    egui::pos2(mr.left() + 6.0, mr.top() + 6.0 + k as f32 * 32.0),
                    egui::vec2(mw - 12.0, 30.0),
                );
                let resp = ui.interact(r, Id::new(("vrow", k)), Sense::click());
                let on = self.view() == *v;
                if resp.hovered() {
                    p.rect_filled(r, CornerRadius::same(8), m_hover);
                }
                p.text(
                    egui::pos2(r.left() + 10.0, r.center().y),
                    Align2::LEFT_CENTER,
                    v.label(),
                    FontId::new(12.5, FontFamily::Proportional),
                    c.text,
                );
                if on {
                    p.circle_filled(
                        egui::pos2(r.right() - 12.0, r.center().y),
                        3.0,
                        c.accent,
                    );
                }
                if resp.clicked() {
                    self.set_view(*v);
                    self.view_menu = false;
                    self.cfg.save();
                }
            }
        }

        // ---------- 设置菜单（结构与配色对齐 C# 原项目） ----------
        if self.menu_open {
            let mw = 272.0;
            let row_h = 32.0;
            let single = self.cfg.click == "single";
            let pos_label = pos_name(&self.cfg.startpos);
            let theme_label = match self.cfg.theme.as_str() {
                "dark" => "深色",
                "light" => "浅色",
                _ => "跟随系统",
            };
            let icon_label = match self.cfg.icon {
                32 => "小",
                48 => "中",
                _ => "大",
            };
            // (动作码, 标题, 右侧值, 勾选)：0..=8 直接项，10..=15 子菜单，1 = 分隔线
            let mut rows: Vec<(u16, String, String, bool)> = Vec::new();
            rows.push((0, format!("检查更新（当前 {}）", VERSION), String::new(), false));
            rows.push((1, String::new(), String::new(), false));
            rows.push((
                10,
                "打开方式".into(),
                if single { "单击" } else { "双击" }.into(),
                false,
            ));
            rows.push((
                11,
                "启动后".into(),
                if self.cfg.start_hide {
                    "自动最小化面板"
                } else {
                    "面板保持不动"
                }
                .into(),
                false,
            ));
            rows.push((12, "图标大小".into(), icon_label.into(), false));
            rows.push((17, "菜单显示".into(), grid_label(&self.cfg), false));
            rows.push((
                16,
                "显示样式".into(),
                if self.cfg.style == "dock" {
                    "胶囊条".into()
                } else {
                    "完整面板".into()
                },
                false,
            ));
            rows.push((13, "启动位置".into(), pos_label.into(), false));
            rows.push((14, "主题".into(), theme_label.into(), false));
            rows.push((
                15,
                "玻璃通透度".into(),
                format!("{:.0}%", (1.0 - self.cfg.glass) * 100.0),
                false,
            ));
            rows.push((2, "贴边自动收起".into(), String::new(), self.cfg.edge_hide));
            rows.push((3, "保持置顶".into(), String::new(), self.cfg.topmost));
            rows.push((4, "开机启动".into(), String::new(), self.cfg.autostart));
            rows.push((5, "任务栏通知区域显示".into(), String::new(), self.cfg.tray));
            rows.push((6, "系统页排在第一页".into(), String::new(), self.cfg.sys_first));
            rows.push((1, String::new(), String::new(), false));
            rows.push((7, "收起面板".into(), String::new(), false));
            rows.push((8, "退出".into(), String::new(), false));

            // 菜单要整块落在窗口里：行高按可用高度自适应，顶边也要夹住，
            // 否则窗口矮的时候最后几行（收起面板 / 退出）会被裁到窗口外面点不到
            let n_rows = rows.iter().filter(|r| r.0 != 1).count() as f32;
            let n_sep = rows.iter().filter(|r| r.0 == 1).count() as f32;
            let avail = (self.size[1] - TITLE_H - 18.0).max(140.0);
            let mut row_h = row_h;
            let mut mh = 12.0 + n_rows * row_h + n_sep * 9.0;
            if mh > avail {
                row_h = ((avail - 12.0 - n_sep * 9.0) / n_rows).clamp(19.0, row_h);
                mh = 12.0 + n_rows * row_h + n_sep * 9.0;
            }
            let top = (more_btn.bottom() + 6.0)
                .min((self.size[1] - mh - 8.0).max(TITLE_H + 2.0));
            let mrect = Rect::from_min_size(
                egui::pos2((more_btn.left() + BTN - mw).max(8.0), top),
                egui::vec2(mw, mh),
            );
            p.rect_filled(mrect, CornerRadius::same(12), menu_bg);
            p.rect_stroke(
                mrect,
                CornerRadius::same(12),
                Stroke::new(1.0, menu_bd),
                StrokeKind::Inside,
            );

            let sep_col = if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 26)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 20)
            };
            let mut action: Option<u16> = None;
            let mut sub_hit: Option<(usize, f32)> = None;
            let mut y = mrect.top() + 6.0;
            for (k, (code, name, val, chk)) in rows.iter().enumerate() {
                if *code == 1 {
                    p.line_segment(
                        [
                            egui::pos2(mrect.left() + 10.0, y + 4.5),
                            egui::pos2(mrect.right() - 10.0, y + 4.5),
                        ],
                        Stroke::new(1.0, sep_col),
                    );
                    y += 9.0;
                    continue;
                }
                let r = Rect::from_min_size(
                    egui::pos2(mrect.left() + 6.0, y),
                    egui::vec2(mw - 12.0, row_h - 2.0),
                );
                let resp = ui.interact(r, Id::new(("mrow", k)), Sense::click());
                if resp.hovered() {
                    p.rect_filled(r, CornerRadius::same(8), m_hover);
                }
                if *chk {
                    let cx = r.left() + 13.0;
                    let cy = r.center().y;
                    p.line_segment(
                        [egui::pos2(cx - 4.0, cy), egui::pos2(cx - 1.0, cy + 3.0)],
                        Stroke::new(1.5, c.accent),
                    );
                    p.line_segment(
                        [egui::pos2(cx - 1.0, cy + 3.0), egui::pos2(cx + 5.0, cy - 4.0)],
                        Stroke::new(1.5, c.accent),
                    );
                }
                p.text(
                    egui::pos2(r.left() + 24.0, r.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::new(12.5, FontFamily::Proportional),
                    c.text,
                );
                if !val.is_empty() {
                    p.text(
                        egui::pos2(r.right() - 16.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        val,
                        FontId::new(12.0, FontFamily::Proportional),
                        c.sub,
                    );
                }
                if *code >= 10 {
                    let ax = r.right() - 9.0;
                    let ay = r.center().y;
                    p.line_segment(
                        [egui::pos2(ax - 2.0, ay - 4.0), egui::pos2(ax + 2.0, ay)],
                        Stroke::new(1.2, c.sub),
                    );
                    p.line_segment(
                        [egui::pos2(ax + 2.0, ay), egui::pos2(ax - 2.0, ay + 4.0)],
                        Stroke::new(1.2, c.sub),
                    );
                    if resp.hovered() {
                        sub_hit = Some(((*code - 10) as usize, r.top() - 5.0));
                        self.sub_row = Some(r);
                    }
                }
                if resp.clicked() {
                    action = Some(*code);
                }
                y += row_h;
            }
            if let Some((si, sy)) = sub_hit {
                self.submenu = Some(si);
                self.sub_y = sy;
            }
            // 「自定义」输入框的矩形先算出来：它也算「菜单的一部分」，
            // 鼠标从子菜单挪到输入框的这段路上不能把菜单/子菜单收掉
            let grid_box: Option<Rect> = if self.grid_edit {
                Some(grid_box_rect(self.sub_row.unwrap_or(mrect), panel))
            } else {
                None
            };
            // 子菜单
            let mut sub_rect: Option<Rect> = None;
            if let Some(si) = self.submenu {
                let items = sub_items(si, &self.cfg);
                if !items.is_empty() {
                    let sw = 170.0;
                    let sh = 12.0 + items.len() as f32 * 30.0;
                    let sx = if mrect.right() + sw + 4.0 <= panel.width() - 4.0 {
                        mrect.right() + 2.0
                    } else {
                        (mrect.left() - sw - 2.0).max(4.0)
                    };
                    let sy0 = self.sub_y.min(panel.height() - sh - 6.0).max(4.0);
                    let sr = Rect::from_min_size(egui::pos2(sx, sy0), egui::vec2(sw, sh));
                    sub_rect = Some(sr);
                    p.rect_filled(sr, CornerRadius::same(12), menu_bg);
                    p.rect_stroke(
                        sr,
                        CornerRadius::same(12),
                        Stroke::new(1.0, menu_bd),
                        StrokeKind::Inside,
                    );
                    let mut hit: Option<usize> = None;
                    for (i, (label, on)) in items.iter().enumerate() {
                        let ir = Rect::from_min_size(
                            egui::pos2(sr.left() + 6.0, sr.top() + 6.0 + i as f32 * 30.0),
                            egui::vec2(sw - 12.0, 28.0),
                        );
                        let resp = ui.interact(ir, Id::new(("srow", si, i)), Sense::click());
                        if resp.hovered() {
                            p.rect_filled(ir, CornerRadius::same(8), m_hover);
                        }
                        p.text(
                            egui::pos2(ir.left() + 10.0, ir.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::new(12.5, FontFamily::Proportional),
                            if *on { c.accent } else { c.text },
                        );
                        if *on {
                            let cx = ir.right() - 12.0;
                            let cy = ir.center().y;
                            p.line_segment(
                                [egui::pos2(cx - 4.0, cy), egui::pos2(cx - 1.0, cy + 3.0)],
                                Stroke::new(1.5, c.accent),
                            );
                            p.line_segment(
                                [egui::pos2(cx - 1.0, cy + 3.0), egui::pos2(cx + 5.0, cy - 4.0)],
                                Stroke::new(1.5, c.accent),
                            );
                        }
                        if resp.clicked() {
                            hit = Some(i);
                        }
                    }
                    if let Some(i) = hit {
                        self.apply_sub(si, i);
                        // 「自定义…」要点开输入框，菜单和子菜单都得留着
                        if self.grid_edit {
                            self.submenu = Some(si);
                        } else {
                            self.menu_open = false;
                            self.submenu = None;
                        }
                    } else {
                        // 鼠标既不在子菜单、也不在打开它的那一行（含中间过渡带）上，
                        // 就把子菜单收起来。过渡带用"父行 + 子菜单"的外接矩形，
                        // 左右两侧开子菜单、以及中间那几像素空隙都能走过去
                        let pos = ctx.input(|i| i.pointer.hover_pos());
                        let keep = match pos {
                            Some(pp) => {
                                let in_sub = sr.expand(3.0).contains(pp);
                                // 输入框也算菜单的一部分：从子菜单挪过去不能收
                                let in_box = grid_box
                                    .map(|r| r.expand(3.0).contains(pp))
                                    .unwrap_or(false);
                                let in_gap = self
                                    .sub_row
                                    .map(|pr| {
                                        let hull = Rect::from_min_max(
                                            egui::pos2(
                                                pr.left().min(sr.left()) - 4.0,
                                                pr.top().min(sr.top()) - 4.0,
                                            ),
                                            egui::pos2(
                                                pr.right().max(sr.right()) + 4.0,
                                                pr.bottom().max(sr.bottom()) + 4.0,
                                            ),
                                        );
                                        hull.contains(pp)
                                    })
                                    .unwrap_or(false);
                                in_sub || in_gap || in_box
                            }
                            None => false,
                        };
                        // 正在填自定义输入框时，子菜单一直留着（不然鼠标一离开就没了）
                        if !keep && !self.grid_edit && std::env::var("LC_SUB").is_err() {
                            self.submenu = None;
                        }
                    }
                }
            }

            // ---------- 「菜单显示 → 自定义…」的输入框 ----------
            let grid_rect = grid_box;
            if let Some(gr) = grid_box {
                let gw = gr.width();
                p.rect_filled(gr, CornerRadius::same(12), menu_bg);
                p.rect_stroke(
                    gr,
                    CornerRadius::same(12),
                    Stroke::new(1.0, menu_bd),
                    StrokeKind::Inside,
                );
                p.text(
                    egui::pos2(gr.left() + 12.0, gr.top() + 16.0),
                    Align2::LEFT_CENTER,
                    "菜单显示（列 × 行）",
                    FontId::new(11.5, FontFamily::Proportional),
                    c.sub,
                );
                let fr = Rect::from_min_size(
                    egui::pos2(gr.left() + 12.0, gr.top() + 28.0),
                    egui::vec2(gw - 24.0, 26.0),
                );
                p.rect_filled(fr, CornerRadius::same(7), c.field);
                p.rect_stroke(
                    fr,
                    CornerRadius::same(7),
                    Stroke::new(1.0, c.line),
                    StrokeKind::Inside,
                );
                let edit = TextEdit::singleline(&mut self.grid_input)
                    .frame(egui::Frame::NONE)
                    .text_color(c.text)
                    .hint_text(RichText::new("如 7×5").color(c.sub))
                    .font(FontId::new(12.5, FontFamily::Proportional));
                let inner = Rect::from_min_max(
                    egui::pos2(fr.left() + 8.0, fr.top() + 4.0),
                    egui::pos2(fr.right() - 6.0, fr.bottom() - 4.0),
                );
                let resp = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        ui.put(inner, edit)
                    })
                    .inner;
                if self.focus_grid {
                    resp.request_focus();
                    self.focus_grid = false;
                }
                let okr = Rect::from_min_size(
                    egui::pos2(gr.right() - 12.0 - 56.0, gr.bottom() - 30.0),
                    egui::vec2(56.0, 22.0),
                );
                let cnr = Rect::from_min_size(
                    egui::pos2(okr.left() - 6.0 - 44.0, gr.bottom() - 30.0),
                    egui::vec2(44.0, 22.0),
                );
                let ok = ui.interact(okr, Id::new("grid_ok"), Sense::click());
                let cn = ui.interact(cnr, Id::new("grid_cn"), Sense::click());
                p.rect_filled(okr, CornerRadius::same(7), c.accent);
                p.text(
                    okr.center(),
                    Align2::CENTER_CENTER,
                    "确定",
                    FontId::new(12.0, FontFamily::Proportional),
                    Color32::WHITE,
                );
                if cn.hovered() {
                    p.rect_filled(cnr, CornerRadius::same(7), m_hover);
                }
                p.text(
                    cnr.center(),
                    Align2::CENTER_CENTER,
                    "取消",
                    FontId::new(12.0, FontFamily::Proportional),
                    c.text,
                );
                let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
                if ok.clicked() || enter {
                    if let Some((gc, grow)) = parse_grid(&self.grid_input) {
                        self.cfg.gcols = gc;
                        self.cfg.grows = grow;
                        self.fit_to_grid();
                        self.cfg.save();
                        self.scroll = 0.0;
                    }
                    self.grid_edit = false;
                    self.menu_open = false;
                    self.submenu = None;
                } else if cn.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.grid_edit = false;
                    self.menu_open = false;
                    self.submenu = None;
                }
            }

            if let Some(code) = action {
                match code {
                    0 => {
                        // 手动再查一次更新（平时启动就自动查，不用点）
                        update::check(true);
                        self.menu_open = false;
                        self.submenu = None;
                    }
                    2 => self.cfg.edge_hide = !self.cfg.edge_hide,
                    3 => {
                        self.cfg.topmost = !self.cfg.topmost;
                        if let Some(h) = self.hwnd {
                            win::set_topmost(
                                windows::Win32::Foundation::HWND(h as *mut _),
                                self.want_topmost(),
                            );
                        }
                    }
                    4 => {
                        self.cfg.autostart = !self.cfg.autostart;
                        win::set_autostart(self.cfg.autostart);
                    }
                    5 => {
                        self.cfg.tray = !self.cfg.tray;
                        tray::set_visible(self.cfg.tray);
                    }
                    6 => self.cfg.sys_first = !self.cfg.sys_first,
                    7 => {
                        self.menu_open = false;
                        self.submenu = None;
                        self.toggle_collapse();
                    }
                    8 => {
                        self.cfg.save();
                        tray::remove();
                        mark_quit();
                        // 直接退，别指望窗口关闭消息一定能走完（曾经出现点了没反应）
                        std::process::exit(guard::EXIT_QUIT);
                    }
                    _ => {}
                }
                self.cfg.save();
            }

            if ctx.input(|i| i.pointer.primary_clicked()) {
                if let Some(pos) = pointer {
                    let in_sub = sub_rect.map(|r| r.contains(pos)).unwrap_or(false)
                        || grid_rect.map(|r| r.contains(pos)).unwrap_or(false);
                    if !mrect.contains(pos) && !more_btn.contains(pos) && !in_sub {
                        self.menu_open = false;
                        self.submenu = None;
                    }
                }
            }
        } else if self.view_menu {
            self.submenu = None;
            if ctx.input(|i| i.pointer.primary_clicked()) {
                if let Some(pos) = pointer {
                    if !view_btn.contains(pos) && pos.y > view_btn.bottom() + 4.0 {
                        self.view_menu = false;
                    }
                }
            }
        }

        // ---------- 图标右键菜单 ----------
        if let Some(st) = self.ctx {
            let l = self.list();
            let idx = st.idx.min(l.len().saturating_sub(1));
            let name = l[idx].name.clone();
            let pinned = self.cfg.pins.iter().any(|n| n == &name);
            let mut items: Vec<(u16, String, bool)> = vec![
                (1, "打开".to_string(), false),
                (
                    2,
                    if pinned {
                        "从胶囊中移除".to_string()
                    } else {
                        "添加到胶囊".to_string()
                    },
                    false,
                ),
                (3, "打开所在位置".to_string(), false),
                (4, "多选添加到胶囊…".to_string(), false),
            ];
            if !self.sel.is_empty() {
                items.insert(
                    0,
                    (
                        5,
                        format!("把已选的 {} 个添加到胶囊", self.sel.len()),
                        false,
                    ),
                );
            }
            let cw = 156.0;
            let ch = 12.0 + items.len() as f32 * 30.0;
            let mw = cw;
            let x = st.pos.x.min(panel.width() - mw - 6.0).max(6.0);
            let y = st.pos.y.min(panel.height() - ch - 6.0).max(6.0);
            let mrect = Rect::from_min_size(egui::pos2(x, y), egui::vec2(mw, ch));
            p.rect_filled(mrect, CornerRadius::same(10), menu_bg);
            p.rect_stroke(
                mrect,
                CornerRadius::same(10),
                Stroke::new(1.0, menu_bd),
                StrokeKind::Inside,
            );
            let mut act: Option<u16> = None;
            for (k, (code, label, disabled)) in items.iter().enumerate() {
                let r = Rect::from_min_size(
                    egui::pos2(mrect.left() + 5.0, mrect.top() + 6.0 + k as f32 * 30.0),
                    egui::vec2(mw - 10.0, 28.0),
                );
                let hot = pointer.map(|q| r.contains(q)).unwrap_or(false) && !*disabled;
                if hot {
                    p.rect_filled(r, CornerRadius::same(7), m_hover);
                }
                p.text(
                    egui::pos2(r.left() + 10.0, r.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::new(12.5, FontFamily::Proportional),
                    if *disabled { c.sub } else { c.text },
                );
                if hot && clicked {
                    act = Some(*code);
                }
            }
            if let Some(code) = act {
                match code {
                    1 => self.launch(idx),
                    2 => {                        self.toggle_pin(&name);
                        let on = self.cfg.pins.iter().any(|n| n == &name);
                        self.toast = Some((
                            if on {
                                format!("已添加到胶囊：{}", name)
                            } else {
                                format!("已从胶囊移除：{}", name)
                            },
                            std::time::Instant::now(),
                        ));
                    }
                    3 => {
                        if let Some(p) = l[idx].path.parent() {
                            win::launch(&PathBuf::from(p));
                        }
                    }
                    4 => {
                        // 进入多选，先把刚点的这个勾上
                        self.multi = true;
                        self.sel.clear();
                        self.sel.push(name.clone());
                        self.toast = Some((
                            format!("多选模式：再点其它图标勾选，共 {} 个", self.sel.len()),
                            std::time::Instant::now(),
                        ));
                    }
                    5 => self.add_selected_to_capsule(),
                    _ => {}
                }
                self.ctx = None;
                self.hover = None;
                ctx.request_repaint();
            } else if clicked && !pointer.map(|q| mrect.contains(q)).unwrap_or(false) {
                self.ctx = None;
            } else if ctx.input(|i| {
                i.key_pressed(egui::Key::Escape) || i.pointer.secondary_clicked()
            }) && !pointer.map(|q| mrect.contains(q)).unwrap_or(false)
            {
                self.ctx = None;
            }
        }

        // ---------- 窗口按钮动作 ----------
        if let Some(k) = win_btn {
            if let Some(h) = self.hwnd {
                let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                match k {
                    0 => {
                        // 最小化 → 收进通知区域（真正退出走菜单「退出」或托盘右键）
                        if !self.cfg.tray {
                            self.cfg.tray = true;
                            tray::set_visible(true);
                        }
                        self.menu_open = false;
                        self.submenu = None;
                        // 最大化状态下的尺寸不能写进配置，否则下次启动会变成整屏
                        if self.zoom_back.is_none() {
                            self.cfg.x = self.rect_snapshot.0;
                            self.cfg.y = self.rect_snapshot.1;
                            self.cfg.w = self.rect_snapshot.2;
                            self.cfg.h = self.rect_snapshot.3;
                        }
                        self.cfg.save();
                        win::hide(hwnd);
                    }
                    2 => {
                        // 关闭 → 收起到屏幕边缘那条（不是藏进通知区域）
                        self.menu_open = false;
                        self.submenu = None;
                        if self.cfg.style == "dock" && self.dock_panel {
                            // 从胶囊条展开的面板：✕ 收回胶囊条（尺寸改动交给下一帧开头）
                            self.want_panel = Some(false);
                            ctx.request_repaint();
                            return;
                        }
                        if self.zoom_back.is_none() {
                            self.cfg.x = self.rect_snapshot.0;
                            self.cfg.y = self.rect_snapshot.1;
                            self.cfg.w = self.rect_snapshot.2;
                            self.cfg.h = self.rect_snapshot.3;
                        }
                        if !self.cfg.edge_hide {
                            self.cfg.edge_hide = true;
                        }
                        self.cfg.save();
                        if self.collapsed == 0 {
                            self.toggle_collapse();
                        }
                    }
                    1 => {
                        if self.is_dock() {
                            // 胶囊条弹出的面板：最大化/还原只改面板那一块，胶囊原地不动
                            self.dock_toggle_max();
                        } else if self.zoom_back.is_some() {
                            let s = self.zoom_back.take().unwrap();
                            self.size = s;
                            win::restore(hwnd);
                        } else {
                            self.zoom_back = Some(self.size);
                            let (wl, wt, wr, wb) = win::work_area_of(hwnd);
                            self.size = [(wr - wl) as f32, (wb - wt) as f32];
                            win::maximize(hwnd);
                        }
                    }
                    _ => {}
                }
            }
        }

        // 胶囊条点开的面板是叠在胶囊上面的：面板画完，再把那条胶囊补在它下面
        if self.dock_stack() {
            let y0 = self.size[1] + DOCK_GAP as f32;
            self.dock_ui(ui, ctx, dark, c, y0);
        }

        // ---------- 窗口位置记忆 / 贴边收起 ----------
        self.housekeeping(ctx);
    }

}

impl Launcher {
    /// 窗口位置记忆 / 贴边收起 / 拖出屏幕回夹（两种样式共用）
    fn housekeeping(&mut self, ctx: &egui::Context) {
        if std::env::var("LC_DEBUG").is_ok() {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Some(h) = self.hwnd {
                let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                let r = win::get_rect(hwnd).unwrap_or((-1, -1, -1, -1));
                let c = win::cursor_pos();
                let s = format!(
                    "frame={} rect={:?} cur={:?} col={} vis={} zoom={} drag={} panel={} seen={} cool_ms={} outside={:?}\n",
                    n,
                    r,
                    c,
                    self.collapsed,
                    win::is_visible(hwnd),
                    self.zoom_back.is_some(),
                    self.drag_off.is_some(),
                    self.dock_panel,
                    self.panel_seen_inside,
                    self.expanded_at.map(|t| t.elapsed().as_millis()).unwrap_or(0),
                    self.outside_since.map(|t| t.elapsed().as_millis())
                );
                let _ = std::fs::write(r"C:\Users\MS\AppData\Local\Temp\lc\dbg.txt", s);
            }
        }
        // 拖动没收尾（在窗口外松手、消息丢了）会把 drag_off 一直挂着，
        // 挂着的时候面板不收、胶囊也不动，看起来就是「卡住了收不回去」
        if self.drag_off.is_some() && !win::lbutton_down() {
            self.drag_off = None;
            self.drag_from = None;
            win::release_capture();
        }
        if let Some(h) = self.hwnd {
            let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
            let visible = win::is_visible(hwnd);
            if let Some((x, y, w, hh)) = win::get_rect(hwnd) {
                if visible && (x, y, w, hh) != self.rect_snapshot && self.collapsed == 0 {
                    self.rect_snapshot = (x, y, w, hh);
                    // 胶囊条的窗口恒定含「面板那一块」，self.size 只留面板那一块
                    self.size = [
                        w as f32,
                        if self.is_dock() {
                            self.cfg.h as f32
                        } else {
                            hh as f32
                        },
                    ];
                    self.dirty_at = Some(std::time::Instant::now());
                }
                // 一直在记着胶囊本体自己的位置（窗口底边居中那条），从面板收回来时用它复位
                if visible && self.is_dock() && self.collapsed == 0 {
                    let (dw, _) = self.dock_size();
                    self.dock_pos = Some((x + (w - dw) / 2, y + hh - DOCK_H, dw, DOCK_H));
                }
            }
            if let Some(t) = self.dirty_at {
                if t.elapsed().as_millis() > 600 && self.last_save.elapsed().as_millis() > 600 {
                    let (x, y, w, hh) = self.rect_snapshot;
                    // 胶囊条状态下窗口尺寸是「面板+胶囊」的，不能覆盖掉面板自己的宽高；
                    // 只把胶囊本体的位置记下来，下次启动还在原地
                    if self.is_dock() {
                        if let Some((bx, by, _, _)) = self.dock_pos {
                            self.cfg.x = bx;
                            self.cfg.y = by;
                        }
                    } else {
                        self.cfg.x = x;
                        self.cfg.y = y;
                        self.cfg.w = w;
                        self.cfg.h = hh;
                    }
                    self.cfg.save();
                    self.last_save = std::time::Instant::now();
                    self.dirty_at = None;
                }
            }
            // 不能拖出屏幕：展开状态下把窗口夹回工作区
            if visible && self.collapsed == 0 && self.zoom_back.is_none() {
                if let Some((x, y, w, hh)) = win::get_rect(hwnd) {
                    let (wl, wt, wr, wb) = win::work_area_of(hwnd);
                    let cx = x.clamp(wl, (wr - w).max(wl));
                    let cy = y.clamp(wt, (wb - hh).max(wt));
                    if cx != x || cy != y {
                        win::move_to(hwnd, cx, cy);
                        self.rect_snapshot = (cx, cy, w, hh);
                    }
                }
            }

            // 胶囊条点出来的完整面板：鼠标移开就自己缩回胶囊条。
            // 不能把这块面板当普通窗口去做「贴边收起」——那样会把它压成一条把手，
            // 然后鼠标正好落在把手上又展开，面板在中间反复弹，位置就乱了
            if self.is_dock() && self.dock_panel && self.collapsed == 0 && visible {
                if let Some((x, y, w, hh)) = win::get_rect(hwnd) {
                    let cur = win::cursor_pos();
                    // 窗口恒定是「面板 + 胶囊」的叠放尺寸，鼠标在透明区里也算走开；
                    // 只认面板那一块和下面那条胶囊本体
                    let (dw, _) = self.dock_size();
                    let in_panel = cur.0 >= x
                        && cur.0 < x + w
                        && cur.1 >= y
                        && cur.1 < y + self.cfg.h;
                    let cy0 = y + hh - DOCK_H;
                    let cx0 = x + (w - dw) / 2;
                    let in_caps = cur.0 >= cx0
                        && cur.0 < cx0 + dw
                        && cur.1 >= cy0
                        && cur.1 < cy0 + DOCK_H;
                    let inside = in_panel || in_caps;
                    if inside {
                        self.panel_seen_inside = true;
                    }
                    // 刚从托盘菜单/胶囊点开的这一下，鼠标还在托盘那边，
                    // 给 900ms 宽限，别刚打开就被判「鼠标走了」立刻收回去；
                    // 从托盘打开的那次鼠标可能压根没进来过，再放宽到 4s 让它有工夫挪过来
                    let el = self
                        .expanded_at
                        .map(|t| t.elapsed().as_millis())
                        .unwrap_or(u128::MAX);
                    let cool = el < 900 || (!self.panel_seen_inside && el < 4000);
                    if !inside && !cool && self.drag_off.is_none()
                        && std::env::var("LC_PANEL").is_err()
                    {
                        // 同样不在这里改尺寸，登记给下一帧开头
                        self.want_panel = Some(false);
                        ctx.request_repaint();
                    }
                    // 【面板不收起的根因】面板开着的时候这个函数在上面就 return 了，
                    // 原来只有「鼠标已经在外面」的那一帧才请求重绘。而鼠标一旦滑出窗口，
                    // 窗口就收不到任何鼠标消息 —— 万一最后一帧正好被 900ms 宽限挡掉
                    //（`cool` 为真），就再也没有下一帧来重新判断，面板于是一直挂着不缩回，
                    // 表现就是「有时候不自动收起来」。所以只要面板还开着，就保持 120ms 轮询。
                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                }
                return;
            }

            // 贴边收起 / 移开鼠标收起 / 靠近露出条展开
            if self.cfg.edge_hide && visible && self.zoom_back.is_none() {
                let cur = win::cursor_pos();
                if let Some((x, y, w, hh)) = win::get_rect(hwnd) {
                    if self.collapsed == 0 {
                        let (wl, wt, wr, wb) = win::work_area_of(hwnd);
                        // 判「鼠标还在不在」用的是**胶囊本体**那一块的坐标，不是整个窗口矩形。
                        // 胶囊条样式的窗口还常驻着上方那一大块透明区（面板/抬图标的地方），
                        // 拿整窗算的话鼠标停在透明区里也会被判成「还在里面」，
                        // 于是明明走开了、胶囊就是不收起。
                        let (bx, by, bw, bh) = if self.is_dock() {
                            let (dw, _) = self.dock_size();
                            (
                                x + ((w - dw) / 2).max(0),
                                y + hh - DOCK_H,
                                dw.min(w),
                                DOCK_H,
                            )
                        } else {
                            (x, y, w, hh)
                        };
                        // 缓冲圈：鼠标只在边缘一两个像素外抖动也算「还在窗口里」，
                        // 再加展开后 400ms 的静默期，避免收起/展开来回跳。
                        // 胶囊条样式上方那条 70px 是「图标抬起来 + 头顶名字」的带子，
                        // 鼠标停在那条带子里也算还在胶囊上，不能算走开
                        let m = 8;
                        let top_pad = if self.is_dock() { 70 } else { 0 };
                        let mut inside = cur.0 >= bx - m
                            && cur.0 < bx + bw + m
                            && cur.1 >= by - top_pad - m
                            && cur.1 < by + bh + m;
                        // 调试用：LC_KEEPOPEN=1 时不自动收起，方便截图看悬停态
                        if std::env::var("LC_KEEPOPEN").is_ok() {
                            inside = true;
                        }
                        // 【「移开鼠标有时不收起」的根源】只要还展开着又开着「移开自动收起」，
                        // 就必须自己保持心跳。鼠标一旦滑出窗口，窗口再也收不到任何鼠标消息，
                        // 靠消息驱动的话这一帧就是最后一帧，"鼠标已经走开"这个判断再也不会执行，
                        // 表现就是胶囊条（或整个面板）一直挂着不缩回去
                        ctx.request_repaint_after(std::time::Duration::from_millis(120));
                        let cool = self
                            .expanded_at
                            .map(|t| t.elapsed().as_millis() < 400)
                            .unwrap_or(false);
                        let touching_top = by <= wt + 2;
                        let touching_left = bx <= wl + 2;
                        let touching_right = bx + bw >= wr - 2;
                        let touching_bottom = by + bh >= wb - 2;
                        // 一半已经跑到工作区外（比如被拖到任务栏底下），也当贴边处理
                        let mostly_out = by >= wb - 2
                            || bx >= wr - 2
                            || by + bh <= wt + 2
                            || bx + bw <= wl + 2;
                        if !inside && !cool && self.drag_off.is_none() && self.pin_drag.is_none() {
                            let flush = touching_top
                                || touching_left
                                || touching_right
                                || touching_bottom
                                || mostly_out;
                            // 不在边上（比如拖到屏幕中间、或者差几点没贴住）时，
                            // 鼠标离开满 800ms 也按最近的那条边收起来，
                            // 否则会出现「一直挂在那、收不回去、看不到把手」
                            let wait = if flush {
                                0
                            } else {
                                let now = std::time::Instant::now();
                                let since = *self.outside_since.get_or_insert(now);
                                if since.elapsed().as_millis() >= 800 {
                                    0
                                } else {
                                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                                    1
                                }
                            };
                            if wait == 0 {
                                self.outside_since = None;
                                let d_top = by - wt;
                                let d_left = bx - wl;
                                let d_right = wr - (bx + bw);
                                let d_bottom = wb - (by + bh);
                                let m2 = d_top.min(d_left).min(d_right).min(d_bottom);
                                let dir = if m2 == d_top {
                                    3
                                } else if m2 == d_left {
                                    1
                                } else if m2 == d_right {
                                    2
                                } else {
                                    4
                                };
                                self.collapse_to(dir);
                            }
                        } else {
                            self.outside_since = None;
                        }
                    } else {
                        let s = STRIP;
                        let (bx, by, bw, bh) = match self.collapsed {
                            1 => (x + w - s, y, s, hh),
                            2 => (x, y, s, hh),
                            4 => (x, y, w, s),
                            _ => (x, y + hh - s, w, s),
                        };
                        if cur.0 >= bx && cur.0 < bx + bw && cur.1 >= by && cur.1 < by + bh {
                            self.expand();
                        }
                    }
                }
            }
        }

        // 静态时不要定时重绘：只有「需要轮询」的状态才约下一次唤醒，
        // 平时靠鼠标/键盘事件驱动，空闲 CPU 归零。
        let mut poll_ms: u64 = 0;
        match update::phase() {
            update::Phase::Checking | update::Phase::Downloading(_) => poll_ms = 400,
            _ => {}
        }
        if self.dirty_at.is_some() {
            // 等 600ms 再写配置，需要醒来一次
            poll_ms = 200;
        }
        if self.toast.is_some() {
            poll_ms = 150;
        }
        // 展开状态下保持一个很低频的轮询：鼠标从窗口里滑出去时窗口收不到任何
        // 鼠标消息，不主动醒一下就会一直不收起
        if self.collapsed == 0 && self.cfg.edge_hide {
            // 展开状态下 150ms 醒一次：鼠标从窗口滑出去时窗口收不到任何消息，\n            // 全靠这个轮询发现「已经离开了」。以前是 300ms，收起来就有一阵子迟钝感。\n            poll_ms = if poll_ms == 0 { 150 } else { poll_ms.min(150) };
        }
        if poll_ms > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(poll_ms));
        }
    }

    /// 胶囊条样式：左侧田字按钮（展开全部应用）+ 右侧最多 5 个固定图标
    /// y0 = 这条胶囊在窗口里的纵向起点（叠在面板下面时由调用方给面板高度）
    fn dock_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, dark: bool, c: Pal, y0: f32) {
        let p = ui.painter().clone();
        // 每帧先清空，只有真的画出抬起的图标/名字时才重新填
        self.hover_reg = None;
        let w = self.size[0];
        // 窗口比胶囊本体高一条 LABEL_H：贴屏幕下半边时这条留在胶囊上方（放应用名），
        // 贴上半边时挪到胶囊下方，保证名字始终朝着屏幕内侧、不会被屏幕边缘切掉。
        // 注意：这里不能用「离工作区底边 ≤12px」来判断——任务栏一改高度/自动隐藏，
        // 工作区底边就对不上窗口底边，判断会翻车，名字行被算到底部，
        // 胶囊只占窗口上面 74px、下面留 20px 透明空带，看着就是「胶囊底部多了一条把手」。
        let glued_bottom = self
            .hwnd
            .and_then(|q| {
                let hw = windows::Win32::Foundation::HWND(q as *mut _);
                let (_, wt, _, wb) = win::work_area_of(hw);
                win::get_rect(hw).map(|(_, y, _, h2)| (y + h2 / 2) >= (wt + wb) / 2)
            })
            .unwrap_or(true);
        // 窗口比胶囊本体高一条 DOCK_POP：贴屏幕下半边时这条留在胶囊上方，
        // 贴上半边时挪到胶囊下方。这条透明区专门给「抬起来的那个图标 + 应用名」用，
        // 图标抬起时画在这层上，可以高出胶囊条本体，不受胶囊条高度限制。
        let glued_bottom = self
            .hwnd
            .and_then(|q| {
                let hw = windows::Win32::Foundation::HWND(q as *mut _);
                let (_, wt, _, wb) = win::work_area_of(hw);
                win::get_rect(hw).map(|(_, y, _, h2)| (y + h2 / 2) >= (wt + wb) / 2)
            })
            .unwrap_or(true);
        // 胶囊条自己在窗口里的纵向起点。dock 样式的窗口尺寸恒定是「面板 + 缝 + 胶囊」
        // 的叠放尺寸，胶囊本体永远贴着窗口底边：开关面板时这个 y0 一个字都不变，
        // 所以胶囊和里面的图标不会有任何位移
        let oy = if self.is_dock() {
            y0
        } else if glued_bottom {
            DOCK_POP as f32
        } else {
            0.0
        };
        let ph = DOCK_H as f32;
        // dock 样式：胶囊条保持自己的宽度（不跟着面板拉长），在窗口里居中摆
        let sw = if self.is_dock() {
            (self.dock_size().0 as f32).min(w)
        } else {
            w
        };
        // 面板正开在胶囊上面时，上面那一片就是面板内容，图标抬起来会糊到面板上，
        // 这种状态只做高亮；面板收起时上面那片是透明的，图标照旧顶出去、名字浮在头顶
        let can_lift = !(self.is_dock() && self.dock_panel);
        let sx0 = ((w - sw) * 0.5).max(0.0);
        // 四边小圆角（以前是 ph/2 的大圆头）
        let r = 10.0;
        let base = if dark {
            Color32::from_rgb(18, 22, 30)
        } else {
            Color32::WHITE
        };
        // 胶囊条用「整块圆角矩形填充」而不是逐行三角网：
        // 三角网没有抗锯齿，两端的圆头会是一格一格的阶梯，看起来粗糙
        let a_mid = (((self.cfg.glass + 0.03).min(0.97) + (self.cfg.glass - 0.08).max(0.10)) / 2.0)
            .clamp(0.05, 1.0);
        // 以前这里还有一块「比胶囊大 3px 的不透明底色板」，用来盖住区域比胶囊多出来的
        // 那一圈像素。现在窗口区域是恒定的，多出来的那几像素每帧都会被清成透明
        // （clear_color 是 alpha=0），根本不会再变成白边/黑板，所以这块板子删掉——
        // 它就是外面那圈黑色四方边框的来源（方角 4 vs 胶囊圆角 10，差出来的角很显眼）。
        p.rect_filled(
            Rect::from_min_size(egui::pos2(sx0, oy), egui::vec2(sw, ph)),
            CornerRadius::same(r as u8),
            Color32::from_rgba_unmultiplied(
                base.r(),
                base.g(),
                base.b(),
                (a_mid * 255.0) as u8,
            ),
        );
        // 只保留一层外框：薄雾层会跟外框错开 1px，看着像套了两个胶囊，去掉
        p.rect_stroke(
            Rect::from_min_size(egui::pos2(sx0, oy), egui::vec2(sw, ph)),
            CornerRadius::same(r as u8),
            Stroke::new(
                1.0,
                if dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 40)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 170)
                },
            ),
            egui::StrokeKind::Inside,
        );

        let pad = 10.0;
        let gap = 10.0;
        // 排版：1 格田字 + m 格图标（一个图标都没有时也留一格，用来放「右键加图标」的淡圈）
        // 以前这里把田字按两格算（slot*2.0），算出来的行宽比胶囊宽，整行被挤到左边，
        // 淡圈也就顶到了胶囊外面
        let nin = self.pinned_idx().len().max(1) as f32;
        let slot = ((sw - pad * 2.0 - gap * nin) / (1.0 + nin)).clamp(30.0, DOCK_SLOT as f32);
        // 图标行在胶囊条里居中（胶囊条比图标行宽时不会全挤在左边）
        let row_w = pad * 2.0 + slot * (1.0 + nin) + gap * nin;
        let rx = sx0 + ((sw - row_w) * 0.5).max(0.0);
        let cy = oy + ph / 2.0;
        let mut ptr = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));
        let mut clicked = ctx.input(|i| i.pointer.primary_clicked());
        let right_clicked = ctx.input(|i| i.pointer.secondary_clicked());
        let start_drag = ctx.input(|i| i.pointer.primary_pressed());

        // 田字按钮
        let grid = Rect::from_min_size(
            egui::pos2(rx + pad, cy - slot / 2.0),
            egui::vec2(slot, slot),
        );
        // 调试用：LC_TAP=<毫秒> 到点模拟一次「真的按了一下田字」——
        // 走的是和真鼠标点击一模一样的代码路径（不挪真光标），
        // 用来抓点击那一瞬间的逐帧画面
        {
            use std::sync::OnceLock;
            static T0: OnceLock<std::time::Instant> = OnceLock::new();
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if let Ok(v) = std::env::var("LC_TAP") {
                let t0 = *T0.get_or_init(std::time::Instant::now);
                if let Ok(ms) = v.trim().parse::<u128>() {
                    if !DONE.load(std::sync::atomic::Ordering::Relaxed)
                        && t0.elapsed().as_millis() >= ms
                    {
                        DONE.store(true, std::sync::atomic::Ordering::Relaxed);
                        ptr = Some(grid.center());
                        clicked = true;
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(10));
            }
        }
        let ghot = ptr.map(|q| grid.contains(q)).unwrap_or(false);
        if ghot {
            p.rect_filled(grid, CornerRadius::same(13), c.hover);
        }
        // 3x3 圆点组成的「田」
        for gy in 0..3 {
            for gx in 0..3 {
                let dot = egui::pos2(
                    grid.center().x - 8.0 + gx as f32 * 8.0,
                    grid.center().y - 8.0 + gy as f32 * 8.0,
                );
                p.circle_filled(dot, 2.0, c.text);
            }
        }
        if clicked && ghot && self.drag_off.is_none() {
            // 「田」字当开关用：再点一下就收回胶囊条。
            // 连点时窗口一涨一缩最容易花屏，所以 260ms 内的重复点击直接丢掉；
            // 真正的开关动作登记到 want_panel，下一帧开头再改尺寸
            let cool = self
                .dock_switch_at
                .map(|t| t.elapsed().as_millis() < 260)
                .unwrap_or(false);
            if !cool {
                self.dock_switch_at = Some(std::time::Instant::now());
                self.want_panel = Some(!self.dock_panel);
                self.menu_open = false;
                self.submenu = None;
                ctx.request_repaint();
            }
            // 这里绝对不能 return：一帧不画后面那些固定图标，屏幕上就是「田右边那几个
            // 图标突然缺一帧又回来」，点一次抖一下。开关只改状态，画的东西一帧都不能少
        }
        // 固定图标
        let pinned = self.pinned_idx();
        let cell_of = |k: usize| -> Rect {
            let x = rx + pad + slot + gap + k as f32 * (slot + gap);
            Rect::from_min_size(egui::pos2(x, cy - slot / 2.0), egui::vec2(slot, slot))
        };

        // ---------- 拖动：只有按在空白处才拖，按图标不动窗口 ----------
        let ldown = ctx.input(|i| i.pointer.primary_down());

        let hwnd = self
            .hwnd
            .map(|h| windows::Win32::Foundation::HWND(h as *mut _));
        if start_drag && self.drag_off.is_none() {
            if let Some(q) = ptr {
                let on_icon = (0..pinned.len()).any(|k| cell_of(k).contains(q));
                // 先把「按在哪」判断清楚（interact_pos，按下那一帧也有值），
                // 按在田字或图标上就不算拖动，避免点一下就把胶囊条挪几个像素
                // 叠在面板下面时不去搬窗口（搬动会把面板一起拖走，说不清拖的是哪个）
                // 叠在面板上面时不去搬窗口（搬动会把面板一起拖走，说不清拖的是哪个）；
                // 另外只认胶囊本体那一条上的空白，上面那一大片透明区不参与拖动
                let in_band = q.y >= oy - 2.0 && q.y <= oy + ph + 2.0;
                let blank = !ghot && !on_icon && !grid.contains(q) && !self.dock_panel && in_band;
                if blank {
                    if let (Some(h), Some((x, y, _, _))) = (hwnd, hwnd.and_then(win::get_rect)) {
                        let (cx, cy) = win::cursor_pos();
                        self.drag_off = Some((cx - x, cy - y));
                        self.drag_from = Some((cx, cy));
                        win::set_capture(h);
                    }
                }
            }
        }
        if let Some((ox, oy)) = self.drag_off {
            if ldown {
                let (cx, cy) = win::cursor_pos();
                // 手抖 1~2 像素不算拖动，超过 3 像素才真的开始搬窗口
                let far = match self.drag_from {
                    Some((fx, fy)) => (cx - fx).abs().max((cy - fy).abs()) > 3,
                    None => true,
                };
                if far {
                    self.drag_from = None;
                    if let Some(h) = hwnd {
                        win::move_to(h, cx - ox, cy - oy);
                        if let Some((x, y, w2, h2)) = win::get_rect(h) {
                            self.rect_snapshot = (x, y, w2, h2);
                        }
                    }
                    ctx.request_repaint();
                }
            } else {
                self.drag_off = None;
                self.drag_from = None;
                win::release_capture();
                if let Some(h) = hwnd {
                    // 松手后先把胶囊夹回工作区，别让它半个身子压在任务栏下面
                    let (wl, wt, wr, wb) = win::work_area_of(h);
                    if let Some((x, y, w2, h2)) = win::get_rect(h) {
                        let cx = x.clamp(wl, (wr - w2).max(wl));
                        let cy = y.clamp(wt, (wb - h2).max(wt));
                        if cx != x || cy != y {
                            win::move_to(h, cx, cy);
                        }
                        self.rect_snapshot = (cx, cy, w2, h2);
                        let (dw, _) = self.dock_size();
                        let body = (cx + (w2 - dw) / 2, cy + h2 - DOCK_H, dw, DOCK_H);
                        self.dock_pos = Some(body);
                        self.cfg.x = body.0;
                        self.cfg.y = body.1;
                        self.cfg.save();
                    }
                }
                ctx.request_repaint();
            }
        }

        // ---------- 按住图标本体拖动排序（和「按住空白处搬窗口」互不影响） ----------
        let pin_names: Vec<String> = pinned
            .iter()
            .map(|(s, i)| {
                if *s {
                    self.sys[*i].name.clone()
                } else {
                    self.mine[*i].name.clone()
                }
            })
            .collect();
        if let Some(q) = ptr {
            if ctx.input(|i| i.pointer.primary_pressed())
                && !ghot
                && self.pin_drag.is_none()
                && self.drag_off.is_none()
            {
                if let Some(k) = (0..pinned.len()).find(|k| cell_of(*k).contains(q)) {
                    self.pin_drag = Some(k);
                    self.pin_drag_to = k;
                    self.pin_drag_grab = q.x - cell_of(k).left();
                    self.pin_drag_x = q.x;
                    self.pin_drag_moved = false;
                }
            }
        }
        if let Some(k0) = self.pin_drag {
            // 拖到窗口外面再松手时窗口收不到 mouse-up，用真实按键状态兜底
            if ldown && win::lbutton_down() {
                if let Some(q) = ptr {
                    self.pin_drag_x = q.x;
                    if (q.x - (cell_of(k0).left() + self.pin_drag_grab)).abs() > 3.0 {
                        self.pin_drag_moved = true;
                    }
                    // 光标落在哪一格附近就插到哪一格
                    let mut to = k0;
                    for k in 0..pinned.len() {
                        let c = cell_of(k);
                        if q.x >= c.left() - (slot + gap) * 0.5 && q.x <= c.right() + (slot + gap) * 0.5
                        {
                            to = k;
                        }
                    }
                    self.pin_drag_to = to;
                }
                ctx.request_repaint();
            } else {
                if self.pin_drag_moved {
                    let from = k0.min(pin_names.len().saturating_sub(1));
                    let to = self.pin_drag_to.min(pin_names.len().saturating_sub(1));
                    if from != to && !pin_names.is_empty() {
                        let fname = pin_names[from].clone();
                        let tname = pin_names[to].clone();
                        let fi = self.cfg.pins.iter().position(|n| n == &fname);
                        let ti = self.cfg.pins.iter().position(|n| n == &tname);
                        if let (Some(fi), Some(ti)) = (fi, ti) {
                            let moved = self.cfg.pins.remove(fi);
                            self.cfg.pins.insert(ti, moved);
                            self.cfg.save();
                        }
                    }
                }
                self.pin_drag = None;
                // pin_drag_moved 先留着：同一帧的「松手」可能被当成一次点击，
                // 得靠它把那次误启动挡掉（本帧末尾再清）
                ctx.request_repaint();
            }
        }

        // 调试用：LC_PDRAG=3,220,5 假装正在把第 3 格拖到 x=220 / 第 5 格位置
        if let Ok(v) = std::env::var("LC_PDRAG") {
            let p: Vec<f32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            if !p.is_empty() {
                self.pin_drag = Some(p[0] as usize);
                self.pin_drag_moved = true;
                if p.len() >= 2 {
                    self.pin_drag_x = p[1];
                }
                if p.len() >= 3 {
                    self.pin_drag_to = p[2] as usize;
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        // 悬停槽位 + 弹簧放大动画（苹果 Dock 那种抬起来的效果）
        let mut hot_slot: Option<usize> = if ghot { Some(0) } else { None };
        if hot_slot.is_none() {
            if let Some(q) = ptr {
                for k in 0..pinned.len() {
                    if cell_of(k).contains(q) {
                        hot_slot = Some(k + 1);
                        break;
                    }
                }
            }
        }
        // 调试用：设了 LC_HOT=<槽位> 就假装鼠标停在那格（不挪真光标也能截图看抬起/名字效果）
        if let Ok(v) = std::env::var("LC_HOT") {
            if let Ok(k) = v.trim().parse::<usize>() {
                hot_slot = Some(k.min(pinned.len()));
            }
        }
        // 调试用：LC_HOTCYCLE=<ms> 每隔 ms 自动换一个悬停槽位，用来看换格时的区域抖动
        if let Ok(v) = std::env::var("LC_HOTCYCLE") {
            let ms: u128 = v.trim().parse().unwrap_or(450).max(60);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            if !pinned.is_empty() {
                hot_slot = Some(((now / ms) as usize) % pinned.len());
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        self.dock_hot = hot_slot;
        // 每格一个独立弹簧：鼠标换格时前一格自己缩回去、后一格自己长起来，
        // 是连续的推移而不是瞬间切换（之前那样是「一帧到位」，所以显得生硬）
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.033);
        let mut busy = false;
        let nslots = pinned.len() + 1;
        if self.dock_s.len() < nslots {
            self.dock_s.resize(nslots, 0.0);
            self.dock_v.resize(nslots, 0.0);
        }
        for s in 0..nslots {
            // 只让鼠标所在的那个图标起落，旁边的图标一律不动（否则会跟着抖）
            let target = if hot_slot == Some(s) { 1.0 } else { 0.0 };
            let mut x = self.dock_s[s];
            let mut v = self.dock_v[s];
            let acc = (target - x) * 190.0 - v * 21.0;
            v += acc * dt;
            x += v * dt;
            if !x.is_finite() {
                x = 0.0;
                v = 0.0;
            }
            if x < -0.10 {
                x = -0.10;
                v *= 0.4;
            }
            if x > 1.10 {
                x = 1.10;
                v *= 0.4;
            }
            self.dock_s[s] = x;
            self.dock_v[s] = v;
            if (target - x).abs() > 0.003 || v.abs() > 0.02 {
                busy = true;
            }
        }
        if busy {
            ctx.request_repaint();
        }

        let mut drawn_n = 0usize;
        // 「抬起来的那个图标 + 名字」这一块真正画了东西的矩形，最后交给窗口区域用
        let mut hover_reg: Option<Rect> = None;
        for (k, (is_sys, idx)) in pinned.iter().enumerate() {
            // 正在被拖的那个不画在原来的格子里，改为跟着鼠标画在最上层
            if self.pin_drag == Some(k) && self.pin_drag_moved {
                continue;
            }
            drawn_n += 1;
            // 拖动时把「将要落到的格子」圈出来
            if self.pin_drag.is_some()
                && self.pin_drag_moved
                && self.pin_drag_to == k
                && self.pin_drag_to != self.pin_drag.unwrap_or(0)
            {
                p.rect_stroke(
                    cell_of(k).expand(1.0),
                    CornerRadius::same(13),
                    Stroke::new(1.6, Color32::from_rgb(72, 140, 255)),
                    StrokeKind::Inside,
                );
            }
            let cell = cell_of(k);
            let hot = ptr.map(|q| cell.contains(q)).unwrap_or(false);
            let f = self.dock_s[k + 1].clamp(0.0, 1.06);
            if hot {
                p.rect_filled(cell, CornerRadius::same(8), c.hover);
            }
            let ent = if *is_sys { &self.sys[*idx] } else { &self.mine[*idx] };
            // 抬起幅度加大：图标要明显顶出胶囊条上沿，画在外侧那条透明弹层上。
            // 叠在面板下面时没有那条透明弹层，硬抬会把图标和名字糊到面板内容上，
            // 所以这种状态下只做高亮，不做抬起
            let (scale, lift) = if can_lift {
                // 抬起来 + 放大：图标顶出胶囊上沿，名字浮在头顶（纯文字，不加底板）
                (1.0 + 0.50 * f, 13.0 * f)
            } else {
                (1.0, 0.0)
            };
            let irect = Rect::from_center_size(
                egui::pos2(cell.center().x, cy - 1.0 - lift),
                egui::vec2(42.0 * scale, 42.0 * scale),
            );
            // 抬起来的那一个加一层柔和投影，看起来是浮在胶囊上面
            if f > 0.02 {
                for k2 in 0..3 {
                    let e = 1.0 + k2 as f32 * 1.6;
                    p.rect_filled(
                        irect.translate(egui::vec2(0.0, 2.0 + k2 as f32)).expand(e * 0.6),
                        CornerRadius::same((10.0 + e) as u8),
                        Color32::from_rgba_unmultiplied(0, 0, 0, (16.0 * f) as u8),
                    );
                }
            }
            let name = ent.name.clone();
            if let Some(t) = &ent.tex {
                p.image(
                    t.id(),
                    irect,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }            // 抬起来的那一个，名字浮在图标头顶上（纯文字，不加任何底板/外框）。
            // 窗口区域只圈「图标 + 名字」这一小块；上面那一大片透明区从窗口里挖掉。
            // 前提是 DWM 走逐像素透明（win::no_blur_frost 已经把整窗背景模糊关掉），
            // 这样小块里没画到的像素显示的就是桌面原样，不会再被糊成一块白。
            if f > 0.05 && can_lift {
                let a = (f.min(1.0) * 245.0) as u8;
                let fs = 12.5;
                let max_tw = (w - 24.0).max(20.0);
                let mut shown = String::new();
                let mut tw = 0.0;
                for chx in name.chars() {
                    let cw = ch_w(chx, fs);
                    if tw + cw > max_tw {
                        shown.push('…');
                        break;
                    }
                    tw += cw;
                    shown.push(chx);
                }
                let cx = cell.center().x.clamp(tw / 2.0 + 4.0, (w - tw / 2.0 - 4.0).max(4.0));
                hover_reg = Some({
                    let icx = cell.center().x;
                    let half = (63.0f32).max(tw + 6.0) / 2.0 + 4.0;
                    let top = cy - 66.0;
                    Rect::from_min_max(
                        egui::pos2(icx - half, top),
                        egui::pos2(icx + half, oy + 30.0),
                    )
                });
                let ty = if glued_bottom {
                    (irect.top() - 9.0).max(8.0)
                } else {
                    irect.bottom() + 9.0
                };
                let shadow = if dark {
                    Color32::from_rgba_unmultiplied(0, 0, 0, a)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, (a as f32 * 0.95) as u8)
                };
                let halo = [
                    (-1.4, 0.0),
                    (1.4, 0.0),
                    (0.0, -1.4),
                    (0.0, 1.4),
                    (-1.2, -1.2),
                    (1.2, -1.2),
                    (-1.2, 1.2),
                    (1.2, 1.2),
                ];
                for (dx, dy) in halo {
                    p.text(
                        egui::pos2(cx + dx, ty + dy),
                        Align2::CENTER_CENTER,
                        &shown,
                        FontId::new(fs, FontFamily::Proportional),
                        shadow,
                    );
                }
                p.text(
                    egui::pos2(cx, ty),
                    Align2::CENTER_CENTER,
                    &shown,
                    FontId::new(fs, FontFamily::Proportional),
                    if dark {
                        Color32::from_rgba_unmultiplied(255, 255, 255, a)
                    } else {
                        Color32::from_rgba_unmultiplied(20, 20, 20, a)
                    },
                );
            }            if hot && clicked && self.drag_off.is_none() && !self.pin_drag_moved {
                // 固定的可能是只存在于系统页的应用（UWP），得按它自己的路径启动，
                // 不能再用当前页的下标
                let path = ent.path.clone();
                self.launch_path(&path);
                ctx.request_repaint();
                // 不能 return：这一帧后面还没画的图标会整个消失一帧（看着像闪一下），
                // 而且 self.hover_reg 会被前面的清空留着 None —— 窗口区域那一帧会缩回
                // 胶囊本体、下一帧又长回去，那一进一出就是「点一下图标冒出一块白」的根源
                continue;
            }
            if hot && right_clicked {
                // 右键取消固定
                self.toggle_pin(&name);
                self.sync_style();
                return;
            }
        }

        // 交给窗口区域用：窗口坐标。这块底板本身是不透明的，窗口区域就取它（已经往里
        // 收过 1.5px），**不要**再往外扩 —— 扩出来的那几像素是透明的，在部分机器上
        // 会被 DWM 涂成一条白边。下沿按胶囊底裁掉，和胶囊块重叠拼接。
        self.hover_reg = hover_reg.map(|r| {
            let x1 = (r.left().floor() as i32 - 2).max(0);
            let y1 = (r.top().floor() as i32 - 2).max(0);
            let x2 = (r.right().ceil() as i32 + 2).min(w as i32);
            let y2 = (r.bottom().ceil() as i32 + 2).max(oy as i32 + 8).min((oy + ph) as i32 + 2);
            (x1, y1, (x2 - x1).max(0), (y2 - y1).max(0))
        });

        // 调试用：LC_ICONDBG=1 每帧记一行「帧号 秒 画了几个图标 面板是否开 胶囊y0」，
        // 用来验证「点田字的那一帧图标有没有少画」
        if std::env::var("LC_ICONDBG").is_ok() {
            use std::io::Write;
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("lc\\icons.txt"))
            {
                let _ = writeln!(
                    f,
                    "{} {:.3} {} {} {:.1} {}",
                    n,
                    ctx.input(|i| i.time),
                    drawn_n,
                    pinned.len(),
                    oy,
                    self.dock_panel as u8
                );
            }
        }

        // ---------- 跟着鼠标走的那个图标（拖动排序时画在最上层） ----------
        if let (Some(k0), true) = (self.pin_drag, self.pin_drag_moved) {
            if let Some(&(is_sys, idx)) = pinned.get(k0) {
                let ent = if is_sys { &self.sys[idx] } else { &self.mine[idx] };
                let gx = (self.pin_drag_x - self.pin_drag_grab).clamp(0.0, (w - slot).max(0.0));
                let cell = Rect::from_min_size(
                    egui::pos2(gx, cy - slot / 2.0),
                    egui::vec2(slot, slot),
                );
                for k2 in 0..4 {
                    let e = 2.0 + k2 as f32 * 2.0;
                    p.rect_filled(
                        cell.translate(egui::vec2(0.0, 3.0 + k2 as f32)).expand(e * 0.5),
                        CornerRadius::same((e + 8.0) as u8),
                        Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                    );
                }
                if let Some(t) = &ent.tex {
                    p.image(
                        t.id(),
                        Rect::from_center_size(cell.center(), egui::vec2(50.0, 50.0)),
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                // 拖的时候也把名字浮在头顶，方便确认拖的是哪个（跟着图标实际顶边）
                let nm = ent.name.clone();
                let ty = if glued_bottom {
                    (cell.center().y - 25.0 - 9.0).max(8.0)
                } else {
                    cell.center().y + 25.0 + 9.0
                };
                let a: u8 = 245;
                // 同样：浅色主题配白描边，深色主题配黑描边，桌面深浅都能看清
                let shadow = if dark {
                    Color32::from_rgba_unmultiplied(0, 0, 0, a)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, a)
                };
                let halo = [
                    (-1.4, 0.0),
                    (1.4, 0.0),
                    (0.0, -1.4),
                    (0.0, 1.4),
                    (-1.2, -1.2),
                    (1.2, -1.2),
                    (-1.2, 1.2),
                    (1.2, 1.2),
                ];
                for (dx, dy) in halo {
                    p.text(
                        egui::pos2(cell.center().x + dx, ty + dy),
                        Align2::CENTER_CENTER,
                        &nm,
                        FontId::new(12.5, FontFamily::Proportional),
                        shadow,
                    );
                }
                p.text(
                    egui::pos2(cell.center().x, ty),
                    Align2::CENTER_CENTER,
                    &nm,
                    FontId::new(12.5, FontFamily::Proportional),
                    if dark {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(20, 20, 20)
                    },
                );
            }
        }

        // 一个图标都没有时画个淡圈，提示可以右键往这里加
        if pinned.is_empty() {
            for k in 0..1 {
                let x = rx + pad + slot + gap + k as f32 * (slot + gap);
                let cell = Rect::from_min_size(egui::pos2(x, cy - slot / 2.0), egui::vec2(slot, slot));
                // 半径压进这一格里，别顶出胶囊边（否则超出窗口的部分会被裁成半圆）
                p.circle_stroke(
                    cell.center(),
                    (slot / 2.0 - 3.0).min(23.0).max(8.0),
                    Stroke::new(1.0, if dark {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 44)
                    } else {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 34)
                    }),
                );
            }
        }

        // 本帧的点击判定已经用完，可以把「刚拖过」的标记清掉了
        if self.pin_drag.is_none() {
            self.pin_drag_moved = false;
        }
    }
}

fn corner_inset(y: f32, r: f32, h: f32) -> f32 {
    if y < r {
        let dy = r - y;
        r - (r * r - dy * dy).max(0.0).sqrt()
    } else if y > h - r {
        let dy = y - (h - r);
        r - (r * r - dy * dy).max(0.0).sqrt()
    } else {
        0.0
    }
}

fn glass_gradient(
    p: &egui::Painter,
    w: f32,
    h: f32,
    r: f32,
    base: Color32,
    a_top: f32,
    a_bottom: f32,
) {
    // 先铺一层完整圆角底（半径与面板一致、四周外扩 1px）：这一层由 egui 自己栅格化，
    // 边缘不会出现“半覆盖”的缝，桌面颜色也就透不出来了
    let a0 = a_bottom.clamp(0.05, 1.0);
    p.rect_filled(
        Rect::from_min_size(egui::pos2(-1.0, -1.0), egui::vec2(w + 2.0, h + 2.0)),
        CornerRadius::same(r as u8),
        Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), (a0 * 255.0) as u8),
    );
    // 再叠渐变：只负责上亮下暗，缝隙最多露出底色，不会露出桌面
    let denom = (1.0 - a0).max(0.05);
    let a_top = ((a_top - a0) / denom).clamp(0.0, 1.0);
    let a_bottom = 0.0;

    // 圆角区细分密、中间稀，保证弧线连续
    let mut ys: Vec<f32> = Vec::with_capacity(320);
    let mut y = 0.0f32;
    while y < h {
        ys.push(y);
        let near = y < r + 3.0 || h - y < r + 3.0;
        y += if near { 0.35 } else { 4.0 };
    }
    ys.push(h);
    let mut mesh = egui::Mesh::default();
    for &y in ys.iter() {
        let inset = corner_inset(y, r, h);
        let t = if h > 0.0 { y / h } else { 0.0 };
        let a = a_top + (a_bottom - a_top) * t;
        let c = Color32::from_rgba_unmultiplied(
            base.r(),
            base.g(),
            base.b(),
            (a * 255.0).clamp(0.0, 255.0) as u8,
        );
        mesh.colored_vertex(egui::pos2(inset, y), c);
        mesh.colored_vertex(egui::pos2(w - inset, y), c);
    }
    let n = ys.len() - 1;
    for k in 0..n {
        let i = (k * 2) as u32;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn ch_w(c: char, f: f32) -> f32 {
    if c.is_ascii() {
        f * 0.55
    } else {
        f
    }
}

/// 按像素宽度折两行，优先在空格/连字符处断开，超出用省略号
fn wrap_lines(s: &str, max_w: f32, f: f32) -> (String, String) {
    let chars: Vec<char> = s.chars().collect();
    let mut l1 = String::new();
    let mut w = 0.0;
    let mut cut = chars.len();
    for (i, &c) in chars.iter().enumerate() {
        let cw = ch_w(c, f);
        if w + cw > max_w {
            cut = i;
            break;
        }
        w += cw;
        l1.push(c);
    }
    if cut >= chars.len() {
        return (s.to_string(), String::new());
    }
    if let Some(pos) = l1.rfind([' ', '-', '_']) {
        if pos >= 2 {
            cut = l1[..pos].chars().count();
            l1.truncate(pos);
        }
    }
    let rest: String = chars[cut.min(chars.len())..].iter().collect();
    let rest = rest.trim_start().to_string();
    let mut l2 = String::new();
    let mut w2 = 0.0;
    let mut overflow = false;
    for c in rest.chars() {
        let cw = ch_w(c, f);
        if w2 + cw > max_w {
            overflow = true;
            break;
        }
        w2 += cw;
        l2.push(c);
    }
    if overflow {
        l2 = l2.trim_end().to_string();
        l2.push('…');
    }
    (l1.trim_end().to_string(), l2)
}

/// 内置的微软雅黑子集（GB2312 全集 + 拉丁/标点/常用符号，约 5.9MB）。
/// 系统 msyh.ttc 有 19.7MB，整份读进堆里太浪费；这里直接嵌进 exe，
/// 用 from_static 交给 egui，不再复制到堆。
const CJK_FONT: &[u8] = include_bytes!("../assets/msyh_gb2312.ttf");

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "cjk".to_owned(),
        std::sync::Arc::new(FontData::from_static(CJK_FONT)),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "cjk".to_owned());
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    // 守护进程形态：不建窗口、不进 egui，只盯着主进程
    if let Some(i) = args.iter().position(|a| a == "--guard") {
        if let Some(pid) = args.get(i + 1).and_then(|s| s.parse::<u32>().ok()) {
            guard::run_guard(pid, std::env::current_exe().unwrap_or_default());
        }
        return Ok(());
    }
    // --guarded 表示这个实例是守护进程拉起来的，别再派新的守护进程
    let guarded = args.iter().any(|a| a == "--guarded");

    // 只允许开一个：第二个实例直接把已有窗口叫到前台然后自己退出
    if win::already_running("Local\\LauncherEgui-SingleInstance") {
        return Ok(());
    }
    if !guarded {
        guard::spawn_guard(std::process::id());
    }
    // 后台查一次更新：有新版本就自己下载，下载完会在首帧之后自动替换并重启
    update::check(false);
    let cfg = Config::load();
    let (wl, wt, wr, wb) = win::work_area();
    let mut vb = ViewportBuilder::default()
        .with_title("启动器")
        .with_inner_size([cfg.w as f32, cfg.h as f32])
        .with_min_inner_size([PANEL_MIN_W as f32, 320.0])
        .with_decorations(false)
        .with_transparent(true)
        // 先藏起来：窗口一创建就显示的话，会先露出一个「白底 + 原生标题栏」的空窗口。
        // 等第一帧画完、窗口区域也设好之后再显示。
        .with_visible(false)
        .with_resizable(true);
    if cfg.topmost {
        vb = vb.with_always_on_top();
    }
    if cfg.x != i32::MIN && cfg.y != i32::MIN {
        vb = vb.with_position([cfg.x as f32, cfg.y as f32]);
    } else {
        vb = vb.with_position([
            (wl + wr) as f32 / 2.0 - cfg.w as f32 / 2.0,
            (wt + wb) as f32 / 2.0 - cfg.h as f32 / 2.0,
        ]);
    }
    let options = eframe::NativeOptions {
        viewport: vb,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    // 窗口是 winit 在 run_native 里创建的，等第一帧到 ui() 再处理的话，中间有一百多毫秒
    // 窗口还带着原生标题栏（启动时会闪一下「启动器」标题条）。这里开个轻量线程，
    // 窗口一出现就立刻把样式钩子装上、把标题栏位摘掉
    std::thread::spawn(|| {
        for _ in 0..400 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            if let Some(h) = win::find_own_window() {
                win::hook_style(h);
                win::force_popup_style(h);
                // 区域先缩成 1×1：窗口万一这时候被显示出来也只有 1 个像素，
                // 不会露出整块白底和原生标题栏
                win::seed_tiny_region(h);
                return;
            }
        }
    });
    let r = eframe::run_native(
        "启动器",
        options,
        Box::new(|cc| Ok(Box::new(Launcher::new(cc)))),
    );
    // 主动退出：用专用退出码，守护进程看到就不重启
    if QUIT_INTENT.load(std::sync::atomic::Ordering::Relaxed) {
        std::process::exit(guard::EXIT_QUIT);
    }
    r
}













