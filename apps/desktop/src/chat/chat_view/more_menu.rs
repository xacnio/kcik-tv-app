//! The chat header's ⋯ button: a small menu of what has no button of its own (rules, captions, your chat
//! identity, the chat settings, pop-out); picking an entry opens its sheet.

use super::{ChatPanel, MENTION, Sheet};
use crate::{ui::theme, ui, ui::widgets};
use gpui::{
    App, Context, Corner, ElementId, FontWeight, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, WeakEntity, Window, div, prelude::*, px,
};
use gpui_component::Selectable;
use gpui_component::popover::Popover;

type Entry = (&'static str, SharedString, Sheet, usize);

/// The ⋯ button: flat, lit while its menu or a sheet from it is open.
#[derive(IntoElement)]
struct MoreTrigger {
    open: bool,
    lit: bool,
}

impl Selectable for MoreTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for MoreTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on = self.open || self.lit;
        div()
            .id("chat-more")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded(px(theme::R_SM))
            .cursor_pointer()
            .when(on, |d| d.bg(theme::selected()))
            .hover(|s| s.bg(theme::hover()))
            .active(|s| s.bg(theme::pressed()))
            .child(ui::icon("ellipsis", 18.).text_color(if on {
                theme::accent()
            } else {
                theme::muted()
            }))
            .when(!self.open, |d| {
                d.tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new(tx!("chat_tip_menu", "Chat menu"))
                        .build(window, cx)
                })
            })
    }
}

/// One entry of the menu: icon, label, a count when there is one.
fn row(
    id: ElementId,
    icon: &'static str,
    label: SharedString,
    count: usize,
    on: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(32.))
        .px(px(10.))
        .rounded(px(theme::R_MD))
        .text_sm()
        .cursor_pointer()
        .text_color(if on { theme::text() } else { theme::muted() })
        .when(on, |d| d.bg(theme::selected()))
        .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
        .child(ui::glyph(
            icon,
            15.,
            if on { theme::accent() } else { theme::dim() },
        ))
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when(count > 0, |d| {
            d.child(
                div()
                    .px(px(6.))
                    .rounded_full()
                    .bg(gpui::rgb(MENTION))
                    .text_color(theme::on_accent())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .child(SharedString::from(count.min(99).to_string())),
            )
        })
}

impl ChatPanel {
    pub(super) fn more_menu(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let panel: WeakEntity<ChatPanel> = cx.entity().downgrade();
        let entries: Vec<Entry> = self.menu_entries();
        let current = self.sheet;
        // Lit while a sheet it opens is open.
        let lit = current.is_some_and(|s| {
            s == Sheet::Settings || entries.iter().any(|(_, _, sheet, _)| *sheet == s)
        });
        let can_pop_out = self.can_pop_out;
        Popover::new("chat-more-menu")
            .appearance(false)
            .anchor(Corner::TopRight)
            .trigger(MoreTrigger { open: false, lit })
            .content(move |_, _, cx| {
                let menu = cx.entity().downgrade();
                let pick = |sheet: Sheet| {
                    let panel = panel.clone();
                    let menu = menu.clone();
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        let _ = menu.update(cx, |menu, cx| menu.dismiss(window, cx));
                        let _ = panel.update(cx, |panel, cx| {
                            if panel.sheet == Some(sheet) {
                                panel.close_sheet(cx)
                            } else {
                                panel.open_sheet(sheet, cx)
                            }
                        });
                    }
                };
                let mut list = div().flex().flex_col().gap(px(1.));
                for (i, (icon, label, sheet, count)) in entries.iter().cloned().enumerate() {
                    list = list.child(
                        row(
                            ElementId::from(("chat-more-item", i)),
                            icon,
                            label,
                            count,
                            current == Some(sheet),
                        )
                        .on_click(pick(sheet)),
                    );
                }
                list = list
                    .child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(theme::edge()))
                    .child(
                        row(
                            "chat-more-settings".into(),
                            "sliders-horizontal",
                            tx!("chat_settings", "Chat settings"),
                            0,
                            current == Some(Sheet::Settings),
                        )
                        .on_click(pick(Sheet::Settings)),
                    );
                if can_pop_out {
                    let panel = panel.clone();
                    let menu = menu.clone();
                    list = list.child(
                        row(
                            "chat-more-pop-out".into(),
                            "picture-in-picture-2",
                            tx!("chat_pop_out", "Open in a window"),
                            0,
                            false,
                        )
                        .on_click(move |_, window, cx| {
                            let _ = menu.update(cx, |menu, cx| menu.dismiss(window, cx));
                            let _ =
                                panel.update(cx, |_, cx| cx.emit(super::ChatPanelEvent::PopOut));
                        }),
                    );
                }
                widgets::pop_in(
                    "chat-more-pop",
                    theme::menu_pane()
                        .relative()
                        .child(theme::rim(theme::R_FLOAT))
                        .w(px(236.))
                        .mt(px(4.))
                        .p(px(5.))
                        .child(list),
                )
            })
            .into_any_element()
    }
}
