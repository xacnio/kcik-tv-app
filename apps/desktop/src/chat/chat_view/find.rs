//! Ctrl+F in the chat: the lines whose sender or text has the query, in their own list (drawn only where it
//! shows). A click on one closes the search and goes to that line in the chat, lit for a moment.

use super::sheets::{empty_state, input_icon};
use super::{ChatLine, ChatPanel};
use crate::ui::theme;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement,
    ListAlignment, ListState, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, list, px,
};
use gpui_component::input::InputState;
use std::sync::Arc;
use std::time::Instant;

pub(super) struct Find {
    pub(super) open: bool,
    pub(super) input: Entity<InputState>,
    /// What is searched, lower-cased (empty: the chat shows as usual).
    query: String,
    hits: Vec<Arc<ChatLine>>,
    list: ListState,
    /// The line gone to from the results, lit for a moment.
    pub(super) found: Option<(u64, Instant)>,
}

impl Find {
    pub(super) fn new(window: &mut Window, cx: &mut Context<ChatPanel>) -> Self {
        Find {
            open: false,
            input: cx.new(|cx| InputState::new(window, cx)),
            query: String::new(),
            hits: Vec::new(),
            list: ListState::new(0, ListAlignment::Bottom, px(300.)),
            found: None,
        }
    }

    /// The search shows its results instead of the chat.
    pub(super) fn showing(&self) -> bool {
        self.open && !self.query.is_empty()
    }
}

/// A line the search finds: a message whose sender or text has `q` (lower-cased).
fn matches(line: &ChatLine, q: &str) -> bool {
    if line.notice || line.loader || line.name.is_empty() {
        return false;
    }
    line.name.to_lowercase().contains(q)
        || line.slug.contains(q)
        || line.plain.to_lowercase().contains(q)
}

impl ChatPanel {
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = true;
        self.find.input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.query.clear();
        self.find.hits.clear();
        self.find.list.reset(0);
        self.find
            .input
            .update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    /// The query was typed: the results again, from the newest.
    pub(super) fn find_changed(&mut self, cx: &mut Context<Self>) {
        let q = self.find.input.read(cx).value().trim().to_lowercase();
        if q != self.find.query {
            self.find.query = q;
            self.find.hits = self.find_hits();
            self.find.list.reset(self.find.hits.len());
            cx.notify();
        }
    }

    fn find_hits(&self) -> Vec<Arc<ChatLine>> {
        let q = &self.find.query;
        if q.is_empty() {
            return Vec::new();
        }
        self.lines
            .iter()
            .filter(|l| matches(l, q))
            .cloned()
            .collect()
    }

    /// Lines came and went (`sync_list`): the results follow, the view staying where it is.
    pub(super) fn refresh_find(&mut self) {
        if !self.find.showing() {
            return;
        }
        let new = self.find_hits();
        let old = &self.find.hits;
        if new.len() == old.len() && new.iter().zip(old).all(|(a, b)| a.seq == b.seq) {
            // The same lines (one may have been edited or deleted): redrawn as they are now.
            self.find.hits = new;
            return;
        }
        // The oldest results dropped with the chat's oldest lines, new ones after the rest.
        let first = new.first().map(|l| l.seq);
        let dropped = old
            .iter()
            .position(|l| Some(l.seq) == first)
            .unwrap_or(old.len());
        let kept = old.len() - dropped;
        let same =
            kept <= new.len() && old[dropped..].iter().zip(&new).all(|(a, b)| a.seq == b.seq);
        if same {
            if dropped > 0 {
                self.find.list.splice(0..dropped, 0);
            }
            if new.len() > kept {
                self.find.list.splice(kept..kept, new.len() - kept);
            }
        } else {
            self.find.list.reset(new.len());
        }
        self.find.hits = new;
    }

    /// The search field, under the header.
    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count: Option<SharedString> = (!self.find.query.is_empty())
            .then(|| txf!("chat_find_count", "%d messages", self.find.hits.len()));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .pt(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(input_icon(&self.find.input, "search", 32.)),
            )
            .children(count.map(|c| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(theme::dim())
                    .child(c)
            }))
            .child(
                super::glass_button("chat-find-close", "x", tx!("chat_close", "Close"), false)
                    .on_click(cx.listener(|panel, _: &ClickEvent, window, cx| {
                        panel.close_find(window, cx)
                    })),
            )
    }

    /// The results in place of the chat: the newest at the bottom, as in the chat.
    pub(super) fn find_results(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.find.hits.is_empty() {
            return div()
                .size_full()
                .child(empty_state(
                    "search-x",
                    tx!("chat_find_none", "No messages match"),
                ))
                .into_any_element();
        }
        div()
            .relative()
            .size_full()
            .child(
                list(
                    self.find.list.clone(),
                    cx.processor(|panel, ix: usize, _, cx| panel.render_find_line(ix, cx)),
                )
                .size_full()
                .pb(px(8.)),
            )
            .child(
                div().absolute().inset_0().child(
                    gpui_component::scroll::Scrollbar::vertical(&self.find.list)
                        .id("chat-find-scrollbar")
                        .scrollbar_show(gpui_component::scroll::ScrollbarShow::Scrolling),
                ),
            )
            .into_any_element()
    }

    fn render_find_line(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.find.hits.get(ix).cloned() else {
            return div().into_any_element();
        };
        let seq = line.seq;
        div()
            .w_full()
            .px(px(6.))
            .pb(px(2.))
            .child(
                div()
                    .id(("chat-find-hit", seq as usize))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .child(self.line_body(&line, cx))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                        panel.go_to_line(seq, window, cx)
                    })),
            )
            .into_any_element()
    }

    /// Closes the search and shows the line in the chat (if it is still there), lit for a moment.
    fn go_to_line(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(window, cx);
        if let Some(ix) = self.lines.iter().position(|l| l.seq == seq) {
            self.list.scroll_to_reveal_item(ix);
            // Held where it is: new lines don't pull it back down (the "new messages" button does).
            self.paused = true;
            self.find.found = Some((seq, Instant::now()));
        }
        cx.notify();
    }

    /// The line gone to from the search: a soft light over it, fading (paint only, its height stays).
    pub(super) fn with_found(&self, item: AnyElement, line: &ChatLine) -> AnyElement {
        use gpui::{Animation, AnimationExt as _};
        let Some((seq, at)) = self.find.found else {
            return item;
        };
        if seq != line.seq || at.elapsed().as_millis() > 2400 {
            return item;
        }
        div()
            .relative()
            .w_full()
            .child(item)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(6.))
                    .bg(theme::alpha(theme::accent_hex(), 0.22))
                    .with_animation(
                        ("chat-found", seq as usize),
                        Animation::new(std::time::Duration::from_millis(2200)),
                        |el, t| el.opacity(1. - t),
                    ),
            )
            .into_any_element()
    }
}
