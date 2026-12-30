//! The Chats page's encrypted messages: list rows, a conversation, message requests and the settings
//! page (turning on, new conversation, Kick bio code, privacy, moving the key, turning off).

use super::secure_menu::MenuUi;
use super::{ChatsPage, Shown, count_badge};
use crate::chat::emoji_picker::{self, EmojiPicker, Picked, Piece};
use crate::system::i18n::{t, tf};
use crate::root::{Route, go};
use crate::chat::secure::{self, Lookup, Phase};
use crate::{ui::kit, system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Entity, FontWeight, IntoElement, ParentElement,
    ScrollHandle, SharedString, Styled, Subscription, Window, div, prelude::*, px, relative,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use kciktv_messenger::{ContactInfo, ConversationInfo, Message, MessageStatus, MessengerError, WritePolicy};

/// Pixels per QR module on screen (phone cameras want them big and sharp).
const QR_MODULE: f32 = 6.;
/// The QR quiet zone in modules (the standard asks for 4; scanners look for it).
const QR_QUIET: usize = 4;
/// The shortest password an exported key accepts.
const MIN_PASSWORD: usize = 10;
/// The emoji panel's grid height (the panel is ~320 px with its search and tabs).
const EMOJI_GRID_H: f32 = 220.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyPane {
    None,
    Export,
    Import,
}

/// The encrypted views' inputs and action state.
pub(super) struct SecureUi {
    pub(super) composer: Entity<InputState>,
    send_error: Option<SharedString>,
    /// The emoji panel over the message box, and whether it shows.
    emoji: Entity<EmojiPicker>,
    emoji_open: bool,
    find: Entity<InputState>,
    find_busy: bool,
    find_error: Option<SharedString>,
    key_text: Entity<InputState>,
    key_password: Entity<InputState>,
    export_password: Entity<InputState>,
    export_again: Entity<InputState>,
    key_pane: KeyPane,
    key_busy: bool,
    key_error: Option<SharedString>,
    /// The exported key's text and QR modules.
    exported: Option<(SharedString, Vec<Vec<bool>>)>,
    /// Which copy button just copied ("bio", "key", "safety").
    pub(super) copied: Option<&'static str>,
    pub(super) safety: bool,
    /// The id of the message being replied to.
    pub(super) reply: Option<String>,
    pub(super) menus: MenuUi,
    /// The message key someone shared, typed in its dialog (4 digits).
    pub(super) key_input: Entity<InputState>,
    /// A relay address being added in the settings, and why it was refused.
    relay_input: Entity<InputState>,
    relay_error: Option<SharedString>,
    scroll: ScrollHandle,
    /// The newest message scrolled to; a newer one scrolls down again.
    scrolled_to: Option<String>,
}

impl SecureUi {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<ChatsPage>,
    ) -> (SecureUi, Vec<Subscription>) {
        let composer = cx.new(|cx| InputState::new(window, cx).placeholder(t("secure_input_hint")));
        let emoji = cx.new(|cx| EmojiPicker::new(EMOJI_GRID_H, window, cx).with_kick());
        let key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("••••")
                .validate(|s, _| s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()))
        });
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(t("secure_new_hint")));
        let relay_input = cx.new(|cx| InputState::new(window, cx).placeholder("wss://"));
        let key_text = cx.new(|cx| {
            InputState::new(window, cx)
                .auto_grow(2, 4)
                .placeholder(t("secure_key_paste_hint"))
        });
        let key_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t("secure_key_password"))
        });
        let export_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t("secure_key_password"))
        });
        let export_again = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t("secure_key_password_again"))
        });
        let subscriptions = vec![
            cx.subscribe_in(&composer, window, |this, _, e: &InputEvent, window, cx| {
                match e {
                    InputEvent::PressEnter { .. } => this.secure_send(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }
            }),
            cx.subscribe_in(
                &key_input,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } => this.save_contact_key(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            // A picked emoji goes in at the caret; the panel stays open.
            cx.subscribe_in(&emoji, window, |this, _, e: &Picked, window, cx| {
                let emoji = e.0.clone();
                this.sec.composer.update(cx, |i, cx| {
                    i.insert(emoji, window, cx);
                    i.focus(window, cx);
                });
                cx.notify();
            }),
            cx.subscribe_in(&find, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.secure_find(window, cx);
                }
            }),
            cx.subscribe_in(
                &key_password,
                window,
                |this, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.secure_import(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &export_again,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } => this.secure_export(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(&export_password, window, |_, _, e: &InputEvent, _, cx| {
                if let InputEvent::Change = e {
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &relay_input,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } => this.add_relay(window, cx),
                    InputEvent::Change => {
                        if this.sec.relay_error.take().is_some() {
                            cx.notify();
                        }
                    }
                    _ => {}
                },
            ),
        ];
        let ui = SecureUi {
            composer,
            send_error: None,
            emoji,
            emoji_open: false,
            find,
            find_busy: false,
            find_error: None,
            key_text,
            key_password,
            export_password,
            export_again,
            key_pane: KeyPane::None,
            key_busy: false,
            key_error: None,
            exported: None,
            copied: None,
            relay_input,
            relay_error: None,
            safety: false,
            reply: None,
            menus: MenuUi::new(cx),
            key_input,
            scroll: ScrollHandle::new(),
            scrolled_to: None,
        };
        (ui, subscriptions)
    }

    /// Another view shows: what belonged to the last one goes.
    pub(super) fn reset_view(&mut self) {
        self.send_error = None;
        self.emoji_open = false;
        self.find_error = None;
        self.key_error = None;
        self.copied = None;
        self.safety = false;
        self.reply = None;
        self.menus.reset();
        self.scrolled_to = None;
        // Don't leave the exported key on screen.
        self.exported = None;
    }
}

/// Green when the person is verified, amber when their key changed.
fn lock_tint(c: &ContactInfo) -> gpui::Rgba {
    if c.key_changed {
        theme::warning()
    } else if c.verified || c.kick_verified {
        theme::accent()
    } else {
        theme::dim()
    }
}

/// A message on one line, its Kick emote tags as their names.
fn one_line(text: &str) -> String {
    emoji_picker::plain(&clipped(text, 300))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// My message's delivery tick, in a fixed 17 × 13 slot so a newer tick never moves the bubble.
fn tick(m: &Message) -> Option<AnyElement> {
    let (icon, size, tint) = match m.status {
        MessageStatus::Pending => ("clock", 11., theme::dim()),
        MessageStatus::Sent => ("check", 13., theme::muted()),
        MessageStatus::Delivered => ("check-check", 13., theme::muted()),
        MessageStatus::Read => ("check-check", 13., theme::accent()),
        MessageStatus::Failed => ("circle-alert", 12., theme::danger()),
        MessageStatus::Received => return None,
    };
    let slot = div()
        .id(SharedString::from(format!("secure-tick-{}", m.id)))
        .flex_none()
        .w(px(17.))
        .h(px(13.))
        .flex()
        .items_center()
        .justify_end()
        .child(ui::icon(icon, size).text_color(tint));
    Some(if m.status == MessageStatus::Failed {
        let tip = t("secure_send_failed");
        slot.tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .into_any_element()
    } else {
        slot.into_any_element()
    })
}

/// Tabular digits, so the time under a bubble doesn't shift.
fn tabular() -> gpui::Font {
    gpui::Font {
        family: theme::FONT.into(),
        features: gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])),
        fallbacks: None,
        weight: FontWeight::NORMAL,
        style: gpui::FontStyle::Normal,
    }
}

/// A quoted (replied-to) message: author and first line, with a bar on its left.
fn quote(who: SharedString, text: &str, mine: bool) -> gpui::Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .rounded(px(8.))
        .overflow_hidden()
        .bg(theme::ink(0.05))
        .child(div().flex_none().w(px(3.)).bg(if mine {
            theme::accent()
        } else {
            theme::muted()
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .px(px(8.))
                .py(px(4.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if mine { theme::accent() } else { theme::text() })
                        .child(who),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted())
                        .truncate()
                        .child(one_line(text)),
                ),
        )
}

fn qr_modules(text: &str) -> Vec<Vec<bool>> {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return Vec::new();
    };
    let w = code.width();
    code.to_colors()
        .chunks(w)
        .map(|row| row.iter().map(|c| *c == qrcode::Color::Dark).collect())
        .collect()
}

/// A QR code as one sharp image (with its quiet zone), made once per code.
fn qr_image(modules: &[Vec<bool>]) -> Option<std::sync::Arc<gpui::Image>> {
    use std::sync::Arc;
    thread_local! {
        static LAST: std::cell::RefCell<Option<(Vec<Vec<bool>>, std::sync::Arc<gpui::Image>)>> = const { std::cell::RefCell::new(None) };
    }
    if let Some(hit) = LAST.with(|l| l.borrow().as_ref().filter(|(m, _)| m == modules).map(|(_, i)| i.clone())) {
        return Some(hit);
    }
    // Several whole pixels per module so it stays crisp when scaled for the screen.
    const SCALE: usize = 16;
    let n = modules.len();
    if n == 0 {
        return None;
    }
    let side = (n + QR_QUIET * 2) * SCALE;
    let mut pic = image::GrayImage::from_pixel(side as u32, side as u32, image::Luma([255]));
    for (y, row) in modules.iter().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            if !*dark {
                continue;
            }
            for dy in 0..SCALE {
                for dx in 0..SCALE {
                    let px_ = ((x + QR_QUIET) * SCALE + dx) as u32;
                    let py_ = ((y + QR_QUIET) * SCALE + dy) as u32;
                    pic.put_pixel(px_, py_, image::Luma([0]));
                }
            }
        }
    }
    let mut png = Vec::new();
    pic.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    let made = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png));
    LAST.with(|l| *l.borrow_mut() = Some((modules.to_vec(), made.clone())));
    Some(made)
}

fn qr_view(modules: &[Vec<bool>]) -> AnyElement {
    let side = QR_MODULE * (modules.len() + QR_QUIET * 2) as f32;
    let tile = div()
        .flex_none()
        .size(px(side))
        .bg(gpui::white())
        .rounded(px(theme::R_MD))
        .overflow_hidden();
    match qr_image(modules) {
        Some(pic) => tile.child(gpui::img(pic).size(px(side))).into_any_element(),
        None => tile.into_any_element(),
    }
}

/// An input in the app's field look (one line, or growing when `tall`).
fn field(input: &Entity<InputState>, tall: bool) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .px(px(theme::S3))
        .flex()
        .items_center()
        .rounded(px(theme::R_MD))
        .bg(theme::ink(0.05))
        .border_1()
        .border_color(theme::edge())
        .when(tall, |d| d.py(px(theme::S2)).min_h(px(60.)))
        .when(!tall, |d| d.h(px(34.)))
        .child(Input::new(input).appearance(false))
}

/// "Link with my phone": shows the code the phone scans.
fn link_phone_button(cx: &mut Context<ChatsPage>) -> AnyElement {
    widgets::button_icon("secure-link-phone", Some("qr-code"), t("secure_link_phone"))
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
            secure::link_start();
            cx.notify();
        }))
        .into_any_element()
}

fn card() -> gpui::Div {
    theme::glass_card_r(theme::R_PANEL)
        .w_full()
        .flex()
        .flex_col()
        .gap(px(theme::S3))
        .p(px(theme::S4))
}

fn card_title(icon: &str, text: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .child(ui::icon(icon, 16.).text_color(theme::muted()))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(text.into()),
        )
}

fn paragraph(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_xs()
        .line_height(px(17.))
        .text_color(theme::muted())
        .child(text.into())
}

fn switch_row(label: SharedString, hint: SharedString, control: Switch) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S4))
        .py(px(theme::S2))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
                .child(
                    div()
                        .text_xs()
                        .line_height(px(16.))
                        .text_color(theme::muted())
                        .child(hint),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// One choice of a group: a radio mark, its name and a line under it.
fn radio_row(
    id: &'static str,
    on: bool,
    title: SharedString,
    desc: SharedString,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(px(theme::S3))
        .px(px(theme::S2))
        .py(px(theme::S2))
        .rounded(px(theme::R_MD))
        .cursor_pointer()
        .when(on, |d| d.bg(theme::ink(0.05)))
        .hover(|s| s.bg(theme::hover()))
        .child(
            div()
                .flex_none()
                .mt(px(2.))
                .size(px(16.))
                .rounded_full()
                .border_1()
                .border_color(if on {
                    theme::accent().into()
                } else {
                    theme::edge_strong()
                })
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| {
                    d.child(div().size(px(8.)).rounded_full().bg(theme::accent()))
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_xs().text_color(theme::muted()).child(desc)),
        )
}

fn bar() -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::S3))
        .h(px(56.))
        .px(px(theme::S4))
        .border_b_1()
        .border_color(theme::edge())
}

fn page_body(id: &'static str, children: Vec<AnyElement>) -> AnyElement {
    // Centred in a row, not by a centring column: there the column's height was taken with its text
    // on single lines, came out shorter than its wrapped cards, and the scroll ended above the last
    // one. In a row its width is settled first and its height measured at that width.
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_row()
                .justify_center()
                .items_start()
                .px(px(theme::S6))
                .pt(px(theme::S6))
                .pb(px(theme::S8 + theme::S4))
                .child(
                    div()
                        .w_full()
                        .max_w(px(620.))
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(theme::S4))
                        .children(children),
                ),
        )
        .into_any_element()
}

fn relays_status() -> AnyElement {
    let (up, total) = secure::relays();
    let (dot, text) = if total == 0 || up == 0 {
        (theme::warning(), t("secure_connecting"))
    } else {
        (theme::accent(), tf("secure_relays", &[&up, &total]))
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .text_xs()
        .text_color(theme::muted())
        .child(div().size(px(6.)).rounded_full().bg(dot))
        .child(text)
        .into_any_element()
}

impl ChatsPage {
    /// The list's encrypted rows: requests, then conversations (or the way to turn it on).
    pub(super) fn secure_rows(
        &self,
        conversations: &[ConversationInfo],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        if !session::signed_in() {
            return rows;
        }
        if secure::phase() != Phase::On {
            rows.push(
                self.row_frame(
                    "chats-secure-entry",
                    self.shown == Some(Shown::SecureHome),
                    div()
                        .size(px(44.))
                        .flex_none()
                        .rounded_full()
                        .bg(theme::ink(0.06))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ui::icon("lock", 20.).text_color(theme::muted())),
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t("secure_title")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted())
                                .truncate()
                                .child(t("secure_sub_off")),
                        ),
                    None,
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.show(Shown::SecureHome, window, cx)
                    }),
                )
                .into_any_element(),
            );
            return rows;
        }
        let requests = secure::requests().len();
        if requests > 0 {
            rows.push(
                // Lit in the accent so waiting requests aren't missed, their count at the end.
                self.row_frame(
                    "chats-secure-requests",
                    self.shown == Some(Shown::SecureRequests),
                    div()
                        .size(px(44.))
                        .flex_none()
                        .rounded_full()
                        .bg(theme::alpha(theme::accent_hex(), 0.14))
                        .border_1()
                        .border_color(theme::alpha(theme::accent_hex(), 0.35))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ui::icon("inbox", 20.).text_color(theme::accent())),
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::accent())
                                .child(tf("secure_requests_badge", &[&requests])),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted())
                                .truncate()
                                .child(t("secure_requests_desc")),
                        ),
                    Some(count_badge(requests as u32, true)),
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.show(Shown::SecureRequests, window, cx)
                    }),
                )
                .into_any_element(),
            );
        }
        for (i, c) in conversations.iter().enumerate() {
            rows.push(self.secure_row(i, c, cx));
        }
        rows
    }

    fn secure_row(&self, i: usize, c: &ConversationInfo, cx: &mut Context<Self>) -> AnyElement {
        let peer = c.contact.identity.clone();
        let name = c.contact.kick_name.clone();
        let active = self.shown.as_ref() == Some(&Shown::Secure(peer.clone()));
        let unread = c.unread;
        let preview: SharedString = match &c.last {
            Some(m) if m.mine => tf("secure_you", &[&one_line(&m.text)]),
            Some(m) => one_line(&m.text).into(),
            None => t("secure_e2e"),
        };
        let top = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().truncate().child(name.clone()))
                    .child(ui::icon("lock", 11.).text_color(lock_tint(&c.contact))),
            )
            .children(c.last.as_ref().map(|m| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(if unread > 0 {
                        theme::accent()
                    } else {
                        theme::dim()
                    })
                    .child(secure::short_time(m.at))
            }));
        let prefs = &c.prefs;
        let muted = prefs.muted(secure::now_secs());
        // Marked unread by hand: a green dot where the count would be.
        let dot = prefs.marked_unread && unread == 0;
        let bottom = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(if unread > 0 || dot {
                        theme::text()
                    } else {
                        theme::muted()
                    })
                    .child(preview),
            )
            .when(prefs.blocked, |d| {
                d.child(ui::icon("ban", 12.).text_color(theme::dim()))
            })
            .when(muted, |d| {
                d.child(ui::icon("bell-off", 12.).text_color(theme::dim()))
            })
            .when(prefs.pinned_at > 0, |d| {
                d.child(ui::icon("pin", 12.).text_color(theme::dim()))
            })
            .when(unread > 0, |d| d.child(count_badge(unread, !muted)))
            .when(dot, |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(10.))
                        .mx(px(4.))
                        .rounded_full()
                        .bg(theme::accent()),
                )
            });
        let menu_peer = peer.clone();
        let more_peer = peer.clone();
        // On hover: the menu button over the row's corner (right-click opens the same).
        let more = div()
            .id(SharedString::from(format!("chats-secure-more-{i}")))
            .absolute()
            .right(px(8.))
            .bottom(px(8.))
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(gpui::rgb(0x2a2a2a))
            .border_1()
            .border_color(theme::edge_strong())
            .cursor_pointer()
            .opacity(0.)
            .group_hover("chat-row", |d| d.opacity(1.))
            .child(ui::icon("chevron-down", 13.).text_color(theme::text()))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_chat_menu(
                    more_peer.clone(),
                    e.position(),
                    gpui::Corner::TopRight,
                    false,
                    window,
                    cx,
                );
            }));
        div()
            .relative()
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_chat_menu(
                        menu_peer.clone(),
                        e.position,
                        gpui::Corner::TopLeft,
                        false,
                        window,
                        cx,
                    );
                }),
            )
            .child(self.row_frame(
                SharedString::from(format!("chats-secure-{i}")),
                active,
                kit::avatar(&secure::avatar(&name), 44., false, cx),
                div().flex().flex_col().gap(px(3.)).child(top).child(bottom),
                None,
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.show(Shown::Secure(peer.clone()), window, cx)
                }),
            ))
            .child(more)
            .into_any_element()
    }

    fn secure_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shown::Secure(peer)) = self.shown.clone() else {
            return;
        };
        let text = self.sec.composer.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        match secure::send(&peer, &text, self.sec.reply.clone()) {
            Ok(()) => {
                self.sec.send_error = None;
                self.sec.reply = None;
                self.sec
                    .composer
                    .update(cx, |i, cx| i.set_value("", window, cx));
            }
            Err(MessengerError::NotProven) => self.sec.send_error = Some(t("secure_proof_own_bar")),
            Err(MessengerError::PeerNotProven) => {
                let name = secure::contact(&peer).map(|c| c.kick_name).unwrap_or_default();
                self.sec.send_error = Some(tf("secure_proof_peer_bar", &[&name]))
            }
            Err(_) => self.sec.send_error = Some(t("secure_send_failed")),
        }
        cx.notify();
    }

    /// The new chat box's private message: who the name is, then straight to the conversation.
    pub(super) fn secure_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding {
            return;
        }
        let name = super::typed_slug(&self.input.read(cx).value());
        if name.is_empty() {
            return;
        }
        // Not turned on yet: the encrypted messages page says how.
        if secure::phase() != Phase::On {
            self.add_open = false;
            self.show(Shown::SecureHome, window, cx);
            return;
        }
        self.adding = true;
        self.add_error = None;
        cx.notify();
        let lookup = rt::spawn(secure::find(name));
        cx.spawn_in(window, async move |this, cx| {
            let found = lookup.await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.adding = false;
                match found {
                    Some(Lookup::Found(c)) => {
                        page.input.update(cx, |i, cx| i.set_value("", window, cx));
                        page.add_open = false;
                        page.show(Shown::Secure(c.identity), window, cx);
                    }
                    Some(Lookup::NotFound(name)) => {
                        page.add_error = Some(tf("secure_not_found", &[&name]))
                    }
                    Some(Lookup::NotProven(name)) => {
                        page.add_error = Some(tf("secure_proof_not_proven", &[&name]))
                    }
                    Some(Lookup::NoUser) => page.add_error = Some(t("secure_user_not_found")),
                    Some(Lookup::Off) | None => page.add_error = Some(t("secure_open_failed")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn secure_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sec.find_busy {
            return;
        }
        let name = self.sec.find.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.sec.find_busy = true;
        self.sec.find_error = None;
        cx.notify();
        let lookup = rt::spawn(secure::find(name));
        cx.spawn_in(window, async move |this, cx| {
            let found = lookup.await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.sec.find_busy = false;
                match found {
                    Some(Lookup::Found(c)) => {
                        page.sec
                            .find
                            .update(cx, |i, cx| i.set_value("", window, cx));
                        page.show(Shown::Secure(c.identity), window, cx);
                    }
                    Some(Lookup::NotFound(name)) => {
                        page.sec.find_error = Some(tf("secure_not_found", &[&name]))
                    }
                    Some(Lookup::NotProven(name)) => {
                        page.sec.find_error = Some(tf("secure_proof_not_proven", &[&name]))
                    }
                    Some(Lookup::NoUser) => page.sec.find_error = Some(t("secure_user_not_found")),
                    Some(Lookup::Off) | None => page.sec.find_error = Some(t("secure_open_failed")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn secure_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sec.key_busy {
            return;
        }
        let password = self.sec.export_password.read(cx).value().to_string();
        let again = self.sec.export_again.read(cx).value().to_string();
        self.sec.key_error = if password.chars().count() < MIN_PASSWORD {
            Some(t("secure_key_password_short"))
        } else if password != again {
            Some(t("secure_key_password_mismatch"))
        } else {
            None
        };
        if self.sec.key_error.is_some() {
            cx.notify();
            return;
        }
        self.sec.key_busy = true;
        cx.notify();
        let export = rt::spawn(secure::export(password));
        cx.spawn_in(window, async move |this, cx| {
            let result = export.await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.sec.key_busy = false;
                match result {
                    Some(Ok(text)) => {
                        let modules = qr_modules(&text);
                        page.sec.exported = Some((text.into(), modules));
                        for input in [&page.sec.export_password, &page.sec.export_again] {
                            input.update(cx, |i, cx| i.set_value("", window, cx));
                        }
                    }
                    Some(Err(e)) => page.sec.key_error = Some(secure::key_error_text(&e)),
                    None => page.sec.key_error = Some(t("secure_key_failed")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn secure_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sec.key_busy {
            return;
        }
        let text = self.sec.key_text.read(cx).value().trim().to_string();
        let password = self.sec.key_password.read(cx).value().to_string();
        if text.is_empty() || password.is_empty() {
            return;
        }
        self.sec.key_busy = true;
        self.sec.key_error = None;
        cx.notify();
        let import = rt::spawn(secure::import(text, password));
        cx.spawn_in(window, async move |this, cx| {
            let result = import.await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.sec.key_busy = false;
                match result {
                    Some(Ok(())) => {
                        secure::reopen();
                        for input in [&page.sec.key_text, &page.sec.key_password] {
                            input.update(cx, |i, cx| i.set_value("", window, cx));
                        }
                        page.sec.key_pane = KeyPane::None;
                        page.sec.exported = None;
                        page.show(Shown::SecureHome, window, cx);
                    }
                    Some(Err(e)) => page.sec.key_error = Some(secure::key_error_text(&e)),
                    None => page.sec.key_error = Some(t("secure_key_failed")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_key_pane(&mut self, pane: KeyPane, cx: &mut Context<Self>) {
        self.sec.key_pane = if self.sec.key_pane == pane {
            KeyPane::None
        } else {
            pane
        };
        self.sec.key_error = None;
        self.sec.exported = None;
        self.sec.copied = None;
        cx.notify();
    }

    pub(super) fn secure_home(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !session::signed_in() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    widgets::state(
                        "lock",
                        theme::muted(),
                        t("secure_title"),
                        Some(t("secure_login_needed")),
                        None,
                    )
                    .max_w(px(420.)),
                )
                .into_any_element();
        }
        let body = match secure::phase() {
            Phase::On => self.secure_settings(cx),
            Phase::Elsewhere => vec![self.elsewhere(cx)],
            Phase::Linking => vec![self.linking(cx)],
            phase => vec![self.turn_on(phase, cx)],
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                bar()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child(t("secure_title")),
                    )
                    .when(secure::phase() == Phase::On, |d| d.child(relays_status())),
            )
            .child(page_body("secure-home", body))
            .into_any_element()
    }

    /// Off: what it is, and the button that turns it on.
    fn turn_on(&self, phase: Phase, cx: &mut Context<Self>) -> AnyElement {
        let action = if phase == Phase::Checking {
            widgets::busy_button("secure-enable", t("secure_connecting")).into_any_element()
        } else {
            widgets::primary_button_icon("secure-enable", Some("lock"), t("secure_about_enable"))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                    secure::enable();
                    cx.notify();
                }))
                .into_any_element()
        };
        let section = |icon: &str, title: &str, text: &str| {
            div()
                .flex()
                .items_start()
                .gap(px(theme::S3))
                .child(
                    div()
                        .flex_none()
                        .size(px(32.))
                        .rounded_full()
                        .bg(gpui::Rgba { a: 0.12, ..theme::accent() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ui::icon(icon, 16.).text_color(theme::accent())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t(title)),
                        )
                        .child(paragraph(t(text))),
                )
        };
        // The relays it would use, each opening its page.
        let relays = div().flex().flex_wrap().gap(px(theme::S2)).pt(px(theme::S1)).children(
            kciktv_messenger::relay::DEFAULT_RELAYS.iter().enumerate().map(|(i, r)| {
                let host = r
                    .trim_start_matches("wss://")
                    .trim_start_matches("ws://")
                    .trim_end_matches('/')
                    .to_string();
                let url = format!("https://{host}");
                div()
                    .id(("secure-relay", i))
                    .px(px(theme::S2))
                    .py(px(3.))
                    .rounded(px(theme::R_SM))
                    .bg(theme::ink(0.06))
                    .hover(|d| d.bg(theme::ink(0.1)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_xs()
                    .font_family("Cascadia Mono")
                    .text_color(theme::accent())
                    .child(host)
                    .child(ui::icon("external-link", 11.).text_color(theme::dim()))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }),
        );
        card()
            .gap(px(theme::S4))
            .py(px(theme::S6))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(theme::S3))
                    .child(widgets::state_disc("lock", theme::accent()))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_center()
                            .child(t("secure_title")),
                    )
                    .child(
                        div()
                            .max_w(px(520.))
                            .text_sm()
                            .line_height(px(20.))
                            .text_center()
                            .text_color(theme::muted())
                            .child(t("secure_about_lead")),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .max_w(px(560.))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S4))
                    .child(section("lock", "secure_about_e2e_title", "secure_about_e2e"))
                    .child(section("globe", "secure_about_relays_title", "secure_about_relays"))
                    .child(div().pl(px(32. + theme::S3)).mt(px(-theme::S2)).child(relays))
                    .child(section("timer", "secure_about_keep_title", "secure_about_keep"))
                    .child(section("eye", "secure_about_public_title", "secure_about_public"))
                    .child(section("users", "secure_about_who_title", "secure_about_who"))
                    .child(section("power", "secure_about_off_title", "secure_about_off"))
                    .child(
                        div()
                            .text_xs()
                            .line_height(px(17.))
                            .text_color(theme::dim())
                            .child(t("secure_bio_intro")),
                    ),
            )
            .when(matches!(phase, Phase::Failed | Phase::Locked), |d| {
                d.child(widgets::error_note(t("secure_open_failed")))
            })
            .children(secure::link_error().map(|key| widgets::error_note(t(key))))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(theme::S2))
                    .child(action)
                    .when(phase != Phase::Checking, |d| d.child(link_phone_button(cx))),
            )
            .into_any_element()
    }

    /// The code the phone scans to make this computer one of its devices.
    fn linking(&self, cx: &mut Context<Self>) -> AnyElement {
        let code = secure::link_code().unwrap_or_default();
        let modules = qr_modules(&code);
        card()
            .items_center()
            .gap(px(theme::S4))
            .py(px(theme::S6))
            .child(widgets::state_disc("smartphone", theme::accent()))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .text_center()
                    .child(t("secure_link_title")),
            )
            .child(
                div()
                    .max_w(px(460.))
                    .text_sm()
                    .line_height(px(20.))
                    .text_center()
                    .text_color(theme::muted())
                    .child(t("secure_link_body")),
            )
            .child(qr_view(&modules))
            .child(
                div()
                    .max_w(px(460.))
                    .px(px(theme::S3))
                    .py(px(theme::S2))
                    .rounded(px(theme::R_MD))
                    .bg(theme::ink(0.05))
                    .text_xs()
                    .line_height(px(17.))
                    .text_center()
                    .text_color(theme::muted())
                    .child(t("secure_link_steps")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .text_sm()
                    .text_color(theme::accent())
                    .child(ui::spinner("secure-link-spin", 14.))
                    .child(t("secure_link_waiting")),
            )
            .child(
                widgets::ghost_button("secure-link-cancel", None, t("secure_link_cancel")).on_click(
                    cx.listener(|_, _: &ClickEvent, _, cx| {
                        secure::link_cancel();
                        cx.notify();
                    }),
                ),
            )
            .into_any_element()
    }

    /// The account's key is on another device: paste it here (or make a new one).
    fn elsewhere(&self, cx: &mut Context<Self>) -> AnyElement {
        let import = if self.sec.key_busy {
            widgets::busy_button("secure-import-go", t("secure_key_working")).into_any_element()
        } else {
            widgets::primary_button_icon(
                "secure-import-go",
                Some("key-round"),
                t("secure_key_import"),
            )
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.secure_import(window, cx)),
            )
            .into_any_element()
        };
        card()
            .child(card_title("key-round", t("secure_key_elsewhere_title")))
            .child(paragraph(t("secure_key_elsewhere_desc")))
            // The easy way: the phone scans a code and the key stays there.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S3))
                    .p(px(theme::S3))
                    .rounded(px(theme::R_MD))
                    .bg(gpui::Rgba { a: 0.07, ..theme::accent() })
                    .border_1()
                    .border_color(gpui::Rgba { a: 0.25, ..theme::accent() })
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(theme::S3))
                            .child(ui::icon("qr-code", 20.).flex_none().text_color(theme::accent()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .line_height(px(17.))
                                    .text_color(theme::muted())
                                    .child(t("secure_link_body")),
                            ),
                    )
                    .child(div().flex().child(link_phone_button(cx))),
            )
            .child(paragraph(t("secure_link_or_key")))
            .child(field(&self.sec.key_text, true))
            .child(div().flex().child(field(&self.sec.key_password, false)))
            .children(self.sec.key_error.clone().map(widgets::error_note))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(import)
                    .child(div().flex_1())
                    .child(kit::confirm(
                        "secure-new-here",
                        widgets::ghost_button(
                            "secure-new-here-btn",
                            None,
                            t("secure_key_new_here"),
                        ),
                        gpui::Corner::BottomRight,
                        t("secure_key_new_here"),
                        Some(t("secure_key_new_here_desc")),
                        t("secure_enable"),
                        |_, cx| {
                            secure::enable_new_here();
                            cx.refresh_windows();
                        },
                    ))
                    .child(
                        widgets::ghost_button("secure-elsewhere-off", None, t("secure_disable"))
                            .on_click(|_, _, cx| {
                                secure::disable();
                                cx.refresh_windows();
                            }),
                    ),
            )
            .into_any_element()
    }

    /// On: a new conversation, the bio code, privacy, the key and turning off.
    fn secure_settings(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut cards = Vec::new();

        // The phone removed this computer from its list: nothing new arrives; start over from here.
        if secure::unlinked() {
            cards.push(
                card()
                    .child(widgets::notice("triangle-alert", theme::warning(), t("secure_unlinked")))
                    .child(
                        div().flex().child(
                            widgets::danger_button("secure-unlinked-reset", Some("refresh-cw"), t("secure_unlinked_reset"))
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                    secure::forget_unlinked();
                                    cx.notify();
                                })),
                        ),
                    )
                    .into_any_element(),
            );
        }

        let go_find = if self.sec.find_busy {
            widgets::busy_button("secure-find-go", t("secure_searching")).into_any_element()
        } else {
            widgets::primary_button_icon(
                "secure-find-go",
                Some("message-circle"),
                t("secure_new_chat"),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.secure_find(window, cx)))
            .into_any_element()
        };
        cards.push(
            card()
                .child(card_title("user-plus", t("secure_new_chat")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .child(field(&self.sec.find, false))
                        .child(go_find),
                )
                .children(
                    self.sec
                        .find_error
                        .clone()
                        .map(|e| div().text_xs().text_color(theme::danger()).child(e)),
                )
                .into_any_element(),
        );

        if let Some(code) = secure::my_code() {
            secure::ensure_own_bio();
            let (present, busy) = secure::own_bio();
            let status = if busy {
                div()
                    .flex()
                    .items_center()
                    .child(ui::spinner("secure-bio-spin", 14.))
                    .into_any_element()
            } else {
                match present {
                    Some(true) => {
                        widgets::accent_pill(None, t("secure_bio_present")).into_any_element()
                    }
                    Some(false) => div()
                        .text_xs()
                        .text_color(theme::warning())
                        .child(t("secure_bio_missing"))
                        .into_any_element(),
                    None => div().into_any_element(),
                }
            };
            let copied = self.sec.copied == Some("bio");
            let copy_code = code.clone();
            // Without the code in the bio nothing goes out or comes in: this card first, saying so.
            let unproven = present == Some(false);
            let bio_card =
                card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .child(div().flex_1().child(if unproven {
                                card_title("shield-alert", t("secure_proof_own_title"))
                            } else {
                                card_title("badge-check", t("secure_bio_title"))
                            }))
                            .child(status)
                            .child(
                                kit::refresh_button("secure-bio-refresh", busy)
                                    .size(px(28.))
                                    .on_click(|_, _, _| secure::refresh_own_bio()),
                            ),
                    )
                    .child(paragraph(if unproven { t("secure_proof_own_desc") } else { t("secure_bio_desc") }))
                    .child(
                        div()
                            .px(px(theme::S3))
                            .py(px(10.))
                            .rounded(px(theme::R_MD))
                            .bg(theme::ink(0.05))
                            .border_1()
                            .border_color(theme::edge())
                            .font_family(theme::FONT_MONO)
                            .text_base()
                            .text_center()
                            .child(code),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(theme::S2))
                            .child(
                                widgets::button_icon(
                                    "secure-bio-copy",
                                    Some(if copied { "check" } else { "copy" }),
                                    if copied {
                                        t("secure_bio_copied")
                                    } else {
                                        t("secure_bio_copy")
                                    },
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_code.clone(),
                                        ));
                                        this.sec.copied = Some("bio");
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                widgets::button_icon(
                                    "secure-bio-edit",
                                    Some("external-link"),
                                    t("secure_bio_edit"),
                                )
                                .on_click(|_, _, cx| cx.open_url(secure::profile_settings_url())),
                            )
                            .when(unproven, |d| {
                                d.child(
                                    widgets::primary_button_icon(
                                        "secure-bio-check",
                                        Some("refresh-cw"),
                                        t("secure_proof_check"),
                                    )
                                    .on_click(|_, _, _| secure::refresh_own_bio()),
                                )
                            }),
                    )
                    .into_any_element();
            if unproven {
                cards.insert(0, bio_card);
            } else {
                cards.push(bio_card);
            }
        }

        cards.push(
            card()
                .gap(px(theme::S1))
                .child(switch_row(
                    t("secure_presence"),
                    t("secure_presence_desc"),
                    Switch::new("secure-presence")
                        .checked(secure::share_presence())
                        .on_click(|on, window, _| {
                            secure::set_share_presence(*on);
                            window.refresh();
                        }),
                ))
                .child(widgets::divider())
                .child(switch_row(
                    t("secure_read_receipts"),
                    t("secure_read_receipts_desc"),
                    Switch::new("secure-receipts")
                        .checked(secure::share_read_receipts())
                        .on_click(|on, window, _| {
                            secure::set_share_read_receipts(*on);
                            window.refresh();
                        }),
                ))
                .into_any_element(),
        );

        // Who may write: strangers as requests, or nobody new (no one writes straight in).
        let policy = secure::write_policy();
        let mut who = card()
            .gap(px(2.))
            .child(card_title("users", t("secure_who_can_write")));
        for (id, value, title, desc) in [
            (
                "secure-write-contacts",
                WritePolicy::Contacts,
                "secure_write_contacts",
                "secure_write_contacts_desc",
            ),
            (
                "secure-write-nobody",
                WritePolicy::Nobody,
                "secure_write_nobody",
                "secure_write_nobody_desc",
            ),
        ] {
            who = who.child(radio_row(id, policy == value, t(title), t(desc)).on_click(
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    secure::set_write_policy(value);
                    cx.notify();
                }),
            ));
        }
        cards.push(who.into_any_element());

        let key = secure::write_key();
        let mut key_card = card().child(switch_row(
            t("secure_key_title"),
            t("secure_key_desc"),
            Switch::new("secure-write-key")
                .checked(key.is_some())
                .on_click(|on, window, _| {
                    secure::set_write_key(on.then(secure::new_write_key));
                    window.refresh();
                }),
        ));
        if let Some(key) = key {
            let copied = self.sec.copied == Some("write-key");
            let copy = key.clone();
            key_card = key_card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .child(
                        div()
                            .id("secure-write-key-copy")
                            .flex()
                            .flex_col()
                            .items_center()
                            .px(px(theme::S4))
                            .py(px(6.))
                            .rounded(px(theme::R_MD))
                            .bg(theme::ink(0.05))
                            .border_1()
                            .border_color(theme::edge())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()).border_color(theme::edge_strong()))
                            .child(
                                div()
                                    .font_family(theme::FONT_MONO)
                                    .text_size(px(30.))
                                    .line_height(px(38.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::accent())
                                    .child(
                                        key.chars()
                                            .map(|c| format!("{c} "))
                                            .collect::<String>()
                                            .trim_end()
                                            .to_string(),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if copied {
                                        theme::accent()
                                    } else {
                                        theme::dim()
                                    })
                                    .child(if copied {
                                        t("secure_key_copied")
                                    } else {
                                        t("secure_bio_copy")
                                    }),
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                this.sec.copied = Some("write-key");
                                cx.notify();
                            })),
                    )
                    .child(
                        widgets::button_icon(
                            "secure-write-key-new",
                            Some("refresh-cw"),
                            t("secure_key_new"),
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                secure::set_write_key(Some(secure::new_write_key()));
                                this.sec.copied = None;
                                cx.notify();
                            },
                        )),
                    ),
            );
        }
        cards.push(key_card.into_any_element());

        // Linked to the phone: the key lives there, nothing to move from here.
        if secure::is_linked() {
            cards.push(
                card()
                    .child(card_title("smartphone", t("secure_linked_title")))
                    .child(paragraph(t("secure_linked_note")))
                    .into_any_element(),
            );
        }
        let pane = self.sec.key_pane;
        let mut keys = card()
            .child(card_title("key-round", t("secure_key_export")))
            .child(paragraph(t("secure_key_export_desc")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::S2))
                    .child(
                        widgets::chip_icon(
                            "secure-key-export",
                            Some("qr-code"),
                            t("secure_key_export"),
                            pane == KeyPane::Export,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| this.open_key_pane(KeyPane::Export, cx),
                        )),
                    )
                    .child(
                        widgets::chip_icon(
                            "secure-key-import",
                            Some("download"),
                            t("secure_key_import"),
                            pane == KeyPane::Import,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| this.open_key_pane(KeyPane::Import, cx),
                        )),
                    ),
            );
        match pane {
            KeyPane::Export => keys = keys.child(self.export_pane(cx)),
            KeyPane::Import => keys = keys.child(self.import_pane(cx)),
            KeyPane::None => {}
        }
        if !secure::is_linked() {
            cards.push(keys.into_any_element());
        }

        cards.push(self.relays_card(cx));

        cards.push(
            card()
                .child(card_title("power", t("secure_disable")))
                .child(paragraph(t("secure_disable_desc")))
                .child(
                    div().flex().child(
                        widgets::danger_button(
                            "secure-disable",
                            Some("power"),
                            t("secure_disable"),
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                secure::disable();
                                this.sec.key_pane = KeyPane::None;
                                this.sec.exported = None;
                                cx.notify();
                            },
                        )),
                    ),
                )
                .into_any_element(),
        );
        cards
    }

    /// The relays: the user's list with how each is, adding, taking off, back to the defaults.
    fn relays_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let status = secure::relay_status();
        let own = secure::own_relays();
        let up = status.iter().filter(|r| r.up).count();
        let backups_on = status.iter().any(|r| r.backup);
        let defaults: Vec<String> = kciktv_messenger::relay::DEFAULT_RELAYS
            .iter()
            .map(|s| s.to_string())
            .collect();
        let rows = status.iter().enumerate().map(|(i, r)| {
            let host = r
                .url
                .trim_start_matches("wss://")
                .trim_start_matches("ws://")
                .trim_end_matches('/')
                .to_string();
            let dot = div()
                .flex_none()
                .size(px(8.))
                .rounded_full()
                .bg(if r.up { theme::accent().into() } else { theme::ink(0.2) });
            let mut row = div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .h(px(30.))
                .child(dot)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_family(theme::FONT_MONO)
                        .text_color(if r.up { theme::text() } else { theme::muted() })
                        .child(host),
                );
            if r.backup {
                row = row.child(widgets::soft_pill(None, t("secure_relays_backup")));
            } else if own.len() > 1 {
                let url = r.url.clone();
                row = row.child(
                    widgets::icon_button(("secure-relay-remove", i), "x", t("secure_relays_remove"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let rest: Vec<String> =
                                secure::own_relays().into_iter().filter(|u| *u != url).collect();
                            secure::set_relays(rest);
                            this.sec.relay_error = None;
                            cx.notify();
                        })),
                );
            }
            row
        });
        let add = widgets::button_icon("secure-relay-add", Some("plus"), t("secure_relays_add"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_relay(window, cx)));
        let mut card = card()
            .child(card_title("radio", t("secure_relays_title")))
            .child(paragraph(t("secure_relays_desc")))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::dim())
                    .child(tf("secure_relays", &[&up, &status.len()])),
            )
            .child(div().flex().flex_col().children(rows));
        if backups_on {
            card = card.child(widgets::notice(
                "wifi-off",
                theme::warning(),
                t("secure_relays_backup_on"),
            ));
        }
        card = card
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(field(&self.sec.relay_input, false))
                    .child(add),
            )
            .children(self.sec.relay_error.clone().map(widgets::error_note))
            .child(paragraph(t("secure_relays_hint")));
        if own != defaults {
            card = card.child(
                div().flex().child(
                    widgets::ghost_button("secure-relay-reset", Some("undo-2"), t("secure_relays_reset"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            secure::reset_relays();
                            this.sec.relay_error = None;
                            cx.notify();
                        })),
                ),
            );
        }
        card.into_any_element()
    }

    fn add_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.sec.relay_input.read(cx).value().trim().to_string();
        if typed.is_empty() {
            return;
        }
        // A bare host is taken as wss://.
        let url = if typed.contains("://") { typed } else { format!("wss://{typed}") };
        let url = url.trim_end_matches('/').to_string();
        if !secure::relay_url_ok(&url) {
            self.sec.relay_error = Some(t("secure_relays_bad"));
            cx.notify();
            return;
        }
        let mut list = secure::own_relays();
        if list.iter().any(|u| u.eq_ignore_ascii_case(&url)) {
            self.sec.relay_error = Some(t("secure_relays_have"));
            cx.notify();
            return;
        }
        if list.len() >= kciktv_messenger::MAX_RELAYS {
            self.sec.relay_error = Some(t("secure_relays_full"));
            cx.notify();
            return;
        }
        list.push(url);
        secure::set_relays(list);
        self.sec.relay_error = None;
        self.sec.relay_input.update(cx, |i, cx| i.set_value("", window, cx));
        cx.notify();
    }

    fn export_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some((text, modules)) = &self.sec.exported {
            let copied = self.sec.copied == Some("key");
            let copy = text.clone();
            return div()
                .flex()
                .flex_col()
                .gap(px(theme::S3))
                .pt(px(theme::S2))
                .child(widgets::notice(
                    "info",
                    theme::info(),
                    t("secure_key_ready"),
                ))
                .child(div().flex().justify_center().child(qr_view(modules)))
                .child(
                    div()
                        .px(px(theme::S3))
                        .py(px(theme::S2))
                        .rounded(px(theme::R_MD))
                        .bg(theme::ink(0.05))
                        .border_1()
                        .border_color(theme::edge())
                        .font_family(theme::FONT_MONO)
                        .text_xs()
                        .text_color(theme::muted())
                        .child(text.clone()),
                )
                .child(
                    div().flex().child(
                        widgets::button_icon(
                            "secure-key-copy",
                            Some(if copied { "check" } else { "copy" }),
                            if copied {
                                t("secure_bio_copied")
                            } else {
                                t("secure_bio_copy")
                            },
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.to_string()));
                                this.sec.copied = Some("key");
                                cx.notify();
                            },
                        )),
                    ),
                )
                .into_any_element();
        }
        let go = if self.sec.key_busy {
            widgets::busy_button("secure-export-go", t("secure_key_working")).into_any_element()
        } else {
            widgets::primary_button("secure-export-go", t("secure_key_continue"))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.secure_export(window, cx)),
                )
                .into_any_element()
        };
        // Two password fields, the length and match marks, then the button.
        let password = self.sec.export_password.read(cx).value().to_string();
        let again = self.sec.export_again.read(cx).value().to_string();
        let long_enough = password.chars().count() >= MIN_PASSWORD;
        let matches = !again.is_empty() && password == again;
        let hint = |ok: bool, text: SharedString| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_xs()
                .text_color(if ok { theme::accent() } else { theme::dim() })
                .child(ui::icon(if ok { "circle-check" } else { "circle-alert" }, 13.).text_color(if ok {
                    theme::accent()
                } else {
                    theme::dim()
                }))
                .child(text)
        };
        let labelled = |label: SharedString, input: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::muted())
                        .child(label),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .h(px(40.))
                        .px(px(theme::S3))
                        .rounded(px(theme::R_MD))
                        .bg(theme::ink(0.05))
                        .border_1()
                        .border_color(theme::edge())
                        .child(ui::icon("lock-keyhole", 15.).text_color(theme::dim()))
                        .child(div().flex_1().min_w_0().child(Input::new(input).appearance(false))),
                )
        };
        div()
            .mt(px(theme::S2))
            .p(px(theme::S4))
            .rounded(px(theme::R_MD))
            .bg(theme::ink(0.03))
            .border_1()
            .border_color(theme::edge())
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::S2))
                    .child(ui::icon("shield", 16.).text_color(theme::accent()))
                    .child(paragraph(t("secure_key_export_pw_desc"))),
            )
            .child(labelled(t("secure_key_password"), &self.sec.export_password))
            .child(labelled(t("secure_key_password_again"), &self.sec.export_again))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::S4))
                    .child(hint(long_enough, t("secure_key_pw_long")))
                    .child(hint(matches, t("secure_key_pw_match"))),
            )
            .children(self.sec.key_error.clone().map(widgets::error_note))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(theme::S2))
                    .child(
                        widgets::ghost_button("secure-export-cancel", None, t("secure_link_cancel"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.sec.key_pane = KeyPane::None;
                                this.sec.key_error = None;
                                cx.notify();
                            })),
                    )
                    .child(go),
            )
            .into_any_element()
    }

    fn import_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let go = if self.sec.key_busy {
            widgets::busy_button("secure-import-go", t("secure_key_working")).into_any_element()
        } else {
            widgets::primary_button("secure-import-go", t("secure_key_import"))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.secure_import(window, cx)),
                )
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .pt(px(theme::S2))
            .child(paragraph(t("secure_key_import_desc")))
            .child(widgets::notice(
                "triangle-alert",
                theme::warning(),
                t("secure_key_import_warn"),
            ))
            .child(field(&self.sec.key_text, true))
            .child(div().flex().child(field(&self.sec.key_password, false)))
            .children(self.sec.key_error.clone().map(widgets::error_note))
            .child(div().flex().child(go))
            .into_any_element()
    }

    pub(super) fn secure_requests(&self, cx: &mut Context<Self>) -> AnyElement {
        let requests = secure::requests();
        let mut list = Vec::new();
        list.push(paragraph(t("secure_requests_desc")).into_any_element());
        if requests.is_empty() {
            list.push(
                widgets::state("inbox", theme::muted(), t("secure_empty"), None, None)
                    .into_any_element(),
            );
        }
        for (i, r) in requests.into_iter().enumerate() {
            let accept = r.contact.identity.clone();
            let drop_peer = r.contact.identity.clone();
            let name = r.contact.kick_name.clone();
            // Verified on Kick (their bio carries their code) or not: a stranger either way.
            let proven = r.contact.kick_verified;
            let (tone, mark, proof) = if proven {
                (theme::accent(), "shield-check", t("secure_kick_verified"))
            } else {
                (theme::warning(), "shield-alert", t("secure_request_unproven"))
            };
            let messages: Vec<AnyElement> = r
                .messages
                .iter()
                .rev()
                .take(3)
                .rev()
                .map(|m| {
                    div()
                        .flex()
                        .gap(px(theme::S2))
                        .text_sm()
                        .child(div().flex_1().min_w_0().child(one_line(&m.text)))
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(theme::dim())
                                .child(secure::short_time(m.at)),
                        )
                        .into_any_element()
                })
                .collect();
            list.push(
                card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S3))
                            .child(kit::avatar(&secure::avatar(&name), 36., false, cx))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .text_xs()
                                            .text_color(tone)
                                            .child(ui::icon(mark, 12.).text_color(tone))
                                            .child(proof),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .px(px(theme::S3))
                            .py(px(theme::S2))
                            .rounded(px(theme::R_MD))
                            .bg(theme::ink(0.04))
                            .children(messages),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(theme::S2))
                            .child(
                                widgets::ghost_button(
                                    ("secure-request-delete", i),
                                    Some("trash-2"),
                                    t("delete"),
                                )
                                .on_click(move |_, _, cx| {
                                    secure::delete_request(&drop_peer);
                                    cx.refresh_windows();
                                }),
                            )
                            .child(
                                widgets::primary_button_icon(
                                    ("secure-request-accept", i),
                                    Some("check"),
                                    t("secure_request_accept"),
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, window, cx| {
                                        secure::accept_request(&accept);
                                        this.show(Shown::Secure(accept.clone()), window, cx);
                                    },
                                )),
                            ),
                    )
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                bar().child(
                    div()
                        .flex_1()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .child(t("secure_requests")),
                ),
            )
            .child(page_body("secure-requests", list))
            .into_any_element()
    }

    pub(super) fn secure_conversation(&mut self, peer: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(contact) = secure::contact(peer) else {
            return self.secure_home(cx);
        };
        let messages = secure::messages(peer);
        // A new message: scroll down to it.
        let newest = messages.last().map(|m| m.id.clone());
        if newest.is_some() && newest != self.sec.scrolled_to {
            self.sec.scroll.scroll_to_bottom();
            self.sec.scrolled_to = newest;
        }
        let name = contact.kick_name.clone();
        let status = self.status_line(&contact);
        let root = self.root.clone();
        let channel = Route::Channel {
            slug: secure::slug_of(&name),
        };
        let prefs = secure::chat_prefs(peer);
        let muted = prefs.muted(secure::now_secs());
        let menu_peer = peer.to_string();
        let safety_open = self.sec.safety;
        let header = bar()
            .child(kit::avatar(&secure::avatar(&name), 32., false, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child(div().truncate().child(name.clone()))
                            .child(ui::icon("lock", 12.).text_color(lock_tint(&contact)))
                            .when(muted, |d| {
                                d.child(ui::icon("bell-off", 12.).text_color(theme::dim()))
                            }),
                    )
                    .child(status),
            )
            .child(
                kit::icon_button(
                    "secure-safety",
                    if contact.verified {
                        "shield-check"
                    } else {
                        "shield"
                    },
                    t("secure_safety_title"),
                )
                .when(safety_open, |d| d.bg(theme::selected()))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.sec.safety = !this.sec.safety;
                    this.sec.copied = None;
                    cx.notify();
                })),
            )
            .child(
                kit::icon_button("secure-channel", "user", t("chats_channel"))
                    .on_click(move |_, _, cx| go(&root, channel.clone(), cx)),
            )
            .child(
                kit::icon_button("secure-more", "ellipsis-vertical", t("secure_menu_more"))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        this.open_chat_menu(
                            menu_peer.clone(),
                            e.position(),
                            gpui::Corner::TopRight,
                            true,
                            window,
                            cx,
                        );
                    })),
            );
        let banner = contact.key_changed.then(|| {
            div()
                .id("secure-key-changed")
                .flex_none()
                .px(px(theme::S4))
                .pt(px(theme::S3))
                .cursor_pointer()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.sec.safety = true;
                    cx.notify();
                }))
                .child(widgets::notice(
                    "shield-alert",
                    theme::warning(),
                    tf("secure_key_changed", &[&name]),
                ))
        });
        // They rejected my message for its key: say so with the tries left (none: they're done with me).
        let rejected = contact.key_rejected;
        let key_banner = rejected.map(|left| {
            let p = peer.to_string();
            let text = if left == 0 { tf("secure_key_locked", &[&name]) } else { tf("secure_key_wrong", &[&left]) };
            let row = div().id("secure-key-wrong").flex_none().px(px(theme::S4)).pt(px(theme::S3));
            let row = if left > 0 {
                row.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.ask_contact_key(p.clone(), window, cx)
                }))
            } else {
                row
            };
            row.child(widgets::notice("key-round", theme::danger(), text))
        });
        // They accept messages only with their key, and none came from them yet: ask for it.
        let key_banner = key_banner.or_else(|| (contact.key_required
            && !contact.has_key
            && !messages.iter().any(|m| !m.mine))
        .then(|| {
            let p = peer.to_string();
            div()
                .id("secure-key-needed")
                .flex_none()
                .px(px(theme::S4))
                .pt(px(theme::S3))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.ask_contact_key(p.clone(), window, cx)
                }))
                .child(widgets::notice(
                    "key-round",
                    theme::warning(),
                    tf("secure_key_needed", &[&name]),
                ))
        }));
        let safety = safety_open.then(|| self.safety_card(&contact, cx));
        let thread = self.thread(&messages, cx);
        // Kick green with text to send; a quiet glass disc while the box is empty.
        let ready = !self.sec.composer.read(cx).value().trim().is_empty();
        let send = if ready {
            kit::icon_primary("secure-send", "send", t("chat_send"))
        } else {
            let tip = t("chat_send");
            div()
                .id("secure-send")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded_full()
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .child(ui::icon("send", 16.).text_color(theme::dim()))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
        }
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.secure_send(window, cx)));
        let emoji_open = self.sec.emoji_open;
        let emoji_tip = t("emote_tab_emoji");
        let emoji_button = div()
            .id("secure-emoji")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded_full()
            .cursor_pointer()
            .when(emoji_open, |d| d.bg(theme::selected()))
            .hover(|s| s.bg(theme::hover()))
            .child(ui::icon("smile", 16.).text_color(if emoji_open {
                theme::accent()
            } else {
                theme::muted()
            }))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(emoji_tip.clone()).build(window, cx)
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.sec.emoji_open = !this.sec.emoji_open;
                if this.sec.emoji_open {
                    this.sec.emoji.update(cx, |p, cx| p.reset(window, cx));
                }
                // The box keeps the keyboard (typing goes on, Escape closes the panel).
                this.sec.composer.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }));
        let input = div()
            .flex_1()
            .min_w_0()
            .h(px(34.))
            .pl(px(theme::S3))
            .pr(px(3.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(theme::R_MD))
            .bg(theme::ink(0.05))
            .border_1()
            .border_color(theme::edge())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.sec.composer).appearance(false)),
            )
            .child(emoji_button);
        let emoji_panel = emoji_open.then(|| {
            widgets::pop_in(
                "secure-emoji-pop",
                theme::glass_card_r(theme::R_FLOAT)
                    .w_full()
                    .p(px(theme::S2))
                    .child(self.sec.emoji.clone()),
            )
        });
        let replying = self
            .sec
            .reply
            .as_ref()
            .and_then(|id| messages.iter().find(|m| &m.id == id))
            .map(|m| {
                let who = if m.mine {
                    t("secure_reply_you")
                } else {
                    name.clone().into()
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(quote(who, &m.text, m.mine))
                    .child(
                        div()
                            .id("secure-reply-cancel")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.))
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .child(ui::icon("x", 14.).text_color(theme::muted()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.sec.reply = None;
                                cx.notify();
                            })),
                    )
            });
        let composer = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .px(px(theme::S4))
            .py(px(theme::S3))
            .border_t_1()
            .border_color(theme::edge())
            // Escape in the box or the panel's search closes the panel, else drops the reply.
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key != "escape" || e.keystroke.modifiers.modified() {
                    return;
                }
                if this.sec.emoji_open {
                    this.sec.emoji_open = false;
                } else if this.sec.reply.is_some() {
                    this.sec.reply = None;
                } else {
                    return;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .children(
                self.sec
                    .send_error
                    .clone()
                    .map(|e| div().text_xs().text_color(theme::danger()).child(e)),
            )
            .children(replying)
            .children(emoji_panel)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(input)
                    .child(send),
            );
        // Either account unproven by its Kick bio: read-only, with a way to read the bio again.
        let unproven = if !secure::own_proven() {
            Some((t("secure_proof_own_bar"), None))
        } else if !contact.kick_verified {
            Some((tf("secure_proof_peer_bar", &[&name]), Some(peer.to_string())))
        } else {
            None
        };
        // Blocked: no box, a way to unblock instead.
        let composer: AnyElement = if let Some((text, peer_check)) = unproven.filter(|_| !prefs.blocked) {
            let checking = peer_check.as_deref().is_some_and(secure::is_checking) || (peer_check.is_none() && secure::own_bio().1);
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::S3))
                .px(px(theme::S4))
                .py(px(theme::S3))
                .border_t_1()
                .border_color(theme::edge())
                .child(ui::icon("shield-alert", 16.).text_color(theme::warning()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(theme::muted())
                        .child(text),
                )
                .child(if checking {
                    widgets::busy_button("secure-proof-check", t("secure_proof_check")).into_any_element()
                } else {
                    widgets::button_icon("secure-proof-check", Some("refresh-cw"), t("secure_proof_check"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            match &peer_check {
                                Some(p) => secure::check_bio(p, true),
                                // Mine: the card on the encrypted messages page says where the code goes.
                                None => {
                                    secure::refresh_own_bio();
                                    this.show(Shown::SecureHome, window, cx);
                                }
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .into_any_element()
        } else if prefs.blocked {
            let unblock = peer.to_string();
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::S3))
                .px(px(theme::S4))
                .py(px(theme::S3))
                .border_t_1()
                .border_color(theme::edge())
                .child(ui::icon("ban", 16.).text_color(theme::muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(theme::muted())
                        .child(tf("secure_blocked_bar", &[&name])),
                )
                .child(
                    widgets::button("secure-unblock", t("secure_menu_unblock")).on_click(
                        cx.listener(move |_, _: &ClickEvent, _, cx| {
                            secure::update_chat_prefs(&unblock, |p| p.blocked = false);
                            cx.notify();
                        }),
                    ),
                )
                .into_any_element()
        } else {
            composer.into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .children(banner)
            .children(key_banner)
            .children(safety)
            .child(thread)
            .child(composer)
            .into_any_element()
    }

    /// Under the name: online or last seen, and how far the person is verified.
    fn status_line(&self, c: &ContactInfo) -> AnyElement {
        let mut parts: Vec<String> = Vec::new();
        let mut online = false;
        if let Some(p) = secure::presence(&c.identity) {
            if p.online {
                online = true;
                parts.push(t("secure_online").to_string());
            } else if p.last_seen > 0 {
                parts.push(
                    tf("secure_last_seen", &[&secure::last_seen_text(p.last_seen)]).to_string(),
                );
            }
        }
        parts.push(
            if c.kick_verified {
                t("secure_kick_verified")
            } else if secure::is_checking(&c.identity) {
                t("secure_kick_checking")
            } else {
                t("secure_e2e")
            }
            .to_string(),
        );
        if c.verified {
            parts.push(t("secure_code_matched").to_string());
        }
        let (up, total) = secure::relays();
        if total > 0 && up == 0 {
            parts.push(t("secure_connecting").to_string());
        }
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .min_w_0()
            .text_xs()
            .text_color(theme::muted())
            .when(online, |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(6.))
                        .rounded_full()
                        .bg(theme::accent()),
                )
            })
            .child(div().truncate().child(parts.join(" · ")))
            .into_any_element()
    }

    /// The safety code (12 groups of 5 digits), the Kick account's proof, and marking verified.
    fn safety_card(&self, c: &ContactInfo, cx: &mut Context<Self>) -> AnyElement {
        let code = secure::safety_code(&c.identity).unwrap_or_default();
        let groups: Vec<String> = code.split_whitespace().map(str::to_string).collect();
        let mut grid = div()
            .id("secure-safety-code")
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(theme::S3))
            .py(px(theme::S3))
            .rounded(px(theme::R_MD))
            .bg(theme::ink(0.05))
            .border_1()
            .border_color(theme::edge())
            .cursor_pointer()
            .font_family(theme::FONT_MONO)
            .text_lg();
        for row in groups.chunks(3) {
            grid = grid.child(
                div().flex().children(
                    row.iter()
                        .map(|g| div().flex_1().text_center().child(g.clone())),
                ),
            );
        }
        let copied = self.sec.copied == Some("safety");
        let joined = groups.join(" ");
        let grid = grid.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(joined.clone()));
            this.sec.copied = Some("safety");
            cx.notify();
        }));
        let peer = c.identity.clone();
        let check = c.identity.clone();
        let verified = c.verified;
        let checking = secure::is_checking(&c.identity);
        let (kick_text, kick_tint) = if c.kick_verified {
            (
                tf("secure_kick_verified_bio", &[&c.kick_name]),
                theme::accent(),
            )
        } else if checking {
            (t("secure_kick_checking"), theme::muted())
        } else {
            (tf("secure_kick_unproven", &[&c.kick_name]), theme::dim())
        };
        div()
            .flex_none()
            .px(px(theme::S4))
            .pt(px(theme::S3))
            .child(
                card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .child(
                                div()
                                    .flex_1()
                                    .child(card_title("shield-check", t("secure_safety_title"))),
                            )
                            .child(if verified {
                                widgets::accent_pill(Some("check"), t("secure_verified"))
                                    .into_any_element()
                            } else {
                                widgets::soft_pill(None, t("secure_not_verified"))
                                    .into_any_element()
                            }),
                    )
                    .child(paragraph(tf("secure_safety_body", &[&c.kick_name])))
                    .child(grid)
                    .when(copied, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::accent())
                                .child(t("secure_code_copied")),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .line_height(px(17.))
                            .text_color(kick_tint)
                            .child(kick_text),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(theme::S2))
                            .child(if checking {
                                widgets::busy_button(
                                    "secure-bio-check",
                                    t("secure_kick_check_again"),
                                )
                                .into_any_element()
                            } else {
                                widgets::button_icon(
                                    "secure-bio-check",
                                    Some("refresh-cw"),
                                    t("secure_kick_check_again"),
                                )
                                .on_click(move |_, _, cx| {
                                    secure::check_bio(&check, true);
                                    cx.refresh_windows();
                                })
                                .into_any_element()
                            })
                            .child(
                                if verified {
                                    widgets::button("secure-verify", t("secure_unmark_verified"))
                                } else {
                                    widgets::primary_button(
                                        "secure-verify",
                                        t("secure_mark_verified"),
                                    )
                                }
                                .on_click(move |_, _, cx| {
                                    secure::set_verified(&peer, !verified);
                                    cx.refresh_windows();
                                }),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The messages as bubbles (mine on the right), with a day line where the day changes.
    fn thread(&self, messages: &[Message], cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().px(px(theme::S4)).py(px(theme::S3));
        if messages.is_empty() {
            list = list.child(widgets::state(
                "lock",
                theme::muted(),
                t("secure_e2e"),
                Some(t("secure_no_messages")),
                None,
            ));
        }
        let peer = match &self.shown {
            Some(Shown::Secure(p)) => p.clone(),
            _ => String::new(),
        };
        let name = secure::contact(&peer)
            .map(|c| c.kick_name)
            .unwrap_or_default();
        let mut last_day = String::new();
        let mut prev: Option<&Message> = None;
        for m in messages {
            let day = secure::day(m.at);
            let new_day = day != last_day;
            // A run of one sender's messages a few minutes apart is a group.
            let first = new_day
                || prev.is_none_or(|p| p.mine != m.mine || m.at.saturating_sub(p.at) > GROUP_GAP);
            prev = Some(m);
            if new_day {
                list = list.child(
                    div().flex().justify_center().py(px(theme::S2)).child(
                        div()
                            .px(px(10.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(theme::ink(0.05))
                            .text_xs()
                            .text_color(theme::dim())
                            .child(day.clone()),
                    ),
                );
                last_day = day;
            }
            let quoted = m.reply_to.as_ref().and_then(|id| {
                messages.iter().find(|q| &q.id == id).map(|q| {
                    let who: SharedString = if q.mine {
                        t("secure_reply_you")
                    } else {
                        name.clone().into()
                    };
                    (who, q.text.clone(), q.mine)
                })
            });
            list = list.child(self.bubble(&peer, m, first, quoted, cx));
        }
        div()
            .id("secure-thread")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.sec.scroll)
            .child(list)
            .into_any_element()
    }

    /// A bubble with the time (and my tick) sharing the last line when there's room; a group's first gets a
    /// sharper corner.
    fn bubble(
        &self,
        peer: &str,
        m: &Message,
        first: bool,
        quoted: Option<(SharedString, String, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let accent = theme::accent_hex();
        // Room kept free at the end of the last line for the time (and tick), bottom right.
        let room = if m.mine { 58. } else { 40. };
        let (text, big) = message_body(&m.id, &m.text, room, cx);
        let meta = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.))
            .ml_auto()
            .h(px(16.))
            .font(tabular())
            .text_size(px(10.5))
            .text_color(if m.mine && !big {
                theme::muted()
            } else {
                theme::dim()
            })
            .child(secure::clock(m.at))
            .when(m.mine, |d| d.children(tick(m)))
            // Under big emotes: on a small pill, like a sticker's.
            .when(big, |d| d.px(px(6.)).rounded_full().bg(theme::ink(0.07)));
        // The text alone decides the bubble's size (the time's room included), so it's never cut narrower than
        // it measured; the time is laid over that room. Big emotes: the time under them.
        let content = if big {
            div().flex().flex_col().gap(px(4.)).child(text).child(meta)
        } else {
            div()
                .relative()
                .child(text)
                .child(meta.absolute().right_0().bottom(px(2.)))
        };
        let (menu_peer, menu_id, menu_text) = (peer.to_string(), m.id.clone(), m.text.clone());
        let body = div()
            .max_w(relative(0.72))
            .min_w(px(56.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .pl(px(10.))
            .pr(px(8.))
            .pt(px(6.))
            .pb(px(5.))
            .rounded(px(16.))
            .when(first && m.mine && !big, |d| d.rounded_tr(px(5.)))
            .when(first && !m.mine && !big, |d| d.rounded_tl(px(5.)))
            .when(!big, |d| d.border_1())
            .when(m.mine && !big, |d| {
                d.bg(theme::alpha(accent, 0.16))
                    .border_color(theme::alpha(accent, 0.3))
            })
            .when(!m.mine && !big, |d| {
                d.bg(theme::ink(0.06)).border_color(theme::edge())
            })
            .when(big && m.mine, |d| d.items_end())
            .children(quoted.map(|(who, text, mine)| quote(who, &text, mine)))
            .child(content)
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_message_menu(
                        menu_peer.clone(),
                        menu_id.clone(),
                        menu_text.clone(),
                        e.position,
                        window,
                        cx,
                    );
                }),
            );
        div()
            .flex()
            .w_full()
            .mt(px(if first { 8. } else { 2. }))
            .when(m.mine, |d| d.justify_end())
            .child(body)
            .into_any_element()
    }
}

/// A message of at most this many emotes (and spaces) is drawn big, without a bubble.
const BIG_EMOTES: usize = 3;
/// The most of a message drawn (characters) and the most emotes drawn as pictures; a peer's message is
/// one element per word, so a huge one would stall every frame.
const MAX_SHOWN_CHARS: usize = 4000;
const MAX_SHOWN_EMOTES: usize = 100;

/// `text` cut to `max` characters, with an ellipsis when cut.
fn clipped(text: &str, max: usize) -> std::borrow::Cow<'_, str> {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]).into(),
        None => text.into(),
    }
}
/// One sender's messages closer than this (seconds) are drawn as a group.
const GROUP_GAP: u64 = 300;

/// A message's text with Kick emote tags (`[emote:<id>:<name>]`) as pictures, `room` px kept free after the
/// last word; also returns whether it's only a few emotes (drawn big).
fn message_body(key: &str, text: &str, room: f32, cx: &mut gpui::App) -> (AnyElement, bool) {
    let text = clipped(text, MAX_SHOWN_CHARS);
    let text = text.as_ref();
    let mut pieces = emoji_picker::pieces(text);
    // Past the cap, emotes show as their names.
    for p in pieces
        .iter_mut()
        .filter(|p| matches!(p, Piece::Emote { .. }))
        .skip(MAX_SHOWN_EMOTES)
    {
        if let Piece::Emote { name, .. } = *p {
            *p = Piece::Text(name);
        }
    }
    let emotes = pieces
        .iter()
        .filter(|p| matches!(p, Piece::Emote { .. }))
        .count();
    if emotes == 0 {
        // No-break spaces after the text keep the time's room with the last word.
        let ts = cx.text_system().clone();
        let font = ts.resolve_font(&gpui::font(crate::ui::font_pref::family()));
        let nbsp = ts
            .advance(font, px(14.), '\u{a0}')
            .map(|s| f32::from(s.width))
            .unwrap_or(4.)
            .max(1.);
        let n = (room / nbsp).ceil() as usize;
        let mut padded = text.trim_end().to_string();
        padded.extend(std::iter::repeat_n('\u{a0}', n));
        return (div().text_sm().child(padded).into_any_element(), false);
    }
    let only = emotes <= BIG_EMOTES
        && pieces.iter().all(|p| match p {
            Piece::Text(t) => t.trim().is_empty(),
            Piece::Emote { .. } => true,
        });
    if only {
        let mut row = div().flex().items_center().gap(px(4.));
        for (i, p) in pieces.into_iter().enumerate() {
            if let Piece::Emote { id, name } = p {
                row = row.child(emote((key, i), id, name, 48., cx));
            }
        }
        return (row.into_any_element(), true);
    }
    // Words and emotes wrap together, as in the channel chat.
    let mut flow = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(4.))
        .text_sm()
        .line_height(px(22.));
    for (i, p) in pieces.into_iter().enumerate() {
        match p {
            Piece::Text(t) => {
                for word in t.split_whitespace() {
                    flow = flow.child(div().child(word.to_string()));
                }
            }
            Piece::Emote { id, name } => flow = flow.child(emote((key, i), id, name, 22., cx)),
        }
    }
    flow = flow.child(div().flex_none().w(px(room)).h(px(16.)));
    (flow.into_any_element(), false)
}

/// A Kick emote in a message, its name in the tooltip.
fn emote(
    (key, i): (&str, usize),
    id: u64,
    name: &str,
    size: f32,
    cx: &mut gpui::App,
) -> AnyElement {
    let tip: SharedString = name.to_string().into();
    div()
        .id(SharedString::from(format!("secure-emote-{key}-{i}")))
        .flex_none()
        .child(emoji_picker::emote_image(id, size, cx))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .into_any_element()
}
