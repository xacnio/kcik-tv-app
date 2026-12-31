//! The Blerp soundboard panel, drawn by the app like Blerp's own extension on Kick. Only channel points are
//! spent here: anything bought with Beets or money stays on Blerp's own page.

mod extra;
mod foot;
mod home;
mod look;
mod menu;
mod sound;
mod wallet;

use super::channel::BlerpChannel;
use super::session;
use crate::system::i18n::{t, tf};
use crate::{ui::images, system::rt, ui};
use gpui::AnimationExt as _;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, IntoElement, ObjectFit, ParentElement,
    Render, SharedString, Styled, Subscription, Window, div, img, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use kciktv_core::api_blerp::{
    self as api, BlerpKind, BlerpPlayResult, BlerpSound, BlerpSoundPage, SoundQuery,
};
use kciktv_player::{AudioOutput, Options, Player};
use look::*;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// The panel's size, as the extension's popover on Kick (four tiles a row).
const PANEL_W: f32 = 476.;
const PANEL_H: f32 = 560.;
/// Sounds per page (the extension asks 12 at a time).
const PER_PAGE: u32 = 12;
/// The search waits this long after the last key (Enter searches at once).
const SEARCH_DELAY: Duration = Duration::from_millis(200);
/// How long a played sound's confetti stays before the soundboard comes back.
const CELEBRATE: Duration = Duration::from_millis(4600);
const TOAST: Duration = Duration::from_secs(5);

/// Remembered choices, in the extension store.
const PREF_GRID: &str = "blerp.grid";
const PREF_VOLUME: &str = "blerp.volume";

#[derive(Default)]
enum Sounds {
    #[default]
    Idle,
    Loading,
    Ready {
        list: Vec<BlerpSound>,
        page: u32,
        more: bool,
        loading_more: bool,
        /// The next page failed ("Couldn't load more Blerps.").
        more_failed: bool,
    },
    Failed,
}

/// A message at the panel's foot (the extension's snackbar).
#[derive(Clone)]
struct Toast {
    kind: ToastKind,
    text: SharedString,
    seq: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Success,
    Error,
    Info,
}

/// What the panel keeps between draws.
#[derive(Default)]
pub struct PanelState {
    sounds: Sounds,
    /// The search being shown (empty: the soundboard).
    query: String,
    /// The tab shown (`api::TAB_*` or a chip's key; empty: All).
    tab: String,
    /// The content kinds the lists brought (which of the streamer's own tabs show).
    seen: HashSet<String>,
    search: Option<Entity<InputState>>,
    search_focused: bool,
    /// The search's placeholder is the library's.
    search_library: bool,
    /// Bumped by each request, so an older answer is dropped.
    generation: u64,
    /// The sound being previewed and its player (`None` while its audio downloads); one whose preview failed.
    preview: Option<(String, Option<Player>)>,
    preview_failed: Option<String>,
    /// The sound being played on stream.
    sending: Option<String>,
    /// What the panel shows, and where the sound screen's back arrow goes.
    screen: Screen,
    back: Screen,
    /// The header's menu is open; bumped each time it opens (its slide-in plays again).
    menu_open: bool,
    menu_seq: u64,
    /// The sound screen's "More options" menu, and when its link was copied.
    more_open: bool,
    copied: Option<Instant>,
    /// The checkout's currency list is open.
    pay_open: bool,
    /// The bonus is being claimed; the points it brought, or when it failed (each shown for a moment).
    claiming: bool,
    claimed: Option<(i64, Instant)>,
    claim_failed: Option<Instant>,
    /// Login was clicked: the button now finishes it (asks the channel again).
    login_asked: bool,
    scroll: gpui::ScrollHandle,
    /// The grid's last scroll offset: scrolling down hides the tab row, up brings it back.
    last_offset: f32,
    chips_hidden: bool,
    /// The pictures' clock; something on screen moves (redrawn a few times a second while it does).
    clock: Clock,
    moving: std::cell::Cell<bool>,
    ticking: bool,
    /// The currency prices show; the badge part under the mouse (tile, currency).
    currency: Currency,
    badge_hover: Option<(usize, Currency)>,
    /// The menu's preview volume slider; the volume a mute goes back to; the slider shows (hovered).
    volume: Option<Entity<gpui_component::slider::SliderState>>,
    unmuted: Option<f32>,
    volume_hover: bool,
    /// The wallet's "What are these?" is open.
    what_open: bool,
    /// The last message, the play's confetti, the play button's shake (a failed play).
    toast: Option<Toast>,
    toast_seq: u64,
    celebrate: Option<Instant>,
    shake: Option<Instant>,
    shake_seq: u64,
    /// My Library's filter and the collections it brought.
    library_filter: api::LibraryFilter,
    collections: Vec<api::BlerpCollection>,
    /// The curated sections under the grid.
    sections: Vec<extra::Section>,
    /// The sound being saved to (or out of) the favorites.
    saving: Option<String>,
    /// The play button's cooldown counts down (redrawn while it does).
    cooldown_ticking: bool,
    _subscriptions: Vec<Subscription>,
    /// Drawn filling a page column rather than as a menu under its button.
    fill: bool,
}

/// When the panel's pictures started moving.
struct Clock(Instant);

impl Default for Clock {
    fn default() -> Self {
        Clock(Instant::now())
    }
}

impl Clock {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
}

/// The panel's screens (the extension's Home, Library, wallet, and a sound's own).
#[derive(Clone, Default)]
enum Screen {
    #[default]
    Home,
    Library,
    Wallet,
    Sound(BlerpSound),
}

/// Which currency a price shows (the extension's global choice; Beets by default, as there).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Currency {
    #[default]
    Beets,
    Points,
}

impl PanelState {
    /// The list is refetched the next time the panel shows (another owner, another session).
    pub fn invalidate(&mut self) {
        self.sounds = Sounds::Idle;
        self.generation += 1;
    }
}

/// The panel closes (the header's X).
impl gpui::EventEmitter<gpui::DismissEvent> for BlerpChannel {}

/// The previews' volume (the menu's slider), 0..=1, remembered.
fn preview_volume() -> f32 {
    crate::system::ext::store::pref(PREF_VOLUME)
        .and_then(|v| v.as_f64())
        .map(|v| (v as f32).clamp(0., 1.))
        .unwrap_or(1.)
}

fn set_preview_volume(v: f32) {
    let v = (v.clamp(0., 1.) * 100.).round() / 100.;
    crate::system::ext::store::set_pref(PREF_VOLUME, serde_json::json!(v));
}

/// The sounds show as a grid (else as a list), remembered.
fn grid_view() -> bool {
    crate::system::ext::store::pref(PREF_GRID)
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

impl BlerpChannel {
    fn load_sounds(&mut self, page: u32, cx: &mut Context<Self>) {
        let Some(owner) = self.owner() else { return };
        self.panel.generation += 1;
        let generation = self.panel.generation;
        if page == 1 {
            self.panel.sounds = Sounds::Loading;
        } else if let Sounds::Ready {
            loading_more,
            more_failed,
            ..
        } = &mut self.panel.sounds
        {
            *loading_more = true;
            *more_failed = false;
        }
        if page == 1 {
            self.panel.sections.clear();
        }
        if matches!(self.panel.screen, Screen::Library) {
            self.load_library(page, generation, cx);
            cx.notify();
            return;
        }
        let search = self.panel.query.trim().to_string();
        let query = SoundQuery {
            streamer_id: owner,
            profile_id: self.info.as_ref().and_then(|i| i.profile_id.clone()),
            page,
            per_page: PER_PAGE,
            search: (!search.is_empty()).then_some(search),
            tab: self.panel.tab.clone(),
            visible_chips: self.visible_chips().into_iter().map(|c| c.key).collect(),
            saved: false,
        };
        let cookies = session::session();
        let fetch =
            rt::spawn(async move { rt::api().blerp_sounds(&query, cookies.as_deref()).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |c, cx| {
                if c.panel.generation != generation {
                    return;
                }
                c.sounds_came(page, result, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn sounds_came(
        &mut self,
        page: u32,
        result: Option<kciktv_core::Result<BlerpSoundPage>>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Some(Ok(got)) => {
                for sound in &got.sounds {
                    self.panel.seen.extend(sound.kinds.iter().cloned());
                }
                if page > 1 {
                    if let Sounds::Ready {
                        list,
                        page: at,
                        more,
                        loading_more,
                        ..
                    } = &mut self.panel.sounds
                    {
                        // A sound a later page brings again is shown once (as the extension's grid).
                        let have: HashSet<String> = list.iter().map(|s| s.id.clone()).collect();
                        list.extend(got.sounds.into_iter().filter(|s| !have.contains(&s.id)));
                        *at = page;
                        *more = got.has_next_page;
                        *loading_more = false;
                    }
                } else {
                    let mut have = HashSet::new();
                    let list = got
                        .sounds
                        .into_iter()
                        .filter(|s| have.insert(s.id.clone()))
                        .collect();
                    self.panel.sounds = Sounds::Ready {
                        list,
                        page,
                        more: got.has_next_page,
                        loading_more: false,
                        more_failed: false,
                    };
                }
            }
            Some(Err(e)) => {
                log::warn!("Blerp sounds of {}: {e}", self.ctx.slug);
                if page > 1 {
                    if let Sounds::Ready {
                        loading_more,
                        more_failed,
                        ..
                    } = &mut self.panel.sounds
                    {
                        *loading_more = false;
                        *more_failed = true;
                    }
                } else {
                    self.panel.sounds = Sounds::Failed;
                }
            }
            None => {}
        }
        cx.notify();
    }

    /// The streamer's own tabs the row shows (the extension's `getVisibleViewerChips`).
    fn visible_chips(&self) -> Vec<api::BlerpChip> {
        self.info
            .as_ref()
            .map(|i| {
                i.chips
                    .iter()
                    .filter(|c| c.visible(self.panel.seen.iter()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The tab row: key and label, the streamer's own before "Other" (as the extension orders them).
    fn tabs(&self) -> Vec<(String, SharedString)> {
        let Some(info) = self.info.as_ref() else {
            return Vec::new();
        };
        let mut tabs: Vec<(String, SharedString)> = info
            .tabs
            .iter()
            .map(|k| {
                let label = match k.as_str() {
                    api::TAB_ALL => t("blerp_tab_all"),
                    api::TAB_SOUND => t("blerp_tab_sound"),
                    api::TAB_TTS => SharedString::from("TTS"),
                    api::TAB_VIDEO => t("blerp_tab_video"),
                    _ => t("blerp_tab_other"),
                };
                (k.clone(), label)
            })
            .collect();
        let chips: Vec<(String, SharedString)> = self
            .visible_chips()
            .into_iter()
            .map(|c| (c.key, SharedString::from(c.label)))
            .collect();
        let at = tabs
            .iter()
            .position(|(k, _)| k == api::TAB_OTHER)
            .unwrap_or(tabs.len());
        tabs.splice(at..at, chips);
        tabs
    }

    /// A tab picked: clicking the shown one goes back to All (as the extension's chips), and the grid scrolls to top.
    fn select_tab(&mut self, key: String, cx: &mut Context<Self>) {
        let key = if key == api::TAB_ALL || key == self.panel.tab {
            String::new()
        } else {
            key
        };
        self.panel.scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.panel.last_offset = 0.;
        if self.panel.tab != key {
            self.panel.tab = key;
            self.load_sounds(1, cx);
        }
        cx.notify();
    }

    /// The search field (made on the first draw: it needs the window).
    fn search_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(input) = &self.panel.search {
            return input.clone();
        }
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("blerp_search_placeholder")));
        let sub = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _, cx| {
            match event {
                InputEvent::Focus => {
                    this.panel.search_focused = true;
                    cx.notify();
                    return;
                }
                InputEvent::Blur => {
                    this.panel.search_focused = false;
                    cx.notify();
                    return;
                }
                InputEvent::PressEnter { .. } => {
                    this.panel.query = input.read(cx).value().to_string();
                    this.load_sounds(1, cx);
                    return;
                }
                InputEvent::Change => {}
            }
            let text = input.read(cx).value().to_string();
            if text.trim() == this.panel.query.trim() {
                return;
            }
            this.panel.query = text;
            this.panel.generation += 1;
            let generation = this.panel.generation;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SEARCH_DELAY).await;
                let _ = this.update(cx, |c, cx| {
                    if c.panel.generation == generation {
                        c.load_sounds(1, cx);
                    }
                });
            })
            .detach();
        });
        self.panel._subscriptions.push(sub);
        self.panel.search = Some(input.clone());
        input
    }

    /// Plays (or stops) a sound's preview here.
    fn toggle_preview(&mut self, sound: &BlerpSound, cx: &mut Context<Self>) {
        let same = self
            .panel
            .preview
            .as_ref()
            .is_some_and(|(id, _)| id == &sound.id);
        end_preview(&mut self.panel.preview);
        self.panel.preview_failed = None;
        if same {
            cx.notify();
            return;
        }
        let Some(url) = sound.audio_url.clone() else {
            return;
        };
        let volume = preview_volume();
        let id = sound.id.clone();
        self.panel.preview = Some((id.clone(), None));
        // Blerp's CDN is behind Cloudflare, which refuses plain requests (403): the sound comes through the app's
        // client into memory (a few hundred KB) and plays from there.
        let fetch = rt::spawn(async move {
            let request =
                kciktv_core::http::Request::get(url).header("Accept", "audio/mpeg,audio/*,*/*");
            rt::http()
                .send_bytes(request)
                .await
                .ok()
                .filter(|r| (200..300).contains(&r.status) && !r.bytes.starts_with(b"<"))
                .map(|r| r.bytes)
        });
        cx.spawn(async move |this, cx| {
            let bytes = fetch.await.flatten();
            let started = this.update(cx, |c, cx| {
                // Stopped or another one picked while it downloaded.
                if !matches!(&c.panel.preview, Some((pid, None)) if pid == &id) {
                    return false;
                }
                let Some(bytes) = bytes else {
                    end_preview(&mut c.panel.preview);
                    c.panel.preview_failed = Some(id.clone());
                    cx.notify();
                    return false;
                };
                let player = Player::open_reader(
                    Box::new(std::io::Cursor::new(bytes)),
                    Options {
                        audio: AudioOutput::Default,
                        video: false,
                        volume,
                        min_buffer: Duration::from_millis(200),
                        ..Default::default()
                    },
                );
                c.panel.preview = Some((id.clone(), Some(player)));
                cx.notify();
                true
            });
            if !started.unwrap_or(false) {
                return;
            }
            // Cleared when it ends (the next draw would show it playing otherwise).
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let done = this.update(cx, |c, cx| {
                    let ended = match &c.panel.preview {
                        Some((pid, Some(p))) if pid == &id => matches!(
                            p.state(),
                            kciktv_player::State::Ended | kciktv_player::State::Error(_)
                        ),
                        _ => return true,
                    };
                    if ended {
                        end_preview(&mut c.panel.preview);
                        cx.notify();
                    }
                    ended
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Plays a sound on stream with the channel's points.
    fn play(&mut self, sound: &BlerpSound, cost: i64, cx: &mut Context<Self>) {
        // Only a sound plays with points (a voice or a video costs Beets, or needs Blerp's own page).
        if self.panel.sending.is_some() || sound.kind != BlerpKind::Sound {
            return;
        }
        let (Some(owner), Some(cookies)) = (self.owner(), session::session()) else {
            return;
        };
        self.panel.sending = Some(sound.id.clone());
        end_preview(&mut self.panel.preview);
        let id = sound.id.clone();
        let title = sound.title.clone();
        let fetch = rt::spawn(async move {
            rt::api()
                .blerp_play_with_points(&owner, &id, cost, Some(&cookies))
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |c, cx| {
                c.panel.sending = None;
                let result = result.unwrap_or(BlerpPlayResult {
                    success: false,
                    points: None,
                    error: Some("cancelled".into()),
                });
                if result.success {
                    if let Some(points) = result.points {
                        c.set_points(points, cx);
                    }
                    c.toast(ToastKind::Success, tf("blerp_played", &[&title]), cx);
                    // Confetti over the panel, then back to the soundboard (as the extension).
                    c.panel.celebrate = Some(Instant::now());
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(CELEBRATE).await;
                        let _ = this.update(cx, |c, cx| {
                            if c.panel
                                .celebrate
                                .is_some_and(|at| at.elapsed() >= CELEBRATE)
                            {
                                c.panel.celebrate = None;
                                if matches!(c.panel.screen, Screen::Sound(_)) {
                                    let back = c.panel.back.clone();
                                    c.go(back, cx);
                                }
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                } else {
                    let why = result
                        .error
                        .unwrap_or_else(|| t("blerp_play_failed").to_string());
                    c.panel.shake = Some(Instant::now());
                    c.panel.shake_seq += 1;
                    c.toast(ToastKind::Error, SharedString::from(why), cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows a message at the panel's foot for a few seconds.
    fn toast(&mut self, kind: ToastKind, text: SharedString, cx: &mut Context<Self>) {
        self.panel.toast_seq += 1;
        let seq = self.panel.toast_seq;
        self.panel.toast = Some(Toast { kind, text, seq });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST).await;
            let _ = this.update(cx, |c, cx| {
                if c.panel.toast.as_ref().is_some_and(|t| t.seq == seq) {
                    c.panel.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Signed in as Blerp itself judges (`userSignedIn`): a stale or partial session (only Cloudflare cookies, an
    /// expired `jwt`) counts as signed out, so Login shows.
    fn signed_in(&self) -> bool {
        match &self.info {
            Some(info) => info.signed_in_as.is_some(),
            None => session::has_session(),
        }
    }

    /// A picture (an animated GIF or WebP moves, on the panel's own clock).
    fn picture(&self, url: &str, cx: &mut Context<Self>) -> Option<gpui::Img> {
        let image = images::get(url, cx)?;
        let me = cx.weak_entity();
        Some(
            match crate::chat::chat_view::frames::get(url, &image, 256, cx, move |cx| {
                drop(me.update(cx, |_, cx| cx.notify()))
            }) {
                crate::chat::chat_view::frames::Got::Ready(frames) => {
                    if frames.moves() {
                        self.panel.moving.set(true);
                    }
                    img(frames.at(self.panel.clock.elapsed().as_millis() as u64))
                }
                // Until its frames are ready: a small still (the original would have every frame of a full-size
                // clip decoded); a still picture as it is.
                _ => img(images::still(url, look::TILE_H, cx)?),
            },
        )
    }

    /// What the channel calls its points ("Blerp Points" when it didn't rename them).
    fn points_label(&self) -> SharedString {
        self.info
            .as_ref()
            .and_then(|i| i.points_name.clone())
            .filter(|n| !n.trim().is_empty())
            .map(SharedString::from)
            .unwrap_or_else(|| t("blerp_points_default"))
    }

    /// The streamer's name as the texts say it.
    fn streamer_name(&self) -> String {
        self.info
            .as_ref()
            .and_then(|i| i.streamer_name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| self.ctx.slug.to_string())
    }

    fn go(&mut self, screen: Screen, cx: &mut Context<Self>) {
        let reload = matches!(
            (&self.panel.screen, &screen),
            (
                Screen::Home | Screen::Sound(_) | Screen::Wallet,
                Screen::Library
            ) | (Screen::Library, Screen::Home)
        );
        self.panel.screen = screen;
        self.panel.menu_open = false;
        self.panel.more_open = false;
        self.panel.pay_open = false;
        if reload {
            self.panel.scroll.set_offset(gpui::point(px(0.), px(0.)));
            self.panel.last_offset = 0.;
            self.panel.chips_hidden = false;
            self.load_sounds(1, cx);
        }
        cx.notify();
    }

    fn near(window: &Window) -> Option<isize> {
        Some(crate::player::media_controls::native_handle(window)).filter(|h| *h != 0)
    }

    /// Drawn filling a page column (`true`) or as a menu under its button.
    pub fn set_fill(&mut self, fill: bool, cx: &mut Context<Self>) {
        if self.panel.fill != fill {
            self.panel.fill = fill;
            cx.notify();
        }
    }

    fn open_site(url: &str, window: &Window) {
        if let Err(e) = session::open_soundboard(url, Self::near(window), None) {
            log::warn!("opening Blerp's page failed: {e}");
        }
    }

    /// Claims the channel's bonus (the gift button): points earned, nothing spent.
    fn claim(&mut self, cx: &mut Context<Self>) {
        if self.panel.claiming {
            return;
        }
        let (Some(owner), Some(cookies)) = (self.owner(), session::session()) else {
            return;
        };
        self.panel.claiming = true;
        let fetch = rt::spawn(async move { rt::api().blerp_claim(&owner, Some(&cookies)).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |c, cx| {
                c.panel.claiming = false;
                match result {
                    Some(api::EarnResult::Earned {
                        points_incremented,
                        total_points,
                        show_manual_button,
                        ..
                    }) => {
                        if let Some(info) = c.info.as_mut() {
                            if total_points.is_some() {
                                info.points = total_points;
                            }
                            info.show_manual_button = show_manual_button;
                        }
                        c.panel.claimed = Some((points_incremented.unwrap_or(0), Instant::now()));
                    }
                    _ => c.panel.claim_failed = Some(Instant::now()),
                }
                // The "+N" (or the red button) goes after a few seconds.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(3)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for BlerpChannel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.panel.sounds, Sounds::Idle) && self.owner().is_some() {
            self.load_sounds(1, cx);
        }
        self.panel.moving.set(false);
        let header = self.header(window, cx);
        let (body, foot) = match self.panel.screen.clone() {
            Screen::Home | Screen::Library => (self.board(cx), self.footer(cx)),
            Screen::Wallet => (self.wallet_screen(cx), self.footer(cx)),
            // The checkout takes the foot's place (the extension portals it there).
            Screen::Sound(sound) => {
                let (body, checkout) = self.sound_screen(&sound, cx);
                (body, Some(checkout))
            }
        };
        let confetti = self.confetti(cx);
        let toast = self.toast_view(cx);
        let menu = self.panel.menu_open.then(|| self.menu(cx));
        // Moving pictures: the next frame in a moment, only while the panel is drawn.
        if self.panel.moving.get() && !self.panel.ticking {
            self.panel.ticking = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let _ = this.update(cx, |c, cx| {
                    c.panel.ticking = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let fill = self.panel.fill;
        div()
            .relative()
            .when(fill, |d| d.size_full().rounded(px(crate::ui::theme::R_CARD)))
            .when(!fill, |d| d.w(px(PANEL_W)).h(px(PANEL_H)).rounded(px(4.)))
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_1()
            .border_color(hex(0x474D4F))
            .bg(hex(C8))
            .text_color(gpui::white())
            .text_size(px(12.))
            .child(header)
            .child(body)
            .children(foot)
            .children(confetti)
            .children(toast)
            // Over everything (drawn last).
            .children(menu)
    }
}

impl BlerpChannel {
    /// The confetti over the panel after a play.
    fn confetti(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.panel.celebrate.filter(|at| at.elapsed() < CELEBRATE)?;
        let picture = self.picture(CONFETTI_GIF, cx)?;
        Some(
            picture
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
        )
    }

    /// The snackbar at the panel's foot.
    fn toast_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = self.panel.toast.clone()?;
        let (accent, label, icon) = match toast.kind {
            ToastKind::Success => (hex(0x61F2C2), t("blerp_toast_success"), "circle-check"),
            ToastKind::Error => (hex(0xFF5C8A), t("blerp_toast_action"), "circle-alert"),
            ToastKind::Info => (hex(0xFFD166), t("blerp_toast_heads_up"), "info"),
        };
        Some(
            div()
                .absolute()
                .bottom(px(84.))
                .left(px(12.))
                .right(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .min_h(px(52.))
                .py(px(10.))
                .pl(px(12.))
                .pr(px(8.))
                .rounded(px(12.))
                .border_1()
                .border_l_4()
                .border_color(accent.opacity(0.38))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(hex(C8).opacity(0.98), 0.),
                    gpui::linear_color_stop(hex(C9).opacity(0.96), 1.),
                ))
                .shadow(vec![gpui::BoxShadow {
                    color: gpui::black().opacity(0.34),
                    offset: gpui::point(px(0.), px(18.)),
                    blur_radius: px(36.),
                    spread_radius: px(0.),
                }])
                .occlude()
                .child(
                    div()
                        .size(px(30.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(accent.opacity(0.16))
                        .child(ui::icon(icon, 16.).text_color(accent)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(accent)
                                .child(label.to_uppercase()),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(px(17.))
                                .child(toast.text),
                        ),
                )
                .child(
                    div()
                        .id("blerp-toast-close")
                        .size(px(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|s| s.bg(white(0.1)))
                        .child(ui::icon("x", 16.).text_color(white(0.7)))
                        .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                            c.panel.toast = None;
                            cx.notify();
                        })),
                )
                .with_animation(
                    ("blerp-toast-in", toast.seq as usize),
                    gpui::Animation::new(Duration::from_millis(180)),
                    |el, t| el.opacity(t),
                )
                .into_any_element(),
        )
    }
}

/// Ends the sound being previewed. Its player stops on its own thread: stopping joins the player's threads, which
/// can take a moment and would hold the window here.
fn end_preview(preview: &mut Option<(String, Option<Player>)>) {
    if let Some((_, Some(player))) = preview.take() {
        crate::player::player_view::stop_player(Some(player), None);
    }
}
