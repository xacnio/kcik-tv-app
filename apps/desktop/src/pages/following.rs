//! Followed channels: the page (categories, continue watching, live then offline, unfollow from cards)
//! and the sidebar's live list, refreshed every minute while signed in.

use crate::ui::cards::Category;
use crate::system::i18n::{t, tf};
use crate::root::{Root, Route, go};
use crate::{ui::kit, system::rt, account::session, ui::theme, ui};
use gpui::{
    AnyElement, App, ClickEvent, Context, IntoElement, ParentElement, Render, SharedString, Styled,
    WeakEntity, Window, div, prelude::*, px,
};
use kciktv_core::models::ChannelItem;
use kciktv_core::sidebar::SideChannel;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

const SIDEBAR_REFRESH: Duration = Duration::from_secs(60);

pub struct FollowingPage {
    root: WeakEntity<Root>,
    channels: Vec<ChannelItem>,
    after: Option<String>,
    loading: bool,
    error: Option<String>,
    epoch: u64,
    scroll: gpui::ScrollHandle,
    categories: Option<Vec<Category>>,
    /// Every followed category shown, not one row.
    categories_expanded: bool,
    /// Channel and category slugs with an unfollow in flight.
    unfollowing: std::collections::HashSet<String>,
    unfollow_error: Option<String>,
    /// A quiet refresh is running: the list stays until its first page replaces it.
    refreshing: bool,
}

impl FollowingPage {
    pub fn new(root: WeakEntity<Root>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = FollowingPage {
            root,
            channels: Vec::new(),
            after: None,
            loading: false,
            error: None,
            epoch: session::epoch(),
            scroll: gpui::ScrollHandle::new(),
            categories: None,
            categories_expanded: false,
            unfollowing: Default::default(),
            unfollow_error: None,
            refreshing: false,
        };
        page.load_more(cx);
        page.load_categories(cx);
        page
    }

    fn load_categories(&mut self, cx: &mut Context<Self>) {
        if !session::signed_in() {
            return;
        }
        let epoch = self.epoch;
        let fetch = rt::spawn(async move { rt::api().followed_categories().await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                if page.epoch != epoch {
                    return;
                }
                match result {
                    Some(Ok(list)) => {
                        page.categories = Some(list.iter().map(Category::from_top).collect())
                    }
                    Some(Err(e)) => {
                        log::warn!("followed categories: {e}");
                        page.categories = Some(Vec::new());
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Unfollows a channel; it leaves the list once Kick confirms.
    fn unfollow_channel(&mut self, slug: String, cx: &mut Context<Self>) {
        if !self.unfollowing.insert(slug.clone()) {
            return;
        }
        self.unfollow_error = None;
        let fetch = rt::spawn({
            let slug = slug.clone();
            async move { rt::api().unfollow_channel(&slug).await }
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.unfollowing.remove(&slug);
                match result {
                    Some(Ok(())) => {
                        page.channels.retain(|c| c.slug != slug);
                        // The sidebar catches up on its next poll, within a couple of seconds.
                        SIDEBAR.write().unwrap().fetched_at = None;
                    }
                    Some(Err(e)) => {
                        page.unfollow_error = Some(crate::ui::cards::failed(
                            &t("follow_change_failed"),
                            &e.to_string(),
                        ))
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Kick's category follow is a toggle: it leaves the list only when the reply says unfollowed.
    fn unfollow_category(&mut self, slug: String, cx: &mut Context<Self>) {
        let key = format!("category:{slug}");
        if !self.unfollowing.insert(key.clone()) {
            return;
        }
        self.unfollow_error = None;
        let fetch = rt::spawn({
            let slug = slug.clone();
            async move { rt::api().toggle_category_follow(&slug).await }
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.unfollowing.remove(&key);
                match result {
                    Some(Ok(false)) => {
                        if let Some(list) = page.categories.as_mut() {
                            list.retain(|c| c.slug != slug);
                        }
                    }
                    // Followed again (it had been unfollowed elsewhere): refetch the list.
                    Some(Ok(true)) => page.load_categories(cx),
                    Some(Err(e)) => {
                        page.unfollow_error = Some(crate::ui::cards::failed(
                            &t("follow_change_failed"),
                            &e.to_string(),
                        ))
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The followed categories in one row ("See all" for all), each with an unfollow button on hover.
    fn categories_section(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let columns = crate::ui::cards::columns(window, 150.);
        let Some(list) = &self.categories else {
            return Some(
                div()
                    .child(kit::section("gamepad-2", t("tab_categories")))
                    .child(crate::ui::cards::skeleton_grid(
                        "following-cats-sk",
                        columns,
                        columns,
                        kit::Shape::Category,
                    ))
                    .into_any_element(),
            );
        };
        if list.is_empty() {
            return None;
        }
        let me = cx.entity().downgrade();
        let shown = if self.categories_expanded {
            list.len()
        } else {
            columns
        };
        let items: Vec<AnyElement> = list
            .iter()
            .take(shown)
            .map(|c| {
                let card = crate::ui::cards::category_card(
                    SharedString::from(format!("follow-cat-{}", c.slug)),
                    c,
                    &self.root,
                    cx,
                );
                let busy = self.unfollowing.contains(&format!("category:{}", c.slug));
                let me = me.clone();
                let slug = c.slug.clone();
                let action = unfollow_action(
                    SharedString::from(format!("follow-cat-unf-{}", c.slug)),
                    &c.name,
                    busy,
                    move |_, cx| {
                        let slug = slug.clone();
                        let _ = me.update(cx, |page, cx| page.unfollow_category(slug, cx));
                    },
                );
                with_overlay("follow-cat", card, action, busy)
            })
            .collect();
        let trailing = (list.len() > columns).then(|| {
            let expanded = self.categories_expanded;
            let (icon, label) = if expanded {
                ("chevron-up", t("show_less"))
            } else {
                ("arrow-right", tf("see_all_count", &[&list.len()]))
            };
            kit::button("following-cats-all", Some(icon), label)
                .on_click(cx.listener(move |p, _: &ClickEvent, _, cx| {
                    p.categories_expanded = !expanded;
                    cx.notify();
                }))
                .into_any_element()
        });
        Some(
            div()
                .child(crate::ui::cards::section_row(
                    "gamepad-2",
                    format!("{} · {}", t("tab_categories"), list.len()),
                    trailing,
                ))
                .child(crate::ui::cards::grid(columns, items))
                .into_any_element(),
        )
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.loading || !session::signed_in() {
            return;
        }
        self.loading = true;
        let after = self.after.clone();
        let epoch = self.epoch;
        let fetch = rt::spawn(async move { rt::api().following(after.as_deref()).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                if page.epoch != epoch {
                    return;
                }
                page.loading = false;
                match result {
                    Some(Ok(list)) => {
                        page.error = None;
                        // Keep the cursor only when it moved on; an empty page ends the list.
                        page.after = list.next_cursor.filter(|c| {
                            !list.channels.is_empty() && Some(c) != page.after.as_ref()
                        });
                        let known: std::collections::HashSet<String> =
                            page.channels.iter().map(|c| c.slug.clone()).collect();
                        page.channels.extend(
                            list.channels
                                .into_iter()
                                .filter(|c| !known.contains(&c.slug)),
                        );
                        // Live first (most viewers first), then offline in Kick's order.
                        page.channels.sort_by_key(|c| {
                            (!c.is_live, if c.is_live { -c.viewer_count } else { 0 })
                        });
                    }
                    Some(Err(e)) => page.error = Some(e.to_string()),
                    None => page.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Refetches behind what's shown; the first page replaces it. With nothing loaded (or another account), a
    /// full load.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.epoch != session::epoch() {
            self.reload(cx);
            return;
        }
        // Still on its first load: that one is fresh.
        if self.refreshing || self.loading || !session::signed_in() {
            return;
        }
        self.refreshing = true;
        let epoch = self.epoch;
        let fetch = rt::spawn(async move { rt::api().following(None).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.refreshing = false;
                if page.epoch != epoch {
                    return;
                }
                match result {
                    Some(Ok(list)) => {
                        page.error = None;
                        page.after = list.next_cursor.filter(|_| !list.channels.is_empty());
                        page.channels = list.channels;
                        page.channels.sort_by_key(|c| {
                            (!c.is_live, if c.is_live { -c.viewer_count } else { 0 })
                        });
                    }
                    Some(Err(e)) => log::warn!("following refresh: {e}"),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        self.load_categories(cx);
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.refreshing = false;
        self.epoch = session::epoch();
        self.channels.clear();
        self.after = None;
        self.error = None;
        self.loading = false;
        self.categories = None;
        self.unfollowing.clear();
        self.unfollow_error = None;
        self.load_more(cx);
        self.load_categories(cx);
    }
}

fn live_stream(c: &ChannelItem) -> crate::ui::cards::Stream {
    crate::ui::cards::Stream {
        slug: c.slug.clone(),
        channel_id: c.id.parse().unwrap_or(0),
        name: c.username.clone(),
        title: c
            .title
            .clone()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        category: c.category_name.clone().unwrap_or_default(),
        category_slug: c.category_slug.clone().unwrap_or_default(),
        viewers: c.viewer_count,
        thumbnail: c.thumbnail_url.clone().unwrap_or_default(),
        avatar: c.effective_profile_pic_url(),
        language: c.language.clone().unwrap_or_default(),
        tags: c.tags.clone(),
        verified: c.verified,
    }
}

    /// The round "Unfollow" button shown over a card on hover; it confirms first.
fn unfollow_action(
    id: SharedString,
    name: &str,
    busy: bool,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let button = div()
        .id(id.clone())
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme::scrim())
        .border_1()
        .border_color(theme::edge_strong())
        .cursor_pointer()
        .hover(|s| s.border_color(theme::danger()))
        .tooltip(|window, cx| {
            gpui_component::tooltip::Tooltip::new(t("unfollow")).build(window, cx)
        });
    if busy {
        return button
            .child(ui::spinner(SharedString::from(format!("{id}-spin")), 14.))
            .into_any_element();
    }
    kit::confirm(
        SharedString::from(format!("{id}-pop")),
        button.child(ui::icon("heart-off", 14.).text_color(theme::text())),
        gpui::Corner::TopRight,
        tf("unfollow_confirm_title", &[&name]),
        Some(tf("unfollow_confirm_message", &[&name])),
        t("unfollow"),
        on_confirm,
    )
}

impl FollowingPage {
    /// The page laid out as it will be while its first list loads.
    fn skeleton(&self, columns: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let offline_columns = crate::ui::cards::columns(window, 260.);
        let tiles = (0..offline_columns * 2)
            .map(|i| offline_skeleton(&format!("following-off-sk-{i}")))
            .collect();
        div()
            .flex()
            .flex_col()
            .children(self.categories_section(window, cx))
            .child(kit::section("radio", t("live_now")))
            .child(crate::ui::cards::skeleton_grid(
                "following-sk",
                columns,
                columns,
                kit::Shape::Stream,
            ))
            .child(kit::section("moon", t("offline_channels_title")))
            .child(crate::ui::cards::grid(offline_columns, tiles))
            .into_any_element()
    }
}

fn offline_skeleton(id: &str) -> AnyElement {
    let name = |s: &str| SharedString::from(format!("{id}-{s}"));
    div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .p(px(theme::S3))
        .rounded(px(theme::R_CARD + 2.))
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge())
        .child(ui::skeleton(name("av"), px(44.), px(44.), 22.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .flex_1()
                .min_w_0()
                .child(ui::skeleton(name("n"), gpui::relative(0.55), px(12.), 6.))
                .child(ui::skeleton(name("c"), gpui::relative(0.35), px(9.), 4.5)),
        )
        .into_any_element()
}

/// `card` with `action` at its top right while the card is hovered (or busy).
fn with_overlay(
    group: &'static str,
    card: AnyElement,
    action: AnyElement,
    busy: bool,
) -> AnyElement {
    div()
        .relative()
        .group(group)
        .child(card)
        .child(
            div()
                .absolute()
                .top(px(14.))
                .right(px(14.))
                // Clicks here must not reach the card under it, which opens the channel.
                .occlude()
                .when(!busy, |d| {
                    d.opacity(0.).group_hover(group, |s| s.opacity(1.))
                })
                .child(action),
        )
        .into_any_element()
}

/// An offline followed channel (the section title says "Offline"): avatar, name and last category.
fn offline_tile(
    c: &ChannelItem,
    root: &WeakEntity<Root>,
    action: AnyElement,
    cx: &mut App,
) -> AnyElement {
    let root = root.clone();
    let slug = c.slug.clone();
    let category = c.category_name.clone().unwrap_or_default();
    div()
        .id(SharedString::from(format!("follow-{}", c.slug)))
        .group("follow-tile")
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .relative()
        .p(px(theme::S3))
        .rounded(px(theme::R_CARD + 2.))
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge())
        .cursor_pointer()
        .hover(theme::lift)
        .active(|s| s.bg(theme::pressed()))
        .on_click(move |_, _, cx| go(&root, Route::Channel { slug: slug.clone() }, cx))
        .child(kit::avatar(&c.effective_profile_pic_url(), 44., false, cx).flex_none())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .min_w_0()
                .child(
                    kit::name_line(c.username.clone(), c.verified, 15., cx)
                        .group_hover("follow-tile", |d| d.text_color(theme::accent())),
                )
                .when(!category.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme::dim())
                            .truncate()
                            .child(category),
                    )
                }),
        )
        // Over the row's right end on hover, so the name keeps the room.
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(theme::S3))
                .flex()
                .items_center()
                .occlude()
                .opacity(0.)
                .group_hover("follow-tile", |s| s.opacity(1.))
                .child(action),
        )
        .into_any_element()
}

impl Render for FollowingPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page(window, cx);
        crate::ui::kit::scroll_page(&self.scroll, page)
    }
}

impl FollowingPage {
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if self.epoch != session::epoch() {
            self.reload(cx);
        }
        let signed_in = session::signed_in();
        let me = cx.entity().downgrade();
        let unfollow = |c: &ChannelItem, busy: bool| {
            let me = me.clone();
            let slug = c.slug.clone();
            let name = if c.username.is_empty() {
                c.slug.clone()
            } else {
                c.username.clone()
            };
            unfollow_action(
                SharedString::from(format!("follow-unf-{}", c.slug)),
                &name,
                busy,
                move |_, cx| {
                    let slug = slug.clone();
                    let _ = me.update(cx, |page, cx| page.unfollow_channel(slug, cx));
                },
            )
        };
        let mut page = div()
            .flex()
            .flex_col()
            .px(px(theme::S6))
            .pt(px(theme::S6))
            .pb(px(theme::S8))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::S3))
                    .child(kit::page_title(t("following")))
                    .when(signed_in, |d| {
                        d.child(
                            kit::refresh_button("following-refresh", self.refreshing)
                                .on_click(cx.listener(|p, _: &ClickEvent, _, cx| p.refresh(cx))),
                        )
                    }),
            );
        if !signed_in {
            let root = self.root.clone();
            let action = kit::primary("following-sign-in", Some("log-in"), t("sign_in"))
                .on_click(move |_, _, cx| go(&root, Route::Login, cx));
            // Watch progress is stored locally, so this shows without an account too.
            return div()
                .id("following-page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(page.child(kit::state(
                    "heart",
                    theme::accent(),
                    t("login_required_following"),
                    None,
                    Some(action.into_any_element()),
                )));
        }
        let columns = crate::ui::cards::columns(window, 280.);
        let live: Vec<&ChannelItem> = self.channels.iter().filter(|c| c.is_live).collect();
        let offline: Vec<&ChannelItem> = self.channels.iter().filter(|c| !c.is_live).collect();
        if self.channels.is_empty() {
            let state = if let Some(e) = &self.error {
                kit::error(
                    "following-retry",
                    t("load_failed"),
                    e,
                    cx.listener(|p, _: &ClickEvent, _, cx| p.reload(cx)),
                )
                .into_any_element()
            } else if self.loading {
                self.skeleton(columns, window, cx)
            } else {
                kit::empty("heart", t("following_empty_state"), None).into_any_element()
            };
            return div()
                .id("following-page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(page.child(state));
        }
        let mut body = div().flex().flex_col();
        if let Some(e) = &self.unfollow_error {
            body = body.child(
                div()
                    .pt(px(theme::S4))
                    .child(crate::ui::widgets::error_note(e.clone())),
            );
        }
        body = body.children(self.categories_section(window, cx));
        if !live.is_empty() {
            let items = live
                .iter()
                .map(|c| {
                    let card = crate::ui::cards::stream_card(
                        SharedString::from(format!("follow-live-{}", c.slug)),
                        &live_stream(c),
                        &self.root,
                        cx,
                    );
                    let busy = self.unfollowing.contains(&c.slug);
                    with_overlay("follow-live", card, unfollow(c, busy), busy)
                })
                .collect();
            body = body
                .child(kit::section(
                    "radio",
                    format!("{} · {}", t("live_now"), live.len()),
                ))
                .child(crate::ui::cards::grid(columns, items));
        }
        if !offline.is_empty() {
            let items = offline
                .iter()
                .map(|c| {
                    offline_tile(
                        c,
                        &self.root,
                        unfollow(c, self.unfollowing.contains(&c.slug)),
                        cx,
                    )
                })
                .collect();
            body = body
                .child(kit::section(
                    "moon",
                    format!("{} · {}", t("offline_channels_title"), offline.len()),
                ))
                .child(crate::ui::cards::grid(
                    crate::ui::cards::columns(window, 260.),
                    items,
                ));
        }
        page = page.child(crate::ui::fade_in(
            ("following-body", self.epoch as usize),
            body,
        ));
        let footer = if self.loading {
            Some(
                div()
                    .flex()
                    .justify_center()
                    .py(px(theme::S6))
                    .child(crate::ui::spinner("following-more-spin", 22.))
                    .into_any_element(),
            )
        } else if let Some(e) = &self.error {
            Some(
                div()
                    .pt(px(theme::S4))
                    .child(kit::error(
                        "following-retry",
                        t("load_failed"),
                        e,
                        cx.listener(|p, _: &ClickEvent, _, cx| p.load_more(cx)),
                    ))
                    .into_any_element(),
            )
        } else if self.after.is_some() {
            Some(
                div()
                    .flex()
                    .justify_center()
                    .py(px(theme::S6))
                    .child(
                        kit::button("following-more", Some("chevron-down"), t("show_more"))
                            .on_click(cx.listener(|p, _: &ClickEvent, _, cx| p.load_more(cx))),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        div()
            .id("following-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(page.children(footer))
    }
}

/// Followed channels per sidebar page (Kick's own size).
const SIDEBAR_PAGE: u32 = 25;

/// The sidebar's followed channels as kick.com lists them: live first, then offline, a page at a time.
#[derive(Default)]
struct Sidebar {
    /// The first page, then the pages added with "Show more".
    channels: Vec<SideChannel>,
    /// Where the next page starts; `None` when all are in.
    next: Option<i64>,
    /// Pages past the first, kept while the first is refetched.
    extra: Vec<SideChannel>,
    more_loading: bool,
    fetched_epoch: Option<u64>,
    fetched_at: Option<Instant>,
}

static SIDEBAR: LazyLock<RwLock<Sidebar>> = LazyLock::new(Default::default);
static POLLING: AtomicBool = AtomicBool::new(false);

/// The first page plus the later pages' channels it doesn't hold.
fn merged(first: &[SideChannel], extra: &[SideChannel]) -> Vec<SideChannel> {
    let mut out = first.to_vec();
    out.extend(extra.iter().filter(|e| !first.iter().any(|c| c.slug == e.slug)).cloned());
    out
}

/// Keeps the sidebar's first page fresh: right after sign-in, then every minute.
fn start_polling(cx: &mut App) {
    if POLLING.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            let due = {
                let s = SIDEBAR.read().unwrap();
                session::signed_in()
                    && (s.fetched_epoch != Some(session::epoch())
                        || s.fetched_at.is_none_or(|t| t.elapsed() >= SIDEBAR_REFRESH))
            };
            if !session::signed_in() {
                let mut s = SIDEBAR.write().unwrap();
                if !s.channels.is_empty() || s.fetched_epoch.is_some() {
                    *s = Sidebar::default();
                    drop(s);
                    let _ = cx.update(|cx| cx.refresh_windows());
                }
            }
            if due {
                let epoch = session::epoch();
                let result =
                    rt::spawn(async move { rt::api().sidebar_followed(None, SIDEBAR_PAGE).await }).await;
                let mut s = SIDEBAR.write().unwrap();
                s.fetched_at = Some(Instant::now());
                match result {
                    Some(Ok(page)) if epoch == session::epoch() => {
                        // Drop another account's pages.
                        if s.fetched_epoch != Some(epoch) {
                            s.extra.clear();
                        }
                        s.channels = merged(&page.channels, &s.extra);
                        if s.extra.is_empty() {
                            s.next = page.next;
                        }
                        s.fetched_epoch = Some(epoch);
                    }
                    Some(Err(e)) => {
                        log::warn!("followed channels: {e}");
                        s.fetched_epoch = Some(epoch);
                    }
                    _ => {}
                }
                drop(s);
                if cx.update(|cx| cx.refresh_windows()).is_err() {
                    return;
                }
            }
            cx.background_executor().timer(Duration::from_secs(2)).await;
        }
    })
    .detach();
}

pub struct SideFollowed {
    pub channels: Vec<SideChannel>,
    pub loaded: bool,
    /// Another page is available.
    pub more: bool,
    pub more_loading: bool,
}

/// Live first, then offline; `None` when signed out. Starts the polling.
pub fn sidebar_followed(cx: &mut App) -> Option<SideFollowed> {
    start_polling(cx);
    if !session::signed_in() {
        return None;
    }
    let s = SIDEBAR.read().unwrap();
    Some(SideFollowed {
        channels: s.channels.clone(),
        loaded: s.fetched_epoch == Some(session::epoch()),
        more: s.next.is_some(),
        more_loading: s.more_loading,
    })
}

pub fn sidebar_more(cx: &mut App) {
    let cursor = {
        let mut s = SIDEBAR.write().unwrap();
        let Some(cursor) = s.next.filter(|_| !s.more_loading) else { return };
        s.more_loading = true;
        cursor
    };
    let epoch = session::epoch();
    cx.spawn(async move |cx| {
        let result =
            rt::spawn(async move { rt::api().sidebar_followed(Some(cursor), SIDEBAR_PAGE).await }).await;
        {
            let mut s = SIDEBAR.write().unwrap();
            s.more_loading = false;
            match result {
                Some(Ok(page)) if epoch == session::epoch() => {
                    let extra = merged(&s.extra, &page.channels);
                    s.channels = merged(&s.channels, &extra);
                    s.extra = extra;
                    s.next = page.next;
                }
                Some(Err(e)) => log::warn!("followed channels, more: {e}"),
                _ => {}
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

pub fn sidebar_id(slug: &str) -> Option<i64> {
    SIDEBAR
        .read()
        .unwrap()
        .channels
        .iter()
        .find(|c| c.slug.eq_ignore_ascii_case(slug) && c.id > 0)
        .map(|c| c.id)
}
