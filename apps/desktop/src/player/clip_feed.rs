//! The clip feed: Kick's popular clips one after another in the recorded-video player, Kick-wide or for one
//! category or channel ([`ClipScope`]), sorted by views or date; the next starts when one ends (auto-advance).

use crate::pages::browse::{CLIP_SORTS, CLIP_TIMES, Paged};
use crate::ui::cards::{self, Clip};
use crate::system::i18n::t;
use crate::ui::kit::Aspect as _;
use crate::root::Root;
use crate::player::vod::{VodEvent, VodPage, VodTarget};
use crate::{ui::kit, system::prefs, system::rt, ui::theme, ui, ui::widgets};
use gpui::{
    AnimationExt, ClickEvent, Context, Corner, Entity, FontWeight, IntoElement, ParentElement,
    Render, RenderOnce, ScrollWheelEvent, Styled, Subscription, WeakEntity, Window, div,
    prelude::*, px,
};
use gpui_component::Selectable;
use gpui_component::popover::Popover;
use gpui_component::switch::Switch;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The next clip starts when one ends (kept while the app runs).
static AUTO_ADVANCE: AtomicBool = AtomicBool::new(true);
/// Category chips offered (the most watched).
const CATEGORY_CHIPS: i32 = 10;

/// What the clip feed plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ClipScope {
    /// Kick-wide clips.
    #[default]
    All,
    Category {
        slug: String,
        name: String,
    },
    Channel {
        slug: String,
        name: String,
    },
}

/// How the feed opens: its scope, sort and range (indices into [`CLIP_SORTS`] / [`CLIP_TIMES`]).
#[derive(Clone, Debug)]
pub struct ClipFeedOpen {
    pub scope: ClipScope,
    pub sort: usize,
    pub time: usize,
}

impl Default for ClipFeedOpen {
    fn default() -> Self {
        ClipFeedOpen {
            scope: ClipScope::All,
            sort: 0,
            time: 1,
        }
    }
}

/// Wheel turns closer than this count as one step.
const WHEEL_STEP: Duration = Duration::from_millis(450);
/// The side panel's width (with the gaps around it).
const SIDE_W: f32 = 340.;

pub struct ClipFeed {
    root: WeakEntity<Root>,
    clips: Paged<Clip, String>,
    scope: ClipScope,
    sort: usize,
    time: usize,
    /// The categories offered as chips (slug, name).
    categories: Vec<(String, String)>,
    index: usize,
    /// The clip playing, its player, and the watch on its end.
    player: Option<(String, Entity<VodPage>, Subscription)>,
    last_step: Instant,
}

impl ClipFeed {
    pub fn new(root: WeakEntity<Root>, open: ClipFeedOpen, cx: &mut Context<Self>) -> Self {
        // A clip has its own sound, so the live stream stops. Deferred: the feed can be made while the root is
        // being updated (from `Root::show`), and updating it here then is a double lease, which aborts.
        let closing = root.clone();
        cx.defer(move |cx| drop(closing.update(cx, |r, cx| r.close_player(cx))));
        let mut feed = ClipFeed {
            root,
            clips: Paged::default(),
            scope: open.scope,
            sort: open.sort.min(CLIP_SORTS.len() - 1),
            time: open.time.min(CLIP_TIMES.len() - 1),
            categories: Vec::new(),
            index: 0,
            player: None,
            last_step: Instant::now(),
        };
        feed.load(cx);
        feed.load_categories(cx);
        feed
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some((generation, cursor)) = self.clips.begin() else {
            return;
        };
        let sort = CLIP_SORTS[self.sort].0;
        let time = CLIP_TIMES[self.time].0;
        let scope = self.scope.clone();
        let fetch = rt::spawn(async move {
            let api = rt::api();
            match &scope {
                ClipScope::All => api.browse_clips(sort, time, cursor).await,
                ClipScope::Category { slug, .. } => {
                    api.category_clips(slug, sort, time, cursor).await
                }
                ClipScope::Channel { slug, .. } => {
                    api.channel_clips_filled(slug, cursor, sort, time).await
                }
            }
            .map(|resp| (resp, scope))
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await.map(|r| {
                r.map(|(resp, scope)| {
                    // A channel's clips may come without their channel: it is the scope's.
                    let channel = match &scope {
                        ClipScope::Channel { slug, .. } => slug.as_str(),
                        _ => "",
                    };
                    let clips = resp
                        .clips
                        .iter()
                        .map(|c| Clip::from_clip(c, channel))
                        .filter(|c| !prefs::is_hidden(&c.category))
                        .collect();
                    (clips, resp.next_cursor.filter(|c| !c.is_empty()))
                })
            });
            let _ = this.update(cx, |feed, cx| {
                feed.clips.finish(generation, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The most watched categories, for the chips (none for a channel's clips).
    fn load_categories(&mut self, cx: &mut Context<Self>) {
        if matches!(self.scope, ClipScope::Channel { .. }) || !self.categories.is_empty() {
            return;
        }
        let fetch = rt::spawn(async move { rt::api().subcategories(CATEGORY_CHIPS, 1).await });
        cx.spawn(async move |this, cx| {
            if let Some(Ok(resp)) = fetch.await {
                let _ = this.update(cx, |feed, cx| {
                    feed.categories = resp
                        .data
                        .iter()
                        .map(cards::Category::from_top)
                        .filter(|c| !prefs::is_hidden(&c.name) && !c.slug.is_empty())
                        .map(|c| (c.slug, c.name))
                        .collect();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Starts the list again (another scope, sort or range).
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.index = 0;
        self.player = None;
        self.clips.reset();
        self.load(cx);
    }

    fn set_scope(&mut self, scope: ClipScope, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            self.reload(cx);
            self.load_categories(cx);
        }
    }

    /// The sort, range, scope and auto-advance controls.
    fn filters(&self, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let labels: Vec<gpui::SharedString> = CLIP_SORTS.iter().map(|s| t(s.1)).collect();
        let sort =
            crate::ui::filter_bar::segments("feed-sort", &labels, &["flame", "clock"], self.sort, {
                let me = me.clone();
                move |i, _, cx| {
                    let _ = me.update(cx, |feed, cx| {
                        if feed.sort != i {
                            feed.sort = i;
                            feed.reload(cx);
                        }
                    });
                }
            });
        let labels: Vec<gpui::SharedString> = CLIP_TIMES.iter().map(|time| t(time.1)).collect();
        let time = self.time;
        let times = cards::chips("feed-time", &labels, move |i| i == time, {
            let me = me.clone();
            move |i, _, cx| {
                let _ = me.update(cx, |feed, cx| {
                    if feed.time != i {
                        feed.time = i;
                        feed.reload(cx);
                    }
                });
            }
        });
        let scope: gpui::AnyElement = match &self.scope {
            // A channel's clips: its name, and a way out to all clips.
            ClipScope::Channel { name, .. } => div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .child(kit::chip(
                    "feed-scope-channel",
                    Some("user"),
                    name.clone(),
                    true,
                ))
                .child(
                    kit::icon_button("feed-scope-clear", "x", t("clip_filter_all"))
                        .size(px(30.))
                        .on_click({
                            let me = me.clone();
                            move |_, _, cx| {
                                let _ =
                                    me.update(cx, |feed, cx| feed.set_scope(ClipScope::All, cx));
                            }
                        }),
                )
                .into_any_element(),
            _ => {
                // All, the most watched categories, and the one opened with when it is not among them.
                let mut options: Vec<Option<(String, String)>> = vec![None];
                if let ClipScope::Category { slug, name } = &self.scope {
                    if !self.categories.iter().any(|(s, _)| s == slug) {
                        options.push(Some((slug.clone(), name.clone())));
                    }
                }
                options.extend(self.categories.iter().cloned().map(Some));
                let labels: Vec<gpui::SharedString> = options
                    .iter()
                    .map(|o| {
                        o.as_ref()
                            .map_or_else(|| t("clip_filter_all"), |(_, name)| name.clone().into())
                    })
                    .collect();
                let current = match &self.scope {
                    ClipScope::Category { slug, .. } => options
                        .iter()
                        .position(|o| o.as_ref().is_some_and(|(s, _)| s == slug))
                        .unwrap_or(0),
                    _ => 0,
                };
                cards::chips(
                    "feed-cat",
                    &labels,
                    move |i| i == current,
                    move |i, _, cx| {
                        let scope = match &options[i] {
                            Some((slug, name)) => ClipScope::Category {
                                slug: slug.clone(),
                                name: name.clone(),
                            },
                            None => ClipScope::All,
                        };
                        let _ = me.update(cx, |feed, cx| feed.set_scope(scope, cx));
                    },
                )
                .into_any_element()
            }
        };
        let auto = AUTO_ADVANCE.load(Ordering::Relaxed);
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(sort)
            .child(times)
            .child(scope)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(ui::icon("skip-forward", 14.).text_color(theme::muted()))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(theme::muted())
                            .child(t("auto_scroll")),
                    )
                    .child(Switch::new("feed-auto").checked(auto).on_click(cx.listener(
                        |_, on: &bool, _, cx| {
                            AUTO_ADVANCE.store(*on, Ordering::Relaxed);
                            cx.notify();
                        },
                    ))),
            )
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.clips.items.len();
        if len == 0 {
            return;
        }
        let next = (self.index as isize + delta).clamp(0, len as isize - 1) as usize;
        if next != self.index {
            self.index = next;
            self.last_step = Instant::now();
            cx.notify();
        }
        if self.index + 3 >= len && self.clips.error.is_none() {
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

    /// The clips after the current one (in a popover from the panel's header); `done` closes it after a pick.
    fn up_next(
        &self,
        done: Rc<dyn Fn(&mut Window, &mut gpui::App)>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut list = div().flex().flex_col().gap(px(2.));
        let upcoming: Vec<(usize, Clip)> = self
            .clips
            .items
            .iter()
            .cloned()
            .enumerate()
            .skip(self.index + 1)
            .take(10)
            .collect();
        for (i, c) in upcoming {
            let done = done.clone();
            list = list.child(
                div()
                    .id(("feed-next-item", i))
                    .group("feed-next-item")
                    .flex()
                    .gap(px(theme::S3))
                    .p(px(6.))
                    .rounded(px(cards::CARD_R))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .on_click(cx.listener(move |f, _: &ClickEvent, window, cx| {
                        f.index = i;
                        f.step(0, cx);
                        cx.notify();
                        done(window, cx);
                    }))
                    .child(
                        div().w(px(112.)).flex_none().child(
                            cards::picture(&c.thumbnail, 9. / 16., cx).child(
                                div()
                                    .absolute()
                                    .bottom_1()
                                    .right_1()
                                    .child(cards::over_pill(
                                        None,
                                        kciktv_core::format::format_duration_short(c.duration),
                                    )),
                            ),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .group_hover("feed-next-item", |s| {
                                        s.text_color(theme::accent())
                                    })
                                    .child(c.shown_title()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .truncate()
                                    .child(c.channel_name.clone()),
                            )
                            .child(kit::meta("eye", crate::format_count(c.views)).text_xs()),
                    ),
            );
        }
        if self.clips.loading {
            list = list.child(
                div()
                    .flex()
                    .justify_center()
                    .py(px(theme::S3))
                    .child(ui::spinner("feed-spin", 18.)),
            );
        } else if let Some(e) = self.clips.error.as_ref() {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S2))
                    .p(px(theme::S2))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(cards::failed(&t("failed_to_load_clips"), e)),
                    )
                    .child(
                        kit::button("feed-retry", Some("refresh-cw"), t("retry"))
                            .on_click(cx.listener(|f, _: &ClickEvent, _, cx| f.load(cx))),
                    ),
            );
        } else if self.index + 1 >= self.clips.items.len() {
            list = list.child(
                div()
                    .p(px(theme::S3))
                    .text_sm()
                    .text_color(theme::muted())
                    .child(t("no_clips_range")),
            );
        }
        list
    }

    /// The panel beside the player: the steps and the clip's chat replay; filters and up next open from its header.
    fn side(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let feed = cx.entity().downgrade();
        let filters = {
            let feed = feed.clone();
            Popover::new("feed-filters")
                .appearance(false)
                .anchor(Corner::TopRight)
                .trigger(PanelTrigger {
                    id: "feed-filters-button",
                    icon: "sliders-horizontal",
                    tip: t("view_and_filters"),
                    open: false,
                })
                .content(move |_, _, cx| {
                    let body = feed
                        .update(cx, |feed, cx| feed.filters(cx))
                        .unwrap_or_else(|_| div());
                    widgets::pop_in(
                        "feed-filters-in",
                        theme::menu_pane().w(px(300.)).p(px(theme::S4)).child(body),
                    )
                })
        };
        let up_next = Popover::new("feed-up-next")
            .appearance(false)
            .anchor(Corner::TopRight)
            .trigger(PanelTrigger {
                id: "feed-up-next-button",
                icon: "list-video",
                tip: t("up_next"),
                open: false,
            })
            .content(move |_, _, cx| {
                let menu = cx.entity().downgrade();
                let done: Rc<dyn Fn(&mut Window, &mut gpui::App)> = Rc::new(move |window, cx| {
                    let _ = menu.update(cx, |menu, cx| menu.dismiss(window, cx));
                });
                let body = feed
                    .update(cx, |feed, cx| feed.up_next(done, cx))
                    .unwrap_or_else(|_| div());
                widgets::pop_in(
                    "feed-up-next-in",
                    theme::menu_pane()
                        .w(px(340.))
                        .p(px(theme::S2))
                        .child(
                            div()
                                .px(px(6.))
                                .pt(px(4.))
                                .pb(px(6.))
                                .child(widgets::caps_label(t("up_next"))),
                        )
                        .child(
                            div()
                                .id("feed-up-next-scroll")
                                .max_h(px(440.))
                                .overflow_y_scroll()
                                .child(body),
                        ),
                )
            });
        let current = self.clips.items.get(self.index).cloned();
        let head = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(theme::S3))
            .p(px(theme::S4))
            .on_scroll_wheel(cx.listener(Self::on_wheel))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(widgets::icon_tile("list-video", 30., theme::accent()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("clip_feed")),
                    )
                    .when(!self.clips.items.is_empty(), |d| {
                        d.child(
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
                                .child(format!("{} / {}", self.index + 1, self.clips.items.len())),
                        )
                    })
                    .child(filters)
                    .child(up_next),
            )
            .when_some(current, |d, c| {
                let url = cards::clip_url(&c.channel_slug, &c.id);
                d.child(
                    div()
                        .flex()
                        .gap(px(theme::S2))
                        .child(
                            kit::icon_button("feed-prev", "chevron-up", t("action_previous"))
                                .on_click(cx.listener(|f, _: &ClickEvent, _, cx| f.step(-1, cx))),
                        )
                        .child(
                            kit::primary("feed-next", Some("chevron-down"), t("action_next"))
                                .flex_1()
                                .on_click(cx.listener(|f, _: &ClickEvent, _, cx| f.step(1, cx))),
                        )
                        .child(
                            kit::icon_button("feed-copy", "link", t("copy_link")).on_click(
                                move |_, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        url.clone(),
                                    ))
                                },
                            ),
                        ),
                )
            });
        let list = self
            .player
            .as_ref()
            .and_then(|(_, page, _)| page.update(cx, |page, cx| page.replay_list(cx)));
        let chat = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(theme::edge())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .px(px(theme::S4))
                    .pt(px(theme::S3))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::dim())
                    .child(ui::icon("history", 13.).text_color(theme::dim()))
                    .child(t("player_chat_replay").to_uppercase()),
            )
            .child(match list {
                Some(list) => list.into_any_element(),
                None => div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(theme::S2))
                    .child(ui::icon("message-square", 24.).text_color(theme::dim()))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::muted())
                            .child(t("player_chat_replay_empty")),
                    )
                    .into_any_element(),
            });
        div()
            .w(px(SIDE_W))
            .flex_none()
            .h_full()
            .p(px(theme::S4))
            .pl(px(theme::S2))
            .child(
                theme::glass_card_r(theme::R_PANEL)
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(head)
                    .child(chat),
            )
            .into_any_element()
    }
}

/// A round icon button in the side panel's header that opens a popover.
#[derive(IntoElement)]
struct PanelTrigger {
    id: &'static str,
    icon: &'static str,
    tip: gpui::SharedString,
    open: bool,
}

impl Selectable for PanelTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for PanelTrigger {
    fn render(self, _: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        let tip = self.tip.clone();
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded(px(theme::R_SM))
            .cursor_pointer()
            .when(self.open, |d| d.bg(theme::selected()))
            .hover(|s| s.bg(theme::hover()))
            .active(|s| s.bg(theme::pressed()))
            .child(ui::icon(self.icon, 16.).text_color(if self.open {
                theme::accent()
            } else {
                theme::muted()
            }))
            .when(!self.open, |d| {
                d.tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
            })
    }
}

impl Render for ClipFeed {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.clips.items.get(self.index).cloned();
        // Behind the page: the clip playing, blurred.
        crate::ui::backdrop::set_image(current.as_ref().map(|c| c.thumbnail.as_str()), cx);
        if let Some(c) = &current {
            if self.player.as_ref().is_none_or(|(id, _, _)| id != &c.id) {
                let target = VodTarget::Clip {
                    id: c.id.clone(),
                    channel_slug: c.channel_slug.clone(),
                };
                let root = self.root.clone();
                let page = cx.new(|cx| {
                    let mut page = VodPage::new(target, root, window, cx);
                    page.set_embedded();
                    page
                });
                // Played to the end: on to the next clip (when auto-advance is on).
                let ended = cx.subscribe(&page, |feed, _, event: &VodEvent, cx| {
                    if *event == VodEvent::Ended && AUTO_ADVANCE.load(Ordering::Relaxed) {
                        feed.step(1, cx);
                    }
                });
                self.player = Some((c.id.clone(), page, ended));
            }
        }
        let centered = |el: gpui::AnyElement| {
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(theme::S6))
                .child(cards::state_panel(el).max_w(px(640.)))
                .into_any_element()
        };
        let stage = match &self.player {
            // The player fills the stage (a plain fade: `ui::fade_in`'s wrapper would shrink it to its content).
            Some((_, page, _)) => div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(div().size_full().child(page.clone()).with_animation(
                    ("feed-player", self.index),
                    gpui::Animation::new(Duration::from_millis(220)),
                    |d, t| d.opacity(t),
                ))
                .into_any_element(),
            None if self.clips.empty() => {
                centered(kit::empty("scissors", t("no_clips_range"), None).into_any_element())
            }
            None if self.clips.loading || !self.clips.started => div()
                .flex_1()
                .min_w_0()
                .h_full()
                .p(px(theme::S6))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(960.))
                        .aspect(16. / 9.)
                        .child(ui::skeleton(
                            "feed-sk-stage",
                            gpui::relative(1.),
                            gpui::relative(1.),
                            theme::R_PANEL,
                        )),
                )
                .into_any_element(),
            None if self.clips.error.is_some() => centered(
                kit::error(
                    "feed-stage-retry",
                    t("failed_to_load_clips"),
                    self.clips.error.as_deref().unwrap_or_default(),
                    cx.listener(|f, _: &ClickEvent, _, cx| f.load(cx)),
                )
                .into_any_element(),
            ),
            // Kick sent empty pages so far; more may follow.
            None => centered(
                kit::state(
                    "search-x",
                    theme::muted(),
                    t("clip_feed_empty_pages"),
                    None,
                    Some(
                        kit::button("feed-more", Some("arrow-down"), t("look_further"))
                            .on_click(cx.listener(|f, _: &ClickEvent, _, cx| f.load(cx)))
                            .into_any_element(),
                    ),
                )
                .into_any_element(),
            ),
        };
        let side = self.side(cx);
        div().flex().size_full().child(stage).child(side)
    }
}
