//! Kick's profile themes ("skins"): a short looping VP9 video behind a user's card, and the dialog to pick
//! yours. Decoded once with telecine into small frames (every other one); only the one on screen is kept.

use crate::system::i18n::{t, tf};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, App, Corners, FontWeight, IntoElement, ParentElement, RenderImage, SharedString,
    Styled, div, prelude::*, px,
};
use kciktv_core::api_profile::MyProfileSkins;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Frame width (the videos are ~1400 px across; a card is at most ~360).
const WIDTH: u32 = 240;
/// One frame in two (12 fps): the patterns move in steps anyway.
const STEP: usize = 2;
const MAX_FRAMES: usize = 60;
/// Themes kept decoded (each ~10 MB of frames): the one on screen.
const KEEP: usize = 1;
/// How long a user's theme is trusted.
const USER_FRESH: Duration = Duration::from_secs(600);

enum Anim {
    Loading,
    Ready {
        image: Arc<RenderImage>,
        frames: usize,
        frame_ms: u32,
    },
    Failed,
}

#[derive(Default)]
struct Anims {
    map: HashMap<String, Anim>,
    order: VecDeque<String>,
    drop_later: Vec<Arc<RenderImage>>,
}

static ANIMS: LazyLock<Mutex<Anims>> = LazyLock::new(Default::default);
static CLOCK: LazyLock<Instant> = LazyLock::new(Instant::now);

fn free(cx: &mut App) {
    let images = std::mem::take(&mut ANIMS.lock().unwrap().drop_later);
    for image in images {
        cx.drop_image(image, None);
    }
}

/// The theme's frames, loading them the first time.
fn anim(url: &str, cx: &mut App) -> Option<(Arc<RenderImage>, usize, u32)> {
    let wanted = {
        let mut a = ANIMS.lock().unwrap();
        match a.map.get(url) {
            Some(Anim::Ready {
                image,
                frames,
                frame_ms,
            }) => {
                let found = (image.clone(), *frames, *frame_ms);
                // Most recently used last.
                if a.order.back().map(String::as_str) != Some(url) {
                    a.order.retain(|u| u != url);
                    a.order.push_back(url.to_string());
                }
                return Some(found);
            }
            Some(_) => false,
            None => {
                a.map.insert(url.to_string(), Anim::Loading);
                true
            }
        }
    };
    if wanted {
        load(url.to_string(), cx);
    }
    None
}

fn load(url: String, cx: &mut App) {
    let fetch_url = url.clone();
    let job = rt::spawn(async move {
        let request =
            kciktv_core::http::Request::get(fetch_url.clone()).header("Accept", "video/webm,*/*");
        let reply = rt::http().send_bytes(request).await.ok()?;
        if !(200..300).contains(&reply.status) {
            return None;
        }
        let bytes = reply.bytes;
        tokio::task::spawn_blocking(move || {
            let clip = kciktv_player::clip::decode_clip_bytes(&bytes, WIDTH, STEP, MAX_FRAMES)
                .map_err(|e| log::warn!("a profile theme could not be decoded: {e:#}"))
                .ok()?;
            let frames: Vec<image::Frame> = clip
                .frames
                .into_iter()
                .filter_map(|pixels| {
                    image::RgbaImage::from_raw(clip.width, clip.height, pixels)
                        .map(image::Frame::new)
                })
                .collect();
            (!frames.is_empty()).then(|| {
                (
                    frames.len(),
                    clip.frame_ms.max(16),
                    RenderImage::new(frames),
                )
            })
        })
        .await
        .ok()
        .flatten()
    });
    cx.spawn(async move |cx| {
        let made = job.await.flatten();
        {
            let mut a = ANIMS.lock().unwrap();
            match made {
                Some((frames, frame_ms, image)) => {
                    a.map.insert(
                        url.clone(),
                        Anim::Ready {
                            image: Arc::new(image),
                            frames,
                            frame_ms,
                        },
                    );
                    a.order.push_back(url);
                    while a.order.len() > KEEP {
                        if let Some(old) = a.order.pop_front() {
                            if let Some(Anim::Ready { image, .. }) = a.map.remove(&old) {
                                a.drop_later.push(image);
                            }
                        }
                    }
                }
                None => {
                    a.map.insert(url, Anim::Failed);
                }
            }
        }
        let _ = cx.update(|cx| {
            free(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// [`backdrop`] filling its relative parent under a veil, darker on the left where the text sits.
pub fn shaded_backdrop(url: impl Into<SharedString>, radius: f32) -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .child(backdrop(url, radius).absolute().inset_0().size_full())
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(theme::alpha(0x000000, 0.72), 0.),
                    gpui::linear_color_stop(theme::alpha(0x000000, 0.42), 1.),
                )),
        )
}

/// The theme looping over its box from the top (Kick's `object-top`), corners rounded; nothing while loading.
pub fn backdrop(url: impl Into<SharedString>, radius: f32) -> gpui::Canvas<()> {
    let url: SharedString = url.into();
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let Some((image, frames, frame_ms)) = anim(&url, cx) else {
                return;
            };
            let at =
                (CLOCK.elapsed().as_millis() as u64 / frame_ms as u64 % frames as u64) as usize;
            let mut cover = gpui::ObjectFit::Cover.get_bounds(bounds, image.size(at));
            cover.origin.y = bounds.origin.y;
            let _ = window.paint_image_clipped(
                cover,
                Some(bounds),
                Corners::all(px(radius)),
                image,
                at,
                false,
            );
            window.request_animation_frame();
        },
    )
}

#[derive(Default)]
struct Users {
    epoch: u64,
    known: HashMap<i64, (Option<String>, Instant)>,
    loading: HashSet<i64>,
}

static USERS: LazyLock<Mutex<Users>> = LazyLock::new(Default::default);

/// The theme video URL `user_id` wears, fetched the first time; `None` while loading or when none.
pub fn user_skin(user_id: i64, cx: &mut App) -> Option<String> {
    if user_id <= 0 {
        return None;
    }
    let epoch = session::epoch();
    {
        let mut u = USERS.lock().unwrap();
        if u.epoch != epoch {
            *u = Users {
                epoch,
                ..Default::default()
            };
        }
        if let Some((url, at)) = u.known.get(&user_id) {
            if at.elapsed() < USER_FRESH || u.loading.contains(&user_id) {
                return url.clone();
            }
        }
        if !u.loading.insert(user_id) {
            return u.known.get(&user_id).and_then(|(url, _)| url.clone());
        }
    }
    let job = rt::spawn(async move { rt::api().user_profile_skin(user_id).await });
    cx.spawn(async move |cx| {
        let result = job.await;
        {
            let mut u = USERS.lock().unwrap();
            if u.epoch != epoch {
                return;
            }
            u.loading.remove(&user_id);
            match result {
                Some(Ok(skin)) => {
                    u.known
                        .insert(user_id, (skin.map(|s| s.webm()), Instant::now()));
                }
                // Unknown: retried in a while.
                _ => {
                    u.known.insert(user_id, (None, Instant::now()));
                }
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
    None
}

fn set_user_skin(user_id: i64, url: Option<String>) {
    USERS
        .lock()
        .unwrap()
        .known
        .insert(user_id, (url, Instant::now()));
}

#[derive(Default)]
struct Dialog {
    open: bool,
    loading: bool,
    error: Option<String>,
    mine: Option<MyProfileSkins>,
    /// The pick: a theme, or none (`Some(None)`); `None` until the user picks.
    picked: Option<Option<String>>,
    saving: bool,
    save_error: Option<String>,
}

static DIALOG: LazyLock<Mutex<Dialog>> = LazyLock::new(Default::default);

/// Opens the dialog and loads the themes the user owns.
pub fn open(cx: &mut App) {
    if !session::signed_in() {
        return;
    }
    {
        let mut d = DIALOG.lock().unwrap();
        *d = Dialog {
            open: true,
            loading: true,
            mine: d.mine.take(),
            ..Default::default()
        };
    }
    cx.refresh_windows();
    let job = rt::spawn(async move { rt::api().my_profile_skins().await });
    cx.spawn(async move |cx| {
        let result = job.await;
        {
            let mut d = DIALOG.lock().unwrap();
            d.loading = false;
            match result {
                Some(Ok(mine)) => {
                    if let Some(me) = session::user().map(|u| u.id) {
                        let worn = mine
                            .equipped_skin_id
                            .as_ref()
                            .and_then(|id| mine.skins.iter().find(|s| &s.id == id))
                            .map(|s| s.webm());
                        set_user_skin(me, worn);
                    }
                    d.mine = Some(mine);
                    d.error = None;
                }
                Some(Err(e)) => d.error = Some(e.to_string()),
                None => d.error = Some(String::new()),
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

fn close(cx: &mut App) {
    DIALOG.lock().unwrap().open = false;
    cx.refresh_windows();
}

fn pick(id: Option<String>, cx: &mut App) {
    let mut d = DIALOG.lock().unwrap();
    if !d.saving {
        d.picked = Some(id);
        d.save_error = None;
    }
    drop(d);
    cx.refresh_windows();
}

fn save(cx: &mut App) {
    let (choice, worn) = {
        let mut d = DIALOG.lock().unwrap();
        let worn = d.mine.as_ref().and_then(|m| m.equipped_skin_id.clone());
        let Some(choice) = d.picked.clone() else {
            d.open = false;
            drop(d);
            cx.refresh_windows();
            return;
        };
        if choice == worn || d.saving {
            d.open = d.saving;
            drop(d);
            cx.refresh_windows();
            return;
        }
        d.saving = true;
        d.save_error = None;
        (choice, worn)
    };
    let _ = worn;
    cx.refresh_windows();
    let id = choice.clone();
    let job = rt::spawn(async move { rt::api().set_profile_skin(id.as_deref()).await });
    cx.spawn(async move |cx| {
        let result = job.await;
        {
            let mut d = DIALOG.lock().unwrap();
            d.saving = false;
            match result {
                Some(Ok(())) => {
                    if let Some(mine) = d.mine.as_mut() {
                        mine.equipped_skin_id = choice.clone();
                        if let Some(me) = session::user().map(|u| u.id) {
                            let url = choice
                                .as_ref()
                                .and_then(|id| mine.skins.iter().find(|s| &s.id == id))
                                .map(|s| s.webm());
                            set_user_skin(me, url);
                        }
                    }
                    d.open = false;
                }
                Some(Err(e)) => d.save_error = Some(e.to_string()),
                None => d.save_error = Some(String::new()),
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Kick's look for a level without a theme: a ring colour per ten levels and, from level 20, a pixel pattern
/// (`static.kick.com/tier/background/level-N0.webp`). None below 10.
pub struct Tier {
    pub from: u32,
    pub to: u32,
    pub background: Option<String>,
}

/// The look of `level` (Kick's table: one row per ten levels, the last from 90 up).
pub fn tier(level: i64) -> Option<Tier> {
    const TIERS: [(u32, u32, Option<&str>); 9] = [
        (0xFFED31, 0xFFF7A1, None),
        (0xFF40A6, 0xFF7EC5, Some("level-20")),
        (0x00AEBC, 0x00F1FF, Some("level-30")),
        (0x40CD9D, 0x3DFFBE, Some("level-40")),
        (0x6F87FF, 0x92A4FF, Some("level-50")),
        (0x698E16, 0xBDFF28, Some("level-60")),
        (0xE57CFF, 0xE992FF, Some("level-70")),
        (0xFFA600, 0xFFDD9F, Some("level-80")),
        (0xFF5328, 0xFF7D5C, Some("level-90")),
    ];
    if level < 10 {
        return None;
    }
    let (from, to, background) = TIERS[((level / 10) as usize).min(TIERS.len()) - 1];
    Some(Tier {
        from,
        to,
        background: background.map(|b| format!("https://static.kick.com/tier/background/{b}.webp")),
    })
}

/// The signed-in user's tier (from the level the account menu loaded).
pub fn my_tier() -> Option<Tier> {
    crate::account::account_menu::my_level().and_then(tier)
}

/// The tier's pattern covering its box, faded out downwards from 40% (Kick's `mask-b-from-40%`) into `fade_to`.
pub fn tier_backdrop(
    tier: &Tier,
    radius: f32,
    fade_to: Option<gpui::Rgba>,
    cx: &mut App,
) -> Option<AnyElement> {
    let image = crate::ui::images::get(tier.background.as_deref()?, cx)?;
    let mut layer = div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .child(
            gpui::img(image)
                .size_full()
                .rounded(px(radius))
                .object_fit(gpui::ObjectFit::Cover),
        );
    if let Some(to) = fade_to {
        layer = layer.child(div().absolute().inset_0().bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(gpui::Rgba { a: 0., ..to }, 0.4),
            gpui::linear_color_stop(to, 1.),
        )));
    }
    Some(layer.into_any_element())
}

/// `child` in the tier's gradient ring, as Kick rings the picture.
pub fn tier_ring(tier: Option<&Tier>, size: f32, child: impl IntoElement) -> gpui::Div {
    let ring = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size + 6.))
        .rounded_full()
        .p(px(3.));
    match tier {
        Some(t) => ring.bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(gpui::rgb(t.from), 0.),
            gpui::linear_color_stop(gpui::rgb(t.to), 1.),
        )),
        None => ring.bg(theme::ink(0.12)),
    }
    .child(child)
}

/// The card's own colour, which Kick's tier pattern fades into.
const CARD_BG: u32 = 0x141517;

/// The user's card as Kick previews it: the theme (or the level's pattern and ring), banner, picture and name.
fn preview(skin: Option<&str>, cx: &mut App) -> AnyElement {
    let user = session::user().unwrap_or_default();
    let tier = my_tier();
    let mut card = div()
        .relative()
        .w(px(300.))
        .h(px(214.))
        .rounded(px(theme::R_CARD))
        .overflow_hidden()
        .bg(gpui::rgb(CARD_BG))
        .border_1()
        .border_color(theme::edge());
    if let Some(url) = skin {
        card = card.child(shaded_backdrop(url.to_string(), theme::R_CARD));
    } else if let Some(t) = &tier {
        card = card.children(tier_backdrop(
            t,
            theme::R_CARD,
            Some(gpui::rgb(CARD_BG)),
            cx,
        ));
    }
    let banner = div()
        .absolute()
        .top(px(8.))
        .left(px(8.))
        .right(px(8.))
        .h(px(104.))
        .rounded(px(theme::R_MD))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(theme::alpha(0x000000, 0.25), 0.),
            gpui::linear_color_stop(theme::alpha(0x000000, 0.55), 1.),
        ))
        .border_1()
        .border_color(theme::ink(0.12));
    let me = div()
        .absolute()
        .top(px(72.))
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .child(if skin.is_some() {
            widgets::avatar_ring(&user.picture(), 68., false, cx).into_any_element()
        } else {
            tier_ring(tier.as_ref(), 62., widgets::avatar(&user.picture(), 62., cx)).into_any_element()
        })
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(gpui::white())
                .truncate()
                .child(SharedString::from(user.username.clone())),
        );
    card.child(banner).child(me).into_any_element()
}

/// One choice: a strip of the theme (or the plain one for "no theme"), ringed when picked.
fn option(
    id: Option<String>,
    label: SharedString,
    skin: Option<String>,
    still: Option<AnyElement>,
    picked: bool,
    index: usize,
) -> AnyElement {
    let mut strip = div()
        .id(("skin-option", index))
        .relative()
        .w_full()
        .h(px(52.))
        .rounded(px(theme::R_MD))
        .overflow_hidden()
        .cursor_pointer()
        .bg(theme::ink(0.04))
        .border_2()
        .border_color(if picked {
            theme::accent().into()
        } else {
            theme::edge()
        })
        .hover(|s| s.border_color(theme::edge_strong()));
    if let Some(url) = skin {
        strip = strip.child(
            backdrop(url, theme::R_MD - 2.)
                .absolute()
                .inset_0()
                .size_full(),
        );
    }
    strip = strip.children(still);
    strip = strip.child(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(theme::S3))
            .bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(theme::alpha(0x000000, 0.6), 0.),
                gpui::linear_color_stop(theme::alpha(0x000000, 0.), 0.7),
            ))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui::white())
                    .child(label),
            )
            .when(picked, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(22.))
                        .rounded_full()
                        .bg(theme::accent())
                        .child(ui::icon("check", 14.).text_color(theme::on_accent())),
                )
            }),
    );
    strip
        .on_click(move |_, _, cx| pick(id.clone(), cx))
        .into_any_element()
}

pub fn dialog(cx: &mut App) -> Option<AnyElement> {
    let (loading, error, mine, picked, saving, save_error) = {
        let d = DIALOG.lock().unwrap();
        if !d.open {
            return None;
        }
        (
            d.loading,
            d.error.clone(),
            d.mine.clone(),
            d.picked.clone(),
            d.saving,
            d.save_error.clone(),
        )
    };
    let worn = mine.as_ref().and_then(|m| m.equipped_skin_id.clone());
    let chosen = picked.clone().unwrap_or(worn.clone());
    let skins = mine.as_ref().map(|m| m.skins.clone()).unwrap_or_default();
    let chosen_url = chosen
        .as_ref()
        .and_then(|id| skins.iter().find(|s| &s.id == id))
        .map(|s| s.webm());

    let mut body = div().flex().flex_col().gap(px(theme::S3));
    body = body.child(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(theme::S3))
            .p(px(theme::S3))
            .rounded(px(theme::R_PANEL))
            .border_1()
            .border_color(theme::edge())
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::muted())
                    .child(t("skins_preview")),
            )
            .child(preview(chosen_url.as_deref(), cx)),
    );
    body = body.child(
        div()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .child(div().flex_1().h(px(1.)).bg(theme::edge()))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::dim())
                    .child(t("skins_choose")),
            )
            .child(div().flex_1().h(px(1.)).bg(theme::edge())),
    );
    if loading && mine.is_none() {
        body = body
            .child(ui::skeleton(
                "skins-sk-1",
                gpui::relative(1.),
                px(52.),
                theme::R_MD,
            ))
            .child(ui::skeleton(
                "skins-sk-2",
                gpui::relative(1.),
                px(52.),
                theme::R_MD,
            ));
    } else if let Some(e) = error.filter(|_| mine.is_none()) {
        let text = if e.is_empty() {
            t("skins_load_failed")
        } else {
            SharedString::from(format!("{}: {e}", t("skins_load_failed")))
        };
        body = body.child(widgets::error_note(text));
    } else {
        // "No theme" shows what's worn then: the level's pattern (Kick's swatch).
        let swatch = my_tier().and_then(|t| tier_backdrop(&t, theme::R_MD - 2., None, cx));
        body = body.child(option(
            None,
            t("skins_none"),
            None,
            swatch,
            chosen.is_none(),
            0,
        ));
        for (i, s) in skins.iter().enumerate() {
            body = body.child(option(
                Some(s.id.clone()),
                tf("skins_number", &[&(i + 1)]),
                Some(s.webm()),
                None,
                chosen.as_deref() == Some(s.id.as_str()),
                i + 1,
            ));
        }
        if skins.is_empty() {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme::dim())
                    .child(t("skins_empty")),
            );
        }
    }
    if let Some(e) = save_error {
        body = body.child(widgets::error_note(tf("skins_save_failed", &[&e])));
    }

    let save_button = if saving {
        widgets::busy_button("skins-save", t("skins_save")).into_any_element()
    } else {
        widgets::primary_button("skins-save", t("skins_save"))
            .on_click(|_, _, cx| save(cx))
            .into_any_element()
    };
    let card = theme::float_pane_r(theme::R_PANEL + 2.)
        .id("skins-card")
        .w(px(420.))
        .max_w_full()
        .max_h(gpui::relative(0.92))
        .flex()
        .flex_col()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(theme::S4))
                .pt(px(theme::S4))
                .pb(px(theme::S3))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(t("skins_title")),
                )
                .child(
                    widgets::icon_button("skins-close", "x", t("chat_cancel"))
                        .on_click(|_, _, cx| close(cx)),
                ),
        )
        .child(
            div()
                .id("skins-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(theme::S4))
                .pb(px(theme::S3))
                .child(body),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(theme::S2))
                .px(px(theme::S4))
                .py(px(theme::S4))
                .border_t_1()
                .border_color(theme::edge())
                .child(
                    widgets::ghost_button("skins-cancel", None, t("chat_cancel"))
                        .on_click(|_, _, cx| close(cx)),
                )
                .child(save_button),
        );
    Some(
        div()
            .id("skins-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme::S6))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| close(cx))
            .child(theme::veil())
            .child(widgets::pop_in("skins-pop", card))
            .into_any_element(),
    )
}
