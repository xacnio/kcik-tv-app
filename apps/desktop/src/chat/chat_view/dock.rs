//! The chat's sheets drawn outside the panel: in a column beside the chat on the watch page (the video narrows),
//! or under the player when the window is too narrow, so the whole chat stays in sight. The mod view's widgets
//! ([`PaneView`]) are drawn the same way.

use super::{ChatPanel, ModPane};
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Task, WeakEntity,
    Window, div, prelude::*, px,
};
use std::time::{Duration, Instant};

/// How often a view drawn from the chat follows its real changes (not emote frames, see `ChatPanel::anim_only`).
const FOLLOW_EVERY: Duration = Duration::from_millis(150);
/// New chat lines alone, for a widget that shows something drawn from them (the chatters' list and count).
const FOLLOW_LINES: Duration = Duration::from_millis(1000);

/// How often a mod view widget follows the chat's last change (None: it doesn't: that change isn't its).
fn pane_follows(chat: &ChatPanel, pane: ModPane) -> Option<Duration> {
    if chat.anim_only() {
        None
    } else if chat.msg_only() {
        matches!(pane, ModPane::Chatters).then_some(FOLLOW_LINES)
    } else {
        Some(FOLLOW_EVERY)
    }
}

/// Redraws a view drawn from the chat when it changes, at most every [`FOLLOW_EVERY`] (the last change is never lost).
#[derive(Default)]
struct Follow {
    last: Option<Instant>,
    waiting: Option<Task<()>>,
}

impl Follow {
    fn poke<V: 'static>(
        this: &mut V,
        follow: impl Fn(&mut V) -> &mut Follow + 'static,
        cx: &mut Context<V>,
    ) {
        Self::poke_every(this, follow, FOLLOW_EVERY, cx)
    }

    fn poke_every<V: 'static>(
        this: &mut V,
        follow: impl Fn(&mut V) -> &mut Follow + 'static,
        every: Duration,
        cx: &mut Context<V>,
    ) {
        let f = follow(this);
        if f.waiting.is_some() {
            return;
        }
        let since = f.last.map_or(every, |at| at.elapsed());
        if since >= every {
            f.last = Some(Instant::now());
            cx.notify();
            return;
        }
        f.waiting = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(every - since).await;
            let _ = view.update(cx, |view, cx| {
                let f = follow(view);
                f.waiting = None;
                f.last = Some(Instant::now());
                cx.notify();
            });
        }));
    }
}

pub struct SheetDock {
    chat: WeakEntity<ChatPanel>,
    follow: Follow,
    _chat_changed: Subscription,
}

impl SheetDock {
    pub fn new(chat: &Entity<ChatPanel>, cx: &mut Context<Self>) -> Self {
        // The sheet is the chat's: drawn again when the chat changes.
        let changed = cx.observe(chat, |this, chat, cx| {
            if !chat.read(cx).anim_only() {
                Follow::poke(this, |d: &mut SheetDock| &mut d.follow, cx)
            }
        });
        Self {
            chat: chat.downgrade(),
            follow: Follow::default(),
            _chat_changed: changed,
        }
    }
}

impl Render for SheetDock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _p = crate::system::profile::span("dock");
        let sheet = self
            .chat
            .upgrade()
            .and_then(|chat| chat.update(cx, |chat, cx| chat.docked_sheet(window, cx)));
        div().size_full().children(sheet)
    }
}

/// What a mod view widget's title bar shows from the chat (a count, a filter): follows the chat like the body.
pub struct PaneHead {
    chat: WeakEntity<ChatPanel>,
    pane: ModPane,
    follow: Follow,
    _chat_changed: Subscription,
}

impl PaneHead {
    pub fn new(chat: &Entity<ChatPanel>, pane: ModPane, cx: &mut Context<Self>) -> Self {
        let changed = cx.observe(chat, |this, chat, cx| {
            if let Some(every) = pane_follows(chat.read(cx), this.pane) {
                Follow::poke_every(this, |p: &mut PaneHead| &mut p.follow, every, cx)
            }
        });
        Self {
            chat: chat.downgrade(),
            pane,
            follow: Follow::default(),
            _chat_changed: changed,
        }
    }
}

impl Render for PaneHead {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _p = crate::system::profile::span("pane_head");
        let pane = self.pane;
        let extra = self
            .chat
            .upgrade()
            .and_then(|chat| chat.update(cx, |chat, cx| chat.mod_pane_head(pane, cx)));
        div().flex().flex_none().items_center().children(extra)
    }
}

/// One of the mod view's widgets' content (its frame is the mod view's): scrolls on its own.
pub struct PaneView {
    chat: WeakEntity<ChatPanel>,
    pane: ModPane,
    loaded: bool,
    follow: Follow,
    scroll: gpui::ScrollHandle,
    _chat_changed: Subscription,
}

impl PaneView {
    pub fn new(chat: &Entity<ChatPanel>, pane: ModPane, cx: &mut Context<Self>) -> Self {
        let changed = cx.observe(chat, |this, chat, cx| {
            if let Some(every) = pane_follows(chat.read(cx), this.pane) {
                Follow::poke_every(this, |p: &mut PaneView| &mut p.follow, every, cx)
            }
        });
        Self {
            chat: chat.downgrade(),
            pane,
            loaded: false,
            follow: Follow::default(),
            scroll: gpui::ScrollHandle::new(),
            _chat_changed: changed,
        }
    }
}

impl Render for PaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _p = crate::system::profile::span("pane");
        let pane = self.pane;
        let loaded = &mut self.loaded;
        let body = self.chat.upgrade().map(|chat| {
            chat.update(cx, |chat, cx| {
                // Once the chat knows its channel (a page opened straight in the mod view draws these first).
                if !*loaded && chat.has_channel() {
                    *loaded = true;
                    chat.mod_pane_load(pane, cx);
                }
                chat.mod_pane_body(pane, window, cx)
            })
        });
        let chat = self.chat.clone();
        let scroll = self.scroll.clone();
        div()
            .id(("mod-pane", pane as usize))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            // Near its end, more of a long list (only part of it is drawn).
            .on_scroll_wheel(move |_, _, cx| {
                let left = f32::from(scroll.max_offset().height) + f32::from(scroll.offset().y);
                if left < 400. {
                    if let Some(chat) = chat.upgrade() {
                        chat.update(cx, |chat, cx| chat.mod_pane_more(pane, cx));
                    }
                }
            })
            .p(px(crate::ui::theme::S3))
            .child(div().flex().flex_col().w_full().children(body))
    }
}
