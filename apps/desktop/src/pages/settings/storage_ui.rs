//! Settings › Storage: downloaded models and unfinished downloads with their sizes, deleted one by one or all
//! at once.

use super::SettingsPage;
use crate::system::i18n::{t, tf};
use crate::system::storage::{self, Kind};
use crate::{ui::theme, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, ParentElement, Styled, div, prelude::*, px,
};

impl SettingsPage {
    pub(super) fn storage_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let busy = storage::busy();
        if busy {
            self.tick_captions(cx);
        }
        let items = storage::items();
        let total: u64 = items.iter().map(|i| i.bytes).sum();
        let mut rows = Vec::new();

        let confirm = self.storage_confirm;
        let all: Vec<std::path::PathBuf> = items.iter().map(|i| i.path.clone()).collect();
        let mut actions = div().flex().flex_wrap().items_center().gap(px(theme::S2));
        if let Some(folder) = storage::folder() {
            actions = actions.child(
                widgets::ghost_button("storage-open", Some("folder-open"), t("storage_open"))
                    .h(px(30.))
                    .on_click(move |_: &ClickEvent, _, cx| cx.open_with_system(&folder)),
            );
        }
        if !items.is_empty() && !busy {
            actions = actions.child(if confirm {
                widgets::danger_button(
                    "storage-clear-yes",
                    Some("trash-2"),
                    t("storage_clear_confirm"),
                )
                .h(px(30.))
                .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                    page.storage_confirm = false;
                    storage::remove(all.clone());
                    cx.notify();
                }))
            } else {
                widgets::ghost_button("storage-clear", Some("trash-2"), t("storage_clear"))
                    .h(px(30.))
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.storage_confirm = true;
                        cx.notify();
                    }))
            });
        }
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S4))
                .py(px(theme::S3))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(tf("storage_total", &[&storage::human(total)])),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted())
                                .child(t("storage_hint")),
                        ),
                )
                .child(actions)
                .into_any_element(),
        );
        if busy {
            rows.push(
                widgets::notice("loader", theme::accent(), t("storage_deleting"))
                    .into_any_element(),
            );
        }
        if items.is_empty() {
            rows.push(
                div()
                    .py(px(theme::S4))
                    .text_sm()
                    .text_color(theme::muted())
                    .child(t("storage_empty"))
                    .into_any_element(),
            );
        }

        for (ix, item) in items.into_iter().enumerate() {
            let path = item.path.clone();
            rows.push(
                div()
                    .id(("storage-item", ix))
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .py(px(theme::S2))
                    .border_t_1()
                    .border_color(theme::edge())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_sm().truncate().child(item.name))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .child(kind_label(item.kind)),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .text_color(theme::muted())
                            .child(storage::human(item.bytes)),
                    )
                    .child(
                        widgets::icon_button("storage-item-remove", "trash-2", t("storage_remove"))
                            .when(busy, |d| d.opacity(0.4))
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                if !storage::busy() {
                                    page.storage_confirm = false;
                                    storage::remove(vec![path.clone()]);
                                    cx.notify();
                                }
                            })),
                    )
                    .into_any_element(),
            );
        }
        rows
    }
}

fn kind_label(kind: Kind) -> gpui::SharedString {
    t(match kind {
        Kind::Speech => "storage_kind_speech",
        Kind::Voice => "storage_kind_voice",
        Kind::Instant => "storage_kind_instant",
        Kind::Translation => "storage_kind_translation",
        Kind::Partial => "storage_kind_partial",
        Kind::Other => "storage_kind_other",
    })
}
