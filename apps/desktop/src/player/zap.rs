//! Channel zapping on the live page: Ctrl+Up/Page Up opens the previous channel, Ctrl+Down/Page Down the next.
//! Signed in, the list is the followed channels live now (refetched after a minute or an account change);
//! otherwise, or with none live, the Home grid in order. Each zap shows a short card over the new picture.

use crate::ui::cards::Stream;
use crate::system::i18n::{t, tf};
use crate::player::player_view as pv;
use crate::root::{Root, Route};
use crate::{system::rt, account::session, pages::settings, ui::theme};
use gpui::{AnyElement, App, FontWeight, WeakEntity, div, prelude::*, px};
use kciktv_core::api::LivestreamsQuery;
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// How long the card stays.
const SHOW_FOR: Duration = Duration::from_millis(2_600);
/// A fetched list is used again for this long.
const FRESH_FOR: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct Entry {
    slug: String,
    name: String,
    title: String,
    avatar: String,
}

impl Entry {
    fn from_stream(s: &Stream) -> Entry {
        Entry {
            slug: s.slug.clone(),
            name: s.name.clone(),
            title: s.title.clone(),
            avatar: s.avatar.clone(),
        }
    }
}

/// The card on screen: the channel, its place in the list, the list's kind, when it was shown.
#[derive(Clone)]
struct Shown {
    entry: Option<Entry>,
    place: usize,
    total: usize,
    followed: bool,
    at: Instant,
    serial: u64,
}

#[derive(Default)]
struct State {
    /// The followed channels live now, the account they belong to and when they came.
    followed: Vec<Entry>,
    followed_for: Option<(u64, Instant)>,
    /// The live directory, when Home had none to give.
    directory: Vec<Entry>,
    directory_at: Option<Instant>,
    /// A fetch is under way; zaps meanwhile add up here (channel zapped from, steps).
    waiting: Option<(String, i32)>,
    shown: Option<Shown>,
    serial: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Opens the channel `steps` away from `current` (negative: previous), fetching the list first when needed.
pub fn step(root: &WeakEntity<Root>, current: &str, steps: i32, cx: &mut App) {
    let waiting = STATE.with(|s| {
        let mut s = s.borrow_mut();
        match &mut s.waiting {
            Some((_, pending)) => {
                *pending += steps;
                true
            }
            None => false,
        }
    });
    if waiting {
        return;
    }
    if let Some((list, followed)) = list(root, cx) {
        go(root, current, steps, &list, followed, cx);
        return;
    }
    STATE.with(|s| s.borrow_mut().waiting = Some((current.to_string(), steps)));
    let signed_in = session::signed_in();
    let epoch = session::epoch();
    let languages = settings::get().languages;
    let fetch = rt::spawn(async move {
        let api = rt::api();
        let followed = if signed_in {
            Some(api.followed_live().await)
        } else {
            None
        };
        let directory = match &followed {
            Some(Ok(list)) if !list.is_empty() => None,
            _ => Some(
                api.livestreams(&LivestreamsQuery {
                    languages,
                    limit: 48,
                    ..Default::default()
                })
                .await,
            ),
        };
        (followed, directory)
    });
    let root = root.clone();
    cx.spawn(async move |cx| {
        let Some((followed, directory)) = fetch.await else {
            return;
        };
        let _ = cx.update(|cx| {
            let waiting = STATE.with(|s| {
                let mut s = s.borrow_mut();
                match followed {
                    Some(Ok(list)) => {
                        s.followed = list
                            .iter()
                            .filter_map(Stream::from_item)
                            .map(|s| Entry::from_stream(&s))
                            .collect();
                        s.followed_for = Some((epoch, Instant::now()));
                    }
                    Some(Err(e)) => log::warn!("zap: followed live channels: {e}"),
                    None => {}
                }
                match directory {
                    Some(Ok(page)) => {
                        s.directory = page
                            .livestreams()
                            .iter()
                            .filter_map(Stream::from_item)
                            .map(|s| Entry::from_stream(&s))
                            .collect();
                        s.directory_at = Some(Instant::now());
                    }
                    Some(Err(e)) => log::warn!("zap: live channels: {e}"),
                    None => {}
                }
                s.waiting.take()
            });
            let Some((current, steps)) = waiting else {
                return;
            };
            let (list, followed) = list(&root, cx).unwrap_or_default();
            go(&root, &current, steps, &list, followed, cx);
        });
    })
    .detach();
}

/// The list to zap through and whether it is the followed one, or none when it must be fetched first.
fn list(root: &WeakEntity<Root>, cx: &App) -> Option<(Vec<Entry>, bool)> {
    let followed = STATE.with(|s| {
        let s = s.borrow();
        let fresh = s
            .followed_for
            .is_some_and(|(epoch, at)| epoch == session::epoch() && at.elapsed() < FRESH_FOR);
        fresh.then(|| s.followed.clone())
    });
    if session::signed_in() {
        match followed {
            Some(list) if !list.is_empty() => return Some((list, true)),
            Some(_) => {}
            None => return None,
        }
    }
    let home: Vec<Entry> = root
        .upgrade()
        .map(|root| {
            root.read(cx)
                .home()
                .read(cx)
                .live_streams()
                .iter()
                .map(Entry::from_stream)
                .collect()
        })
        .unwrap_or_default();
    if !home.is_empty() {
        return Some((home, false));
    }
    STATE.with(|s| {
        let s = s.borrow();
        s.directory_at
            .is_some_and(|at| at.elapsed() < FRESH_FOR)
            .then(|| (s.directory.clone(), false))
    })
}

/// Opens the channel `steps` away from `current` in `list` and shows its card.
fn go(
    root: &WeakEntity<Root>,
    current: &str,
    steps: i32,
    list: &[Entry],
    followed: bool,
    cx: &mut App,
) {
    let others = list.iter().any(|e| e.slug != current);
    let target = if steps == 0 || !others {
        None
    } else {
        let n = list.len() as i64;
        let at = match list.iter().position(|e| e.slug == current) {
            Some(i) => (i as i64 + steps as i64).rem_euclid(n),
            // Not in the list: the first channel going down, the last going up.
            None if steps > 0 => (steps as i64 - 1).rem_euclid(n),
            None => (n + steps as i64).rem_euclid(n),
        };
        Some(at as usize)
    };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.serial += 1;
        let serial = s.serial;
        s.shown = Some(Shown {
            entry: target.map(|i| list[i].clone()),
            place: target.map_or(0, |i| i + 1),
            total: list.len(),
            followed,
            at: Instant::now(),
            serial,
        });
    });
    match target {
        Some(i) => crate::root::go(
            root,
            Route::Watch {
                slug: list[i].slug.clone(),
            },
            cx,
        ),
        // Nothing to switch to: the card says so on this page.
        None => cx.refresh_windows(),
    }
    // Takes the card down again.
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(SHOW_FOR + Duration::from_millis(30))
            .await;
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// The zap card over the picture, while it is up.
pub fn overlay(cx: &mut App) -> Option<AnyElement> {
    let shown = STATE
        .with(|s| s.borrow().shown.clone())
        .filter(|shown| shown.at.elapsed() < SHOW_FOR)?;
    // Glass over the picture: its blur only runs for the few seconds the card is up.
    let card = theme::float_pane_r(theme::R_PANEL)
        .absolute()
        .top(px(theme::S4))
        .left(px(theme::S4))
        .max_w(px(460.))
        .flex()
        .items_center()
        .gap(px(12.))
        .py(px(10.))
        .pl(px(10.))
        .pr(px(18.))
        .text_color(gpui::white());
    let card = match shown.entry {
        Some(entry) => {
            let place = if shown.followed {
                tf("player_zap_followed", &[&shown.place, &shown.total])
            } else {
                tf("player_zap_live", &[&shown.place, &shown.total])
            };
            card.child(pv::avatar_glow(&entry.avatar, 48., true, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div().flex().child(
                                pv::meta_chip(
                                    if shown.followed { "heart" } else { "radio" },
                                    theme::accent(),
                                    place,
                                )
                                .text_color(pv::white(0.8)),
                            ),
                        )
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(entry.name),
                        )
                        .when(!entry.title.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_sm()
                                    .text_color(pv::white(0.8))
                                    .truncate()
                                    .child(entry.title),
                            )
                        }),
                )
        }
        None => card.pl(px(16.)).text_sm().child(t("player_zap_none")),
    };
    Some(pv::enter(("zap-card", shown.serial), card))
}
