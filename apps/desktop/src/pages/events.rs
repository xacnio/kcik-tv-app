//! Events, like kick.com/events: the featured live event, other live ones, upcoming ones with reminders
//! and today's top event clips, from web.kick.com `api/v1/events/*`.

use crate::ui::cards;
use crate::system::i18n::t;
use crate::root::{Root, Route, go};
use crate::player::vod::VodTarget;
use crate::{ui::kit, system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::AnimationExt;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, Render, ScrollHandle,
    SharedString, Styled, WeakEntity, Window, div, prelude::*, px,
};
use kciktv_core::api_events::{EventClip, EventStatus, KickEvent};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The last fetch, kept when the page closes so reopening shows it at once; refetched past [`FRESH`].
#[derive(Clone, Default)]
struct Data {
    /// Kick's featured events; the first is the hero.
    featured: Vec<KickEvent>,
    live: Vec<KickEvent>,
    live_next: Option<String>,
    upcoming: Vec<KickEvent>,
    clips: Vec<EventClip>,
}

struct Cached {
    language: String,
    at: Instant,
    data: Data,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
const FRESH: Duration = Duration::from_secs(120);

pub struct EventsPage {
    root: WeakEntity<Root>,
    data: Data,
    loading: bool,
    loading_more: bool,
    loaded: bool,
    error: Option<String>,
    /// Events the user set reminders for, and the ones being changed.
    reminders: HashSet<String>,
    reminding: HashSet<String>,
    epoch: u64,
    scroll: ScrollHandle,
    /// Each sliding row's first shown card, and which way it last moved (for the slide-in).
    offsets: [usize; 3],
    moved: [i8; 3],
}

#[derive(Clone, Copy)]
enum Slider {
    Live,
    Upcoming,
    Clips,
}

impl EventsPage {
    pub fn new(root: WeakEntity<Root>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = EventsPage {
            root,
            data: Data::default(),
            loading: false,
            loading_more: false,
            loaded: false,
            error: None,
            reminders: HashSet::new(),
            reminding: HashSet::new(),
            epoch: session::epoch(),
            scroll: ScrollHandle::new(),
            offsets: [0; 3],
            moved: [0; 3],
        };
        let language = crate::system::i18n::language().to_string();
        let fresh = match CACHE
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.language == language)
        {
            Some(c) => {
                page.data = c.data.clone();
                page.loaded = true;
                c.at.elapsed() < FRESH
            }
            None => false,
        };
        if fresh {
            page.load_reminders(cx);
        } else {
            page.load(cx);
        }
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let language = crate::system::i18n::language().to_string();
        let lang = language.clone();
        let fetch = rt::spawn(async move {
            let api = rt::api();
            let (featured, live, upcoming, clips) = tokio::join!(
                api.events(EventStatus::Featured, None, &lang),
                api.events(EventStatus::Live, None, &lang),
                api.events(EventStatus::Upcoming, None, &lang),
                api.event_clips("day")
            );
            (live, featured, upcoming, clips)
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.loading = false;
                match result {
                    Some((Ok(live), featured, upcoming, clips)) => {
                        page.data = Data {
                            featured: featured.map(|p| p.events).unwrap_or_else(|e| {
                                log::warn!("featured events: {e}");
                                Vec::new()
                            }),
                            live: live.events,
                            live_next: live.next_cursor.filter(|c| !c.is_empty()),
                            upcoming: upcoming.map(|p| p.events).unwrap_or_else(|e| {
                                log::warn!("upcoming events: {e}");
                                Vec::new()
                            }),
                            clips: clips.unwrap_or_else(|e| {
                                log::warn!("event clips: {e}");
                                Vec::new()
                            }),
                        };
                        page.loaded = true;
                        page.error = None;
                        *CACHE.lock().unwrap() = Some(Cached {
                            language,
                            at: Instant::now(),
                            data: page.data.clone(),
                        });
                        page.load_reminders(cx);
                    }
                    Some((Err(e), _, _, _)) => page.error = Some(e.to_string()),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some(cursor) = self.data.live_next.clone() else {
            return;
        };
        if self.loading_more {
            return;
        }
        self.loading_more = true;
        let lang = crate::system::i18n::language().to_string();
        let fetch = rt::spawn(async move {
            rt::api()
                .events(EventStatus::Live, Some(cursor), &lang)
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.loading_more = false;
                if let Some(Ok(more)) = result {
                    let seen: HashSet<String> =
                        page.data.live.iter().map(|e| e.id.clone()).collect();
                    page.data
                        .live
                        .extend(more.events.into_iter().filter(|e| !seen.contains(&e.id)));
                    page.data.live_next = more.next_cursor.filter(|c| !c.is_empty());
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Which upcoming events have reminders (one request each, as Kick's page does).
    fn load_reminders(&mut self, cx: &mut Context<Self>) {
        if !session::signed_in() {
            return;
        }
        let ids: Vec<String> = self.data.upcoming.iter().map(|e| e.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        let epoch = session::epoch();
        let fetch = rt::spawn(async move {
            let api = rt::api();
            let mut on = Vec::new();
            for id in ids {
                if let Ok(true) = api.event_reminder(&id).await {
                    on.push(id);
                }
            }
            on
        });
        cx.spawn(async move |this, cx| {
            let on = fetch.await.unwrap_or_default();
            let _ = this.update(cx, |page, cx| {
                if page.epoch == epoch {
                    page.reminders = on.into_iter().collect();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Moves a row a page on (`dir` 1) or back (-1); at the end of the live row, fetches more first.
    fn step(&mut self, slider: Slider, dir: i8, len: usize, per: usize, cx: &mut Context<Self>) {
        let i = slider as usize;
        let off = self.offsets[i];
        let next = if dir > 0 {
            off + per
        } else {
            off.saturating_sub(per)
        };
        if dir > 0
            && next + per > len
            && matches!(slider, Slider::Live)
            && self.data.live_next.is_some()
        {
            self.load_more(cx);
        }
        self.offsets[i] = if dir > 0 {
            next.min(len.saturating_sub(1))
        } else {
            next
        };
        self.moved[i] = dir;
        cx.notify();
    }

    /// A row's heading with its arrows and position (`4–6 / 20`); returns the first card to show.
    fn slider_head(
        &mut self,
        slider: Slider,
        icon: &str,
        title: SharedString,
        len: usize,
        per: usize,
        more: bool,
        cx: &mut Context<Self>,
    ) -> (gpui::Div, usize) {
        let i = slider as usize;
        // Snapped to a whole page and in range (the window may have resized or the list shrunk).
        let last = len.saturating_sub(1) / per.max(1) * per.max(1);
        let off = (self.offsets[i] / per.max(1) * per.max(1)).min(last);
        self.offsets[i] = off;
        let (can_back, can_on) = (off > 0, off + per < len || more);
        let arrow = |id: &'static str, icon: &'static str, on: bool| {
            div()
                .id((id, i))
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded_full()
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .when(on, |d| {
                    d.cursor_pointer().hover(|s| {
                        s.bg(theme::glass_fill_hover())
                            .border_color(theme::edge_strong())
                    })
                })
                .child(ui::icon(icon, 16.).text_color(if on {
                    theme::text()
                } else {
                    theme::dim()
                }))
        };
        let shown = format!(
            "{}–{} / {len}{}",
            off + 1,
            (off + per).min(len),
            if more { "+" } else { "" }
        );
        let arrows = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .text_xs()
                    .font_family(theme::FONT_MONO)
                    .text_color(theme::dim())
                    .child(shown),
            )
            .child(
                arrow("ev-prev", "chevron-left", can_back).when(can_back, |d| {
                    d.on_click(
                        cx.listener(move |p, _: &ClickEvent, _, cx| {
                            p.step(slider, -1, len, per, cx)
                        }),
                    )
                }),
            )
            .child(arrow("ev-next", "chevron-right", can_on).when(can_on, |d| {
                d.on_click(
                    cx.listener(move |p, _: &ClickEvent, _, cx| p.step(slider, 1, len, per, cx)),
                )
            }));
        let arrows = if self.loading_more && matches!(slider, Slider::Live) {
            arrows.child(ui::spinner("ev-more-spin", 16.))
        } else {
            arrows
        };
        (
            cards::section_row(icon, title, Some(arrows.into_any_element())),
            off,
        )
    }

    fn toggle_reminder(&mut self, id: String, cx: &mut Context<Self>) {
        if !session::signed_in() {
            go(&self.root, Route::Login, cx);
            return;
        }
        if !self.reminding.insert(id.clone()) {
            return;
        }
        let on = !self.reminders.contains(&id);
        cx.notify();
        let work = rt::spawn({
            let id = id.clone();
            async move { rt::api().set_event_reminder(&id, on).await }
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |page, cx| {
                page.reminding.remove(&id);
                match result {
                    Some(Ok(())) if on => {
                        page.reminders.insert(id);
                    }
                    Some(Ok(())) => {
                        page.reminders.remove(&id);
                    }
                    Some(Err(e)) => log::warn!("event reminder: {e}"),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// An event opens on its first live stream, else its organiser's channel.
fn event_route(e: &KickEvent) -> Option<Route> {
    if let Some(slug) = e
        .streams
        .iter()
        .find_map(|s| s.channel.as_ref().map(|c| c.slug.clone()))
        .filter(|s| !s.is_empty())
    {
        return Some(Route::Watch { slug });
    }
    e.organiser
        .as_ref()
        .and_then(|o| o.channel.as_ref())
        .map(|c| c.slug.clone())
        .filter(|s| !s.is_empty())
        .map(|slug| Route::Channel { slug })
}

fn local(iso: Option<&str>) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::parse_from_rfc3339(iso?.trim())
        .ok()
        .map(|t| t.with_timezone(&chrono::Local))
}

/// `27 Dec Sat`, or `29 – 30 Dec` for a multi-day event (names in the UI language).
fn date_range(e: &KickEvent) -> Option<SharedString> {
    use chrono::Datelike;
    let start = local(e.start_time.as_deref())?;
    let months = t("month_short");
    let days = t("weekday_short");
    let month = |m: u32| {
        months
            .split(',')
            .nth(m as usize - 1)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let end = local(e.end_time.as_deref())
        .filter(|end| end.date_naive() > start.date_naive() && (*end - start).num_hours() > 20);
    Some(match end {
        Some(end) if end.month() == start.month() => {
            format!("{} – {} {}", start.day(), end.day(), month(start.month())).into()
        }
        Some(end) => format!(
            "{} {} – {} {}",
            start.day(),
            month(start.month()),
            end.day(),
            month(end.month())
        )
        .into(),
        None => {
            let wd = days
                .split(',')
                .nth(start.weekday().num_days_from_monday() as usize)
                .unwrap_or_default()
                .trim()
                .to_string();
            format!("{} {} {wd}", start.day(), month(start.month())).into()
        }
    })
}

/// `8 Sep 2026 19:00`.
fn date_time(iso: Option<&str>) -> Option<SharedString> {
    use chrono::{Datelike, Timelike};
    let at = local(iso)?;
    let months = t("month_short");
    let month = months
        .split(',')
        .nth(at.month() as usize - 1)
        .unwrap_or_default()
        .trim()
        .to_string();
    Some(
        format!(
            "{} {month} {} {:02}:{:02}",
            at.day(),
            at.year(),
            at.hour(),
            at.minute()
        )
        .into(),
    )
}

/// One page of a sliding row: `per` cards from `off` in equal columns, sliding in from the side it moved to.
fn slider_row(
    slider: Slider,
    off: usize,
    per: usize,
    len: usize,
    build: &mut dyn FnMut(usize) -> AnyElement,
) -> AnyElement {
    let mut row = div().flex().gap(px(theme::S4));
    for i in off..off + per {
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .children((i < len).then(|| build(i))),
        );
    }
    row.with_animation(
        SharedString::from(format!("ev-row-{}-{off}", slider as usize)),
        gpui::Animation::new(Duration::from_millis(240)).with_easing(gpui::ease_out_quint()),
        |this, d| crate::ui::kit::nudge(this, (1. - d) * 28., 0.).opacity(0.35 + 0.65 * d),
    )
    .into_any_element()
}

fn host(e: &KickEvent, size: f32, cx: &mut gpui::App) -> Option<gpui::Div> {
    let o = e.organiser.as_ref()?;
    let user = o.user.as_ref()?;
    let verified = o.channel.as_ref().is_some_and(|c| c.verified);
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .min_w_0()
            .child(kit::avatar(
                &crate::ui::images::avatar_or_default(
                    user.profile_picture_url.as_deref().unwrap_or_default(),
                    &user.username,
                ),
                size,
                e.is_live(),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        kit::name_line(user.username.clone(), verified, 14., cx)
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::dim())
                            .child(t("events_host")),
                    ),
            ),
    )
}

/// The overlapping avatars of the live streams, and how many more.
fn faces(e: &KickEvent, cx: &mut gpui::App) -> Option<gpui::Div> {
    let urls: Vec<String> = e
        .streams
        .iter()
        // A streamer without a picture gets Kick's default, not left out.
        .filter_map(|s| {
            s.user.as_ref().map(|u| {
                crate::ui::images::avatar_or_default(u.profile_picture_url.as_deref().unwrap_or_default(), &u.username)
            })
        })
        .take(4)
        .collect();
    let more = (e.num_livestreams.max(e.streams.len() as i64) - urls.len() as i64).max(0);
    if urls.is_empty() {
        return None;
    }
    let mut row = div()
        .flex()
        .items_center()
        .h(px(30.))
        .pl(px(6.))
        .pr(px(10.))
        .rounded_full()
        .bg(theme::alpha(0x000000, 0.35))
        .border_1()
        .border_color(theme::edge());
    for (i, url) in urls.iter().enumerate() {
        row = row.child(
            div()
                .size(px(24.))
                .ml(px(if i == 0 { 0. } else { -8. }))
                .rounded_full()
                .border_1()
                .border_color(theme::alpha(0x000000, 0.6))
                .child(kit::ringed_picture(url, 22., vec![], cx)),
        );
    }
    if more > 0 {
        row = row.child(
            div()
                .pl(px(6.))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .child(format!("+{more}")),
        );
    }
    Some(row)
}

fn open_button(
    id: impl Into<gpui::ElementId>,
    root: &WeakEntity<Root>,
    route: Option<Route>,
) -> AnyElement {
    let root = root.clone();
    match route {
        Some(route) => widgets::primary_button_icon(id, Some("play"), t("events_watch"))
            .on_click(move |_, _, cx| go(&root, route.clone(), cx))
            .into_any_element(),
        None => div().into_any_element(),
    }
}

/// `image` over the right `share` of its parent, faded in from its left edge as Kick masks it. GPUI has
/// no masks, so it's drawn as thin slices of rising opacity.
fn faded_left(image: std::sync::Arc<gpui::Image>, share: f32, radius: f32) -> AnyElement {
    const SLICES: usize = 48;
    let alpha = |f: f32| {
        if f < 0.3 {
            0.6 * f / 0.3
        } else {
            0.6 + 0.4 * (f - 0.3) / 0.7
        }
    };
    // Painted once per slice under a mask on whole device pixels, so slices meet with no seam (a box per
    // slice put each one a rounded pixel off its neighbour).
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let Some(data) = image.clone().get_render_image(window, cx) else {
                return;
            };
            let scale = window.scale_factor();
            let cover = gpui::ObjectFit::Cover.get_bounds(bounds, data.size(0));
            let (x0, x1) = (
                f32::from(bounds.left()) * scale,
                f32::from(bounds.right()) * scale,
            );
            let radius = px(radius);
            for i in 0..SLICES {
                let edge =
                    |k: usize| px((x0 + (x1 - x0) * k as f32 / SLICES as f32).round() / scale);
                let (l, r) = (edge(i), edge(i + 1));
                if r <= l {
                    continue;
                }
                let slice = gpui::Bounds::from_corners(
                    gpui::point(l, bounds.top()),
                    gpui::point(r, bounds.bottom()),
                );
                let f = (i as f32 + 0.5) / SLICES as f32;
                // The last slice rounds the card's right corners.
                let corners = if i + 1 == SLICES {
                    gpui::Corners {
                        top_right: radius,
                        bottom_right: radius,
                        ..Default::default()
                    }
                } else {
                    gpui::Corners::default()
                };
                window.with_content_mask(Some(gpui::ContentMask { bounds: slice }), |window| {
                    window.with_element_opacity(Some(alpha(f)), |window| {
                        let _ = window.paint_image_clipped(
                            cover,
                            Some(if i + 1 == SLICES { slice } else { bounds }),
                            corners,
                            data.clone(),
                            0,
                            false,
                        );
                    })
                });
            }
        },
    )
    .absolute()
    .top_0()
    .bottom_0()
    .right_0()
    .w(gpui::relative(share))
    .into_any_element()
}

/// The hero: the live event's wide art faded in from the left, with its text over it.
fn hero(e: &KickEvent, root: &WeakEntity<Root>, cx: &mut gpui::App) -> AnyElement {
    // Like Kick's page: the promo banner blurred and dimmed behind the card, sharp in its right 8/15
    // (clear at the left edge, 60% at 30% across, full at the right).
    let art = e
        .assets
        .as_ref()
        .and_then(|a| {
            a.promo_banner
                .clone()
                .or(a.background.clone())
                .or(a.banner.clone())
        })
        .unwrap_or_default();
    let (height, sharp_share) = (420., 8. / 15.);
    let mut panel = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(height))
        .rounded(px(theme::R_PANEL))
        .overflow_hidden()
        .bg(gpui::rgb(0x0b0e0f))
        .border_1()
        .border_color(theme::edge());
    if let Some(image) = crate::ui::images::get(&crate::pages::rewards_hub::sized(&art, 1600), cx) {
        panel = panel
            .child(
                gpui::img(image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(theme::R_PANEL))
                    .object_fit(gpui::ObjectFit::Cover)
                    .opacity(0.35),
            )
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    |bounds, _, window, _| {
                        window.paint_backdrop_blur(
                            bounds,
                            gpui::Corners::all(px(theme::R_PANEL)),
                            px(40.),
                        )
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(theme::R_PANEL))
                    .bg(theme::alpha(0x000000, 0.25)),
            )
            .child(faded_left(image, sharp_share, theme::R_PANEL));
    }
    let route = event_route(e);
    let words = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(gpui::relative(0.55))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(theme::S3))
        .px(px(40.))
        .when(e.is_live(), |d| {
            d.child(div().flex().child(kit::live_pill()))
        })
        .child(
            div()
                .text_size(px(40.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .line_height(gpui::relative(1.1))
                .line_clamp(2)
                .child(e.title.clone()),
        )
        .when(!e.description.is_empty(), |d| {
            d.child(
                div()
                    .text_sm()
                    .text_color(theme::muted())
                    .line_clamp(3)
                    .child(e.description.clone()),
            )
        })
        .when_some(date_time(e.start_time.as_deref()), |d, when| {
            d.child(
                widgets::icon_text("calendar", 14., theme::dim(), when)
                    .text_xs()
                    .text_color(theme::dim()),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S4))
                .pt(px(theme::S2))
                .children(host(e, 34., cx))
                .children(faces(e, cx).filter(|_| !e.is_single_channel))
                .child(open_button(
                    SharedString::from(format!("ev-hero-{}", e.id)),
                    root,
                    route.clone(),
                )),
        );
    let root = root.clone();
    div()
        .id(SharedString::from(format!("ev-hero-card-{}", e.id)))
        // Grown like the slider cells: as a percentage of a width sized from its content (the panel has only
        // absolute children), the card collapsed to its borders at some window widths.
        .flex()
        .flex_1()
        .min_w_0()
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            if let Some(r) = route.clone() {
                go(&root, r, cx)
            }
        })
        .child(panel.child(words))
        .into_any_element()
}

fn live_card(e: &KickEvent, root: &WeakEntity<Root>, cx: &mut gpui::App) -> AnyElement {
    let art = e
        .assets
        .as_ref()
        .and_then(|a| {
            a.promo_banner
                .clone()
                .or(a.banner.clone())
                .or(a.thumbnail.clone())
        })
        .unwrap_or_default();
    let route = event_route(e);
    let root = root.clone();
    let viewers = e.view_count.max(
        e.streams
            .iter()
            .filter_map(|s| s.livestream.as_ref())
            .map(|l| l.view_count)
            .sum(),
    );
    div()
        .id(SharedString::from(format!("ev-live-{}", e.id)))
        .group("ev-live")
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .p(px(cards::CARD_PAD))
        .rounded(px(cards::CARD_R))
        .cursor_pointer()
        .hover(|s| s.bg(theme::glass_fill_hover()))
        .on_click(move |_, _, cx| {
            if let Some(r) = route.clone() {
                go(&root, r, cx)
            }
        })
        .child(
            cards::picture(&crate::pages::rewards_hub::sized(&art, 800), 0.5, cx).child(
                div().absolute().top(px(8.)).left(px(8.)).child(
                    cards::over_pill(None, crate::format_count(viewers))
                        .child(div().size(px(6.)).rounded_full().bg(theme::accent())),
                ),
            ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .px(px(4.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(e.title.clone()),
                )
                .children(
                    faces(e, cx)
                        .filter(|_| !e.is_single_channel)
                        .or_else(|| host(e, 26., cx)),
                ),
        )
        .when_some(
            e.category
                .as_ref()
                .map(|c| c.name.clone())
                .filter(|n| !n.is_empty()),
            |d, name| {
                d.child(
                    div()
                        .px(px(4.))
                        .text_xs()
                        .text_color(theme::dim())
                        .child(name),
                )
            },
        )
        .into_any_element()
}

fn upcoming_card(
    e: &KickEvent,
    reminded: bool,
    busy: bool,
    page: gpui::WeakEntity<EventsPage>,
    cx: &mut gpui::App,
) -> AnyElement {
    let tint = e
        .palette
        .as_ref()
        .and_then(|p| p.accent_promo_poster.as_deref())
        .and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok())
        .unwrap_or(0x1f2a44);
    let poster = e
        .assets
        .as_ref()
        .and_then(|a| a.promo_poster.clone().or(a.thumbnail.clone()))
        .unwrap_or_default();
    let mut art = div()
        .flex_none()
        .w(px(128.))
        .h(px(172.))
        .rounded(px(theme::R_MD))
        .overflow_hidden()
        .bg(theme::alpha(0x000000, 0.3));
    if let Some(image) = crate::ui::images::get(&crate::pages::rewards_hub::sized(&poster, 300), cx) {
        art = art.child(
            gpui::img(image)
                .size_full()
                .object_fit(gpui::ObjectFit::Cover),
        );
    }
    let id = e.id.clone();
    let remind = if busy {
        widgets::busy_button(
            SharedString::from(format!("ev-remind-{}", e.id)),
            t("events_remind"),
        )
        .into_any_element()
    } else {
        div()
            .id(SharedString::from(format!("ev-remind-{}", e.id)))
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(30.))
            .px(px(12.))
            .rounded_full()
            .cursor_pointer()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .when(reminded, |d| d.bg(theme::alpha(0xffffff, 0.16)))
            .hover(|s| s.bg(theme::alpha(0xffffff, 0.12)))
            .child(
                ui::icon(if reminded { "bell-ring" } else { "bell" }, 15.)
                    .text_color(gpui::white()),
            )
            .child(if reminded {
                t("events_reminding")
            } else {
                t("events_remind")
            })
            .on_click(move |_, _, cx| {
                let id = id.clone();
                let _ = page.update(cx, |p, cx| p.toggle_reminder(id, cx));
            })
            .into_any_element()
    };
    let body = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(theme::S2))
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .line_clamp(2)
                .child(e.title.clone()),
        )
        .when(!e.description.is_empty(), |d| {
            d.child(
                div()
                    .text_sm()
                    .text_color(theme::muted())
                    .line_clamp(2)
                    .child(e.description.clone()),
            )
        })
        .child(div().flex_1())
        .children(host(e, 26., cx))
        .when_some(
            e.category
                .as_ref()
                .map(|c| c.name.clone())
                .filter(|n| !n.is_empty()),
            |d, name| d.child(div().text_xs().text_color(theme::dim()).child(name)),
        )
        .child(div().flex().justify_end().child(remind));
    div()
        .relative()
        .pt(px(12.))
        .child(
            div()
                .flex()
                .gap(px(theme::S3))
                .p(px(theme::S3))
                .h(px(230.))
                .rounded(px(theme::R_PANEL))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(theme::alpha(tint, 0.95), 0.),
                    gpui::linear_color_stop(theme::alpha(tint, 0.35), 1.),
                ))
                .border_1()
                .border_color(theme::alpha(0xffffff, 0.08))
                .child(art)
                .child(body),
        )
        .when_some(date_range(e), |d, date| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .h(px(24.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .bg(gpui::white())
                    .text_color(gpui::black())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .child(ui::icon("calendar", 13.).text_color(gpui::black()))
                    .child(date),
            )
        })
        .into_any_element()
}

fn clip_card(c: &EventClip, root: &WeakEntity<Root>, cx: &mut gpui::App) -> AnyElement {
    let channel = c.channel.clone().unwrap_or_default();
    let target = VodTarget::Clip {
        id: c.id.clone(),
        channel_slug: channel.slug.clone(),
    };
    let root = root.clone();
    let length = kciktv_core::format::format_duration_short(c.duration);
    div()
        .id(SharedString::from(format!("ev-clip-{}", c.id)))
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .p(px(cards::CARD_PAD))
        .rounded(px(cards::CARD_R))
        .cursor_pointer()
        .hover(|s| s.bg(theme::glass_fill_hover()))
        .on_click(move |_, _, cx| go(&root, Route::Vod(target.clone()), cx))
        .child(
            cards::picture(c.thumbnail_url.as_deref().unwrap_or_default(), 9. / 16., cx)
                .child(
                    div()
                        .absolute()
                        .top(px(8.))
                        .left(px(8.))
                        .child(cards::over_pill(
                            Some("eye"),
                            crate::format_count(c.views_count),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(8.))
                        .left(px(8.))
                        .child(cards::over_pill(None, length)),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(theme::S2))
                .px(px(4.))
                .child(kit::avatar(
                    &crate::ui::images::avatar_or_default(
                        channel.profile_picture.as_deref().unwrap_or_default(),
                        &channel.username,
                    ),
                    34.,
                    false,
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            kit::name_line(channel.username.clone(), channel.is_verified, 14., cx)
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme::muted())
                                .truncate()
                                .child(c.title.clone()),
                        )
                        .child(
                            // Same height with or without the chip, so a row stays as tall page to page.
                            div()
                                .flex()
                                .items_center()
                                .h(px(22.))
                                .gap(px(6.))
                                .text_xs()
                                .text_color(theme::dim())
                                .when(!c.event_title.is_empty(), |d| {
                                    d.child(kit::soft_chip(c.event_title.clone()))
                                })
                                .when_some(
                                    c.created_at
                                        .as_deref()
                                        .map(cards::ago)
                                        .filter(|a| !a.is_empty()),
                                    |d, ago| d.child(ago),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

impl Render for EventsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.epoch != session::epoch() {
            self.epoch = session::epoch();
            self.reminders.clear();
            self.load_reminders(cx);
        }
        // Kick's featured event, else the first live one.
        let hero_event = self
            .data
            .featured
            .first()
            .or(self.data.live.first())
            .cloned();
        let art = hero_event
            .as_ref()
            .and_then(|e| e.assets.as_ref().and_then(|a| a.background.clone()));
        crate::ui::backdrop::set_image(art.as_deref(), cx);
        let root = self.root.clone();
        let refresh: AnyElement = if self.loading {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .child(ui::spinner("ev-refresh-spin", 18.))
                .into_any_element()
        } else {
            widgets::icon_button("ev-refresh", "refresh-cw", t("refresh"))
                .on_click(cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)))
                .into_any_element()
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(theme::S4))
            .child(crate::pages::settings::page_head(
                "calendar",
                t("events_title"),
                Some(t("events_hint")),
            ))
            .child(widgets::accent_pill(None, t("events_only_on_kick")))
            .child(div().flex_1())
            .child(refresh);
        // Full width: the rows' columns follow the window (see `cards::columns`).
        let mut page = div().flex().flex_col().w_full().child(head);
        if let Some(e) = self.error.clone().filter(|_| !self.loaded) {
            page = page.child(div().pt(px(theme::S6)).child(cards::state_panel(kit::error(
                "ev-retry",
                t("events_load_failed"),
                &e,
                cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)),
            ))));
        } else if !self.loaded {
            page = page
                .child(div().pt(px(theme::S6)).child(ui::skeleton(
                    "ev-hero-sk",
                    gpui::relative(1.),
                    px(400.),
                    theme::R_PANEL,
                )))
                .child(div().pt(px(theme::S6)).child(cards::skeleton_grid(
                    "ev-live-sk",
                    2,
                    2,
                    kit::Shape::Clip,
                )));
        } else {
            if let Some(e) = &hero_event {
                page = page.child(div().flex().pt(px(theme::S6)).child(hero(e, &root, cx)));
            }
            let hero_id = hero_event
                .as_ref()
                .map(|e| e.id.clone())
                .unwrap_or_default();
            let live: Vec<KickEvent> = self
                .data
                .live
                .iter()
                .filter(|e| e.id != hero_id)
                .cloned()
                .collect();
            if !live.is_empty() {
                let per = cards::columns(window, 460.).clamp(1, 3);
                let more = self.data.live_next.is_some();
                let (head, off) = self.slider_head(
                    Slider::Live,
                    "radio",
                    t("events_live_now"),
                    live.len(),
                    per,
                    more,
                    cx,
                );
                page = page.child(head).child(slider_row(
                    Slider::Live,
                    off,
                    per,
                    live.len(),
                    &mut |i| live_card(&live[i], &root, cx),
                ));
            }
            if hero_event.is_none() && live.is_empty() && self.data.upcoming.is_empty() {
                page = page.child(div().pt(px(theme::S6)).child(widgets::state(
                    "calendar",
                    theme::muted(),
                    t("events_empty"),
                    None,
                    None,
                )));
            }
            if !self.data.upcoming.is_empty() {
                let per = cards::columns(window, 400.).clamp(1, 3);
                let upcoming = self.data.upcoming.clone();
                let me = cx.entity().downgrade();
                let (reminders, reminding) = (self.reminders.clone(), self.reminding.clone());
                let (head, off) = self.slider_head(
                    Slider::Upcoming,
                    "calendar-clock",
                    t("events_upcoming"),
                    upcoming.len(),
                    per,
                    false,
                    cx,
                );
                page = page.child(head).child(slider_row(
                    Slider::Upcoming,
                    off,
                    per,
                    upcoming.len(),
                    &mut |i| {
                        let e = &upcoming[i];
                        upcoming_card(
                            e,
                            reminders.contains(&e.id),
                            reminding.contains(&e.id),
                            me.clone(),
                            cx,
                        )
                    },
                ));
            }
            if !self.data.clips.is_empty() {
                let per = cards::columns(window, 320.).clamp(1, 4);
                let clips = self.data.clips.clone();
                let (head, off) = self.slider_head(
                    Slider::Clips,
                    "film",
                    t("events_trending_clips"),
                    clips.len(),
                    per,
                    false,
                    cx,
                );
                page = page.child(head).child(slider_row(
                    Slider::Clips,
                    off,
                    per,
                    clips.len(),
                    &mut |i| clip_card(&clips[i], &root, cx),
                ));
            }
        }
        let scroller = div()
            .id("events-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(theme::S6 + 4.))
            .pt(px(theme::S6))
            .pb(px(theme::S8))
            .child(page);
        kit::scroll_page(&self.scroll, scroller)
    }
}
