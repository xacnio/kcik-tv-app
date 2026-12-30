//! The channel sidebar, laid out like Kick's: moderated channels, followed channels (own scrolling, paged
//! list), similar channels and suggestions. Sections fold by their title; collapsed, only avatars show.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Div, FontWeight, IntoElement, ParentElement, SharedString, Stateful, Styled,
    WeakEntity, div, prelude::*, px,
};
use kciktv_core::api::LivestreamsQuery;
use kciktv_core::sidebar::SideChannel;

use crate::ui::cards::Stream;
use crate::system::i18n::t;
use crate::root::{Root, Route, go};
use crate::{format_count, ui::kit, system::prefs, system::rt, pages::settings, ui::theme, ui, ui::widgets};

/// Recommended channels fetched (signed out).
const MANY: usize = 24;
/// Suggestions shown as on kick.com: six, then ten with "Show more", then "See all" opens Browse.
const HALF: usize = 6;
const ALL: usize = 10;
static SHOW_ALL: AtomicBool = AtomicBool::new(false);
const REFRESH: Duration = Duration::from_secs(120);

#[derive(Default)]
struct Recommended {
    streams: Vec<Stream>,
    fetched_at: Option<Instant>,
    /// The languages the list was fetched for; a change refetches it.
    languages: Vec<String>,
}

static RECOMMENDED: LazyLock<RwLock<Recommended>> = LazyLock::new(Default::default);
static POLLING: AtomicBool = AtomicBool::new(false);
/// Sections folded by their title.
static FOLD_FOLLOWED: AtomicBool = AtomicBool::new(false);
static FOLD_SIMILAR: AtomicBool = AtomicBool::new(false);
static FOLD_SUGGESTED: AtomicBool = AtomicBool::new(false);
static FOLD_MODERATED: AtomicBool = AtomicBool::new(false);

/// A sidebar list with its own height, resized by the handle under it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Moderated,
    Followed,
}

struct ListDrag(ListKind);

/// The lists' dragged heights (f32 bits; 0: not dragged yet), read from the prefs once.
static LIST_H: LazyLock<[std::sync::atomic::AtomicU32; 2]> = LazyLock::new(|| {
    let p = prefs::get();
    let bits = |h: Option<f32>| std::sync::atomic::AtomicU32::new(h.map_or(0, f32::to_bits));
    [bits(p.sidebar_moderated_h), bits(p.sidebar_followed_h)]
});
/// A save of the dragged heights is pending until the drag rests.
static LIST_SAVING: AtomicBool = AtomicBool::new(false);

impl ListKind {
    fn slot(self) -> &'static std::sync::atomic::AtomicU32 {
        &LIST_H[self as usize]
    }
    /// Dragged, or the default.
    fn height(self) -> f32 {
        match self.slot().load(Ordering::Relaxed) {
            // Kick's followed list starts 440 px tall.
            0 => if self == ListKind::Moderated { ROW_H } else { 440. },
            bits => f32::from_bits(bits),
        }
    }
}

thread_local! {
    /// Near its end, the next page loads.
    static FOLLOWED_SCROLL: gpui::ScrollHandle = gpui::ScrollHandle::new();
}

/// Loads the next followed page when scrolled near the end (or too short to scroll).
fn followed_near_end(cx: &mut App) {
    let near = FOLLOWED_SCROLL.with(|h| {
        let max = f32::from(h.max_offset().height);
        let at = -f32::from(h.offset().y);
        max - at < ROW_H * 3.
    });
    if near {
        crate::pages::following::sidebar_more(cx);
    }
}

/// `rows` in a scrolling box of the list's height (no taller than they are), with the resize handle under it.
fn sized_list(kind: ListKind, rows: Div, count: usize, collapsed: bool) -> Div {
    let content = ROW_H * count as f32;
    let height = kind.height().clamp(ROW_H.min(content), content.max(ROW_H));
    let key = if kind == ListKind::Moderated { "m" } else { "f" };
    let mut scroll = div()
        .id(SharedString::from(format!("side-{key}-scroll")))
        .w_full()
        .h(px(height))
        .flex_shrink()
        .min_h(px(ROW_H.min(height)))
        .overflow_y_scroll()
        .child(rows);
    if kind == ListKind::Followed {
        scroll = FOLLOWED_SCROLL.with(|h| scroll.track_scroll(h));
    }
    // The wheel over the list scrolls only the list, not the sidebar around it.
    scroll = scroll.on_scroll_wheel(move |_, _, cx| {
        cx.stop_propagation();
        if kind == ListKind::Followed {
            followed_near_end(cx);
        }
    });
    let group = SharedString::from(format!("side-{key}-grip"));
    let handle = div()
        .id(SharedString::from(format!("side-{key}-handle")))
        .w_full()
        .h(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_row_resize()
        .group(group.clone())
        .on_drag(ListDrag(kind), |_, _, _, cx| cx.new(|_| ui::NoDragImage))
        .child(
            div()
                .w(px(if collapsed { 18. } else { 32. }))
                .h(px(3.))
                .rounded_full()
                .bg(theme::ink(0.12))
                .group_hover(group, |s| s.bg(theme::ink(0.34))),
        );
    div()
        .flex()
        .flex_col()
        .w_full()
        .flex_shrink()
        .min_h_0()
        .on_drag_move::<ListDrag>(move |e, window, cx| {
            if e.drag(cx).0 != kind {
                return;
            }
            // The list's top is this box's: the mouse y less the handle's middle is the height.
            let y = f32::from(e.event.position.y) - f32::from(e.bounds.top()) - 5.;
            let h = y.clamp(ROW_H, content.max(ROW_H));
            if (h - kind.height()).abs() < 1. {
                return;
            }
            kind.slot().store(h.to_bits(), Ordering::Relaxed);
            window.refresh();
            // Saved once the drag rests, not on every move.
            if !LIST_SAVING.swap(true, Ordering::AcqRel) {
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(800)).await;
                    LIST_SAVING.store(false, Ordering::Release);
                    let (m, f) = (ListKind::Moderated.slot().load(Ordering::Relaxed), ListKind::Followed.slot().load(Ordering::Relaxed));
                    prefs::update(|p| {
                        p.sidebar_moderated_h = (m != 0).then(|| f32::from_bits(m));
                        p.sidebar_followed_h = (f != 0).then(|| f32::from_bits(f));
                    });
                })
                .detach();
            }
        })
        .child(scroll)
        .child(handle)
}
/// How long until the moderated channels' live state is refetched.
const MODERATED_REFRESH: Duration = Duration::from_secs(120);

/// The channels the user moderates (Kick's list, live first).
#[derive(Default)]
struct Moderated {
    list: Vec<SideChannel>,
    at: Option<Instant>,
    epoch: u64,
    loading: bool,
}

static MODERATED_STATE: LazyLock<RwLock<Moderated>> = LazyLock::new(Default::default);

/// Fetches the moderated channels when the list is stale or for another account.
fn ensure_moderated(cx: &mut App) {
    let epoch = crate::account::session::epoch();
    {
        let mut s = MODERATED_STATE.write().unwrap();
        let fresh = s.epoch == epoch && s.at.is_some_and(|t| t.elapsed() < MODERATED_REFRESH);
        if fresh || s.loading {
            return;
        }
        if s.epoch != epoch {
            s.list.clear();
            s.at = None;
        }
        s.epoch = epoch;
        s.loading = true;
    }
    cx.spawn(async move |cx| {
        let result = rt::spawn(async move { rt::api().sidebar_moderated().await }).await;
        {
            let mut s = MODERATED_STATE.write().unwrap();
            s.loading = false;
            s.at = Some(Instant::now());
            if s.epoch == epoch {
                match result {
                    Some(Ok(list)) => s.list = list,
                    Some(Err(e)) => log::warn!("moderated channels: {e}"),
                    None => {}
                }
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// How long until Kick's lists are refetched.
const KICK_REFRESH: Duration = Duration::from_secs(300);
/// Similar channels shown (Kick's sidebar shows five).
const SIMILAR: usize = 5;

#[derive(Default)]
struct Similar {
    slug: String,
    list: Vec<SideChannel>,
    at: Option<Instant>,
    loading: bool,
}

#[derive(Default)]
struct Suggested {
    list: Vec<SideChannel>,
    at: Option<Instant>,
    epoch: u64,
    loading: bool,
}

static SIMILAR_STATE: LazyLock<RwLock<Similar>> = LazyLock::new(Default::default);
static SUGGESTED_STATE: LazyLock<RwLock<Suggested>> = LazyLock::new(Default::default);

/// Fetches channels similar to `slug` when it changed or the list is stale (signed in).
fn ensure_similar(slug: &str, cx: &mut App) {
    {
        let mut s = SIMILAR_STATE.write().unwrap();
        let fresh = s.slug == slug && s.at.is_some_and(|t| t.elapsed() < KICK_REFRESH);
        if fresh || (s.loading && s.slug == slug) {
            return;
        }
        if s.slug != slug {
            s.list.clear();
        }
        s.slug = slug.to_string();
        s.loading = true;
    }
    let slug = slug.to_string();
    let known = crate::pages::following::sidebar_id(&slug);
    let lang = crate::system::i18n::language();
    cx.spawn(async move |cx| {
        let asked = slug.clone();
        let result = rt::spawn(async move {
            let api = rt::api();
            let id = match known {
                Some(id) => id,
                None => api.channel(&asked).await?.id,
            };
            api.similar_channels(id, lang, 10).await
        })
        .await;
        {
            let mut s = SIMILAR_STATE.write().unwrap();
            if s.slug == slug {
                s.loading = false;
                s.at = Some(Instant::now());
                match result {
                    Some(Ok(list)) => s.list = list,
                    Some(Err(e)) => log::warn!("similar channels: {e}"),
                    None => {}
                }
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Fetches Kick's suggestions when stale or for another account.
fn ensure_suggested(cx: &mut App) {
    let epoch = crate::account::session::epoch();
    {
        let mut s = SUGGESTED_STATE.write().unwrap();
        let fresh = s.epoch == epoch && s.at.is_some_and(|t| t.elapsed() < KICK_REFRESH);
        if fresh || s.loading {
            return;
        }
        if s.epoch != epoch {
            s.list.clear();
            s.at = None;
        }
        s.epoch = epoch;
        s.loading = true;
    }
    let lang = crate::system::i18n::language();
    cx.spawn(async move |cx| {
        let result = rt::spawn(async move { rt::api().suggested_livestreams(lang).await }).await;
        {
            let mut s = SUGGESTED_STATE.write().unwrap();
            s.loading = false;
            s.at = Some(Instant::now());
            if s.epoch == epoch {
                match result {
                    Some(Ok(list)) => s.list = list,
                    Some(Err(e)) => log::warn!("suggested channels: {e}"),
                    None => {}
                }
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

impl Entry {
    fn side(c: &SideChannel) -> Entry {
        Entry {
            slug: c.slug.clone(),
            name: c.name.clone(),
            category: c.category.clone().unwrap_or_default(),
            viewers: c.viewers,
            live: c.live,
            avatar: c
                .avatar
                .clone()
                .unwrap_or_else(|| kciktv_core::format::default_avatar_url(&c.slug)),
            title: c.title.clone().unwrap_or_default(),
            channel_id: if c.live { c.id } else { 0 },
            thumbnail: c.thumbnail.clone().unwrap_or_default(),
        }
    }
}

/// Keeps the recommended list fresh: now, every two minutes, and when the languages change.
fn start_polling(cx: &mut App) {
    if POLLING.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            let languages = settings::get().languages;
            let due = {
                let s = RECOMMENDED.read().unwrap();
                s.fetched_at.is_none_or(|t| t.elapsed() >= REFRESH) || s.languages != languages
            };
            if due {
                let query = LivestreamsQuery {
                    languages: languages.clone(),
                    limit: MANY as i32 + 8,
                    ..Default::default()
                };
                let result = rt::spawn(async move { rt::api().livestreams(&query).await }).await;
                {
                    let mut s = RECOMMENDED.write().unwrap();
                    s.fetched_at = Some(Instant::now());
                    s.languages = languages;
                    match result {
                        Some(Ok(page)) => {
                            s.streams = page
                                .livestreams()
                                .iter()
                                .filter_map(Stream::from_item)
                                .filter(|s| !prefs::is_hidden(&s.category))
                                .take(MANY)
                                .collect();
                        }
                        Some(Err(e)) => log::warn!("recommended channels: {e}"),
                        None => {}
                    }
                }
                if cx.update(|cx| cx.refresh_windows()).is_err() {
                    return;
                }
            }
            cx.background_executor().timer(Duration::from_secs(3)).await;
        }
    })
    .detach();
}

struct Entry {
    slug: String,
    name: String,
    category: String,
    /// `None`: hidden by the channel.
    viewers: Option<i64>,
    live: bool,
    avatar: String,
    /// The stream's title, for the tooltip.
    title: String,
    /// For the hover card's preview (0: no card).
    channel_id: i64,
    thumbnail: String,
}

/// The sidebar as its own cached view: redrawn only when what it shows changes, not with every frame of the
/// page beside it (a busy chat or the mod view redraws many times a second).
pub struct SidebarView {
    root: WeakEntity<Root>,
    collapsed: bool,
    route: Route,
    session: (bool, u64),
}

impl SidebarView {
    pub fn new(root: WeakEntity<Root>) -> Self {
        Self {
            root,
            collapsed: false,
            route: Route::Home,
            session: (false, 0),
        }
    }

    /// Updates what the window shows; returns true (and redraws) when it changed.
    pub fn set(&mut self, collapsed: bool, route: &Route, cx: &mut gpui::Context<Self>) -> bool {
        let session = (crate::account::session::signed_in(), crate::account::session::epoch());
        if self.collapsed == collapsed && self.route == *route && self.session == session {
            return false;
        }
        self.collapsed = collapsed;
        self.route = route.clone();
        self.session = session;
        cx.notify();
        true
    }
}

impl gpui::Render for SidebarView {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        render(self.root.clone(), self.collapsed, &self.route, cx)
    }
}

/// The content's width; the column around it clips it while it eases.
pub fn content_w(collapsed: bool) -> f32 {
    if collapsed {
        theme::RAIL_W
    } else {
        theme::sidebar_open_w()
    }
}

/// The sidebar column; `collapsed` shows avatars only, `current` marks the route's channel row.
pub fn render(
    root: WeakEntity<Root>,
    collapsed: bool,
    current: &Route,
    cx: &mut App,
) -> AnyElement {
    let _p = crate::system::profile::span("sidebar");
    start_polling(cx);
    let on = |slug: &str| matches!(current, Route::Watch { slug: s } | Route::Channel { slug: s } if s == slug);
    // As tall as the sidebar, never scrolling as a whole: the lists in it scroll on their own.
    let mut list = div().flex().flex_col().w_full().h_full().min_h_0().overflow_hidden();

    // Header: the first section's title and the collapse button (only the button when collapsed).
    let mut toggle = Some(
        div()
            .id("side-toggle")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .active(|s| s.bg(theme::pressed()))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(t(if collapsed {
                    "sidebar_expand"
                } else {
                    "sidebar_collapse"
                }))
                .build(window, cx)
            })
            .on_click(move |_, window, cx| {
                // Folded for the watch page's sheet column: opened by hand, it stays open.
                if theme::sidebar_auto() {
                    theme::dismiss_sidebar_auto();
                }
                theme::set_sidebar_collapsed(!collapsed);
                crate::system::prefs::update(|p| p.sidebar_collapsed = !collapsed);
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                ui::icon(
                    if collapsed {
                        "panel-left-open"
                    } else {
                        "panel-left-close"
                    },
                    17.,
                )
                .text_color(theme::muted()),
            ),
    );

    let watching = match current {
        Route::Watch { slug } | Route::Channel { slug } => Some(slug.clone()),
        _ => None,
    };
    let followed = crate::pages::following::sidebar_followed(cx);
    let signed_in = followed.is_some();

    // Moderated channels on top: one row tall (scrolling) until its handle drags it taller; foldable.
    if signed_in {
        ensure_moderated(cx);
        let moderated = MODERATED_STATE.read().unwrap().list.clone();
        if !moderated.is_empty() {
            let live = moderated.iter().filter(|c| c.live).count();
            // How many are live, of how many.
            let count = (!collapsed).then(|| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(theme::dim())
                    .child(SharedString::from(if live > 0 {
                        format!("{live}/{}", moderated.len())
                    } else {
                        moderated.len().to_string()
                    }))
                    .into_any_element()
            });
            list = list.child(header(
                t("sidebar_moderated"),
                collapsed,
                &mut toggle,
                Some(&FOLD_MODERATED),
                count,
            ));
            if !(FOLD_MODERATED.load(Ordering::Relaxed) && !collapsed) {
                let mut rows = div().flex().flex_col().w_full();
                for c in &moderated {
                    let entry = Entry::side(c);
                    let selected = on(&entry.slug);
                    rows = rows.child(row(&root, "side-m", entry, collapsed, selected, cx));
                }
                list = list.child(sized_list(ListKind::Moderated, rows, moderated.len(), collapsed));
            }
        }
    }

    if let Some(f) = followed {
        let folded = FOLD_FOLLOWED.load(Ordering::Relaxed) && !collapsed;
        list = list.child(header(
            t("sidebar_followed_channels"),
            collapsed,
            &mut toggle,
            Some(&FOLD_FOLLOWED),
            None,
        ));
        if folded {
        } else if f.channels.is_empty() {
            if !f.loaded {
                list = list.children((0..3).map(|i| skeleton_row(i, collapsed)));
            } else {
                // Same height either way (only the moon when collapsed), so nothing below moves on layout switch.
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(NO_ONE_H))
                        .text_xs()
                        .text_color(theme::dim())
                        .child(ui::icon("moon", 14.).text_color(theme::dim()))
                        .map(|d| {
                            if collapsed {
                                d.justify_center()
                            } else {
                                d.gap(px(8.)).px(px(14.)).child(t("sidebar_no_one_live"))
                            }
                        }),
                );
            }
        } else {
            // Its own list (9.5 rows until resized), as on kick.com; scrolled near its end, the next page loads.
            let mut rows = div().flex().flex_col().w_full();
            for c in &f.channels {
                let entry = Entry::side(c);
                let selected = on(&entry.slug);
                rows = rows.child(row(&root, "side-f", entry, collapsed, selected, cx));
            }
            if f.more_loading {
                rows = rows.child(skeleton_row(90, collapsed));
            }
            // Shorter than its box: nothing to scroll, so load the next page now.
            if f.more && !f.more_loading && ROW_H * f.channels.len() as f32 <= ListKind::Followed.height() {
                crate::pages::following::sidebar_more(cx);
            }
            let count = f.channels.len() + usize::from(f.more_loading);
            list = list.child(sized_list(ListKind::Followed, rows, count, collapsed));
        }
    }

    // Channels similar to the one on screen (signed in, Kick's list, the current one left out).
    if let (true, Some(slug)) = (signed_in, watching.as_deref()) {
        ensure_similar(slug, cx);
        let similar: Vec<SideChannel> = {
            let s = SIMILAR_STATE.read().unwrap();
            if s.slug == slug {
                s.list
                    .iter()
                    .filter(|c| c.live && !c.slug.eq_ignore_ascii_case(slug))
                    .take(SIMILAR)
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            }
        };
        if !similar.is_empty() {
            list = list.child(header(t("sidebar_similar"), collapsed, &mut toggle, Some(&FOLD_SIMILAR), None));
            if !(FOLD_SIMILAR.load(Ordering::Relaxed) && !collapsed) {
                let mut rows = div().flex().flex_col().w_full();
                for c in &similar {
                    let entry = Entry::side(c);
                    let selected = on(&entry.slug);
                    rows = rows.child(row(&root, "side-s", entry, collapsed, selected, cx));
                }
                // Gives way (scrolling) when the sidebar is short.
                list = list.child(
                    div()
                        .id("side-s-scroll")
                        .w_full()
                        .flex_shrink()
                        .min_h(px(ROW_H))
                        .overflow_y_scroll()
                        .child(rows),
                );
            }
        }
    }

    // Signed in: Kick's suggestions minus followed live ones, as kick.com does; else the recommended live
    // channels. Fills the remaining height: six, ten with "Show more", then "See all" and "Show less".
    let mut last: Option<(SharedString, Vec<Entry>, bool, &'static str)> = None;
    if signed_in {
        ensure_suggested(cx);
        let followed_live: Vec<String> = crate::pages::following::sidebar_followed(cx)
            .map(|f| f.channels.into_iter().filter(|c| c.live).map(|c| c.slug).collect())
            .unwrap_or_default();
        let s = SUGGESTED_STATE.read().unwrap();
        let all: Vec<Entry> = s
            .list
            .iter()
            .filter(|c| !followed_live.iter().any(|f| f.eq_ignore_ascii_case(&c.slug)))
            .take(ALL)
            .map(Entry::side)
            .collect();
        let loading = s.at.is_none();
        if !all.is_empty() || loading {
            last = Some((t("sidebar_suggested"), all, loading, "side-k"));
        }
    }
    let (title, entries, loading, prefix) = last.unwrap_or_else(|| {
        let s = RECOMMENDED.read().unwrap();
        let entries = s
            .streams
            .iter()
            .take(ALL)
            .cloned()
            .map(|s| Entry {
                slug: s.slug.clone(),
                name: s.name,
                category: s.category,
                viewers: Some(s.viewers),
                live: true,
                avatar: s.avatar,
                title: s.title,
                channel_id: s.channel_id,
                thumbnail: s.thumbnail,
            })
            .collect();
        (t("sidebar_recommended"), entries, s.fetched_at.is_none(), "side-r")
    });
    list = list.child(header(title, collapsed, &mut toggle, Some(&FOLD_SUGGESTED), None));
    if !(FOLD_SUGGESTED.load(Ordering::Relaxed) && !collapsed) {
        let mut rows = div().flex().flex_col().w_full();
        if loading {
            rows = rows.children((10..16).map(|i| skeleton_row(i, collapsed)));
        }
        let all = SHOW_ALL.load(Ordering::Relaxed);
        let total = entries.len();
        for entry in entries.into_iter().take(if all { ALL } else { HALF }) {
            let selected = on(&entry.slug);
            rows = rows.child(row(&root, prefix, entry, collapsed, selected, cx));
        }
        if !all && total > HALF {
            rows = rows.child(more_row("side-more", "chevron-down", t("show_more"), collapsed, |cx| {
                SHOW_ALL.store(true, Ordering::Relaxed);
                cx.refresh_windows();
            }));
        } else if all && total > 0 {
            let browse = root.clone();
            rows = rows.child(more_row("side-see-all", "arrow-right", t("see_all"), collapsed, move |cx| {
                go(&browse, Route::Browse, cx)
            }));
            if total > HALF {
                rows = rows.child(more_row("side-less", "chevron-up", t("show_less"), collapsed, |cx| {
                    SHOW_ALL.store(false, Ordering::Relaxed);
                    cx.refresh_windows();
                }));
            }
        }
        list = list.child(
            div()
                .id("side-last-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .pb(px(theme::S2))
                .overflow_y_scroll()
                .child(rows),
        );
    }
    frame(list, collapsed, cx)
}

/// "Show more" / "Show less" / "See all" under a list (only the icon when collapsed, the label in its tooltip).
fn more_row(
    id: &'static str,
    icon: &'static str,
    label: SharedString,
    collapsed: bool,
    on: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .when(collapsed, |d| d.justify_center())
        .gap(px(6.))
        .mx(px(6.))
        .mt(px(2.))
        .h(px(30.))
        .px(px(8.))
        .rounded(px(8.))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::accent())
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()))
        .on_click(move |_, _, cx| on(cx))
        .when(collapsed, |d| {
            let tip = label.clone();
            d.tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                .child(ui::icon(icon, 16.).text_color(theme::accent()))
        })
        .when(!collapsed, |d| d.child(label).child(ui::icon(icon, 14.).text_color(theme::accent())))
}

fn frame(list: Div, collapsed: bool, cx: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(content_w(collapsed)))
        .h_full()
        .child(div().flex_1().min_h_0().child(list))
        .children(crate::player::side_peek::render(cx))
        .into_any_element()
}

/// Rows, titles and the "no one live" line keep their height when folded and avatars sit where they will be,
/// so switching layouts after the fold settles moves nothing.
const ROW_H: f32 = 42.;
const HEADER_H: f32 = 34.;
const NO_ONE_H: f32 = 28.;
/// Row edge to avatar box: row margin 6 + this 5 + ring room 4 + half the picture 15 = 30 = RAIL_W / 2.
const ROW_PAD: f32 = 5.;

/// A section title (a thin rule when collapsed); the first also takes the collapse `toggle`, like Kick's "For
/// You" row. With `fold`, the title folds the section.
fn header(
    title: SharedString,
    collapsed: bool,
    toggle: &mut Option<Stateful<Div>>,
    fold: Option<&'static AtomicBool>,
    extra: Option<AnyElement>,
) -> Div {
    let toggle = toggle.take();
    let top = if toggle.is_some() {
        theme::S1
    } else {
        theme::S2
    };
    let d = div().flex().flex_none().items_center().h(px(HEADER_H)).mt(px(top));
    if collapsed {
        return match toggle {
            // It sat at the open header's right end (cut off while folding): fade it in at its new place.
            Some(toggle) => d.justify_center().child(gpui::AnimationExt::with_animation(
                toggle,
                "side-toggle-in",
                gpui::Animation::new(Duration::from_millis(180)),
                |t, delta| t.opacity(delta),
            )),
            None => d
                .justify_center()
                .child(div().w(px(24.)).child(widgets::divider())),
        };
    }
    let title = match fold {
        Some(flag) => {
            let folded = flag.load(Ordering::Relaxed);
            div()
                .id(SharedString::from(format!("side-fold-{title}")))
                .flex()
                .flex_1()
                .items_center()
                .gap(px(4.))
                .min_w_0()
                .overflow_hidden()
                .cursor_pointer()
                .group("side-fold")
                .on_click(move |_, _, cx| {
                    flag.store(!folded, Ordering::Relaxed);
                    cx.refresh_windows();
                })
                .child(div().min_w_0().truncate().child(widgets::caps_label(title)))
                .child(
                    ui::icon(if folded { "chevron-right" } else { "chevron-down" }, 13.)
                        .flex_none()
                        .text_color(theme::dim())
                        .group_hover("side-fold", |s| s.text_color(theme::text())),
                )
                .into_any_element()
        }
        None => div().flex_1().min_w_0().truncate().child(widgets::caps_label(title)).into_any_element(),
    };
    d.justify_between()
        .gap(px(6.))
        .pl(px(14.))
        .pr(px(8.))
        .child(title)
        .child(div().flex().flex_none().items_center().gap(px(4.)).children(extra).children(toggle))
}

fn base_row(id: SharedString, collapsed: bool, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(ROW_H))
        .when(collapsed, |d| d.justify_center())
        .when(!collapsed, |d| d.gap(px(10.)).pl(px(ROW_PAD)).pr(px(10.)))
        .mx(px(6.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(selected, |d| d.bg(theme::selected()))
        .hover(|s| s.bg(theme::hover()))
        .active(|s| s.bg(theme::pressed()))
}

/// A channel row: live with avatar, name over category and viewers; offline with a faded avatar and the name.
fn row(
    root: &WeakEntity<Root>,
    prefix: &str,
    e: Entry,
    collapsed: bool,
    selected: bool,
    cx: &mut App,
) -> Stateful<Div> {
    let root = root.clone();
    let live = e.live;
    let route = if live {
        Route::Watch { slug: e.slug.clone() }
    } else {
        Route::Channel { slug: e.slug.clone() }
    };
    let tip: SharedString = if !live {
        if collapsed {
            format!("{} · {}", e.name, t("offline")).into()
        } else {
            SharedString::default()
        }
    } else if collapsed {
        match e.viewers {
            Some(v) => format!("{} · {} · {}", e.name, e.category, format_count(v)).into(),
            None => format!("{} · {}", e.name, e.category).into(),
        }
    } else {
        e.title.clone().into()
    };
    let avatar = kit::avatar(&e.avatar, 30., false, cx).when(!live, |a| a.opacity(0.45));
    let key: SharedString = format!("{prefix}-{}", e.slug).into();
    // A live channel opens its preview card while hovered; others keep a tooltip.
    let peek = (live && e.channel_id > 0).then(|| crate::player::side_peek::PeekInfo {
        key: key.clone(),
        channel_id: e.channel_id,
        name: e.name.clone(),
        avatar: e.avatar.clone(),
        title: e.title.clone(),
        category: e.category.clone(),
        viewers: e.viewers.unwrap_or(0),
        thumbnail: e.thumbnail.clone(),
    });
    let r = base_row(key.clone(), collapsed, selected)
        .relative()
        .on_click(move |_, _, cx| {
            crate::player::side_peek::close(cx);
            go(&root, route.clone(), cx)
        })
        .child(crate::player::side_peek::probe(key));
    let r = match peek {
        Some(info) => {
            r.on_hover(move |hovered, _, cx| crate::player::side_peek::hover(info.clone(), *hovered, cx))
        }
        None => r.when(!tip.is_empty(), |d| {
            d.tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
        }),
    };
    if collapsed {
        return r.child(avatar);
    }
    if !live {
        return r.child(avatar).child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(18.))
                .text_color(theme::muted())
                .truncate()
                .child(e.name),
        );
    }
    r.child(avatar)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(18.))
                        .truncate()
                        .child(e.name),
                )
                .child(
                    div()
                        .text_xs()
                        .line_height(px(16.))
                        .text_color(theme::dim())
                        .truncate()
                        .child(e.category),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::muted())
                .child(live_dot(7.))
                .children(e.viewers.map(format_count)),
        )
}

fn skeleton_row(i: u64, collapsed: bool) -> Div {
    let avatar = ui::skeleton(
        gpui::ElementId::NamedInteger("side-sk-av".into(), i),
        px(30.),
        px(30.),
        15.,
    );
    if collapsed {
        return div()
            .flex()
            .justify_center()
            .items_center()
            .h(px(ROW_H))
            .w(px(theme::RAIL_W))
            .child(avatar);
    }
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(ROW_H))
        .px(px(6. + ROW_PAD + 4.))
        .child(avatar)
        .child(
            div()
                .flex_1()
                .child(ui::skeleton_lines(&format!("side-sk-{i}"), 2, 9.)),
        )
}

/// Kick's red live dot. Static: a pulse would redraw the window every frame.
fn live_dot(size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(theme::live())
        .border_1()
        .border_color(gpui::black())
}
