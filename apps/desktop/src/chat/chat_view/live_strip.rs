//! The live strip over the top of the chat: the pinned message, the poll and the prediction in one
//! small frosted card, one at a time (tabs switch them). Hidden, it leaves a small green button per
//! item in the chat's header (as on mobile) that brings it back.

use super::{ChatPanel, small_glass_button};
use crate::{ui::theme, ui};
use gpui::{
    Animation, AnimationExt, ClickEvent, Context, ElementId, FontWeight, ParentElement,
    SharedString, Styled, div, prelude::*, px,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LiveTab {
    Pinned,
    Poll,
    Prediction,
    Goals,
}

impl LiveTab {
    fn icon(self) -> &'static str {
        match self {
            LiveTab::Pinned => "pin",
            LiveTab::Poll => "vote",
            LiveTab::Prediction => "trophy",
            LiveTab::Goals => "target",
        }
    }

    fn label(self) -> SharedString {
        match self {
            LiveTab::Pinned => tx!("chat_pinned_short", "Pinned"),
            LiveTab::Poll => tx!("chat_poll", "Poll"),
            LiveTab::Prediction => tx!("chat_prediction", "Prediction"),
            LiveTab::Goals => tx!("chat_goals", "Goals"),
        }
    }

    fn tint(self) -> u32 {
        match self {
            LiveTab::Pinned | LiveTab::Poll | LiveTab::Goals => theme::accent_hex(),
            LiveTab::Prediction => 0xa78bfa,
        }
    }
}

/// The tallest the strip's content gets (it scrolls inside past this).
const MAX_BODY: f32 = 200.;

impl ChatPanel {
    /// Brings `tab` forward, unfolded (a new pin, poll or prediction came).
    pub(super) fn show_live(&mut self, tab: LiveTab) {
        self.live_tab = tab;
        self.live_collapsed = false;
    }

    /// The channel's goals now (fetched when missing or stale).
    fn live_goals(&self, cx: &mut gpui::App) -> Vec<kciktv_core::api_chat::ChannelGoal> {
        self.slug()
            .map(|slug| crate::chat::goals::visible(&slug, cx))
            .unwrap_or_default()
    }

    /// What the strip has, in its order.
    fn live_tabs(&self, cx: &mut gpui::App) -> Vec<LiveTab> {
        let mut tabs = Vec::new();
        if self.pinned.is_some() {
            tabs.push(LiveTab::Pinned);
        }
        if self.poll.is_some() {
            tabs.push(LiveTab::Poll);
        }
        if self
            .prediction
            .as_ref()
            .is_some_and(|p| p.outcomes.len() >= 2)
        {
            tabs.push(LiveTab::Prediction);
        }
        if !self.live_goals(cx).is_empty() {
            tabs.push(LiveTab::Goals);
        }
        tabs
    }

    /// While the strip is hidden: a small green button per item, for the chat's header.
    pub(super) fn live_restore_buttons(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.live_collapsed {
            return None;
        }
        let tabs = self.live_tabs(cx);
        if tabs.is_empty() {
            return None;
        }
        let mut row = div().flex().items_center().gap(px(2.));
        for (i, tab) in tabs.into_iter().enumerate() {
            row = row.child(
                super::head_button(
                    ElementId::from(("live-restore", i)),
                    tab.icon(),
                    tab.label(),
                    true,
                )
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    panel.show_live(tab);
                    cx.notify();
                })),
            );
        }
        Some(row)
    }

    pub(super) fn live_strip(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.live_collapsed {
            return None;
        }
        let tabs = self.live_tabs(cx);
        let current = if tabs.contains(&self.live_tab) {
            self.live_tab
        } else {
            *tabs.first()?
        };

        // The tabs (one: just its name), then fold / unfold.
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(5.))
            .pt(px(4.))
            .pb(px(2.));
        for (i, tab) in tabs.iter().copied().enumerate() {
            let on = tab == current;
            let tint = gpui::rgb(tab.tint());
            head = head.child(
                div()
                    .id(ElementId::from(("live-tab", i)))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .h(px(20.))
                    .px(px(8.))
                    .rounded_full()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .when(on, |d| {
                        d.bg(theme::alpha(tab.tint(), 0.16)).text_color(tint)
                    })
                    .when(!on, |d| {
                        d.text_color(theme::muted())
                            .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                    })
                    .child(ui::icon(tab.icon(), 12.).text_color(if on {
                        tint.into()
                    } else {
                        theme::muted()
                    }))
                    .child(tab.label())
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.show_live(tab);
                        cx.notify();
                    })),
            );
        }
        head = head.child(div().flex_1()).child(
            small_glass_button("live-hide", "chevron-up", tx!("chat_hide", "Hide")).on_click(
                cx.listener(|panel, _: &ClickEvent, _, cx| {
                    panel.live_collapsed = true;
                    cx.notify();
                }),
            ),
        );

        let mut strip = div()
            .absolute()
            .top(px(4.))
            .left(px(theme::S2))
            .right(px(theme::S2))
            .flex()
            .flex_col()
            .rounded(px(theme::R_MD))
            // Frosted and a little see-through: the messages scroll on under it.
            .backdrop_blur(px(18.))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(theme::alpha(0x1e1e1e, 0.62), 0.),
                gpui::linear_color_stop(theme::alpha(0x141414, 0.52), 1.),
            ))
            .border_1()
            .border_color(theme::alpha(current.tint(), 0.22))
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.35),
                offset: gpui::point(px(0.), px(6.)),
                blur_radius: px(18.),
                spread_radius: px(-6.),
            }])
            .child(super::tint_rim(theme::R_MD, current.tint()))
            .occlude()
            .child(head);
        {
            let body = match current {
                LiveTab::Pinned => self.pinned_card(cx),
                LiveTab::Poll => self.poll_card(cx),
                LiveTab::Prediction => self.prediction_card(cx),
                LiveTab::Goals => {
                    let goals = self.live_goals(cx);
                    (!goals.is_empty()).then(|| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .pt(px(2.))
                            .children(goals.iter().map(|g| crate::chat::goals::row(g, cx)))
                    })
                }
            };
            if let Some(body) = body {
                strip = strip.child(
                    div()
                        .id("live-body")
                        .max_h(px(MAX_BODY))
                        .overflow_y_scroll()
                        .px(px(theme::S2 + 2.))
                        .pb(px(theme::S2))
                        .pt(px(2.))
                        .child(body)
                        .with_animation(
                            ElementId::Name(format!("live-body-{current:?}").into()),
                            Animation::new(Duration::from_millis(180))
                                .with_easing(gpui::ease_out_quint()),
                            |d, t| d.opacity(t),
                        ),
                );
            }
        }
        Some(strip)
    }
}
