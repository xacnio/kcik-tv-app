//! Making a clip: Kick drafts the last three minutes (of the live stream, the archive up to the rewound point,
//! or a past broadcast up to the picture); the dialog loops the kept part between two handles (10 s to 3 min).

use crate::system::i18n::{t, tf};
use crate::ui::kit::Aspect as _;
use crate::player::player_view as pv;
use crate::root::{Root, Route, go};
use crate::player::vod::VodTarget;
use crate::{ui::cards, ui::kit, system::rt, ui::theme, ui, ui::widgets};
use gpui::{
    Bounds, ClickEvent, Context, CursorStyle, Entity, EventEmitter, FocusHandle, FontWeight,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription, WeakEntity, Window,
    canvas, div, prelude::*, px, relative,
};
use gpui_component::input::{Input, InputEvent, InputState};
use kciktv_core::api_clips::{
    ClipDraft, ClipSource, FinalizedClip, MAX_CLIP_SECONDS, MAX_TITLE_CHARS, MIN_CLIP_SECONDS,
};
use kciktv_player::{AudioOutput, Event, Options, Player, State};
use std::time::{Duration, Instant};

/// The part kept at first: the draft's last minute.
const FIRST_KEEP: f64 = 60.;
/// After a seek the player's position lags behind for a moment: no looping meanwhile.
const SEEK_HOLD: Duration = Duration::from_millis(700);
/// A press this close (px) to a handle takes the handle.
const GRAB: f32 = 14.;
/// The trim bar's height.
const BAR_H: f32 = 46.;
const HANDLE_W: f32 = 10.;

/// The stream a clip is made from.
#[derive(Clone, Debug)]
pub struct ClipTarget {
    pub channel_slug: String,
    pub channel_name: String,
    /// The stream's title (the clip's title when none is given).
    pub title: String,
    /// Rewound: the broadcast's id and how far into its archive (seconds) the picture is.
    pub rewound: Option<(i64, f64)>,
    /// A past broadcast instead: its video's UUID and how far into it (seconds) the picture is.
    pub video: Option<(String, f64)>,
    pub volume: f32,
}

/// The dialog asks to be closed.
pub enum ClipMakerEvent {
    Closed,
}

enum Phase {
    /// Asking Kick for the draft.
    Preparing,
    Editing,
    Publishing,
    Done(FinalizedClip),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grip {
    Start,
    End,
    Head,
}

pub struct ClipMaker {
    root: WeakEntity<Root>,
    target: ClipTarget,
    phase: Phase,
    source: Option<ClipSource>,
    draft: Option<ClipDraft>,
    /// The draft's length and the part kept (seconds into the draft).
    length: f64,
    start: f64,
    end: f64,
    player: Option<Player>,
    picture_ready: bool,
    buffering: bool,
    pending_seek: Option<f64>,
    seek_hold: Instant,
    position: f64,
    drag: Option<Grip>,
    /// Paused by the drag (resumed when it ends).
    drag_paused: bool,
    title: Entity<InputState>,
    publish_error: Option<String>,
    copied: bool,
    focus: FocusHandle,
    focused: bool,
    /// Bumped with each player, so an older one's events are dropped.
    generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ClipMakerEvent> for ClipMaker {}

/// Kick's message in an error, else the error.
fn reason(e: &kciktv_core::Error) -> String {
    if let kciktv_core::Error::Status { status, body } = e {
        let message = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| {
                v.get("message")
                    .and_then(|m| m.as_str())
                    .map(|m| m.trim().to_string())
            })
            .filter(|m| !m.is_empty());
        return match message {
            Some(m) => format!("{status}: {m}"),
            None => status.to_string(),
        };
    }
    e.to_string()
}

impl ClipMaker {
    pub fn new(
        target: ClipTarget,
        root: WeakEntity<Root>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder(t("clip_title_hint")));
        // Kick's limit on titles: longer text is cut as it is typed.
        let limit = cx.subscribe_in(
            &title,
            window,
            |_, state, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    let text = state.read(cx).value();
                    if text.chars().count() > MAX_TITLE_CHARS {
                        let cut: String = text.chars().take(MAX_TITLE_CHARS).collect();
                        state.update(cx, |s, cx| s.set_value(cut, window, cx));
                    }
                    cx.notify();
                }
            },
        );
        let mut maker = ClipMaker {
            root,
            target,
            phase: Phase::Preparing,
            source: None,
            draft: None,
            length: 0.,
            start: 0.,
            end: 0.,
            player: None,
            picture_ready: false,
            buffering: false,
            pending_seek: None,
            seek_hold: Instant::now(),
            position: 0.,
            drag: None,
            drag_paused: false,
            title,
            publish_error: None,
            copied: false,
            focus: cx.focus_handle(),
            focused: false,
            generation: 0,
            _subscriptions: vec![limit],
        };
        maker.prepare(cx);
        maker
    }

    /// Finds what the draft is made from (the livestream's slug, or the archive's video), then asks for it.
    fn prepare(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Preparing;
        self.stop_player();
        let slug = self.target.channel_slug.clone();
        let rewound = self.target.rewound;
        let video = self.target.video.clone();
        let known = self.source.clone();
        let fetch = rt::spawn(async move {
            let api = rt::api();
            let source = match (known, video) {
                (Some(source), _) => source,
                // A past broadcast: from three minutes before the picture, so the draft ends where it is.
                (None, Some((uuid, at))) => {
                    let start = (at - kciktv_core::api_clips::DRAFT_SECONDS as f64)
                        .max(0.)
                        .floor() as i64;
                    ClipSource::Video { uuid, start }
                }
                (None, None) => match rewound {
                    // The archive's video, from three minutes before the rewound point (Kick's draft runs forward
                    // from its start), so the draft ends where the picture is.
                    Some((livestream_id, at)) => {
                        let uuid = api
                            .broadcast_video_id(&slug, livestream_id, true)
                            .await
                            .map_err(|e| reason(&e))?
                            .ok_or_else(|| t("clip_only_live").to_string())?;
                        let start = (at - kciktv_core::api_clips::DRAFT_SECONDS as f64)
                            .max(0.)
                            .floor() as i64;
                        ClipSource::Video { uuid, start }
                    }
                    None => {
                        // The live broadcast's video, as kick.com's clip button takes it.
                        let video_id = api
                            .live_video_id(&slug)
                            .await
                            .map_err(|e| reason(&e))?
                            .ok_or_else(|| t("clip_only_live").to_string())?;
                        ClipSource::Live { video_id }
                    }
                },
            };
            let draft = api
                .create_clip_draft(&source)
                .await
                .map_err(|e| reason(&e))?;
            Ok::<_, String>((source, draft))
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |m, cx| {
                if !matches!(m.phase, Phase::Preparing) {
                    return;
                }
                match result {
                    Some(Ok((source, draft))) => m.edit(source, draft, cx),
                    Some(Err(e)) => m.phase = Phase::Failed(tf("clip_error", &[&e]).to_string()),
                    None => m.phase = Phase::Failed(tf("clip_error", &[&"cancelled"]).to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn edit(&mut self, source: ClipSource, draft: ClipDraft, cx: &mut Context<Self>) {
        let Some(url) = draft.video_url().map(str::to_string) else {
            self.phase = Phase::Failed(t("clip_url_missing").to_string());
            return;
        };
        self.length = draft.duration().max(MIN_CLIP_SECONDS);
        self.end = self.length;
        self.start = (self.length - FIRST_KEEP).max(0.);
        self.position = self.start;
        self.source = Some(source);
        self.draft = Some(draft);
        self.phase = Phase::Editing;
        self.open_player(&url, cx);
    }

    fn open_player(&mut self, url: &str, cx: &mut Context<Self>) {
        self.stop_player();
        self.generation += 1;
        let options = Options {
            audio: AudioOutput::Default,
            volume: self.target.volume.max(0.2),
            muted: false,
            min_buffer: Duration::from_millis(1_000),
            ..Default::default()
        };
        let player = pv::open_recording(url, options);
        let events = player.events();
        self.player = Some(player);
        self.picture_ready = false;
        self.buffering = true;
        self.pending_seek = Some(self.start);
        let Some(events) = events else { return };
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let batch: Vec<Event> = events.try_iter().collect();
                let alive = this.update(cx, |m, cx| {
                    if m.generation != generation {
                        return false;
                    }
                    for event in batch {
                        m.on_event(event);
                    }
                    m.tick(cx);
                    true
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn stop_player(&mut self) {
        self.generation += 1;
        pv::stop_player(self.player.take(), None);
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Opened(_) => {
                if let Some(at) = self.pending_seek.take() {
                    self.seek(at);
                }
            }
            Event::FirstPicture => {
                self.picture_ready = true;
                self.buffering = false;
            }
            Event::State(State::Buffering) => self.buffering = true,
            Event::State(State::Playing) => self.buffering = false,
            // Played out: round again.
            Event::State(State::Ended) => {
                self.seek(self.start);
                if let Some(p) = &self.player {
                    p.resume();
                }
            }
            _ => {}
        }
    }

    fn seek(&mut self, at: f64) {
        if let Some(p) = &self.player {
            p.seek(at.clamp(0., self.length));
            self.position = at;
            self.seek_hold = Instant::now();
        }
    }

    /// Loops the part kept and follows the position.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let Some(player) = &self.player else { return };
        if self.seek_hold.elapsed() < SEEK_HOLD || self.drag.is_some() {
            return;
        }
        let Some(position) = player.position() else {
            return;
        };
        if !player.is_paused() && (position > self.end + 0.25 || position < self.start - 0.75) {
            self.seek(self.start);
        } else if (position - self.position).abs() >= 0.1 {
            self.position = position;
            cx.notify();
        }
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let Some(paused) = self.player.as_ref().map(|p| p.is_paused()) else {
            return;
        };
        if paused && self.position >= self.end - 0.3 {
            self.seek(self.start);
        }
        if let Some(p) = &self.player {
            if paused { p.resume() } else { p.pause() }
        }
        cx.notify();
    }

    fn set_start(&mut self, at: f64) {
        let at = at.clamp(0., (self.length - MIN_CLIP_SECONDS).max(0.));
        self.start = at;
        if self.end - at < MIN_CLIP_SECONDS {
            self.end = (at + MIN_CLIP_SECONDS).min(self.length);
        }
        if self.end - at > MAX_CLIP_SECONDS {
            self.end = at + MAX_CLIP_SECONDS;
        }
    }

    fn set_end(&mut self, at: f64) {
        let at = at.clamp(MIN_CLIP_SECONDS.min(self.length), self.length);
        self.end = at;
        if at - self.start < MIN_CLIP_SECONDS {
            self.start = (at - MIN_CLIP_SECONDS).max(0.);
        }
        if at - self.start > MAX_CLIP_SECONDS {
            self.start = at - MAX_CLIP_SECONDS;
        }
    }

    /// A press, a drag or the release on the trim bar at `fraction` of it; `width` is the bar's in px.
    fn on_bar(&mut self, fraction: f32, width: f32, phase: BarPhase, cx: &mut Context<Self>) {
        let at = fraction as f64 * self.length;
        match phase {
            BarPhase::Down => {
                let to_px = |t: f64| (t / self.length.max(1.)) as f32 * width;
                let x = fraction * width;
                let (ds, de) = ((x - to_px(self.start)).abs(), (x - to_px(self.end)).abs());
                let grip = if ds <= GRAB && ds <= de {
                    Grip::Start
                } else if de <= GRAB {
                    Grip::End
                } else {
                    Grip::Head
                };
                self.drag = Some(grip);
                self.drag_paused = false;
                if grip != Grip::Head {
                    if let Some(p) = self.player.as_ref().filter(|p| !p.is_paused()) {
                        p.pause();
                        self.drag_paused = true;
                    }
                }
                self.drag_to(grip, at);
            }
            BarPhase::Move => {
                if let Some(grip) = self.drag {
                    self.drag_to(grip, at);
                }
            }
            BarPhase::Up => {
                if let Some(grip) = self.drag.take() {
                    self.drag_to(grip, at);
                    // Plays the edge moved: the start from there, the end's last seconds.
                    let from = match grip {
                        Grip::Start => self.start,
                        Grip::End => (self.end - 3.).max(self.start),
                        Grip::Head => self.position.clamp(self.start, self.end),
                    };
                    self.seek(from);
                    if std::mem::take(&mut self.drag_paused) {
                        if let Some(p) = &self.player {
                            p.resume();
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    fn drag_to(&mut self, grip: Grip, at: f64) {
        match grip {
            Grip::Start => {
                self.set_start(at);
                self.position = self.start;
            }
            Grip::End => {
                self.set_end(at);
                self.position = self.end;
            }
            Grip::Head => self.position = at.clamp(self.start, self.end),
        }
    }

    fn valid(&self) -> bool {
        let kept = self.end - self.start;
        (MIN_CLIP_SECONDS - 0.01..=MAX_CLIP_SECONDS + 0.01).contains(&kept)
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Editing) || !self.valid() {
            return;
        }
        let (Some(source), Some(draft)) = (self.source.clone(), self.draft.as_ref()) else {
            return;
        };
        let typed = self.title.read(cx).value().trim().to_string();
        let title = if !typed.is_empty() {
            typed
        } else if !self.target.title.trim().is_empty() {
            self.target
                .title
                .trim()
                .chars()
                .take(MAX_TITLE_CHARS)
                .collect()
        } else {
            t("untitled_clip").to_string()
        };
        let (id, start, kept) = (draft.id.clone(), self.start, self.end - self.start);
        self.phase = Phase::Publishing;
        self.publish_error = None;
        if let Some(p) = &self.player {
            p.pause();
        }
        let fetch = rt::spawn(async move {
            rt::api()
                .finalize_clip(&source, &id, start, kept, &title)
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |m, cx| {
                match result {
                    Some(Ok(clip)) => {
                        m.stop_player();
                        m.phase = Phase::Done(clip);
                    }
                    other => {
                        m.phase = Phase::Editing;
                        m.publish_error = Some(match other {
                            Some(Err(kciktv_core::Error::Status { status, .. })) => {
                                tf("clip_publish_failed", &[&status]).to_string()
                            }
                            Some(Err(e)) => tf("clip_error", &[&e]).to_string(),
                            _ => tf("clip_error", &[&"cancelled"]).to_string(),
                        });
                        if let Some(p) = &m.player {
                            p.resume();
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.stop_player();
        cx.emit(ClipMakerEvent::Closed);
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.close(cx);
        }
    }

    fn header(&self, icon: &str, title: SharedString, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .child(widgets::icon_tile(icon, 36., theme::accent()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(title),
                    )
                    .when(!self.target.title.is_empty(), |d| {
                        d.child(
                            div()
                                .text_sm()
                                .text_color(theme::muted())
                                .truncate()
                                .child(self.target.title.clone()),
                        )
                    }),
            )
            .child(
                kit::icon_button("clip-x", "x", t("close"))
                    .on_click(cx.listener(|m, _: &ClickEvent, _, cx| m.close(cx))),
            )
    }

    fn preview(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let paused = self.player.as_ref().is_none_or(|p| p.is_paused());
        let mut stage = div()
            .id("clip-preview")
            .relative()
            .w_full()
            .aspect(16. / 9.)
            .rounded(px(theme::R_MD))
            .overflow_hidden()
            .bg(gpui::black())
            .cursor_pointer()
            .on_click(cx.listener(|m, _: &ClickEvent, _, cx| m.toggle_play(cx)));
        if let Some(picture) = pv::texture(self.player.as_ref()).filter(|_| self.picture_ready) {
            stage = stage.child(pv::picture(picture, window));
        }
        if !self.picture_ready || self.buffering {
            stage = stage.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::spinner("clip-preview-spin", 28.)),
            );
        }
        let kept = (self.position - self.start).clamp(0., self.end - self.start);
        stage.child(
            div()
                .absolute()
                .left(px(theme::S3))
                .right(px(theme::S3))
                .bottom(px(theme::S3))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    pv::glass_disc("clip-play", if paused { "play" } else { "pause" }, 36., 18.)
                        .on_click(cx.listener(|m, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            m.toggle_play(cx);
                        })),
                )
                .child(pv::bar_pill(
                    format!("{} / {}", pv::clock(kept), pv::clock(self.end - self.start)),
                    pv::white(0.92),
                )),
        )
    }

    fn trim_bar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let length = self.length.max(1.);
        let (s, e) = ((self.start / length) as f32, (self.end / length) as f32);
        let head = ((self.position / length) as f32).clamp(0., 1.);
        let accent = theme::accent();
        let me = cx.entity().downgrade();
        let dragging = self.drag.is_some();
        let handle = |at: f32, id: &'static str| {
            div()
                .id(id)
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(at))
                .ml(px(-HANDLE_W / 2.))
                .w(px(HANDLE_W))
                .rounded(px(3.))
                .bg(accent)
                .cursor(CursorStyle::ResizeLeftRight)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(2.))
                        .h(px(14.))
                        .rounded_full()
                        .bg(theme::alpha(0x000000, 0.45)),
                )
        };
        let bar = div()
            .relative()
            .w_full()
            .h(px(BAR_H))
            .rounded(px(theme::R_MD))
            .bg(theme::field())
            .border_1()
            .border_color(theme::edge())
            // Outside the part kept: darker.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(relative(s))
                    .rounded_l(px(theme::R_MD))
                    .bg(theme::alpha(0x000000, 0.35)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(e))
                    .right_0()
                    .rounded_r(px(theme::R_MD))
                    .bg(theme::alpha(0x000000, 0.35)),
            )
            // The part kept.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(s))
                    .w(relative((e - s).max(0.)))
                    .bg(theme::alpha(theme::accent_hex(), 0.16))
                    .border_t_2()
                    .border_b_2()
                    .border_color(accent),
            )
            // The playhead.
            .child(
                div()
                    .absolute()
                    .top(px(-3.))
                    .bottom(px(-3.))
                    .left(relative(head))
                    .ml(px(-1.))
                    .w(px(2.))
                    .rounded_full()
                    .bg(gpui::white()),
            )
            .child(handle(s, "clip-grip-start"))
            .child(handle(e, "clip-grip-end"))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let width = f32::from(bounds.size.width).max(1.);
                        let down = me.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                            if phase.bubble()
                                && event.button == MouseButton::Left
                                && bounds.contains(&event.position)
                            {
                                cx.stop_propagation();
                                let f = fraction_at(bounds, event.position);
                                let _ =
                                    down.update(cx, |m, cx| m.on_bar(f, width, BarPhase::Down, cx));
                            }
                        });
                        if dragging {
                            let moved = me.clone();
                            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                                if phase.bubble() {
                                    let f = fraction_at(bounds, event.position);
                                    let _ = moved
                                        .update(cx, |m, cx| m.on_bar(f, width, BarPhase::Move, cx));
                                }
                            });
                            let up = me.clone();
                            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                                if phase.bubble() && event.button == MouseButton::Left {
                                    let f = fraction_at(bounds, event.position);
                                    let _ =
                                        up.update(cx, |m, cx| m.on_bar(f, width, BarPhase::Up, cx));
                                }
                            });
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        let kept = self.end - self.start;
        let mono = |text: String| {
            div()
                .font_family(theme::FONT_MONO)
                .text_xs()
                .text_color(theme::muted())
                .child(text)
        };
        div().flex().flex_col().gap(px(theme::S2)).child(bar).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme::S3))
                .child(mono(format!(
                    "{}  →  {}",
                    pv::clock(self.start),
                    pv::clock(self.end)
                )))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::dim())
                        .truncate()
                        .child(t("clip_trim_hint")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(theme::field())
                        .border_1()
                        .border_color(if self.valid() {
                            theme::edge()
                        } else {
                            theme::warning().into()
                        })
                        .child(ui::icon("scissors", 12.).text_color(theme::accent()))
                        .child(
                            div()
                                .font_family(theme::FONT_MONO)
                                .text_xs()
                                .text_color(theme::text())
                                .child(pv::clock(kept)),
                        ),
                ),
        )
    }

    fn editing(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let publishing = matches!(self.phase, Phase::Publishing);
        let publish = if publishing {
            widgets::busy_button("clip-publish", t("publishing")).into_any_element()
        } else if self.valid() {
            kit::primary("clip-publish", Some("scissors"), t("publish"))
                .on_click(cx.listener(|m, _: &ClickEvent, _, cx| m.publish(cx)))
                .into_any_element()
        } else {
            kit::primary("clip-publish", Some("scissors"), t("publish"))
                .opacity(0.45)
                .cursor_default()
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .child(self.preview(window, cx))
            .child(self.trim_bar(cx))
            .child(self.title_field(cx))
            .when_some(self.publish_error.clone(), |d, e| {
                d.child(widgets::notice("triangle-alert", theme::warning(), e))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(theme::S2))
                    .child(
                        widgets::ghost_button("clip-cancel", None, t("cancel"))
                            .on_click(cx.listener(|m, _: &ClickEvent, _, cx| m.close(cx))),
                    )
                    .child(publish),
            )
    }

    fn title_field(&self, cx: &mut Context<Self>) -> gpui::Div {
        let count = self.title.read(cx).value().chars().count();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::muted())
                            .child(t("clip_title_label")),
                    )
                    .child(
                        div()
                            .font_family(theme::FONT_MONO)
                            .text_xs()
                            .text_color(theme::dim())
                            .child(format!("{count}/{MAX_TITLE_CHARS}")),
                    ),
            )
            .child(Input::new(&self.title).h(px(38.)))
    }

    fn preparing(&self) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .child(
                div()
                    .relative()
                    .w_full()
                    .aspect(16. / 9.)
                    .child(ui::skeleton(
                        "clip-prep-sk",
                        relative(1.),
                        relative(1.),
                        theme::R_MD,
                    ))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(theme::S2))
                            .child(ui::spinner("clip-prep-spin", 28.))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme::muted())
                                    .child(t("clip_preparing")),
                            ),
                    ),
            )
            .child(ui::skeleton(
                "clip-prep-bar",
                relative(1.),
                px(BAR_H),
                theme::R_MD,
            ))
    }

    fn failed(&self, message: &str, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .child(widgets::notice(
                "triangle-alert",
                theme::warning(),
                message.to_string(),
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(theme::S2))
                    .child(
                        widgets::ghost_button("clip-fail-close", None, t("close"))
                            .on_click(cx.listener(|m, _: &ClickEvent, _, cx| m.close(cx))),
                    )
                    .child(
                        kit::primary("clip-retry", Some("refresh-cw"), t("retry"))
                            .on_click(cx.listener(|m, _: &ClickEvent, _, cx| m.prepare(cx))),
                    ),
            )
    }

    fn done(&self, clip: &FinalizedClip, cx: &mut Context<Self>) -> gpui::Div {
        let url = cards::clip_url(&self.target.channel_slug, &clip.id);
        let thumbnail = clip
            .thumbnail_url
            .clone()
            .filter(|u| !u.is_empty())
            .or_else(|| {
                self.draft
                    .as_ref()
                    .and_then(|d| d.thumbnails.first().cloned())
            })
            .unwrap_or_default();
        let seconds = clip
            .duration
            .filter(|d| *d > 0.)
            .unwrap_or(self.end - self.start);
        let copy = url.clone();
        let browser = url.clone();
        let (copy_icon, copy_tip) = if self.copied {
            ("check", t("copied"))
        } else {
            ("copy", t("copy_link"))
        };
        let root = self.root.clone();
        let target = VodTarget::Clip {
            id: clip.id.clone(),
            channel_slug: self.target.channel_slug.clone(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .child(
                div()
                    .flex()
                    .gap(px(theme::S4))
                    .items_center()
                    .child(
                        div().w(px(220.)).flex_none().child(
                            cards::picture_r(&thumbnail, 9. / 16., theme::R_MD, cx).child(
                                div()
                                    .absolute()
                                    .bottom_1()
                                    .right_1()
                                    .child(cards::over_pill(Some("scissors"), pv::clock(seconds))),
                            ),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(theme::S2))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::muted())
                                    .child(t("clip_url_label")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(theme::S2))
                                    .pl(px(theme::S3))
                                    .pr(px(4.))
                                    .h(px(40.))
                                    .rounded(px(theme::R_MD))
                                    .bg(theme::field())
                                    .border_1()
                                    .border_color(theme::edge())
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(theme::FONT_MONO)
                                            .text_xs()
                                            .child(url.clone()),
                                    )
                                    .child(
                                        kit::icon_button("clip-copy", copy_icon, copy_tip)
                                            .size(px(30.))
                                            .on_click(cx.listener(
                                                move |m, _: &ClickEvent, _, cx| {
                                                    cx.write_to_clipboard(
                                                        gpui::ClipboardItem::new_string(
                                                            copy.clone(),
                                                        ),
                                                    );
                                                    m.copied = true;
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::dim())
                                    .child(t("clip_processing_note")),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .flex_wrap()
                    .gap(px(theme::S2))
                    .child(
                        widgets::ghost_button("clip-done-close", None, t("close"))
                            .on_click(cx.listener(|m, _: &ClickEvent, _, cx| m.close(cx))),
                    )
                    .child(
                        kit::button("clip-browser", Some("external-link"), t("open_in_browser"))
                            .on_click(move |_, _, cx| cx.open_url(&browser)),
                    )
                    .child(
                        kit::primary("clip-open", Some("play"), t("open_clip")).on_click(
                            cx.listener(move |m, _: &ClickEvent, _, cx| {
                                m.close(cx);
                                go(&root, Route::Vod(target.clone()), cx);
                            }),
                        ),
                    ),
            )
    }
}

#[derive(Clone, Copy)]
enum BarPhase {
    Down,
    Move,
    Up,
}

fn fraction_at(bounds: Bounds<Pixels>, position: Point<Pixels>) -> f32 {
    let width = f32::from(bounds.size.width).max(1.0);
    ((f32::from(position.x) - f32::from(bounds.origin.x)) / width).clamp(0.0, 1.0)
}

impl Drop for ClipMaker {
    fn drop(&mut self) {
        pv::stop_player(self.player.take(), None);
    }
}

impl Render for ClipMaker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            window.focus(&self.focus);
        }
        let name = if self.target.channel_name.is_empty() {
            self.target.channel_slug.clone()
        } else {
            self.target.channel_name.clone()
        };
        let (icon, heading) = match &self.phase {
            Phase::Done(_) => ("circle-check", t("clip_created")),
            _ => ("scissors", tf("create_clip", &[&name])),
        };
        let header = self.header(icon, heading, cx);
        let body = match &self.phase {
            Phase::Preparing => self.preparing(),
            Phase::Editing | Phase::Publishing => self.editing(window, cx),
            Phase::Done(clip) => {
                let clip = clip.clone();
                self.done(&clip, cx)
            }
            Phase::Failed(message) => {
                let message = message.clone();
                self.failed(&message, cx)
            }
        };
        // As wide as the window's height leaves room for the preview (the rest of the card is ~400 px tall).
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let card_w = ((height - 400.).max(200.) * 16. / 9. + 2. * theme::S6)
            .clamp(440., 760.)
            .min((width - 2. * theme::S6).max(320.));
        let card = theme::float_pane_r(theme::R_PANEL)
            .id("clip-card")
            .w(px(card_w))
            .max_h(px((height - 2. * theme::S6).max(240.)))
            .overflow_y_scroll()
            .p(px(theme::S6))
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            // Clicks inside stay inside.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(header)
            .child(body);
        div()
            .id("clip-maker")
            .key_context("ClipMaker")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .absolute()
            .inset_0()
            .occlude()
            .child(theme::veil())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(theme::S6))
                    .child(widgets::pop_in("clip-card-in", card)),
            )
    }
}
