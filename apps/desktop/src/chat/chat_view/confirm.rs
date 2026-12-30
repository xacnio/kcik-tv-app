//! A confirm step before an action that can't be undone: the button only asks ([`ChatPanel::ask_confirm`]) and
//! an "are you sure?" row under it ([`ChatPanel::confirm_row`]) does it. One question is open at a time;
//! asking again for the same key takes it back.

use super::ChatPanel;
use crate::{ui::theme, ui, ui::widgets};
use gpui::{
    ClickEvent, Context, ElementId, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*, px,
};
use std::rc::Rc;

type Action = Rc<dyn Fn(&mut ChatPanel, &mut Context<ChatPanel>)>;

/// The question waiting for an answer.
pub(crate) struct PendingConfirm {
    key: SharedString,
    message: SharedString,
    label: SharedString,
    danger: bool,
    action: Action,
}

impl ChatPanel {
    /// Asks before `action`: the [`confirm_row`](Self::confirm_row) for `key` shows `label` on its button (red when `danger`).
    pub(crate) fn ask_confirm(
        &mut self,
        key: impl Into<SharedString>,
        message: impl Into<SharedString>,
        label: impl Into<SharedString>,
        danger: bool,
        action: impl Fn(&mut ChatPanel, &mut Context<ChatPanel>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let key = key.into();
        if self.extras.confirm.as_ref().is_some_and(|c| c.key == key) {
            self.extras.confirm = None;
        } else {
            self.extras.confirm = Some(PendingConfirm {
                key,
                message: message.into(),
                label: label.into(),
                danger,
                action: Rc::new(action),
            });
        }
        cx.notify();
    }

    /// Whether the question for `key` is open (the asking button can look pressed).
    pub(crate) fn confirm_open(&self, key: &str) -> bool {
        self.extras
            .confirm
            .as_ref()
            .is_some_and(|c| c.key.as_ref() == key)
    }

    /// Drops an open question (the sheet closed, the subject changed).
    pub(crate) fn cancel_confirm(&mut self) {
        self.extras.confirm = None;
    }

    /// The "are you sure?" row for `key` while its question is open: the question, Cancel, and the action button.
    pub(crate) fn confirm_row(
        &self,
        key: &str,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let c = self
            .extras
            .confirm
            .as_ref()
            .filter(|c| c.key.as_ref() == key)?;
        let tint = if c.danger {
            theme::danger()
        } else {
            theme::warning()
        };
        let hex = |c: gpui::Rgba| {
            ((c.r * 255.) as u32) << 16 | ((c.g * 255.) as u32) << 8 | (c.b * 255.) as u32
        };
        let id = |what: &str| ElementId::Name(format!("confirm-{what}-{key}").into());
        let yes = if c.danger {
            widgets::danger_button(id("yes"), Some("check"), c.label.clone())
        } else {
            widgets::primary_button_icon(id("yes"), Some("check"), c.label.clone())
        };
        Some(
            div()
                .id(id("row"))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(theme::S2))
                .px(px(theme::S3))
                .py(px(theme::S2))
                .rounded(px(theme::R_MD))
                .bg(theme::alpha(hex(tint), 0.1))
                .border_1()
                .border_color(theme::alpha(hex(tint), 0.35))
                .occlude()
                .child(ui::icon("triangle-alert", 14.).text_color(tint))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(140.))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text())
                        .child(c.message.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            widgets::ghost_button(id("no"), None, crate::system::i18n::t("cancel"))
                                .h(px(28.))
                                .px(px(10.))
                                .text_xs()
                                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                    panel.extras.confirm = None;
                                    cx.notify();
                                })),
                        )
                        .child(yes.h(px(28.)).px(px(10.)).text_xs().on_click(cx.listener(
                            |panel, _: &ClickEvent, _, cx| {
                                if let Some(c) = panel.extras.confirm.take() {
                                    (c.action)(panel, cx);
                                }
                                cx.notify();
                            },
                        ))),
                )
                .into_any_element(),
        )
    }
}
