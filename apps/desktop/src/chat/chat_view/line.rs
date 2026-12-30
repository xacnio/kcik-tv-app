//! Drawing one chat line: time, badges, name, the pre-tokenized text with emotes, mentions and links,
//! highlights, event cards, emote combos and hover actions. Everything was prepared on arrival; this only
//! builds elements, with settings read once per frame (`View`).

use super::{ChatLine, ChatPanel, MENTION, SendStatus, Sheet, Token, entry, frames};
use crate::pages::settings::EntryAnimation;
use crate::{chat::badges, ui::images, ui::theme, ui};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, IntoElement,
    ParentElement, SharedString, Styled, Window, div, img, prelude::*, px,
};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_component::tooltip::Tooltip;
use kciktv_core::chat::events::ContentPart;
use std::sync::Arc;

/// Default highlight colours (your own messages use the accent).
const MOD: u32 = 0xffd700;
const VIP: u32 = 0xff00ff;
const OG: u32 = 0xb388ff;
/// The "AI Mod" tag on a message Kick's AI moderation removed.
const AI_MOD: u32 = 0xffc107;

/// The text of content parts, emotes as their names.
pub(super) fn plain(parts: &[ContentPart]) -> String {
    parts
        .iter()
        .map(|p| match p {
            ContentPart::Text(t) => t.as_str(),
            ContentPart::Emote { name, .. } => name.as_str(),
        })
        .collect()
}

pub(super) fn local_time(ms: i64, seconds: bool) -> String {
    use chrono::TimeZone;
    let format = if seconds { "%H:%M:%S" } else { "%H:%M" };
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.format(format).to_string())
        .unwrap_or_default()
}

pub(super) fn local_date(ms: i64) -> String {
    use chrono::TimeZone;
    // chrono's month names are English only: other languages get the numeric date.
    let pattern = if crate::system::i18n::language() == "en" {
        "%d %b %Y"
    } else {
        "%d.%m.%Y"
    };
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.format(pattern).to_string())
        .unwrap_or_default()
}

impl ChatPanel {
    /// The channel's subscriber badge for `months` (the highest threshold not above it).
    pub(super) fn sub_badge(&self, months: i64) -> Option<&SharedString> {
        self.sub_badges
            .iter()
            .rev()
            .find(|(m, _)| *m <= months)
            .map(|(_, url)| url)
    }

    /// A badge as Kick draws it: the channel's subscriber art, or the built-in one.
    pub(super) fn badge(
        &self,
        kind: &str,
        count: Option<i64>,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let url = if kind == "subscriber" {
            self.sub_badge(count.unwrap_or(1)).cloned()
        } else {
            None
        };
        // A channel's badge moves on the chat's clock, like emotes.
        let clock = self.view.badges_animated.then_some(self.anim_ms);
        let (badge, moves) = badges::badge_at(
            kind,
            count,
            url.as_ref().map(|u| u.as_ref()),
            px(size),
            clock,
            cx,
        )?;
        if moves {
            self.moving.set(true);
        }
        Some(badge)
    }

    /// A badge with its name as a tooltip (cards and lists, not chat lines).
    pub(super) fn badge_with_tip(
        &self,
        id: (&'static str, usize),
        kind: &str,
        count: Option<i64>,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let badge = self.badge(kind, count, size, cx)?;
        let mut tip: SharedString = badges::label(kind);
        if kind == "subscriber" {
            if let Some(m) = count.filter(|m| *m > 0) {
                tip = format!("{tip} · {}", txf!("chat_months", "%d months", m)).into();
            }
        }
        Some(
            div()
                .id(id)
                .flex_none()
                .child(badge)
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .into_any_element(),
        )
    }

    /// The highlight a line gets, if any: own, mention, mod, VIP, OG (first that applies).
    fn highlight(&self, line: &ChatLine) -> Option<Hsla> {
        if line.notice || line.deleted {
            return None;
        }
        let v = &self.view;
        let mine = v.me != 0 && v.me == line.sender_id;
        let default = if mine && v.hl_own {
            theme::accent_hex()
        } else if line.mention && v.hl_mention {
            MENTION
        } else if (line.has_badge("moderator") || line.has_badge("broadcaster")) && v.hl_mods {
            MOD
        } else if line.has_badge("vip") && v.hl_vips {
            VIP
        } else if line.has_badge("og") && v.hl_ogs {
            OG
        } else {
            return None;
        };
        // A mention keeps its own colour, so it stands out from the sender's.
        let own_color = (v.hl_name && !(line.mention && !mine))
            .then(|| {
                line.color
                    .as_deref()
                    .filter(|c| c.starts_with('#') && c.len() >= 7)
                    .map(|c| theme::name_color(Some(c)))
            })
            .flatten();
        Some(own_color.unwrap_or_else(|| gpui::rgb(default).into()))
    }

    /// Badges, name and content of a line (also used for the pinned card and user card).
    pub(super) fn line_body(&self, line: &Arc<ChatLine>, cx: &mut Context<Self>) -> gpui::Div {
        self.line_body_at(line, self.view.size, self.view.emote_h, false, cx)
    }

    /// Delete, a 10 minute timeout and ban (a second click within a few seconds) at a line's start, as in Kick's mod view.
    fn quick_mod(&self, line: &Arc<ChatLine>, size: f32, cx: &mut Context<Self>) -> gpui::Div {
        let seq = line.seq as usize;
        let icon = (size * 1.05).round();
        let button =
            |id: &'static str, name: &'static str, tip: SharedString, tint: Option<gpui::Hsla>| {
                div()
                    .id((id, seq))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(icon + 6.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .child(
                        ui::icon(name, icon)
                            .text_color(tint.unwrap_or_else(|| theme::muted().into())),
                    )
            };
        let armed = self.ban_armed.is_some_and(|(s, at)| {
            s == line.seq && at.elapsed() < std::time::Duration::from_secs(4)
        });
        let (l, name) = (line.clone(), line.name.to_string());
        let n = name.clone();
        let card = line.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(1.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                button("quick-del", "trash-2", tx!("delete", "Delete"), None).on_click(
                    cx.listener(move |panel, _: &ClickEvent, _, cx| panel.delete_line(&l, cx)),
                ),
            )
            .child(
                button(
                    "quick-timeout",
                    "hourglass",
                    txf!("chat_timeout_for", "Timeout %s", super::span(600)),
                    None,
                )
                .on_click(
                    cx.listener(move |panel, _: &ClickEvent, _, cx| panel.timeout(&n, 10, cx)),
                ),
            )
            .child(
                button(
                    "quick-ban",
                    "ban",
                    if armed {
                        tx!("chat_ban_click_again", "Click again to ban")
                    } else {
                        tx!("chat_ban_right_click", "Ban (right-click: with a reason)")
                    },
                    armed.then(|| theme::danger().into()),
                )
                .when(armed, |d| d.bg(theme::alpha(0xef4444, 0.18)))
                // Right-click: the user's card, its ban reason ready to type (cross-ban is there too).
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |panel, _: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        panel.ban_armed = None;
                        panel.open_user_from_line(&card, cx);
                        panel.forms.ban_reason.update(cx, |i, cx| i.focus(window, cx));
                        cx.notify();
                    }),
                )
                .on_click(cx.listener({
                    let seq = line.seq;
                    move |panel, _: &ClickEvent, _, cx| {
                        let armed = panel.ban_armed.is_some_and(|(s, at)| {
                            s == seq && at.elapsed() < std::time::Duration::from_secs(4)
                        });
                        if armed {
                            panel.ban_armed = None;
                            panel.ban(&name, None, cx);
                        } else {
                            panel.ban_armed = Some((seq, std::time::Instant::now()));
                            // Disarms by itself.
                            cx.spawn(async move |this, cx| {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_secs(4))
                                    .await;
                                let _ = this.update(cx, |panel, cx| {
                                    if panel.ban_armed.is_some_and(|(s, _)| s == seq) {
                                        panel.ban_armed = None;
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        }
                        cx.notify();
                    }
                })),
            )
    }

    /// [`Self::line_body`] at text `size` with emotes `emote_h` tall (the pinned card is smaller).
    pub(super) fn line_body_at(
        &self,
        line: &Arc<ChatLine>,
        size: f32,
        emote_h: f32,
        quick: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let v = &self.view;
        let seq = line.seq as usize;
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(4.))
            .text_size(px(size))
            .line_height(px(size * 1.5));
        // The mod view: quick actions first, on others' sent messages.
        if quick
            && !line.notice
            && !line.deleted
            && !line.id.is_empty()
            && !line.id.starts_with("local_")
            && (v.me == 0 || line.sender_id != v.me)
        {
            row = row.child(self.quick_mod(line, size, cx));
        }
        if v.timestamps {
            row = row.child(
                div()
                    .text_size(px(size * 0.78))
                    .font_family(theme::FONT_MONO)
                    .text_color(theme::dim())
                    .child(if v.seconds {
                        line.time_s.clone()
                    } else {
                        line.time.clone()
                    }),
            );
        }
        if line.notice {
            return row
                .text_color(theme::muted())
                .text_size(px(size * 0.92))
                .italic()
                .child(line.plain.clone());
        }
        let badge_size = (size * 1.25).round();
        // As kick.com orders and counts them (see `shown_badges`).
        for badge in &line.shown {
            if let Some(badge) = self.shown_badge(badge, badge_size, cx) {
                row = row.child(badge);
            }
        }
        let card_line = line.clone();
        row = row.child(
            div()
                .id(("chat-name", seq))
                .font_weight(FontWeight::BOLD)
                .text_color(theme::name_color(line.color.as_deref()))
                .cursor_pointer()
                .hover(|s| s.underline())
                .child(line.name.clone())
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    // Not also a click on what holds the line (the pinned card folds on a click).
                    cx.stop_propagation();
                    panel.open_user_from_line(&card_line, cx)
                })),
        );
        row = row.child(div().ml(px(-3.)).text_color(theme::dim()).child(":"));
        // A deleted message stays, struck through and dimmed, with "(Deleted)" and, if Kick's AI removed it, an
        // "AI Mod" tag and the rules it broke.
        if line.deleted {
            row = self.tokens_into(
                row.text_color(theme::dim()),
                &line.tokens,
                ("chat-link", seq),
                emote_h,
                true,
                cx,
            );
            row = row.child(
                div()
                    .italic()
                    .text_color(gpui::rgb(0x8a8a8a))
                    .child(tx!("chat_deleted_label", "(Deleted)")),
            );
            if line.ai_moderated {
                row = row.child(
                    div()
                        .px(px(5.))
                        .rounded(px(4.))
                        .bg(gpui::rgb(AI_MOD))
                        .text_color(gpui::rgb(0x000000))
                        .text_size(px(size * 0.8))
                        .font_weight(FontWeight::BOLD)
                        .child(tx!("chat_ai_mod", "AI Mod")),
                );
                for rule in &line.violated_rules {
                    row = row.child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::text())
                            .child(SharedString::from(format!("[{rule}]"))),
                    );
                }
            }
            return row;
        }
        let failed = line.status == SendStatus::Failed;
        row = self.tokens_into(
            row.when(failed, |r| r.text_color(theme::danger())),
            &line.tokens,
            ("chat-link", seq),
            emote_h,
            false,
            cx,
        );
        if line.status == SendStatus::Sending {
            row = row.child(
                div()
                    .id(("chat-sending", seq))
                    .child(ui::icon("clock", (size * 0.85).round()).text_color(theme::dim()))
                    .tooltip(|window, cx| {
                        Tooltip::new(tx!("chat_msg_sending", "Sending…")).build(window, cx)
                    }),
            );
        }
        if line.combo > 1 {
            row = row.child(
                div()
                    .px(px(6.))
                    .rounded_full()
                    .bg(theme::accent_soft())
                    .text_color(theme::accent())
                    .text_size(px(size * 0.85))
                    .font_weight(FontWeight::BOLD)
                    .child(SharedString::from(format!("×{}", line.combo))),
            );
        }
        row
    }

    /// One of a line's badges (see `shown_badges`).
    fn shown_badge(
        &self,
        badge: &super::ShownBadge,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match badge {
            super::ShownBadge::Global(name, url) => self.global_badge(name, url.as_ref(), size, cx),
            super::ShownBadge::Role(kind, count) => self.badge(kind, *count, size, cx),
        }
    }

    /// A global badge (`badges_v2`): the built-in art for known names (a sub gifter's own picture first), else its picture.
    fn global_badge(
        &self,
        name: &str,
        url: Option<&SharedString>,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let url = url.map(|u| u.as_ref());
        match name {
            "verified" | "staff" | "og" | "sidekick" | "bot" => {
                badges::badge(name, None, None, px(size), cx)
            }
            "sub_gifter" if url.is_none() => badges::badge(name, None, None, px(size), cx),
            _ => {
                let clock = self.view.badges_animated.then_some(self.anim_ms);
                let (badge, moves) = badges::badge_at(name, None, Some(url?), px(size), clock, cx)?;
                if moves {
                    self.moving.set(true);
                }
                Some(badge)
            }
        }
    }

    /// Message tokens into `row`: words, mentions, links (ids from `link_id`), emotes `emote_h` tall; `struck` for deleted.
    pub(super) fn tokens_into(
        &self,
        mut row: gpui::Div,
        tokens: &[Token],
        link_id: (&'static str, usize),
        emote_h: f32,
        struck: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let v = &self.view;
        let (id_name, base) = link_id;
        for (k, token) in tokens.iter().enumerate() {
            row =
                match token {
                    // A very long word gets the row's width as its limit, so it breaks instead of running out of the panel.
                    Token::Word(w) if w.len() > 24 || struck => row.child(
                        div()
                            .max_w_full()
                            .when(struck, |d| d.line_through())
                            .child(w.clone()),
                    ),
                    Token::Word(w) => row.child(w.clone()),
                    Token::Mention(w, at_me) => row.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(*at_me && !struck, |d| d.text_color(gpui::rgb(MENTION)))
                            .when(struck, |d| d.line_through())
                            .child(w.clone()),
                    ),
                    Token::Link(text, url) => {
                        let url = url.clone();
                        // Right-click: open or copy the link.
                        let (open_url, copy_url) = (url.to_string(), url.to_string());
                        let panel = cx.weak_entity();
                        let link = div()
                            .id("link")
                            .max_w_full()
                            .text_color(theme::accent())
                            .underline()
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme::accent_hover()))
                            .child(short_link(text))
                            .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                panel.open_link(&url, cx)
                            }));
                        row.child(div().id((id_name, base * 256 + k)).max_w_full().child(
                            link.context_menu(move |menu, _, _| {
                                let (open_url, copy_url, panel) =
                                    (open_url.clone(), copy_url.clone(), panel.clone());
                                menu.item(
                                    PopupMenuItem::new(crate::system::i18n::t("chat_link_open"))
                                        .icon(crate::ui::cards::Lucide("external-link"))
                                        .on_click(move |_, _, cx| {
                                            drop(panel.update(cx, |panel, cx| {
                                                panel.open_link(&open_url, cx)
                                            }))
                                        }),
                                )
                                .item(
                                    PopupMenuItem::new(crate::system::i18n::t("copy_link"))
                                        .icon(crate::ui::cards::Lucide("copy"))
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                copy_url.clone(),
                                            ));
                                        }),
                                )
                            }),
                        ))
                    }
                    Token::Emote { name, url } => {
                        // Moving emotes show the frame for the chat's clock; with animation off or while decoding, a small still.
                        // Never the original: GPUI would decode all its frames at full size.
                        let moving = v
                            .animated
                            .then(|| images::get_small(url, emote_h, cx))
                            .flatten()
                            .and_then(|image| {
                                let panel = cx.weak_entity();
                                match frames::get(
                                    url,
                                    &image,
                                    images::small_side(emote_h),
                                    cx,
                                    move |cx| drop(panel.update(cx, |_, cx| cx.notify())),
                                ) {
                                    frames::Got::Ready(frames) => {
                                        if frames.moves() {
                                            self.moving.set(true);
                                        }
                                        Some(img(frames.at(self.anim_ms)))
                                    }
                                    // Not decodable here: drawn by GPUI as it is.
                                    frames::Got::Failed => Some(img(image)),
                                    frames::Got::Pending => None,
                                }
                            });
                        let picture = moving.or_else(|| images::still(url, emote_h, cx).map(img));
                        match picture.map(Some) {
                            Some(Some(picture)) => row.child(
                                picture
                                    .h(px(emote_h))
                                    .max_w(px(emote_h * 3.))
                                    .when(struck, |p| p.opacity(0.45)),
                            ),
                            // Not here (yet): a fixed box, so the line doesn't jump when the picture lands; its
                            // name only when the picture can't be had.
                            _ if images::failed(url) => row.child(
                                div()
                                    .h(px(emote_h))
                                    .rounded(px(4.))
                                    .bg(theme::skeleton())
                                    .child(
                                        div()
                                            .px_1()
                                            .text_xs()
                                            .text_color(theme::dim())
                                            .child(name.clone()),
                                    ),
                            ),
                            _ => row.child(
                                div()
                                    .size(px(emote_h))
                                    .rounded(px(4.))
                                    .bg(theme::skeleton()),
                            ),
                        }
                    }
                };
        }
        row
    }

    /// The reply's header: who and what it answers, in one line; a click jumps to that message and lights it up.
    fn reply_header(&self, line: &Arc<ChatLine>, cx: &mut Context<Self>) -> AnyElement {
        let seq = line.seq as usize;
        let size = self.view.size;
        let text = (size * 0.82).round();
        let mut body = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap_x(px(3.))
            .h(px(text * 1.5))
            .overflow_hidden();
        if !line.reply_who.is_empty() {
            body = body.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::muted())
                    .child(format!("@{}:", line.reply_who)),
            );
        }
        body = self.tokens_into(
            body,
            &line.reply_tokens,
            ("chat-reply-link", seq),
            (text * 1.3).round(),
            false,
            cx,
        );
        let head = div()
            .id(("chat-reply-head", seq))
            .flex()
            .items_center()
            .gap(px(4.))
            .pb(px(1.))
            .text_size(px(text))
            .line_height(px(text * 1.5))
            .text_color(theme::dim())
            .child(ui::icon("reply", 11.).text_color(theme::dim()))
            .child(body);
        match line.reply_id.clone() {
            Some(id) => head
                .cursor_pointer()
                .hover(|s| s.text_color(theme::muted()))
                .on_click(
                    cx.listener(move |panel, _: &ClickEvent, _, cx| panel.jump_to_message(&id, cx)),
                )
                .into_any_element(),
            None => head.into_any_element(),
        }
    }

    /// "Sending failed" under your message, with Retry and Remove.
    fn failed_row(&self, line: &Arc<ChatLine>, cx: &mut Context<Self>) -> gpui::Div {
        let seq = line.seq as usize;
        let retry = line.clone();
        let small = |id: (&'static str, usize), icon: &'static str, label: SharedString| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(20.))
                .px(px(7.))
                .rounded_full()
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::muted())
                .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                .child(ui::icon(icon, 12.).text_color(theme::muted()))
                .child(label)
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .pt(px(2.))
            .child(ui::icon("circle-alert", 12.).text_color(theme::danger()))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::danger())
                    .child(tx!("chat_msg_failed", "Failed to send")),
            )
            .child(div().flex_1())
            .child(
                small(("chat-retry", seq), "refresh-cw", crate::system::i18n::t("retry")).on_click(
                    cx.listener(move |panel, _: &ClickEvent, _, cx| panel.retry_line(&retry, cx)),
                ),
            )
            .child(
                small(("chat-drop", seq), "x", crate::system::i18n::t("remove")).on_click(cx.listener(
                    move |panel, _: &ClickEvent, _, cx| panel.remove_line(seq as u64, cx),
                )),
            )
    }

    /// The row a cleared chat leaves: restore the cleared lines, or forget them.
    fn restore_row(&self, count: usize, seq: usize, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .py(px(6.))
            .child(
                div()
                    .id(("chat-restore", seq))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(28.))
                    .px(px(12.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(theme::alpha(theme::accent_hex(), 0.12))
                    .text_color(theme::accent())
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.bg(theme::alpha(theme::accent_hex(), 0.2)))
                    .child(ui::icon("history", 13.).text_color(theme::accent()))
                    .child(crate::system::i18n::tf("chat_restore_messages", &[&count]))
                    .on_click(
                        cx.listener(|panel, _: &ClickEvent, _, cx| panel.restore_cleared(cx)),
                    ),
            )
            .child(
                div()
                    .id(("chat-restore-x", seq))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .child(ui::icon("x", 13.).text_color(theme::muted()))
                    .tooltip(|window, cx| {
                        Tooltip::new(tx!("chat_restore_dismiss", "Discard cleared messages"))
                            .build(window, cx)
                    })
                    .on_click(
                        cx.listener(|panel, _: &ClickEvent, _, cx| panel.dismiss_restore(cx)),
                    ),
            )
    }

    /// Someone's celebration shared to chat (a sub renewal): a card in their colour, then their message.
    fn celebration_card(
        &self,
        line: &Arc<ChatLine>,
        kind: &str,
        months: i64,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let seq = line.seq as usize;
        let size = self.view.size;
        let tint: Hsla = line
            .color
            .as_deref()
            .filter(|c| c.starts_with('#') && c.len() >= 7)
            .map(|c| theme::name_color(Some(c)))
            .unwrap_or_else(|| gpui::rgb(0xdeb2ff).into());
        let (title, subtitle) = if kind == "subscription_renewed" {
            (
                tx!(
                    "chat_celebration_sub_renew_title",
                    "is celebrating their subscription renewal!"
                ),
                Some(txf!(
                    "chat_celebration_sub_renew_duration",
                    "Total duration of subscription: %d months!",
                    months
                )),
            )
        } else {
            (
                tx!("chat_celebration_generic_title", "is celebrating!"),
                None,
            )
        };
        let card_line = line.clone();
        let has_text = line
            .tokens
            .iter()
            .any(|t| !matches!(t, Token::Word(w) if w.trim().is_empty()));
        let mut message = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(4.))
            .text_size(px(size))
            .line_height(px(size * 1.5));
        if has_text {
            message = self.tokens_into(
                message,
                &line.tokens,
                ("chat-link", seq),
                self.view.emote_h,
                false,
                cx,
            );
        }
        div()
            .flex()
            .rounded(px(theme::R_SM))
            .overflow_hidden()
            .bg(theme::sheen(0.05))
            .border_1()
            .border_color(tint.opacity(0.35))
            .child(div().w(px(3.)).flex_none().bg(tint))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .px(px(10.))
                    .py(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(8.))
                            .child(
                                ui::icon("party-popper", (size * 1.3).round())
                                    .flex_none()
                                    .text_color(tint),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(size * 0.92))
                                    .line_height(px(size * 1.35))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_x(px(4.))
                                            .child(
                                                div()
                                                    .id(("chat-celebrate-name", seq))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(tint)
                                                    .cursor_pointer()
                                                    .hover(|s| s.underline())
                                                    .child(line.name.clone())
                                                    .on_click(cx.listener(
                                                        move |panel, _: &ClickEvent, _, cx| {
                                                            panel
                                                                .open_user_from_line(&card_line, cx)
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(title),
                                            ),
                                    )
                                    .when_some(subtitle, |d, s| {
                                        d.child(div().text_xs().text_color(theme::muted()).child(s))
                                    }),
                            )
                            .when(self.view.timestamps, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .font_family(theme::FONT_MONO)
                                        .text_color(theme::dim())
                                        .child(line.time.clone()),
                                )
                            }),
                    )
                    .when(has_text, |d| d.child(message)),
            )
    }

    /// An event line (a sub, gifted subs, a host, a ban): a green-washed strip across the chat, names bold and clickable.
    fn system_card(
        &self,
        line: &ChatLine,
        style: super::SystemStyle,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        const INK: u32 = 0xeeeeee;
        let size = self.view.size;
        let text = line.plain.to_string();
        // Where the names are (the first time each shows), in order and apart, for bold and clicks.
        let mut spans: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for name in &line.event_names {
            if let Some(at) = text.find(name.as_str()) {
                let range = at..at + name.len();
                if !spans
                    .iter()
                    .any(|(r, _)| r.start < range.end && range.start < r.end)
                {
                    spans.push((range, name.clone()));
                }
            }
        }
        spans.sort_by_key(|(r, _)| r.start);
        let bold = gpui::HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            color: Some(gpui::rgb(0xffffff).into()),
            ..Default::default()
        };
        let styled = gpui::StyledText::new(text)
            .with_highlights(spans.iter().map(|(r, _)| (r.clone(), bold)));
        let names: Vec<String> = spans.iter().map(|(_, n)| n.clone()).collect();
        let panel = cx.weak_entity();
        let body = gpui::InteractiveText::new(("chat-event-text", line.seq as usize), styled)
            .on_click(
                spans.iter().map(|(r, _)| r.clone()).collect(),
                move |ix, _, cx| {
                    if let Some(name) = names.get(ix).cloned() {
                        let _ = panel.update(cx, |panel, cx| {
                            panel.open_user(&name, &name.to_lowercase(), None, None, cx)
                        });
                    }
                },
            );
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .bg(theme::alpha(theme::accent_hex(), 0.1))
            .child(
                ui::icon(style.icon, (size * 1.2).round())
                    .flex_none()
                    .text_color(gpui::rgb(INK)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(size))
                    .line_height(px(size * 1.45))
                    .text_color(gpui::rgb(INK))
                    .child(body),
            )
            .when(self.view.timestamps, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .font_family(theme::FONT_MONO)
                        .text_color(theme::dim())
                        .child(line.time.clone()),
                )
            })
    }

    pub(super) fn render_line(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let el = self.render_line_inner(ix, cx);
        // Still coming in: its next step at the display's rate.
        if self.entering.take() {
            super::request_anim_frame(&cx.weak_entity(), &self.anim_pending, window);
        }
        el
    }

    fn render_line_inner(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(ix).cloned() else {
            return div().into_any_element();
        };
        let seq = line.seq as usize;
        let mut item = div().id(("chat-line", seq)).group("chat-line").relative();
        if line.loader {
            // Older history on its way (scrolled to the top).
            return item
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .py(px(8.))
                .text_xs()
                .text_color(theme::muted())
                .child(ui::spinner(("chat-older-spin", seq), 14.))
                .child(tx!("chat_loading_older", "Loading older messages…"))
                .into_any_element();
        }
        if let Some(count) = line.restore {
            return item
                .child(self.restore_row(count, seq, cx))
                .into_any_element();
        }
        if self.bubbles && (line.notice || bubble_message(&line)) {
            item = self.bubble_line(ix, &line, item, cx);
            let el = self.with_menu(item, &line, cx);
            return self.with_entry(el, &line);
        }
        if let Some((kind, months)) = line.celebration.clone() {
            return item
                .px(px(theme::S2))
                .py(px(3.))
                .child(self.celebration_card(&line, &kind, months, cx))
                .into_any_element();
        }
        let mut message = false;
        if let Some(gift) = line.kicks.clone() {
            item = item
                .px(px(theme::S2))
                .py(px(3.))
                .child(self.kicks_card(&line, &gift, cx));
        } else if let Some(reward) = line.reward.clone() {
            item = item
                .px(px(6.))
                .py(px(4.))
                .child(self.reward_card(&line, &reward, cx));
        } else if let Some(style) = line.system {
            // Across the whole chat, as on mobile.
            item = item.py(px(3.)).child(self.system_card(&line, style, cx));
        } else {
            message = true;
            // Square, across the whole chat (as Kick's).
            item = item
                .relative()
                .px(px(theme::S2 + 4.))
                .py(px(3.))
                .hover(|s| s.bg(theme::hover()));
            // A highlight: a straight bar at the left edge, the line faintly washed in its colour.
            let bar = |color: Hsla| {
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.))
                    .bg(color)
            };
            let jumped = self
                .jump_highlight
                .as_ref()
                .is_some_and(|(id, _)| *id == line.id);
            if jumped {
                // Jumped to from a reply: lit up for a moment.
                item = item
                    .bg(theme::alpha(theme::accent_hex(), 0.16))
                    .child(bar(theme::accent().into()));
            } else if let Some(color) = self.highlight(&line) {
                item = item.child(bar(color));
                if self.view.hl_fill {
                    item = item.bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(color.opacity(0.12), 0.),
                        gpui::linear_color_stop(color.opacity(0.), 1.),
                    ));
                }
            }
            if line.reply.is_some() {
                item = item.child(self.reply_header(&line, cx));
            }
            item = item.child(self.line_body_at(
                &line,
                self.view.size,
                self.view.emote_h,
                self.view.mod_quick,
                cx,
            ));
            if let Some(card) = self.clip_card(&line, cx) {
                item = item.child(card);
            }
            if line.status == SendStatus::Failed {
                item = item.child(self.failed_row(&line, cx));
            }
            if !line.notice
                && !line.deleted
                && !line.id.is_empty()
                && !line.id.starts_with("local_")
            {
                // Only the hovered line draws its toolbar: hidden ones would still catch clicks.
                if self.hovered == Some(line.seq) {
                    item = item.child(self.hover_actions(&line, ActionsAt::Right, cx));
                }
                let line_seq = line.seq;
                item = item.on_hover(cx.listener(move |panel, on: &bool, _, cx| {
                    if *on {
                        if panel.hovered != Some(line_seq) {
                            panel.hovered = Some(line_seq);
                            cx.notify();
                        }
                    } else if panel.hovered == Some(line_seq) {
                        panel.hovered = None;
                        cx.notify();
                    }
                }));
            }
        }
        let el = if message {
            self.with_menu(item, &line, cx)
        } else {
            item.into_any_element()
        };
        self.with_entry(el, &line)
    }

    /// A message's right-click menu: reply, mention, copy, its sender's card, (mods) delete, and the rest.
    fn with_menu(
        &self,
        item: gpui::Stateful<gpui::Div>,
        line: &Arc<ChatLine>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if line.notice || line.loader || line.id.is_empty() || line.id.starts_with("local_") {
            return item.into_any_element();
        }
        use crate::ui::cards::Lucide;
        use crate::system::i18n::t;
        let panel = cx.weak_entity();
        let l = line.clone();
        let (signed_in, can_mod) = (self.view.signed_in, self.view.can_mod);
        gpui_component::menu::ContextMenu::new(("chat-line-menu", line.seq as usize), item)
            .menu(move |mut menu, _, _| {
                if signed_in && !l.deleted {
                    let (p, line) = (panel.clone(), l.clone());
                    menu = menu.item(
                        PopupMenuItem::new(t("chat_reply"))
                            .icon(Lucide("reply"))
                            .on_click(move |_, window, cx| {
                                drop(p.update(cx, |p, cx| p.start_reply_to(&line, window, cx)))
                            }),
                    );
                    let (p, name) = (panel.clone(), l.name.clone());
                    menu = menu.item(
                        PopupMenuItem::new(t("chat_mention"))
                            .icon(Lucide("at-sign"))
                            .on_click(move |_, window, cx| {
                                drop(p.update(cx, |p, cx| {
                                    p.insert_text(&format!("@{name} "), window, cx)
                                }))
                            }),
                    );
                }
                let (p, line) = (panel.clone(), l.clone());
                menu = menu.item(
                    PopupMenuItem::new(t("chat_copy_text"))
                        .icon(Lucide("copy"))
                        .on_click(move |_, _, cx| {
                            drop(p.update(cx, |p, cx| p.copy_line(&line, cx)))
                        }),
                );
                let name = l.name.to_string();
                menu = menu.item(
                    PopupMenuItem::new(t("chat_copy_name"))
                        .icon(Lucide("user"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(name.clone()))
                        }),
                );
                let (p, line) = (panel.clone(), l.clone());
                menu = menu.item(
                    PopupMenuItem::new(t("chat_user_card"))
                        .icon(Lucide("circle-user"))
                        .on_click(move |_, _, cx| {
                            drop(p.update(cx, |p, cx| p.open_user_from_line(&line, cx)))
                        }),
                );
                if can_mod && !l.deleted {
                    let (p, line) = (panel.clone(), l.clone());
                    menu = menu.separator().item(
                        PopupMenuItem::new(t("chat_delete_message"))
                            .icon(Lucide("trash-2"))
                            .on_click(move |_, _, cx| {
                                drop(p.update(cx, |p, cx| p.delete_line(&line, cx)))
                            }),
                    );
                }
                let (p, line) = (panel.clone(), l.clone());
                menu.separator().item(
                    PopupMenuItem::new(t("chat_more_actions"))
                        .icon(Lucide("ellipsis"))
                        .on_click(move |_, _, cx| {
                            drop(p.update(cx, |p, cx| {
                                p.action_line = Some(line.clone());
                                p.open_sheet(Sheet::Message, cx);
                            }))
                        }),
                )
            })
            .into_any_element()
    }

    /// `item`, animated in while its line is fresh.
    fn with_entry(&self, item: AnyElement, line: &Arc<ChatLine>) -> AnyElement {
        // Short and paint-only (opacity, an offset): the list's measured heights stay put. The next frame is asked
        // for as an animation's, which what is drawn from the chat outside the panel skips.
        let animation = self.view.animation;
        let length = entry::duration(animation);
        let elapsed = line.arrived.map(|t| t.elapsed());
        let fresh = elapsed.is_some_and(|e| e < length);
        if fresh && animation != EntryAnimation::None {
            self.entering.set(true);
            // Linear progress: each animation eases (and overshoots) its own way.
            let t = elapsed.unwrap_or_default().as_secs_f32() / length.as_secs_f32().max(0.001);
            entry::Entry::new(item)
                .fx(entry::fx(animation, t))
                .into_any_element()
        } else {
            self.with_found(item, line)
        }
    }

    /// A small toolbar shown while hovering a line: reply, copy, (mods) delete and more. It stays inside the line
    /// and doesn't occlude, else hovering it unhovers the line and it flickers; presses stop at it.
    fn hover_actions(
        &self,
        line: &Arc<ChatLine>,
        at: ActionsAt,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let seq = line.seq as usize;
        let mut bar = div()
            .flex()
            .items_center()
            .p(px(1.))
            .gap(px(1.))
            .rounded_full()
            // Over the lines and redrawn with them: opaque dark glass rather than a blur.
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(gpui::rgb(0x2e2e2e), 0.),
                gpui::linear_color_stop(gpui::rgb(0x1f1f1f), 1.),
            ))
            .border_1()
            .border_color(theme::edge_strong())
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.4),
                offset: gpui::point(px(0.), px(2.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
            }])
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if self.view.signed_in {
            let l = line.clone();
            bar = bar.child(
                action_icon(("chat-reply", seq), "reply").on_click(cx.listener(
                    move |panel, _: &ClickEvent, window, cx| panel.start_reply_to(&l, window, cx),
                )),
            );
        }
        let l = line.clone();
        bar = bar
            .child(action_icon(("chat-copy", seq), "copy").on_click(
                cx.listener(move |panel, _: &ClickEvent, _, cx| panel.copy_line(&l, cx)),
            ));
        if self.view.can_mod {
            let l = line.clone();
            bar = bar.child(
                // Red on hover (its icon, through a group: one more `.hover` on the button panics in GPUI).
                action_icon_tinted(("chat-del", seq), "trash-2", Some(theme::danger().into()))
                    .on_click(
                        cx.listener(move |panel, _: &ClickEvent, _, cx| panel.delete_line(&l, cx)),
                    ),
            );
        }
        let l = line.clone();
        bar = bar.child(
            action_icon(
                ("chat-more", seq),
                if self.view.can_mod {
                    "shield"
                } else {
                    "ellipsis"
                },
            )
            .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                panel.action_line = Some(l.clone());
                panel.open_sheet(Sheet::Message, cx);
            })),
        );
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .map(|d| match at {
                ActionsAt::Right => d.right(px(6.)),
                // Just beside a bubble (outside it), on the side the row has room.
                ActionsAt::AfterBox => d.left(gpui::relative(1.)).pl(px(6.)),
                ActionsAt::BeforeBox => d.right(gpui::relative(1.)).pr(px(6.)),
            })
            .flex()
            .items_center()
            .child(bar)
    }

    /// Whether line `ix` continues the group of messages above it: the same sender, a few minutes apart.
    fn bubble_follows(&self, ix: usize, line: &ChatLine) -> bool {
        let Some(prev) = ix.checked_sub(1).and_then(|i| self.lines.get(i)) else {
            return false;
        };
        bubble_message(prev)
            && !prev.notice
            && line.sender_id != 0
            && prev.sender_id == line.sender_id
            && (line.ms - prev.ms).abs() < 5 * 60_000
            && local_date(prev.ms) == local_date(line.ms)
    }

    /// A line as a messenger's bubble: others' left under their initial, yours right; name on a group's first, day separators.
    fn bubble_line(
        &mut self,
        ix: usize,
        line: &Arc<ChatLine>,
        item: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let seq = line.seq as usize;
        let size = self.view.size;
        // The whole row's width: a list item is laid out by its content otherwise, so yours wouldn't reach the
        // right and a wrapped bubble would measure shorter than it draws.
        let mut item = item.w_full().flex().flex_col().px(px(14.));
        // The day, when it changed since the line above (or this is the first one).
        let prev = ix
            .checked_sub(1)
            .and_then(|i| self.lines.get(i))
            .filter(|p| !p.loader && p.ms > 0);
        if line.ms > 0 && prev.is_none_or(|p| local_date(p.ms) != local_date(line.ms)) {
            item = item.child(
                div().flex().justify_center().pt(px(10.)).pb(px(4.)).child(
                    div()
                        .px(px(10.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(theme::alpha(0xffffff, 0.06))
                        .text_xs()
                        .text_color(theme::muted())
                        .child(day_label(line.ms)),
                ),
            );
        }
        if line.notice {
            return item.py(px(4.)).child(
                div().flex().justify_center().child(
                    div()
                        .max_w(gpui::relative(0.85))
                        .px(px(10.))
                        .py(px(3.))
                        .rounded(px(8.))
                        .bg(theme::alpha(0xffffff, 0.05))
                        .text_size(px((size * 0.85).round()))
                        .text_color(theme::muted())
                        .child(line.plain.clone()),
                ),
            );
        }
        let mine = self.view.me != 0 && line.sender_id == self.view.me;
        let follows = self.bubble_follows(ix, line);
        let next_follows = self
            .lines
            .get(ix + 1)
            .is_some_and(|n| self.bubble_follows(ix + 1, n));
        item = item
            .pt(px(if follows { 2. } else { 6. }))
            .pb(px(if next_follows { 0. } else { 2. }));
        let name_color = theme::name_color(line.color.as_deref());
        let jumped = self
            .jump_highlight
            .as_ref()
            .is_some_and(|(id, _)| *id == line.id);
        // Only emotes (a few): drawn big on their own, no bubble round them (as a messenger's stickers).
        let sticker = !line.deleted
            && (1..=3).contains(&line.tokens.len())
            && line.tokens.iter().all(|t| matches!(t, Token::Emote { .. }));
        let fill = if sticker {
            gpui::transparent_black()
        } else if mine {
            theme::alpha(theme::accent_hex(), 0.17)
        } else {
            theme::alpha(0xffffff, 0.075)
        };
        let mut bubble = div()
            .flex()
            .flex_col()
            .min_w(px(64.))
            // Of the row, whose width is the list's (`w_full` above): wrapped words are measured where they draw.
            .max_w(gpui::relative(0.8))
            .px(px(if sticker { 0. } else { 10. }))
            .pt(px(if sticker { 0. } else { 5. }))
            .pb(px(if sticker { 0. } else { 4. }))
            .rounded(px(12.))
            .bg(fill);
        // The group's first bubble points at its sender (a squared corner, as messengers draw it).
        if !follows {
            bubble = if mine {
                bubble.rounded_tr(px(3.))
            } else {
                bubble.rounded_tl(px(3.))
            };
        }
        if jumped {
            bubble = bubble.border_1().border_color(theme::accent());
        } else if line.mention && !mine && !sticker {
            bubble = bubble.border_1().border_color(theme::alpha(MENTION, 0.55));
        }
        if !follows {
            let badge_size = (size * 1.1).round();
            let head_h = (size * 0.9 * 1.45).round().max(badge_size);
            // One line, always (a wrapped header measures shorter than it draws): the badges keep their size, a long
            // name is cut.
            let mut head = div()
                .flex()
                .items_center()
                .gap_x(px(4.))
                .h(px(head_h))
                .min_w_0()
                .overflow_hidden()
                .text_size(px((size * 0.9).round()))
                .line_height(px((size * 0.9 * 1.45).round()));
            for badge in &line.shown {
                if let Some(badge) = self.shown_badge(badge, badge_size, cx) {
                    head = head.child(div().flex_none().child(badge));
                }
            }
            let card_line = line.clone();
            head = head.child(
                div()
                    .id(("chat-bubble-name", seq))
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(name_color)
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(line.name.clone())
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        panel.open_user_from_line(&card_line, cx)
                    })),
            );
            bubble = bubble.child(head.when(sticker, |h| h.mb(px(4.))));
        }
        if line.reply.is_some() {
            bubble = bubble.child(
                div()
                    .mt(px(2.))
                    .mb(px(3.))
                    .pl(px(7.))
                    .pr(px(6.))
                    .py(px(2.))
                    .rounded_r(px(6.))
                    .bg(theme::alpha(0x000000, 0.22))
                    .border_l_2()
                    .border_color(if mine {
                        theme::accent().into()
                    } else {
                        name_color
                    })
                    .child(self.reply_header(line, cx)),
            );
        }
        let mut body = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(4.))
            .text_size(px(size))
            .line_height(px(size * 1.45));
        let failed = line.status == SendStatus::Failed;
        body = self.tokens_into(
            body.when(line.deleted, |b| b.text_color(theme::dim()))
                .when(failed, |b| b.text_color(theme::danger())),
            &line.tokens,
            ("chat-link", seq),
            if sticker {
                (self.view.emote_h * 1.5).min(64.).round()
            } else {
                self.view.emote_h
            },
            line.deleted,
            cx,
        );
        if line.deleted {
            body = body.child(
                div()
                    .italic()
                    .text_color(gpui::rgb(0x8a8a8a))
                    .child(tx!("chat_deleted_label", "(Deleted)")),
            );
        }
        if line.combo > 1 {
            body = body.child(
                div()
                    .px(px(6.))
                    .rounded_full()
                    .bg(theme::accent_soft())
                    .text_color(theme::accent())
                    .text_size(px(size * 0.85))
                    .font_weight(FontWeight::BOLD)
                    .child(SharedString::from(format!("×{}", line.combo))),
            );
        }
        // The time, at the bottom right (pushed there on the last row of words).
        let mut stamp = div()
            .flex()
            .items_center()
            .gap(px(3.))
            .ml_auto()
            .pl(px(8.))
            .text_size(px((size * 0.7).round()))
            .text_color(theme::dim())
            .child(if self.view.seconds {
                line.time_s.clone()
            } else {
                line.time.clone()
            });
        if line.status == SendStatus::Sending {
            stamp = stamp.child(ui::icon("clock", (size * 0.7).round()).text_color(theme::dim()));
        }
        bubble = if sticker {
            // The time in a small dark pill under the emotes, on the side the message is.
            bubble.child(body).child(
                div()
                    .flex()
                    .when(mine, |d| d.justify_end())
                    .pt(px(4.))
                    .child(
                        stamp
                            .ml_0()
                            .pl(px(6.))
                            .pr(px(6.))
                            .rounded_full()
                            .bg(theme::alpha(0x000000, 0.5))
                            .text_color(theme::muted()),
                    ),
            )
        } else {
            bubble.child(body.child(stamp))
        };
        if let Some(card) = self.clip_card(line, cx) {
            bubble = bubble.child(card);
        }
        let actions = !line.deleted && !line.id.is_empty() && !line.id.starts_with("local_");
        if actions && self.hovered == Some(line.seq) {
            let at = if mine {
                ActionsAt::BeforeBox
            } else {
                ActionsAt::AfterBox
            };
            bubble = bubble.relative().child(self.hover_actions(line, at, cx));
        }
        let row = if mine {
            div().w_full().flex().justify_end().child(bubble)
        } else {
            // A group's first message: the sender's picture (else their initial in their colour).
            let avatar = if follows {
                div().flex_none().w(px(28.))
            } else {
                let initial: String = line
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().collect())
                    .unwrap_or_default();
                let card_line = line.clone();
                // Their picture (asked for in the background, a few at a time), else their initial.
                let picture = self
                    .slug()
                    .and_then(|channel| super::avatars::get(&channel, &line.name, cx))
                    .and_then(|url| {
                        images::get_kept(&url, cx).and(images::get_small(&url, 28., cx))
                    });
                div().flex_none().child(
                    div()
                        .id(("chat-bubble-avatar", seq))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(28.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(name_color.opacity(0.2))
                        .text_color(name_color)
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .cursor_pointer()
                        .map(|d| match picture {
                            Some(image) => d.child(
                                img(image)
                                    .size(px(28.))
                                    .rounded_full()
                                    .object_fit(gpui::ObjectFit::Cover),
                            ),
                            None => d.child(initial),
                        })
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            panel.open_user_from_line(&card_line, cx)
                        })),
                )
            };
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(px(8.))
                .child(avatar)
                .child(bubble)
        };
        item = item.relative().child(row);
        if failed {
            item = item.child(
                div()
                    .flex()
                    .when(mine, |d| d.justify_end())
                    .child(self.failed_row(line, cx)),
            );
        }
        if actions {
            let line_seq = line.seq;
            item = item.on_hover(cx.listener(move |panel, on: &bool, _, cx| {
                if *on {
                    if panel.hovered != Some(line_seq) {
                        panel.hovered = Some(line_seq);
                        cx.notify();
                    }
                } else if panel.hovered == Some(line_seq) {
                    panel.hovered = None;
                    cx.notify();
                }
            }));
        }
        item
    }
}

/// Where a line's hover toolbar sits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionsAt {
    /// At the line's right end (Kick's chat).
    Right,
    /// Right after its bubble (others' messages).
    AfterBox,
    /// Right before its bubble (yours, at the right).
    BeforeBox,
}

/// A message drawn as a bubble (not an event card, a loader or a restore row).
fn bubble_message(l: &ChatLine) -> bool {
    !l.loader
        && l.restore.is_none()
        && l.celebration.is_none()
        && l.kicks.is_none()
        && l.reward.is_none()
        && l.system.is_none()
}

/// "Today", "Yesterday", or the date.
fn day_label(ms: i64) -> SharedString {
    use chrono::TimeZone;
    let Some(day) = chrono::Local.timestamp_millis_opt(ms).single() else {
        return SharedString::default();
    };
    let today = chrono::Local::now().date_naive();
    let day = day.date_naive();
    if day == today {
        tx!("chats_today", "Today")
    } else if today.pred_opt() == Some(day) {
        tx!("chats_yesterday", "Yesterday")
    } else {
        local_date(ms).into()
    }
}

/// A long link shortened to fit a line (one word can't wrap).
fn short_link(text: &SharedString) -> SharedString {
    const MAX: usize = 42;
    if text.chars().count() <= MAX {
        return text.clone();
    }
    let head: String = text.chars().take(MAX - 1).collect();
    format!("{head}…").into()
}

fn action_icon(id: (&'static str, usize), icon: &'static str) -> gpui::Stateful<gpui::Div> {
    action_icon_tinted(id, icon, None)
}

/// [`action_icon`] whose icon turns `hover_tint` while hovered.
fn action_icon_tinted(
    id: (&'static str, usize),
    icon: &'static str,
    hover_tint: Option<gpui::Hsla>,
) -> gpui::Stateful<gpui::Div> {
    let group = SharedString::from(format!("{}-{}", id.0, id.1));
    let mut glyph = ui::icon(icon, 13.).text_color(theme::muted());
    if let Some(tint) = hover_tint {
        glyph = glyph.group_hover(group.clone(), move |s| s.text_color(tint));
    }
    div()
        .id(id)
        .group(group)
        .flex()
        .items_center()
        .justify_center()
        .size(px(22.))
        .rounded_full()
        .cursor_pointer()
        .hover(|s| s.bg(theme::ink(0.12)))
        .child(glyph)
}
