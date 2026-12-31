//! Pieces the live and recorded players share: the picture, the controls over it, the settings and sound
//! panels, the loading/error/offline states, the stats card, the mini player, and non-blocking stop.

use crate::system::i18n::{t, tf};
use crate::{player::player_prefs, ui::theme, ui, ui::widgets};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Div, ElementId, FontWeight, Hsla,
    Image, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit,
    ParentElement, Pixels, Point, Render, SharedString, SharedTexture, Stateful, Styled, Window,
    canvas, div, img, linear_color_stop, linear_gradient, prelude::*, px, relative, surface,
};
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use gpui_component::tooltip::Tooltip;
use kciktv_player::Player;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the overlay stays after the mouse last moved.
pub const OVERLAY_FOR: Duration = Duration::from_secs(3);

/// Opens a recording: HLS through kciktv-hls and the player's demuxer (a seek reopens at its segment), else by URL.
pub fn open_recording(url: &str, options: kciktv_player::Options) -> Player {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if !path.to_ascii_lowercase().ends_with(".m3u8") {
        return open_file(url, options);
    }
    open_playlist(kciktv_hls::RecordedStream::new(url), options)
}

/// A file at `url` (an MP4) read in place through range requests, seeking in it.
pub fn open_file(url: &str, options: kciktv_player::Options) -> Player {
    Player::open_file(kciktv_hls::HttpFile::new(url), options)
}

/// Plays `stream` (see [`open_recording`]).
pub fn open_playlist(stream: kciktv_hls::RecordedStream, options: kciktv_player::Options) -> Player {
    let stream = Arc::new(stream);
    Player::open_recorded(
        move |at| {
            let (reader, duration) = stream
                .open_at(at)
                .map_err(|e| std::io::Error::other(e.spelled()))?;
            Ok((Box::new(reader) as Box<dyn std::io::Read + Send>, duration))
        },
        options,
    )
}

/// Stops `player` on its own thread (joining may wait on the network); a live reader is told to end its reads first.
pub fn stop_player(player: Option<Player>, stop: Option<kciktv_hls::StopHandle>) {
    if let Some(stop) = &stop {
        stop.stop();
    }
    if let Some(mut player) = player {
        let _ = std::thread::Builder::new()
            .name("player-stop".into())
            .spawn(move || {
                let started = Instant::now();
                player.stop();
                log::debug!("player stopped in {:.2}s", started.elapsed().as_secs_f64());
            });
    }
}

/// What a picture element draws: the player's shared texture and its shown-frame count (new when it changes).
#[derive(Clone)]
pub struct Picture {
    pub texture: SharedTexture,
    pub shared: Arc<kciktv_player::Shared>,
}

/// The player's picture, once one is on its texture.
pub fn texture(player: Option<&Player>) -> Option<Picture> {
    let player = player?;
    let info = player.surface()?;
    Some(Picture {
        texture: SharedTexture {
            handle: info.handle,
            id: info.id,
            width: info.width,
            height: info.height,
        },
        shared: player.shared.clone(),
    })
}

/// How the picture sits in the player: letterboxed (fit) or cropped to cover it (fill), as saved.
pub fn video_fit() -> ObjectFit {
    if player_prefs::get().fill {
        ObjectFit::Cover
    } else {
        ObjectFit::Contain
    }
}

/// Switches between fit and fill (saved; every player follows on its next draw).
pub fn toggle_fill() -> bool {
    let fill = !player_prefs::get().fill;
    player_prefs::update(|p| p.fill = fill);
    fill
}

/// "Fit" / "Fill", for the note after the shortcut.
pub fn fit_label(fill: bool) -> SharedString {
    if fill {
        t("player_fill")
    } else {
        t("player_fit")
    }
}

/// The picture filling its parent (fit or fill, as saved); redrawn only when a new frame lands on the texture.
pub fn picture(picture: Picture, window: &mut Window) -> AnyElement {
    follow_frames(&picture.shared, window);
    surface(picture.texture)
        .size_full()
        .object_fit(video_fit())
        .into_any_element()
}

/// The picture on the glass stage, corners rounded by `radius`, fading up once per `reveal_id`.
pub fn stage_picture(
    picture: Picture,
    window: &mut Window,
    radius: f32,
    reveal_id: impl Into<ElementId>,
) -> AnyElement {
    follow_frames(&picture.shared, window);
    // Pinned to the stage's box: a plain `size_full` child comes out 0 × 0 in a fixed-height stage.
    surface(picture.texture)
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(video_fit())
        .rounded(px(radius))
        .with_animation(
            reveal_id,
            Animation::new(Duration::from_millis(420)).with_easing(gpui::ease_in_out),
            |s, t| s.surface_opacity(t),
        )
        .into_any_element()
}

// ---- the page around the player ----

/// The gap around the player page's glass panels (the sidebar keeps the same one).
pub const PAGE_GAP: f32 = 10.;

/// The player's stage: a rounded glass pane over the backdrop (black in full screen). It clips square, so
/// full-bleed children must be rounded by [`stage_radius`].
pub fn stage_shell(id: &'static str, fullscreen: bool) -> Stateful<Div> {
    let shell = div()
        .id(id)
        .relative()
        .flex_1()
        .min_h(px(200.))
        .overflow_hidden();
    if fullscreen {
        shell.bg(gpui::black())
    } else {
        shell
            .rounded(px(theme::R_PANEL))
            .bg(linear_gradient(
                180.,
                linear_color_stop(theme::sheen(0.06), 0.),
                linear_color_stop(black(0.18), 1.),
            ))
            .border_1()
            .border_color(theme::edge())
            .child(theme::rim(theme::R_PANEL))
    }
}

/// The live page's stage: exactly the picture's box (`height` high), black behind letterboxing, no panel.
pub fn stage_bare(id: &'static str, height: f32) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .w_full()
        .h(px(height))
        .overflow_hidden()
        .rounded(px(theme::R_PANEL))
        .bg(gpui::black())
}

/// The corner radius of what fills the stage.
pub fn stage_radius(fullscreen: bool) -> f32 {
    if fullscreen { 0. } else { theme::R_PANEL - 1. }
}

/// A glass panel under or beside the player (header, chat replay): sheen and edge, no blur.
pub fn page_panel() -> Div {
    theme::glass_card_r(theme::R_PANEL)
}

/// A small glass chip in the player's header (viewers, uptime, date).
pub fn meta_chip(icon: &str, tint: impl Into<Hsla>, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(24.))
        .px(px(9.))
        .rounded_full()
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge())
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::text())
        .child(ui::icon(icon, 12.).text_color(tint.into()))
        .child(text.into())
}

/// The header's category chip: a green glass wash.
pub fn accent_chip(icon: &str, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(24.))
        .px(px(9.))
        .rounded_full()
        .bg(linear_gradient(
            180.,
            linear_color_stop(theme::alpha(theme::accent_hex(), 0.2), 0.),
            linear_color_stop(theme::alpha(theme::accent_hex(), 0.08), 1.),
        ))
        .border_1()
        .border_color(theme::alpha(theme::accent_hex(), 0.32))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::accent())
        .child(ui::icon(icon, 12.).text_color(theme::accent()))
        .child(text.into())
}

/// A channel avatar with a soft glowing ring (green while live).
pub fn avatar_glow(url: &str, size: f32, live: bool, cx: &mut App) -> Div {
    let ring: Hsla = if live {
        theme::accent().into()
    } else {
        theme::edge_strong()
    };
    div()
        .flex_none()
        .p(px(2.))
        .rounded_full()
        .border_2()
        .border_color(ring)
        .when(live, |d| {
            d.shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.3),
                offset: gpui::point(px(0.), px(0.)),
                blur_radius: px(14.),
                spread_radius: px(-2.),
            }])
        })
        .child(widgets::avatar(url, size, cx))
}

/// A view drawing a picture: whose frames it follows, the last count drawn, and whether it drew since told to redraw.
struct Follower {
    shared: std::sync::Weak<kciktv_player::Shared>,
    seen: u64,
    drawn: bool,
    /// The texture the view drew: a new frame on it only needs the scene shown again, not drawn again.
    surface: Option<kciktv_player::SurfaceInfo>,
    /// New frames shown without drawing the view since it last drew.
    presented: u32,
}

/// Frames shown by presenting alone before a full redraw checks the view still shows the picture (~1 s).
const PRESENTS_PER_DRAW: u32 = 30;

thread_local! {
    static FOLLOWERS: std::cell::RefCell<std::collections::HashMap<gpui::EntityId, Follower>> = Default::default();
    /// Views drawn again for every new frame (not only shown again): something of theirs moves with the video.
    static DRAW_EACH: std::cell::RefCell<std::collections::HashSet<gpui::EntityId>> = Default::default();
}

/// Redraws the current view on every video frame, not just re-presents it (a moving progress line); small views only.
pub fn draw_each_frame(window: &Window) {
    let view = window.current_view();
    DRAW_EACH.with(|d| {
        d.borrow_mut().insert(view);
    });
}

/// Redraws the current view on each new frame of `shared` (checked per refresh), until the player or picture goes.
fn follow_frames(shared: &Arc<kciktv_player::Shared>, window: &mut Window) {
    let view = window.current_view();
    let start = FOLLOWERS.with(|f| {
        let mut f = f.borrow_mut();
        match f.get_mut(&view) {
            Some(follower) => {
                if !std::ptr::eq(follower.shared.as_ptr(), Arc::as_ptr(shared)) {
                    follower.shared = Arc::downgrade(shared);
                }
                follower.seen = shared.frames.load(std::sync::atomic::Ordering::Relaxed);
                follower.drawn = true;
                follower.surface = *shared.surface.lock().unwrap();
                follower.presented = 0;
                false
            }
            None => {
                let seen = shared.frames.load(std::sync::atomic::Ordering::Relaxed);
                let surface = *shared.surface.lock().unwrap();
                f.insert(
                    view,
                    Follower {
                        shared: Arc::downgrade(shared),
                        seen,
                        drawn: true,
                        surface,
                        presented: 0,
                    },
                );
                true
            }
        }
    });
    if start {
        window.on_next_frame(move |window, cx| next_frame(view, window, cx));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Show {
    Nothing,
    /// The frame changed on the same texture: the scene as it was, shown again (no layout, no paint).
    Present,
    /// The view draws again (a new texture, or the periodic check that it still shows the picture).
    Draw,
}

fn next_frame(view: gpui::EntityId, window: &mut Window, cx: &mut App) {
    let (go_on, show) = FOLLOWERS.with(|f| {
        let mut f = f.borrow_mut();
        let Some(follower) = f.get_mut(&view) else {
            return (false, Show::Nothing);
        };
        let shared = follower.shared.upgrade();
        match shared {
            Some(shared) if follower.drawn => {
                let frames = shared.frames.load(std::sync::atomic::Ordering::Relaxed);
                if frames == follower.seen {
                    return (true, Show::Nothing);
                }
                follower.seen = frames;
                let same_texture = *shared.surface.lock().unwrap() == follower.surface;
                let draw_each = DRAW_EACH.with(|d| d.borrow().contains(&view));
                if same_texture && follower.presented < PRESENTS_PER_DRAW && !draw_each {
                    follower.presented += 1;
                    (true, Show::Present)
                } else {
                    follower.drawn = false;
                    (true, Show::Draw)
                }
            }
            _ => {
                f.remove(&view);
                DRAW_EACH.with(|d| d.borrow_mut().remove(&view));
                (false, Show::Nothing)
            }
        }
    });
    match show {
        Show::Present => {
            crate::system::profile::hit("video_present");
            window.request_present()
        }
        Show::Draw => {
            crate::system::profile::hit("video_draw");
            cx.notify(view)
        }
        Show::Nothing => {}
    }
    if go_on {
        window.on_next_frame(move |window, cx| next_frame(view, window, cx));
    }
}

/// Shows the overlay while the mouse moves, and for a while after.
#[derive(Clone, Copy)]
pub struct Overlay {
    last_activity: Instant,
}

impl Default for Overlay {
    fn default() -> Self {
        Overlay {
            last_activity: Instant::now(),
        }
    }
}

impl Overlay {
    /// Shows it again; true when it was hidden (worth a redraw).
    pub fn poke(&mut self) -> bool {
        let hidden = !self.recent();
        self.last_activity = Instant::now();
        hidden
    }

    pub fn recent(&self) -> bool {
        self.last_activity.elapsed() < OVERLAY_FOR
    }
}

pub fn white(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 1., alpha)
}

pub fn black(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 0., alpha)
}

/// `1:02:03` / `2:03`.
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as i64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

// ---- the controls over the picture ----

/// An icon button on the glass control bar (20 px icon on a 36 px disc) with a tooltip.
pub fn ctrl(id: impl Into<ElementId>, icon: &str, tip: impl Into<SharedString>) -> Stateful<Div> {
    ctrl_on(id, icon, tip, false)
}

/// The quality playing now (`1080p60`) from the picture's own height, so it follows Auto; opens the choices.
pub fn quality_badge(
    id: &'static str,
    height: u32,
    rates: &[(i32, f32)],
    open: bool,
) -> Stateful<Div> {
    let name = quality_name(height as i32, rates);
    let name = name.trim_end_matches("  HD").to_string();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(px(22.))
        .px(px(6.))
        .mr(px(4.))
        .rounded(px(5.))
        .text_color(if open {
            theme::accent().into()
        } else {
            white(0.92)
        })
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .font_family(theme::FONT_MONO)
        .cursor_pointer()
        .hover(|s| s.bg(white(0.12)))
        .child(name)
        .tooltip(|window, cx| Tooltip::new(t("quality_selection")).build(window, cx))
}

/// The same, washed green while `on` (a toggle that is on).
pub fn ctrl_on(
    id: impl Into<ElementId>,
    icon: &str,
    tip: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded_full()
        .border_1()
        .cursor_pointer()
        .when(on, |d| {
            d.bg(theme::selected())
                .border_color(theme::alpha(theme::accent_hex(), 0.35))
        })
        .when(!on, |d| d.border_color(gpui::transparent_black()))
        .hover(|s| {
            s.bg(theme::glass_fill_hover())
                .border_color(theme::edge_strong())
        })
        .active(|s| s.bg(theme::pressed()))
        .child(ui::icon(icon, 19.).text_color(if on {
            theme::accent().into()
        } else {
            white(0.95)
        }))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// The bar's play / pause: a brighter glass disc that leads the row.
pub fn play_ctrl(
    id: impl Into<ElementId>,
    icon: &str,
    tip: impl Into<SharedString>,
) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    let nudge = if icon == "play" { 2. } else { 0. };
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(38.))
        .rounded_full()
        .bg(linear_gradient(
            180.,
            linear_color_stop(white(0.22), 0.),
            linear_color_stop(white(0.1), 1.),
        ))
        .border_1()
        .border_color(white(0.2))
        .cursor_pointer()
        .hover(|s| {
            s.bg(linear_gradient(
                180.,
                linear_color_stop(white(0.3), 0.),
                linear_color_stop(white(0.15), 1.),
            ))
        })
        .active(|s| s.bg(white(0.12)))
        .child(ui::icon(icon, 19.).text_color(gpui::white()).ml(px(nudge)))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// The round play/pause button in the middle of a paused picture: a thick glass disc.
pub fn center_play(id: impl Into<ElementId>, playing: bool) -> Stateful<Div> {
    glass_disc(id, if playing { "pause" } else { "play" }, 72., 30.)
}

/// A round glass button floating over the picture (center play, replay).
pub fn glass_disc(
    id: impl Into<ElementId>,
    icon: &str,
    size: f32,
    icon_size: f32,
) -> Stateful<Div> {
    let nudge = if icon == "play" { icon_size * 0.1 } else { 0. };
    theme::float_pane()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .cursor_pointer()
        .hover(|s| {
            s.bg(linear_gradient(
                180.,
                linear_color_stop(theme::alpha(0x333333, 0.82), 0.),
                linear_color_stop(theme::alpha(0x1d1d1d, 0.78), 1.),
            ))
        })
        .child(
            ui::icon(icon, icon_size)
                .text_color(white(0.96))
                .ml(px(nudge)),
        )
}

/// A dark glass button without blur, for chrome drawn even while hidden (a blur there costs every frame).
pub fn scrim_disc(
    id: impl Into<ElementId>,
    icon: &str,
    size: f32,
    icon_size: f32,
) -> Stateful<Div> {
    let nudge = if icon == "play" { icon_size * 0.1 } else { 0. };
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .bg(linear_gradient(
            180.,
            linear_color_stop(theme::alpha(0x2d2d2d, 0.8), 0.),
            linear_color_stop(theme::alpha(0x121212, 0.78), 1.),
        ))
        .border_1()
        .border_color(theme::edge_strong())
        .cursor_pointer()
        .hover(|s| s.bg(theme::alpha(0x363636, 0.92)).border_color(white(0.24)))
        .child(
            ui::icon(icon, icon_size)
                .text_color(white(0.96))
                .ml(px(nudge)),
        )
}

/// The control bar's strip, flush with the picture's bottom: the video under it blurred and shaded, fading in.
pub fn control_dock(fullscreen: bool) -> Div {
    let side = if fullscreen { theme::S4 } else { theme::S3 };
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .rounded_b(px(stage_radius(fullscreen)))
        .backdrop_blur(px(theme::FLOAT_BLUR))
        .backdrop_blur_fade(px(DOCK_FADE + 30.))
        .bg(linear_gradient(
            180.,
            linear_color_stop(theme::alpha(0x000000, 0.), 0.),
            linear_color_stop(theme::alpha(0x000000, 0.46), 1.),
        ))
        .flex()
        .flex_col()
        .gap(px(1.))
        .px(px(side))
        .pt(px(DOCK_FADE))
        .pb(px(6.))
}

/// The shade above the controls, where it fades in.
const DOCK_FADE: f32 = 28.;

/// How far above the stage's bottom edge the dock ends (for panels opened above it).
pub fn dock_top(_fullscreen: bool, seek: bool) -> f32 {
    6. + 38. + if seek { 19. } else { 0. } + 2. + theme::S2
}

/// A floating glass strip along the top of the picture; `fill` spans the width, else it fits its content.
pub fn top_scrim(fill: bool) -> Div {
    let bar = theme::float_pane_r(theme::R_LG)
        .absolute()
        .top(px(theme::S3))
        .left(px(theme::S3))
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .pl(px(theme::S2))
        .pr(px(theme::S3))
        .py(px(theme::S2));
    if fill {
        bar.right(px(theme::S3))
    } else {
        bar.max_w(px(560.))
    }
}

/// Below this stage width the bar drops its less used buttons (they move into the settings menu).
pub const COMPACT_BELOW: f32 = 720.;

/// The stage's width: the window less the sidebar, the chat beside it and the page's gaps.
pub fn stage_width(window: &Window, sidebar: bool, chat: f32) -> f32 {
    let gaps = if sidebar {
        PAGE_GAP * if chat > 0. { 3. } else { 2. }
    } else {
        0.
    };
    f32::from(window.viewport_size().width)
        - if sidebar {
            theme::sidebar_page_w(window)
        } else {
            0.
        }
        - chat
        - gaps
}

/// A run of the control bar: icon buttons side by side.
pub fn ctrl_row() -> Div {
    div().flex().items_center().gap(px(2.))
}

/// Time on the bar, in tabular figures.
pub fn time_text(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .font_family(theme::FONT_MONO)
        .text_size(px(13.))
        .text_color(white(0.92))
        .child(text.into())
}

/// A small pill on the bar (playback speed, catch-up).
pub fn bar_pill(text: impl Into<SharedString>, tint: Hsla) -> Div {
    div()
        .flex_none()
        .h(px(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(tint.opacity(0.14))
        .border_1()
        .border_color(tint.opacity(0.35))
        .text_color(tint)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .font_family(theme::FONT_MONO)
        .child(text.into())
}

/// Red LIVE at the live edge; a grey "Go live" pill (clickable) when behind it.
pub fn live_pill(id: impl Into<ElementId>, at_edge: bool) -> Stateful<Div> {
    let pill = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(24.))
        .px(px(10.))
        .rounded_full()
        .border_1()
        .text_xs()
        .font_weight(FontWeight::BOLD);
    if at_edge {
        pill.bg(theme::glass_fill())
            .border_color(theme::edge_strong())
            .text_color(gpui::white())
            .child(crate::ui::widgets::live_dot())
            .child(t("live_badge"))
    } else {
        pill.bg(theme::glass_fill())
            .border_color(theme::edge_strong())
            .text_color(white(0.9))
            .cursor_pointer()
            .hover(|s| {
                s.bg(theme::glass_fill_hover())
                    .border_color(theme::alpha(0xeb0400, 0.5))
            })
            .child(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .bg(theme::alpha(0xff5a5c, 0.85)),
            )
            .child(t("player_go_live"))
    }
}

/// The volume: the speaker button, and its slider sliding open while the mouse is over either.
pub fn volume_control(
    id: &'static str,
    muted: bool,
    volume: f32,
    slider: &gpui::Entity<SliderState>,
    open: bool,
    on_mute: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let silent = muted || volume <= 0.001;
    let icon = if silent {
        "volume-x"
    } else if volume < 0.5 {
        "volume-1"
    } else {
        "volume-2"
    };
    let tip = if muted {
        t("player_unmute")
    } else {
        t("player_mute")
    };
    // Sets the level (0-1) as a move of the slider would (the page listens to its changes).
    let set: Rc<dyn Fn(f32, &mut Window, &mut App)> = {
        let slider = slider.clone();
        Rc::new(move |level, window, cx| {
            let value = (level.clamp(0., 1.) * 100.).round();
            slider.update(cx, |s, cx| {
                s.set_value(value, window, cx);
                cx.emit(SliderEvent::Change(value.into()));
            });
        })
    };
    let shown = if muted { 0. } else { volume };
    let dragging = VOLUME_DRAG.load(std::sync::atomic::Ordering::Relaxed);
    let wheel = set.clone();
    let mut group = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .on_hover(on_hover)
        // The wheel over the speaker or the bar: 5 % a notch.
        .on_scroll_wheel(move |event, window, cx| {
            let dy = f32::from(event.delta.pixel_delta(px(20.)).y);
            if dy.abs() > 0.5 {
                cx.stop_propagation();
                wheel(
                    (shown + if dy > 0. { 0.05 } else { -0.05 }).clamp(0., 1.),
                    window,
                    cx,
                );
            }
        })
        .child(ctrl(SharedString::from(format!("{id}-button")), icon, tip).on_click(on_mute));
    // Open while hovered, and through a drag (the mouse may leave it while the button is down).
    if open || dragging {
        group = group.child(
            div()
                .flex_none()
                .overflow_hidden()
                .child(
                    div()
                        .w(px(84.))
                        .pl(px(4.))
                        .pr(px(10.))
                        .child(volume_bar(shown, dragging, set)),
                )
                .with_animation(
                    SharedString::from(format!("{id}-open")),
                    Animation::new(Duration::from_millis(160)).with_easing(gpui::ease_out_quint()),
                    |d, t| d.w(px(84. * t)).opacity(t),
                ),
        );
    }
    group.into_any_element()
}

/// A volume drag is on (the bar stays open and follows the mouse anywhere until the button comes up).
static VOLUME_DRAG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The volume as a bar: press anywhere on it, or press and drag (also past its ends), to set the level.
fn volume_bar(
    level: f32,
    dragging: bool,
    set: Rc<dyn Fn(f32, &mut Window, &mut App)>,
) -> AnyElement {
    let level = level.clamp(0., 1.);
    let thumb = if dragging { 14. } else { 12. };
    div()
        .relative()
        .h(px(18.))
        .w_full()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top(px(7.5))
                .left_0()
                .right_0()
                .h(px(3.))
                .rounded_full()
                .bg(theme::ink(0.25))
                .child(
                    div()
                        .h_full()
                        .w(relative(level))
                        .rounded_full()
                        .bg(theme::accent()),
                ),
        )
        .child(
            div()
                .absolute()
                .top(px((18. - thumb) / 2.))
                .left(relative(level))
                .ml(px(-thumb / 2.))
                .size(px(thumb))
                .rounded_full()
                .bg(gpui::white()),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let down = set.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase.bubble()
                            && event.button == MouseButton::Left
                            && bounds.contains(&event.position)
                        {
                            cx.stop_propagation();
                            VOLUME_DRAG.store(true, std::sync::atomic::Ordering::Relaxed);
                            down(fraction_at(bounds, event.position), window, cx);
                            window.refresh();
                        }
                    });
                    if VOLUME_DRAG.load(std::sync::atomic::Ordering::Relaxed) {
                        let moved = set.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                                moved(fraction_at(bounds, event.position), window, cx);
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase.bubble() && event.button == MouseButton::Left {
                                cx.stop_propagation();
                                VOLUME_DRAG.store(false, std::sync::atomic::Ordering::Relaxed);
                                window.refresh();
                            }
                        });
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

/// The volume slider's state, 0-100, at the saved volume.
pub fn volume_state(cx: &mut App) -> gpui::Entity<SliderState> {
    let volume = crate::pages::settings::get().volume;
    cx.new(|_| {
        SliderState::new()
            .min(0.)
            .max(100.)
            .step(1.)
            .default_value((volume * 100.).round())
    })
}

// ---- the seek bar ----

/// What a seek bar reports: the fraction under the mouse, and whether the button came up (seek) or a drag goes on.
pub type SeekFn = Rc<dyn Fn(f32, bool, &mut Window, &mut App)>;
/// Where the mouse is over the bar (none once it leaves).
pub type HoverFn = Rc<dyn Fn(Option<f32>, &mut Window, &mut App)>;

/// The width of the still over the seek bar.
const PREVIEW_W: f32 = 192.;

/// A seek bar's state for one frame.
pub struct Seek {
    /// Played so far (0-1).
    pub fraction: f32,
    /// Where a drag is (0-1).
    pub dragging: Option<f32>,
    /// Loaded up to (0-1).
    pub buffered: Option<f32>,
    /// Where the mouse is, and the time shown above it there.
    pub hover: Option<(f32, SharedString)>,
    /// A still of the video there: `Some(None)` while it loads, `None` when the video has none.
    pub preview: Option<Option<Arc<gpui::RenderImage>>>,
    pub on_seek: SeekFn,
    pub on_hover: HoverFn,
}

fn fraction_at(bounds: Bounds<Pixels>, position: Point<Pixels>) -> f32 {
    let width = f32::from(bounds.size.width).max(1.0);
    ((f32::from(position.x) - f32::from(bounds.origin.x)) / width).clamp(0.0, 1.0)
}

/// A thin seek bar that grows on hover; a press starts a drag that follows the mouse anywhere until release.
pub fn seek_bar(seek: Seek) -> AnyElement {
    let Seek {
        fraction,
        dragging,
        buffered,
        hover,
        preview,
        on_seek,
        on_hover,
    } = seek;
    let active = dragging.is_some();
    let hot = active || hover.is_some();
    let shown = dragging.unwrap_or(fraction).clamp(0.0, 1.0);
    let track_h = if hot { 5. } else { 3. };
    let thumb = if active {
        15.
    } else if hot {
        13.
    } else {
        0.
    };
    let mut track = div()
        .relative()
        .w_full()
        .h(px(track_h))
        .rounded_full()
        .bg(white(0.16));
    if let Some(buffered) = buffered {
        track = track.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .rounded_full()
                .w(relative(buffered.clamp(0., 1.)))
                .bg(white(0.3)),
        );
    }
    if let Some((at, _)) = &hover {
        // Where a click would go, lighter than played.
        if *at > shown {
            track = track.child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(relative(shown))
                    .w(relative(*at - shown))
                    .rounded_full()
                    .bg(white(0.42)),
            );
        }
    }
    track = track.child(
        div()
            .absolute()
            .left_0()
            .top_0()
            .h_full()
            .rounded_full()
            .w(relative(shown))
            .bg(theme::accent_fill())
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.3),
                offset: gpui::point(px(0.), px(0.)),
                blur_radius: px(8.),
                spread_radius: px(-1.),
            }]),
    );
    let tooltip = hover.map(|(at, label)| {
        // As wide as the still (when there is one), kept inside the bar's ends.
        let width = if preview.is_some() {
            PREVIEW_W + 8.
        } else {
            88.
        };
        let at = at.clamp(0.035, 0.965);
        let time = theme::float_pane()
            .px(px(10.))
            .py(px(4.))
            .rounded_full()
            .font_family(theme::FONT_MONO)
            .text_xs()
            .text_color(white(0.95))
            .child(label);
        let mut column = div().flex().flex_col().items_center().gap(px(6.));
        if let Some(still) = preview {
            let frame = div()
                .w(px(PREVIEW_W))
                .h(px(PREVIEW_W * 9. / 16.))
                .rounded(px(theme::R_MD))
                .overflow_hidden()
                .bg(gpui::black())
                .border_1()
                .border_color(white(0.18))
                .shadow(vec![gpui::BoxShadow {
                    color: theme::alpha(0x000000, 0.5),
                    offset: gpui::point(px(0.), px(6.)),
                    blur_radius: px(18.),
                    spread_radius: px(0.),
                }]);
            column = column.child(match still {
                Some(image) => frame.child(
                    gpui::img(image)
                        .size_full()
                        .rounded(px(theme::R_MD - 1.))
                        .object_fit(ObjectFit::Cover),
                ),
                None => frame.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::ui::spinner("seek-preview-spin", 18.)),
                ),
            });
        }
        div()
            .absolute()
            .bottom(px(24.))
            .left(relative(at))
            .ml(px(-width / 2.))
            .w(px(width))
            .flex()
            .justify_center()
            .child(column.child(time))
    });
    let listener = on_seek.clone();
    let hovering = on_hover.clone();
    div()
        .id("seek-bar")
        .relative()
        .w_full()
        .h(px(18.))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(track)
        .when(thumb > 0., |d| {
            d.child(
                div()
                    .absolute()
                    .top(px((18. - thumb) / 2.))
                    .left(relative(shown))
                    .ml(px(-thumb / 2.))
                    .size(px(thumb))
                    .rounded_full()
                    .bg(gpui::white())
                    .border_2()
                    .border_color(theme::accent())
                    .shadow(vec![gpui::BoxShadow {
                        color: theme::alpha(0x000000, 0.3),
                        offset: gpui::point(px(0.), px(0.)),
                        blur_radius: px(10.),
                        spread_radius: px(0.),
                    }]),
            )
        })
        .children(tooltip)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let down = listener.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase.bubble()
                            && event.button == MouseButton::Left
                            && bounds.contains(&event.position)
                        {
                            cx.stop_propagation();
                            down(fraction_at(bounds, event.position), false, window, cx);
                        }
                    });
                    let over = hovering.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase.bubble() {
                            let inside = bounds.contains(&event.position);
                            over(
                                inside.then(|| fraction_at(bounds, event.position)),
                                window,
                                cx,
                            );
                        }
                    });
                    if let Some(last) = dragging {
                        // A quick click can release before the release listener is drawn (or outside the window): the first
                        // move without the button held ends the drag.
                        let moved = listener.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase.bubble() {
                                if event.pressed_button == Some(MouseButton::Left) {
                                    moved(fraction_at(bounds, event.position), false, window, cx);
                                } else {
                                    moved(last, true, window, cx);
                                }
                            }
                        });
                        // Heard first (capture), so nothing over the bar can keep the release from it.
                        let up = listener.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase.capture() && event.button == MouseButton::Left {
                                up(fraction_at(bounds, event.position), true, window, cx);
                            }
                        });
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

// ---- states over the stage ----

/// The picture-to-be dimmed under a gradient, behind a question or a state, rounded by `radius` (the stage's).
pub fn backdrop(image: Option<Arc<Image>>, radius: f32) -> Div {
    div()
        .absolute()
        .inset_0()
        .when_some(image, |d, image| {
            d.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(px(radius))
                    .opacity(0.22),
            )
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(linear_gradient(
                    0.,
                    linear_color_stop(black(0.7), 0.),
                    linear_color_stop(black(0.2), 1.),
                )),
        )
}

/// Content fading in once (220 ms) without a wrapper, so its own sizing (`flex_1`, `min_w_0`) still holds.
pub fn enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(220)).with_easing(gpui::ease_in_out),
            |d, t| d.opacity(t),
        )
        .into_any_element()
}

/// The opening state: a dimmed backdrop rounded by `radius` with a spinner and a line; no backdrop on the glass stage.
pub fn opening(
    id: impl Into<ElementId>,
    backdrop: Option<Arc<Image>>,
    label: Option<SharedString>,
    radius: f32,
) -> Div {
    let id: ElementId = id.into();
    let with_picture = backdrop.is_some();
    div()
        .absolute()
        .inset_0()
        .when_some(backdrop, |d, image| {
            d.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(px(radius))
                    .opacity(0.22),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .bg(linear_gradient(
                        0.,
                        linear_color_stop(black(0.85), 0.),
                        linear_color_stop(black(0.35), 1.),
                    )),
            )
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(theme::S3))
                .child(
                    div()
                        .relative()
                        .size(px(68.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!with_picture, |d| {
                            d.bg(theme::glass_fill())
                                .border_1()
                                .border_color(theme::edge())
                        })
                        .child(ui::spinner(id, 40.)),
                )
                .when_some(label, |d, label| {
                    d.child(
                        div()
                            .px(px(12.))
                            .py(px(4.))
                            .rounded_full()
                            .bg(black(0.28))
                            .border_1()
                            .border_color(theme::edge())
                            .text_sm()
                            .text_color(white(0.8))
                            .child(label),
                    )
                }),
        )
}

/// [`opening`] over `picture` (the stream's last thumbnail, blurred), fading in.
pub fn opening_over(
    id: impl Into<ElementId>,
    picture: Arc<gpui::RenderImage>,
    label: Option<SharedString>,
    radius: f32,
) -> Div {
    let id: ElementId = id.into();
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .child(
            img(picture)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_animation(
                    ElementId::Name(format!("{id}-in").into()),
                    gpui::Animation::new(std::time::Duration::from_millis(300))
                        .with_easing(gpui::ease_out_quint()),
                    |picture, delta| picture.opacity(delta),
                ),
        )
        // A soft vignette, so the spinner and its label stand out.
        .child(div().absolute().inset_0().bg(linear_gradient(
            0.,
            linear_color_stop(black(0.4), 0.),
            linear_color_stop(black(0.05), 1.),
        )))
        .child(opening(id, None, label, radius))
}

/// A position run on smoothly between reports so a progress line glides; never a step ahead, follows jumps back.
#[derive(Default)]
pub struct SmoothClock {
    /// The last position reported, and when it was first seen.
    base: Option<(f64, std::time::Instant)>,
    shown: f64,
}

impl SmoothClock {
    /// How long a report is run on past (about a step).
    const AHEAD: f64 = 1.1;

    /// The position to show for `reported` (seconds).
    pub fn at(&mut self, reported: f64) -> f64 {
        let now = std::time::Instant::now();
        match self.base {
            Some((pos, _)) if (pos - reported).abs() < 1e-3 => {}
            _ => self.base = Some((reported, now)),
        }
        let (pos, since) = self.base.unwrap_or((reported, now));
        let run = pos + since.elapsed().as_secs_f64().min(Self::AHEAD);
        // Forward only, but for a jump back (a loop, a seek).
        self.shown = if run + 0.5 < self.shown {
            run
        } else {
            run.max(self.shown)
        };
        self.shown
    }

    pub fn reset(&mut self) {
        *self = SmoothClock::default();
    }
}

/// A spinner alone in the middle (buffering over a picture), on a glass disc.
pub fn spinner_over(id: impl Into<ElementId>) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            theme::float_pane()
                .relative()
                .size(px(64.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .child(ui::spinner(id, 34.)),
        )
}

/// A designed state on the stage: an icon in a tinted disc, a title, a line and the actions, on a dark card.
pub fn stage_state(
    icon: &str,
    tint: gpui::Rgba,
    title: impl Into<SharedString>,
    message: Option<SharedString>,
    actions: Vec<AnyElement>,
) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(px(theme::S6))
        .child(state_card(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme::S3))
                .px(px(theme::S8))
                .py(px(theme::S6))
                .max_w(px(480.))
                .child(widgets::state_disc(icon, tint))
                .child(
                    div()
                        .pt(px(2.))
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_center()
                        .child(title.into()),
                )
                .when_some(message, |d, m| {
                    // The card's width, not the text's: a long error wraps instead of running out of the card.
                    d.child(
                        div()
                            .w_full()
                            .text_sm()
                            .text_center()
                            .text_color(theme::muted())
                            .child(m),
                    )
                })
                .when(!actions.is_empty(), |d| {
                    // No wrap: a wrapped second row is not counted in the card's height and spills out of it.
                    d.child(
                        div()
                            .pt(px(theme::S1))
                            .flex()
                            .flex_none()
                            .justify_center()
                            .gap(px(theme::S2))
                            .children(actions),
                    )
                }),
        ))
}

/// A thick glass card over the stage (states, the end screen): it blurs what is under it.
pub fn state_card(content: Div) -> Div {
    theme::float_pane_r(theme::R_PANEL).child(content)
}

/// The page's picture is in the pop-out window.
pub fn popped_state(
    id: &str,
    on_return: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    stage_state(
        "picture-in-picture-2",
        theme::accent(),
        t("player_popped"),
        Some(t("player_popped_desc")),
        vec![
            widgets::primary_button_icon(
                SharedString::from(format!("{id}-return")),
                Some("minimize-2"),
                t("player_bring_back"),
            )
            .on_click(on_return)
            .into_any_element(),
        ],
    )
}

/// A short message at the top of the picture.
pub fn flash(text: impl Into<SharedString>) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .absolute()
        .top(px(theme::S4))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(ui::fade_in(
            ElementId::Name(text.clone()),
            theme::float_pane()
                .max_w(px(560.))
                .px(px(theme::S4))
                .py(px(theme::S2))
                .rounded_full()
                .text_sm()
                .text_color(theme::text())
                .child(text),
        ))
        .into_any_element()
}

/// Automatic captions over the picture (above the controls when shown), or a note while they get ready.
pub fn captions_overlay(
    line: Option<&SharedString>,
    fullscreen: bool,
    controls: Option<bool>,
    height: f32,
) -> Option<AnyElement> {
    let prefs = player_prefs::get();
    if !prefs.captions {
        return None;
    }
    let bottom = match controls {
        Some(seek) => dock_top(fullscreen, seek) + theme::S2,
        None => (height * 0.07).max(theme::S4),
    };
    let style = prefs.caption_style.clone();
    let size = (height * prefs.caption_size.share() * style.scale).clamp(10., 80.);
    // Being edited (its menu open, dragged), the caption stays though its words are over.
    let line = crate::player::caption_look::shown_line(line);
    match (line.as_ref(), crate::player::captions::notice()) {
        // Drawn as styled, where placed (dragged there, or set in Settings).
        (Some(line), _) => Some(crate::player::caption_look::placed(
            "player",
            crate::player::caption_look::stack(line, size, &style),
            [theme::S4, theme::S4, bottom, theme::S4],
            0.84,
            crate::player::caption_look::steady_width(size, &style),
        )),
        (None, Some(note)) => Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(bottom))
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded_full()
                        .bg(black(0.6))
                        .text_xs()
                        .text_color(white(0.85))
                        .child(
                            gpui_component::Icon::empty()
                                .path("icons/captions.svg")
                                .size_3p5()
                                .text_color(white(0.85)),
                        )
                        .child(note),
                )
                .into_any_element(),
        ),
        (None, None) => None,
    }
}

/// Captions over a small picture `height` high (mini player, pop-out), `bottom` above its foot; no drag or menu.
pub fn small_captions(line: Option<&SharedString>, height: f32, bottom: f32) -> Option<AnyElement> {
    let prefs = player_prefs::get();
    if !prefs.captions {
        return None;
    }
    let line = line?;
    let style = prefs.caption_style.clone();
    let size = (height * prefs.caption_size.share() * style.scale).clamp(10., 48.);
    let width = crate::player::caption_look::steady_width(size, &style);
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(bottom))
            .px(px(6.))
            .flex()
            .justify_center()
            .child(
                div()
                    .max_w(relative(0.96))
                    .when(width > 0., |d| d.w(px(width)))
                    .child(crate::player::caption_look::stack(line, size, &style)),
            )
            .into_any_element(),
    )
}

/// The CC toggle: captions on or off (saved, every player follows); a right click opens the captions panel.
pub fn captions_ctrl(id: &'static str, open: MenuAction) -> impl IntoElement {
    let on = player_prefs::get().captions;
    ctrl_on(id, "captions", t("captions_title"), on)
        .on_click(move |_: &ClickEvent, window, cx| {
            player_prefs::update(|p| p.captions = !on);
            crate::player::captions::retry();
            if !on {
                crate::player::models::ask_for_speech(cx);
            }
            window.refresh();
        })
        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
            cx.stop_propagation();
            open(window, cx);
        })
}

/// What the captions row shows: off, or on with the spoken language (and the translation's).
pub fn captions_value() -> SharedString {
    let prefs = player_prefs::get();
    let on = prefs.captions;
    let mut value = if !on {
        t("captions_off").to_string()
    } else if prefs.caption_language == "auto" {
        match crate::player::captions::heard_language() {
            Some(code) => language_name(&code).to_string(),
            None => t("captions_auto").to_string(),
        }
    } else {
        language_name(&prefs.caption_language).to_string()
    };
    if on && prefs.translate {
        value = format!("{value} → {}", language_name(&crate::player::translate::target()));
    }
    value.into()
}

/// A spoken language's name in its own language ("Türkçe", "English").
pub fn language_name(code: &str) -> SharedString {
    let name = match code {
        "en" => "English",
        "tr" => "Türkçe",
        "es" => "Español",
        "pt" => "Português",
        "de" => "Deutsch",
        "fr" => "Français",
        "it" => "Italiano",
        "ru" => "Русский",
        "ar" => "العربية",
        "pl" => "Polski",
        "nl" => "Nederlands",
        "ja" => "日本語",
        "ko" => "한국어",
        "zh" => "中文",
        "uk" => "Українська",
        "sv" => "Svenska",
        "fi" => "Suomi",
        "cs" => "Čeština",
        "ro" => "Română",
        "el" => "Ελληνικά",
        "hu" => "Magyar",
        "id" => "Bahasa Indonesia",
        "vi" => "Tiếng Việt",
        "th" => "ไทย",
        "hi" => "हिन्दी",
        "fa" => "فارسی",
        "he" => "עברית",
        other => return SharedString::from(other.to_uppercase()),
    };
    SharedString::from(name)
}

/// The stats card: monospace rows on a translucent card in the top-left corner.
pub fn stats_card(
    top: f32,
    lines: Vec<(SharedString, String)>,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    theme::float_pane_r(theme::R_FLOAT)
        .id("stats-card")
        .absolute()
        .top(px(top))
        .left(px(theme::S3))
        .min_w(px(300.))
        .p(px(theme::S3))
        .flex()
        .flex_col()
        .gap(px(3.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .pb(px(6.))
                .child(ui::icon("activity", 14.).text_color(theme::accent()))
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("player_stats_title")),
                )
                .child(
                    div()
                        .id("stats-close")
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::hover()))
                        .on_click(on_close)
                        .child(ui::icon("x", 14.).text_color(theme::muted())),
                ),
        )
        .children(lines.into_iter().map(|(k, v)| {
            div()
                .flex()
                .gap(px(theme::S3))
                .text_xs()
                .child(
                    div()
                        .w(px(104.))
                        .flex_none()
                        .text_color(theme::dim())
                        .child(k),
                )
                .child(
                    div()
                        .font_family(theme::FONT_MONO)
                        .text_color(white(0.92))
                        .child(v),
                )
        }))
        .into_any_element()
}

// ---- the mini player ----

/// A press on the mini player that may become a drag: where it began, the place then, and whether it moved enough.
#[derive(Clone, Copy)]
struct MiniDrag {
    from: Point<Pixels>,
    start: (f32, f32),
    moved: bool,
}

static MINI_DRAG: std::sync::Mutex<Option<MiniDrag>> = std::sync::Mutex::new(None);
/// The place while it is dragged (saved on letting go).
static MINI_LIVE: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);
/// The page it floats over and its own size, as last laid out (for keeping it inside).
static MINI_ROOM: std::sync::Mutex<(Bounds<Pixels>, gpui::Size<Pixels>)> = std::sync::Mutex::new((
    Bounds {
        origin: Point {
            x: Pixels::ZERO,
            y: Pixels::ZERO,
        },
        size: gpui::Size {
            width: Pixels::ZERO,
            height: Pixels::ZERO,
        },
    },
    gpui::Size {
        width: Pixels::ZERO,
        height: Pixels::ZERO,
    },
));
/// A press moving this far is a drag.
const MINI_DRAG_AFTER: f32 = 4.;

/// The mini player's gaps to the right and bottom (dragged, saved, or the corner), kept inside the page.
fn mini_place() -> (f32, f32) {
    let place = (*MINI_LIVE.lock().unwrap_or_else(|e| e.into_inner()))
        .or(player_prefs::get().mini_place)
        .unwrap_or((theme::S4, theme::S4));
    keep_mini_inside(place)
}

fn keep_mini_inside((right, bottom): (f32, f32)) -> (f32, f32) {
    let (room, size) = *MINI_ROOM.lock().unwrap_or_else(|e| e.into_inner());
    let max_right = f32::from(room.size.width - size.width) - theme::S2;
    let max_bottom = f32::from(room.size.height - size.height) - theme::S2;
    if max_right <= theme::S2 || max_bottom <= theme::S2 {
        return (right, bottom);
    }
    (
        right.clamp(theme::S2, max_right),
        bottom.clamp(theme::S2, max_bottom),
    )
}

fn end_mini_drag(window: &mut Window) {
    let drag = MINI_DRAG.lock().unwrap_or_else(|e| e.into_inner()).take();
    let live = MINI_LIVE.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let (Some(drag), Some(place)) = (drag, live)
        && drag.moved
    {
        // Saved once, when let go.
        player_prefs::update(|p| p.mini_place = Some(keep_mini_inside(place)));
    }
    window.refresh();
}

/// What the mini player in the corner shows (a live stream, or a recording left playing).
pub struct MiniPlayer {
    pub texture: Option<Picture>,
    /// An icon and a line in place of the picture (offline, failed, sound only).
    pub note: Option<(String, SharedString)>,
    /// Opening: a spinner over `backdrop`.
    pub waiting: bool,
    pub backdrop: Option<Arc<Image>>,
    pub paused: bool,
    /// A red dot by the name.
    pub live: bool,
    pub avatar: String,
    pub name: String,
    pub title: String,
    /// How far a recording is (0-1): a thin bar along the picture's bottom.
    pub progress: Option<f32>,
    /// The automatic caption on screen.
    pub caption: Option<SharedString>,
    pub on_pause: Rc<dyn Fn(&mut App)>,
    pub on_expand: Rc<dyn Fn(&mut App)>,
    pub on_close: Rc<dyn Fn(&mut App)>,
}

/// The player in a corner while another page is open: the picture, hover buttons, and the channel under it.
pub fn mini_player(mini: MiniPlayer, window: &mut Window, cx: &mut App) -> AnyElement {
    let MiniPlayer {
        texture,
        note,
        waiting,
        backdrop,
        paused,
        live,
        avatar,
        name,
        title,
        progress,
        caption,
        on_pause,
        on_expand,
        on_close,
    } = mini;
    // The picture inset in the glass, its corners rounded (the surface rounds itself; the box clips square).
    const MINI_R: f32 = theme::R_LG - 6.;
    let mut picture = div()
        .id("mini-picture")
        .group("mini")
        .relative()
        .w_full()
        .h(px(190.))
        .rounded(px(MINI_R))
        .bg(gpui::black())
        .cursor_pointer();
    {
        let expand = on_expand.clone();
        picture = picture.on_click(move |_, _, cx| expand(cx));
    }
    match (texture, note) {
        (Some(texture), _) => {
            picture = picture.child(stage_picture(texture, window, MINI_R, "mini-reveal"));
        }
        (None, Some((icon, text))) => {
            picture = picture.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(theme::S2))
                    .px(px(theme::S4))
                    .child(ui::icon(&icon, 26.).text_color(theme::muted()))
                    .child(
                        div()
                            .text_sm()
                            .text_center()
                            .text_color(theme::muted())
                            .child(text),
                    ),
            );
        }
        (None, None) if waiting => {
            picture = picture.child(opening("mini-opening", backdrop, None, MINI_R));
        }
        _ => {}
    }
    if let Some(progress) = progress {
        picture = picture.child(
            div()
                .absolute()
                .left(px(MINI_R))
                .right(px(MINI_R))
                .bottom(px(4.))
                .h(px(3.))
                .rounded_full()
                .bg(white(0.18))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .w(relative(progress.clamp(0., 1.)))
                        .bg(theme::accent_fill()),
                ),
        );
    }
    // Drawn (transparent) even when not hovered: no blur in here.
    let hover_controls = div()
        .absolute()
        .inset_0()
        .rounded(px(MINI_R))
        .when(!paused, |d| {
            d.opacity(0.).group_hover("mini", |s| s.opacity(1.))
        })
        .bg(linear_gradient(
            180.,
            linear_color_stop(black(0.45), 0.),
            linear_color_stop(black(0.2), 1.),
        ))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    scrim_disc(
                        "mini-pause",
                        if paused { "play" } else { "pause" },
                        52.,
                        24.,
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        on_pause(cx);
                    }),
                ),
        )
        .child(
            div()
                .absolute()
                .top(px(8.))
                .right(px(8.))
                .flex()
                .gap(px(6.))
                .child(
                    scrim_disc("mini-expand", "maximize-2", 30., 15.)
                        .tooltip(|window, cx| Tooltip::new(t("player_open_page")).build(window, cx))
                        .on_click({
                            let expand = on_expand.clone();
                            move |_, _, cx| {
                                cx.stop_propagation();
                                expand(cx);
                            }
                        }),
                )
                .child(
                    scrim_disc("mini-close", "x", 30., 15.)
                        .tooltip(|window, cx| Tooltip::new(t("close")).build(window, cx))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_close(cx);
                        }),
                ),
        );
    picture = picture.children(small_captions(caption.as_ref(), 190., 8.));
    picture = picture.child(hover_controls);
    let (right, bottom) = mini_place();
    let dragging = MINI_DRAG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|d| d.moved);
    // Thick glass over the page: it frosts what scrolls under it. Dragged anywhere on the page.
    let pane = theme::float_pane_r(theme::R_LG)
        .id("mini-player")
        // Floats over the page: clicks, hover and the wheel stop here instead of reaching the cards under it.
        .occlude()
        .absolute()
        .right(px(right))
        .bottom(px(bottom))
        .when(dragging, |d| d.cursor(gpui::CursorStyle::ClosedHand))
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, _, _| {
            *MINI_DRAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(MiniDrag {
                from: e.position,
                start: (right, bottom),
                moved: false,
            });
        })
        .on_mouse_move(|e: &MouseMoveEvent, window, _| {
            let mut drag = MINI_DRAG.lock().unwrap_or_else(|e| e.into_inner());
            let Some(d) = drag.as_mut() else { return };
            if e.pressed_button != Some(MouseButton::Left) {
                *drag = None;
                return;
            }
            let moved = e.position - d.from;
            if !d.moved && f32::from(moved.x.abs().max(moved.y.abs())) >= MINI_DRAG_AFTER {
                d.moved = true;
                drop(drag);
                window.refresh();
            }
        })
        .on_mouse_up(MouseButton::Left, |_: &MouseUpEvent, _, _| {
            // A click, not a drag: nothing to keep.
            let mut drag = MINI_DRAG.lock().unwrap_or_else(|e| e.into_inner());
            if drag.is_some_and(|d| !d.moved) {
                *drag = None;
            }
        })
        .child(
            canvas(
                |bounds, _, _| {
                    MINI_ROOM.lock().unwrap_or_else(|e| e.into_inner()).1 = bounds.size;
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .w(px(352.))
        .p(px(6.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(picture)
        .child(
            div()
                .id("mini-info")
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .px(px(6.))
                .py(px(6.))
                .rounded(px(MINI_R))
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .on_click(move |_, _, cx| on_expand(cx))
                .child(avatar_glow(&avatar, 28., live, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(name),
                                )
                                .when(live, |d| {
                                    d.child(
                                        div().size(px(6.)).rounded_full().bg(theme::live()).shadow(
                                            vec![gpui::BoxShadow {
                                                color: theme::alpha(0xeb0400, 0.7),
                                                offset: gpui::point(px(0.), px(0.)),
                                                blur_radius: px(6.),
                                                spread_radius: px(0.),
                                            }],
                                        ),
                                    )
                                }),
                        )
                        .when(!title.is_empty(), |d| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .child(title),
                            )
                        }),
                )
                .child(ui::icon("chevron-right", 16.).text_color(theme::dim())),
        )
        .with_animation(
            "mini-in",
            Animation::new(Duration::from_millis(200)).with_easing(gpui::ease_out_quint()),
            move |d, t| d.opacity(t).bottom(px(bottom - (1. - t) * 12.)),
        );
    // Over the whole page, without taking its clicks (no hitbox of its own); while dragged, a cover follows
    // the pointer anywhere on it.
    let mut layer = div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                |bounds, _, _| {
                    MINI_ROOM.lock().unwrap_or_else(|e| e.into_inner()).0 = bounds;
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(pane);
    if dragging {
        layer = layer.child(
            div()
                .id("mini-drag")
                .absolute()
                .inset_0()
                .occlude()
                .cursor(gpui::CursorStyle::ClosedHand)
                .on_mouse_move(|e: &MouseMoveEvent, window, _| {
                    let drag = *MINI_DRAG.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(d) = drag else { return };
                    let moved = e.position - d.from;
                    let place = keep_mini_inside((
                        d.start.0 - f32::from(moved.x),
                        d.start.1 - f32::from(moved.y),
                    ));
                    *MINI_LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(place);
                    window.refresh();
                })
                .on_mouse_up(MouseButton::Left, |_: &MouseUpEvent, window, _| {
                    end_mini_drag(window)
                })
                .on_mouse_up_out(MouseButton::Left, |_: &MouseUpEvent, window, _| {
                    end_mini_drag(window)
                }),
        );
    }
    layer.into_any_element()
}

// ---- the settings panel ----

/// What a menu entry runs.
pub type MenuAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// The real frame rate from the player's frame count (the stream's figure is the quick-start rendition's).
#[derive(Default)]
pub struct FpsMeter {
    since: std::cell::Cell<Option<(Instant, u64)>>,
    rate: std::cell::Cell<f64>,
}

impl FpsMeter {
    pub fn measure(&self, frames: u64) -> f64 {
        match self.since.get() {
            Some((at, from)) if frames >= from => {
                let elapsed = at.elapsed().as_secs_f64();
                if elapsed >= 1.0 {
                    self.rate.set((frames - from) as f64 / elapsed);
                    self.since.set(Some((Instant::now(), frames)));
                }
            }
            _ => {
                self.since.set(Some((Instant::now(), frames)));
                self.rate.set(0.0);
            }
        }
        self.rate.get()
    }
}

/// A rendition's name with its frame rate when the playlist gives one: `720p60`, `1080p60  HD`.
pub fn quality_name(height: i32, rates: &[(i32, f32)]) -> String {
    let fps = rates
        .iter()
        .find(|(h, _)| *h == height)
        .map_or(0, |(_, f)| f.round() as i32);
    let name = if fps > 0 {
        format!("{height}p{fps}")
    } else {
        format!("{height}p")
    };
    if height >= 1080 {
        format!("{name}  HD")
    } else {
        name
    }
}

/// Playback speeds offered for recordings.
pub const SPEEDS: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

/// `1.5x`, or Normal.
pub fn speed_label(speed: f64) -> SharedString {
    if (speed - 1.0).abs() < 1e-3 {
        t("player_speed_normal")
    } else {
        SharedString::from(format!("{speed}x"))
    }
}

pub fn catch_up_label(mode: player_prefs::CatchUp) -> SharedString {
    match mode {
        player_prefs::CatchUp::Off => t("catch_up_off"),
        player_prefs::CatchUp::Low => t("catch_up_low"),
        player_prefs::CatchUp::High => t("catch_up_high"),
    }
}

/// Brings the player's sound effects in line with the saved ones (each tick).
pub fn follow_effects(player: Option<&Player>) {
    if let Some(player) = player {
        let wanted = player_prefs::effects();
        if player.effects() != wanted {
            player.set_effects(wanted);
        }
    }
}

// ---- the sound panel: equalizer and noise reduction ----

const EQ_RANGE: f32 = 20.;

/// A preset's name in the UI language.
pub fn preset_label(name: &str) -> SharedString {
    let key = match name {
        "Flat" => "eq_preset_flat",
        "Bass boost" => "eq_preset_bass",
        "Vocal" => "eq_preset_vocal",
        "Pop" => "eq_preset_pop",
        "Rock" => "eq_preset_rock",
        "Jazz" => "eq_preset_jazz",
        "Classical" => "eq_preset_classical",
        "Metal" => "eq_preset_metal",
        _ => return SharedString::from(name.to_string()),
    };
    t(key)
}

fn band_label(index: usize) -> SharedString {
    t([
        "eq_pre_amp",
        "player_eq_bass",
        "player_eq_low_mid",
        "player_eq_mid",
        "player_eq_high_mid",
        "player_eq_treble",
    ][index])
}

fn denoise_label(level: player_prefs::DenoiseLevel) -> SharedString {
    use player_prefs::DenoiseLevel as D;
    t(match level {
        D::Off => "nr_off",
        D::Low => "nr_low",
        D::Medium => "nr_medium",
        D::High => "nr_high",
        D::VoiceFocus => "nr_voice",
    })
}

/// A small chip in the sound panel.
fn panel_chip(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let chip = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(px(26.))
        .px(px(10.))
        .rounded_full()
        .border_1()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer();
    if on {
        chip.bg(theme::selected())
            .border_color(theme::alpha(theme::accent_hex(), 0.40))
            .text_color(theme::accent())
    } else {
        chip.bg(theme::glass_fill())
            .border_color(theme::edge())
            .text_color(theme::muted())
            .hover(|s| {
                s.bg(theme::glass_fill_hover())
                    .border_color(theme::edge_strong())
                    .text_color(theme::text())
            })
    }
    .child(label.into())
}

/// Pre-amp and five band sliders with presets, and noise reduction levels; changes are saved and heard at once.
pub struct EqPanel {
    sliders: Vec<gpui::Entity<SliderState>>,
    on_close: MenuAction,
    _subscriptions: Vec<gpui::Subscription>,
}

impl EqPanel {
    pub fn new(on_close: MenuAction, cx: &mut gpui::Context<Self>) -> Self {
        let prefs = player_prefs::get();
        let mut sliders = Vec::new();
        let mut subscriptions = Vec::new();
        for (index, value) in prefs.eq.iter().enumerate() {
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(-EQ_RANGE)
                    .max(EQ_RANGE)
                    .step(1.)
                    .default_value(value.clamp(-EQ_RANGE, EQ_RANGE))
            });
            subscriptions.push(cx.subscribe(&slider, move |_, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event;
                let value = value.end();
                let prefs = player_prefs::get();
                // Moved by hand (not set to match a preset).
                if (prefs.eq[index].clamp(-EQ_RANGE, EQ_RANGE) - value).abs() >= 0.5 {
                    player_prefs::update(|p| {
                        p.eq[index] = value;
                        p.eq_on = true;
                        p.eq_preset = None;
                    });
                }
                cx.notify();
            }));
            sliders.push(slider);
        }
        EqPanel {
            sliders,
            on_close,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for EqPanel {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let prefs = player_prefs::get();
        // A preset picked elsewhere: the sliders follow.
        for (slider, value) in self.sliders.iter().zip(prefs.eq) {
            let value = value.clamp(-EQ_RANGE, EQ_RANGE);
            if (slider.read(cx).value().end() - value).abs() >= 0.5 {
                slider.update(cx, |s, cx| s.set_value(value, window, cx));
            }
        }
        let on_close = self.on_close.clone();
        let mut presets = div().flex().flex_wrap().gap(px(6.));
        for (name, _) in player_prefs::EQ_PRESETS {
            let chosen = prefs.eq_on && prefs.eq_preset.as_deref() == Some(name);
            presets = presets.child(
                panel_chip(
                    SharedString::from(format!("eq-{name}")),
                    preset_label(name),
                    chosen,
                )
                .on_click(move |_, _, _| player_prefs::apply_preset(name)),
            );
        }
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(!prefs.eq_on, |d| d.opacity(0.55));
        for (index, slider) in self.sliders.iter().enumerate() {
            let value = slider.read(cx).value().end();
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .h(px(26.))
                    .child(
                        div()
                            .w(px(72.))
                            .flex_none()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(band_label(index)),
                    )
                    .child(div().flex_1().child(Slider::new(slider)))
                    .child(
                        div()
                            .w(px(48.))
                            .flex_none()
                            .text_xs()
                            .text_right()
                            .font_family(theme::FONT_MONO)
                            .child(format!("{value:+.0} dB")),
                    ),
            );
        }
        let mut denoise = div().flex().flex_wrap().gap(px(6.));
        for level in player_prefs::DenoiseLevel::ALL {
            denoise = denoise.child(
                panel_chip(
                    SharedString::from(format!("nr-{}", level.label())),
                    denoise_label(level),
                    prefs.denoise == level,
                )
                .on_click(move |_, _, _| player_prefs::update(|p| p.denoise = level)),
            );
        }
        let eq_on = prefs.eq_on;
        let section = |icon: &str, title: SharedString| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(ui::icon(icon, 14.).text_color(theme::muted()))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::muted())
                        .child(title),
                )
        };
        // Two columns side by side (the equalizer, the noise reduction) so the panel stays short enough for the
        // player; it wraps into one column only when the player is narrow.
        let equalizer = div()
            .w(px(300.))
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(section("music-2", t("player_equalizer")))
            .child(rows)
            .child(presets);
        let noise = div()
            .w(px(240.))
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .pl(px(theme::S4))
            .border_l_1()
            .border_color(theme::edge())
            .child(section("mic", t("nr_title")))
            .child(div().text_xs().text_color(theme::dim()).child(t("nr_desc")))
            .child(denoise);
        let panel = theme::float_pane_r(theme::R_PANEL)
            .id("eq-panel")
            .p(px(theme::S4))
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(widgets::icon_tile(
                        "sliders-horizontal",
                        30.,
                        theme::accent(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::BOLD)
                            .child(t("player_sound_effects")),
                    )
                    .child(
                        panel_chip("eq-on", if eq_on { t("on") } else { t("off") }, eq_on)
                            .on_click(|_, _, _| player_prefs::update(|p| p.eq_on = !p.eq_on)),
                    )
                    .child(
                        div()
                            .id("eq-close")
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .tooltip(|window, cx| Tooltip::new(t("close")).build(window, cx))
                            .on_click(move |_, window, cx| on_close(window, cx))
                            .child(ui::icon("x", 16.).text_color(theme::muted())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::S4))
                    .child(equalizer)
                    .child(noise),
            );
        widgets::pop_in("eq-panel-in", panel)
    }
}

// ---- screenshots, the mature-content gate ----

/// Saves the frame on `surface` as a PNG in `Pictures/KCIKTV`; returns the file and its bytes. Slow: run off the UI thread.
pub fn save_screenshot(
    surface: kciktv_player::SurfaceInfo,
    name: &str,
) -> anyhow::Result<(std::path::PathBuf, Vec<u8>)> {
    let bgra = kciktv_player::capture::frame(&surface)?;
    let mut rgba = bgra;
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, surface.width, surface.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder.write_header()?.write_image_data(&rgba)?;
    }
    let folder = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("KCIKTV");
    std::fs::create_dir_all(&folder)?;
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let path = folder.join(format!("{safe}_{stamp}.png"));
    std::fs::write(&path, &bytes)?;
    Ok((path, bytes))
}

/// Puts a PNG on the clipboard.
pub fn copy_png(bytes: Vec<u8>, cx: &mut App) {
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes);
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
}

/// The note after a screenshot: where it went, or that it failed.
pub fn screenshot_note(result: Result<&std::path::Path, &anyhow::Error>) -> SharedString {
    match result {
        Ok(path) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            tf("player_screenshot_saved", &[&name])
        }
        Err(e) => {
            log::warn!("screenshot: {e:#}");
            t("screenshot_failed")
        }
    }
}

static MATURE_OK: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Whether mature content of `key` (a channel or video) was agreed to in this run.
pub fn mature_allowed(key: &str) -> bool {
    MATURE_OK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|k| k.eq_ignore_ascii_case(key))
}

pub fn allow_mature(key: &str) {
    MATURE_OK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(key.to_string());
}

/// The question before something marked 18+ plays (`name`: the channel or the clip's title).
pub fn mature_gate(
    name: &str,
    on_watch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let title = if name.is_empty() {
        t("mature_content_warning")
    } else {
        SharedString::from(name.to_string())
    };
    stage_state(
        "shield-alert",
        theme::warning(),
        title,
        Some(t("mature_content_description")),
        vec![
            widgets::primary_button_icon("mature-watch", Some("eye"), t("im_plus_18"))
                .on_click(on_watch)
                .into_any_element(),
            widgets::button_icon("mature-back", Some("arrow-left"), t("go_back"))
                .on_click(on_back)
                .into_any_element(),
        ],
    )
}
