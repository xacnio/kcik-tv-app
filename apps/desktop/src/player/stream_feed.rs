//! The stream feed: live channels one at a time, large, with a preview, a few lines of chat, the channel's
//! info, Follow and Watch. The wheel or arrow keys step streams; only the next channel's info is preloaded,
//! never a second player. Follows a sort and optionally one category ([`StreamFeedOpen`]).

use crate::ui::cards::{self, Stream};
use crate::pages::home::Sort;
use crate::system::i18n::{t, tf};
use crate::ui::kit::Aspect as _;
use crate::player::preview::{self, Channel, ChatView, Preview};
use crate::root::{Root, Route, go};
use crate::{ui::images, ui::kit, system::prefs, system::rt, account::session, pages::settings, ui::theme, ui};
use gpui::{
    AnyView, ClickEvent, Context, Entity, FocusHandle, FontWeight, IntoElement, KeyDownEvent,
    ObjectFit, ParentElement, Render, ScrollWheelEvent, StyleRefinement, Styled, Subscription,
    Task, WeakEntity, Window, div, img, prelude::*, px, relative,
};
use kciktv_core::api::LivestreamsQuery;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Wheel turns closer than this count as one step.
const WHEEL_STEP: Duration = Duration::from_millis(450);
/// Rapid steps start no player: each target waits this long first.
const DWELL: Duration = Duration::from_millis(250);
const PAGE: i32 = 24;
/// The stage's glass around the picture, and the picture's radius inside it.
const STAGE_PAD: f32 = 8.;
const PIC_R: f32 = theme::R_PANEL - STAGE_PAD;
/// The stage card's widest, and the bar under its picture (the hint and the arrows, with the gap above).
const STAGE_MAX_W: f32 = 1180.;
const NAV_H: f32 = STAGE_PAD + 34.;
/// The side panel's width (with the gap beside it).
const SIDE_W: f32 = 356.;

/// The side panel's floating glass, scrolling inside.
fn side_panel(id: &'static str, content: impl IntoElement) -> gpui::Div {
    div()
        .w(px(SIDE_W))
        .flex_none()
        .h_full()
        .pt(px(theme::S6))
        .pb(px(theme::S6))
        .pr(px(theme::S6))
        .child(
            theme::glass_card_r(theme::R_PANEL)
                .size_full()
                .child(div().id(id).size_full().overflow_y_scroll().child(content)),
        )
}

/// How the feed opens: the list's sort and category, as on the page it was opened from.
#[derive(Clone, PartialEq)]
pub struct StreamFeedOpen {
    pub sort: Sort,
    /// (id, name).
    pub category: Option<(i64, String)>,
}

impl Default for StreamFeedOpen {
    fn default() -> Self {
        StreamFeedOpen {
            sort: Sort::ViewersDesc,
            category: None,
        }
    }
}

/// The feed's sound, kept while the app runs.
static MUTED: AtomicBool = AtomicBool::new(false);

pub struct StreamFeed {
    root: WeakEntity<Root>,
    streams: Vec<Stream>,
    sort: Sort,
    category: Option<(i64, String)>,
    after: Option<String>,
    loading: bool,
    /// Bumped when the list starts again (another sort or category), so an older page arrives to nothing.
    generation: u64,
    error: Option<String>,
    index: usize,
    preview: Entity<Preview>,
    /// The preview's chat, drawn cached (redrawn per message, not per picture frame).
    chat: Entity<ChatView>,
    /// The side panel, drawn cached; made on the first draw (it watches the feed, which has to exist first).
    side_view: Option<Entity<FeedSide>>,
    /// Channels looked up: the current one and the next (preloaded).
    channels: HashMap<String, Channel>,
    focus: FocusHandle,
    focused: bool,
    last_step: Instant,
    follow_busy: bool,
    copied: bool,
    /// The page's size as last laid out: the picture is as large as fits beside the side panel.
    stage_size: std::rc::Rc<std::cell::Cell<gpui::Size<gpui::Pixels>>>,
}

impl StreamFeed {
    pub fn new(root: WeakEntity<Root>, open: StreamFeedOpen, cx: &mut Context<Self>) -> Self {
        // The feed has its own sound, so the live stream stops. Deferred: the feed can be made while the root is
        // being updated (from `Root::show`), and updating it here then is a double lease, which aborts.
        let closing = root.clone();
        cx.defer(move |cx| drop(closing.update(cx, |r, cx| r.close_player(cx))));
        let preview = cx.new(|_| {
            Preview::new(root.clone(), DWELL, false, MUTED.load(Ordering::Relaxed))
                .with_radius(PIC_R)
                .following_fit()
        });
        // No observing the preview: its frames redraw this view anyway (it is drawn inside it), and the panels
        // that follow it (chat, side) watch it themselves, redrawing only when what they show changes.
        let chat = cx.new(|cx| ChatView::new(&preview, "sf-chat", cx));
        let mut feed = StreamFeed {
            root,
            streams: Vec::new(),
            sort: open.sort,
            category: open.category,
            after: None,
            loading: false,
            generation: 0,
            error: None,
            index: 0,
            preview,
            chat,
            side_view: None,
            channels: HashMap::new(),
            focus: cx.focus_handle(),
            focused: false,
            last_step: Instant::now(),
            follow_busy: false,
            copied: false,
            stage_size: Default::default(),
        };
        feed.load(cx);
        feed
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        let query = LivestreamsQuery {
            languages: settings::get().languages,
            sort: self.sort.api().into(),
            limit: PAGE,
            after: self.after.clone(),
            category_id: self.category.as_ref().map(|(id, _)| *id),
        };
        let generation = self.generation;
        let fetch = rt::spawn(async move { rt::api().livestreams(&query).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |feed, cx| {
                if feed.generation != generation {
                    return;
                }
                feed.loading = false;
                match result {
                    Some(Ok(page)) => {
                        let next = page.next_cursor().map(str::to_string);
                        // A page pointing back at itself ends the feed.
                        feed.after = if feed.after.is_some() && next == feed.after {
                            None
                        } else {
                            next
                        };
                        let known: std::collections::HashSet<String> =
                            feed.streams.iter().map(|s| s.slug.clone()).collect();
                        let first = feed.streams.is_empty();
                        feed.streams.extend(
                            page.livestreams()
                                .iter()
                                .filter_map(Stream::from_item)
                                .filter(|s| {
                                    !prefs::is_hidden(&s.category) && !known.contains(&s.slug)
                                }),
                        );
                        if first {
                            feed.sync(cx);
                        } else {
                            feed.preload_next(cx);
                        }
                    }
                    Some(Err(e)) => feed.error = Some(e.to_string()),
                    None => feed.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Starts the list again with another sort or category.
    fn restart(&mut self, sort: Sort, category: Option<(i64, String)>, cx: &mut Context<Self>) {
        if self.sort == sort && self.category == category {
            return;
        }
        self.sort = sort;
        self.category = category;
        self.generation += 1;
        self.loading = false;
        self.error = None;
        self.streams.clear();
        self.after = None;
        self.index = 0;
        self.copied = false;
        self.channels.clear();
        self.preview
            .update(cx, |p, cx| p.set_target(None, "", None, cx));
        self.load(cx);
    }

    /// The sort menu and the category the feed is narrowed to (with a way out to all of them).
    fn filters(&self, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let items = Sort::ALL.iter().map(|s| (*s, s.label())).collect();
        let sort =
            crate::ui::filter_bar::choice_menu("sf-sort", "sort-descending", self.sort, items, {
                let me = me.clone();
                move |sort, _, cx| {
                    let _ = me.update(cx, |feed, cx| {
                        let category = feed.category.clone();
                        feed.restart(sort, category, cx);
                    });
                }
            });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme::S2))
            .child(sort)
            .when_some(self.category.clone(), |d, (_, name)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .min_w_0()
                        .child(kit::chip("sf-category", Some("gamepad-2"), name, true))
                        .child(
                            kit::icon_button("sf-category-clear", "x", t("all_categories"))
                                .size(px(30.))
                                .on_click(move |_, _, cx| {
                                    let _ = me.update(cx, |feed, cx| {
                                        let sort = feed.sort;
                                        feed.restart(sort, None, cx);
                                    });
                                }),
                        ),
                )
            })
    }

    /// Points the preview at the current stream and looks up the next one.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.streams.get(self.index).cloned() else {
            return;
        };
        let known = self.channels.get(&s.slug).cloned();
        let missing = known.is_none();
        self.preview.update(cx, |p, cx| {
            p.set_target(Some(s.slug.clone()), &s.thumbnail, known, cx);
            p.prefetch_chat(s.channel_id, cx);
        });
        if missing {
            self.look_up(s.slug.clone(), true, cx);
        }
        self.preload_next(cx);
    }

    fn preload_next(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.streams.get(self.index + 1).cloned() {
            if !self.channels.contains_key(&next.slug) {
                self.look_up(next.slug.clone(), false, cx);
            }
            images::get(&next.thumbnail, cx);
            images::get(&next.avatar, cx);
        }
    }

    /// Looks `slug` up; `current` hands the result to the preview too.
    fn look_up(&mut self, slug: String, current: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if current {
                // Let rapid steps settle first.
                cx.background_executor().timer(DWELL).await;
                let still = this
                    .read_with(cx, |f, _| {
                        f.streams.get(f.index).is_some_and(|s| s.slug == slug)
                    })
                    .unwrap_or(false);
                if !still {
                    return;
                }
            }
            let Some(channel) = preview::fetch_channel(slug.clone()).await else {
                return;
            };
            let _ = this.update(cx, |feed, cx| {
                feed.channels.insert(slug.clone(), channel.clone());
                // Keep the map small: the current stream and the next.
                let keep: Vec<String> = feed
                    .streams
                    .iter()
                    .skip(feed.index)
                    .take(2)
                    .map(|s| s.slug.clone())
                    .collect();
                feed.channels.retain(|k, _| keep.contains(k));
                if feed.streams.get(feed.index).is_some_and(|s| s.slug == slug) {
                    let thumb = feed.streams[feed.index].thumbnail.clone();
                    feed.preview.update(cx, |p, cx| {
                        p.set_target(Some(slug), &thumb, Some(channel), cx)
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.streams.len();
        if len == 0 {
            return;
        }
        let next = (self.index as isize + delta).clamp(0, len as isize - 1) as usize;
        if next != self.index {
            self.index = next;
            self.last_step = Instant::now();
            self.copied = false;
            self.sync(cx);
            cx.notify();
        }
        if self.index + 3 >= len && self.after.is_some() && self.error.is_none() {
            self.load(cx);
        }
    }

    fn on_wheel(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.last_step.elapsed() < WHEEL_STEP {
            return;
        }
        let dy = f32::from(event.delta.pixel_delta(px(20.)).y);
        if dy.abs() > 2. {
            self.step(if dy < 0. { 1 } else { -1 }, cx);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "down" | "pagedown" | "j" => self.step(1, cx),
            "up" | "pageup" | "k" => self.step(-1, cx),
            "m" => self.toggle_mute(cx),
            "z" => {
                crate::player::player_view::toggle_fill();
                cx.notify();
            }
            "enter" => self.watch(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let muted = !self.preview.read(cx).muted();
        MUTED.store(muted, Ordering::Relaxed);
        self.preview.update(cx, |p, cx| p.set_muted(muted, cx));
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.streams.get(self.index) {
            // The stream goes on into the watch page (no stop, no reconnecting), flying there from the stage.
            let bridge = self.preview.update(cx, |p, _| p.take_live());
            let live = bridge
                .as_ref()
                .and_then(|b| crate::player::player_view::texture(Some(&b.player)));
            crate::player::stream_zoom::arm(&s.slug, live);
            if let Some(bridge) = bridge {
                crate::player::watch::offer_bridge(bridge);
            }
            go(
                &self.root,
                Route::Watch {
                    slug: s.slug.clone(),
                },
                cx,
            );
        }
    }

    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        if self.follow_busy {
            return;
        }
        let Some(slug) = self.streams.get(self.index).map(|s| s.slug.clone()) else {
            return;
        };
        let follow = !self
            .preview
            .read(cx)
            .channel()
            .and_then(|c| c.following)
            .unwrap_or(false);
        self.follow_busy = true;
        let fetch = rt::spawn({
            let slug = slug.clone();
            async move {
                let api = rt::api();
                if follow {
                    api.follow_channel(&slug).await
                } else {
                    api.unfollow_channel(&slug).await
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |feed, cx| {
                feed.follow_busy = false;
                match result {
                    Some(Ok(())) => {
                        feed.preview.update(cx, |p, _| {
                            if p.channel().is_some_and(|c| c.slug == slug) {
                                p.set_following(follow);
                            }
                        });
                        if let Some(c) = feed.channels.get_mut(&slug) {
                            c.following = Some(follow);
                        }
                    }
                    Some(Err(e)) => log::warn!("follow {slug}: {e}"),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn stage(&self, s: &Stream, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = self.preview.read(cx).muted();
        let playing = self.preview.read(cx).playing();
        let mut picture = div()
            .id("sf-picture")
            .relative()
            .w_full()
            .aspect(16. / 9.)
            .rounded(px(PIC_R))
            .overflow_hidden()
            .bg(theme::alpha(0x000000, 0.5))
            .cursor_pointer()
            .on_click(cx.listener(|feed, _: &ClickEvent, _, cx| feed.watch(cx)))
            // Opening it flies from here (see `stream_zoom`).
            .child(crate::player::stream_zoom::spot(&s.slug, &s.thumbnail));
        if let Some(image) = images::get(&s.thumbnail, cx) {
            picture = picture.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(PIC_R))
                    .object_fit(ObjectFit::Cover),
            );
        }
        picture = picture
            // Not cached: its own frames redraw it anyway, and it sits in the stream's fade.
            .child(self.preview.clone())
            .when(!playing, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(PIC_R))
                        .bg(gpui::rgba(0x00000055))
                        .child(ui::spinner("sf-spin", 28.)),
                )
            })
            .child(
                div()
                    .absolute()
                    .top(px(theme::S3))
                    .left(px(theme::S3))
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(kit::live_pill())
                    .child(cards::over_pill(Some("eye"), cards::viewers(s.viewers))),
            )
            .child(
                div()
                    .absolute()
                    .top(px(theme::S3))
                    .right(px(theme::S3))
                    .child(preview::mute_button("sf-mute", muted).on_click(cx.listener(
                        |feed, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            feed.toggle_mute(cx);
                        },
                    ))),
            );
        let at_start = self.index == 0;
        let at_end = self.index + 1 >= self.streams.len() && self.after.is_none();
        let nav = div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .pt(px(STAGE_PAD))
            .pl(px(theme::S2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_xs()
                    .text_color(theme::dim())
                    .child(ui::icon("keyboard", 13.).text_color(theme::dim()))
                    .child(t("stream_feed_hint")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(
                        kit::icon_button("sf-prev", "chevron-up", t("action_previous"))
                            .when(at_start, |d| d.opacity(0.4))
                            .on_click(cx.listener(|feed, _: &ClickEvent, _, cx| feed.step(-1, cx))),
                    )
                    .child(
                        kit::icon_button("sf-next", "chevron-down", t("action_next"))
                            .when(at_end, |d| d.opacity(0.4))
                            .on_click(cx.listener(|feed, _: &ClickEvent, _, cx| feed.step(1, cx))),
                    ),
            );
        // As wide as fits, less the bar under the picture (a full-width 16:9 picture overflows a wide window).
        // `stage_size` is the page's: the stage and the side panel, centred together.
        let size = self.stage_size.get();
        let card_w = if size.width > px(0.) {
            let inner_w = f32::from(size.width) - SIDE_W - theme::S6 - theme::S4;
            let pic_h = f32::from(size.height) - 2. * theme::S6 - 2. * STAGE_PAD - NAV_H;
            (pic_h * 16. / 9. + 2. * STAGE_PAD).min(inner_w).max(240.)
        } else {
            STAGE_MAX_W
        }
        .min(STAGE_MAX_W);
        div()
            .id("sf-stage")
            .flex_none()
            .w(px(card_w + theme::S6 + theme::S4))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            // Top-aligned with the side panel.
            .justify_start()
            .p(px(theme::S6))
            .pr(px(theme::S4))
            .on_scroll_wheel(cx.listener(Self::on_wheel))
            .child(
                theme::glass_card_r(theme::R_PANEL)
                    .w(px(card_w))
                    .p(px(STAGE_PAD))
                    .child(ui::fade_in(("sf-pic", self.index), picture))
                    .child(nav),
            )
    }

    /// `roomy`: the window is tall enough to show "up next" too (on a short one the chat keeps the room).
    fn side(&self, s: &Stream, roomy: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let channel = self
            .preview
            .read(cx)
            .channel()
            .filter(|c| c.slug == s.slug)
            .cloned();
        let root = self.root.clone();
        let to_channel = Route::Channel {
            slug: s.slug.clone(),
        };
        let mut tags = div().flex().flex_wrap().gap(px(6.));
        for tag in s.tags.iter().take(4) {
            tags = tags.child(kit::soft_chip(tag.clone()));
        }
        let uptime = channel
            .as_ref()
            .and_then(|c| c.started_at.as_deref())
            .and_then(kciktv_core::format::parse_iso_millis)
            .map(|start| {
                tf(
                    "live_for",
                    &[&kciktv_core::format::format_stream_time(
                        (kciktv_core::format::now_ms() - start) / 1000,
                    )],
                )
            });
        let info = theme::glass_card_r(cards::CARD_R)
            .flex()
            .flex_col()
            .w_full()
            .gap(px(theme::S3))
            .p(px(theme::S4))
            .child(
                div()
                    .id("sf-channel")
                    .group("sf-channel")
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| go(&root, to_channel.clone(), cx))
                    .child(kit::avatar(&s.avatar, 52., true, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .min_w_0()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .group_hover("sf-channel", |d| d.text_color(theme::accent()))
                                    .child(div().truncate().child(s.name.clone()))
                                    .when(s.verified, |d| d.children(kit::verified(16., cx))),
                            )
                            .child(match channel.as_ref().and_then(|c| c.followers) {
                                Some(n) => kit::meta("heart", cards::followers(n))
                                    .text_xs()
                                    .into_any_element(),
                                None => ui::skeleton("sf-followers-sk", px(90.), px(10.), 4.)
                                    .into_any_element(),
                            }),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(relative(1.35))
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(s.title.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(theme::S3))
                    .when(!s.category.is_empty(), |d| {
                        d.child(kit::meta("gamepad-2", s.category.clone()).text_xs())
                    })
                    .child(kit::meta("eye", cards::viewers(s.viewers)).text_xs())
                    .when_some(uptime, |d, u| d.child(kit::meta("clock", u).text_xs())),
            )
            .when(!s.tags.is_empty(), |d| d.child(tags));

        // Follow, Watch, copy link.
        let follow: gpui::AnyElement = if !session::signed_in() {
            let root = self.root.clone();
            kit::primary("sf-follow", Some("heart"), t("follow"))
                .flex_1()
                .on_click(move |_, _, cx| go(&root, Route::Login, cx))
                .tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new(t("sign_in_to_follow")).build(window, cx)
                })
                .into_any_element()
        } else if self.follow_busy || channel.is_none() {
            kit::button("sf-follow", None, "")
                .flex_1()
                .justify_center()
                .child(ui::spinner("sf-follow-spin", 16.))
                .into_any_element()
        } else if channel.as_ref().and_then(|c| c.following).unwrap_or(false) {
            kit::button("sf-follow", Some("heart-off"), t("unfollow"))
                .flex_1()
                .justify_center()
                .on_click(cx.listener(|feed, _: &ClickEvent, _, cx| feed.toggle_follow(cx)))
                .into_any_element()
        } else {
            kit::primary("sf-follow", Some("heart"), t("follow"))
                .flex_1()
                .justify_center()
                .on_click(cx.listener(|feed, _: &ClickEvent, _, cx| feed.toggle_follow(cx)))
                .into_any_element()
        };
        let url = cards::channel_url(&s.slug);
        let (copy_icon, copy_tip) = if self.copied {
            ("check", t("copied"))
        } else {
            ("share-2", t("copy_link"))
        };
        let actions = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(follow)
            .child(
                kit::button("sf-watch", Some("play"), t("tv_watch_live"))
                    .flex_1()
                    .justify_center()
                    .on_click(cx.listener(|feed, _: &ClickEvent, _, cx| feed.watch(cx))),
            )
            .child(
                kit::icon_button("sf-share", copy_icon, copy_tip).on_click(cx.listener(
                    move |feed, _: &ClickEvent, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                        feed.copied = true;
                        cx.notify();
                    },
                )),
            );

        // The chat takes what the panel has left (at least a readable block), so it ends with the window.
        let chat = div()
            .flex_1()
            .min_h(px(200.))
            .p(px(theme::S3))
            .rounded(px(cards::CARD_R))
            .bg(theme::field())
            .border_1()
            .border_color(theme::edge())
            .child(AnyView::from(self.chat.clone()).cached(StyleRefinement::default().size_full()));

        let mut side = div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .w_full()
            .min_h(gpui::relative(1.))
            .p(px(theme::S4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(crate::ui::widgets::icon_tile(
                        "gallery-vertical-end",
                        30.,
                        theme::accent(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("stream_feed")),
                    )
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(theme::field())
                            .border_1()
                            .border_color(theme::edge())
                            .text_xs()
                            .font_family(theme::FONT_MONO)
                            .text_color(theme::muted())
                            .child(format!("{} / {}", self.index + 1, self.streams.len())),
                    ),
            )
            .child(self.filters(cx))
            .child(ui::fade_in(("sf-info", self.index), info))
            .child(actions);
        if let Some(next) = self.streams.get(self.index + 1).filter(|_| roomy) {
            side = side.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pt(px(theme::S1))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::dim())
                    .child(ui::icon("chevron-down", 12.).text_color(theme::dim()))
                    .child(t("up_next").to_uppercase()),
            );
            side = side.child(
                theme::glass_card_r(cards::CARD_R)
                    .id("sf-up-next")
                    .group("sf-up-next")
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .p(px(cards::CARD_PAD))
                    .cursor_pointer()
                    .hover(theme::lift)
                    .on_click(cx.listener(|feed, _: &ClickEvent, _, cx| feed.step(1, cx)))
                    .child(div().w(px(112.)).flex_none().child(cards::picture(
                        &next.thumbnail,
                        9. / 16.,
                        cx,
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .min_w_0()
                            .flex_1()
                            .child(
                                kit::name_line(next.name.clone(), next.verified, 13., cx)
                                    .group_hover("sf-up-next", |d| d.text_color(theme::accent())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .child(next.title.clone()),
                            )
                            .child(kit::meta("eye", cards::viewers(next.viewers)).text_xs()),
                    ),
            );
        }
        let side = side.child(chat);
        side_panel("sf-side", side).on_scroll_wheel(cx.listener(Self::on_wheel))
    }

    /// A digest of what the side panel shows.
    fn side_state(&self, cx: &gpui::App) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            self.index,
            self.streams.len(),
            self.streams.get(self.index),
            self.streams.get(self.index + 1),
        )
            .hash(&mut h);
        (self.follow_busy, self.copied, session::token().is_some()).hash(&mut h);
        (self.sort.api(), &self.category).hash(&mut h);
        if let Some(c) = self.preview.read(cx).channel() {
            (&c.slug, c.followers, c.following, &c.started_at).hash(&mut h);
        }
        h.finish()
    }

    fn skeleton() -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .items_start()
                    .p(px(theme::S6))
                    .pr(px(theme::S4))
                    .child(
                        theme::glass_card_r(theme::R_PANEL)
                            .w_full()
                            .max_w(px(1180.))
                            .p(px(STAGE_PAD))
                            .pb(px(52.))
                            .child(div().w_full().aspect(16. / 9.).child(ui::skeleton(
                                "sf-sk-stage",
                                relative(1.),
                                relative(1.),
                                PIC_R,
                            ))),
                    ),
            )
            .child(side_panel(
                "sf-sk-side",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S3))
                    .p(px(theme::S4))
                    .child(ui::skeleton("sf-sk-head", px(150.), px(18.), 4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S3))
                            .child(ui::skeleton("sf-sk-av", px(52.), px(52.), 26.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(ui::skeleton_lines("sf-sk-name", 2, 11.).w_full()),
                            ),
                    )
                    .child(ui::skeleton_lines("sf-sk-title", 3, 12.).w_full())
                    .child(ui::skeleton("sf-sk-actions", relative(1.), px(34.), 17.))
                    .child(ui::skeleton(
                        "sf-sk-chat",
                        relative(1.),
                        px(300.),
                        cards::CARD_R,
                    )),
            ))
    }
}

impl Render for StreamFeed {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            window.focus(&self.focus);
        }
        let body = match (self.streams.get(self.index).cloned(), &self.error) {
            (Some(s), _) => {
                let side = self
                    .side_view
                    .get_or_insert_with(|| {
                        let (feed, preview) = (cx.entity(), self.preview.clone());
                        cx.new(|cx| FeedSide::new(&feed, &preview, cx))
                    })
                    .clone();
                // Behind the page: the stream on stage, blurred.
                crate::ui::backdrop::set_image(Some(&s.thumbnail), cx);
                let measured = self.stage_size.clone();
                // The stage and the side panel side by side, centred together (the stage as large as fits).
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .justify_center()
                    .child(
                        gpui::canvas(
                            move |bounds, window, _| {
                                if measured.get() != bounds.size {
                                    measured.set(bounds.size);
                                    // Drawn again with it (a refresh while drawing does nothing).
                                    window.request_animation_frame();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(self.stage(&s, cx))
                    .child(
                        AnyView::from(side).cached(
                            StyleRefinement::default()
                                .w(px(SIDE_W))
                                .flex_none()
                                .h_full(),
                        ),
                    )
                    .into_any_element()
            }
            (None, Some(e)) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(theme::S6))
                .child(
                    cards::state_panel(kit::error(
                        "sf-retry",
                        t("load_failed"),
                        e,
                        cx.listener(|feed, _: &ClickEvent, _, cx| feed.load(cx)),
                    ))
                    .max_w(px(640.)),
                )
                .into_any_element(),
            (None, None) if self.loading => Self::skeleton().into_any_element(),
            // Nothing here (in this category): the filters stay, to look elsewhere.
            (None, None) => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(theme::S4))
                .p(px(theme::S6))
                .child(self.filters(cx))
                .child(
                    cards::state_panel(kit::empty("radio", t("no_streams_available"), None))
                        .max_w(px(640.)),
                )
                .into_any_element(),
        };
        div()
            .id("stream-feed")
            .key_context("StreamFeed")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .child(body)
    }
}

/// The side panel as a cached view, redrawn when what it shows changes and each second for the uptime.
struct FeedSide {
    feed: WeakEntity<StreamFeed>,
    drawn: u64,
    _observe: [Subscription; 2],
    _tick: Task<()>,
}

impl FeedSide {
    /// Made while the feed draws: it must not read the feed here.
    fn new(feed: &Entity<StreamFeed>, preview: &Entity<Preview>, cx: &mut Context<Self>) -> Self {
        let watch = |side: &mut FeedSide, cx: &mut Context<FeedSide>| {
            let Some(feed) = side.feed.upgrade() else {
                return;
            };
            let state = feed.read(cx).side_state(cx);
            if state != side.drawn {
                side.drawn = state;
                cx.notify();
            }
        };
        let observe = [
            cx.observe(feed, move |side, _, cx| watch(side, cx)),
            cx.observe(preview, move |side, _, cx| watch(side, cx)),
        ];
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        FeedSide {
            feed: feed.downgrade(),
            drawn: 0,
            _observe: observe,
            _tick: tick,
        }
    }
}

impl Render for FeedSide {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(feed) = self.feed.upgrade() else {
            return div().into_any_element();
        };
        let roomy = f32::from(window.viewport_size().height) >= 900.;
        feed.update(cx, |feed, cx| match feed.streams.get(feed.index).cloned() {
            Some(s) => feed.side(&s, roomy, cx).into_any_element(),
            None => div().into_any_element(),
        })
    }
}
