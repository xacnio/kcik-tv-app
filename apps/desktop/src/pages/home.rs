//! Home: a rotating hero of featured streams, followed channels live now, top categories, today's
//! clips and the live directory with sort and language filters.

use crate::ui::cards::{self, Category, Clip, ListState, Stream};
use crate::system::i18n::t;
use crate::player::preview::{self, ChatView, Preview};
use crate::root::{Root, Route, go};
use crate::{ui::kit, system::prefs, system::rt, account::session, pages::settings, ui::theme, ui};
use gpui::AnimationExt as _;
use gpui::{
    AnyView, ClickEvent, Context, Entity, FontWeight, IntoElement, ObjectFit, ParentElement,
    Pixels, Render, SharedString, StyleRefinement, Styled, Task, WeakEntity, Window, canvas, div,
    img, prelude::*, px, relative,
};
use kciktv_core::api::{LivestreamsQuery, clip_sort, sort};
use kciktv_core::models::ChannelItem;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const HERO_COUNT: usize = 5;
const HERO_SECONDS: u64 = 8;
/// A slide whose preview plays stays this long after its first frame.
const PREVIEW_SECONDS: Duration = Duration::from_secs(12);
/// The hero's corner radius, and the gap between its picture and its chat.
const HERO_R: f32 = 16.;
const HERO_GAP: f32 = 10.;
const HERO_MAX_H: f32 = 560.;
/// Requested slide picture width (the hero is at most ~1000 px wide at 560 px tall).
const HERO_PICTURE_W: u32 = 1280;

/// The smallest `srcset` entry at least `width` wide (by its `w` descriptor).
fn at_least(image: &kciktv_core::models::common::ImageInfo, width: u32) -> Option<String> {
    image
        .srcset
        .as_deref()?
        .split(',')
        .filter_map(|entry| {
            let mut parts = entry.split_whitespace();
            let url = parts.next()?;
            let w = parts.next()?.strip_suffix('w')?.parse::<u32>().ok()?;
            Some((w, url))
        })
        .filter(|(w, _)| *w >= width)
        .min_by_key(|(w, _)| *w)
        .map(|(_, url)| url.to_string())
}
/// The chat beside the picture: its width, and the page width from which it shows.
const HERO_CHAT_W: f32 = 340.;
const HERO_CHAT_FROM: f32 = 900.;
const HERO_CHAT_SLIDE: Duration = Duration::from_millis(320);
/// The hero's preview starts after this long on a slide.
const PREVIEW_DWELL: Duration = Duration::from_millis(900);
/// How many top categories get their own row of live streams (as on Android).
const CATEGORY_SECTIONS: usize = 5;
/// Category rows start this long after the top categories arrive (or on scroll), so the first screen loads first.
const SECTIONS_DELAY: Duration = Duration::from_millis(1500);

struct CategorySection {
    category: Category,
    streams: Option<Vec<Stream>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    ViewersDesc,
    ViewersAsc,
    Recommended,
}

impl Sort {
    pub const ALL: [Sort; 3] = [Sort::ViewersDesc, Sort::ViewersAsc, Sort::Recommended];
    pub const ICONS: [&'static str; 3] = ["sort-descending", "sort-ascending", "sparkles"];
    pub fn api(self) -> &'static str {
        match self {
            Sort::ViewersDesc => sort::VIEWERS_DESC,
            Sort::ViewersAsc => sort::VIEWERS_ASC,
            Sort::Recommended => sort::FEATURED,
        }
    }
    pub fn label(self) -> SharedString {
        t(match self {
            Sort::ViewersDesc => "sort_title_viewers_desc",
            Sort::ViewersAsc => "sort_title_viewers_asc",
            Sort::Recommended => "sort_title_featured",
        })
    }
}

pub struct Home {
    root: WeakEntity<Root>,
    hero: Vec<Stream>,
    hero_index: usize,
    /// Direction of the last slide change (1 forward, -1 back); the picture slides in from that side.
    hero_dir: f32,
    hero_chat_closed: bool,
    /// When the chat was last opened or closed, for its slide animation.
    hero_chat_moved: Option<std::time::Instant>,
    /// The hero's request came back (with or without streams).
    hero_done: bool,
    _hero_timer: Task<()>,
    /// The featured slide's muted live preview and its chat.
    preview: Entity<Preview>,
    /// Drawn cached; redrawn per message.
    hero_chat: Entity<ChatView>,
    hero_hovered: bool,
    slide_since: std::time::Instant,
    categories: Vec<Category>,
    categories_error: Option<String>,
    live: Vec<Stream>,
    after: Option<String>,
    loading: bool,
    error: Option<String>,
    sort: Sort,
    /// `None` follows the global language choice.
    languages: Option<Vec<String>>,
    /// The languages the hero and directory were fetched for; a change refetches them.
    fetched_languages: Vec<String>,
    /// Bumped when the filters change, so a late page from before is dropped.
    generation: u64,
    /// Followed channels live now, and the token they were loaded with.
    stories: Vec<ChannelItem>,
    stories_token: Option<Option<String>>,
    clips: Vec<Clip>,
    clips_done: bool,
    /// The top categories' rows, fetched one after another once started.
    sections: Vec<CategorySection>,
    sections_started: bool,
    /// Bumped when the sections start over, so older answers are dropped.
    sections_generation: u64,
    scroll: gpui::ScrollHandle,
    /// Everything below the hero as a cached view, so a playing preview's per-frame redraws don't rebuild the
    /// grids. Made on the first draw, since it observes Home.
    body: Option<Entity<HomeBody>>,
    /// The body's last laid-out height; a cached view's size can't follow its content by itself.
    body_height: Rc<Cell<Pixels>>,
    /// A refresh is running; what's shown stays until the new answers come.
    refreshing: bool,
    /// The directory's next first page replaces the list (a refresh) instead of starting empty.
    replace_live: bool,
    /// Bumped on every answer for the body (a refresh can bring as many items as before).
    body_version: u64,
}

/// Home below the hero as its own view so it can be cached; redrawn whenever Home changes.
pub struct HomeBody {
    home: WeakEntity<Home>,
    /// What the body last drew from (see [`Home::body_state`]).
    drawn: u64,
    _observe: gpui::Subscription,
}

impl Render for HomeBody {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(home) = self.home.upgrade() else {
            return div().into_any_element();
        };
        let (content, height) = home.update(cx, |home, cx| {
            (home.body(window, cx), home.body_height.clone())
        });
        let weak = self.home.clone();
        div()
            .relative()
            .w_full()
            .child(content)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if height.get() != bounds.size.height {
                            height.set(bounds.size.height);
                            cx.defer(move |cx| {
                                let _ = weak.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }
}

impl Home {
    /// The live directory as the grid shows it (filters applied), for channel zapping.
    pub fn live_streams(&self) -> &[Stream] {
        &self.live
    }

    pub fn new(root: WeakEntity<Root>, cx: &mut Context<Self>) -> Self {
        let timer = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                // Out of sight the slides hold (each would fetch and decode its picture for nobody).
                if !crate::system::background::visible() {
                    if this.upgrade().is_none() {
                        break;
                    }
                    continue;
                }
                let alive = this.update(cx, |home, cx| {
                    let preview = home.preview.read(cx);
                    let due = if preview.active() {
                        // A playing preview gets its own time; hover or unmuted sound holds the slide.
                        !home.hero_hovered
                            && preview.muted()
                            && match preview.shown_for() {
                                Some(shown) => shown >= PREVIEW_SECONDS,
                                None => home.slide_since.elapsed() >= PREVIEW_SECONDS * 2,
                            }
                    } else {
                        home.slide_since.elapsed() >= Duration::from_secs(HERO_SECONDS)
                    };
                    if home.hero.len() > 1 && due {
                        let next = (home.hero_index + 1) % home.hero.len();
                        home.show_slide(next, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        let preview = cx.new(|_| {
            Preview::new(root.clone(), PREVIEW_DWELL, true, true)
                .with_radius(HERO_R)
                .with_spinner()
        });
        let hero_chat = cx.new(|cx| ChatView::new(&preview, "hero-chat", cx).untitled());
        let mut home = Home {
            hero_chat,
            preview,
            hero_hovered: false,
            slide_since: std::time::Instant::now(),
            root,
            hero: Vec::new(),
            hero_index: 0,
            hero_dir: 1.,
            hero_chat_closed: false,
            hero_chat_moved: None,
            hero_done: false,
            _hero_timer: timer,
            categories: Vec::new(),
            categories_error: None,
            live: Vec::new(),
            after: None,
            loading: false,
            error: None,
            sort: Sort::ViewersDesc,
            languages: None,
            fetched_languages: settings::get().languages,
            generation: 0,
            stories: Vec::new(),
            stories_token: None,
            clips: Vec::new(),
            clips_done: false,
            sections: Vec::new(),
            sections_started: false,
            sections_generation: 0,
            scroll: gpui::ScrollHandle::new(),
            body: None,
            body_height: Rc::new(Cell::new(px(0.))),
            refreshing: false,
            replace_live: false,
            body_version: 0,
        };
        home.load_clips(cx);
        home.load_hero(cx);
        home.load_categories(cx);
        home.load_more(cx);
        home
    }

    fn show_slide(&mut self, index: usize, cx: &mut Context<Self>) {
        let n = self.hero.len().max(1);
                        // Wrapping from last to first still counts as forward (and back the other way).
        self.hero_dir = if index == (self.hero_index + 1) % n {
            1.
        } else if (index + 1) % n == self.hero_index {
            -1.
        } else if index > self.hero_index {
            1.
        } else {
            -1.
        };
        self.hero_index = index;
        self.slide_since = std::time::Instant::now();
        cx.notify();
    }

    /// The page's own languages, else the global ones.
    fn languages(&self) -> Vec<String> {
        self.languages
            .clone()
            .unwrap_or_else(crate::ui::filter_bar::global_languages)
    }

    fn load_hero(&mut self, cx: &mut Context<Self>) {
        let languages = self.languages();
        let fetch = rt::spawn(async move {
            let api = rt::api();
            let featured = api
                .featured_livestreams(&languages, HERO_COUNT as i32 * 2, None)
                .await;
            match featured {
                Ok(page) if !page.livestreams().is_empty() => Ok(page),
                // No featured row: the most watched instead.
                _ => {
                    api.livestreams(&LivestreamsQuery {
                        languages,
                        limit: HERO_COUNT as i32,
                        ..Default::default()
                    })
                    .await
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |home, cx| {
                home.hero_done = true;
                if let Some(Ok(page)) = result {
                    let current = home.hero.get(home.hero_index).map(|s| s.slug.clone());
                    home.hero =
                        page.livestreams()
                            .iter()
                            .filter_map(|l| {
                                // ~1280 px like the hero draws it, not the card's small one nor 1080p: each
                                // decoded slide stays in memory while Home is open.
                                let mut s = Stream::from_item(l)?;
                                if let Some(url) = l.thumbnail.as_ref().and_then(|t| {
                                    at_least(t, HERO_PICTURE_W).or_else(|| t.largest())
                                }) {
                                    s.thumbnail = url;
                                }
                                Some(s)
                            })
                            .filter(|s| !prefs::is_hidden(&s.category))
                            .take(HERO_COUNT)
                            .collect();
                    // A refresh keeps the slide on screen when it is still featured.
                    match current.and_then(|slug| home.hero.iter().position(|s| s.slug == slug)) {
                        Some(i) => home.hero_index = i,
                        None => {
                            home.hero_index = 0;
                            home.slide_since = std::time::Instant::now();
                        }
                    }
                    // Prefetch every slide's picture so rotating never shows a blank one.
                    for s in &home.hero {
                        crate::ui::images::get(&s.thumbnail, cx);
                        crate::ui::images::get(&s.avatar, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Followed channels that are live, for the "Live now" row.
    fn load_stories(&mut self, cx: &mut Context<Self>) {
        let token = session::token();
        // Another account (or signed out): clear the row; the same one stays until the new answer.
        if self.stories_token.as_ref() != Some(&token) {
            self.stories.clear();
        }
        self.stories_token = Some(token.clone());
        if token.is_none() {
            return;
        }
        let fetch = rt::spawn(async move { rt::api().following(None).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |home, cx| {
                if home.stories_token.as_ref() != Some(&token) {
                    return;
                }
                match result {
                    Some(Ok(list)) => {
                        let mut live: Vec<ChannelItem> =
                            list.channels.into_iter().filter(|c| c.is_live).collect();
                        live.sort_by_key(|c| std::cmp::Reverse(c.viewer_count));
                        home.stories = live;
                        home.body_version += 1;
                    }
                    Some(Err(e)) => log::warn!("live followed channels: {e}"),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_clips(&mut self, cx: &mut Context<Self>) {
        let fetch = rt::spawn(async move {
            rt::api()
                .browse_clips(clip_sort::VIEWS, clip_sort::TIME_DAY, None)
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |home, cx| {
                home.clips_done = true;
                if let Some(Ok(resp)) = result {
                    home.clips = resp.clips.iter().map(|c| Clip::from_clip(c, "")).collect();
                    home.body_version += 1;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn stories_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let mut live: Vec<&ChannelItem> = self
            .stories
            .iter()
            .filter(|c| !prefs::is_hidden(c.category_name.as_deref().unwrap_or_default()))
            .collect();
        // Recently watched first (latest first), then by viewers, like Android's stories.
        live.sort_by_key(|c| prefs::watched_rank(&c.slug).unwrap_or(usize::MAX));
        if live.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap(px(theme::S3));
        for (i, c) in live.into_iter().enumerate() {
            let root = self.root.clone();
            let watch = Route::Watch {
                slug: c.slug.clone(),
            };
            let name = if c.username.is_empty() {
                c.slug.clone()
            } else {
                c.username.clone()
            };
            row =
                row.child(
                    theme::glass_card_r(cards::CARD_R)
                        .id(("story", i))
                        .group("story")
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.))
                        .w(px(104.))
                        .flex_none()
                        .pt(px(theme::S3))
                        .pb(px(10.))
                        .px(px(theme::S2))
                        .cursor_pointer()
                        .hover(theme::lift)
                        .on_click(move |_, _, cx| go(&root, watch.clone(), cx))
                        .child(
                            kit::avatar(&c.effective_profile_pic_url(), 64., true, cx)
                                .group_hover("story", |s| s.border_color(theme::accent_hover())),
                        )
                        // Centred by the row, not text alignment (a hover restyle dropped that).
                        .child(
                            div().pt(px(4.)).w_full().flex().justify_center().child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .group_hover("story", |s| s.text_color(theme::accent()))
                                    .child(name),
                            ),
                        )
                        .child(div().flex().justify_center().w_full().child(
                            kit::meta("eye", crate::format_count(c.viewer_count)).text_xs(),
                        )),
                );
        }
        Some(
            div()
                .child(cards::section("radio", t("live_now")))
                .child(ui::fade_in("stories", row)),
        )
    }

    fn clips_row(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let columns = cards::columns(window, 260.);
        let clips: Vec<&Clip> = self
            .clips
            .iter()
            .filter(|c| !prefs::is_hidden(&c.category))
            .collect();
        let body = if !self.clips_done {
            cards::skeleton_grid("home-clips-sk", columns, columns, kit::Shape::Clip)
                .into_any_element()
        } else if clips.is_empty() {
            return None;
        } else {
            let items = clips
                .into_iter()
                .take(columns)
                .enumerate()
                .map(|(i, c)| cards::clip_card(("home-clip", i), c, true, &self.root, cx))
                .collect();
            kit::rise_in("home-clips", cards::grid(columns, items))
        };
        let root = self.root.clone();
        Some(
            div()
                .child(cards::section_row(
                    "scissors",
                    t("home_popular_clips_title"),
                    Some(
                        kit::button("all-clips", Some("arrow-right"), t("browse_clips"))
                            .on_click(move |_, _, cx| go(&root, Route::Browse, cx))
                            .into_any_element(),
                    ),
                ))
                .child(body),
        )
    }

    fn load_categories(&mut self, cx: &mut Context<Self>) {
        self.categories_error = None;
        let fetch = rt::spawn(async move { rt::api().top_categories().await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |home, cx| {
                match result {
                    Some(Ok(list)) => {
                        home.categories_error = None;
                        home.categories = list.iter().map(Category::from_top).collect();
                        home.body_version += 1;
                        home.prepare_sections(cx);
                    }
                    Some(Err(e)) => home.categories_error = Some(e.to_string()),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets up rows for the top non-hidden categories and starts them after a moment.
    fn prepare_sections(&mut self, cx: &mut Context<Self>) {
        self.sections_generation += 1;
        self.sections_started = false;
        // A row already shown keeps its streams until the new ones come.
        let old = std::mem::take(&mut self.sections);
        self.sections = self
            .categories
            .iter()
            .filter(|c| !prefs::is_hidden(&c.name))
            .take(CATEGORY_SECTIONS)
            .map(|c| CategorySection {
                category: c.clone(),
                streams: old
                    .iter()
                    .find(|s| s.category.id == c.id)
                    .and_then(|s| s.streams.clone()),
            })
            .collect();
        let generation = self.sections_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SECTIONS_DELAY).await;
            let _ = this.update(cx, |home, cx| {
                if home.sections_generation == generation {
                    home.load_sections(cx);
                }
            });
        })
        .detach();
    }

    /// Fetches the rows' streams one category after another, in the languages in effect.
    fn load_sections(&mut self, cx: &mut Context<Self>) {
        if self.sections_started || self.sections.is_empty() {
            return;
        }
        self.sections_started = true;
        let generation = self.sections_generation;
        let languages = self.languages();
        let ids: Vec<i64> = self.sections.iter().map(|s| s.category.id).collect();
        cx.spawn(async move |this, cx| {
            for (i, id) in ids.into_iter().enumerate() {
                let query = LivestreamsQuery {
                    languages: languages.clone(),
                    category_id: Some(id),
                    limit: 16,
                    ..Default::default()
                };
                let result = rt::spawn(async move { rt::api().livestreams(&query).await }).await;
                let alive = this.update(cx, |home, cx| {
                    if home.sections_generation != generation {
                        return false;
                    }
                    home.body_version += 1;
                    if let Some(section) = home.sections.get_mut(i) {
                        section.streams = Some(match result {
                            Some(Ok(page)) => page
                                .livestreams()
                                .iter()
                                .filter_map(Stream::from_item)
                                .filter(|s| !prefs::is_hidden(&s.category))
                                .collect(),
                            Some(Err(e)) => {
                                log::warn!("home category row {id}: {e}");
                                Vec::new()
                            }
                            None => Vec::new(),
                        });
                    }
                    cx.notify();
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The top categories' rows; a row with nobody live in the chosen languages is left out.
    fn category_sections(&self, window: &Window, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let columns = cards::columns(window, 300.);
        let mut out = Vec::new();
        for (i, section) in self.sections.iter().enumerate() {
            let c = &section.category;
            if prefs::is_hidden(&c.name) {
                continue;
            }
            let body = match &section.streams {
                None => one_row(
                    columns,
                    cards::skeleton_cards(&format!("home-sec-sk-{i}"), columns),
                )
                .into_any_element(),
                Some(list) if list.iter().all(|s| prefs::is_hidden(&s.category)) => continue,
                Some(list) => kit::rise_in(
                    ("home-sec", i),
                    one_row(
                        columns,
                        list.iter()
                            .filter(|s| !prefs::is_hidden(&s.category))
                            .take(columns)
                            .map(|s| {
                                cards::stream_card(
                                    SharedString::from(format!("home-sec-{}-{}", c.slug, s.slug)),
                                    s,
                                    &self.root,
                                    cx,
                                )
                            })
                            .collect(),
                    ),
                )
                .into_any_element(),
            };
            let root = self.root.clone();
            let route = Route::Category {
                slug: c.slug.clone(),
            };
            let see_all = kit::button(("home-sec-all", i), Some("arrow-right"), t("see_all"))
                .on_click(move |_, _, cx| go(&root, route.clone(), cx));
            out.push(
                div()
                    .child(cards::section_row(
                        "gamepad-2",
                        c.name.clone(),
                        Some(see_all.into_any_element()),
                    ))
                    .child(body)
                    .into_any_element(),
            );
        }
        out
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let generation = self.generation;
        let query = LivestreamsQuery {
            languages: self.languages(),
            sort: self.sort.api().into(),
            limit: 48,
            after: self.after.clone(),
            category_id: None,
        };
        let fetch = rt::spawn(async move { rt::api().livestreams(&query).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |home, cx| {
                if home.generation != generation {
                    return;
                }
                home.loading = false;
                home.refreshing = false;
                home.body_version += 1;
                if std::mem::take(&mut home.replace_live) && matches!(result, Some(Ok(_))) {
                    home.live.clear();
                }
                match result {
                    Some(Ok(page)) => {
                        home.error = None;
                        let next = page.next_cursor().map(str::to_string);
                        // An empty page, or one pointing back at itself, ends the list.
                        let done = page.livestreams().is_empty()
                            || (home.after.is_some() && next == home.after);
                        home.after = if done { None } else { next };
                        let known: std::collections::HashSet<String> =
                            home.live.iter().map(|s| s.slug.clone()).collect();
                        home.live.extend(
                            page.livestreams()
                                .iter()
                                .filter_map(Stream::from_item)
                                .filter(|s| !known.contains(&s.slug)),
                        );
                    }
                    Some(Err(e)) => home.error = Some(e.to_string()),
                    None => home.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Refetches everything behind what's shown, replacing each part as it comes.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.load_hero(cx);
        self.load_stories(cx);
        self.load_clips(cx);
        self.load_categories(cx);
        self.generation += 1;
        self.after = None;
        self.error = None;
        self.loading = false;
        self.replace_live = true;
        self.load_more(cx);
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.replace_live = false;
        self.generation += 1;
        self.live.clear();
        self.after = None;
        self.error = None;
        self.loading = false;
        self.load_more(cx);
        cx.notify();
    }

    fn more(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.load_more(cx);
        cx.notify();
    }

    /// Opens the featured stream: the playing preview carries on into the watch page without reconnecting.
    fn watch_hero(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.hero.get(self.hero_index).cloned() else {
            return;
        };
        let bridge = self.preview.update(cx, |p, _| p.take_live());
        let live = bridge
            .as_ref()
            .and_then(|b| crate::player::player_view::texture(Some(&b.player)));
        crate::player::stream_zoom::arm(&s.slug, live);
        if let Some(bridge) = bridge {
            crate::player::watch::offer_bridge(bridge);
        }
        go(&self.root, Route::Watch { slug: s.slug }, cx);
    }

    fn page_w(window: &Window) -> f32 {
        f32::from(window.viewport_size().width) - theme::sidebar_page_w(window) - 2. * theme::S6
    }

    /// Returns (height, picture width, chat shown). The picture is 16:9, sized for the room beside the chat,
    /// and keeps that size centred when the chat is closed.
    fn hero_size(&self, window: &Window) -> (f32, f32, bool) {
        let page = Self::page_w(window);
        let room = page >= HERO_CHAT_FROM;
        let media_w = if room {
            page - HERO_CHAT_W - HERO_GAP
        } else {
            page
        };
        let height = (media_w * 9. / 16.).clamp(160., HERO_MAX_H);
        (height, height * 16. / 9., room)
    }

    fn hero_skeleton(&self, window: &Window) -> gpui::AnyElement {
        let (height, media_w, room) = self.hero_size(window);
        let chat = room && !self.hero_chat_closed;
        div()
            .flex()
            .w_full()
            .h(px(height))
            .gap(px(HERO_GAP))
            .justify_center()
            .child(
                div()
                    .flex_none()
                    .w(px(media_w))
                    .h_full()
                    .child(ui::skeleton(
                        "hero-sk-pic",
                        relative(1.),
                        relative(1.),
                        HERO_R,
                    )),
            )
            .when(chat, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(HERO_CHAT_W))
                        .h_full()
                        .child(ui::skeleton(
                            "hero-sk-chat",
                            relative(1.),
                            relative(1.),
                            HERO_R,
                        )),
                )
            })
            .into_any_element()
    }

    /// Kick's featured streams: the wide playing preview with overlays, and the stream's chat beside it.
    fn hero(&self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let Some(s) = self.hero.get(self.hero_index).cloned() else {
            return (!self.hero_done).then(|| self.hero_skeleton(window));
        };
        let (hero_h, media_w, room) = self.hero_size(window);
        let show_chat = room && !self.hero_chat_closed;
        let chat_closed = self.hero_chat_closed && Self::page_w(window) >= HERO_CHAT_FROM;
        // The preview follows the slide, starting after a short dwell while the hero is drawn.
        {
            let (slug, thumb, channel_id) = (s.slug.clone(), s.thumbnail.clone(), s.channel_id);
            // Stopped while scrolled out of sight.
            let away = -f32::from(self.scroll.offset().y) > hero_h;
            self.preview.update(cx, |p, cx| {
                p.set_target(Some(slug), &thumb, None, cx);
                p.prefetch_chat(channel_id, cx);
                p.set_parked(away, cx);
            });
        }
        let (preview_active, preview_muted) = {
            let p = self.preview.read(cx);
            (p.active(), p.muted())
        };
        let root = self.root.clone();
        let mut picture = div()
            .absolute()
            .inset_0()
            .rounded(px(HERO_R))
            .bg(theme::skeleton());
        if let Some(image) = crate::ui::images::get(&s.thumbnail, cx) {
            picture = picture.child(
                img(image)
                    .size_full()
                    .rounded(px(HERO_R))
                    .object_fit(ObjectFit::Cover),
            );
        }
        // Not cached: its own frames redraw it anyway, and it sits in the slide's fade (see `kit::rise_in`).
        picture = picture
            .child(self.preview.clone())
            .child(crate::player::stream_zoom::spot(&s.slug, &s.thumbnail));

        let step = |delta: isize| {
            cx.listener(
                move |home: &mut Home, _: &ClickEvent, _: &mut Window, cx: &mut Context<Home>| {
                    let n = home.hero.len() as isize;
                    if n > 0 {
                        let i = ((home.hero_index as isize + delta).rem_euclid(n)) as usize;
                        home.show_slide(i, cx);
                    }
                },
            )
        };
        let (prev, next) = (step(-1), step(1));
        let many = self.hero.len() > 1;
        let root_c = root.clone();
        let channel = Route::Channel {
            slug: s.slug.clone(),
        };
        let viewers = div()
            .absolute()
            .top(px(theme::S3))
            .left(px(theme::S3))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(9.))
            .bg(crate::player::player_view::black(0.62))
            .font_weight(FontWeight::BOLD)
            .child(div().size(px(9.)).rounded_full().bg(theme::accent()))
            .child(crate::format_count(s.viewers));
        // Mute, and reopening the closed chat, top right.
        let mute = preview_active.then(|| {
            preview::mute_button("hero-mute", preview_muted).on_click(cx.listener(
                |home, _: &ClickEvent, _, cx| {
                    let muted = !home.preview.read(cx).muted();
                    home.preview.update(cx, |p, cx| p.set_muted(muted, cx));
                },
            ))
        });
        let reopen = chat_closed.then(|| {
            kit::icon_button("hero-chat-open", "panel-right-open", t("chat_header")).on_click(
                cx.listener(|home, _: &ClickEvent, _, cx| {
                    home.hero_chat_closed = false;
                    home.hero_chat_moved = Some(std::time::Instant::now());
                    cx.notify();
                }),
            )
        });
        let corner = (mute.is_some() || reopen.is_some()).then(|| {
            div()
                .absolute()
                .top(px(theme::S3))
                .right(px(theme::S3))
                .flex()
                .gap(px(6.))
                .occlude()
                .children(mute)
                .children(reopen)
        });
        let language =
            (!s.language.is_empty()).then(|| crate::ui::filter_bar::language_name(&s.language));
        let who = div()
            .id("hero-channel")
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .group("hero-channel")
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                go(&root_c, channel.clone(), cx)
            })
            .child(kit::avatar(&s.avatar, 48., true, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .group_hover("hero-channel", |d| d.text_color(theme::accent()))
                                    .child(s.name.clone()),
                            )
                            .when(s.verified, |d| d.children(kit::verified(17., cx)))
                            .when(!s.category.is_empty(), |d| {
                                d.child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .text_color(theme::muted())
                                        .child(format!("· {}", s.category.to_uppercase())),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(s.title.clone()),
                            )
                            .children(language.map(|l| kit::soft_chip(l).flex_none())),
                    ),
            );
        // Lighter glass than other floating panes: the picture shows through, blurred enough to read on.
        let bar = theme::float_pane_r(theme::R_FLOAT)
            .backdrop_blur(px(14.))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(theme::alpha(0x1c1c1c, 0.4), 0.),
                gpui::linear_color_stop(theme::alpha(0x101010, 0.5), 1.),
            ))
            .absolute()
            .left(px(theme::S3))
            .right(px(theme::S3))
            .bottom(px(theme::S3))
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .px(px(theme::S4))
            .py(px(theme::S3))
            .child(div().flex_1().min_w_0().child(crate::ui::widgets::fade_in_col(
                ("hero-info", self.hero_index),
                who,
            )))
            .when(many, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .occlude()
                        .child(
                            kit::icon_button("hero-prev", "chevron-left", t("action_previous"))
                                .on_click(prev),
                        )
                        .child(
                            kit::icon_button("hero-next", "chevron-right", t("action_next"))
                                .on_click(next),
                        ),
                )
            });
        // A new slide slides in from the side it came from, fading up.
        let dir = self.hero_dir;
        let slide = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .child(picture)
            .with_animation(
                ("hero-pic", self.hero_index),
                gpui::Animation::new(Duration::from_millis(420))
                    .with_easing(gpui::ease_out_quint()),
                move |d, t| {
                    let x = dir * 48. * (1. - t);
                    d.opacity(t).left(px(x)).right(px(-x))
                },
            );
        let media = div()
            .id("hero-media")
            .relative()
            .flex_none()
            .w(px(media_w))
            .h_full()
            .rounded(px(HERO_R))
            .overflow_hidden()
            .cursor_pointer()
            .on_click(cx.listener(|home, _: &ClickEvent, _, cx| home.watch_hero(cx)))
            .child(slide)
            .child(viewers)
            .children(corner)
            .child(bar);
        // The chat slides in and out beside the (centred) picture by growing its room; the panel keeps its
        // width inside, with no fade since its lines are a cached view.
        let open = {
            let target = if show_chat { 1. } else { 0. };
            match self.hero_chat_moved {
                Some(at) if room && at.elapsed() < HERO_CHAT_SLIDE => {
                    window.request_animation_frame();
                    let t = gpui::ease_out_quint()(
                        at.elapsed().as_secs_f32() / HERO_CHAT_SLIDE.as_secs_f32(),
                    );
                    if show_chat { t } else { 1. - t }
                }
                _ => target,
            }
        };
        let chat = (open > 0.).then(|| {
            theme::glass_card_r(HERO_R)
                .id("hero-chat")
                .flex()
                .flex_col()
                .flex_none()
                .w(px(HERO_CHAT_W))
                .h_full()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(theme::S2))
                        .h(px(48.))
                        .px(px(theme::S4))
                        .border_b_1()
                        .border_color(theme::edge())
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(ui::icon("message-square", 18.).text_color(theme::accent()))
                        .child(div().flex_1().child(t("chat_header")))
                        .child(
                            kit::icon_button("hero-chat-close", "panel-right-close", t("close"))
                                .size(px(30.))
                                .on_click(cx.listener(|home, _: &ClickEvent, _, cx| {
                                    home.hero_chat_closed = true;
                                    home.hero_chat_moved = Some(std::time::Instant::now());
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div().flex_1().min_h_0().p(px(theme::S3)).child(
                        AnyView::from(self.hero_chat.clone())
                            .cached(StyleRefinement::default().size_full()),
                    ),
                )
        });
        let chat = chat.map(|panel| {
            div()
                .flex_none()
                .h_full()
                .w(px((HERO_CHAT_W + HERO_GAP) * open))
                .overflow_hidden()
                .child(div().h_full().pl(px(HERO_GAP)).child(panel))
        });
        Some(
            div()
                .id("hero")
                .group("hero")
                .flex()
                .justify_center()
                .w_full()
                .h(px(hero_h))
                .on_hover(cx.listener(|home, hovered: &bool, _, _| home.hero_hovered = *hovered))
                .child(media)
                .children(chat)
                .into_any_element(),
        )
    }

    fn categories_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = cards::columns(window, 150.);
        if let Some(e) = &self.categories_error {
            return cards::state_panel(kit::error(
                "cats-retry",
                t("categories_load_failed"),
                e,
                cx.listener(|home, _: &ClickEvent, _, cx| home.load_categories(cx)),
            ))
            .into_any_element();
        }
        if self.categories.is_empty() {
            return cards::skeleton_grid("top-cats-sk", columns, columns, kit::Shape::Category)
                .into_any_element();
        }
        let items = self
            .categories
            .iter()
            .filter(|c| !prefs::is_hidden(&c.name))
            .take(columns)
            .enumerate()
            .map(|(i, c)| cards::category_card(("top-cat", i), c, &self.root, cx))
            .collect();
        kit::rise_in("top-cats", cards::grid(columns, items))
    }

    fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        let labels: Vec<SharedString> = Sort::ALL.iter().map(|s| s.label()).collect();
        let current = Sort::ALL.iter().position(|s| *s == self.sort).unwrap_or(0);
        let sort = crate::ui::filter_bar::segments("sort", &labels, &Sort::ICONS, current, {
            let me = me.clone();
            move |i, _, cx| {
                let _ = me.update(cx, |home, cx| {
                    if home.sort != Sort::ALL[i] {
                        home.sort = Sort::ALL[i];
                        home.reload(cx);
                    }
                });
            }
        });
        let languages = crate::ui::filter_bar::language_picker(
            "home-lang",
            self.languages.clone(),
            move |own, _, cx| {
                let _ = me.update(cx, |home, cx| {
                    home.languages = own;
                    cx.notify();
                });
            },
        );
        crate::ui::filter_bar::bar().child(sort).child(languages)
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page or global languages changed: refetch.
        let languages = self.languages();
        if languages != self.fetched_languages {
            self.fetched_languages = languages;
            self.reload(cx);
            self.load_hero(cx);
            if !self.categories.is_empty() {
                self.prepare_sections(cx);
            }
        }
        // Scrolled before the category rows' delay ran out: start them now.
        if !self.sections_started
            && !self.sections.is_empty()
            && -f32::from(self.scroll.offset().y) > 160.
        {
            cx.defer_in(window, |home, _, cx| home.load_sections(cx));
        }
        if self.stories_token.as_ref() != Some(&session::token()) {
            self.load_stories(cx);
        }
        if cards::near_bottom(&self.scroll)
            && self.after.is_some()
            && !self.loading
            && self.error.is_none()
        {
            cx.defer_in(window, |home, _, cx| home.load_more(cx));
        }
        let body = self
            .body
            .get_or_insert_with(|| {
                let this = cx.entity();
                cx.new(|cx| HomeBody {
                    home: this.downgrade(),
                    drawn: 0,
                    // Home notifies for the hero too (each slide, emotes in its chat): only a change to what the
                    // body shows redraws it.
                    _observe: cx.observe(&this, |body: &mut HomeBody, home, cx| {
                        let state = home.read(cx).body_state();
                        if state != body.drawn {
                            body.drawn = state;
                            cx.notify();
                        }
                    }),
                })
            })
            .clone();
        // The aurora, not the slide's picture: that recoloured the whole page every few seconds and washed out
        // the Kick green.
        crate::ui::backdrop::set_image(None, cx);
        let page = div()
            .id("home")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(theme::S6))
            .pt(px(theme::S6))
            .pb(px(theme::S8))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::S3))
                    .pb(px(theme::S4))
                    .child(kit::page_title(t("tab_home")))
                    .child(
                        kit::refresh_button("home-refresh", self.refreshing)
                            .on_click(cx.listener(|home, _: &ClickEvent, _, cx| home.refresh(cx))),
                    ),
            )
            .children(self.hero(window, cx))
            .child(
                AnyView::from(body).cached(
                    StyleRefinement::default()
                        .w_full()
                        .h(self.body_height.get()),
                ),
            );
        crate::ui::kit::scroll_page(&self.scroll, page)
    }
}

impl Home {
    /// A digest of everything the body draws from (pictures and settings redraw every window anyway).
    fn body_state(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            self.generation,
            self.live.len(),
            self.loading,
            &self.error,
            self.after.is_some(),
        )
            .hash(&mut h);
        (
            self.categories.len(),
            &self.categories_error,
            self.clips.len(),
            self.clips_done,
        )
            .hash(&mut h);
        (
            self.stories.len(),
            &self.stories_token,
            self.sort.api(),
            &self.languages(),
        )
            .hash(&mut h);
        for c in &self.stories {
            prefs::watched_rank(&c.slug).hash(&mut h);
        }
        (self.sections_generation, self.body_version).hash(&mut h);
        for section in &self.sections {
            section.streams.as_ref().map(Vec::len).hash(&mut h);
        }
        h.finish()
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = ListState {
            id: "home-live",
            generation: self.generation,
            count: self.live.len(),
            loading: self.loading,
            error: self.error.as_deref(),
            has_more: self.after.is_some(),
            empty: ("radio", t("no_streams_filtered")),
        };
        let more = cx.listener(Self::more);
        let list = cards::paged(
            state,
            || cards::streams_skeleton("home-live-sk", window),
            || cards::streams("live", &self.live, true, window, &self.root, cx).into_any_element(),
            more,
        );
        div()
            .w_full()
            .children(self.stories_row(cx))
            .child(cards::section_row(
                "layout-grid",
                t("home_top_categories_title"),
                Some(
                    kit::button("all-categories", Some("arrow-right"), t("browse_all"))
                        .on_click({
                            let root = self.root.clone();
                            move |_, _, cx| go(&root, Route::Browse, cx)
                        })
                        .into_any_element(),
                ),
            ))
            .child(self.categories_row(window, cx))
            .children(self.clips_row(window, cx))
            .children(self.category_sections(window, cx))
            .child(cards::section_row(
                "radio",
                t("home_featured_title"),
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .child(
                            kit::button(
                                "open-stream-feed",
                                Some("gallery-vertical-end"),
                                t("stream_feed"),
                            )
                            .on_click({
                                let root = self.root.clone();
                                move |_, _, cx| crate::pages::browse::open_stream_feed(&root, cx)
                            }),
                        )
                        .child(cards::layout_toggle())
                        .into_any_element(),
                ),
            ))
            .child(self.filters(cx))
            .child(list)
            .into_any_element()
    }
}

/// `items` in one row of `columns` equal cells (empty cells keep the widths when fewer).
fn one_row(columns: usize, items: Vec<gpui::AnyElement>) -> gpui::Div {
    let n = items.len();
    div()
        .w_full()
        .flex()
        .gap(px(theme::S4))
        .children(
            items
                .into_iter()
                .map(|item| div().flex_1().min_w_0().child(item)),
        )
        .children((n..columns.max(1)).map(|_| div().flex_1().min_w_0()))
}
