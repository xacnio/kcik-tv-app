//! The window's own title bar (ported from keycove), merged with the app's top bar. On Windows the drag areas
//! and window buttons are `WindowControlArea`s hit-tested by the system, so snapping and snap layouts are native.

use gpui::prelude::*;
use gpui::{Div, MouseButton, Window, WindowControlArea, div, px};

use crate::{ui::theme, ui};

pub const HEIGHT: f32 = 52.;
/// macOS traffic lights: three buttons from 14 px in, plus a gap.
pub const TRAFFIC_LIGHTS: f32 = 84.;

/// Makes `area` move the window when dragged and maximize / restore on a double-click.
pub fn drag(area: Div) -> Div {
    let area = area.window_control_area(WindowControlArea::Drag);
    // Windows: the system does both (HTCAPTION). A GPUI handler here would swallow them.
    if cfg!(windows) {
        return area;
    }
    area.on_mouse_down(MouseButton::Left, |event, window, _| {
        if event.click_count == 2 {
            window.zoom_window();
        } else {
            window.start_window_move();
        }
    })
}

/// The row's glass: a faint sheen fading out downward, so the bar merges with the page.
pub fn bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(HEIGHT))
        .w_full()
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(theme::sheen(0.05), 0.),
            gpui::linear_color_stop(theme::sheen(0.0), 1.),
        ))
}

/// Minimize, maximize / restore and close at the right of the bar (none on macOS).
pub fn window_buttons(window: &Window) -> Div {
    let row = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .h_full()
        .pr(px(8.));
    if cfg!(target_os = "macos") {
        return row;
    }
    let maximized = window.is_maximized();
    row.child(
        caption(
            "win-min",
            "window-minimize",
            WindowControlArea::Min,
            theme::hover(),
        )
        .when(!cfg!(windows), |b| {
            b.on_click(|_, window, _| window.minimize_window())
        }),
    )
    .child(
        caption(
            "win-max",
            if maximized {
                "window-restore"
            } else {
                "window-maximize"
            },
            WindowControlArea::Max,
            theme::hover(),
        )
        .when(!cfg!(windows), |b| {
            b.on_click(|_, window, _| window.zoom_window())
        }),
    )
    .child(
        caption(
            "win-close",
            "window-close",
            WindowControlArea::Close,
            gpui::rgb(0xc42b1c).into(),
        )
        // Windows routes it through the system's close; here it asks the same (hide to the tray, or quit).
        .when(!cfg!(windows), |b| {
            b.on_click(|_, window, cx| {
                if crate::system::tray::should_close(window, cx) {
                    window.remove_window();
                }
            })
        }),
    )
}

/// One window button: a rounded 40 x 34 key centred in the bar, its hover clear of the bar's edges.
fn caption(
    id: &'static str,
    icon: &str,
    area: WindowControlArea,
    hover: gpui::Hsla,
) -> gpui::Stateful<Div> {
    let group: gpui::SharedString = format!("{id}-g").into();
    let close = matches!(area, WindowControlArea::Close);
    div()
        .id(id)
        .group(group.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(40.))
        .h(px(34.))
        .rounded(px(8.))
        // On Windows the system handles the click (and shows snap layouts over maximize).
        .window_control_area(area)
        .hover(move |s| s.bg(hover))
        .child(
            ui::icon(icon, 15.)
                .text_color(theme::muted())
                .group_hover(group, move |s| {
                    s.text_color(if close {
                        gpui::white()
                    } else {
                        gpui::Hsla::from(theme::text())
                    })
                }),
        )
}
