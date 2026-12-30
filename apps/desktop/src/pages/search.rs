//! Search: the top bar box (live dropdown, recent searches while empty) and the results page.

use crate::ui::cards::{self, Category};
use crate::system::i18n::{self, t, tf};
use crate::system::prefs::{self, HistoryItem};
use crate::root::{Root, Route, go};
use crate::{ui::kit, system::rt, ui::theme, ui};
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FontWeight, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Task, WeakEntity, Window, deferred,
    div, prelude::*, px, relative,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState};
use kciktv_core::models::SearchResultItem;
use std::time::Duration;

const DEBOUNCE: Duration = Duration::from_millis(300);

/// Channel pictures by slug: search hits carry none, so they are looked up once per session.
static AVATARS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, Option<String>>>,
> = std::sync::LazyLock::new(Default::default);

/// Concurrent channel picture lookups.
static AVATAR_TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

/// `slug`'s picture if known; else Kick's default for `username` while it's fetched (windows redraw when it lands).
fn channel_avatar(slug: &str, username: &str, fetch: bool, cx: &mut App) -> String {
    let fallback = || kciktv_core::format::default_avatar_url(username);
    {
        let mut map = AVATARS.lock().unwrap();
        match map.get(slug) {
            Some(Some(url)) => return url.clone(),
            Some(None) => return fallback(),
            None if !fetch => return fallback(),
            None => {
                map.insert(slug.to_string(), None);
            }
        }
    }
    let owned = slug.to_string();
    let fetch = rt::spawn(async move {
        // A few at a time: a page of hits is a burst of channel calls, and Kick limits bursts.
        let _turn = AVATAR_TURNS.acquire().await.ok()?;
        let api = rt::api();
        match api.channel(&owned).await {
            Ok(d) => Some(d.effective_profile_pic_url()),
            // Refused (region-blocked channel): the user's public profile still has the picture.
            Err(_) => api.user_profile_pic(&owned).await.ok().flatten(),
        }
    });
    let slug = slug.to_string();
    cx.spawn(async move |cx| {
        if let Some(Some(url)) = fetch.await {
            AVATARS.lock().unwrap().insert(slug, Some(url));
            let _ = cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
    fallback()
}

fn search(
    query: String,
) -> impl std::future::Future<Output = Option<kciktv_core::Result<Vec<SearchResultItem>>>> {
    rt::spawn(async move { rt::api().search_items(&query).await })
}

fn drop_header(icon: &str, text: SharedString) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(theme::S3))
        .pt(px(theme::S2))
        .pb(px(theme::S1))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::dim())
        .child(ui::icon(icon, 12.).text_color(theme::dim()))
        .child(text.to_uppercase())
}

fn small_art(url: &str, w: f32, cx: &mut App) -> gpui::Div {
    let mut art = div()
        .w(px(w))
        .h(px(w * 4. / 3.))
        .flex_none()
        .rounded(px(5.))
        .overflow_hidden()
        .bg(theme::skeleton())
        .border_1()
        .border_color(theme::edge());
    if let Some(image) = crate::ui::images::get(url, cx) {
        art = art.child(
            gpui::img(image)
                .size_full()
                .object_fit(gpui::ObjectFit::Cover),
        );
    }
    art
}

/// A key cap (`Enter`).
fn kbd(text: &str) -> gpui::Div {
    div()
        .px(px(7.))
        .py(px(1.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme::edge_strong())
        .bg(theme::glass_fill())
        .text_xs()
        .text_color(theme::muted())
        .child(text.to_string())
}

/// A round glass well holding an icon (search history, "see all").
fn icon_disc(icon: &str, accent: bool) -> gpui::Div {
    let tint = if accent {
        theme::accent()
    } else {
        theme::muted()
    };
    div()
        .size(px(32.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .when(accent, |d| {
            d.bg(theme::selected())
                .border_color(theme::alpha(theme::accent_hex(), 0.35))
        })
        .when(!accent, |d| {
            d.bg(theme::glass_fill()).border_color(theme::edge())
        })
        .child(ui::icon(icon, 14.).text_color(tint))
}

pub struct SearchBox {
    root: WeakEntity<Root>,
    input: Entity<InputState>,
    _subscription: Subscription,
    /// The query the results are for.
    query: String,
    results: Vec<SearchResultItem>,
    searching: bool,
    error: Option<String>,
    open: bool,
    pending: Option<Task<()>>,
    /// The language the placeholder is in ([`i18n::generation`]).
    lang_generation: u64,
}

impl SearchBox {
    pub fn new(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("search_placeholder")));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.changed(input.read(cx).value().to_string(), cx),
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                // Focused: results, or the history while the box is empty.
                InputEvent::Focus => {
                    this.open = true;
                    cx.notify();
                }
                InputEvent::Blur => {}
            },
        );
        SearchBox {
            root,
            input,
            _subscription: subscription,
            query: String::new(),
            results: Vec::new(),
            searching: false,
            error: None,
            open: false,
            pending: None,
            lang_generation: i18n::generation(),
        }
    }

    /// Puts the cursor in the field (Ctrl+K or / from anywhere).
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn changed(&mut self, text: String, cx: &mut Context<Self>) {
        let query = text.trim().to_string();
        if query == self.query {
            return;
        }
        self.query = query.clone();
        if query.is_empty() {
            self.pending = None;
            self.results.clear();
            self.searching = false;
            cx.notify();
            return;
        }
        self.open = true;
        self.searching = true;
        self.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let result = search(query.clone()).await;
            let _ = this.update(cx, |this, cx| {
                if this.query != query {
                    return;
                }
                this.searching = false;
                match result {
                    Some(Ok(items)) => {
                        this.error = None;
                        this.results = items;
                    }
                    Some(Err(e)) => this.error = Some(e.to_string()),
                    None => {}
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().trim().to_string();
        if query.is_empty() {
            return;
        }
        self.close(cx);
        window.blur();
        prefs::add_history(HistoryItem::Query {
            text: query.clone(),
        });
        go(&self.root, Route::Search { query }, cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }

    fn pick(
        &mut self,
        route: Route,
        record: Option<HistoryItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(item) = record {
            prefs::add_history(item);
        }
        self.close(cx);
        window.blur();
        go(&self.root, route, cx);
    }

    fn row(
        &self,
        id: impl Into<ElementId>,
        route: Route,
        record: Option<HistoryItem>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .mx(px(6.))
            .px(px(theme::S2))
            .py(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()).border_color(theme::edge()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.pick(route.clone(), record.clone(), window, cx)
            }))
    }

    fn dropdown(&self, cx: &mut Context<Self>) -> AnyElement {
        let list = div()
            .id("search-dropdown")
            .flex()
            .flex_col()
            .w_full()
            .max_h(px(520.))
            .overflow_y_scroll()
            .py(px(6.))
            .occlude();
        if self.query.is_empty() {
            return self.history(list, cx);
        }
        let mut list = list;
        let channels: Vec<_> = self
            .results
            .iter()
            .filter(|r| matches!(r, SearchResultItem::Channel { .. }))
            .take(6)
            .collect();
        let categories: Vec<_> = self
            .results
            .iter()
            .filter(
                |r| matches!(r, SearchResultItem::Category { name, .. } if !prefs::is_hidden(name)),
            )
            .take(4)
            .collect();
        if self.searching && self.results.is_empty() {
            // Skeleton rows shaped like the coming results.
            list = list.child(drop_header("users", t("sidebar_channels")));
            for i in 0..3usize {
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S3))
                        .px(px(14.))
                        .py(px(6.))
                        .child(kit::skeleton_raised(("dd-sk-av", i), px(32.), px(32.), 16.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(kit::skeleton_raised(("dd-sk-a", i), px(140.), px(11.), 4.))
                                .child(kit::skeleton_raised(("dd-sk-b", i), px(80.), px(9.), 4.)),
                        ),
                );
            }
        }
        if !channels.is_empty() {
            list = list.child(drop_header("users", t("sidebar_channels")));
            for (i, item) in channels.into_iter().enumerate() {
                if let SearchResultItem::Channel {
                    slug,
                    username,
                    is_live,
                    verified,
                    followers_count,
                    profile_pic,
                    ..
                } = item
                {
                    // Only the first few are looked up; the rest use what's already known.
                    let pic = profile_pic
                        .clone()
                        .filter(|p| !p.is_empty())
                        .unwrap_or_else(|| channel_avatar(slug, username, i < 4, cx));
                    let record = HistoryItem::Channel {
                        slug: slug.clone(),
                        name: username.clone(),
                        avatar: pic.clone(),
                    };
                    let row = self.row(
                        ("sr-ch", i),
                        Route::Channel { slug: slug.clone() },
                        Some(record),
                        cx,
                    );
                    list = list.child(
                        row.child(kit::avatar(&pic, 32., *is_live, cx))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        kit::name_line(username.clone(), *verified, 14., cx)
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::dim())
                                            .child(cards::followers(*followers_count)),
                                    ),
                            )
                            .when(*is_live, |d| d.child(kit::live_pill())),
                    );
                }
            }
        }
        if !categories.is_empty() {
            list = list.child(drop_header("layout-grid", t("tab_categories")));
            for (i, item) in categories.into_iter().enumerate() {
                if let SearchResultItem::Category {
                    slug,
                    name,
                    image_url,
                    parent,
                    ..
                } = item
                {
                    let record = HistoryItem::Category {
                        slug: slug.clone(),
                        name: name.clone(),
                        image: image_url.clone().unwrap_or_default(),
                    };
                    let row = self.row(
                        ("sr-cat", i),
                        Route::Category { slug: slug.clone() },
                        Some(record),
                        cx,
                    );
                    list = list.child(
                        row.child(div().w(px(32.)).flex().justify_center().child(small_art(
                            image_url.as_deref().unwrap_or_default(),
                            24.,
                            cx,
                        )))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(name.clone()),
                                )
                                .when_some(parent.clone(), |d, p| {
                                    d.child(div().text_xs().text_color(theme::dim()).child(p))
                                }),
                        ),
                    );
                }
            }
        }
        if let Some(e) = &self.error {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .px(px(14.))
                    .py(px(theme::S3))
                    .text_sm()
                    .text_color(theme::muted())
                    .child(ui::icon("triangle-alert", 16.).text_color(theme::warning()))
                    .child(cards::failed(&t("search_failed"), e)),
            );
        } else if !self.searching && self.results.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .px(px(14.))
                    .py(px(theme::S3))
                    .text_sm()
                    .text_color(theme::muted())
                    .child(ui::icon("search-x", 16.).text_color(theme::dim()))
                    .child(t("no_results_found")),
            );
        }
        let query = self.query.clone();
        let all = self.row(
            ("sr-all", 0usize),
            Route::Search {
                query: query.clone(),
            },
            Some(HistoryItem::Query {
                text: query.clone(),
            }),
            cx,
        );
        list = list
            .child(
                div()
                    .h(px(1.))
                    .mx(px(theme::S3))
                    .my(px(6.))
                    .bg(theme::edge()),
            )
            .child(
                all.text_sm()
                    .child(icon_disc("search", true))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme::accent())
                            .child(tf("search_see_all", &[&query])),
                    )
                    .when(self.searching, |d| d.child(ui::spinner("dd-spin", 14.)))
                    .child(kbd("Enter")),
            );
        list.into_any_element()
    }

    /// Recent searches, channels and categories while the box is empty, with remove and Clear all.
    fn history(&self, mut list: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> AnyElement {
        let items = prefs::get().search_history;
        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pr(px(theme::S3))
                .child(drop_header("history", t("recent_searches")))
                .child(
                    div()
                        .id("history-clear")
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_xs()
                        .text_color(theme::muted())
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme::danger()))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            prefs::clear_history();
                            this.close(cx);
                        }))
                        .child(ui::icon("trash-2", 12.).text_color(theme::muted()))
                        .child(t("clear_all")),
                ),
        );
        for (i, item) in items.into_iter().enumerate() {
            let (icon, label, sub): (AnyElement, String, SharedString) = match &item {
                HistoryItem::Query { text } => (
                    icon_disc("search", false).into_any_element(),
                    text.clone(),
                    t("search"),
                ),
                HistoryItem::Channel { name, avatar, .. } => (
                    kit::avatar(avatar, 28., false, cx).into_any_element(),
                    name.clone(),
                    t("channel"),
                ),
                HistoryItem::Category { name, image, .. } => (
                    div()
                        .w(px(32.))
                        .flex()
                        .justify_center()
                        .child(small_art(image, 24., cx))
                        .into_any_element(),
                    name.clone(),
                    t("category"),
                ),
            };
            let picked = item.clone();
            list = list.child(
                div()
                    .id(("history", i))
                    .group("history-row")
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .mx(px(6.))
                    .px(px(theme::S2))
                    .py(px(5.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()).border_color(theme::edge()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_history(picked.clone(), window, cx)
                    }))
                    .child(icon)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(label),
                            )
                            .child(div().text_xs().text_color(theme::dim()).child(sub)),
                    )
                    .child(
                        div()
                            .id(("history-remove", i))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .opacity(0.)
                            .group_hover("history-row", |s| s.opacity(1.))
                            .hover(|s| s.bg(theme::pressed()))
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                prefs::remove_history(i);
                                cx.notify();
                            }))
                            .child(ui::icon("x", 14.).text_color(theme::muted())),
                    ),
            );
        }
        list.into_any_element()
    }

    fn open_history(&mut self, item: HistoryItem, window: &mut Window, cx: &mut Context<Self>) {
        match item.clone() {
            HistoryItem::Query { text } => {
                self.input
                    .update(cx, |state, cx| state.set_value(text.clone(), window, cx));
                self.pick(Route::Search { query: text }, Some(item), window, cx);
            }
            HistoryItem::Channel { slug, .. } => {
                self.pick(Route::Channel { slug }, Some(item), window, cx)
            }
            HistoryItem::Category { slug, .. } => {
                self.pick(Route::Category { slug }, Some(item), window, cx)
            }
        }
    }
}

impl SearchBox {
    /// The field: search icon, text, a clear button while there's text; an accent ring while focused.
    fn field(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui::Focusable as _;
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let has_text = !self.input.read(cx).value().is_empty();
        div()
            .id("search-field")
            // Over the title bar's drag area: without this Windows takes the clear button's press as a title
            // bar click.
            .occlude()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .h(px(38.))
            .pl(px(14.))
            .pr(px(6.))
            .rounded_full()
            .bg(if focused {
                theme::glass_fill_hover()
            } else {
                theme::glass_fill()
            })
            .border_1()
            .border_color(if focused {
                theme::alpha(theme::accent_hex(), 0.7)
            } else {
                theme::edge_strong()
            })
            .when(focused, |d| {
                d.shadow(vec![gpui::BoxShadow {
                    color: theme::alpha(0x000000, 0.3),
                    offset: gpui::point(px(0.), px(0.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                }])
            })
            .when(!focused, |d| {
                d.hover(|d| {
                    d.bg(theme::glass_fill_hover())
                        .border_color(theme::ink(0.2))
                })
            })
            .child(ui::icon("search", 16.).flex_none().text_color(if focused {
                theme::text()
            } else {
                theme::muted()
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.input).appearance(false)),
            )
            .when(has_text, |d| {
                d.child(
                    div()
                        .id("search-clear")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(26.))
                        .rounded_full()
                        .cursor_pointer()
                        .text_color(theme::muted())
                        .hover(|d| d.bg(theme::hover()).text_color(theme::text()))
                        .child(ui::icon("x", 14.))
                        .tooltip(|window, cx| {
                            gpui_component::tooltip::Tooltip::new(t("chat_clear")).build(window, cx)
                        })
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.input.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                                state.focus(window, cx);
                            });
                            this.changed(String::new(), cx);
                        })),
                )
            })
    }
}

impl Render for SearchBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.lang_generation != i18n::generation() {
            self.lang_generation = i18n::generation();
            self.input.update(cx, |state, cx| {
                state.set_placeholder(t("search_placeholder"), window, cx)
            });
        }
        let mut field = div()
            .id("search-box")
            .relative()
            .w_full()
            .on_action(cx.listener(|this, _: &Escape, _, cx| this.close(cx)))
            .child(
                div()
                    // Clicking the field again brings the results back.
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if !this.query.is_empty() && !this.open {
                                this.open = true;
                                cx.notify();
                            }
                        }),
                    )
                    .child(self.field(window, cx)),
            );
        if self.open && (!self.query.is_empty() || !prefs::get().search_history.is_empty()) {
            field = field.child(
                div()
                    .absolute()
                    .top(px(42.))
                    .left_0()
                    .w_full()
                    // Thick glass: the page under the dropdown blurs away.
                    .child(
                        deferred(ui::fade_in(
                            "search-dropdown-in",
                            theme::menu_pane().occlude().child(self.dropdown(cx)),
                        ))
                        .with_priority(1),
                    )
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close(cx))),
            );
        }
        field
    }
}

pub struct SearchPage {
    root: WeakEntity<Root>,
    query: String,
    results: Option<Result<Vec<SearchResultItem>, String>>,
    scroll: gpui::ScrollHandle,
}

impl SearchPage {
    pub fn new(
        query: String,
        root: WeakEntity<Root>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut page = SearchPage {
            root,
            query,
            results: None,
            scroll: gpui::ScrollHandle::new(),
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.results = None;
        let fetch = search(self.query.clone());
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.results = Some(match result {
                    Some(Ok(items)) => Ok(items),
                    Some(Err(e)) => Err(e.to_string()),
                    None => Err("cancelled".into()),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn channel_row(&self, i: usize, item: &SearchResultItem, cx: &mut Context<Self>) -> AnyElement {
        let SearchResultItem::Channel {
            slug,
            username,
            is_live,
            verified,
            followers_count,
            profile_pic,
            ..
        } = item
        else {
            return div().into_any_element();
        };
        let pic = profile_pic
            .clone()
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| channel_avatar(slug, username, true, cx));
        let root = self.root.clone();
        let channel = Route::Channel { slug: slug.clone() };
        let mut row = theme::glass_card_r(cards::CARD_R)
            .id(("channel", i))
            .group("channel-row")
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .p(px(theme::S3))
            .pr(px(theme::S4))
            .cursor_pointer()
            .hover(theme::lift)
            .on_click({
                let record = HistoryItem::Channel {
                    slug: slug.clone(),
                    name: username.clone(),
                    avatar: pic.clone(),
                };
                move |_, _, cx| {
                    prefs::add_history(record.clone());
                    go(&root, channel.clone(), cx)
                }
            })
            .child(kit::avatar(&pic, 48., *is_live, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .min_w_0()
                    .flex_1()
                    .child(
                        kit::name_line(username.clone(), *verified, 16., cx)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .group_hover("channel-row", |s| s.text_color(theme::accent())),
                    )
                    .child(kit::meta("heart", cards::followers(*followers_count)).text_xs()),
            );
        if *is_live {
            let root = self.root.clone();
            let watch = Route::Watch { slug: slug.clone() };
            row = row.child(kit::live_pill()).child(
                kit::button(("watch", i), Some("play"), t("featured_watch_now_cta")).on_click(
                    move |_, _, cx| {
                        cx.stop_propagation();
                        go(&root, watch.clone(), cx);
                    },
                ),
            );
        }
        row.into_any_element()
    }

    fn skeleton(window: &Window) -> gpui::Div {
        let columns = cards::columns(window, 420.);
        let rows = (0..columns * 2usize)
            .map(|i| {
                theme::glass_card_r(cards::CARD_R)
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .p(px(theme::S3))
                    .child(ui::skeleton(("sp-sk-av", i), px(52.), px(52.), 26.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .flex_1()
                            .child(ui::skeleton(("sp-sk-a", i), relative(0.5), px(14.), 4.))
                            .child(ui::skeleton(("sp-sk-b", i), relative(0.3), px(10.), 4.)),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .child(cards::section("users", t("sidebar_channels")).pt_0())
            .child(cards::grid(columns, rows))
            .child(cards::section("layout-grid", t("tab_categories")))
            .child(cards::skeleton_grid(
                "sp-sk-cats",
                cards::columns(window, 170.),
                cards::columns(window, 170.),
                kit::Shape::Category,
            ))
    }
}

impl Render for SearchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page(window, cx);
        crate::ui::kit::scroll_page(&self.scroll, page)
    }
}

impl SearchPage {
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title =
            crate::ui::widgets::page_header("search", tf("search_results_for", &[&self.query]), None)
                .pb(px(theme::S2));
        let page = div()
            .id("search-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(theme::S6))
            .pt(px(theme::S6))
            .pb(px(theme::S8))
            .child(title);
        let items = match &self.results {
            None => return page.child(Self::skeleton(window)),
            Some(Err(e)) => {
                let e = e.clone();
                return page.child(cards::state_panel(kit::error(
                    "retry",
                    t("search_failed"),
                    &e,
                    cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)),
                )));
            }
            Some(Ok(items)) => items.clone(),
        };
        if items.is_empty() {
            return page.child(cards::state_panel(kit::empty(
                "search-x",
                t("search_nothing"),
                Some(t("no_results_found")),
            )));
        }
        let mut channels: Vec<&SearchResultItem> = items
            .iter()
            .filter(|r| matches!(r, SearchResultItem::Channel { .. }))
            .collect();
        // Live channels first, then by followers (stable, so search order breaks ties).
        channels.sort_by_key(|r| match r {
            SearchResultItem::Channel {
                is_live,
                followers_count,
                ..
            } => (!is_live, -followers_count),
            _ => (true, 0),
        });
        let categories: Vec<Category> = items
            .iter()
            .filter_map(|r| match r {
                SearchResultItem::Category { name, .. } if prefs::is_hidden(name) => None,
                SearchResultItem::Category {
                    slug,
                    name,
                    image_url,
                    ..
                } => Some(Category {
                    slug: slug.clone(),
                    name: name.clone(),
                    image: image_url.clone().unwrap_or_default(),
                    ..Default::default()
                }),
                _ => None,
            })
            .collect();
        let tags: Vec<String> = items
            .iter()
            .filter_map(|r| {
                if let SearchResultItem::Tag { label, .. } = r {
                    Some(label.clone())
                } else {
                    None
                }
            })
            .collect();
        let mut body = div();
        if !channels.is_empty() {
            let rows = channels
                .iter()
                .enumerate()
                .map(|(i, c)| self.channel_row(i, c, cx))
                .collect();
            body = body
                .child(cards::section("users", t("sidebar_channels")).pt(px(theme::S4)))
                .child(cards::grid(cards::columns(window, 420.), rows));
        }
        if !categories.is_empty() {
            let columns = cards::columns(window, 170.);
            let items = categories
                .iter()
                .enumerate()
                .map(|(i, c)| cards::category_card(("cat", i), c, &self.root, cx))
                .collect();
            body = body
                .child(cards::section("layout-grid", t("tab_categories")))
                .child(cards::grid(columns, items));
        }
        if !tags.is_empty() {
            let mut row = div().flex().flex_wrap().gap(px(theme::S2));
            for tag in tags {
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(32.))
                        .px(px(12.))
                        .rounded_full()
                        .bg(theme::glass_fill())
                        .border_1()
                        .border_color(theme::edge())
                        .text_sm()
                        .child(ui::icon("hash", 14.).text_color(theme::dim()))
                        .child(tag),
                );
            }
            body = body.child(cards::section("tag", t("tags"))).child(row);
        }
        page.child(kit::rise_in("search-results", body))
    }
}
