#![windows_subsystem = "windows"]
//! 探针：`.rounded()` / `.overflow_hidden()` 会不会把区域画成不透明白底。
//! 带标题栏的三块 hsla 白 25%，压在纯黑上：左＝纯 hsla，中＝加 rounded，右＝rounded+overflow_hidden

use gpui::point;
use gpui::{
    div, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render, Styled,
    Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
};

struct Probe;

impl Render for Probe {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let w = gpui::hsla(0.0, 0.0, 1.0, 0.25);
        div()
            .w(px(470.))
            .h(px(150.))
            .flex()
            .flex_row()
            .gap(px(10.))
            .child(div().w(px(150.)).h_full().bg(w))
            .child(div().w(px(150.)).h_full().rounded(px(30.)).bg(w))
            .child(div().w(px(150.)).h_full().rounded(px(30.)).overflow_hidden().bg(w))
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds {
            origin: point(px(600.), px(400.)),
            size: size(px(470.), px(150.)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions { title: Some("玻璃".into()), appears_transparent: true, traffic_light_position: None }),
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            is_resizable: false,
            is_minimizable: false,
            focus: true,
            show: true,
            kind: WindowKind::Normal,
            window_min_size: None,
            ..Default::default()
        };
        let view = cx.new(|_| Probe);
        cx.open_window(options, move |window, _cx| {
            window.resize(size(px(470.), px(150.)));
            view
        })
        .detach();
    });
}

