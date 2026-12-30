//! Encrypted conversations' menus (row or message right-click, the header's ⋮) and the confirm dialog.

use super::{ChatsPage, Shown};
use crate::system::i18n::{t, tf};
use crate::root::{Route, go};
use crate::{chat::secure, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Corner, FocusHandle, FontWeight, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, SharedString, Styled,
    Window, anchored, deferred, div, point, prelude::*, px,
};

#[derive(Clone)]
pub(super) enum MenuTarget {
    Chat(String),
    Message {
        peer: String,
        id: String,
        text: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuPage {
    Main,
    Mute,
}

pub(super) struct Menu {
    target: MenuTarget,
    at: Point<Pixels>,
    corner: Corner,
    page: MenuPage,
    /// Opened from the conversation's header, with its extra entries.
    header: bool,
    /// Which opening this is, so a click outside an older menu doesn't close a newer one.
    serial: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfirmKind {
    Clear,
    Block,
    Delete,
}

pub(super) struct Confirm {
    kind: ConfirmKind,
    peer: String,
    name: String,
}

/// The dialog asking for someone's message key.
struct KeyPrompt {
    peer: String,
    name: String,
    /// A key of theirs is stored and can be forgotten.
    has_key: bool,
}

pub(super) struct MenuUi {
    menu: Option<Menu>,
    confirm: Option<Confirm>,
    key: Option<KeyPrompt>,
    serial: u64,
    menu_focus: FocusHandle,
    confirm_focus: FocusHandle,
}

impl MenuUi {
    pub(super) fn new(cx: &mut gpui::App) -> Self {
        MenuUi {
            menu: None,
            confirm: None,
            key: None,
            serial: 0,
            menu_focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle(),
        }
    }

    /// Another view shows: nothing of the last one stays up.
    pub(super) fn reset(&mut self) {
        self.menu = None;
        self.confirm = None;
        self.key = None;
    }
}

const MUTE_8H: u64 = 8 * 3600;
const MUTE_WEEK: u64 = 7 * 24 * 3600;

/// A menu row: icon and label, red when `danger`, a chevron when it opens a submenu.
fn row(
    id: &'static str,
    icon: &str,
    label: SharedString,
    danger: bool,
    more: bool,
) -> gpui::Stateful<gpui::Div> {
    let tint = if danger {
        theme::danger()
    } else {
        theme::text()
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(32.))
        .px(px(10.))
        .rounded(px(theme::R_SM))
        .cursor_pointer()
        .text_sm()
        .text_color(tint)
        .hover(|s| {
            if danger {
                s.bg(theme::alpha(0xff5a5c, 0.12))
            } else {
                s.bg(theme::hover())
            }
        })
        .active(|s| s.bg(theme::pressed()))
        .child(ui::icon(icon, 15.).text_color(if danger {
            theme::danger()
        } else {
            theme::muted()
        }))
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when(more, |d| {
            d.child(ui::icon("chevron-right", 14.).text_color(theme::dim()))
        })
}

fn separator() -> gpui::Div {
    div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(theme::edge())
}

impl ChatsPage {
    /// Opens a conversation's menu at `at` (from its row, or from its header when `header`).
    pub(super) fn open_chat_menu(
        &mut self,
        peer: String,
        at: Point<Pixels>,
        corner: Corner,
        header: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu(MenuTarget::Chat(peer), at, corner, header, window, cx);
    }

    pub(super) fn open_message_menu(
        &mut self,
        peer: String,
        id: String,
        text: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = MenuTarget::Message { peer, id, text };
        self.open_menu(target, at, Corner::TopLeft, false, window, cx);
    }

    fn open_menu(
        &mut self,
        target: MenuTarget,
        at: Point<Pixels>,
        corner: Corner,
        header: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = &mut self.sec.menus;
        m.serial += 1;
        m.menu = Some(Menu {
            target,
            at,
            corner,
            page: MenuPage::Main,
            header,
            serial: m.serial,
        });
        window.focus(&m.menu_focus);
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.sec.menus.menu = None;
        cx.notify();
    }

    pub(super) fn ask(
        &mut self,
        kind: ConfirmKind,
        peer: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = secure::contact(&peer)
            .map(|c| c.kick_name)
            .unwrap_or_default();
        self.sec.menus.menu = None;
        self.sec.menus.confirm = Some(Confirm { kind, peer, name });
        window.focus(&self.sec.menus.confirm_focus);
        cx.notify();
    }

    /// Asks for the message key `peer` shared; they accept messages only with it.
    pub(super) fn ask_contact_key(
        &mut self,
        peer: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let contact = secure::contact(&peer);
        let name = contact
            .as_ref()
            .map(|c| c.kick_name.clone())
            .unwrap_or_default();
        let has_key = contact.is_some_and(|c| c.has_key);
        self.sec.menus.menu = None;
        self.sec.menus.key = Some(KeyPrompt {
            peer,
            name,
            has_key,
        });
        self.sec.key_input.update(cx, |i, cx| {
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    /// Saves the typed 4-digit key and closes the dialog.
    pub(super) fn save_contact_key(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let typed = self.sec.key_input.read(cx).value().to_string();
        if typed.len() != 4 {
            return;
        }
        if let Some(k) = self.sec.menus.key.take() {
            secure::set_contact_key(&k.peer, Some(typed));
        }
        cx.notify();
    }

    fn forget_contact_key(&mut self, cx: &mut Context<Self>) {
        if let Some(k) = self.sec.menus.key.take() {
            secure::set_contact_key(&k.peer, None);
        }
        cx.notify();
    }

    fn cancel_key(&mut self, cx: &mut Context<Self>) {
        self.sec.menus.key = None;
        cx.notify();
    }

    fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        self.sec.menus.confirm = None;
        cx.notify();
    }

    fn run_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.sec.menus.confirm.take() else {
            return;
        };
        match c.kind {
            ConfirmKind::Clear => secure::clear_conversation(&c.peer),
            ConfirmKind::Block => secure::update_chat_prefs(&c.peer, |p| p.blocked = true),
            ConfirmKind::Delete => {
                secure::delete_conversation(&c.peer);
                if self.shown.as_ref() == Some(&Shown::Secure(c.peer.clone())) {
                    self.show_first(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// The open menu and the confirm dialog, drawn over everything.
    pub(super) fn secure_overlays(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some(menu) = self.menu_view(cx) {
            out.push(menu);
        }
        if let Some(dialog) = self.confirm_view(window, cx) {
            out.push(dialog);
        }
        if let Some(dialog) = self.key_view(window, cx) {
            out.push(dialog);
        }
        out
    }

    fn menu_view(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.sec.menus.menu.as_ref()?;
        let (serial, at, corner, page, header) =
            (menu.serial, menu.at, menu.corner, menu.page, menu.header);
        let items: Vec<AnyElement> = match menu.target.clone() {
            MenuTarget::Chat(peer) if page == MenuPage::Mute => self.mute_items(peer, cx),
            MenuTarget::Chat(peer) => self.chat_items(peer, header, cx),
            MenuTarget::Message { peer, id, text } => self.message_items(peer, id, text, cx),
        };
        let pane = theme::menu_pane()
            .relative()
            .child(theme::rim(theme::R_FLOAT))
            .w(px(244.))
            .p(px(4.))
            .flex()
            .flex_col()
            .children(items);
        Some(
            deferred(
                anchored()
                    .position(at)
                    .anchor(corner)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .id("secure-menu")
                            .track_focus(&self.sec.menus.menu_focus)
                            .my(px(4.))
                            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                                if e.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    this.close_menu(cx);
                                }
                            }))
                            .on_mouse_down_out(cx.listener(
                                move |this, _: &MouseDownEvent, _, cx| {
                                    if this
                                        .sec
                                        .menus
                                        .menu
                                        .as_ref()
                                        .is_some_and(|m| m.serial == serial)
                                    {
                                        this.close_menu(cx);
                                    }
                                },
                            ))
                            .child(widgets::pop_in(("secure-menu-pop", serial as usize), pane)),
                    ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    fn chat_items(
        &mut self,
        peer: String,
        header: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let prefs = secure::chat_prefs(&peer);
        let unread = secure::conversations()
            .into_iter()
            .find(|c| c.contact.identity == peer)
            .map(|c| c.unread)
            .unwrap_or(0);
        let now = secure::now_secs();
        let mut items = Vec::new();
        let pinned = prefs.pinned_at > 0;
        let p = peer.clone();
        items.push(
            row(
                "secure-menu-pin",
                if pinned { "pin-off" } else { "pin" },
                t(if pinned {
                    "secure_menu_unpin"
                } else {
                    "secure_menu_pin"
                }),
                false,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                secure::update_chat_prefs(&p, |x| {
                    x.pinned_at = if pinned { 0 } else { now.max(1) }
                });
                this.close_menu(cx);
            }))
            .into_any_element(),
        );
        let is_unread = unread > 0 || prefs.marked_unread;
        let p = peer.clone();
        items.push(
            row(
                "secure-menu-read",
                if is_unread {
                    "check-check"
                } else {
                    "message-circle"
                },
                t(if is_unread {
                    "secure_menu_mark_read"
                } else {
                    "secure_menu_mark_unread"
                }),
                false,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if is_unread {
                    secure::mark_read(&p);
                } else {
                    secure::update_chat_prefs(&p, |x| x.marked_unread = true);
                }
                this.close_menu(cx);
            }))
            .into_any_element(),
        );
        // Mute: a submenu for how long, or unmute.
        let muted = prefs.muted(now);
        let p = peer.clone();
        items.push(
            row(
                "secure-menu-mute",
                if muted { "bell" } else { "bell-off" },
                t(if muted {
                    "secure_menu_unmute"
                } else {
                    "secure_menu_mute"
                }),
                false,
                !muted,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if muted {
                    secure::update_chat_prefs(&p, |x| x.muted_until = 0);
                    this.close_menu(cx);
                } else if let Some(m) = this.sec.menus.menu.as_mut() {
                    m.page = MenuPage::Mute;
                    cx.notify();
                }
            }))
            .into_any_element(),
        );
        let quiet = prefs.no_sound;
        let p = peer.clone();
        items.push(
            row(
                "secure-menu-sound",
                if quiet { "volume-2" } else { "volume-x" },
                t(if quiet {
                    "secure_menu_sound_on"
                } else {
                    "secure_menu_sound_off"
                }),
                false,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                secure::update_chat_prefs(&p, |x| x.no_sound = !quiet);
                this.close_menu(cx);
            }))
            .into_any_element(),
        );
        if header {
            items.push(separator().into_any_element());
            items.push(
                row(
                    "secure-menu-safety",
                    "shield-check",
                    t("secure_safety_title"),
                    false,
                    false,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.sec.safety = true;
                    this.sec.copied = None;
                    this.close_menu(cx);
                }))
                .into_any_element(),
            );
            let name = secure::contact(&peer)
                .map(|c| c.kick_name)
                .unwrap_or_default();
            let root = self.root.clone();
            items.push(
                row(
                    "secure-menu-channel",
                    "user",
                    t("chats_channel"),
                    false,
                    false,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.close_menu(cx);
                    go(
                        &root,
                        Route::Channel {
                            slug: secure::slug_of(&name),
                        },
                        cx,
                    );
                }))
                .into_any_element(),
            );
        }
        // They accept messages only with their key: enter or forget it.
        if let Some(c) = secure::contact(&peer).filter(|c| c.key_required) {
            let p = peer.clone();
            items.push(
                row(
                    "secure-menu-key",
                    "key-round",
                    t("secure_key_title"),
                    false,
                    false,
                )
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(if c.has_key {
                            theme::accent()
                        } else {
                            theme::warning()
                        })
                        .child(t(if c.has_key {
                            "secure_key_set"
                        } else {
                            "secure_key_missing"
                        })),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.ask_contact_key(p.clone(), window, cx)
                }))
                .into_any_element(),
            );
        }
        items.push(separator().into_any_element());
        let p = peer.clone();
        items.push(
            row(
                "secure-menu-clear",
                "message-square-off",
                t("secure_menu_clear"),
                false,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.ask(ConfirmKind::Clear, p.clone(), window, cx)
            }))
            .into_any_element(),
        );
        let blocked = prefs.blocked;
        let p = peer.clone();
        items.push(
            row(
                "secure-menu-block",
                "ban",
                t(if blocked {
                    "secure_menu_unblock"
                } else {
                    "secure_menu_block"
                }),
                !blocked,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if blocked {
                    secure::update_chat_prefs(&p, |x| x.blocked = false);
                    this.close_menu(cx);
                } else {
                    this.ask(ConfirmKind::Block, p.clone(), window, cx);
                }
            }))
            .into_any_element(),
        );
        items.push(
            row(
                "secure-menu-delete",
                "trash-2",
                t("secure_delete_chat"),
                true,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.ask(ConfirmKind::Delete, peer.clone(), window, cx)
            }))
            .into_any_element(),
        );
        items
    }

    fn mute_items(&mut self, peer: String, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut items = vec![
            div()
                .id("secure-mute-back")
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .px(px(6.))
                .rounded(px(theme::R_SM))
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::muted())
                .hover(|s| s.bg(theme::hover()))
                .child(ui::icon("chevron-left", 14.).text_color(theme::muted()))
                .child(t("secure_menu_mute"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(m) = this.sec.menus.menu.as_mut() {
                        m.page = MenuPage::Main;
                        cx.notify();
                    }
                }))
                .into_any_element(),
            separator().into_any_element(),
        ];
        let choices: [(&'static str, &'static str, Option<u64>); 3] = [
            ("secure-mute-8h", "secure_mute_8h", Some(MUTE_8H)),
            ("secure-mute-week", "secure_mute_week", Some(MUTE_WEEK)),
            ("secure-mute-always", "secure_mute_always", None),
        ];
        for (id, key, length) in choices {
            let p = peer.clone();
            items.push(
                row(id, "bell-off", t(key), false, false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let until = length
                            .map(|l| secure::now_secs().saturating_add(l))
                            .unwrap_or(u64::MAX);
                        secure::update_chat_prefs(&p, |x| x.muted_until = until);
                        this.close_menu(cx);
                    }))
                    .into_any_element(),
            );
        }
        items
    }

    fn message_items(
        &mut self,
        peer: String,
        id: String,
        text: String,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let reply_id = id.clone();
        vec![
            row("secure-msg-reply", "reply", t("reply"), false, false)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.sec.reply = Some(reply_id.clone());
                    this.sec.composer.update(cx, |i, cx| i.focus(window, cx));
                    this.close_menu(cx);
                }))
                .into_any_element(),
            row(
                "secure-msg-copy",
                "copy",
                t("secure_menu_copy"),
                false,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                this.close_menu(cx);
            }))
            .into_any_element(),
            separator().into_any_element(),
            row(
                "secure-msg-delete",
                "trash-2",
                t("secure_menu_delete_me"),
                true,
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                secure::delete_message(&peer, &id);
                if this.sec.reply.as_deref() == Some(id.as_str()) {
                    this.sec.reply = None;
                }
                this.close_menu(cx);
            }))
            .into_any_element(),
        ]
    }

    fn confirm_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.sec.menus.confirm.as_ref()?;
        let (icon, title, text, action) = match c.kind {
            ConfirmKind::Clear => (
                "message-square-off",
                tf("secure_clear_title", &[&c.name]),
                t("secure_clear_desc"),
                t("secure_menu_clear"),
            ),
            ConfirmKind::Block => (
                "ban",
                tf("secure_block_title", &[&c.name]),
                t("secure_block_desc"),
                t("secure_menu_block"),
            ),
            ConfirmKind::Delete => (
                "trash-2",
                tf("secure_delete_title", &[&c.name]),
                t("secure_delete_desc"),
                t("delete"),
            ),
        };
        let danger = theme::danger();
        let card = theme::float_pane_r(theme::R_PANEL)
            .w(px(380.))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            // Clicks on the card don't reach the backdrop, which cancels.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(40.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme::alpha(0xff5a5c, 0.14))
                            .border_1()
                            .border_color(theme::alpha(0xff5a5c, 0.28))
                            .child(ui::icon(icon, 18.).text_color(danger)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .pt(px(2.))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(div().text_sm().text_color(theme::muted()).child(text)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(theme::S2))
                    .child(
                        widgets::ghost_button("secure-confirm-cancel", None, t("cancel")).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_confirm(cx)),
                        ),
                    )
                    .child(
                        widgets::danger_button("secure-confirm-ok", None, action)
                            .bg(danger)
                            .border_color(gpui::transparent_black())
                            .text_color(gpui::rgb(0xffffff))
                            .hover(|s| s.bg(gpui::rgb(theme::shade(0xff5a5c, 0.12))))
                            .active(|s| s.bg(gpui::rgb(theme::shade(0xff5a5c, -0.1))))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.run_confirm(window, cx)
                            })),
                    ),
            );
        let size = window.viewport_size();
        Some(
            deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .id("secure-confirm")
                        .relative()
                        .w(size.width)
                        .h(size.height)
                        .occlude()
                        .track_focus(&self.sec.menus.confirm_focus)
                        .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                            match e.keystroke.key.as_str() {
                                "escape" => this.cancel_confirm(cx),
                                "enter" => this.run_confirm(window, cx),
                                _ => return,
                            }
                            cx.stop_propagation();
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _, cx| this.cancel_confirm(cx)),
                        )
                        .child(theme::veil())
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(widgets::pop_in("secure-confirm-pop", card)),
                        ),
                ),
            )
            .with_priority(5)
            .into_any_element(),
        )
    }
    fn key_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let k = self.sec.menus.key.as_ref()?;
        let ready = self.sec.key_input.read(cx).value().len() == 4;
        let card = theme::float_pane_r(theme::R_PANEL)
            .w(px(380.))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(40.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme::alpha(theme::accent_hex(), 0.14))
                            .border_1()
                            .border_color(theme::alpha(theme::accent_hex(), 0.3))
                            .child(ui::icon("key-round", 18.).text_color(theme::accent())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .pt(px(2.))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t("secure_key_title")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme::muted())
                                    .child(tf("secure_key_enter_desc", &[&k.name])),
                            ),
                    ),
            )
            .child(
                div()
                    .h(px(44.))
                    .px(px(theme::S4))
                    .flex()
                    .items_center()
                    .rounded(px(theme::R_MD))
                    .bg(theme::field())
                    .border_1()
                    .border_color(theme::edge_strong())
                    .font_family(theme::FONT_MONO)
                    .text_size(px(20.))
                    .child(
                        gpui_component::input::Input::new(&self.sec.key_input).appearance(false),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .when(k.has_key, |d| {
                        d.child(
                            widgets::ghost_button(
                                "secure-key-forget",
                                Some("trash-2"),
                                t("secure_key_forget"),
                            )
                            .text_color(theme::danger())
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| this.forget_contact_key(cx),
                            )),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        widgets::ghost_button("secure-key-cancel", None, t("cancel")).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_key(cx)),
                        ),
                    )
                    .child(
                        widgets::primary_button("secure-key-save", t("secure_key_save"))
                            .when(!ready, |d| d.opacity(0.45).cursor_default())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.save_contact_key(window, cx)
                            })),
                    ),
            );
        let size = window.viewport_size();
        Some(
            deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .id("secure-key-dialog")
                        .relative()
                        .w(size.width)
                        .h(size.height)
                        .occlude()
                        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                            if e.keystroke.key == "escape" {
                                cx.stop_propagation();
                                this.cancel_key(cx);
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _, cx| this.cancel_key(cx)),
                        )
                        .child(theme::veil())
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(widgets::pop_in("secure-key-pop", card)),
                        ),
                ),
            )
            .with_priority(5)
            .into_any_element(),
        )
    }
}
