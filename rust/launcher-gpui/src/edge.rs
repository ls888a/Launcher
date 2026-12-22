//! 贴边自动收起：面板贴着屏幕边时，鼠标离开就收成 3px 细线；鼠标蹭到细线再展开。
//!
//! 状态机跟 C# 版一致：
//!   - 只有「贴着某条边」才收（没贴边就不动）
//!   - 鼠标进过面板才算 armed，之后离开 220ms 才收（防止刚展开就被收）
//!   - 细条附近一小圈算「保持区」，鼠标在上面来回蹭不会反复收起/展开
//!   - 收起/展开各有一段 150ms 的动画
//!
//! 实现差异：C# 版是把窗口缩到 3px 高；这里改成**把窗口滑出屏幕、只留 3px 在边上看得见**。
//! 因为 GPUI 的窗口被系统钳了最小尺寸（缩不到 3px），而移动位置是完全自由的，
//! 视觉效果一样是一条 3px 的细线。

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use crate::win;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    fn lerp(&self, other: &Rect, t: f32) -> Rect {
        let f = |a: i32, b: i32| a + ((b - a) as f32 * t) as i32;
        Rect {
            x: f(self.x, other.x),
            y: f(self.y, other.y),
            w: self.w,
            h: self.h,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EdgeChange {
    Collapsed,
    Expanded,
}

struct Anim {
    from: Rect,
    to: Rect,
    started: Instant,
    collapsing: bool,
}

pub struct EdgeController {
    pub enabled: bool,
    pub collapsed: bool,
    /// -1 左 / 1 右 / -2 上 / 2 下 / 0 未贴边
    pub side: i8,
    /// 展开状态下的窗口矩形
    pub open_rect: Option<Rect>,
    armed: bool,
    leave_at: Option<Instant>,
    anim: Option<Anim>,
}

const STRIP: i32 = 3;
const ANIM_MS: u64 = 150;
const LEAVE_MS: u64 = 220;

/// 调试用：设置 LAUNCHER_FAKE_CURSOR=1 后，从 %TEMP%\cursor.txt 里读 "x,y" 当作鼠标位置
fn fake_cursor() -> Option<(i32, i32)> {
    if std::env::var("LAUNCHER_FAKE_CURSOR").is_err() {
        return None;
    }
    let text = std::fs::read_to_string(std::env::temp_dir().join("cursor.txt")).ok()?;
    let mut it = text.trim().split(',');
    let x = it.next()?.trim().parse().ok()?;
    let y = it.next()?.trim().parse().ok()?;
    Some((x, y))
}

impl EdgeController {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            collapsed: false,
            side: 0,
            open_rect: None,
            armed: false,
            leave_at: None,
            anim: None,
        }
    }

    pub fn animating(&self) -> bool {
        self.anim.is_some()
    }

    pub fn remember_open(&mut self, rect: Rect) {
        if !self.collapsed && self.anim.is_none() {
            self.open_rect = Some(rect);
        }
    }

    pub fn set_target(&mut self, rect: Rect) {
        self.open_rect = Some(rect);
        self.side = self.detect_side(rect);
    }

    fn work(&self) -> Rect {
        let (l, t, r, b) = win::work_area();
        Rect { x: l, y: t, w: r - l, h: b - t }
    }

    fn detect_side(&mut self, rect: Rect) -> i8 {
        let wa = self.work();
        if rect.x <= wa.x + 2 {
            -1
        } else if rect.x + rect.w >= wa.x + wa.w - 2 {
            1
        } else if rect.y <= wa.y + 2 {
            -2
        } else if rect.y + rect.h >= wa.y + wa.h - 2 {
            2
        } else {
            0
        }
    }

    /// 收起后窗口该待在哪儿（大部分滑出屏幕，只留 3px）
    fn collapsed_rect(&self) -> Option<Rect> {
        let open = self.open_rect?;
        let wa = self.work();
        Some(match self.side {
            -1 => Rect { x: wa.x - open.w + STRIP, ..open },
            1 => Rect { x: wa.x + wa.w - STRIP, ..open },
            -2 => Rect { y: wa.y - open.h + STRIP, ..open },
            2 => Rect { y: wa.y + wa.h - STRIP, ..open },
            _ => open,
        })
    }

    /// 细条在屏幕上的位置
    pub fn strip_rect(&self) -> Option<Rect> {
        let open = self.open_rect?;
        let wa = self.work();
        Some(match self.side {
            -1 => Rect { x: wa.x, y: open.y, w: STRIP, h: open.h },
            1 => Rect { x: wa.x + wa.w - STRIP, y: open.y, w: STRIP, h: open.h },
            -2 => Rect { x: open.x, y: wa.y, w: open.w, h: STRIP },
            2 => Rect { x: open.x, y: wa.y + wa.h - STRIP, w: open.w, h: STRIP },
            _ => return None,
        })
    }

    /// 唤出区：细条 + 往屏幕内侧多给 2px
    fn wake_zone(&self) -> Option<Rect> {
        let strip = self.strip_rect()?;
        Some(match self.side {
            -1 => Rect { x: strip.x, y: strip.y, w: strip.w + 2, h: strip.h },
            1 => Rect { x: strip.x - 2, y: strip.y, w: strip.w + 2, h: strip.h },
            -2 => Rect { x: strip.x, y: strip.y, w: strip.w, h: strip.h + 2 },
            2 => Rect { x: strip.x, y: strip.y - 2, w: strip.w, h: strip.h + 2 },
            _ => return None,
        })
    }

    /// 保持区：细条附近一圈，鼠标停这儿不算离开
    fn stay_zone(&self) -> Option<Rect> {
        let strip = self.strip_rect()?;
        Some(Rect {
            x: strip.x - 2,
            y: strip.y - 2,
            w: strip.w + 4,
            h: strip.h + 4,
        })
    }

    pub fn expand_now(&mut self, hwnd: HWND) -> Option<EdgeChange> {
        let open = self.open_rect?;
        let from = self.collapsed_rect().unwrap_or(open);
        self.collapsed = false;
        self.leave_at = None;
        self.armed = false;
        win::move_window(hwnd, from.x, from.y, open.w, open.h);
        self.anim = Some(Anim { from, to: open, started: Instant::now(), collapsing: false });
        Some(EdgeChange::Expanded)
    }

    pub fn collapse_now(&mut self, hwnd: HWND) -> Option<EdgeChange> {
        let open = self.open_rect?;
        if self.side == 0 {
            return None;
        }
        let to = self.collapsed_rect()?;
        self.collapsed = true;
        self.anim = Some(Anim { from: open, to, started: Instant::now(), collapsing: true });
        Some(EdgeChange::Collapsed)
    }

    /// 每 50ms 调一次；状态变化时返回 Some
    pub fn tick(&mut self, hwnd: HWND) -> Option<EdgeChange> {
        if hwnd.is_invalid() {
            return None;
        }
        let (cx, cy) = fake_cursor().unwrap_or_else(win::cursor_pos);

        if std::env::var("LAUNCHER_DEBUG").is_ok() {
            let _ = std::fs::write(
                std::env::temp_dir().join("launcher_edge.log"),
                format!(
                    "open={:?} side={} collapsed={} armed={} cursor=({},{}) enabled={} left={:?} anim={}\n",
                    self.open_rect, self.side, self.collapsed, self.armed, cx, cy,
                    self.enabled, self.leave_at.map(|t| t.elapsed().as_millis()),
                    self.anim.is_some()
                ),
            );
        }

        // 动画推进
        if let Some(anim) = &self.anim {
            let t = (anim.started.elapsed().as_millis() as f32 / ANIM_MS as f32).min(1.0);
            let eased = 1.0 - (1.0 - t) * (1.0 - t);
            let rect = anim.from.lerp(&anim.to, eased);
            let (collapsing, to) = (anim.collapsing, anim.to);
            win::move_window(hwnd, rect.x, rect.y, rect.w, rect.h);
            if t >= 1.0 {
                self.anim = None;
                win::move_window(hwnd, to.x, to.y, to.w, to.h);
                return Some(if collapsing {
                    EdgeChange::Collapsed
                } else {
                    EdgeChange::Expanded
                });
            }
            return None;
        }

        if !self.enabled {
            return None;
        }

        if self.collapsed {
            // 自愈：动画被打断时窗口可能停在半路（屏幕上露出半条标题栏和一个 ✕），
            // 这里按状态把窗口拉回它该在的位置
            if let Some(to) = self.collapsed_rect() {
                if let Some((x, y, w, h)) = win::window_rect(hwnd) {
                    if (x - to.x).abs() > 1
                        || (y - to.y).abs() > 1
                        || (w - to.w).abs() > 1
                        || (h - to.h).abs() > 1
                    {
                        win::move_window(hwnd, to.x, to.y, to.w, to.h);
                    }
                }
            }
            if let Some(zone) = self.wake_zone() {
                if zone.contains(cx, cy) {
                    return self.expand_now(hwnd);
                }
            }
            return None;
        }

        // 展开态：跟着窗口位置更新贴边判断
        if let Some((x, y, w, h)) = win::window_rect(hwnd) {
            let rect = Rect { x, y, w, h };
            self.open_rect = Some(rect);
            self.side = self.detect_side(rect);
        }

        if self.side == 0 {
            self.leave_at = None;
            return None;
        }

        let open = self.open_rect?;
        let inside_panel = open.contains(cx, cy);
        let in_stay = self.stay_zone().map(|z| z.contains(cx, cy)).unwrap_or(false);

        if inside_panel || in_stay {
            self.armed = true;
            self.leave_at = None;
        } else if self.armed {
            let left_at = *self.leave_at.get_or_insert_with(Instant::now);
            if left_at.elapsed() >= Duration::from_millis(LEAVE_MS) {
                return self.collapse_now(hwnd);
            }
        }
        None
    }
}
