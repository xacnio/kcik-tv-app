//! A profile picture shown large over the main window; a click anywhere or Esc closes it.

use crate::ui::theme;
use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::*, px,
};
use std::sync::Mutex;

static OPEN: Mutex<Option<String>> = Mutex::new(None);

/// Shows the picture at `url` large (nothing for an empty URL).
pub fn open(url: &str, cx: &mut App) {
    let url = url.trim();
    if url.is_empty() {
        return;
    }
    *OPEN.lock().unwrap() = Some(url.to_string());
    cx.refresh_windows();
}

pub fn close(cx: &mut App) {
    if OPEN.lock().unwrap().take().is_some() {
        cx.refresh_windows();
    }
}

/// Makes `el` open `url` large when clicked (zoom-in cursor); the click goes no further.
pub fn zoomable<E: InteractiveElement + StatefulInteractiveElement + Styled>(
    el: E,
    url: &str,
) -> E {
    let url = url.to_string();
    el.cursor(gpui::CursorStyle::PointingHand)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            open(&url, cx);
        })
}

pub fn overlay(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let url = OPEN.lock().unwrap().clone()?;
    let vp = window.viewport_size();
    // Longer side at most 70% of the window's shorter one, in a box of the picture's own shape (not all are square).
    let side = (f32::from(vp.width).min(f32::from(vp.height)) * 0.7).clamp(120., 640.);
    let (w, h) = match crate::ui::images::size(&url) {
        Some((w, h)) if w > 0 && h > 0 => {
            let scale = side / w.max(h) as f32;
            (w as f32 * scale, h as f32 * scale)
        }
        _ => (side, side),
    };
    let mut frame = div()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .rounded(px(theme::R_PANEL))
        .overflow_hidden()
        .bg(theme::ink(0.08))
        .shadow(vec![gpui::BoxShadow {
            color: theme::alpha(0x000000, 0.5),
            offset: gpui::point(px(0.), px(8.)),
            blur_radius: px(32.),
            spread_radius: px(0.),
        }]);
    if let Some(image) = crate::ui::images::get(&url, cx) {
        frame = frame.child(
            gpui::img(image)
                .size_full()
                .object_fit(gpui::ObjectFit::Contain),
        );
    }
    Some(
        div()
            .id("picture-view")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::alpha(0x000000, 0.72))
            .cursor(gpui::CursorStyle::PointingHand)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
                close(cx);
            })
            .child(crate::ui::widgets::pop_in("picture-view-in", frame))
            // Esc closes it, wherever the focus is.
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    |_, _, window, _| {
                        window.on_key_event(|e: &gpui::KeyDownEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture && e.keystroke.key == "escape"
                            {
                                cx.stop_propagation();
                                close(cx);
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
            .into_any_element(),
    )
}
