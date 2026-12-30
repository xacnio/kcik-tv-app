//! The channel's unban requests in a window over the app, as Kick's dashboard shows them: pending appeals on
//! the left (searchable, paged), the picked one on the right, to unban or reject. Drawn by the root
//! ([`dialog`]); its state is the chat panel's.

use super::sheets::{empty_state, failed, input_icon, loading_rows};
use super::{ChatLine, ChatPanel, Load, line};
use crate::{system::rt, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement,
    Render, ScrollHandle, SharedString, Styled, Subscription, Task, Window, div, prelude::*, px,
};
use kciktv_core::unban::{UnbanPage, UnbanRequest};
use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

thread_local! {
    static OPEN: RefCell<Option<Entity<UnbanDialog>>> = const { RefCell::new(None) };
}

/// The appeals as the window shows them (the chat panel's).
#[derive(Default)]
pub(super) struct Unban {
    list: Vec<UnbanRequest>,
    next: Option<String>,
    /// How many wait in all (Kick's count, also beside the menu entry).
    pub(super) total: Option<i64>,
    loading: bool,
    more_loading: bool,
    error: Option<String>,
    selected: Option<String>,
    /// The picked one's messages in the channel.
    logs: Load<Vec<Arc<ChatLine>>>,
    logs_for: String,
    logs_closed: bool,
    /// Being approved or rejected (its id).
    resolving: Option<String>,
    /// The search the list is for.
    query: String,
    epoch: u64,
    scroll: ScrollHandle,
    /// The appeal to pick once the list is in (opened from the mod log).
    want: Option<String>,
    /// The search to put in the field when the window draws next (it needs the window).
    search_set: Option<String>,
    searching: Option<Task<()>>,
}

pub struct UnbanDialog {
    panel: Entity<ChatPanel>,
    _follow: Subscription,
}

/// Opens the window on `panel`'s channel (from the panel's own handlers).
fn open(panel: Entity<ChatPanel>, cx: &mut App) {
    let dialog = cx.new(|cx: &mut Context<UnbanDialog>| UnbanDialog {
        _follow: cx.observe(&panel, |_, _, cx| cx.notify()),
        panel,
    });
    OPEN.with(|o| *o.borrow_mut() = Some(dialog));
    cx.refresh_windows();
}

pub fn close(cx: &mut App) {
    OPEN.with(|o| o.borrow_mut().take());
    cx.refresh_windows();
}

/// The window, for the root (None when closed).
pub fn dialog() -> Option<AnyView> {
    OPEN.with(|o| o.borrow().clone().map(AnyView::from))
}

impl Render for UnbanDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = self.panel.update(cx, |panel, cx| panel.unban_card(window, cx));
        div()
            .id("unban-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme::S6))
            .occlude()
            // A click outside closes it.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| close(cx))
            .child(theme::veil())
            .child(widgets::pop_in(
                "unban-pop",
                theme::float_pane_r(theme::R_PANEL + 2.)
                    .w(px(900.))
                    .h(px(680.))
                    .max_w_full()
                    .max_h_full()
                    .p(px(theme::S6))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(card),
            ))
    }
}

/// The list's column.
const LEFT_W: f32 = 300.;

impl ChatPanel {
    /// Opens the window (and loads the list).
    pub(super) fn open_unban_requests(&mut self, cx: &mut Context<Self>) {
        self.load_unban(cx);
        open(cx.entity(), cx);
    }

    /// Opens the window on one appeal (a mod log row): the list searched for its user, that one picked.
    pub(super) fn open_unban_request(&mut self, request_id: &str, username: &str, cx: &mut Context<Self>) {
        self.unban.selected = Some(request_id.to_string()).filter(|r| !r.is_empty());
        self.unban.want = self.unban.selected.clone();
        self.unban.search_set = Some(username.to_string());
        self.load_unban(cx);
        open(cx.entity(), cx);
    }

    /// How many appeals wait (for the menu entry), without opening anything.
    pub(super) fn load_unban_count(&mut self, cx: &mut Context<Self>) {
        let Some(channel_id) = self.channel_id else { return };
        self.act(
            async move { rt::api().unban_requests(channel_id, None, None).await },
            |panel, result, cx| {
                if let Ok(page) = result {
                    panel.unban.total = Some(page.total_open);
                    cx.notify();
                }
            },
            cx,
        );
    }

    /// The first page again (for the search typed).
    fn load_unban(&mut self, cx: &mut Context<Self>) {
        let Some(channel_id) = self.channel_id else { return };
        let u = &mut self.unban;
        u.epoch += 1;
        u.loading = true;
        u.more_loading = false;
        u.error = None;
        u.query = match &u.search_set {
            Some(user) => user.trim().to_string(),
            None => self.forms.unban_search.read(cx).value().trim().to_string(),
        };
        let (epoch, query) = (u.epoch, u.query.clone());
        self.act(
            async move {
                rt::api()
                    .unban_requests(channel_id, None, Some(&query).filter(|q| !q.is_empty()).map(|q| q.as_str()))
                    .await
            },
            move |panel, result, cx| {
                let u = &mut panel.unban;
                if u.epoch != epoch {
                    return;
                }
                u.loading = false;
                match result {
                    Ok(page) => {
                        if u.query.is_empty() {
                            u.total = Some(page.total_open);
                        }
                        u.next = page.next;
                        u.list = page.requests;
                        u.scroll.set_offset(gpui::point(px(0.), px(0.)));
                        // The one asked for, or the one picked while it is still there; else the first.
                        if let Some(want) = u.want.take() {
                            if u.list.iter().any(|r| r.id == want) {
                                u.selected = Some(want);
                            }
                        }
                        let keep = u
                            .selected
                            .as_ref()
                            .is_some_and(|id| u.list.iter().any(|r| &r.id == id));
                        if keep {
                            let id = u.selected.clone();
                            panel.unban.logs = Load::Idle;
                            panel.unban_select(id, cx);
                        } else {
                            let first = u.list.first().map(|r| r.id.clone());
                            panel.unban_select(first, cx);
                        }
                    }
                    Err(e) => u.error = Some(e),
                }
                cx.notify();
            },
            cx,
        );
    }

    /// The next page, near the list's end.
    fn unban_more(&mut self, cx: &mut Context<Self>) {
        let Some(channel_id) = self.channel_id else { return };
        let u = &mut self.unban;
        let Some(cursor) = u.next.clone().filter(|_| !u.loading && !u.more_loading) else {
            return;
        };
        u.more_loading = true;
        let (epoch, query) = (u.epoch, u.query.clone());
        self.act(
            async move {
                rt::api()
                    .unban_requests(
                        channel_id,
                        Some(&cursor),
                        Some(&query).filter(|q| !q.is_empty()).map(|q| q.as_str()),
                    )
                    .await
            },
            move |panel, result: Result<UnbanPage, String>, cx| {
                let u = &mut panel.unban;
                if u.epoch != epoch {
                    return;
                }
                u.more_loading = false;
                if let Ok(page) = result {
                    u.next = page.next;
                    for r in page.requests {
                        if !u.list.iter().any(|x| x.id == r.id) {
                            u.list.push(r);
                        }
                    }
                }
                cx.notify();
            },
            cx,
        );
    }

    /// Searching: the list again once typing pauses.
    pub(super) fn unban_search_changed(&mut self, cx: &mut Context<Self>) {
        // Put there for an appeal opened from the mod log: already searched.
        if self.forms.unban_search.read(cx).value().trim() == self.unban.query {
            self.unban.searching = None;
            return;
        }
        self.unban.searching = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(350)).await;
            let _ = this.update(cx, |panel, cx| panel.load_unban(cx));
        }));
    }

    /// Picks an appeal: its messages in the channel come.
    fn unban_select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.unban.selected = id.clone();
        let Some(request) = id.and_then(|id| self.unban.list.iter().find(|r| r.id == id).cloned()) else {
            self.unban.logs = Load::Idle;
            return;
        };
        if self.unban.logs_for == request.id && !matches!(self.unban.logs, Load::Idle | Load::Failed(_)) {
            return;
        }
        let (Some(channel_id), Some(slug)) = (self.channel_id, self.slug()) else { return };
        self.unban.logs_for = request.id.clone();
        self.unban.logs = Load::Loading;
        let (for_id, user_id) = (request.id.clone(), request.user_id);
        self.act(
            async move { rt::api().user_messages_page(channel_id, user_id, &slug, None).await },
            move |panel, result, cx| {
                if panel.unban.logs_for != for_id {
                    return;
                }
                panel.unban.logs = match result {
                    Ok(page) => Load::Ready(
                        page.messages()
                            .iter()
                            .enumerate()
                            .map(|(i, m)| {
                                let mut l = ChatLine::from_message(m);
                                l.seq = 3_000_000 + i as u64;
                                Arc::new(l)
                            })
                            .collect(),
                    ),
                    Err(e) => Load::Failed(e),
                };
                cx.notify();
            },
            cx,
        );
    }

    /// Unbans the picked user (`approve`) or rejects the appeal; it leaves the list, the next one is picked.
    fn unban_resolve(&mut self, approve: bool, cx: &mut Context<Self>) {
        let Some(channel_id) = self.channel_id else { return };
        let Some(request) = self
            .unban
            .selected
            .as_ref()
            .and_then(|id| self.unban.list.iter().find(|r| &r.id == id))
            .cloned()
        else {
            return;
        };
        if self.unban.resolving.is_some() {
            return;
        }
        self.unban.resolving = Some(request.id.clone());
        cx.notify();
        let id = request.id.clone();
        self.act(
            async move { rt::api().resolve_unban_request(channel_id, &id, approve).await },
            move |panel, result, cx| {
                panel.unban.resolving = None;
                match result {
                    Ok(()) => {
                        let u = &mut panel.unban;
                        let at = u.list.iter().position(|r| r.id == request.id);
                        u.list.retain(|r| r.id != request.id);
                        u.total = u.total.map(|t| (t - 1).max(0));
                        let next = at
                            .and_then(|i| u.list.get(i).or_else(|| u.list.last()))
                            .map(|r| r.id.clone());
                        panel.unban_select(next, cx);
                        let name = request.username.clone();
                        panel.flash(
                            if approve {
                                txf!("unban_approved", "%s was unbanned.", name)
                            } else {
                                txf!("unban_rejected", "%s's appeal was rejected.", name)
                            },
                            false,
                        );
                        // The ban list no longer has them.
                        if approve && matches!(panel.bans, Load::Ready(_)) {
                            panel.load_bans(cx);
                        }
                    }
                    Err(e) => panel.flash(e, true),
                }
                cx.notify();
            },
            cx,
        );
    }

    /// The window's content.
    fn unban_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // Opened on one user: their name in the search (its change searches again: the same, so it is left be).
        if let Some(user) = self.unban.search_set.take() {
            self.forms.unban_search.update(cx, |i, cx| i.set_value(user, window, cx));
            self.unban.searching = None;
        }
        let title = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(tx!("unban_requests", "Unban requests")),
            )
            .child(
                super::glass_button("unban-close", "x", tx!("chat_close", "Close"), false)
                    .on_click(|_, _, cx| close(cx)),
            );
        let search = input_icon(&self.forms.unban_search, "search", 40.);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(theme::edge())
            .child(self.unban_list(cx))
            .child(div().w(px(1.)).h_full().bg(theme::edge()))
            .child(self.unban_detail(cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(theme::S4))
            .child(title)
            .child(search)
            .child(body)
            .into_any_element()
    }

    fn unban_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let u = &self.unban;
        let count = u.total.filter(|_| u.query.is_empty()).unwrap_or(u.list.len() as i64);
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(theme::S2))
            .py(px(theme::S3))
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .child(txf!("unban_count", "%d requests", count))
            .when(u.loading, |d| d.child(ui::spinner("unban-loading", 13.)));
        let rows: AnyElement = if let Some(e) = &u.error {
            failed(e.clone())
        } else if u.loading && u.list.is_empty() {
            loading_rows("unban-rows", 8)
        } else if u.list.is_empty() {
            empty_state("user-check", tx!("unban_none", "No pending requests."))
        } else {
            let mut col = div().flex().flex_col();
            for (i, r) in u.list.iter().enumerate() {
                let selected = u.selected.as_deref() == Some(r.id.as_str());
                let id = r.id.clone();
                col = col.child(
                    div()
                        .id(("unban-row", i))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(56.))
                        .px(px(theme::S2))
                        .border_b_1()
                        .border_color(theme::edge())
                        .cursor_pointer()
                        .when(selected, |d| d.bg(theme::hover()))
                        .when(!selected, |d| d.hover(|s| s.bg(theme::hover())))
                        .child(widgets::avatar(&r.avatar, 34., cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(r.username.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(theme::muted())
                                .child(crate::ui::cards::ago(&r.created_at)),
                        )
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            panel.unban_select(Some(id.clone()), cx);
                            cx.notify();
                        })),
                );
            }
            if u.more_loading {
                col = col.child(div().flex().justify_center().py(px(theme::S3)).child(ui::spinner("unban-more", 14.)));
            }
            col.into_any_element()
        };
        let scroll = u.scroll.clone();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(LEFT_W))
            .min_h_0()
            .child(head)
            .child(
                div()
                    .id("unban-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.unban.scroll)
                    .on_scroll_wheel(cx.listener(move |panel, _, _, cx| {
                        let left = f32::from(scroll.max_offset().height) + f32::from(scroll.offset().y);
                        if left < 300. {
                            panel.unban_more(cx);
                        }
                    }))
                    .child(rows),
            )
            .into_any_element()
    }

    fn unban_detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let request = self
            .unban
            .selected
            .as_ref()
            .and_then(|id| self.unban.list.iter().find(|r| &r.id == id))
            .cloned();
        let Some(r) = request else {
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::muted())
                .child(tx!("unban_select", "Select a request"))
                .into_any_element();
        };
        let banned_ms = kciktv_core::format::parse_iso_millis(&r.banned_at);
        let field = |label: SharedString, value: SharedString| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(div().text_sm().text_color(theme::muted()).child(label))
                .child(div().text_sm().font_weight(FontWeight::BOLD).truncate().child(value))
        };
        let when: SharedString = banned_ms
            .map(|t| format!("{} {}", line::local_date(t), line::local_time(t, false)))
            .unwrap_or_else(|| "–".into())
            .into();
        let length: SharedString = if r.permanent {
            tx!("chat_permanent", "Permanent")
        } else {
            tx!("chat_timeout", "Timeout")
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(crate::ui::kit::avatar(&r.avatar, 44., true, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .child(r.username.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .text_color(theme::muted())
                    .child(crate::ui::cards::ago(&r.created_at)),
            );
        let facts = div()
            .flex()
            .gap(px(theme::S4))
            .child(field(tx!("unban_banned_by", "Banned by"), r.banned_by.clone().into()))
            .child(field(tx!("unban_banned_at", "Ban date"), when))
            .child(field(tx!("unban_length", "Length"), length));
        let boxed = |label: SharedString, text: String| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(theme::S3))
                .rounded(px(theme::R_MD))
                .bg(theme::ink(0.05))
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(label))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::muted())
                        .whitespace_normal()
                        .child(if text.trim().is_empty() { "–".to_string() } else { text }),
                )
        };
        let mut info = div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(header)
            .child(facts)
            .child(boxed(tx!("unban_reason", "Appeal reason"), r.reason.clone()));
        if !r.ban_reason.trim().is_empty() {
            info = info.child(boxed(tx!("unban_ban_reason", "Ban reason"), r.ban_reason.clone()));
        }
        info = info.child(self.unban_logs(&r, banned_ms, cx));
        let busy = self.unban.resolving.as_deref() == Some(r.id.as_str());
        let actions = div()
            .flex()
            .justify_end()
            .gap(px(theme::S2))
            .pt(px(theme::S3))
            .child(
                widgets::button("unban-reject", tx!("unban_reject", "Reject appeal"))
                    .when(busy, |d| d.opacity(0.5))
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.unban_resolve(false, cx))),
            )
            .child(
                widgets::primary_button("unban-approve", tx!("unban_approve", "Unban"))
                    .when(busy, |d| d.opacity(0.5))
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.unban_resolve(true, cx))),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .pl(px(theme::S4))
            .pt(px(theme::S3))
            .child(
                div()
                    .id(SharedString::from(format!("unban-detail-{}", r.id)))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pr(px(theme::S2))
                    .child(info),
            )
            .child(actions)
            .into_any_element()
    }

    /// The user's messages in the channel, with the ban among them (where it falls in time).
    fn unban_logs(&mut self, r: &UnbanRequest, banned_ms: Option<i64>, cx: &mut Context<Self>) -> AnyElement {
        let lines = match &self.unban.logs {
            Load::Ready(lines) => Some(lines.clone()),
            _ => None,
        };
        let open = !self.unban.logs_closed;
        let count = lines.as_ref().map_or(0, |l| l.len());
        let head = div()
            .id("unban-logs-head")
            .flex()
            .items_center()
            .justify_between()
            .py(px(4.))
            .cursor_pointer()
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                panel.unban.logs_closed = !panel.unban.logs_closed;
                cx.notify();
            }))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child(txf!("unban_logs", "Chat logs (%d)", count)),
            )
            .child(ui::icon(if open { "chevron-up" } else { "chevron-down" }, 16.).text_color(theme::muted()));
        let mut col = div().flex().flex_col().gap(px(theme::S2)).child(head);
        if !open {
            return col.into_any_element();
        }
        let row = || {
            div()
                .px(px(theme::S3))
                .py(px(6.))
                .rounded(px(theme::R_SM))
                .bg(theme::ink(0.05))
        };
        let ban_line = banned_ms.map(|t| {
            row()
                .text_sm()
                .flex()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .text_color(theme::muted())
                        .child(line::local_time(t, false)),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::danger())
                        .child(txf!("unban_banned_line", "%1$s banned %2$s", r.banned_by, r.username)),
                )
        });
        match (&self.unban.logs, lines) {
            (Load::Failed(e), _) => col = col.child(failed(e.clone())),
            (_, Some(lines)) => {
                let mut ban_line = ban_line;
                if lines.is_empty() {
                    col = col.children(ban_line.take()).child(
                        div()
                            .text_sm()
                            .text_color(theme::muted())
                            .child(tx!("unban_logs_empty", "No messages in this channel.")),
                    );
                }
                for l in &lines {
                    if let (Some(t), true) = (banned_ms, ban_line.is_some()) {
                        if l.ms > t {
                            col = col.children(ban_line.take());
                        }
                    }
                    col = col.child(row().child(self.line_body(l, cx)));
                }
                col = col.children(ban_line);
            }
            _ => col = col.child(loading_rows("unban-logs", 3)),
        }
        col.into_any_element()
    }
}
