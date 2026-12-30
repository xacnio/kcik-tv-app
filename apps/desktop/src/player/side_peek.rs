//! The card a live channel in the sidebar opens while hovered, as on kick.com: Kick's short preview of the
//! stream (`web.kick.com/api/v1/channels/{id}/preview.mp4`, a few seconds, muted, looped) with a progress line
//! under it, then the channel, the title and the category, on frosted glass beside the row.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FontWeight, IntoElement, ObjectFit, ParentElement,
    Pixels, Render, SharedString, Styled, Window, anchored, canvas, deferred, div, img, point,
    prelude::*, px, relative,
};
use kciktv_player::{AudioOutput, Options, Player, State};

use crate::player::player_view as pv;
use crate::{ui::images, ui::kit, ui::theme};

/// Hovered this long before the card opens (passing over the list opens nothing).
const DELAY: Duration = Duration::from_millis(350);
const CARD_W: f32 = 320.;
const RADIUS: f32 = 14.;

/// The channel a row shows.
#[derive(Clone, Debug, PartialEq)]
pub struct PeekInfo {
    /// The row's id (which row is hovered).
    pub key: SharedString,
    pub channel_id: i64,
    pub name: String,
    pub avatar: String,
    pub title: String,
    pub category: String,
    pub viewers: i64,
    /// The stream's picture, shown until the preview plays.
    pub thumbnail: String,
}

#[derive(Default)]
struct Hover {
    info: Option<PeekInfo>,
    since: Option<Instant>,
}

thread_local! {
    static HOVER: RefCell<Hover> = RefCell::default();
    /// Where each row was last drawn (window coordinates), by its key.
    static ROW_AT: RefCell<HashMap<SharedString, Bounds<Pixels>>> = RefCell::default();
    static VIEW: RefCell<Option<Entity<PeekView>>> = const { RefCell::new(None) };
}

/// Laid over a row: notes where it is, so the card opens beside it.
pub fn probe(key: SharedString) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            ROW_AT.with(|m| {
                let mut m = m.borrow_mut();
                if m.len() > 200 {
                    m.clear();
                }
                m.insert(key.clone(), bounds);
            })
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A row's hover changed: the card opens after [`DELAY`] and closes as soon as the pointer leaves.
pub fn hover(info: PeekInfo, hovered: bool, cx: &mut App) {
    if hovered {
        HOVER.with(|h| {
            let mut h = h.borrow_mut();
            if h.info.as_ref().is_none_or(|i| i.key != info.key) {
                h.since = Some(Instant::now());
            }
            h.info = Some(info);
        });
        cx.spawn(async move |cx| {
            cx.background_executor().timer(DELAY).await;
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    } else {
        let closed = HOVER.with(|h| {
            let mut h = h.borrow_mut();
            if h.info.as_ref().is_some_and(|i| i.key == info.key) {
                *h = Hover::default();
                true
            } else {
                false
            }
        });
        if closed {
            close(cx);
        }
    }
}

/// Closes the card (a click on the row, the page changing).
pub fn close(cx: &mut App) {
    HOVER.with(|h| *h.borrow_mut() = Hover::default());
    if let Some(view) = VIEW.with(|v| v.borrow().clone()) {
        view.update(cx, |v, _| v.stop());
    }
    cx.refresh_windows();
}

/// The open card, beside its row; `None` while nothing has been hovered long enough.
pub fn render(cx: &mut App) -> Option<AnyElement> {
    let (info, since) = HOVER.with(|h| {
        let h = h.borrow();
        (h.info.clone(), h.since)
    });
    let info = info?;
    if since?.elapsed() < DELAY {
        return None;
    }
    let row = ROW_AT.with(|m| m.borrow().get(&info.key).copied())?;
    let view = VIEW.with(|v| v.borrow().clone()).unwrap_or_else(|| {
        let view = cx.new(|_| PeekView::default());
        VIEW.with(|v| *v.borrow_mut() = Some(view.clone()));
        view
    });
    view.update(cx, |v, cx| v.show(info, cx));
    Some(
        deferred(
            anchored()
                .position(point(row.right() + px(12.), row.top() - px(10.)))
                .snap_to_window_with_margin(px(8.))
                .child(view),
        )
        .with_priority(4)
        .into_any_element(),
    )
}

#[derive(Default)]
struct PeekView {
    info: Option<PeekInfo>,
    player: Option<Player>,
    clock: pv::SmoothClock,
}

impl PeekView {
    fn show(&mut self, info: PeekInfo, cx: &mut Context<Self>) {
        if self.info.as_ref().is_some_and(|i| i.key == info.key) {
            return;
        }
        self.stop();
        if info.channel_id > 0 {
            let options = Options {
                audio: AudioOutput::Disabled,
                muted: true,
                min_buffer: Duration::from_millis(200),
                ..Default::default()
            };
            let url = format!(
                "https://web.kick.com/api/v1/channels/{}/preview.mp4",
                info.channel_id
            );
            self.player = Some(pv::open_file(&url, options));
        }
        self.info = Some(info);
        cx.notify();
    }

    fn stop(&mut self) {
        self.info = None;
        self.clock.reset();
        pv::stop_player(self.player.take(), None);
    }
}

impl Render for PeekView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(info) = self.info.clone() else {
            return div().into_any_element();
        };
        if let Some(player) = &self.player {
            if player.state() == State::Ended {
                player.seek(0.);
                player.resume();
            }
        }
        let picture = pv::texture(self.player.as_ref());
        // The progress line moves with every frame.
        pv::draw_each_frame(window);
        let reported = self
            .player
            .as_ref()
            .and_then(|p| Some((p.position()?, p.duration().filter(|d| *d > 0.)?)));
        let progress = match reported {
            Some((at, of)) => (self.clock.at(at) / of) as f32,
            None => 0.,
        }
        .clamp(0., 1.);
        let playing = picture.is_some();
        if !playing && self.player.is_some() {
            // Still opening: look again soon (the first frame redraws on its own after that).
            window.request_animation_frame();
        }
        let poster = images::ready(&info.thumbnail);
        if poster.is_none() && !info.thumbnail.is_empty() {
            images::get(&info.thumbnail, cx);
        }
        let mut screen = div()
            .relative()
            .w_full()
            .h(px((CARD_W - 16.) * 9. / 16.))
            .rounded(px(RADIUS - 6.))
            .overflow_hidden()
            .bg(gpui::black());
        if let Some(poster) = poster {
            screen = screen.child(
                img(poster)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(RADIUS - 6.))
                    .object_fit(ObjectFit::Cover),
            );
        }
        if let Some(picture) = picture {
            screen = screen.child(
                div()
                    .absolute()
                    .inset_0()
                    .child(pv::picture(picture, window)),
            );
        }
        screen = screen
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .left(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(pv::black(0.62))
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .child(div().size(px(8.)).rounded_full().bg(theme::accent()))
                    .child(crate::format_count(info.viewers)),
            )
            // How far the preview has played.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(3.))
                    .bg(pv::white(0.18))
                    .child(div().h_full().w(relative(progress)).bg(theme::accent())),
            );
        theme::float_pane_r(RADIUS)
            .occlude()
            .w(px(CARD_W))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(screen)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .px(px(4.))
                    .pb(px(4.))
                    .child(kit::avatar(&info.avatar, 40., true, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .truncate()
                                    .child(info.name.clone()),
                            )
                            .when(!info.title.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_sm()
                                        .line_height(px(19.))
                                        .line_clamp(2)
                                        .text_ellipsis()
                                        .child(info.title.clone()),
                                )
                            })
                            .when(!info.category.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_sm()
                                        .text_color(theme::muted())
                                        .truncate()
                                        .child(info.category.clone()),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}
