//! The chat's own settings, in a drawer under the messages: what changes here shows on the lines above
//! right away (the Settings page has the same ones, away from any chat).

use super::sheets::section_card;
use super::{ChatPanel, glass_button};
use crate::root::{Route, go};
use crate::pages::settings::{self, EntryAnimation, Settings};
use crate::{ui::theme, ui::widgets};
use gpui::{
    AnyElement, Context, Div, ElementId, IntoElement, ParentElement, SharedString, Styled,
    WeakEntity, div, prelude::*, px,
};
use gpui_component::Sizable;
use gpui_component::switch::Switch;

/// The text sizes offered (as on the Settings page).
const FONT_MIN: f32 = 10.;
const FONT_MAX: f32 = 24.;

/// Changes a setting and redraws the chat with it.
fn apply(panel: &WeakEntity<ChatPanel>, change: impl FnOnce(&mut Settings), cx: &mut gpui::App) {
    settings::update(change);
    let _ = panel.update(cx, |_, cx| cx.notify());
}

/// A label with a switch at its end.
fn toggle(
    panel: &WeakEntity<ChatPanel>,
    id: &'static str,
    label: SharedString,
    on: bool,
    set: fn(&mut Settings, bool),
) -> Div {
    let panel = panel.clone();
    div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .min_h(px(28.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(theme::text())
                .child(label),
        )
        .child(
            Switch::new(id)
                .checked(on)
                .small()
                .on_click(move |on, _, cx| {
                    let on = *on;
                    apply(&panel, |s| set(s, on), cx);
                }),
        )
}

/// A label over a row of chips, one of them chosen.
fn choice<T: Copy + PartialEq + 'static>(
    panel: &WeakEntity<ChatPanel>,
    id: &'static str,
    label: SharedString,
    current: T,
    options: Vec<(T, SharedString)>,
    set: fn(&mut Settings, T),
) -> Div {
    let mut chips = div().flex().flex_wrap().gap(px(4.));
    for (i, (value, text)) in options.into_iter().enumerate() {
        let panel = panel.clone();
        chips = chips.child(
            widgets::chip(ElementId::from((id, i)), text, value == current)
                .h(px(26.))
                .px(px(9.))
                .text_xs()
                .on_click(move |_, _, cx| apply(&panel, |s| set(s, value), cx)),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_sm().text_color(theme::text()).child(label))
        .child(chips)
}

impl ChatPanel {
    pub(super) fn settings_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let panel = cx.entity().downgrade();
        let s = settings::get();
        let c = &s.chat;

        let size = s.chat_font_size;
        let step = |id: &'static str, icon: &'static str, tip: SharedString, by: f32| {
            let panel = panel.clone();
            let next = (size + by).clamp(FONT_MIN, FONT_MAX);
            glass_button(id, icon, tip, false)
                .size(px(28.))
                .when(next == size, |d| d.opacity(0.4))
                .on_click(move |_, _, cx| {
                    apply(&panel, |s| s.chat_font_size = next, cx);
                })
        };
        let text_size = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(theme::text())
                    .child(tx!("settings_text_size", "Text size")),
            )
            .child(step(
                "prefs-font-down",
                "minus",
                tx!("chat_prefs_smaller", "Smaller"),
                -1.,
            ))
            .child(
                div()
                    .w(px(44.))
                    .text_center()
                    .text_sm()
                    .font_family(theme::FONT_MONO)
                    .text_color(theme::muted())
                    .child(SharedString::from(format!("{size:.0} px"))),
            )
            .child(step(
                "prefs-font-up",
                "plus",
                tx!("chat_prefs_larger", "Larger"),
                1.,
            ));
        let mut look = section_card("a-large-small", tx!("chat_prefs_look", "Appearance"))
            .child(text_size)
            .child(choice(
                &panel,
                "prefs-emote-size",
                tx!("settings_emote_size", "Emote size"),
                c.emote_scale,
                vec![
                    (0.75, tx!("settings_small", "Small")),
                    (1.0, tx!("settings_normal", "Normal")),
                    (1.4, tx!("settings_large", "Large")),
                    (2.0, tx!("settings_huge", "Huge")),
                ],
                |s, v| s.chat.emote_scale = v,
            ))
            .child(toggle(
                &panel,
                "prefs-timestamps",
                tx!("settings_timestamps", "Timestamps"),
                s.chat_timestamps,
                |s, v| s.chat_timestamps = v,
            ));
        if s.chat_timestamps {
            look = look.child(toggle(
                &panel,
                "prefs-seconds",
                tx!("settings_seconds", "Seconds in timestamps"),
                c.timestamp_seconds,
                |s, v| s.chat.timestamp_seconds = v,
            ));
        }

        let motion = section_card("sparkle", tx!("chat_prefs_motion", "Motion"))
            .child(toggle(
                &panel,
                "prefs-animated",
                tx!("settings_animated_emotes", "Animated emotes"),
                c.animated_emotes,
                |s, v| s.chat.animated_emotes = v,
            ))
            .child(toggle(
                &panel,
                "prefs-badges",
                tx!("battery_animated_badges", "Animated Subscriber Badges"),
                c.subscriber_badges_animated,
                |s, v| s.chat.subscriber_badges_animated = v,
            ))
            .child(toggle(
                &panel,
                "prefs-floating",
                tx!("chat_settings_floating_emotes", "Floating Emotes"),
                c.floating_emotes,
                |s, v| s.chat.floating_emotes = v,
            ))
            .child(toggle(
                &panel,
                "prefs-combos",
                tx!("settings_emote_combos", "Emote combos"),
                c.emote_combos,
                |s, v| s.chat.emote_combos = v,
            ))
            .child(toggle(
                &panel,
                "prefs-quick",
                tx!("settings_quick_emotes", "Quick emote bar"),
                c.quick_emotes,
                |s, v| s.chat.quick_emotes = v,
            ))
            .child(toggle(
                &panel,
                "prefs-quick-animated",
                tx!(
                    "battery_animated_quick_panel",
                    "Animated Emotes (Quick Bar)"
                ),
                c.quick_emotes_animated,
                |s, v| s.chat.quick_emotes_animated = v,
            ))
            .child(choice(
                &panel,
                "prefs-emote-fps",
                tx!("battery_chat_emote_fps", "Emote frame rate (FPS)"),
                c.emote_fps,
                vec![(15, "15".into()), (30, "30".into()), (60, "60".into())],
                |s, v| s.chat.emote_fps = v,
            ))
            .child(toggle(
                &panel,
                "prefs-pinned-gifts",
                tx!("show_pinned_gifts", "Pinned Gifts"),
                c.show_pinned_gifts,
                |s, v| s.chat.show_pinned_gifts = v,
            ))
            .child(toggle(
                &panel,
                "prefs-leaderboard",
                tx!("chat_leaderboard", "Leaderboard"),
                c.show_leaderboard,
                |s, v| s.chat.show_leaderboard = v,
            ))
            .child({
                let panel = panel.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text())
                            .child(tx!("settings_entry_animation", "New message animation")),
                    )
                    .child(div().flex().child(crate::ui::filter_bar::choice_menu(
                        "prefs-entry",
                        "sparkles",
                        c.animation,
                        EntryAnimation::options(),
                        move |v, _, cx| {
                            apply(
                                &panel,
                                |s| {
                                    s.chat.animation = v;
                                    s.chat.fade_in = v != EntryAnimation::None;
                                },
                                cx,
                            )
                        },
                    )))
            })
            .child(choice(
                &panel,
                "prefs-refresh",
                tx!("settings_refresh_rate", "Refresh rate"),
                c.refresh_ms,
                vec![
                    (50, tx!("settings_instant", "Instant")),
                    (120, tx!("settings_fast", "Fast")),
                    (300, tx!("settings_normal", "Normal")),
                    (1000, tx!("settings_slow", "Slow")),
                ],
                |s, v| s.chat.refresh_ms = v,
            ));

        let highlights = section_card("sparkles", tx!("settings_highlights", "Chat highlights"))
            .child(toggle(
                &panel,
                "prefs-hl-own",
                tx!("settings_hl_own", "My messages"),
                c.highlight_own,
                |s, v| s.chat.highlight_own = v,
            ))
            .child(toggle(
                &panel,
                "prefs-hl-mention",
                tx!("settings_hl_mentions", "Mentions of me"),
                c.highlight_mentions,
                |s, v| s.chat.highlight_mentions = v,
            ))
            .child(toggle(
                &panel,
                "prefs-hl-mods",
                tx!("settings_hl_mods", "Moderators"),
                c.highlight_mods,
                |s, v| s.chat.highlight_mods = v,
            ))
            .child(toggle(
                &panel,
                "prefs-hl-vips",
                tx!("settings_hl_vips", "VIPs"),
                c.highlight_vips,
                |s, v| s.chat.highlight_vips = v,
            ))
            .child(toggle(
                &panel,
                "prefs-hl-ogs",
                tx!("settings_hl_ogs", "OGs"),
                c.highlight_ogs,
                |s, v| s.chat.highlight_ogs = v,
            ))
            .child(toggle(
                &panel,
                "prefs-hl-colour",
                tx!("settings_hl_name_colour", "Use the name colour"),
                c.highlight_name_color,
                |s, v| s.chat.highlight_name_color = v,
            ))
            .child(toggle(
                &panel,
                "prefs-hl-fill",
                tx!("settings_hl_fill", "Filled background"),
                c.highlight_fill,
                |s, v| s.chat.highlight_fill = v,
            ))
            .child(toggle(
                &panel,
                "prefs-nick",
                tx!("chat_settings_nick_detection", "Nick Detection"),
                c.nick_detection,
                |s, v| s.chat.nick_detection = v,
            ));

        let root = self.root.clone();
        let all = super::sheets::menu_item(
            "prefs-all",
            "settings",
            tx!("chat_prefs_all", "All settings"),
            0,
        )
        .on_click(move |_, _, cx| go(&root, Route::Settings, cx));
        // Side by side where there is room (under the player), one under another in the chat.
        let column = |card: Div| card.flex_1().flex_basis(px(250.)).min_w(px(250.));
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::S2))
                    .child(column(look))
                    .child(column(motion))
                    .child(column(highlights)),
            )
            .child(all)
            .into_any_element()
    }
}
