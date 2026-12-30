//! One category: header facts, live streams, clips and (when there are campaigns) drops.

use crate::pages::browse::{CLIP_SORTS, CLIP_TIMES, Paged, clip_filters, tabs};
use crate::ui::cards::{self, Clip, Stream};
use crate::system::i18n::{t, tf};
use crate::ui::kit::Aspect as _;
use crate::root::Root;
use crate::{ui::kit, system::prefs, system::rt, account::session, ui::theme, ui};
use gpui::{
    ClickEvent, ClipboardItem, Context, FontWeight, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, Styled, WeakEntity, Window, div, prelude::*, px, relative,
};
use kciktv_core::api::LivestreamsQuery;
use kciktv_core::api_discovery::{DropCampaign, drop_reward_image_url};
use kciktv_core::models::TopCategory;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Live,
    Clips,
    Drops,
}

/// The box art in the header, and its radius inside the header's glass.
const ART_W: f32 = 176.;
const HEADER_PAD: f32 = 10.;
const ART_R: f32 = theme::R_PANEL - HEADER_PAD + 2.;

fn header_panel() -> gpui::Div {
    theme::glass_card_r(theme::R_PANEL)
        .flex()
        .gap(px(theme::S6))
        .p(px(HEADER_PAD))
        .mb(px(theme::S4))
}

impl CategoryPage {
    /// The category's name and picture once loaded, for Discord Rich Presence.
    pub fn presence(&self) -> Option<(String, String)> {
        let c = self.category.as_ref()?;
        Some((
            c.name.clone(),
            c.banner_url().unwrap_or_default().to_string(),
        ))
    }
}

pub struct CategoryPage {
    root: WeakEntity<Root>,
    slug: String,
    category: Option<TopCategory>,
    error: Option<String>,
    tab: Tab,
    live: Paged<Stream, String>,
    clips: Paged<Clip, String>,
    clip_sort: usize,
    clip_time: usize,
    /// `None` until known (or signed out).
    followed: Option<bool>,
    follow_busy: bool,
    follow_error: Option<String>,
    /// Active drops campaigns; the Drops tab shows when there are any.
    campaigns: Vec<DropCampaign>,
    drop_streams: Option<Result<Vec<Stream>, String>>,
    /// "Copied!" shows on the link button for a moment.
    copied: bool,
    scroll: ScrollHandle,
}

impl CategoryPage {
    pub fn new(
        slug: String,
        root: WeakEntity<Root>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut page = CategoryPage {
            root,
            slug,
            category: None,
            error: None,
            tab: Tab::Live,
            live: Paged::default(),
            clips: Paged::default(),
            clip_sort: 0,
            clip_time: 1,
            followed: None,
            follow_busy: false,
            follow_error: None,
            campaigns: Vec::new(),
            drop_streams: None,
            copied: false,
            scroll: ScrollHandle::new(),
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let slug = self.slug.clone();
        let fetch = rt::spawn(async move { rt::api().subcategory(&slug).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                match result {
                    Some(Ok(category)) => {
                        let image = category
                            .banner
                            .as_ref()
                            .and_then(|b| b.best())
                            .or_else(|| category.banner_url().map(str::to_string));
                        prefs::remember_category(
                            &category.slug,
                            &category.name,
                            &image.unwrap_or_default(),
                        );
                        let id = category.id;
                        page.category = Some(category);
                        page.load_live(cx);
                        page.load_follow(cx);
                        page.load_campaigns(id, cx);
                    }
                    Some(Err(e)) => page.error = Some(e.to_string()),
                    None => page.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_follow(&mut self, cx: &mut Context<Self>) {
        if !session::signed_in() {
            return;
        }
        let slug = self.slug.clone();
        let fetch = rt::spawn(async move { rt::api().followed_categories().await });
        cx.spawn(async move |this, cx| {
            if let Some(Ok(list)) = fetch.await {
                let _ = this.update(cx, |page, cx| {
                    page.followed = Some(list.iter().any(|c| c.slug == slug));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn toggle_follow(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.follow_busy {
            return;
        }
        self.follow_busy = true;
        self.follow_error = None;
        let slug = self.slug.clone();
        let fetch = rt::spawn(async move { rt::api().toggle_category_follow(&slug).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.follow_busy = false;
                match result {
                    Some(Ok(followed)) => {
                        let was = page.followed.unwrap_or(false);
                        page.followed = Some(followed);
                        if let Some(count) = page
                            .category
                            .as_mut()
                            .and_then(|c| c.followers_count.as_mut())
                        {
                            if followed != was {
                                *count = (*count + if followed { 1 } else { -1 }).max(0);
                            }
                        }
                    }
                    Some(Err(e)) => page.follow_error = Some(e.to_string()),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_campaigns(&mut self, category_id: i64, cx: &mut Context<Self>) {
        let fetch = rt::spawn(async move { rt::api().category_drop_campaigns(category_id).await });
        cx.spawn(async move |this, cx| match fetch.await {
            Some(Ok(campaigns)) => {
                let _ = this.update(cx, |page, cx| {
                    page.campaigns = campaigns;
                    cx.notify();
                });
            }
            Some(Err(e)) => log::warn!("drop campaigns: {e}"),
            None => {}
        })
        .detach();
    }

    fn load_drop_streams(&mut self, cx: &mut Context<Self>) {
        if self.campaigns.is_empty() {
            return;
        }
        self.drop_streams = None;
        let ids: Vec<String> = self.campaigns.iter().map(|c| c.id.clone()).collect();
        let lang = crate::ui::filter_bar::primary_language();
        let fetch = rt::spawn(async move { rt::api().drop_streams(&ids, &lang).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.drop_streams = Some(match result {
                    Some(Ok(list)) => Ok(list.iter().filter_map(Stream::from_item).collect()),
                    Some(Err(e)) => Err(e.to_string()),
                    None => Err("cancelled".into()),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn campaign_card(
        &self,
        i: usize,
        c: &DropCampaign,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut rewards = div().flex().flex_wrap().gap(px(theme::S3));
        for (j, r) in c.rewards.iter().enumerate() {
            let mut art = div()
                .size(px(84.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::R_MD))
                .overflow_hidden()
                .bg(theme::field())
                .border_1()
                .border_color(theme::edge());
            if let Some(image) = r
                .image_url
                .as_deref()
                .and_then(drop_reward_image_url)
                .and_then(|u| crate::ui::images::get(&u, cx))
            {
                art = art.child(
                    gpui::img(image)
                        .size(px(72.))
                        .object_fit(gpui::ObjectFit::Contain),
                );
            } else {
                art = art.child(ui::icon("gift", 28.).text_color(theme::dim()));
            }
            rewards = rewards.child(
                div()
                    .id(("reward", i * 100 + j))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .w(px(112.))
                    .child(art)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center()
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(r.name.clone().unwrap_or_default()),
                    )
                    .child(
                        kit::meta("clock", cards::watch_minutes(r.required_units.unwrap_or(0)))
                            .text_xs(),
                    ),
            );
        }
        let mut logo = div()
            .size(px(44.))
            .flex_none()
            .rounded(px(theme::R_MD))
            .overflow_hidden()
            .bg(theme::field())
            .border_1()
            .border_color(theme::edge());
        if let Some(image) = c
            .organization
            .as_ref()
            .and_then(|o| o.logo_url.as_deref())
            .and_then(|u| crate::ui::images::get(u, cx))
        {
            logo = logo.child(
                gpui::img(image)
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover),
            );
        }
        let ends = c
            .ends_at
            .as_deref()
            .and_then(kciktv_core::format::parse_iso_millis)
            .map(|end| {
                let left = (end - kciktv_core::format::now_ms()) / 1000;
                if left <= 0 {
                    t("drops_ended")
                } else {
                    tf(
                        "drops_ends_in",
                        &[&kciktv_core::format::format_remaining(left * 1000)],
                    )
                }
            });
        let channels: SharedString = if c.channels.is_empty() {
            tf(
                "drops_any_channel",
                &[&self
                    .category
                    .as_ref()
                    .map(|c| c.name.as_str())
                    .unwrap_or_default()],
            )
        } else {
            let names: Vec<String> = c
                .channels
                .iter()
                .filter_map(|ch| {
                    ch.user
                        .as_ref()
                        .and_then(|u| u.username.clone())
                        .or(ch.slug.clone())
                })
                .take(6)
                .collect();
            tf("drops_only_on", &[&names.join(", ")])
        };
        let mut links = div().flex().gap(px(theme::S2));
        if let Some(url) = c.url.clone().filter(|u| !u.is_empty()) {
            links = links.child(
                kit::button(("drop-details", i), Some("info"), t("drops_details"))
                    .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx)),
            );
        }
        if let Some(url) = c.connect_url.clone().filter(|u| !u.is_empty()) {
            links = links.child(
                kit::button(("drop-connect", i), Some("link"), t("drops_connect"))
                    .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx)),
            );
        }
        let org = c
            .organization
            .as_ref()
            .and_then(|o| o.name.clone())
            .unwrap_or_default();
        theme::glass_card_r(theme::R_PANEL)
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .p(px(theme::S4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .child(logo)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(
                                div().text_base().font_weight(FontWeight::SEMIBOLD).child(
                                    c.name
                                        .clone()
                                        .map(SharedString::from)
                                        .unwrap_or_else(|| t("drops_title")),
                                ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(theme::S3))
                                    .when(!org.is_empty(), |d| {
                                        d.child(kit::meta("building-2", org.clone()).text_xs())
                                    })
                                    .when_some(ends, |d, e| {
                                        d.child(kit::meta("timer", e).text_xs())
                                    }),
                            ),
                    )
                    .child(links),
            )
            .child(kit::meta("users", channels).text_xs())
            .child(rewards)
    }

    fn drops_tab(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(theme::S3));
        for (i, c) in self.campaigns.iter().enumerate() {
            body = body.child(self.campaign_card(i, c, cx));
        }
        body = body.child(
            cards::section("gift", t("drops_streams_title"))
                .pt(px(theme::S4))
                .pb(px(theme::S1)),
        );
        let streams = match &self.drop_streams {
            None => cards::streams_skeleton("drop-live-sk", window).into_any_element(),
            Some(Err(e)) => cards::state_panel(kit::error(
                "drop-retry",
                t("streams_load_failed"),
                e,
                cx.listener(|p, _: &ClickEvent, _, cx| p.load_drop_streams(cx)),
            ))
            .into_any_element(),
            Some(Ok(list)) if list.is_empty() => {
                cards::state_panel(kit::empty("gift", t("drops_category_no_streams"), None))
                    .into_any_element()
            }
            Some(Ok(list)) => kit::rise_in(
                "drop-live",
                cards::streams("drop-live", list, false, window, &self.root, cx),
            ),
        };
        body.child(streams)
    }

    fn load_live(&mut self, cx: &mut Context<Self>) {
        let Some(category_id) = self.category.as_ref().map(|c| c.id) else {
            return;
        };
        let Some((generation, after)) = self.live.begin() else {
            return;
        };
        let query = LivestreamsQuery {
            languages: crate::pages::settings::get().languages,
            after,
            limit: 48,
            category_id: Some(category_id),
            ..Default::default()
        };
        let fetch = rt::spawn(async move { rt::api().livestreams(&query).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await.map(|r| {
                r.map(|page| {
                    let next = page.next_cursor().map(str::to_string);
                    (
                        page.livestreams()
                            .iter()
                            .filter_map(Stream::from_item)
                            .collect(),
                        next,
                    )
                })
            });
            let _ = this.update(cx, |page, cx| {
                page.live.finish(generation, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_clips(&mut self, cx: &mut Context<Self>) {
        let Some((generation, cursor)) = self.clips.begin() else {
            return;
        };
        let slug = self.slug.clone();
        let sort = CLIP_SORTS[self.clip_sort].0;
        let time = CLIP_TIMES[self.clip_time].0;
        let fetch =
            rt::spawn(async move { rt::api().category_clips(&slug, sort, time, cursor).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await.map(|r| {
                r.map(|resp| {
                    (
                        resp.clips.iter().map(|c| Clip::from_clip(c, "")).collect(),
                        resp.next_cursor.filter(|c| !c.is_empty()),
                    )
                })
            });
            let _ = this.update(cx, |page, cx| {
                page.clips.finish(generation, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn header_skeleton() -> impl IntoElement {
        header_panel()
            .child(
                div()
                    .w(px(ART_W))
                    .flex_none()
                    .aspect(3. / 4.)
                    .child(ui::skeleton(
                        "cat-sk-art",
                        relative(1.),
                        relative(1.),
                        ART_R,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(px(theme::S3))
                    .flex_1()
                    .child(ui::skeleton("cat-sk-name", px(260.), px(32.), 6.))
                    .child(ui::skeleton("cat-sk-stats", px(220.), px(16.), 4.))
                    .child(
                        div()
                            .max_w(px(640.))
                            .child(ui::skeleton_lines("cat-sk-desc", 3, 12.)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(theme::S2))
                            .child(ui::skeleton("cat-sk-b1", px(110.), px(34.), 17.))
                            .child(ui::skeleton("cat-sk-b2", px(110.), px(34.), 17.)),
                    ),
            )
    }

    fn header(&self, c: &TopCategory, cx: &mut Context<Self>) -> impl IntoElement {
        let image = c
            .banner
            .as_ref()
            .and_then(|b| b.best())
            .or_else(|| c.banner_url().map(str::to_string))
            .unwrap_or_default();
        let mut tags = div().flex().flex_wrap().gap(px(6.));
        for tag in &c.tags {
            tags = tags.child(kit::soft_chip(tag.clone()));
        }
        let stats = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme::S4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_sm()
                    .child(div().size(px(8.)).rounded_full().bg(theme::live()))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(cards::viewers(c.viewers)),
                    ),
            )
            .when_some(c.followers_count, |d, f| {
                d.child(kit::meta("heart", cards::followers(f)))
            })
            .when_some(
                c.parent_category.as_ref().filter(|p| !p.name.is_empty()),
                |d, p| d.child(kit::meta("folder", p.name.clone())),
            )
            .when(c.is_mature == Some(true), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(gpui::rgba(0xff4d4f26))
                        .border_1()
                        .border_color(gpui::rgba(0xff5a5c4d))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::danger())
                        .child(ui::icon("shield-alert", 12.).text_color(theme::danger()))
                        .child(t("mature_content")),
                )
            });
        header_panel()
            .child(
                div()
                    .w(px(ART_W))
                    .flex_none()
                    .rounded(px(ART_R))
                    .shadow(theme::float_shadow())
                    .child(cards::picture_r(&image, 4. / 3., ART_R, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S3))
                    .min_w_0()
                    .py(px(theme::S2))
                    .pr(px(theme::S4))
                    .justify_end()
                    .child(crate::ui::widgets::caps_label(t("category")))
                    .child(
                        div()
                            .text_size(px(34.))
                            .font_weight(FontWeight::BOLD)
                            .line_height(relative(1.1))
                            .child(c.name.clone()),
                    )
                    .child(stats)
                    .when(!c.tags.is_empty(), |d| d.child(tags))
                    .when_some(
                        c.description.clone().filter(|d| !d.trim().is_empty()),
                        |d, text| {
                            d.child(
                                div()
                                    .text_sm()
                                    .text_color(theme::muted())
                                    .max_w(px(760.))
                                    .line_clamp(3)
                                    .text_ellipsis()
                                    .child(text),
                            )
                        },
                    )
                    .child(self.actions(c, cx))
                    .when_some(self.follow_error.clone(), |d, e| {
                        d.child(
                            kit::meta(
                                "triangle-alert",
                                cards::failed(&t("follow_change_failed"), &e),
                            )
                            .text_color(theme::warning()),
                        )
                    }),
            )
    }

    fn actions(&self, c: &TopCategory, cx: &mut Context<Self>) -> gpui::Div {
        let mut row = div()
            .flex()
            .flex_wrap()
            .gap(px(theme::S2))
            .pt(px(theme::S1));
        if session::signed_in() {
            let followed = self.followed.unwrap_or(false);
            let button = if self.follow_busy || self.followed.is_none() {
                kit::button("cat-follow", None, "").child(ui::spinner("cat-follow-spin", 16.))
            } else if followed {
                kit::button("cat-follow", Some("heart-off"), t("unfollow"))
            } else {
                kit::primary("cat-follow", Some("heart"), t("follow"))
            };
            row = row.child(button.on_click(cx.listener(Self::toggle_follow)));
        }
        let url = cards::category_url(&c.slug);
        let (icon, label) = if self.copied {
            ("check", t("copied"))
        } else {
            ("link", t("copy_link"))
        };
        row = row.child(
            kit::button("cat-copy", Some(icon), label).on_click(cx.listener(
                move |page, _: &ClickEvent, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                    page.copied = true;
                    cx.notify();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(2))
                            .await;
                        let _ = this.update(cx, |page, cx| {
                            page.copied = false;
                            cx.notify();
                        });
                    })
                    .detach();
                },
            )),
        );
        let name = c.name.clone();
        let hidden = prefs::is_hidden(&name);
        let (icon, label) = if hidden {
            ("eye", t("show_category_again"))
        } else {
            ("eye-off", t("hide_category"))
        };
        row.child(
            kit::button("cat-hide", Some(icon), label).on_click(move |_, _, cx| {
                if prefs::is_hidden(&name) {
                    prefs::unhide_category(&name);
                } else {
                    prefs::hide_category(&name);
                }
                cx.refresh_windows();
            }),
        )
    }
}

impl Render for CategoryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page(window, cx);
        crate::ui::kit::scroll_page(&self.scroll, page)
    }
}

impl CategoryPage {
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = div()
            .id("category")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(theme::S6))
            .pt(px(theme::S6))
            .pb(px(theme::S8));
        let Some(category) = self.category.clone() else {
            return match self.error.clone() {
                Some(e) => page.child(cards::state_panel(kit::error(
                    "retry",
                    t("category_load_failed"),
                    &e,
                    cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)),
                ))),
                None => page
                    .child(Self::header_skeleton())
                    .child(cards::streams_skeleton("cat-live-sk", window)),
            };
        };
        {
            let art = category
                .banner
                .as_ref()
                .and_then(|b| b.best())
                .or_else(|| category.banner_url().map(str::to_string));
            crate::ui::backdrop::set_image(art.as_deref(), cx);
        }
        if cards::near_bottom(&self.scroll) {
            cx.defer_in(window, |p, _, cx| match p.tab {
                Tab::Live if p.live.next.is_some() && p.live.error.is_none() => p.load_live(cx),
                Tab::Clips if p.clips.next.is_some() && p.clips.error.is_none() => p.load_clips(cx),
                _ => {}
            });
        }
        let mut tab_list = vec![
            (Tab::Live, "tab_live", "radio"),
            (Tab::Clips, "tab_clips", "scissors"),
        ];
        if !self.campaigns.is_empty() {
            tab_list.push((Tab::Drops, "drops_title", "gift"));
        }
        let tabs = tabs(&tab_list, self.tab, cx, |p: &mut Self, tab, cx| {
            p.tab = tab;
            if tab == Tab::Clips && !p.clips.started {
                p.load_clips(cx);
            }
            if tab == Tab::Drops && p.drop_streams.is_none() {
                p.load_drop_streams(cx);
            }
            cx.notify();
        });
        let tabs = if self.tab == Tab::Live {
            let feed = kit::button(
                "cat-stream-feed",
                Some("gallery-vertical-end"),
                t("stream_feed"),
            )
            .on_click(cx.listener(|p, _: &ClickEvent, _, cx| {
                let category = p.category.as_ref().map(|c| (c.id, c.name.clone()));
                let open = crate::player::stream_feed::StreamFeedOpen {
                    sort: crate::pages::home::Sort::ViewersDesc,
                    category,
                };
                crate::pages::browse::open_stream_feed_with(&p.root, open, cx);
            }));
            tabs.items_center().justify_between().child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(feed)
                    .child(cards::layout_toggle()),
            )
        } else {
            tabs
        };
        let body = match self.tab {
            Tab::Live => {
                let state = self.live.state(
                    "cat-live",
                    self.live.items.len(),
                    ("radio", t("category_no_live")),
                );
                let more = cx.listener(|p, _: &ClickEvent, _, cx| p.load_live(cx));
                let list = cards::paged(
                    state,
                    || cards::streams_skeleton("cat-live-sk", window),
                    || {
                        cards::streams("live", &self.live.items, false, window, &self.root, cx)
                            .into_any_element()
                    },
                    more,
                );
                div().child(list)
            }
            Tab::Clips => {
                let columns = cards::columns(window, 280.);
                let feed = crate::pages::browse::clip_feed_button("cat-clips-feed").on_click(cx.listener(
                    |p, _: &ClickEvent, _, cx| {
                        let name = p
                            .category
                            .as_ref()
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| p.slug.clone());
                        let scope = crate::player::clip_feed::ClipScope::Category {
                            slug: p.slug.clone(),
                            name,
                        };
                        let open = crate::player::clip_feed::ClipFeedOpen {
                            scope,
                            sort: p.clip_sort,
                            time: p.clip_time,
                        };
                        crate::pages::browse::open_clip_feed(&p.root, open, cx);
                    },
                ));
                let filters = clip_filters(
                    self.clip_sort,
                    self.clip_time,
                    cx,
                    |p: &mut Self, sort, time, cx| {
                        p.clip_sort = sort;
                        p.clip_time = time;
                        p.clips.reset();
                        p.load_clips(cx);
                    },
                )
                .child(feed);
                let state = self.clips.state(
                    "cat-clips",
                    self.clips.items.len(),
                    ("scissors", t("no_clips_range")),
                );
                let more = cx.listener(|p, _: &ClickEvent, _, cx| p.load_clips(cx));
                let list = cards::paged(
                    state,
                    || cards::skeleton_grid("cat-clips-sk", columns, columns * 2, kit::Shape::Clip),
                    || {
                        let items = self
                            .clips
                            .items
                            .iter()
                            .enumerate()
                            .map(|(i, c)| cards::clip_card(("clip", i), c, true, &self.root, cx))
                            .collect();
                        cards::grid(columns, items).into_any_element()
                    },
                    more,
                );
                div().child(filters).child(list)
            }
            Tab::Drops => self.drops_tab(window, cx),
        };
        page.child(ui::fade_in("cat-header", self.header(&category, cx)))
            .child(tabs)
            .child(body)
    }
}
