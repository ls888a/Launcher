#![windows_subsystem = "windows"]
//! 独立小实验：一块「液态玻璃」窗口，只为看效果，和启动器完全无关。
//!
//! 跑法：
//!   cargo run --bin glass_demo
//! 可调参数（环境变量）：
//!   GLASS_W / GLASS_H      窗口大小（默认 380 x 560）
//!   GLASS_R                圆角（默认 56）
//!   GLASS_TINT             tint 不透明度 0-100（默认 14，越小越透）
//!   GLASS_DIV              霜化降采样除数（默认 10，越大越糊）
//!   GLASS_PASSES           模糊轮数（默认 3）
//!   GLASS_DARK=1           深色玻璃

#![cfg(windows)]

#[path = "../backdrop.rs"]
mod backdrop;
#[path = "../win.rs"]
mod win;

/// backdrop.rs 里会用到 crate::theme_dark()
fn theme_dark() -> bool {
    std::env::var("GLASS_DARK").is_ok()
}

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, img, linear_color_stop, linear_gradient, point, px, size, App, Bounds, BoxShadow, Context,
    ImageSource, ObjectFit, Render, RenderImage, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions,
};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, ShowWindow, HTCAPTION, SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    WM_NCLBUTTONDOWN,
};

fn envf(k: &str, d: f32) -> f32 {
    std::env::var(k)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(d)
}

struct Glass {
    frost: Option<std::sync::Arc<RenderImage>>,
    w: f32,
    h: f32,
    r: f32,
    tint: u8,
    dark: bool,
    rect: (i32, i32, i32, i32),
}

impl Glass {
    fn shoot(&self) -> Option<std::sync::Arc<RenderImage>> {
        let s = win::primary_scale();
        let (x, y, w, h) = self.rect;
        let shot = backdrop::capture(
            (x as f32 * s) as i32,
            (y as f32 * s) as i32,
            (w as f32 * s) as i32,
            (h as f32 * s) as i32,
        )?;
        Some(backdrop::to_render_image(if self.dark {
            backdrop::frost_themed(&shot, true)
        } else {
            backdrop::frost(&shot)
        }))
    }

    fn tint_color(&self) -> gpui::Hsla {
        let a = self.tint as f32 / 100.0;
        if self.dark {
            gpui::hsla(0.6, 0.35, 0.09, a)
        } else {
            gpui::hsla(0.58, 0.45, 0.99, a)
        }
    }
}

impl Render for Glass {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (w, h, r) = (self.w, self.h, self.r);
        if std::env::var("GLASS_CLEAN").is_ok() {
            let plate = |s: f32, a: f32| {
                div()
                    .w(px(s))
                    .h(px(s))
                    .rounded(px(s * 0.27))
                    .bg(gpui::hsla(0.0, 0.0, 1.0, a))
                    .border_1()
                    .border_color(gpui::hsla(0.0, 0.0, 1.0, (a + 0.25).min(0.95)))
            };
            return div()
                .w(px(w))
                .h(px(h))
                .rounded(px(r))
                .overflow_hidden()
                .bg(gpui::hsla(0.0, 0.0, 1.0, 0.30))
                .p(px(34.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(
                    div()
                        .text_size(px(20.))
                        .text_color(gpui::hsla(0.6, 0.25, 0.16, 0.9))
                        .child("启动器"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(18.))
                        .child(plate(64., 0.5))
                        .child(plate(64., 0.5))
                        .child(plate(64., 0.5))
                        .child(plate(64., 0.5)),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .h(px(56.))
                        .w_full()
                        .rounded(px(28.))
                        .bg(gpui::hsla(0.0, 0.0, 1.0, 0.55))
                        .border_1()
                        .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.8)),
                )
                .into_any_element();
        }
        if std::env::var("GLASS_BARE").is_ok() {
            return div()
                .w(px(w))
                .h(px(h))
                .rounded(px(r))
                .overflow_hidden()
                .bg(gpui::rgba(0x40404040))
                .into_any_element();
        }
        let light = envf("GLASS_LIGHT", 0.16).clamp(0.0, 1.0) as f32;
        let mut root = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .rounded(px(r))
            .overflow_hidden()
            // 点哪都能拖：把鼠标按下转成系统标题栏拖拽
            .on_mouse_down(gpui::MouseButton::Left, move |_ev, window, _cx| {
                if let Some(hwnd) = win::find_own_window("玻璃") {
                    let _ = window;
                    unsafe {
                        let _ = ReleaseCapture();
                        let _ = PostMessageW(
                            Some(hwnd),
                            WM_NCLBUTTONDOWN,
                            WPARAM(HTCAPTION as usize),
                            LPARAM(0),
                        );
                    }
                }
            });

        // 关键改动：窗口本身是「逐像素透明」的，直接画半透明白就能真的和桌面混合，
        // 是活的、跟着动的 —— 不需要把桌面拍下来。霜化图只当一层很淡的雾压在中间，
        // 所以既有「磨砂」又真的透（能看见背后东西的轮廓在动）。
        let frost_opacity = envf("GLASS_FROST", 1.0).clamp(0.0, 1.0);
        if frost_opacity > 0.01 {
            if let Some(shot) = self.frost.clone() {
                root = root.child(
                    img(ImageSource::Render(shot))
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full()
                        .opacity(frost_opacity)
                        .object_fit(ObjectFit::Cover),
                );
            }
        }

        root
            // 玻璃本体的 tint：越淡越像「纯透明玻璃」
            .child(div().absolute().inset_0().bg(self.tint_color()))
            // 顶部冷光
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(h * 0.20))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(gpui::hsla(0.0, 0.0, 1.0, light), 0.0),
                        linear_color_stop(gpui::hsla(0.0, 0.0, 1.0, 0.0), 1.0),
                    )),
            )
            // 底部厚度阴影
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(h * 0.22))
                    .bg(linear_gradient(
                        0.0,
                        linear_color_stop(gpui::hsla(0.6, 0.3, 0.1, 0.16), 0.0),
                        linear_color_stop(gpui::hsla(0.6, 0.3, 0.1, 0.0), 1.0),
                    )),
            )
            // 左上镜面反光
            .child(
                div()
                    .absolute()
                    .left(px(-w * 0.25))
                    .top(px(-h * 0.25))
                    .w(px(w * 0.9))
                    .h(px(h * 0.6))
                    .rounded_full()
                    .shadow(vec![BoxShadow::new(px(0.), px(0.), gpui::hsla(0.0, 0.0, 1.0, 0.26))
                        .blur_radius(px(120.))
                        .spread_radius(px(18.))]),
            )
            // 1px 柔边
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(r))
                    .border_1()
                    .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.22)),
            )
            // 顶边高光
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(r * 0.7))
                    .right(px(r * 0.7))
                    .h(px(1.))
                    .bg(gpui::hsla(0.0, 0.0, 1.0, 0.55)),
            )
            // ---------- 内容：随手的几块白玻璃，用来看对比 ----------
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p(px(34.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .w(px(38.))
                                    .h(px(38.))
                                    .rounded(px(13.))
                                    .bg(gpui::hsla(0.0, 0.0, 1.0, 0.62))
                                    .border_1()
                                    .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.8)),
                            )
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .text_color(if self.dark {
                                        gpui::hsla(0.0, 0.0, 1.0, 0.95)
                                    } else {
                                        gpui::hsla(0.6, 0.25, 0.14, 0.9)
                                    })
                                    .child("液态玻璃"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(
                                div()
                                    .w(px(78.))
                                    .h(px(78.))
                                    .rounded(px(20.))
                                    .bg(gpui::hsla(0.0, 0.0, 1.0, 0.55))
                                    .border_1()
                                    .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.75)),
                            )
                            .child(
                                div()
                                    .w(px(78.))
                                    .h(px(78.))
                                    .rounded(px(20.))
                                    .bg(gpui::hsla(0.0, 0.0, 1.0, 0.32))
                                    .border_1()
                                    .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.5)),
                            )
                            .child(
                                div()
                                    .w(px(78.))
                                    .h(px(78.))
                                    .rounded(px(20.))
                                    .bg(gpui::hsla(0.0, 0.0, 1.0, 0.16))
                                    .border_1()
                                    .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.28)),
                            ),
                    )
                    // 撑开，把胶囊推到底部（像 QQ 音乐的底部 tab）
                    .child(div().flex_1())
                    .child(
                        div()
                            .h(px(64.))
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap(px(26.))
                            .rounded(px(32.))
                            .bg(gpui::hsla(0.0, 0.0, 1.0, 0.58))
                            .border_1()
                            .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.85))
                            .shadow(vec![
                                BoxShadow::new(px(0.), px(4.), gpui::hsla(0.6, 0.3, 0.2, 0.16))
                                    .blur_radius(px(18.))
                            ])
                            .child(dot(0.28))
                            .child(dot(0.86))
                            .child(dot(0.28))
                            .child(dot(0.28)),
                    ),
            )
            .into_any_element()
    }
}

fn dot(a: f32) -> impl IntoElement {
    div()
        .w(px(22.))
        .h(px(22.))
        .rounded_full()
        .bg(gpui::hsla(0.6, 0.3, 0.12, a))
}

fn main() {
    let w = envf("GLASS_W", 380.0);
    let h = envf("GLASS_H", 560.0);
    let r = envf("GLASS_R", 56.0);
    let tint = envf("GLASS_TINT", 4.0).clamp(0.0, 100.0) as u8;
    let dark = std::env::var("GLASS_DARK").is_ok();

    // backdrop.rs 的霜化参数走环境变量
    if std::env::var("GLASS_DIV").is_err() {
        std::env::set_var("GLASS_NOOP", "1");
    }

    let x = ((1920.0 - w) / 2.0) as i32;
    let y = ((1032.0 - h) / 2.0) as i32;

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds {
            origin: point(px(x as f32), px(y as f32)),
            size: size(px(w), px(h)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("玻璃".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            is_resizable: true,
            is_minimizable: false,
            focus: true,
            show: true,
            kind: gpui::WindowKind::Normal,
            window_min_size: None,
            ..Default::default()
        };

        // 窗口出来之前先抓一张背后的桌面（抓不到就重试几次：切屏/锁屏时常失败）
        let scale = win::primary_scale();
        let mut first = None;
        for _ in 0..10 {
            first = backdrop::capture(
                (x as f32 * scale) as i32,
                (y as f32 * scale) as i32,
                (w as f32 * scale) as i32,
                (h as f32 * scale) as i32,
            )
            .map(|shot| {
                backdrop::to_render_image(if dark {
                    backdrop::frost_themed(&shot, true)
                } else {
                    backdrop::frost(&shot)
                })
            });
            if first.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        if first.is_none() {
            let _ = std::fs::write(
                std::env::temp_dir().join("glass_capture.log"),
                "first capture failed (BitBlt/GetDIBits)\n",
            );
        }

        let glass = cx.new(|_cx| Glass {
            frost: first,
            w,
            h,
            r,
            tint,
            dark,
            rect: (x, y, w as i32, h as i32),
        });
        let weak = glass.downgrade();

        cx.open_window(options, move |window, _cx| {
            window.resize(size(px(w), px(h)));
            glass
        })
        .detach();

        // 圆角 / 置顶 / 记句柄
        cx.spawn(async move |cx| {
            let mut hwnd = None;
            for _ in 0..80 {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if let Some(h) = win::find_own_window("玻璃") {
                    win::apply_window_chrome(h, dark);
                    win::set_topmost(h, true);
                    hwnd = Some(h);
                    break;
                }
            }
            let Some(hwnd) = hwnd else { return };

            // 位置一变，等它停下来再把新背景抓一遍（抓的时候先把窗口藏一下，
            // 否则 BitBlt 会把我们自己的玻璃也拍进去）
            let mut last = win::window_rect(hwnd);
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let now = win::window_rect(hwnd);
                if now == last {
                    continue;
                }
                last = now;
                cx.background_executor()
                    .timer(Duration::from_millis(260))
                    .await;
                last = win::window_rect(hwnd);
                let Some(r) = last else { continue };

                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;

                let scale = win::primary_scale();
                let shot = backdrop::capture(
                    (r.0 as f32 * scale) as i32,
                    (r.1 as f32 * scale) as i32,
                    (r.2 as f32 * scale) as i32,
                    (r.3 as f32 * scale) as i32,
                )
                .map(|s| {
                    backdrop::to_render_image(if dark {
                        backdrop::frost_themed(&s, true)
                    } else {
                        backdrop::frost(&s)
                    })
                });

                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                let _ = win::primary_scale();
                let _ = weak.update(cx, |this, cx| {
                    if let Some(img) = shot {
                        this.frost = Some(img);
                        this.rect = r;
                        cx.notify();
                    }
                });
                let _ = SW_SHOWNORMAL;
            }
        })
        .detach();
    });
}







