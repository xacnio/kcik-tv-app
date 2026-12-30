// From:
// https://github.com/zed-industries/zed/blob/a8afc63a91f6b75528540dcffe73dc8ce0c92ad8/crates/gpui/examples/window_shadow.rs
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, CursorStyle, Decorations, Edges,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce,
    ResizeEdge, Styled as _, Window,
};

use crate::ActiveTheme;

#[cfg(not(target_os = "linux"))]
const SHADOW_SIZE: Pixels = px(0.0);
#[cfg(target_os = "linux")]
const SHADOW_SIZE: Pixels = px(0.0);
/// Width of the resize strips inside the window edge.
const GRIP: Pixels = px(5.0);
const BORDER_SIZE: Pixels = px(1.0);

/// Create a new window border.
pub fn window_border() -> WindowBorder {
    WindowBorder::new()
}

/// Window border use to render a custom window border and shadow for Linux.
#[derive(IntoElement, Default)]
pub struct WindowBorder {
    children: Vec<AnyElement>,
}

impl WindowBorder {
    pub fn new() -> Self {
        Self {
            ..Default::default()
        }
    }
}

/// Get the window paddings.
pub fn window_paddings(window: &Window) -> Edges<Pixels> {
    match window.window_decorations() {
        Decorations::Server => Edges::all(px(0.0)),
        Decorations::Client { tiling } => {
            let mut paddings = Edges::all(SHADOW_SIZE);
            if tiling.top {
                paddings.top = px(0.0);
            }
            if tiling.bottom {
                paddings.bottom = px(0.0);
            }
            if tiling.left {
                paddings.left = px(0.0);
            }
            if tiling.right {
                paddings.right = px(0.0);
            }
            paddings
        }
    }
}

impl ParentElement for WindowBorder {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for WindowBorder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let decorations = window.window_decorations();
        // Keycove: no transparent shadow margin. GNOME draws no blur or shadow for client-decorated
        // windows, so the margin only showed the windows behind. The window is opaque to its edge and
        // resizes from thin strips just inside it.
        window.set_client_inset(SHADOW_SIZE);

        let tiling = match decorations {
            Decorations::Server => None,
            Decorations::Client { tiling } => Some(tiling),
        };
        let border = cx.theme().window_border;

        div()
            .id("window-backdrop")
            .relative()
            .size_full()
            .child(
                div()
                    .size_full()
                    .when_some(tiling, |div, tiling| {
                        div.border_color(border)
                            .when(!tiling.top, |div| div.border_t(BORDER_SIZE))
                            .when(!tiling.bottom, |div| div.border_b(BORDER_SIZE))
                            .when(!tiling.left, |div| div.border_l(BORDER_SIZE))
                            .when(!tiling.right, |div| div.border_r(BORDER_SIZE))
                    })
                    .children(self.children),
            )
            .when_some(tiling, |div, tiling| {
                use ResizeEdge::*;
                let strips = [
                    (Top, !tiling.top),
                    (Bottom, !tiling.bottom),
                    (Left, !tiling.left),
                    (Right, !tiling.right),
                    (TopLeft, !(tiling.top || tiling.left)),
                    (TopRight, !(tiling.top || tiling.right)),
                    (BottomLeft, !(tiling.bottom || tiling.left)),
                    (BottomRight, !(tiling.bottom || tiling.right)),
                ];
                div.children(
                    strips
                        .into_iter()
                        .filter(|(_, free)| *free)
                        .map(|(edge, _)| grip(edge)),
                )
            })
    }
}

/// A thin strip (or corner square) along the window edge that resizes the window.
fn grip(edge: ResizeEdge) -> AnyElement {
    use ResizeEdge::*;
    let corner = GRIP * 2.;
    let strip = div().absolute().occlude();
    let strip = match edge {
        Top => strip.top_0().left_0().right_0().h(GRIP),
        Bottom => strip.bottom_0().left_0().right_0().h(GRIP),
        Left => strip.top_0().bottom_0().left_0().w(GRIP),
        Right => strip.top_0().bottom_0().right_0().w(GRIP),
        TopLeft => strip.top_0().left_0().size(corner),
        TopRight => strip.top_0().right_0().size(corner),
        BottomLeft => strip.bottom_0().left_0().size(corner),
        BottomRight => strip.bottom_0().right_0().size(corner),
    };
    let cursor = match edge {
        Top | Bottom => CursorStyle::ResizeUpDown,
        Left | Right => CursorStyle::ResizeLeftRight,
        TopLeft | BottomRight => CursorStyle::ResizeUpLeftDownRight,
        TopRight | BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    };
    strip
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
        .into_any_element()
}
