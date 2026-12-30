//! Editing the stream's title, category, language and mature flag in a window over the app, drawn by the root
//! ([`dialog`]); its fields are the chat panel's.

use super::ChatPanel;
use crate::{ui::theme, ui::widgets};
use gpui::{AnyView, App, Context, Entity, Render, Subscription, Window, div, prelude::*, px};
use std::cell::RefCell;

thread_local! {
    static OPEN: RefCell<Option<Entity<StreamEditor>>> = const { RefCell::new(None) };
}

pub struct StreamEditor {
    panel: Entity<ChatPanel>,
    _follow: Subscription,
}

/// Opens the editor on `panel`'s stream; called from the panel's handlers, so `panel` isn't updated here.
pub fn open(panel: Entity<ChatPanel>, cx: &mut App) {
    let editor = cx.new(|cx: &mut Context<StreamEditor>| StreamEditor {
        _follow: cx.observe(&panel, |_, _, cx| cx.notify()),
        panel,
    });
    OPEN.with(|o| *o.borrow_mut() = Some(editor));
    cx.refresh_windows();
}

pub fn close(cx: &mut App) {
    OPEN.with(|o| o.borrow_mut().take());
    cx.refresh_windows();
}

/// The editor over the window, for the root (None when closed).
pub fn dialog() -> Option<AnyView> {
    OPEN.with(|o| o.borrow().clone().map(AnyView::from))
}

impl Render for StreamEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card, picker) = self.panel.update(cx, |panel, cx| {
            let picker = panel
                .category_picking
                .then(|| panel.category_picker_card(cx));
            (panel.stream_editor_card(cx), picker)
        });
        let panel = self.panel.downgrade();
        // The category window: in the middle, over the editor; a click outside it goes back to the editor.
        let picker = picker.map(|picker| {
            let panel = panel.clone();
            div()
                .id("stream-cat-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p(px(theme::S6))
                .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = panel.update(cx, |p, cx| p.close_category_picker(cx));
                })
                .child(theme::veil())
                .child(widgets::pop_in(
                    "stream-cat-pop",
                    theme::float_pane_r(theme::R_PANEL + 2.)
                        .w(px(440.))
                        .max_w_full()
                        .max_h_full()
                        .p(px(theme::S6))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(picker),
                ))
        });
        div()
            .id("stream-editor-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme::S6))
            // A click outside cancels.
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                let _ = panel.update(cx, |p, cx| p.cancel_stream_edit(cx));
            })
            .child(theme::veil())
            .child(widgets::pop_in(
                "stream-editor-pop",
                theme::float_pane_r(theme::R_PANEL + 2.)
                    .w(px(480.))
                    .max_w_full()
                    .max_h_full()
                    .p(px(theme::S6))
                    // Clicks inside stay inside.
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(card),
            ))
            .children(picker)
    }
}
