//! Browse: the live directory with filters, all categories, Kick-wide clips and the clip and stream feeds.

use crate::ui::cards::{self, Category, Clip, ListState, Stream};
use crate::player::clip_feed::{ClipFeed, ClipFeedOpen};
use crate::pages::home::Sort;
use crate::system::i18n::t;
use crate::root::Root;
use crate::player::stream_feed::{StreamFeed, StreamFeedOpen};
use crate::{ui::kit, system::prefs, system::rt, ui::theme, ui};
use gpui::{
    ClickEvent, Context, Entity, FocusHandle, FontWeight, IntoElement, KeyDownEvent, ParentElement,
    Render, ScrollHandle, SharedString, Styled, WeakEntity, Window, deferred, div, prelude::*, px,
};
use kciktv_core::api::{LivestreamsQuery, clip_sort};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Categories,
    Live,
    Clips,
    Feed,
    Streams,
}

/// (tab, i18n key, icon)
const TABS: [(Tab, &str, &str); 5] = [
    (Tab::Live, "home_featured_title", "radio"),
    (Tab::Categories, "tab_categories", "layout-grid"),
    (Tab::Clips, "tab_clips", "scissors"),
    (Tab::Feed, "clip_feed", "list-video"),
    (Tab::Streams, "stream_feed", "gallery-vertical-end"),
];

/// The next Browse page opens on the stream feed.
pub(crate) static OPEN_STREAM_FEED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn open_stream_feed(root: &WeakEntity<Root>, cx: &mut gpui::App) {
    OPEN_STREAM_FEED.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::root::go(root, crate::root::Route::Browse, cx);
}

/// A feed the next Browse page opens on, with its scope and sort.
enum FeedOpen {
    Clips(ClipFeedOpen),
    Streams(StreamFeedOpen),
}

static OPEN_FEED: std::sync::Mutex<Option<FeedOpen>> = std::sync::Mutex::new(None);

pub fn open_clip_feed(root: &WeakEntity<Root>, open: ClipFeedOpen, cx: &mut gpui::App) {
    *OPEN_FEED.lock().unwrap_or_else(|e| e.into_inner()) = Some(FeedOpen::Clips(open));
    crate::root::go(root, crate::root::Route::Browse, cx);
}

pub fn open_stream_feed_with(root: &WeakEntity<Root>, open: StreamFeedOpen, cx: &mut gpui::App) {
    *OPEN_FEED.lock().unwrap_or_else(|e| e.into_inner()) = Some(FeedOpen::Streams(open));
    crate::root::go(root, crate::root::Route::Browse, cx);
}

/// Clip list `time` values with their i18n keys.
pub const CLIP_TIMES: [(&str, &str); 4] = [
    (clip_sort::TIME_DAY, "clip_filter_daily"),
    (clip_sort::TIME_WEEK, "clip_filter_weekly"),
    (clip_sort::TIME_MONTH, "clip_filter_monthly"),
    (clip_sort::TIME_ALL, "time_all"),
];
/// Clip list `sort` values with their i18n keys.
pub const CLIP_SORTS: [(&str, &str); 2] = [
    (clip_sort::VIEWS, "sort_popular"),
    (clip_sort::DATE, "sort_newest"),
];
const CLIP_SORT_ICONS: [&str; 2] = ["flame", "clock"];

pub struct Paged<T, C> {
    pub items: Vec<T>,
    pub next: Option<C>,
    pub loading: bool,
    pub error: Option<String>,
    pub started: bool,
    /// Bumped by [`Paged::reset`] so a stale page arrives to nothing.
    pub generation: u64,
}

impl<T, C> Default for Paged<T, C> {
    fn default() -> Self {
        Paged {
            items: Vec::new(),
            next: None,
            loading: false,
            error: None,
            started: false,
            generation: 0,
        }
    }
}

impl<T, C: Clone + PartialEq> Paged<T, C> {
    pub fn reset(&mut self) {
        self.items.clear();
        self.next = None;
        self.loading = false;
        self.error = None;
        self.started = false;
        self.generation += 1;
    }
    /// Marks a page as loading; `None` when one already is or the list is complete.
    pub fn begin(&mut self) -> Option<(u64, Option<C>)> {
        if self.loading || (self.started && self.next.is_none() && self.error.is_none()) {
            return None;
        }
        self.loading = true;
        self.started = true;
        Some((self.generation, self.next.clone()))
    }
    pub fn finish<E: ToString>(
        &mut self,
        generation: u64,
        result: Option<Result<(Vec<T>, Option<C>), E>>,
    ) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        match result {
            Some(Ok((items, next))) => {
                self.error = None;
                // A page pointing back at itself ends the list.
                let done = self.next.is_some() && next == self.next;
                self.items.extend(items);
                self.next = if done { None } else { next };
            }
            Some(Err(e)) => self.error = Some(e.to_string()),
            None => self.error = Some("cancelled".into()),
        }
    }
    pub fn empty(&self) -> bool {
        self.started
            && !self.loading
            && self.error.is_none()
            && self.items.is_empty()
            && self.next.is_none()
    }
    /// The list's state for [`cards::paged`], with `count` items shown after filtering.
    pub fn state(
        &self,
        id: &'static str,
        count: usize,
        empty: (&'static str, SharedString),
    ) -> ListState<'_> {
        ListState {
            id,
            generation: self.generation,
            count,
            loading: self.loading || !self.started,
            error: self.error.as_deref(),
            has_more: self.next.is_some(),
            empty,
        }
    }
}

pub struct Browse {
    root: WeakEntity<Root>,
    tab: Tab,
    categories: Paged<Category, i32>,
    live: Paged<Stream, String>,
    live_sort: Sort,
    /// `None` follows the global language choice.
    live_languages: Option<Vec<String>>,
    live_fetched_languages: Vec<String>,
    live_category: Option<(i64, String)>,
    clips: Paged<Clip, String>,
    clip_sort: usize,
    clip_time: usize,
    feed: Option<Entity<ClipFeed>>,
    streams: Option<Entity<StreamFeed>>,
    /// How the next feed opens (from a list's "feed" button).
    clip_open: Option<ClipFeedOpen>,
    stream_open: Option<StreamFeedOpen>,
    scroll: ScrollHandle,
    managing_hidden: bool,
    /// Focused while the dialog is open, so Escape closes it.
    dialog_focus: FocusHandle,
}

impl Browse {
    pub fn new(root: WeakEntity<Root>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut browse = Browse {
            root,
            tab: Tab::Live,
            categories: Paged::default(),
            live: Paged::default(),
            live_sort: Sort::ViewersDesc,
            live_languages: None,
            live_fetched_languages: crate::pages::settings::get().languages,
            live_category: None,
            clips: Paged::default(),
            clip_sort: 0,
            clip_time: 0,
            feed: None,
            streams: None,
            clip_open: None,
            stream_open: None,
            scroll: ScrollHandle::new(),
            managing_hidden: false,
            dialog_focus: cx.focus_handle(),
        };
        // Opens on live channels like Kick's Browse; the category filter offers the categories list.
        browse.load_categories(cx);
        if OPEN_STREAM_FEED.swap(false, std::sync::atomic::Ordering::Relaxed) {
            browse.set_tab(Tab::Streams, cx);
        }
        match OPEN_FEED.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(FeedOpen::Clips(open)) => browse.open_clips(open, cx),
            Some(FeedOpen::Streams(open)) => browse.open_streams(open, cx),
            None => {}
        }
        if browse.tab == Tab::Live {
            browse.load_live(cx);
        }
        browse
    }

    fn load_categories(&mut self, cx: &mut Context<Self>) {
        let Some((generation, page)) = self.categories.begin() else {
            return;
        };
        let page = page.unwrap_or(1);
        let fetch = rt::spawn(async move { rt::api().subcategories(32, page).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await.map(|r| {
                r.map(|resp| {
                    let next = resp.has_next_page().then_some(page + 1);
                    (resp.data.iter().map(Category::from_top).collect(), next)
                })
            });
            let _ = this.update(cx, |b, cx| {
                b.categories.finish(generation, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_live(&mut self, cx: &mut Context<Self>) {
        let Some((generation, after)) = self.live.begin() else {
            return;
        };
        let query = LivestreamsQuery {
            languages: self
                .live_languages
                .clone()
                .unwrap_or_else(crate::ui::filter_bar::global_languages),
            sort: self.live_sort.api().into(),
            after,
            limit: 48,
            category_id: self.live_category.as_ref().map(|(id, _)| *id),
        };
        let fetch = rt::spawn(async move { rt::api().livestreams(&query).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await.map(|r| {
                r.map(|page| {
                    let next = page.next_cursor().map(str::to_string);
                    (
                        page.livestreams()
                            .iter()
                            .filter_map(Stream::from_item)
                            .collect(),
                        next,
                    )
                })
            });
            let _ = this.update(cx, |b, cx| {
                b.live.finish(generation, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_clips(&mut self, cx: &mut Context<Self>) {
        let Some((generation, cursor)) = self.clips.begin() else {
            return;
        };
        let sort = CLIP_SORTS[self.clip_sort].0;
        let time = CLIP_TIMES[self.clip_time].0;
        let fetch = rt::spawn(async move { rt::api().browse_clips(sort, time, cursor).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await.map(|r| {
                r.map(|resp| {
                    (
                        resp.clips.iter().map(|c| Clip::from_clip(c, "")).collect(),
                        resp.next_cursor.filter(|c| !c.is_empty()),
                    )
                })
            });
            let _ = this.update(cx, |b, cx| {
                b.clips.finish(generation, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab != Tab::Feed {
            self.feed = None;
        } else if self.feed.is_none() {
            let root = self.root.clone();
            let open = self.clip_open.take().unwrap_or_default();
            self.feed = Some(cx.new(|cx| ClipFeed::new(root, open, cx)));
        }
        if tab != Tab::Streams {
            self.streams = None;
        } else if self.streams.is_none() {
            let root = self.root.clone();
            let open = self.stream_open.take().unwrap_or_default();
            self.streams = Some(cx.new(|cx| StreamFeed::new(root, open, cx)));
        }
        match tab {
            Tab::Categories if !self.categories.started => self.load_categories(cx),
            Tab::Live if !self.live.started => {
                if !self.categories.started {
                    self.load_categories(cx);
                }
                self.load_live(cx)
            }
            Tab::Clips if !self.clips.started => self.load_clips(cx),
            _ => {}
        }
        cx.notify();
    }

    fn open_clips(&mut self, open: ClipFeedOpen, cx: &mut Context<Self>) {
        self.feed = None;
        self.clip_open = Some(open);
        self.set_tab(Tab::Feed, cx);
    }

    fn open_streams(&mut self, open: StreamFeedOpen, cx: &mut Context<Self>) {
        self.streams = None;
        self.stream_open = Some(open);
        self.set_tab(Tab::Streams, cx);
    }

    fn reload_live(&mut self, cx: &mut Context<Self>) {
        self.live.reset();
        self.load_live(cx);
    }

    fn reload_clips(&mut self, cx: &mut Context<Self>) {
        self.clips.reset();
        self.load_clips(cx);
    }

    fn categories_tab(&mut self, columns: usize, cx: &mut Context<Self>) -> gpui::Div {
        let mut top = div();
        let recent: Vec<Category> = prefs::get()
            .recent_categories
            .into_iter()
            .filter(|c| !prefs::is_hidden(&c.name))
            .take(columns)
            .map(|c| Category {
                slug: c.slug,
                name: c.name,
                image: c.image,
                ..Default::default()
            })
            .collect();
        if !recent.is_empty() {
            let items = recent
                .iter()
                .enumerate()
                .map(|(i, c)| cards::category_card(("recent", i), c, &self.root, cx))
                .collect();
            top = top
                .child(cards::section("history", t("recent_categories_label")).pt(px(theme::S2)))
                .child(cards::grid(columns, items))
                .child(cards::section("layout-grid", t("all_categories")));
        }
        let shown: Vec<&Category> = self
            .categories
            .items
            .iter()
            .filter(|c| !prefs::is_hidden(&c.name))
            .collect();
        let state = self.categories.state(
            "cats",
            shown.len(),
            ("layout-grid", t("category_not_found")),
        );
        let more = cx.listener(|b, _: &ClickEvent, _, cx| b.load_categories(cx));
        let root = self.root.clone();
        let list = cards::paged(
            state,
            || cards::skeleton_grid("cats-sk", columns, columns * 2, kit::Shape::Category),
            || {
                let items = shown
                    .iter()
                    .enumerate()
                    .map(|(i, c)| cards::category_card(("cat", i), c, &root, cx))
                    .collect();
                cards::grid(columns, items).into_any_element()
            },
            more,
        );
        top.child(list)
    }

    fn live_tab(&mut self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let labels: Vec<SharedString> = Sort::ALL.iter().map(|s| s.label()).collect();
        let current = Sort::ALL
            .iter()
            .position(|s| *s == self.live_sort)
            .unwrap_or(0);
        let sort = crate::ui::filter_bar::segments("sort", &labels, &Sort::ICONS, current, {
            let me = me.clone();
            move |i, _, cx| {
                let _ = me.update(cx, |b, cx| {
                    b.live_sort = Sort::ALL[i];
                    b.reload_live(cx);
                });
            }
        });
        let languages =
            crate::ui::filter_bar::language_picker("browse-lang", self.live_languages.clone(), {
                let me = me.clone();
                move |own, _, cx| {
                    let _ = me.update(cx, |b, cx| {
                        b.live_languages = own;
                        cx.notify();
                    });
                }
            });
        let mut cats: Vec<(i64, String)> = self
            .categories
            .items
            .iter()
            .filter(|c| !prefs::is_hidden(&c.name))
            .take(30)
            .map(|c| (c.id, c.name.clone()))
            .collect();
        if let Some(picked) = &self.live_category {
            if !cats.iter().any(|c| c.0 == picked.0) {
                cats.push(picked.clone());
            }
        }
        let items = cats
            .iter()
            .map(|(id, name)| (id.to_string(), SharedString::from(name.clone())))
            .collect();
        let picked = self.live_category.iter().map(|c| c.0.to_string()).collect();
        let category = crate::ui::filter_bar::picker(
            "browse-cat",
            "gamepad-2",
            t("all_categories"),
            items,
            picked,
            false,
            {
                let cats = cats.clone();
                move |picked, _, cx| {
                    let _ = me.update(cx, |b, cx| {
                        b.live_category = picked
                            .first()
                            .and_then(|id| cats.iter().find(|c| c.0.to_string() == *id).cloned());
                        b.reload_live(cx);
                    });
                }
            },
        );
        let shown = self
            .live
            .items
            .iter()
            .filter(|s| !prefs::is_hidden(&s.category))
            .count();
        let state = self
            .live
            .state("live", shown, ("radio", t("no_streams_filtered")));
        let more = cx.listener(|b, _: &ClickEvent, _, cx| b.load_live(cx));
        let list = cards::paged(
            state,
            || cards::streams_skeleton("live-sk", window),
            || {
                cards::streams("live", &self.live.items, true, window, &self.root, cx)
                    .into_any_element()
            },
            more,
        );
        div()
            .child(
                crate::ui::filter_bar::bar().child(sort).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(theme::S2))
                        .child(category)
                        .child(languages)
                        .child(cards::layout_toggle())
                        .child(
                            kit::button(
                                "live-feed",
                                Some("gallery-vertical-end"),
                                t("stream_feed"),
                            )
                            .on_click(cx.listener(
                                |b, _: &ClickEvent, _, cx| {
                                    let open = StreamFeedOpen {
                                        sort: b.live_sort,
                                        category: b.live_category.clone(),
                                    };
                                    b.open_streams(open, cx);
                                },
                            )),
                        ),
                ),
            )
            .child(list)
    }

    fn clips_tab(&mut self, columns: usize, cx: &mut Context<Self>) -> gpui::Div {
        let feed =
            clip_feed_button("clips-feed").on_click(cx.listener(|b, _: &ClickEvent, _, cx| {
                let open = ClipFeedOpen {
                    scope: crate::player::clip_feed::ClipScope::All,
                    sort: b.clip_sort,
                    time: b.clip_time,
                };
                b.open_clips(open, cx);
            }));
        let filters = clip_filters(
            self.clip_sort,
            self.clip_time,
            cx,
            |b: &mut Self, sort, time, cx| {
                b.clip_sort = sort;
                b.clip_time = time;
                b.reload_clips(cx);
            },
        )
        .child(feed);
        let shown: Vec<&Clip> = self
            .clips
            .items
            .iter()
            .filter(|c| !prefs::is_hidden(&c.category))
            .collect();
        let state = self
            .clips
            .state("clips", shown.len(), ("scissors", t("no_clips_range")));
        let more = cx.listener(|b, _: &ClickEvent, _, cx| b.load_clips(cx));
        let root = self.root.clone();
        let list = cards::paged(
            state,
            || cards::skeleton_grid("clips-sk", columns, columns * 2, kit::Shape::Clip),
            || {
                let items = shown
                    .iter()
                    .enumerate()
                    .map(|(i, c)| cards::clip_card(("clip", i), c, true, &root, cx))
                    .collect();
                cards::grid(columns, items).into_any_element()
            },
            more,
        );
        div().child(filters).child(list)
    }
}

/// Sort and time-range controls over a clip list; `apply` gets indices into [`CLIP_SORTS`] / [`CLIP_TIMES`].
pub fn clip_filters<V: 'static>(
    sort: usize,
    time: usize,
    cx: &mut Context<V>,
    apply: impl Fn(&mut V, usize, usize, &mut Context<V>) + Clone + 'static,
) -> gpui::Div {
    let me = cx.entity().downgrade();
    let labels: Vec<SharedString> = CLIP_SORTS.iter().map(|s| t(s.1)).collect();
    let sort_bar = crate::ui::filter_bar::segments("csort", &labels, &CLIP_SORT_ICONS, sort, {
        let me = me.clone();
        let apply = apply.clone();
        move |i, _, cx| {
            let _ = me.update(cx, |v, cx| apply(v, i, time, cx));
        }
    });
    let labels: Vec<SharedString> = CLIP_TIMES.iter().map(|s| t(s.1)).collect();
    let time_bar = crate::ui::filter_bar::segments("ctime", &labels, &[], time, move |i, _, cx| {
        let _ = me.update(cx, |v, cx| apply(v, sort, i, cx));
    });
    // A child added after (the feed button) sits beside the range.
    crate::ui::filter_bar::bar()
        .justify_start()
        .child(sort_bar)
        .child(div().flex_1())
        .child(time_bar)
}

pub fn clip_feed_button(id: &'static str) -> gpui::Stateful<gpui::Div> {
    kit::button(id, Some("list-video"), t("clip_feed"))
}

/// A page's segmented tab strip; `tabs` holds (value, i18n key, icon).
pub fn tabs<V: 'static, T: Copy + PartialEq + 'static>(
    tabs: &[(T, &'static str, &'static str)],
    current: T,
    cx: &mut Context<V>,
    pick: impl Fn(&mut V, T, &mut Context<V>) + Clone + 'static,
) -> gpui::Div {
    let me = cx.entity().downgrade();
    let mut track = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(4.))
        .rounded_full()
        .bg(theme::field())
        .border_1()
        .border_color(theme::edge());
    for (i, (value, key, icon)) in tabs.iter().copied().enumerate() {
        let active = value == current;
        let me = me.clone();
        let pick = pick.clone();
        track = track.child(
            div()
                .id(("tab", i))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .h(px(34.))
                .px(px(16.))
                .rounded_full()
                .border_1()
                .text_sm()
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme::glass_fill_hover())
                        .border_color(theme::edge_strong())
                        .text_color(theme::text())
                        .shadow(vec![gpui::BoxShadow {
                            color: theme::alpha(0x000000, 0.3),
                            offset: gpui::point(px(0.), px(2.)),
                            blur_radius: px(12.),
                            spread_radius: px(-2.),
                        }])
                        .child(theme::rim(17.))
                })
                .when(!active, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(theme::muted())
                        .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                })
                .child(ui::icon(icon, 16.).text_color(if active {
                    theme::accent()
                } else {
                    theme::muted()
                }))
                .child(t(key))
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| pick(v, value, cx));
                }),
        );
    }
    div().flex().mb(px(theme::S4)).child(track)
}

impl Browse {
    fn load_next(&mut self, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Categories
                if self.categories.next.is_some() && self.categories.error.is_none() =>
            {
                self.load_categories(cx)
            }
            Tab::Live if self.live.next.is_some() && self.live.error.is_none() => {
                self.load_live(cx)
            }
            Tab::Clips if self.clips.next.is_some() && self.clips.error.is_none() => {
                self.load_clips(cx)
            }
            _ => {}
        }
    }

    fn close_dialog(&mut self, cx: &mut Context<Self>) {
        self.managing_hidden = false;
        cx.notify();
    }

    fn hidden_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hidden = prefs::get().hidden_categories;
        let mut list = div().flex().flex_col().gap(px(theme::S1));
        if hidden.is_empty() {
            list = list
                .child(kit::empty("eye", t("blocked_categories_empty"), None).py(px(theme::S6)));
        }
        for (i, name) in hidden.iter().enumerate() {
            let name_c = name.clone();
            list = list.child(
                theme::glass_card_r(theme::R_MD)
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .pl(px(theme::S3))
                    .pr(px(6.))
                    .py(px(6.))
                    .child(ui::icon("eye-off", 16.).text_color(theme::dim()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name.clone()),
                    )
                    .child(
                        kit::button(("unhide", i), Some("eye"), t("show_again")).on_click(
                            cx.listener(move |_, _: &ClickEvent, _, cx| {
                                prefs::unhide_category(&name_c);
                                cx.refresh_windows();
                            }),
                        ),
                    ),
            );
        }
        let close = || {
            cx.listener(
                |b: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    b.close_dialog(cx)
                },
            )
        };
        let dialog =
            theme::float_pane_r(theme::R_PANEL)
                .id("hidden-dialog")
                .w(px(480.))
                .max_h(px(560.))
                .overflow_y_scroll()
                .p(px(theme::S6))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(theme::S3))
                        .pb(px(theme::S4))
                        .child(crate::ui::widgets::icon_tile("eye-off", 40., theme::accent()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(t("manage_hidden_categories")),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme::muted())
                                        .child(t("hidden_categories_desc")),
                                ),
                        )
                        .child(kit::icon_button("hidden-x", "x", t("close")).on_click(close())),
                )
                .child(list)
                .child(div().flex().justify_end().pt(px(theme::S4)).child(
                    kit::primary("hidden-done", Some("check"), t("close")).on_click(close()),
                ));
        deferred(
            div()
                .id("hidden-backdrop")
                .track_focus(&self.dialog_focus)
                .on_key_down(cx.listener(|b: &mut Self, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" {
                        b.close_dialog(cx);
                    }
                }))
                .absolute()
                .inset_0()
                .occlude()
                .on_click(close())
                .child(theme::veil())
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::ui::widgets::pop_in("hidden-dialog-in", dialog)),
                ),
        )
        .with_priority(2)
    }
}

impl Render for Browse {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page or global languages changed: refetch the live list.
        let languages = self
            .live_languages
            .clone()
            .unwrap_or_else(crate::ui::filter_bar::global_languages);
        if languages != self.live_fetched_languages {
            self.live_fetched_languages = languages;
            self.reload_live(cx);
        }
        let tabs = tabs(&TABS, self.tab, cx, |b: &mut Self, tab, cx| {
            b.set_tab(tab, cx)
        });
        if !matches!(self.tab, Tab::Feed | Tab::Streams) {
            // The feeds show their stream behind the page; the lists show the aurora.
            crate::ui::backdrop::set_image(None, cx);
        }
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .pb(px(theme::S4))
            .child(crate::ui::widgets::page_header("compass", t("nav_browse"), None).pb_0())
            .child(
                kit::button("manage-hidden", Some("eye-off"), t("hidden_categories")).on_click(
                    cx.listener(|b, _: &ClickEvent, window, cx| {
                        b.managing_hidden = true;
                        window.focus(&b.dialog_focus);
                        cx.notify();
                    }),
                ),
            );
        let page = if matches!(self.tab, Tab::Feed | Tab::Streams) {
            let feed = self
                .feed
                .clone()
                .map(gpui::AnyView::from)
                .or(self.streams.clone().map(gpui::AnyView::from));
            div()
                .id("browse")
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(theme::S6))
                        .pt(px(theme::S6))
                        .child(header)
                        .child(tabs.mb_0()),
                )
                .child(div().flex_1().min_h_0().children(feed))
                .into_any_element()
        } else {
            if cards::near_bottom(&self.scroll) {
                cx.defer_in(window, |b, _, cx| b.load_next(cx));
            }
            let body = match self.tab {
                Tab::Categories => self.categories_tab(cards::columns(window, 170.), cx),
                Tab::Live => self.live_tab(window, cx),
                _ => self.clips_tab(cards::columns(window, 280.), cx),
            };
            let page = div()
                .id("browse")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .px(px(theme::S6))
                .pt(px(theme::S6))
                .pb(px(theme::S8))
                .child(header)
                .child(tabs)
                .child(body);
            crate::ui::kit::scroll_page(&self.scroll, page).into_any_element()
        };
        div()
            .relative()
            .size_full()
            .child(page)
            .when(self.managing_hidden, |d| d.child(self.hidden_dialog(cx)))
    }
}
