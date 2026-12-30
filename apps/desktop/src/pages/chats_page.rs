//! The Chats page: followed chats listed like a messenger's conversations (encrypted ones first),
//! beside the open conversation or the mentions across all of them. Encrypted views are in `secure_view`.

mod secure_menu;
mod secure_view;

use crate::chat::chat_view::{ChatPanel, ChatTarget};
use crate::chat::chats::{self, Room};
use crate::system::i18n::{t, tf};
use crate::root::{Root, Route, go};
use crate::chat::secure::{self, Phase};
use crate::{ui::kit, system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};

const LIST_W: f32 = 320.;
/// Channel lookup timeout (slow connection or proxy).
const ADD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

#[derive(Clone, PartialEq, Eq)]
enum Shown {
    Room(i64),
    Mentions,
    /// An encrypted conversation, by the contact's identity.
    Secure(String),
    /// Encrypted messages home: turning on, new conversation, bio code, privacy and keys.
    SecureHome,
    /// Encrypted messages from people not verified yet.
    SecureRequests,
}

thread_local! {
    static PAGE: std::cell::RefCell<Option<WeakEntity<ChatsPage>>> = const { std::cell::RefCell::new(None) };
}

/// A part asked for by a clicked notification, and when; shown on the next draw.
static WANT: std::sync::Mutex<Option<(crate::chat::chat_view::notify::Goal, std::time::Instant)>> =
    std::sync::Mutex::new(None);
/// How long a requested conversation waits for encrypted messages to open (right after startup).
const WANT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

pub fn want(goal: crate::chat::chat_view::notify::Goal) {
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = Some((goal, std::time::Instant::now()));
}

/// Redraws the page, if open, when the chats change.
pub fn changed(cx: &mut App) {
    if let Some(page) = PAGE.with(|p| p.borrow().as_ref().and_then(|p| p.upgrade())) {
        page.update(cx, |_, cx| cx.notify());
    }
}

pub struct ChatsPage {
    root: WeakEntity<Root>,
    shown: Option<Shown>,
    panel: Option<(i64, Entity<ChatPanel>)>,
    add_open: bool,
    input: Entity<InputState>,
    adding: bool,
    add_error: Option<SharedString>,
    /// The new chat box writes to someone privately (else it adds a channel's chat).
    add_private: bool,
    sec: secure_view::SecureUi,
    _subscriptions: Vec<Subscription>,
}

impl ChatsPage {
    pub fn new(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        PAGE.with(|p| *p.borrow_mut() = Some(cx.entity().downgrade()));
        let input =
            cx.new(|cx| {
                InputState::new(window, cx).placeholder(if session::signed_in() {
                    t("chats_new_private_placeholder")
                } else {
                    t("chats_add_placeholder")
                })
            });
        let sub = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.submit_new(window, cx);
            }
        });
        let (sec, mut subscriptions) = secure_view::SecureUi::new(window, cx);
        subscriptions.push(sub);
        let conversations = secure::conversations();
        let mut page = ChatsPage {
            root,
            shown: None,
            panel: None,
            add_open: chats::rooms().is_empty() && conversations.is_empty(),
            input,
            adding: false,
            add_error: None,
            add_private: true,
            sec,
            _subscriptions: subscriptions,
        };
        if let Some(first) = conversations.first() {
            page.show(Shown::Secure(first.contact.identity.clone()), window, cx);
        } else if let Some(first) = chats::rooms().first() {
            page.show(Shown::Room(first.chatroom_id), window, cx);
        }
        page
    }

    fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown.as_ref() != Some(&shown) {
            self.sec.reset_view();
        }
        secure::set_open(match &shown {
            Shown::Secure(peer) => Some(peer.clone()),
            _ => None,
        });
        self.shown = Some(shown.clone());
        match shown {
            Shown::Room(id) => {
                chats::set_open(Some(id));
                if self.panel.as_ref().is_none_or(|(open, _)| *open != id) {
                    if let Some(room) = chats::rooms().into_iter().find(|r| r.chatroom_id == id) {
                        let root = self.root.clone();
                        let panel = cx.new(|cx| ChatPanel::new(root, window, cx));
                        panel.update(cx, |p, cx| {
                            p.set_bubbles(true, cx);
                            p.set_channel(
                                ChatTarget {
                                    slug: room.slug.clone(),
                                    channel_id: Some(room.channel_id),
                                    chatroom_id: room.chatroom_id,
                                },
                                cx,
                            )
                        });
                        self.panel = Some((id, panel));
                    }
                }
            }
            Shown::Mentions => {
                chats::set_open(None);
                chats::read_mentions();
                // The conversation's connection isn't needed while the mentions show.
                self.panel = None;
            }
            Shown::Secure(peer) => {
                chats::set_open(None);
                self.panel = None;
                // Their code has to stay in their bio: read again (not more than every few minutes).
                if secure::contact(&peer).is_some() {
                    secure::check_bio(&peer, false);
                }
                self.sec.composer.update(cx, |i, cx| i.focus(window, cx));
            }
            Shown::SecureHome => {
                chats::set_open(None);
                self.panel = None;
            }
            Shown::SecureRequests => {
                chats::set_open(None);
                self.panel = None;
            }
        }
        cx.notify();
    }

    /// Shows the first conversation left after the open one went away.
    fn show_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = None;
        self.shown = None;
        secure::set_open(None);
        if let Some(first) = secure::conversations().first() {
            self.show(Shown::Secure(first.contact.identity.clone()), window, cx);
        } else if let Some(first) = chats::rooms().first() {
            self.show(Shown::Room(first.chatroom_id), window, cx);
        }
        cx.notify();
    }

    /// Private messages need a Kick account; signed out the box only adds channels.
    fn private_new(&self) -> bool {
        self.add_private && session::signed_in()
    }

    fn set_new_kind(&mut self, private: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.add_private = private;
        self.add_error = None;
        let placeholder = if private { t("chats_new_private_placeholder") } else { t("chats_add_placeholder") };
        self.input.update(cx, |i, cx| {
            i.set_placeholder(placeholder, window, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    fn submit_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.private_new() {
            self.secure_new(window, cx)
        } else {
            self.add(window, cx)
        }
    }

    /// Adds the typed channel (a name or a link to it).
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding {
            return;
        }
        let slug = typed_slug(&self.input.read(cx).value());
        if slug.is_empty() {
            return;
        }
        self.adding = true;
        self.add_error = None;
        cx.notify();
        log::info!("chats: adding {slug}");
        let fetch = rt::spawn(async move {
            match tokio::time::timeout(ADD_TIMEOUT, rt::api().channel(&slug)).await {
                Ok(result) => result.map_err(|e| e.to_string()),
                Err(_) => Err("timed out".to_string()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = fetch.await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.adding = false;
                match result {
                    Some(Ok(channel)) => match channel.chatroom_id() {
                        Some(chatroom_id) => {
                            chats::add(Room {
                                slug: channel.slug.clone(),
                                name: channel.username().to_string(),
                                avatar: channel.effective_profile_pic_url(),
                                channel_id: channel.id,
                                chatroom_id,
                                verified: channel.verified.unwrap_or(false),
                            });
                            page.input.update(cx, |i, cx| i.set_value("", window, cx));
                            page.add_open = false;
                            page.show(Shown::Room(chatroom_id), window, cx);
                        }
                        None => {
                            log::warn!("chats: {} has no chatroom", channel.slug);
                            page.add_error = Some(t("chats_add_failed"));
                        }
                    },
                    Some(Err(e)) => {
                        log::warn!("chats: adding a chat failed: {e}");
                        page.add_error = Some(if e == "timed out" {
                            t("chats_add_timeout")
                        } else {
                            t("chats_add_failed")
                        });
                    }
                    None => {
                        log::warn!("chats: adding a chat was cancelled");
                        page.add_error = Some(t("chats_add_failed"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        chats::remove(id);
        crate::chat::chats_window::close(id, cx);
        if self.shown == Some(Shown::Room(id)) {
            self.show_first(window, cx);
        }
        cx.notify();
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rooms = chats::rooms();
        let mentions = chats::unread_mentions();
        let head = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .px(px(theme::S4))
            .h(px(56.))
            .flex_none()
            .child(
                div()
                    .flex_1()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(t("chats_title")),
            )
            .when(session::signed_in(), |d| {
                d.child(
                    kit::icon_button("chats-secure", "settings", t("secure_title")).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.show(Shown::SecureHome, window, cx)
                        }),
                    ),
                )
            })
            .child(
                kit::icon_button(
                    "chats-add",
                    if self.add_open { "x" } else { "plus" },
                    t("chats_new"),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.add_open = !this.add_open;
                    this.add_error = None;
                    if this.add_open {
                        this.input.update(cx, |i, cx| i.focus(window, cx));
                    }
                    cx.notify();
                })),
            );
        // A new chat: a private (encrypted) message to someone, or a channel's public chat.
        let private = self.private_new();
        let add = self.add_open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(theme::S2))
                .px(px(theme::S4))
                .pb(px(theme::S3))
                .when(session::signed_in(), |d| {
                    d.child(
                        widgets::segmented()
                            .w_full()
                            .child(
                                widgets::segment("chats-new-private", Some("lock"), t("chats_new_private"), private)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.set_new_kind(true, window, cx)
                                    })),
                            )
                            .child(
                                widgets::segment("chats-new-channel", Some("hash"), t("chats_new_channel"), !private)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.set_new_kind(false, window, cx)
                                    })),
                            ),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(34.))
                                .px(px(theme::S3))
                                .flex()
                                .items_center()
                                .rounded(px(theme::R_MD))
                                .bg(theme::ink(0.05))
                                .border_1()
                                .border_color(theme::edge())
                                .child(Input::new(&self.input).appearance(false)),
                        )
                        .child({
                            let label = if private { t("chats_new_write") } else { t("chats_add_button") };
                            if self.adding {
                                widgets::busy_button("chats-add-go", label).into_any_element()
                            } else {
                                widgets::primary_button_icon("chats-add-go", None, label)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.submit_new(window, cx)
                                    }))
                                    .into_any_element()
                            }
                        }),
                )
                .children(
                    self.add_error
                        .clone()
                        .map(|e| div().text_xs().text_color(theme::danger()).child(e)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::dim())
                        .child(if private { t("chats_new_private_hint") } else { t("chats_add_hint") }),
                )
        });
        let mut items = div().flex().flex_col().px(px(theme::S2)).pb(px(theme::S3));
        items = items.child(
            self.row_frame(
                "chats-mentions",
                self.shown == Some(Shown::Mentions),
                div()
                    .size(px(44.))
                    .flex_none()
                    .rounded_full()
                    .bg(theme::ink(0.06))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::icon("at-sign", 20.).text_color(theme::muted())),
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("chat_mentions")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .truncate()
                            .child(t("chats_mentions_hint")),
                    ),
                (mentions > 0).then(|| count_badge(mentions, true)),
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.show(Shown::Mentions, window, cx)
                }),
            ),
        );
        // Encrypted messages: requests, then the conversations (or the way to turn them on).
        let conversations = secure::conversations();
        let secure_rows = self.secure_rows(&conversations, cx);
        // Private (encrypted) and public (a channel's chat) apart, so nobody writes to one meaning the other.
        if !secure_rows.is_empty() {
            items = items.child(section_label(t("secure_title")));
        }
        for row in secure_rows {
            items = items.child(row);
        }
        if rooms.is_empty() && conversations.is_empty() {
            items = items.child(
                div()
                    .px(px(theme::S3))
                    .py(px(theme::S4))
                    .text_sm()
                    .text_color(theme::muted())
                    .child(t("chats_empty")),
            );
        }
        if !rooms.is_empty() {
            items = items.child(section_label(t("chats_section_channels")));
        }
        for room in &rooms {
            items = items.child(self.room_row(room, cx));
        }
        div()
            .flex()
            .flex_col()
            .w(px(LIST_W))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(theme::edge())
            .child(head)
            .children(add)
            .child(
                div()
                    .id("chats-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(items),
            )
    }

    fn row_frame(
        &self,
        id: impl Into<gpui::ElementId>,
        active: bool,
        lead: impl IntoElement,
        body: impl IntoElement,
        trail: Option<AnyElement>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .group("chat-row")
            .relative()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .px(px(theme::S2))
            .py(px(theme::S2))
            .rounded(px(theme::R_MD))
            .cursor_pointer()
            .when(active, |d| d.bg(theme::ink(0.07)))
            .when(!active, |d| d.hover(|d| d.bg(theme::ink(0.04))))
            .on_click(on_click)
            .child(lead)
            .child(div().flex_1().min_w_0().child(body))
            .children(trail)
    }

    fn room_row(&self, room: &Room, cx: &mut Context<Self>) -> AnyElement {
        let id = room.chatroom_id;
        let (last, unread, mentions) = chats::glance(id);
        let active = self.shown == Some(Shown::Room(id));
        let preview: AnyElement = match &last {
            Some(l) => {
                let who: SharedString = if l.mine {
                    tf("chats_you", &[&""]).trim_end().to_string().into()
                } else {
                    format!("{}:", l.name).into()
                };
                preview_line(who, &l.parts, cx)
            }
            None => t("chats_waiting").into_any_element(),
        };
        let top = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(kit::name_line(room.name.clone(), room.verified, 13., cx)),
            )
            .children(last.as_ref().map(|l| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(if unread > 0 {
                        theme::accent()
                    } else {
                        theme::dim()
                    })
                    .child(l.time.clone())
            }));
        let bottom = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(if unread > 0 {
                        theme::text()
                    } else {
                        theme::muted()
                    })
                    .child(preview),
            )
            .when(mentions > 0, |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(18.))
                        .rounded_full()
                        .bg(theme::accent())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ui::icon("at-sign", 11.).text_color(theme::on_accent())),
                )
            })
            .when(unread > 0, |d| d.child(count_badge(unread, false)));
        let remove = kit::icon_button(
            SharedString::from(format!("chats-remove-{id}")),
            "x",
            t("chats_remove"),
        )
        .size(px(24.))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.remove(id, window, cx)
        }));
        div()
            .relative()
            .child(self.row_frame(
                SharedString::from(format!("chats-room-{id}")),
                active,
                kit::avatar(&room.avatar, 44., false, cx),
                div().flex().flex_col().gap(px(3.)).child(top).child(bottom),
                None,
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.show(Shown::Room(id), window, cx)
                }),
            ))
            .child(
                div()
                    .absolute()
                    .top(px(4.))
                    .left(px(4.))
                    .invisible()
                    .group_hover("chat-row", |d| d.visible())
                    .child(remove),
            )
            .into_any_element()
    }

    fn conversation(&self, id: i64, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = chats::rooms().into_iter().find(|r| r.chatroom_id == id) else {
            return self.nothing().into_any_element();
        };
        let root = self.root.clone();
        let watch = Route::Watch {
            slug: room.slug.clone(),
        };
        let root2 = self.root.clone();
        let root3 = self.root.clone();
        let window_room = room.clone();
        let channel = Route::Channel {
            slug: room.slug.clone(),
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S3))
            .h(px(56.))
            .px(px(theme::S4))
            .border_b_1()
            .border_color(theme::edge())
            .child(kit::avatar(&room.avatar, 32., false, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .child(kit::name_line(room.name.clone(), room.verified, 14., cx)),
            )
            .child(
                widgets::button_icon("chats-watch", Some("tv"), t("chats_watch"))
                    .on_click(move |_, _, cx| go(&root, watch.clone(), cx)),
            )
            .child(
                kit::icon_button("chats-channel", "user", t("chats_channel"))
                    .on_click(move |_, _, cx| go(&root2, channel.clone(), cx)),
            )
            .child(
                kit::icon_button("chats-window", "picture-in-picture-2", t("chats_window"))
                    .on_click(move |_, _, cx| {
                        crate::chat::chats_window::open(window_room.clone(), root3.clone(), cx)
                    }),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .children(self.panel.as_ref().map(|(_, p)| p.clone())),
            )
            .into_any_element()
    }

    fn mentions(&self, cx: &mut Context<Self>) -> AnyElement {
        let rooms = chats::rooms();
        let mut all: Vec<(Room, crate::chat::chat_view::state::SavedMention)> = rooms
            .iter()
            .flat_map(|r| {
                crate::chat::chat_view::state::mentions(&r.slug)
                    .into_iter()
                    .map(move |m| (r.clone(), m))
            })
            .collect();
        all.sort_by(|a, b| b.1.ms.cmp(&a.1.ms));
        let now = kciktv_core::format::now_ms();
        let mut list = div().flex().flex_col().gap(px(theme::S2)).p(px(theme::S4));
        if all.is_empty() {
            list = list.child(widgets::state(
                "at-sign",
                theme::muted(),
                t("chats_no_mentions"),
                Some(t("chats_mentions_hint")),
                None,
            ));
        }
        for (i, (room, m)) in all.into_iter().take(200).enumerate() {
            let id = room.chatroom_id;
            list = list.child(
                div()
                    .id(("chats-mention", i))
                    .flex()
                    .gap(px(theme::S3))
                    .p(px(theme::S3))
                    .rounded(px(theme::R_MD))
                    .bg(theme::ink(0.03))
                    .border_1()
                    .border_color(theme::edge())
                    .cursor_pointer()
                    .hover(|d| d.bg(theme::ink(0.05)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.show(Shown::Room(id), window, cx)
                    }))
                    .child(kit::avatar(&room.avatar, 32., false, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(theme::S2))
                                    .text_xs()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme::text())
                                            .child(m.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme::dim())
                                            .child(format!("· {}", room.name)),
                                    )
                                    .child(div().flex_1())
                                    .child(div().text_color(theme::dim()).child(
                                        crate::ui::cards::ago_text(kciktv_core::format::relative_time(
                                            now, m.ms,
                                        )),
                                    )),
                            )
                            .child(div().text_sm().child(m.text.clone())),
                    ),
            );
        }
        div()
            .id("chats-mentions-view")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(56.))
                    .px(px(theme::S4))
                    .border_b_1()
                    .border_color(theme::edge())
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .child(t("chat_mentions")),
            )
            .child(list)
            .into_any_element()
    }

    fn nothing(&self) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                widgets::state(
                    "message-square",
                    theme::muted(),
                    t("chats_pick"),
                    Some(t("chats_intro")),
                    None,
                )
                .max_w(px(420.)),
            )
    }
}

/// An unread count pill (accent for mentions).
/// The channel in what was typed: a name, `@name` or a link to it.
fn typed_slug(typed: &str) -> String {
    typed
        .trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim_start_matches('@')
        .to_ascii_lowercase()
}

/// A group's name in the list (encrypted messages, channel chats).
fn section_label(text: SharedString) -> AnyElement {
    div()
        .px(px(theme::S2))
        .pt(px(theme::S3))
        .pb(px(theme::S1))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::dim())
        .child(text)
        .into_any_element()
}

fn count_badge(n: u32, accent: bool) -> AnyElement {
    let text = if n > 99 {
        "99+".to_string()
    } else {
        n.to_string()
    };
    div()
        .flex_none()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(5.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .when(accent, |d| {
            d.bg(theme::accent()).text_color(theme::on_accent())
        })
        .when(!accent, |d| {
            d.bg(theme::ink(0.14)).text_color(theme::text())
        })
        .child(text)
        .into_any_element()
}

impl Drop for ChatsPage {
    fn drop(&mut self) {
        chats::set_open(None);
        secure::set_open(None);
    }
}

impl Render for ChatsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wanted = WANT.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((goal, at)) = wanted {
            use crate::chat::chat_view::notify::Goal;
            let on = secure::phase() == Phase::On;
            // Started by the click: they open shortly, and that change redraws this.
            let opening = matches!(secure::phase(), Phase::Off | Phase::Locked | Phase::Checking);
            let wait = !on
                && opening
                && matches!(goal, Goal::Secure(_) | Goal::Requests)
                && at.elapsed() < WANT_WAIT;
            let shown = match goal {
                _ if wait => {
                    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = Some((goal, at));
                    None
                }
                Goal::Front => None,
                Goal::Mentions => Some(Shown::Mentions),
                Goal::Requests if on => Some(Shown::SecureRequests),
                // A conversation that's gone (deleted, blocked) falls back to the page.
                Goal::Secure(peer) if on && secure::contact(&peer).is_some() => Some(Shown::Secure(peer)),
                Goal::Requests | Goal::Secure(_) | Goal::SecureHome => Some(Shown::SecureHome),
            };
            if let Some(shown) = shown {
                self.show(shown, window, cx);
            }
        }
        let right = match self.shown.clone() {
            Some(Shown::Room(id)) => self.conversation(id, cx),
            Some(Shown::Mentions) => self.mentions(cx),
            Some(Shown::Secure(peer)) => self.secure_conversation(&peer, cx),
            Some(Shown::SecureHome) => self.secure_home(cx),
            Some(Shown::SecureRequests) => self.secure_requests(cx),
            // Nothing picked while encrypted messages are off: the way to turn them on.
            None if session::signed_in() && secure::phase() != Phase::On => self.secure_home(cx),
            None => self.nothing().into_any_element(),
        };
        let overlays = self.secure_overlays(window, cx);
        div()
            .flex()
            .size_full()
            .child(self.list(cx))
            .child(div().flex_1().min_w_0().h_full().child(right))
            .children(overlays)
    }
}

/// A chat's newest message on one line: "name:", words and small still emotes, clipped at the end.
fn preview_line(
    who: SharedString,
    parts: &[kciktv_core::chat::events::ContentPart],
    cx: &mut App,
) -> AnyElement {
    use kciktv_core::chat::events::ContentPart;
    const EMOTE: f32 = 16.;
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(3.))
        .overflow_hidden()
        .whitespace_nowrap()
        .child(div().flex_none().child(who));
    let mut text = String::new();
    for part in parts.iter().take(40) {
        match part {
            ContentPart::Text(t) => text.push_str(t),
            ContentPart::Emote { name, url, .. } => {
                if !text.trim().is_empty() {
                    row = row.child(div().flex_none().child(text.trim().to_string()));
                }
                text.clear();
                row = row.child(match crate::ui::images::still(url, EMOTE, cx) {
                    Some(image) => gpui::img(image)
                        .flex_none()
                        .h(px(EMOTE))
                        .max_w(px(EMOTE * 3.))
                        .object_fit(gpui::ObjectFit::Contain)
                        .into_any_element(),
                    // The emote name only when the picture failed; else a placeholder until it loads.
                    None if crate::ui::images::failed(url) => {
                        div().flex_none().child(name.clone()).into_any_element()
                    }
                    None => div()
                        .flex_none()
                        .size(px(EMOTE))
                        .rounded(px(3.))
                        .bg(theme::ink(0.08))
                        .into_any_element(),
                });
            }
        }
    }
    if !text.trim().is_empty() {
        row = row.child(div().min_w_0().truncate().child(text.trim().to_string()));
    }
    row.into_any_element()
}
