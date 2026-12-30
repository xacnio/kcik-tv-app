//! The cards the discovery pages share (live stream, category, past broadcast, clip), their responsive grid
//! and the paged list footer.

use crate::system::i18n::{t, tf};
use crate::root::{Root, Route, go};
use crate::player::vod::VodTarget;
use crate::{ui::images, ui::kit, system::prefs, ui::theme, ui};
use gpui::{
    AnimationExt as _, AnyElement, AnyView, App, ClickEvent, ClipboardItem, Context, Div,
    ElementId, Entity, FontWeight, IntoElement, ObjectFit, ParentElement, Pixels, Render,
    ScrollHandle, SharedString, StyleRefinement, Styled, WeakEntity, Window, canvas, div, img,
    prelude::*, px, relative,
};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
use kciktv_core::format;
use kciktv_core::models::{ChannelClip, ListChannelVideo, LiveStreamItem, TopCategory};
use std::rc::Rc;

#[derive(Clone, Debug, Default, Hash)]
pub struct Stream {
    pub slug: String,
    pub channel_id: i64,
    pub name: String,
    pub title: String,
    pub category: String,
    pub category_slug: String,
    pub viewers: i64,
    pub thumbnail: String,
    pub avatar: String,
    pub language: String,
    pub tags: Vec<String>,
    pub verified: bool,
}

impl Stream {
    pub fn from_item(l: &LiveStreamItem) -> Option<Stream> {
        let channel = l.channel.as_ref()?;
        if channel.slug.is_empty() {
            return None;
        }
        let name = channel.display_name().unwrap_or(&channel.slug).to_string();
        Some(Stream {
            slug: channel.slug.clone(),
            channel_id: channel.id,
            avatar: channel
                .picture()
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format::default_avatar_url(&name)),
            name,
            // One line: titles with line breaks would make their card taller than its row.
            title: l
                .display_title()
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            category: l
                .primary_category()
                .map(|c| c.name.clone())
                .unwrap_or_default(),
            category_slug: l
                .primary_category()
                .map(|c| c.slug.clone())
                .unwrap_or_default(),
            viewers: l.viewer_count(),
            thumbnail: l
                .thumbnail
                .as_ref()
                .and_then(|t| t.best())
                .unwrap_or_default(),
            language: l.language.clone().unwrap_or_default(),
            tags: l.tags.clone(),
            verified: channel.verified.unwrap_or(false),
        })
    }
}

#[derive(Clone, Debug, Default, Hash)]
pub struct Category {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub image: String,
    /// `None` when the source doesn't say (search hits).
    pub viewers: Option<i64>,
    pub tags: Vec<String>,
}

impl Category {
    pub fn from_top(c: &TopCategory) -> Category {
        Category {
            id: c.id,
            slug: c.slug.clone(),
            name: c.name.clone(),
            image: c
                .banner
                .as_ref()
                .and_then(|b| b.best())
                .or_else(|| c.banner_url().map(str::to_string))
                .unwrap_or_default(),
            viewers: Some(c.viewers),
            tags: c.tags.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Hash)]
pub struct Vod {
    pub uuid: String,
    pub channel_slug: String,
    pub title: String,
    pub thumbnail: String,
    pub duration_ms: i64,
    pub views: i64,
    pub date: String,
    pub category: String,
}

impl Vod {
    pub fn from_video(v: &ListChannelVideo, channel_slug: &str) -> Option<Vod> {
        Some(Vod {
            uuid: v.uuid()?.to_string(),
            channel_slug: channel_slug.to_string(),
            title: v
                .session_title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_default(),
            thumbnail: v
                .thumbnail
                .as_ref()
                .and_then(|t| t.best())
                .unwrap_or_default(),
            duration_ms: v.duration.unwrap_or(0),
            views: v
                .views
                .or(v.video.as_ref().and_then(|d| d.views))
                .unwrap_or(0),
            date: v
                .start_time
                .clone()
                .or(v.created_at.clone())
                .unwrap_or_default(),
            category: v
                .categories
                .first()
                .map(|c| c.name.clone())
                .unwrap_or_default(),
        })
    }
}

#[derive(Clone, Debug, Default, Hash)]
pub struct Clip {
    pub id: String,
    pub channel_slug: String,
    pub channel_name: String,
    pub title: String,
    pub thumbnail: String,
    pub duration: i64,
    pub views: i64,
    pub clipper: String,
    pub date: String,
    pub category: String,
}

impl Clip {
    /// `channel_slug` is the page's channel when the clip doesn't name its own.
    pub fn from_clip(c: &ChannelClip, channel_slug: &str) -> Clip {
        let ch = c.channel.as_ref();
        let slug = ch
            .and_then(|c| c.slug.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| channel_slug.to_string());
        Clip {
            id: c.id.clone(),
            channel_name: ch
                .and_then(|c| c.username.clone())
                .unwrap_or_else(|| slug.clone()),
            channel_slug: slug,
            title: c
                .title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_default(),
            thumbnail: c.thumbnail_url.clone().unwrap_or_default(),
            duration: c.duration.unwrap_or(0),
            views: c.view_count(),
            clipper: c
                .creator
                .as_ref()
                .and_then(|c| c.username.clone())
                .unwrap_or_default(),
            date: c.created_at.clone().unwrap_or_default(),
            category: c
                .category
                .as_ref()
                .and_then(|c| c.name.clone())
                .unwrap_or_default(),
        }
    }
}

/// "`what`: `error`", in plain words for common errors (Kick's rate limit).
pub fn failed(what: &str, error: &str) -> String {
    if crate::ui::kit::rate_limited(error) {
        format!("{what}: {}", t("follow_rate_limited"))
    } else {
        format!("{what}: {error}")
    }
}

/// `3 days ago` from a Kick date (in the UI language), or empty.
pub fn ago(iso: &str) -> String {
    format::relative_time_since(iso)
        .map(ago_text)
        .unwrap_or_default()
}

/// A [`format::RelativeTime`] in the UI language.
pub fn ago_text(r: format::RelativeTime) -> String {
    use format::RelativeTime as R;
    let (n, one, many) = match r {
        R::JustNow => return t("time_ago_just_now").to_string(),
        R::Minutes(n) => (n, "time_ago_one_minute", "time_ago_minutes"),
        R::Hours(n) => (n, "time_ago_one_hour", "time_ago_hours"),
        R::Days(n) => (n, "time_ago_one_day", "time_ago_days"),
        R::Months(n) => (n, "time_ago_one_month", "time_ago_months"),
        R::Years(n) => (n, "time_ago_one_year", "time_ago_years"),
    };
    if n == 1 {
        t(one).to_string()
    } else {
        tf(many, &[&n]).to_string()
    }
}

/// `1.2K viewers`.
pub fn viewers(n: i64) -> SharedString {
    tf("viewer_count_label", &[&crate::format_count(n)])
}

/// `1.2K followers`.
pub fn followers(n: i64) -> SharedString {
    tf("followers_count", &[&crate::format_count(n)])
}

/// A reward's watch time: `1h 30m` / `45 min`.
pub fn watch_minutes(minutes: i64) -> SharedString {
    if minutes >= 60 {
        tf("duration_hm", &[&(minutes / 60), &(minutes % 60)])
    } else {
        tf("duration_min", &[&minutes])
    }
}

impl Vod {
    /// The title, or "Untitled Video".
    pub fn shown_title(&self) -> SharedString {
        if self.title.is_empty() {
            t("untitled_video")
        } else {
            self.title.clone().into()
        }
    }
}

impl Clip {
    /// The title, or "Untitled Clip".
    pub fn shown_title(&self) -> SharedString {
        if self.title.is_empty() {
            t("untitled_clip")
        } else {
            self.title.clone().into()
        }
    }
}

/// How many columns of at least `min_width` px fit in a page beside the sidebar.
pub fn columns(window: &Window, min_width: f32) -> usize {
    let width = f32::from(window.viewport_size().width) - theme::sidebar_target_w(window) - 48.;
    ((width / min_width).floor() as usize).clamp(1, 8)
}

/// Where a grid's row was last drawn (window coordinates).
#[derive(Clone, Copy)]
struct RowSeen {
    top: Pixels,
    height: Pixels,
    viewport: Pixels,
}

impl RowSeen {
    /// Within a quarter screen of the window (drawn); farther rows are only their height, since a scroll relays
    /// out and repaints every drawn card. A row arriving from farther is drawn on the next frame.
    fn near(&self) -> bool {
        let margin = self.viewport * 0.25;
        self.top + self.height >= -margin && self.top <= self.viewport + margin
    }
}

thread_local! {
    /// By grid (its call site) and row.
    static ROWS: std::cell::RefCell<std::collections::HashMap<(usize, usize), RowSeen>> = std::cell::RefCell::new(Default::default());
}

/// `items` in rows of `columns` equal cells; rows more than a screen away are drawn as their height alone.
#[track_caller]
pub fn grid(columns: usize, items: Vec<AnyElement>) -> Div {
    grid_at(std::panic::Location::caller(), columns, items)
}

fn grid_at(
    at: &'static std::panic::Location<'static>,
    columns: usize,
    items: Vec<AnyElement>,
) -> Div {
    let count = items.len();
    let mut items: Vec<Option<AnyElement>> = items.into_iter().map(Some).collect();
    grid_lazy_at(at, columns, count, &mut |i| {
        items[i].take().unwrap_or_else(|| div().into_any_element())
    })
}

/// [`grid`] building each cell only when its row is near the window, so long lists build only what's on screen.
fn grid_lazy_at(
    at: &'static std::panic::Location<'static>,
    columns: usize,
    count: usize,
    build: &mut dyn FnMut(usize) -> AnyElement,
) -> Div {
    grid_lazy_by(at as *const _ as usize, columns, count, build)
}

/// [`grid_lazy_at`] for grids built from one call site in several copies: `key` tells them apart.
pub fn grid_lazy_keyed(
    key: &str,
    columns: usize,
    count: usize,
    build: &mut dyn FnMut(usize) -> AnyElement,
) -> Div {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    grid_lazy_by(h.finish() as usize | 1, columns, count, build)
}

fn grid_lazy_by(
    grid_key: usize,
    columns: usize,
    count: usize,
    build: &mut dyn FnMut(usize) -> AnyElement,
) -> Div {
    let columns = columns.max(1);
    let mut grid = div().w_full().flex().flex_col().gap(px(theme::S4));
    let mut row = 0;
    while row * columns < count {
        let first = row * columns;
        let n = columns.min(count - first);
        let key = (grid_key, row);
        let seen = ROWS.with(|r| r.borrow().get(&key).copied());
        let far = seen.is_some_and(|seen| !seen.near());
        let mut line = div().relative().flex().gap(px(theme::S4));
        if let (true, Some(seen)) = (far, seen) {
            line = line.h(seen.height);
        } else {
            for i in first..first + n {
                line = line.child(div().flex_1().min_w_0().child(build(i)));
            }
            for _ in n..columns {
                line = line.child(div().flex_1().min_w_0());
            }
        }
        let probe = canvas(
            move |bounds, window, _| {
                let seen = RowSeen {
                    top: bounds.top(),
                    height: bounds.size.height,
                    viewport: window.viewport_size().height,
                };
                ROWS.with(|r| r.borrow_mut().insert(key, seen));
                // A row drawn as its height came near the window: draw it on the next frame, before it's in sight.
                if far && seen.near() {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        grid = grid.child(line.child(probe));
        row += 1;
    }
    grid
}

/// What a paged list shows besides its items.
pub struct ListState<'a> {
    /// Ids the skeletons and the fade-in are keyed on.
    pub id: &'static str,
    /// Bumped when the list starts over, so the new items fade in.
    pub generation: u64,
    pub count: usize,
    pub loading: bool,
    pub error: Option<&'a str>,
    pub has_more: bool,
    /// Icon and message when nothing came.
    pub empty: (&'static str, SharedString),
}

/// A paged list: skeletons on first load, the error or empty state, else the items with a spinner, an inline
/// error or "Show more" under them.
pub fn paged(
    state: ListState,
    skeleton: impl FnOnce() -> Div,
    items: impl FnOnce() -> AnyElement,
    on_more: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let ListState {
        id,
        generation,
        count,
        loading,
        error,
        has_more,
        empty,
    } = state;
    if count == 0 {
        return if let Some(e) = error {
            state_panel(kit::error((id, 0usize), t("load_failed"), e, on_more)).into_any_element()
        } else if loading || has_more {
            skeleton().into_any_element()
        } else {
            state_panel(kit::empty(empty.0, empty.1, None)).into_any_element()
        };
    }
    let footer = if loading {
        div()
            .flex()
            .justify_center()
            .py(px(theme::S6))
            .child(ui::spinner((id, 1usize), 22.))
            .into_any_element()
    } else if let Some(e) = error {
        div()
            .flex()
            .justify_center()
            .py(px(theme::S6))
            .child(
                theme::glass_card_r(theme::R_FLOAT)
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .pl(px(theme::S4))
                    .pr(px(6.))
                    .py(px(6.))
                    .rounded_full()
                    .child(ui::icon("triangle-alert", 16.).text_color(theme::warning()))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::muted())
                            .child(failed(&t("load_failed"), e)),
                    )
                    .child(
                        kit::button((id, 2usize), Some("refresh-cw"), t("retry")).on_click(on_more),
                    ),
            )
            .into_any_element()
    } else if has_more {
        div()
            .flex()
            .justify_center()
            .py(px(theme::S6))
            .child(
                kit::button((id, 3usize), Some("chevron-down"), t("show_more")).on_click(on_more),
            )
            .into_any_element()
    } else {
        div().h(px(theme::S6)).into_any_element()
    };
    div()
        .w_full()
        .child(kit::rise_in(
            (id, generation as usize),
            div().w_full().child(items()),
        ))
        .child(footer)
        .into_any_element()
}

/// A row of filter chips; `on_pick` gets the picked index; optional `icons` go before labels.
pub fn chips(
    prefix: &'static str,
    labels: &[SharedString],
    active: impl Fn(usize) -> bool,
    on_pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    chips_with_icons(prefix, labels, &[], active, on_pick)
}

pub fn chips_with_icons(
    prefix: &'static str,
    labels: &[SharedString],
    icons: &[&'static str],
    active: impl Fn(usize) -> bool,
    on_pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let mut row = div().flex().flex_wrap().gap(px(theme::S2));
    for (i, label) in labels.iter().enumerate() {
        let pick = on_pick.clone();
        row = row.child(
            kit::chip((prefix, i), icons.get(i).copied(), label.clone(), active(i))
                .on_click(move |_, window, cx| pick(i, window, cx)),
        );
    }
    row
}

/// A grid card's outer radius, its picture inset and the picture's radius (outer minus inset, so the curves are
/// parallel).
pub const CARD_R: f32 = 16.;
pub const CARD_PAD: f32 = 6.;
pub const PIC_R: f32 = CARD_R - CARD_PAD;

/// A card's picture on its way to the player page: where it was on screen when clicked.
#[derive(Clone)]
pub struct Flight {
    pub url: String,
    pub from: gpui::Bounds<Pixels>,
    pub at: std::time::Instant,
}

thread_local! {
    /// Where each card picture was last drawn (window coordinates), by picture URL.
    static PICTURE_AT: std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<Pixels>>> =
        Default::default();
    static FLIGHT: std::cell::RefCell<Option<Flight>> = const { std::cell::RefCell::new(None) };
}

/// Records where the picture `url` is drawn, so it can fly to the player.
fn picture_probe(url: &str) -> impl IntoElement {
    let url = url.to_string();
    canvas(
        move |bounds, _, _| {
            PICTURE_AT.with(|m| {
                let mut m = m.borrow_mut();
                if m.len() > 600 {
                    m.clear();
                }
                m.insert(url.clone(), bounds);
            })
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// The card with picture `url` was clicked: the player page opening next flies it in.
fn launch_flight(url: &str) {
    let from = PICTURE_AT.with(|m| m.borrow().get(url).copied());
    FLIGHT.with(|f| {
        *f.borrow_mut() = from.filter(|_| !url.is_empty()).map(|from| Flight {
            url: url.to_string(),
            from,
            at: std::time::Instant::now(),
        })
    });
}

/// The flight launched a moment ago, taken by the opening player page (`None` when stale).
pub fn take_flight() -> Option<Flight> {
    FLIGHT
        .with(|f| f.borrow_mut().take())
        .filter(|f| f.at.elapsed() < std::time::Duration::from_millis(800))
}

/// A picture `ratio` times as tall as wide, cropped to fill a fixed box (nothing moves when it loads).
pub fn picture(url: &str, ratio: f32, cx: &mut App) -> Div {
    picture_r(url, ratio, PIC_R, cx)
}

pub fn picture_r(url: &str, ratio: f32, radius: f32, _cx: &mut App) -> Div {
    let p = div()
        .relative()
        .w_full()
        .h(px(0.))
        .pb(relative(ratio))
        .rounded(px(radius))
        .overflow_hidden()
        .bg(theme::skeleton());
    match images::ready(url) {
        Some(image) => p.child(
            div().absolute().inset_0().child(
                img(image)
                    .size_full()
                    .rounded(px(radius))
                    .object_fit(ObjectFit::Cover),
            ),
        ),
        // Requested only once on (or near) screen: otherwise a long page queues far-off pictures with visible ones.
        None => p.child(load_when_seen(url)),
    }
}

/// How far outside the view a picture is already requested (about a row while scrolling).
const LOOK_AHEAD: f32 = 360.;

/// An invisible layer over a picture's box that requests `url` when the box comes into view.
pub fn load_when_seen(url: &str) -> impl IntoElement {
    let url = url.to_string();
    gpui::canvas(
        move |bounds, window, cx| {
            if !url.is_empty()
                && window
                    .content_mask()
                    .bounds
                    .intersects(&bounds.dilate(px(LOOK_AHEAD)))
            {
                images::get(&url, cx);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A small label over a picture: flat smoked glass (no blur, since there are many), readable over any thumbnail.
pub fn over_pill(icon: Option<&str>, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .h(px(20.))
        .px(px(6.))
        .rounded(px(5.))
        .bg(theme::alpha(0x0b0b0b, 0.62))
        .text_color(gpui::white())
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .when_some(icon, |p, name| {
            p.child(ui::icon(name, 12.).text_color(gpui::white()))
        })
        .child(text.into())
}

/// A flat grid card like Kick's: the picture full width, text under it, the picture growing on hover.
fn card_shell(id: impl Into<ElementId>, group: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .group(group)
        .flex()
        .flex_col()
        .gap(px(10.))
        .cursor_pointer()
}

/// How much a hovered card's picture grows per side (a share of its size; under half the grid gap).
const GROW: f32 = 0.018;

thread_local! {
    /// Cards growing or shrinking back, by card key.
    static GROWN: std::cell::RefCell<std::collections::HashMap<SharedString, theme::Tween>> =
        std::cell::RefCell::new(Default::default());
}

/// The card `key` (drawn in the cached view `view`) was entered or left: its picture eases to its size.
fn grow_hover(key: &SharedString, hovered: bool, view: gpui::EntityId, cx: &mut App) {
    GROWN.with(|g| {
        let mut g = g.borrow_mut();
        let tween = g.entry(key.clone()).or_insert_with(|| theme::Tween::at(0.));
        tween.retarget(if hovered { 100. } else { 0. });
    });
    cx.notify(view);
}

/// How far card `key`'s picture has grown (0 to 1); requests the next frame while it moves.
fn grown(key: &str, window: &mut Window) -> f32 {
    GROWN.with(|g| {
        let mut g = g.borrow_mut();
        let Some(tween) = g.get(key) else {
            return 0.;
        };
        let value = tween.value() / 100.;
        if tween.moving() {
            window.request_animation_frame();
        } else if tween.target() <= 0. {
            g.remove(key);
        }
        value
    })
}

/// `picture` (from [`picture`] with `ratio`) in a fixed box, grown by `amount` (0 to 1) over its edges with
/// its badges.
fn growing(picture: Div, ratio: f32, amount: f32) -> Div {
    let e = relative(-GROW * amount);
    div()
        .relative()
        .w_full()
        .h(px(0.))
        .pb(relative(ratio))
        .child(
            picture
                .absolute()
                .w(gpui::Length::Auto)
                .h(gpui::Length::Auto)
                .pb(px(0.))
                .top(e)
                .bottom(e)
                .left(e)
                .right(e)
                .when(amount > 0.01, |p| {
                    p.shadow(vec![gpui::BoxShadow {
                        color: theme::alpha(0x000000, 0.5 * amount),
                        offset: gpui::point(px(0.), px(10. * amount)),
                        blur_radius: px(26.),
                        spread_radius: px(-8.),
                    }])
                }),
        )
}

thread_local! {
    /// The hovered card whose name runs as a marquee, and each name's box and text widths.
    static MARQUEE_ON: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
    static MARQUEE_W: std::cell::RefCell<std::collections::HashMap<SharedString, (f32, f32)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// For a card's `on_hover`: its name (`key`, see [`marquee`]) runs while hovered.
pub(crate) fn marquee_hover(
    key: SharedString,
) -> impl Fn(&bool, &mut gpui::Window, &mut App) + 'static {
    move |on, window, _| {
        MARQUEE_ON.with(|m| {
            let mut m = m.borrow_mut();
            if *on {
                *m = Some(key.clone());
            } else if m.as_ref() == Some(&key) {
                *m = None;
            }
        });
        // The cards are cached views: refresh to redraw them.
        window.refresh();
    }
}

/// A name ellipsized when it doesn't fit; while hovered (see [`marquee_hover`]) it slides to its end and back.
pub(crate) fn marquee(key: SharedString, text: SharedString) -> AnyElement {
    const SPEED: f32 = 45.;
    const PAUSE: f32 = 0.9;
    let on = MARQUEE_ON.with(|m| m.borrow().as_ref() == Some(&key));
    let (box_w, text_w) = MARQUEE_W
        .with(|w| w.borrow().get(&key).copied())
        .unwrap_or((0., 0.));
    let record = |key: SharedString, text: bool| {
        gpui::canvas(
            move |bounds, _, _| {
                MARQUEE_W.with(|w| {
                    let mut w = w.borrow_mut();
                    if w.len() > 2000 {
                        w.clear();
                    }
                    let entry = w.entry(key.clone()).or_insert((0., 0.));
                    let width = f32::from(bounds.size.width);
                    if text {
                        entry.1 = width
                    } else {
                        entry.0 = width
                    }
                })
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    };
    let frame = div()
        .relative()
        .flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(record(key.clone(), false))
        // The whole name, invisible, for measuring.
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .opacity(0.)
                .whitespace_nowrap()
                .child(text.clone())
                .child(record(key.clone(), true)),
        );
    let travel = text_w - box_w + 4.;
    if on && travel > 5. {
        let slide = travel / SPEED;
        let total = 2. * PAUSE + 2. * slide;
        frame
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .child(text)
                    .with_animation(
                        ElementId::from(SharedString::from(format!("marquee-{key}"))),
                        gpui::Animation::new(std::time::Duration::from_secs_f32(total)).repeat(),
                        move |el, t| {
                            let s = t * total;
                            let x = if s < PAUSE {
                                0.
                            } else if s < PAUSE + slide {
                                (s - PAUSE) / slide * travel
                            } else if s < 2. * PAUSE + slide {
                                travel
                            } else {
                                travel - (s - 2. * PAUSE - slide) / slide * travel
                            };
                            crate::ui::kit::nudge(el, -x, 0.)
                        },
                    ),
            )
            .into_any_element()
    } else {
        frame
            .child(div().flex_1().min_w_0().truncate().child(text))
            .into_any_element()
    }
}

/// The text under a card's picture, inset to line up with the picture's curve.
fn card_text() -> Div {
    div().flex().flex_col().gap(px(4.)).min_w_0().px(px(2.))
}

/// A fixed-height line, so cards in a row stay equal when a line is missing.
fn line(h: f32) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(h))
        .min_w_0()
        .overflow_hidden()
}

/// Text that opens `route` when clicked, without the card under it taking the click.
fn link_text(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    route: Option<Route>,
    root: &WeakEntity<Root>,
) -> gpui::Stateful<Div> {
    let root = root.clone();
    let mut d = div().id(id).min_w_0().truncate().child(text.into());
    if let Some(route) = route {
        d = d
            .hover(|s| s.text_color(theme::text()))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                go(&root, route.clone(), cx);
            });
    }
    d
}

/// A section title: icon, title, and a hairline fading out to the right.
pub fn section(icon: &str, title: impl Into<SharedString>) -> Div {
    section_row(icon, title, None)
}

/// [`section`] with something at its right end (a button, a toggle).
pub fn section_row(
    icon: &str,
    title: impl Into<SharedString>,
    trailing: Option<AnyElement>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .pt(px(28.))
        .pb(px(14.))
        .child(crate::ui::widgets::icon_tile(icon, 30., theme::accent()))
        .child(
            div()
                .flex_none()
                .text_size(px(19.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(theme::S4))
                .h(px(1.))
                .bg(gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(theme::ink(0.13), 0.),
                    gpui::linear_color_stop(theme::ink(0.), 1.),
                )),
        )
        .when_some(trailing, |d, t| d.child(div().flex_none().child(t)))
}

/// A sideways-scrolling row of `item_w` cards, held to its column's width (overflow is cut, not widening the page).
pub fn rail(
    id: impl Into<SharedString>,
    handle: &ScrollHandle,
    item_w: f32,
    items: Vec<AnyElement>,
) -> Div {
    let id: SharedString = id.into();
    // Room above and below for a hovered card's grown picture.
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .py(px(8.))
        .my(px(-8.))
        .child(
            div()
                .id(id)
                .w_full()
                .flex()
                .gap(px(theme::S4))
                .overflow_x_scroll()
                // The wheel keeps scrolling the page; sideways only on a sideways swipe (or the arrows).
                .map(|mut d| {
                    d.style().restrict_scroll_to_axis = Some(true);
                    d
                })
                .track_scroll(handle)
                .children(
                    items
                        .into_iter()
                        .map(|item| div().flex_none().w(px(item_w)).child(item)),
                ),
        )
}

/// A [`rail`]'s back / forward buttons, a page at a time; dimmed at the ends.
pub fn rail_arrows(id: impl Into<SharedString>, handle: &ScrollHandle) -> Div {
    let id: SharedString = id.into();
    let max = f32::from(handle.max_offset().width);
    let at = -f32::from(handle.offset().x);
    let arrow = |forward: bool| {
        let handle = handle.clone();
        let (icon, tip, end) = if forward {
            ("chevron-right", t("next"), max > 0. && at >= max - 1.)
        } else {
            ("chevron-left", t("previous"), at <= 1.)
        };
        kit::icon_button(
            SharedString::from(format!("{id}-{}", if forward { "next" } else { "prev" })),
            icon,
            tip,
        )
        .when(end, |b| b.opacity(0.35))
        .on_click(move |_, window, _| {
            let page = f32::from(handle.bounds().size.width) * 0.85;
            let max = f32::from(handle.max_offset().width);
            let offset = handle.offset();
            let x = f32::from(offset.x) + if forward { -page } else { page };
            handle.set_offset(gpui::point(px(x.clamp(-max, 0.)), offset.y));
            window.refresh();
        })
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(arrow(false))
        .child(arrow(true))
}

/// An empty or error state (`kit::empty` / `kit::error`) on a glass panel.
pub fn state_panel(state: impl IntoElement) -> Div {
    theme::glass_card_r(theme::R_PANEL).w_full().child(state)
}

/// Placeholders laid out like the coming grid, in the cards' shells.
pub fn skeleton_grid(id: &str, columns: usize, count: usize, shape: kit::Shape) -> Div {
    let items: Vec<AnyElement> = (0..count)
        .map(|i| skeleton_card(&format!("{id}-{i}"), shape))
        .collect();
    if matches!(shape, kit::Shape::Row) {
        div().flex().flex_col().gap(px(theme::S2)).children(items)
    } else {
        grid(columns, items)
    }
}

/// A card's skeleton with the card's own shell, picture and line heights, so the page doesn't jump.
fn skeleton_card(id: &str, shape: kit::Shape) -> AnyElement {
    use kit::Aspect as _;
    let name = |s: &str| ElementId::Name(format!("{id}-{s}").into());
    let bar = |s: &str, h: f32, w: gpui::Length, bar_h: f32| {
        line(h).child(ui::skeleton(name(s), w, px(bar_h), bar_h / 2.))
    };
    let shell = || div().flex().flex_col().gap(px(10.));
    let picture = |ratio: f32| {
        div().w_full().aspect(ratio).child(ui::skeleton(
            name("pic"),
            relative(1.),
            relative(1.),
            PIC_R,
        ))
    };
    // The stream card's text: channel and category, title (see `stream_text`).
    let stream_text = || {
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w_0()
            .flex_1()
            .child(bar("n", 20., relative(0.55).into(), 11.))
            .child(bar("t", 20., relative(0.85).into(), 10.))
    };
    match shape {
        kit::Shape::Stream => shell()
            .child(picture(16. / 9.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(2.))
                    .child(ui::skeleton(name("av"), px(36.), px(36.), 18.))
                    .child(stream_text()),
            )
            .into_any_element(),
        kit::Shape::Category => shell()
            .child(picture(3. / 4.))
            .child(
                card_text()
                    .gap(px(3.))
                    .child(bar("t", 20., relative(0.8).into(), 11.))
                    .child(bar("v", 18., relative(0.45).into(), 9.))
                    .child(
                        line(22.)
                            .pt(px(2.))
                            .gap_1()
                            .child(ui::skeleton(name("c1"), px(52.), px(18.), 9.))
                            .child(ui::skeleton(name("c2"), px(40.), px(18.), 9.)),
                    ),
            )
            .into_any_element(),
        kit::Shape::Clip => shell()
            .child(picture(16. / 9.))
            .child(
                card_text()
                    .gap(px(2.))
                    .child(bar("t", 20., relative(0.85).into(), 11.))
                    .child(bar("n", 22., relative(0.4).into(), 10.))
                    .child(bar("m", 18., relative(0.6).into(), 9.)),
            )
            .into_any_element(),
        kit::Shape::Row => theme::glass_card_r(CARD_R)
            .flex()
            .items_center()
            .gap(px(theme::S4))
            .p(px(CARD_PAD))
            .child(div().w(px(220.)).flex_none().child(picture(16. / 9.)))
            .child(ui::skeleton(name("av"), px(40.), px(40.), 20.))
            .child(stream_text().gap(px(4.)))
            .child(div().flex_none().pr(px(theme::S4)).child(ui::skeleton(
                name("v"),
                px(56.),
                px(12.),
                6.,
            )))
            .into_any_element(),
    }
}

/// One row of stream card skeletons (the home page's category rows).
pub fn skeleton_cards(id: &str, count: usize) -> Vec<AnyElement> {
    (0..count)
        .map(|i| skeleton_card(&format!("{id}-{i}"), kit::Shape::Stream))
        .collect()
}

/// A Lucide icon from the app's assets, for gpui-component menus.
#[derive(Clone, Copy)]
pub struct Lucide(pub &'static str);

impl gpui_component::IconNamed for Lucide {
    fn path(self) -> SharedString {
        format!("icons/{}.svg", self.0).into()
    }
}

/// A right-click menu entry: icon, label and action.
pub type MenuItem = (
    &'static str,
    SharedString,
    Rc<dyn Fn(&mut Window, &mut App)>,
);

pub fn copy_item(url: String) -> MenuItem {
    (
        "link",
        t("copy_link"),
        Rc::new(move |_, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
        }),
    )
}

pub fn open_item(url: String) -> MenuItem {
    (
        "external-link",
        "kick.com".into(),
        Rc::new(move |_, cx: &mut App| cx.open_url(&url)),
    )
}

/// "Hide <category>" everywhere; pages filter it out on their next draw.
pub fn hide_item(category: &str) -> Option<MenuItem> {
    if category.is_empty() {
        return None;
    }
    let name = category.to_string();
    Some((
        "eye-off",
        tf("hide_category_named", &[&category]),
        Rc::new(move |_, cx: &mut App| {
            prefs::hide_category(&name);
            cx.refresh_windows();
        }),
    ))
}

/// `card` with a right-click menu of `items`, under its own id (the menu keeps state per id).
pub fn with_menu(
    id: impl Into<ElementId>,
    card: gpui::Stateful<Div>,
    items: Vec<MenuItem>,
) -> AnyElement {
    let items = Rc::new(items);
    div()
        .id(id)
        .child(card.context_menu(move |mut menu, _, _| {
            for (icon, label, action) in items.iter() {
                let action = action.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .icon(Lucide(icon))
                        .on_click(move |_, window, cx| action(window, cx)),
                );
            }
            menu
        }))
        .into_any_element()
}

pub fn channel_url(slug: &str) -> String {
    format!("https://kick.com/{slug}")
}
pub fn category_url(slug: &str) -> String {
    format!("https://kick.com/category/{slug}")
}
pub fn vod_url(channel: &str, uuid: &str) -> String {
    format!("https://kick.com/{channel}/videos/{uuid}")
}
pub fn clip_url(channel: &str, id: &str) -> String {
    format!("https://kick.com/{channel}/clips/{id}")
}

/// Whether a list scrolled by `handle` is within a screen of its end (time to load more).
pub fn near_bottom(handle: &ScrollHandle) -> bool {
    let max = f32::from(handle.max_offset().height);
    let scrolled = -f32::from(handle.offset().y);
    max > 0. && scrolled >= max - 700.
}

/// The saved Grid / List switch over stream lists.
pub fn layout_toggle() -> Div {
    let list = prefs::list_layout();
    let option =
        |id: &'static str, icon: &'static str, tip: SharedString, active: bool, as_list: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(px(34.))
                .h(px(28.))
                .rounded_full()
                .border_1()
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme::glass_fill_hover())
                        .border_color(theme::edge_strong())
                })
                .when(!active, |d| {
                    d.border_color(gpui::transparent_black())
                        .hover(|s| s.bg(theme::hover()))
                })
                .child(ui::icon(icon, 15.).text_color(if active {
                    theme::accent()
                } else {
                    theme::muted()
                }))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .on_click(move |_, _, cx| {
                    prefs::set_list_layout(as_list);
                    cx.refresh_windows();
                })
        };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded_full()
        .bg(theme::field())
        .border_1()
        .border_color(theme::edge())
        .child(option(
            "layout-grid",
            "layout-grid",
            t("view_grid"),
            !list,
            false,
        ))
        .child(option(
            "layout-list",
            "layout-list",
            t("view_list"),
            list,
            true,
        ))
}

/// Skeletons shaped like [`streams`] (grid or list, as chosen).
pub fn streams_skeleton(id: &'static str, window: &Window) -> Div {
    if prefs::list_layout() {
        skeleton_grid(id, 1, 6, kit::Shape::Row)
    } else {
        let columns = columns(window, 300.);
        skeleton_grid(id, columns, columns * 2, kit::Shape::Stream)
    }
}

/// Live streams as a grid or a list, without hidden categories when `filter_hidden`.
#[track_caller]
pub fn streams(
    prefix: &'static str,
    list: &[Stream],
    filter_hidden: bool,
    window: &Window,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> Div {
    let shown: Vec<&Stream> = list
        .iter()
        .filter(|s| !filter_hidden || !prefs::is_hidden(&s.category))
        .collect();
    if prefs::list_layout() {
        let mut rows = div().flex().flex_col().gap(px(theme::S2));
        for (i, s) in shown.into_iter().enumerate() {
            rows = rows.child(stream_row((prefix, i), s, root, cx));
        }
        rows
    } else {
        let count = shown.len();
        grid_lazy_at(
            std::panic::Location::caller(),
            columns(window, 300.),
            count,
            &mut |i| stream_card((prefix, i), shown[i], root, cx),
        )
    }
}

/// A card as its own cached view: hovering redraws that card alone, the rest of the grid is reused.
pub struct Piece {
    build: Box<dyn Fn(&mut Window, &mut App) -> AnyElement>,
    kind: &'static str,
    /// As last laid out: a cached view takes its size from its style, not from what it draws.
    height: Option<Pixels>,
}

impl Render for Piece {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = (self.build)(window, cx);
        let (me, known, kind) = (cx.entity().downgrade(), self.height, self.kind);
        // It fades in inside the view, so the fade is redrawn to the end.
        let card = div().w_full().child(card).with_animation(
            "piece-in",
            gpui::Animation::new(std::time::Duration::from_millis(220))
                .with_easing(gpui::ease_in_out),
            |d, t| d.opacity(t),
        );
        div().relative().w_full().child(card).child(
            canvas(
                move |bounds, _, cx| {
                    let height = bounds.size.height;
                    TYPICAL.with(|t| t.borrow_mut().insert(kind, height));
                    if known != Some(height) {
                        cx.defer(move |cx| {
                            let _ = me.update(cx, |piece, cx| {
                                piece.height = Some(height);
                                cx.notify();
                            });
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
    }
}

struct Pool {
    /// By key and content hash: a card whose content changes is a new piece.
    pieces: std::collections::HashMap<(String, u64), (Entity<Piece>, std::time::Instant)>,
    swept: std::time::Instant,
}

thread_local! {
    static POOL: std::cell::RefCell<Option<Pool>> = const { std::cell::RefCell::new(None) };
    /// Last height per card kind, for a new card's first frame (cards of a kind are alike).
    static TYPICAL: std::cell::RefCell<std::collections::HashMap<&'static str, Pixels>> = std::cell::RefCell::new(Default::default());
}

/// `build`'s card as a cached piece under `key` (unique on the page) for `content`.
fn cached<C: std::hash::Hash>(
    kind: &'static str,
    key: &ElementId,
    content: &C,
    cx: &mut App,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> AnyElement {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut h);
    let key = (format!("{kind}/{key}"), h.finish());
    let now = std::time::Instant::now();
    let found = POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let pool = pool.get_or_insert_with(|| Pool {
            pieces: Default::default(),
            swept: now,
        });
        // Pieces not drawn for a while go (a page left, a list restarted).
        if now.duration_since(pool.swept) > std::time::Duration::from_secs(10) {
            pool.swept = now;
            pool.pieces.retain(|_, (_, used)| {
                now.duration_since(*used) < std::time::Duration::from_secs(30)
            });
        }
        pool.pieces.get_mut(&key).map(|(piece, used)| {
            *used = now;
            piece.clone()
        })
    });
    let piece = found.unwrap_or_else(|| {
        let piece = cx.new(|_| Piece {
            build: Box::new(build),
            kind,
            height: None,
        });
        POOL.with(|pool| {
            if let Some(pool) = pool.borrow_mut().as_mut() {
                pool.pieces.insert(key, (piece.clone(), now));
            }
        });
        piece
    });
    let height = piece
        .read(cx)
        .height
        .or_else(|| TYPICAL.with(|t| t.borrow().get(kind).copied()))
        .unwrap_or(px(0.));
    AnyView::from(piece)
        .cached(StyleRefinement::default().w_full().h(height))
        .into_any_element()
}

fn stream_menu(s: &Stream) -> Vec<MenuItem> {
    let mut items = vec![
        copy_item(channel_url(&s.slug)),
        open_item(channel_url(&s.slug)),
    ];
    items.extend(hide_item(&s.category));
    items
}

/// `key` is the card's id, under which its preview plays while hovered.
fn stream_picture(s: &Stream, key: &str, cx: &mut App) -> Div {
    picture(&s.thumbnail, 9. / 16., cx)
        .children(crate::player::card_preview::over(key, PIC_R, cx))
        .child(
            div().absolute().top_2().left_2().child(
                over_pill(None, crate::format_count(s.viewers))
                    .child(div().size(px(7.)).rounded_full().bg(theme::live()))
                    .flex_row_reverse()
                    .gap(px(5.)),
            ),
        )
        .when(!s.language.is_empty(), |p| {
            p.child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .child(over_pill(None, language_name(&s.language))),
            )
        })
        // Opened, the stream grows from here.
        .child(crate::player::stream_zoom::spot(&s.slug, &s.thumbnail))
}

/// A stream's language by its own name ("Türkçe"), or its code when unknown.
fn language_name(code: &str) -> SharedString {
    crate::ui::filter_bar::language_name(code)
}

fn clickable_avatar(
    s: &Stream,
    size: f32,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> gpui::Stateful<Div> {
    let root = root.clone();
    let channel = Route::Channel {
        slug: s.slug.clone(),
    };
    div()
        .id("avatar")
        .flex_none()
        .rounded_full()
        .child(kit::avatar(&s.avatar, size, true, cx))
        .hover(|d| d.opacity(0.85))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            go(&root, channel.clone(), cx);
        })
}

/// Title, channel and category, each line always present so every card in a row is the same height.
fn stream_text(s: &Stream, group: &'static str, root: &WeakEntity<Root>, cx: &mut App) -> Div {
    let category =
        (!s.category.is_empty() && !s.category_slug.is_empty()).then(|| Route::Category {
            slug: s.category_slug.clone(),
        });
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_w_0()
        .flex_1()
        .child(
            line(20.)
                .gap(px(4.))
                .text_sm()
                .child(
                    link_text(
                        "name",
                        s.name.clone(),
                        Some(Route::Channel {
                            slug: s.slug.clone(),
                        }),
                        root,
                    )
                    .flex_none()
                    .max_w(relative(0.6))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text())
                    .group_hover(group, |st| st.text_color(theme::accent())),
                )
                .when(s.verified, |d| d.children(kit::verified(14., cx)))
                .when(!s.category.is_empty(), |d| {
                    d.child(div().flex_none().text_color(theme::dim()).child("·"))
                        .child(
                            link_text("cat", s.category.clone(), category, root)
                                .text_color(theme::muted()),
                        )
                }),
        )
        .child(
            line(20.)
                .text_sm()
                .text_color(theme::muted())
                .child(div().min_w_0().truncate().child(s.title.clone())),
        )
}

/// A live stream card; right-click: copy link, open, hide.
pub fn stream_card(
    id: impl Into<ElementId>,
    s: &Stream,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> AnyElement {
    let (id, item, root) = (id.into(), s.clone(), root.clone());
    cached("stream", &id.clone(), s, cx, move |window, cx| {
        stream_card_now(id.clone(), &item, &root, window, cx)
    })
}

fn stream_card_now(
    id: impl Into<ElementId>,
    s: &Stream,
    root: &WeakEntity<Root>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let watch = Route::Watch {
        slug: s.slug.clone(),
    };
    let root_w = root.clone();
    let id: ElementId = id.into();
    let key = SharedString::from(id.to_string());
    let (hover_key, channel_id, view) = (key.clone(), s.channel_id, window.current_view());
    let card = card_shell("card", "stream-card")
        .on_hover(move |hovered, _, cx| {
            grow_hover(&hover_key, *hovered, view, cx);
            crate::player::card_preview::hover(hover_key.clone(), channel_id, *hovered, cx)
        })
        .on_click(move |_, _, cx| {
            crate::player::card_preview::close(cx);
            go(&root_w, watch.clone(), cx)
        })
        .child(growing(
            stream_picture(s, &key, cx),
            9. / 16.,
            grown(&key, window),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(2.))
                .child(clickable_avatar(s, 36., root, cx))
                .child(stream_text(s, "stream-card", root, cx)),
        );
    with_menu(id, card, stream_menu(s))
}

/// The list form of [`stream_card`]: a thumbnail beside the text, tags and viewers.
pub fn stream_row(
    id: impl Into<ElementId>,
    s: &Stream,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> AnyElement {
    let (id, item, root) = (id.into(), s.clone(), root.clone());
    cached("stream-row", &id.clone(), s, cx, move |_, cx| {
        stream_row_now(id.clone(), &item, &root, cx)
    })
}

fn stream_row_now(
    id: impl Into<ElementId>,
    s: &Stream,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> AnyElement {
    let watch = Route::Watch {
        slug: s.slug.clone(),
    };
    let root_w = root.clone();
    let id: ElementId = id.into();
    let key = SharedString::from(id.to_string());
    let (hover_key, channel_id) = (key.clone(), s.channel_id);
    let mut tags = div().flex().gap_1().overflow_hidden();
    for tag in s.tags.iter().take(4) {
        tags = tags.child(kit::soft_chip(tag.clone()));
    }
    let card = theme::glass_card_r(CARD_R)
        .id("card")
        .group("stream-row")
        .flex()
        .items_center()
        .gap(px(theme::S4))
        .p(px(CARD_PAD))
        .cursor_pointer()
        .hover(theme::lift)
        .on_hover(move |hovered, _, cx| {
            crate::player::card_preview::hover(hover_key.clone(), channel_id, *hovered, cx)
        })
        .on_click(move |_, _, cx| {
            crate::player::card_preview::close(cx);
            go(&root_w, watch.clone(), cx)
        })
        .child(
            div()
                .w(px(220.))
                .flex_none()
                .child(stream_picture(s, &key, cx)),
        )
        .child(clickable_avatar(s, 40., root, cx))
        .child(
            stream_text(s, "stream-row", root, cx)
                .gap(px(4.))
                .child(tags),
        )
        .child(
            div()
                .flex_none()
                .pr(px(theme::S4))
                .child(kit::meta("eye", viewers(s.viewers))),
        );
    with_menu(id, card, stream_menu(s))
}

/// A category card; right-click copies its link or hides it.
pub fn category_card(
    id: impl Into<ElementId>,
    c: &Category,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> AnyElement {
    let (id, item, root) = (id.into(), c.clone(), root.clone());
    cached("category", &id.clone(), c, cx, move |window, cx| {
        category_card_now(id.clone(), &item, &root, window, cx)
    })
}

fn category_card_now(
    id: impl Into<ElementId>,
    c: &Category,
    root: &WeakEntity<Root>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let route = Route::Category {
        slug: c.slug.clone(),
    };
    let root = root.clone();
    let mut tags = line(22.).gap_1();
    for tag in c.tags.iter().take(2) {
        tags = tags.child(kit::soft_chip(tag.clone()));
    }
    let name_key = SharedString::from(format!("category-{}", c.slug));
    let id: ElementId = id.into();
    let (marquee_on, grow_key, view) = (
        marquee_hover(name_key.clone()),
        SharedString::from(id.to_string()),
        window.current_view(),
    );
    let amount = grown(&grow_key, window);
    let card = card_shell("card", "category-card")
        .on_hover(move |hovered, window, cx| {
            grow_hover(&grow_key, *hovered, view, cx);
            marquee_on(hovered, window, cx)
        })
        .on_click(move |_, _, cx| go(&root, route.clone(), cx))
        .child(growing(picture(&c.image, 4. / 3., cx), 4. / 3., amount))
        .child(
            card_text()
                .gap(px(3.))
                .child(
                    line(20.)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .group_hover("category-card", |s| s.text_color(theme::accent()))
                        .child(marquee(name_key, c.name.clone().into())),
                )
                .when_some(c.viewers, |d, v| {
                    d.child(
                        line(18.)
                            .gap(px(6.))
                            .text_xs()
                            .text_color(theme::muted())
                            .child(div().size(px(6.)).rounded_full().bg(theme::live()))
                            .child(viewers(v)),
                    )
                    // The tags line is kept even when empty so cards in a row stay alike.
                    .child(tags.pt(px(2.)))
                }),
        );
    let mut items = vec![copy_item(category_url(&c.slug))];
    items.extend(hide_item(&c.name));
    with_menu(id, card, items)
}

pub fn vod_card(
    id: impl Into<ElementId>,
    v: &Vod,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> AnyElement {
    let (id, item, root) = (id.into(), v.clone(), root.clone());
    cached("vod", &id.clone(), v, cx, move |window, cx| {
        vod_card_now(id.clone(), &item, &root, window, cx)
    })
}

fn vod_card_now(
    id: impl Into<ElementId>,
    v: &Vod,
    root: &WeakEntity<Root>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let route = Route::Vod(VodTarget::Video {
        uuid: v.uuid.clone(),
        channel_slug: v.channel_slug.clone(),
    });
    let root = root.clone();
    let mut picture = picture(&v.thumbnail, 9. / 16., cx).child(
        div()
            .absolute()
            .bottom_2()
            .left_2()
            .child(over_pill(Some("eye"), crate::format_count(v.views))),
    );
    if v.duration_ms > 0 {
        picture = picture.child(div().absolute().bottom_2().right_2().child(over_pill(
            Some("clock"),
            format::format_duration_ms(v.duration_ms),
        )));
    }
    let picture = picture.child(picture_probe(&v.thumbnail));
    let date = ago(&v.date);
    let thumb = v.thumbnail.clone();
    let id: ElementId = id.into();
    let (grow_key, view) = (SharedString::from(id.to_string()), window.current_view());
    let amount = grown(&grow_key, window);
    let card = card_shell("card", "vod-card")
        .on_hover(move |hovered, _, cx| grow_hover(&grow_key, *hovered, view, cx))
        .on_click(move |_, _, cx| {
            launch_flight(&thumb);
            go(&root, route.clone(), cx)
        })
        .child(growing(picture, 9. / 16., amount))
        .child(
            card_text()
                .child(
                    // Two lines' room, whatever the title's length.
                    div()
                        .h(px(40.))
                        .text_sm()
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_clamp(2)
                        .text_ellipsis()
                        .group_hover("vod-card", |s| s.text_color(theme::accent()))
                        .child(v.shown_title()),
                )
                .child(
                    line(24.)
                        .gap(px(theme::S2))
                        .when(!date.is_empty(), |d| {
                            d.child(kit::meta("calendar", date).text_xs())
                        })
                        .when(!v.category.is_empty(), |d| {
                            d.child(kit::soft_chip(v.category.clone()).truncate())
                        }),
                ),
        );
    with_menu(
        id,
        card,
        vec![
            copy_item(vod_url(&v.channel_slug, &v.uuid)),
            open_item(vod_url(&v.channel_slug, &v.uuid)),
        ],
    )
}

/// A clip card; the channel links to its page unless `show_channel` is off.
pub fn clip_card(
    id: impl Into<ElementId>,
    c: &Clip,
    show_channel: bool,
    root: &WeakEntity<Root>,
    cx: &mut App,
) -> AnyElement {
    let (id, item, root) = (id.into(), c.clone(), root.clone());
    cached(
        "clip",
        &id.clone(),
        &(c, show_channel),
        cx,
        move |window, cx| clip_card_now(id.clone(), &item, show_channel, &root, window, cx),
    )
}

fn clip_card_now(
    id: impl Into<ElementId>,
    c: &Clip,
    show_channel: bool,
    root: &WeakEntity<Root>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let route = Route::Vod(VodTarget::Clip {
        id: c.id.clone(),
        channel_slug: c.channel_slug.clone(),
    });
    let root_c = root.clone();
    let picture = picture(&c.thumbnail, 9. / 16., cx)
        .child(
            div()
                .absolute()
                .top_2()
                .left_2()
                .child(over_pill(Some("scissors"), t("category_clip"))),
        )
        .child(
            div()
                .absolute()
                .bottom_2()
                .left_2()
                .child(over_pill(Some("eye"), crate::format_count(c.views))),
        )
        .child(
            div()
                .absolute()
                .bottom_2()
                .right_2()
                .child(over_pill(None, format::format_duration_short(c.duration))),
        )
        .child(picture_probe(&c.thumbnail));
    let thumb = c.thumbnail.clone();
    let by = if c.clipper.is_empty() {
        String::new()
    } else {
        tf("clipped_by", &[&c.clipper]).to_string()
    };
    let meta = [by, ago(&c.date)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let id: ElementId = id.into();
    let (grow_key, view) = (SharedString::from(id.to_string()), window.current_view());
    let amount = grown(&grow_key, window);
    let card = card_shell("card", "clip-card")
        .on_hover(move |hovered, _, cx| grow_hover(&grow_key, *hovered, view, cx))
        .on_click(move |_, _, cx| {
            launch_flight(&thumb);
            go(&root_c, route.clone(), cx)
        })
        .child(growing(picture, 9. / 16., amount))
        .child(
            card_text()
                .gap(px(2.))
                .child(
                    line(20.)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .group_hover("clip-card", |s| s.text_color(theme::accent()))
                        .child(div().min_w_0().truncate().child(c.shown_title())),
                )
                .child(
                    line(22.)
                        .when(show_channel, |d| {
                            d.child(
                                link_text(
                                    "name",
                                    c.channel_name.clone(),
                                    Some(Route::Channel {
                                        slug: c.channel_slug.clone(),
                                    }),
                                    root,
                                )
                                .text_sm()
                                .text_color(theme::muted()),
                            )
                        })
                        .when(!show_channel && !c.category.is_empty(), |d| {
                            d.child(kit::soft_chip(c.category.clone()).truncate())
                        }),
                )
                .child(
                    line(18.)
                        .text_xs()
                        .text_color(theme::dim())
                        .child(div().min_w_0().truncate().child(meta)),
                ),
        );
    let mut items = vec![
        copy_item(clip_url(&c.channel_slug, &c.id)),
        open_item(clip_url(&c.channel_slug, &c.id)),
    ];
    items.extend(hide_item(&c.category));
    with_menu(id, card, items)
}
