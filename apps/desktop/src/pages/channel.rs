//! A channel's profile laid out like Kick's: banner, avatar, actions and socials, the live stream when
//! on air, and the past broadcasts, clips and About tabs.

use crate::pages::browse::{CLIP_SORTS, CLIP_TIMES, Paged, clip_filters, tabs};
use crate::ui::cards::{self, Clip, Vod};
use crate::ui::channel_actions::{ActionsEvent, ChannelActions};
use crate::system::i18n::{t, tf};
use crate::ui::kit::Aspect as _;
use crate::root::{Root, Route, go};
use crate::{ui::kit, system::rt, ui::theme, ui};
use gpui::{
    ClickEvent, Context, Entity, FontWeight, IntoElement, ObjectFit, ParentElement, Render,
    SharedString, Styled, WeakEntity, Window, div, img, prelude::*, px, relative,
};
use kciktv_core::api_discovery::{ChannelLink, social_url};
use kciktv_core::models::ChannelDetail;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Videos,
    Clips,
    About,
}

/// (tab, i18n key, icon)
const TABS: [(Tab, &str, &str); 4] = [
    (Tab::Home, "tab_home", "house"),
    (Tab::Videos, "tab_videos", "video"),
    (Tab::Clips, "tab_clips", "scissors"),
    (Tab::About, "tab_about", "info"),
];

/// (site name, profile URL base, icon)
const SOCIALS: [(&str, &str, &str); 6] = [
    ("Instagram", "https://instagram.com/", "instagram"),
    ("X", "https://x.com/", "x-logo"),
    ("YouTube", "https://youtube.com/", "youtube"),
    ("Discord", "https://discord.gg/", "discord"),
    ("TikTok", "https://tiktok.com/", "tiktok"),
    ("Facebook", "https://facebook.com/", "facebook"),
];

const BANNER_H: f32 = 230.;
const AVATAR: f32 = 112.;
/// The header's glass around the banner, and the banner's radius inside it.
const HEADER_PAD: f32 = 8.;
const BANNER_R: f32 = theme::R_PANEL - HEADER_PAD;

/// How far the avatar frame reaches past the picture: live ring (6), dark rim (5) and light edge (1).
const FRAME: f32 = 12.;

/// Solid, not see-through, so the banner's foot doesn't show through as a line. Drawn as rings of the
/// picture itself so the picture sits exactly centred.
fn avatar_frame(url: &str, live: bool, cx: &mut gpui::App) -> gpui::Div {
    let mut rings = vec![
        kit::Ring {
            out: FRAME,
            width: 1.,
            color: theme::edge_strong(),
        },
        kit::Ring {
            out: FRAME - 1.,
            width: FRAME - 1.,
            color: gpui::rgb(0x161616).into(),
        },
    ];
    if live {
        rings.push(kit::Ring {
            out: 6.,
            width: 3.,
            color: theme::accent().into(),
        });
    }
    div()
        .relative()
        .flex_none()
        .p(px(FRAME))
        .rounded_full()
        .shadow(theme::float_shadow())
        .child(kit::ringed_picture(url, AVATAR, rings, cx))
}

fn avatar_frame_skeleton() -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .p(px(FRAME - 1.))
        .rounded_full()
        .bg(gpui::rgb(0x161616))
        .border_1()
        .border_color(theme::edge_strong())
        .shadow(theme::float_shadow())
        .child(ui::skeleton(
            "ch-sk-av",
            px(AVATAR),
            px(AVATAR),
            AVATAR / 2.,
        ))
}

impl ChannelPage {
    /// The channel's name and avatar once loaded, for Discord Rich Presence.
    pub fn presence(&self) -> Option<(String, String)> {
        let d = self.detail.as_ref()?;
        Some((d.username().to_string(), d.effective_profile_pic_url()))
    }
}

pub struct ChannelPage {
    root: WeakEntity<Root>,
    slug: String,
    detail: Option<ChannelDetail>,
    error: Option<String>,
    /// Kick withholds the channel from this region (its request is refused).
    region_blocked: bool,
    links: Vec<ChannelLink>,
    tab: Tab,
    videos: Option<Result<Vec<Vod>, String>>,
    clips: Paged<Clip, String>,
    /// The Home tab's popular clips (all time).
    top_clips: Option<Result<Vec<Clip>, String>>,
    /// The Home tab's rails: broadcasts, clips, categories.
    rails: [gpui::ScrollHandle; 3],
    clip_sort: usize,
    clip_time: usize,
    /// The channel endpoint sends no live thumbnail.
    live_thumbnail: Option<String>,
    actions: Entity<ChannelActions>,
    _actions_events: gpui::Subscription,
    /// "Copied!" shows on the share button for a moment.
    copied: bool,
    scroll: gpui::ScrollHandle,
}

impl ChannelPage {
    pub fn new(
        slug: String,
        root: WeakEntity<Root>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let actions = cx.new(|_| ChannelActions::new(root.clone()));
        // Follows and unfollows there count in the followers shown.
        let actions_events = cx.subscribe(&actions, |page: &mut Self, _, event, cx| {
            let ActionsEvent::Followed(follow) = event;
            if let Some(count) = page
                .detail
                .as_mut()
                .and_then(|d| d.followers_count.as_mut())
            {
                *count = (*count + if *follow { 1 } else { -1 }).max(0);
            }
            cx.notify();
        });
        let mut page = ChannelPage {
            root,
            slug,
            detail: None,
            error: None,
            region_blocked: false,
            links: Vec::new(),
            tab: Tab::Home,
            videos: None,
            clips: Paged::default(),
            top_clips: None,
            rails: Default::default(),
            clip_sort: 0,
            clip_time: 3,
            live_thumbnail: None,
            actions,
            _actions_events: actions_events,
            copied: false,
            scroll: gpui::ScrollHandle::new(),
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.region_blocked = false;
        let slug = self.slug.clone();
        // A refused channel may be region-blocked: kick.com's own check tells.
        let fetch = rt::spawn(async move {
            let api = rt::api();
            match api.channel_with_following(&slug).await {
                Err(e) if e.is_region_blocked() => Err((e, true)),
                Err(e)
                    if matches!(
                        e,
                        kciktv_core::Error::Status {
                            status: 403 | 451,
                            ..
                        }
                    ) =>
                {
                    let blocked = api.region_restricted(&slug).await.unwrap_or(false);
                    Err((e, blocked))
                }
                other => other.map_err(|e| (e, false)),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                match result {
                    Some(Ok(detail)) => {
                        page.actions.update(cx, |a, cx| {
                            a.set_channel(
                                &detail.slug,
                                detail.username(),
                                detail.subscription_enabled.unwrap_or(false),
                                detail.following,
                                cx,
                            )
                        });
                        if detail.is_live() {
                            page.load_live_thumbnail(cx);
                        }
                        crate::chat::goals::set_sub_badge(detail.id, detail.subscriber_badge_for(1));
                        page.detail = Some(detail);
                    }
                    Some(Err((_, true))) => page.region_blocked = true,
                    Some(Err((e, false))) => page.error = Some(e.to_string()),
                    None => page.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
        let slug = self.slug.clone();
        let links = rt::spawn(async move { rt::api().channel_links(&slug).await });
        cx.spawn(async move |this, cx| {
            if let Some(Ok(links)) = links.await {
                let _ = this.update(cx, |page, cx| {
                    page.links = links;
                    cx.notify();
                });
            }
        })
        .detach();
        self.load_videos(cx);
        self.load_top_clips(cx);
        cx.notify();
    }

    fn load_top_clips(&mut self, cx: &mut Context<Self>) {
        self.top_clips = None;
        let slug = self.slug.clone();
        let fetch = rt::spawn(async move {
            rt::api()
                .channel_clips_filled(&slug, None, CLIP_SORTS[0].0, CLIP_TIMES[3].0)
                .await
        });
        let slug = self.slug.clone();
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.top_clips = Some(match result {
                    Some(Ok(r)) => Ok(r.clips.iter().map(|c| Clip::from_clip(c, &slug)).collect()),
                    Some(Err(e)) => Err(e.to_string()),
                    None => Err("cancelled".into()),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn load_live_thumbnail(&mut self, cx: &mut Context<Self>) {
        let slug = self.slug.clone();
        let fetch = rt::spawn(async move { rt::api().channel_livestream(&slug).await });
        cx.spawn(async move |this, cx| {
            if let Some(Ok(Some(live))) = fetch.await {
                let _ = this.update(cx, |page, cx| {
                    page.live_thumbnail = live.thumbnail.as_ref().and_then(|t| t.best());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn load_videos(&mut self, cx: &mut Context<Self>) {
        self.videos = None;
        let slug = self.slug.clone();
        let fetch = rt::spawn(async move { rt::api().channel_videos_current(&slug).await });
        let slug = self.slug.clone();
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.videos = Some(match result {
                    // The broadcast still live is on the live card, not a VOD.
                    Some(Ok(list)) => Ok(list
                        .iter()
                        .filter(|v| v.is_live != Some(true))
                        .filter_map(|v| Vod::from_video(v, &slug))
                        .collect()),
                    Some(Err(e)) => Err(e.to_string()),
                    None => Err("cancelled".into()),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn load_clips(&mut self, cx: &mut Context<Self>) {
        let Some((generation, cursor)) = self.clips.begin() else {
            return;
        };
        let slug = self.slug.clone();
        let sort = CLIP_SORTS[self.clip_sort].0;
        let time = CLIP_TIMES[self.clip_time].0;
        let fetch = rt::spawn(async move {
            rt::api()
                .channel_clips_filled(&slug, cursor, sort, time)
                .await
        });
        let slug = self.slug.clone();
        cx.spawn(async move |this, cx| {
            let result = fetch.await.map(|r| {
                r.map(|resp| {
                    (
                        resp.clips
                            .iter()
                            .map(|c| Clip::from_clip(c, &slug))
                            .collect(),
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

    /// The banner with a shade at its foot (to transparent, so the glass behind shows) for the avatar and name.
    fn banner(url: &str, cx: &mut Context<Self>) -> gpui::Div {
        let mut banner = div()
            .relative()
            .w_full()
            .h(px(BANNER_H))
            .rounded(px(BANNER_R))
            .overflow_hidden()
            .bg(theme::skeleton());
        match crate::ui::images::get(url, cx) {
            Some(image) => {
                banner = banner.child(
                    div().absolute().inset_0().child(
                        img(image)
                            .size_full()
                            .rounded(px(BANNER_R))
                            .object_fit(ObjectFit::Cover),
                    ),
                )
            }
            // No banner: a soft green wash, like Kick's default.
            None => {
                banner = banner.child(div().absolute().inset_0().rounded(px(BANNER_R)).bg(
                    gpui::linear_gradient(
                        135.,
                        gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.22), 0.),
                        gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.06), 1.),
                    ),
                ))
            }
        }
        banner.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(relative(0.55))
                .rounded_b(px(BANNER_R))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(gpui::hsla(0., 0., 0., 0.), 0.),
                    gpui::linear_color_stop(gpui::hsla(0., 0., 0., 0.42), 1.),
                )),
        )
    }

    fn header_skeleton() -> impl IntoElement {
        theme::glass_card_r(theme::R_PANEL)
            .flex()
            .flex_col()
            .p(px(HEADER_PAD))
            .pb(px(theme::S4))
            .child(ui::skeleton(
                "ch-sk-banner",
                relative(1.),
                px(BANNER_H),
                BANNER_R,
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(theme::S4))
                    .px(px(theme::S4))
                    .mt(px(-AVATAR / 2.))
                    .child(avatar_frame_skeleton())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(theme::S2))
                            .pb(px(theme::S2))
                            .child(ui::skeleton("ch-sk-name", px(220.), px(28.), 6.))
                            .child(ui::skeleton("ch-sk-meta", px(160.), px(14.), 4.)),
                    ),
            )
    }

    fn socials(d: &ChannelDetail) -> Vec<(usize, &'static str, &'static str, String, String)> {
        let Some(u) = &d.user else { return Vec::new() };
        let handles = [
            &u.instagram,
            &u.twitter,
            &u.youtube,
            &u.discord,
            &u.tiktok,
            &u.facebook,
        ];
        SOCIALS
            .iter()
            .zip(handles)
            .enumerate()
            .filter_map(|(i, ((site, base, icon), handle))| {
                let handle = handle.as_deref()?.trim();
                let url = social_url(handle, base)?;
                // A pasted URL or path ("xqcow1/", "channel/UC…") shows as its last part, or the site's name.
                let shown = handle
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or(handle)
                    .trim_start_matches('@');
                let shown = if shown.is_empty() || shown.len() > 20 {
                    site.to_string()
                } else {
                    shown.to_string()
                };
                Some((i, *site, *icon, shown, url))
            })
            .collect()
    }

    fn header(&self, d: &ChannelDetail, cx: &mut Context<Self>) -> impl IntoElement {
        let live = d.is_live();
        let picture = d.effective_profile_pic_url();
        let avatar = avatar_frame(&picture, live, cx).when(live, |a| {
            a.child(
                div()
                    .absolute()
                    .bottom(px(-4.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(kit::live_pill()),
            )
        });
        let avatar = crate::ui::picture_view::zoomable(avatar.id("channel-avatar"), &picture);
        let category = d
            .livestream
            .as_ref()
            .filter(|_| live)
            .and_then(|l| l.categories.first())
            .or(d.recent_categories.first());
        let name = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .line_height(relative(1.15))
                    .child(d.username().to_string()),
            )
            .when(d.verified == Some(true), |n| {
                n.children(kit::verified(22., cx))
            });
        let meta = div()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .when_some(d.followers_count, |m, f| {
                m.child(kit::meta("heart", cards::followers(f)))
            })
            .when_some(category, |m, c| {
                m.child(kit::meta("gamepad-2", c.name.clone()))
            });
        let mut actions = div().flex().items_center().gap(px(theme::S2));
        actions = actions.child(self.actions.clone());
        if live {
            let root = self.root.clone();
            let watch = Route::Watch {
                slug: d.slug.clone(),
            };
            actions = actions.child(
                kit::button("watch", Some("play"), t("tv_watch_live"))
                    .on_click(move |_, _, cx| go(&root, watch.clone(), cx)),
            );
        } else {
            // Offline: the chat still runs and opens on the channel page (Android's "Go to Chat").
            let root = self.root.clone();
            let chat = Route::Watch {
                slug: d.slug.clone(),
            };
            actions = actions.child(
                kit::button("chat", Some("message-circle"), t("action_go_to_chat"))
                    .on_click(move |_, _, cx| go(&root, chat.clone(), cx)),
            );
        }
        {
            let url = cards::channel_url(&d.slug);
            let (icon, tip) = if self.copied {
                ("check", t("copied"))
            } else {
                ("share-2", t("copy_link"))
            };
            actions = actions.child(kit::icon_button("share", icon, tip).on_click(cx.listener(
                move |page, _: &ClickEvent, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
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
            )));
        }
        let socials = Self::socials(d);
        if !socials.is_empty() {
            actions = actions.child(
                div()
                    .w(px(1.))
                    .h(px(22.))
                    .mx(px(theme::S1))
                    .bg(theme::edge_strong()),
            );
            for (i, site, icon, handle, url) in socials {
                actions = actions.child(
                    kit::icon_button(("social", i), icon, format!("{site}: {handle}"))
                        .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx)),
                );
            }
        }
        theme::glass_card_r(theme::R_PANEL)
            .flex()
            .flex_col()
            .p(px(HEADER_PAD))
            .pb(px(theme::S4))
            .child(Self::banner(&d.effective_banner_url(), cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(theme::S4))
                    .px(px(theme::S4))
                    .mt(px(-AVATAR / 2. - 5.))
                    .child(avatar)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .flex_1()
                            .min_w(px(240.))
                            .pb(px(theme::S2))
                            .child(name)
                            .child(meta),
                    )
                    .child(actions.pb(px(theme::S2))),
            )
    }

    fn live_card(&self, d: &ChannelDetail, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let l = d.livestream.as_ref().filter(|_| d.is_live())?;
        let thumb = l
            .thumbnail
            .as_ref()
            .and_then(|t| t.best())
            .or_else(|| self.live_thumbnail.clone())
            .unwrap_or_default();
        let root = self.root.clone();
        let watch = Route::Watch {
            slug: d.slug.clone(),
        };
        let root_b = root.clone();
        let watch_b = watch.clone();
        let viewers = l.viewer_count.unwrap_or(0);
        let mut tags = div().flex().flex_wrap().gap(px(6.));
        for tag in l.tags.iter().take(5) {
            tags = tags.child(kit::soft_chip(tag.clone()));
        }
        let uptime = l
            .start_time
            .as_deref()
            .or(l.created_at.as_deref())
            .and_then(kciktv_core::format::parse_iso_millis)
            .map(|start| {
                tf(
                    "live_for",
                    &[&kciktv_core::format::format_stream_time(
                        (kciktv_core::format::now_ms() - start) / 1000,
                    )],
                )
            });
        Some(
            theme::glass_card_r(theme::R_PANEL)
                .id("live-card")
                .group("live-card")
                .flex()
                .gap(px(theme::S6))
                .p(px(HEADER_PAD))
                .pr(px(theme::S6))
                .mt(px(theme::S4))
                .cursor_pointer()
                .hover(theme::lift)
                .on_click(move |_, _, cx| go(&root, watch.clone(), cx))
                .child(
                    div()
                        .w(gpui::relative(0.45))
                        .max_w(px(440.))
                        .flex_none()
                        .child(
                            cards::picture_r(&thumb, 9. / 16., BANNER_R, cx)
                                .child(div().absolute().top_2().left_2().child(kit::live_pill()))
                                .child(div().absolute().bottom_2().left_2().child(
                                    cards::over_pill(Some("eye"), crate::format_count(viewers)),
                                ))
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(0.)
                                        .group_hover("live-card", |s| s.opacity(1.))
                                        .child(
                                            div()
                                                .size(px(56.))
                                                .rounded_full()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .bg(theme::accent_fill())
                                                .shadow(theme::accent_glow())
                                                .child(
                                                    ui::icon("play", 24.)
                                                        .ml(px(3.))
                                                        .text_color(theme::on_accent()),
                                                ),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme::S3))
                        .min_w_0()
                        .flex_1()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::muted())
                                .child(crate::ui::widgets::live_dot())
                                .child(t("live_now")),
                        )
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .line_clamp(2)
                                .text_ellipsis()
                                .group_hover("live-card", |s| s.text_color(theme::accent()))
                                .child(l.session_title.clone().unwrap_or_default()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(theme::S3))
                                .when_some(l.categories.first(), |d, c| {
                                    d.child(kit::meta("gamepad-2", c.name.clone()))
                                })
                                .child(kit::meta("eye", cards::viewers(viewers)))
                                .when_some(uptime, |d, u| d.child(kit::meta("clock", u))),
                        )
                        .when(!l.tags.is_empty(), |d| d.child(tags))
                        .child(div().flex().pt(px(theme::S1)).child(
                            kit::primary("live-watch", Some("play"), t("tv_watch_live")).on_click(
                                move |_, _, cx| {
                                    cx.stop_propagation();
                                    go(&root_b, watch_b.clone(), cx);
                                },
                            ),
                        )),
                ),
        )
    }

    /// Opens another tab (the Home tab's "See all").
    fn open_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab == Tab::Clips && !self.clips.started {
            self.load_clips(cx);
        }
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    /// Kick's channel home: latest broadcasts, top clips and recent categories, each a sideways rail.
    fn home_tab(
        &self,
        d: &ChannelDetail,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        const CARD_W: f32 = 300.;
        const CATEGORY_W: f32 = 170.;
        let columns = cards::columns(window, 280.);
        // The rail's arrows, then "See all" when a tab has the whole list.
        let trailing = |id: &'static str,
                        handle: &gpui::ScrollHandle,
                        tab: Option<Tab>,
                        cx: &mut Context<Self>| {
            div()
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .child(cards::rail_arrows(id, handle))
                .when_some(tab, |d, tab| {
                    d.child(
                        kit::button(SharedString::from(format!("{id}-all")), None, t("see_all"))
                            .on_click(
                                cx.listener(move |p, _: &ClickEvent, _, cx| p.open_tab(tab, cx)),
                            ),
                    )
                })
                .into_any_element()
        };
        let mut home = div().flex().flex_col().w_full().min_w_0();
        let mut empty = true;
        match &self.videos {
            None => {
                empty = false;
                home = home
                    .child(cards::section("video", t("channel_home_recent_streams")))
                    .child(cards::skeleton_grid(
                        "home-vods-sk",
                        columns,
                        columns,
                        kit::Shape::Clip,
                    ));
            }
            Some(Ok(list)) if !list.is_empty() => {
                empty = false;
                let items = list
                    .iter()
                    .take(16)
                    .enumerate()
                    .map(|(i, v)| cards::vod_card(("home-vod", i), v, &self.root, cx))
                    .collect();
                home = home
                    .child(cards::section_row(
                        "video",
                        t("channel_home_recent_streams"),
                        Some(trailing("home-vods", &self.rails[0], Some(Tab::Videos), cx)),
                    ))
                    .child(cards::rail("home-vods", &self.rails[0], CARD_W, items));
            }
            _ => {}
        }
        match &self.top_clips {
            None => {
                empty = false;
                home = home
                    .child(cards::section("scissors", t("channel_home_top_clips")))
                    .child(cards::skeleton_grid(
                        "home-clips-sk",
                        columns,
                        columns,
                        kit::Shape::Clip,
                    ));
            }
            Some(Ok(list)) if !list.is_empty() => {
                empty = false;
                let items = list
                    .iter()
                    .take(16)
                    .enumerate()
                    .map(|(i, c)| cards::clip_card(("home-clip", i), c, false, &self.root, cx))
                    .collect();
                home = home
                    .child(cards::section_row(
                        "scissors",
                        t("channel_home_top_clips"),
                        Some(trailing("home-clips", &self.rails[1], Some(Tab::Clips), cx)),
                    ))
                    .child(cards::rail("home-clips", &self.rails[1], CARD_W, items));
            }
            _ => {}
        }
        let categories: Vec<cards::Category> = d
            .recent_categories
            .iter()
            .filter(|c| !c.slug.is_empty())
            .map(|c| cards::Category {
                id: c.id,
                slug: c.slug.clone(),
                name: c.name.clone(),
                image: c.banner.as_ref().and_then(|b| b.best()).unwrap_or_default(),
                viewers: None,
                tags: c.tags.clone(),
            })
            .collect();
        if !categories.is_empty() {
            empty = false;
            let items = categories
                .iter()
                .enumerate()
                .map(|(i, c)| cards::category_card(("home-cat", i), c, &self.root, cx))
                .collect();
            home = home
                .child(cards::section_row(
                    "gamepad-2",
                    t("channel_home_recent_categories"),
                    Some(trailing("home-cats", &self.rails[2], None, cx)),
                ))
                .child(cards::rail("home-cats", &self.rails[2], CATEGORY_W, items));
        }
        if empty {
            return cards::state_panel(kit::empty("house", t("channel_home_empty"), None))
                .into_any_element();
        }
        ui::fade_in("ch-home", home.pt(px(theme::S2))).into_any_element()
    }

    fn videos_tab(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let columns = cards::columns(window, 280.);
        match &self.videos {
            None => cards::skeleton_grid("vods-sk", columns, columns * 2, kit::Shape::Clip)
                .into_any_element(),
            Some(Err(e)) => cards::state_panel(kit::error(
                "retry-videos",
                t("videos_load_failed"),
                e,
                cx.listener(|p, _: &ClickEvent, _, cx| p.load_videos(cx)),
            ))
            .into_any_element(),
            Some(Ok(list)) if list.is_empty() => {
                cards::state_panel(kit::empty("video", t("no_videos_found"), None))
                    .into_any_element()
            }
            Some(Ok(list)) => {
                let items = list
                    .iter()
                    .enumerate()
                    .map(|(i, v)| cards::vod_card(("vod", i), v, &self.root, cx))
                    .collect();
                kit::rise_in("vods", cards::grid(columns, items))
            }
        }
    }

    fn clips_tab(&mut self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let columns = cards::columns(window, 280.);
        let feed = crate::pages::browse::clip_feed_button("ch-clips-feed").on_click(cx.listener(
            |p, _: &ClickEvent, _, cx| {
                let name = p
                    .detail
                    .as_ref()
                    .map(|d| d.username().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| p.slug.clone());
                let scope = crate::player::clip_feed::ClipScope::Channel {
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
            "ch-clips",
            self.clips.items.len(),
            ("scissors", t("no_clips_range")),
        );
        let more = cx.listener(|p, _: &ClickEvent, _, cx| p.load_clips(cx));
        let list = cards::paged(
            state,
            || cards::skeleton_grid("ch-clips-sk", columns, columns * 2, kit::Shape::Clip),
            || {
                let items = self
                    .clips
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, c)| cards::clip_card(("clip", i), c, false, &self.root, cx))
                    .collect();
                cards::grid(columns, items).into_any_element()
            },
            more,
        );
        div().child(filters).child(list).into_any_element()
    }

    fn about_tab(
        &self,
        d: &ChannelDetail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let columns = cards::columns(window, 300.).min(3);
        about_view(d, &self.links, columns, true, window, cx)
    }
}

/// The bio, socials and panels in `columns` columns; `goals` is false under the live player, whose header
/// shows them.
pub fn about_view(
    d: &ChannelDetail,
    links: &[ChannelLink],
    columns: usize,
    goals: bool,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> gpui::AnyElement {
    let mut about = div().flex().flex_col().gap(px(theme::S4));
    let bio = d
        .user
        .as_ref()
        .and_then(|u| u.bio.clone())
        .filter(|b| !b.trim().is_empty());
    about = about.child(
        theme::glass_card_r(theme::R_PANEL)
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .p(px(theme::S6))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::ui::widgets::icon_tile("info", 30., theme::accent()))
                    .child(tf("about_channel", &[&d.username()])),
            )
            .child(
                div()
                    .text_sm()
                    .line_height(relative(1.5))
                    .text_color(if bio.is_some() {
                        theme::text()
                    } else {
                        theme::muted()
                    })
                    .child(
                        bio.map(SharedString::from)
                            .unwrap_or_else(|| t("no_channel_info")),
                    ),
            )
            .when_some(d.followers_count, |c, f| {
                c.child(
                    div()
                        .pt(px(theme::S1))
                        .child(kit::meta("heart", cards::followers(f))),
                )
            }),
    );
    for goal in goals
        .then(|| crate::chat::goals::visible(&d.slug, cx))
        .unwrap_or_default()
    {
        about = about.child(crate::chat::goals::panel(&goal, cx));
    }
    let socials = ChannelPage::socials(d);
    if !socials.is_empty() {
        let mut row = div().flex().flex_wrap().gap(px(theme::S2));
        for (i, site, icon, handle, url) in socials {
            row = row.child(
                kit::button(("social-about", i), Some(icon), handle)
                    .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx))
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(site).build(window, cx)
                    }),
            );
        }
        about = about
            .child(
                cards::section("globe", t("socials"))
                    .pt(px(theme::S2))
                    .pb_0(),
            )
            .child(row);
    }
    if !links.is_empty() {
        let mut items = Vec::new();
        for (i, link) in links.iter().enumerate() {
            let url = link.link.clone().filter(|l| !l.trim().is_empty());
            // Like Kick's panels: no card, the picture is the link, title and text under it.
            let mut card = div()
                .id(("link", i))
                .flex()
                .flex_col()
                .gap(px(theme::S2))
                .min_w_0();
            let image_url = link.image.as_ref().and_then(|i| i.url.as_deref());
            let image = image_url.and_then(|u| crate::ui::images::get(u, cx));
            let has_image = image.is_some();
            if let Some(image) = image {
                // GPUI's `img` with a relative width keeps the picture's own height, leaving it floating in
                // empty space; so the box keeps the aspect ratio and the picture fills it.
                let shape = image_url
                    .and_then(crate::ui::images::size)
                    .map(|(w, h)| w as f32 / h as f32);
                let mut picture = div()
                    .id(("link-pic", i))
                    .w_full()
                    .rounded(px(cards::PIC_R))
                    .overflow_hidden();
                picture = match shape {
                    Some(ratio) => picture.aspect(ratio).child(
                        img(image)
                            .size_full()
                            .rounded(px(cards::PIC_R))
                            .object_fit(ObjectFit::Contain),
                    ),
                    None => picture.child(
                        img(image)
                            .w_full()
                            .rounded(px(cards::PIC_R))
                            .object_fit(ObjectFit::Contain),
                    ),
                };
                if let Some(url) = url.clone() {
                    picture = picture
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.85))
                        .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx));
                }
                card = card.child(picture);
            }
            if let Some(title) = link.title.clone().filter(|t| !t.trim().is_empty()) {
                let mut title = div()
                    .id(("link-title", i))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title);
                if let Some(url) = url.clone().filter(|_| !has_image) {
                    title = title
                        .cursor_pointer()
                        .text_color(theme::accent())
                        .hover(|s| s.underline())
                        .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx));
                }
                card = card.child(title);
            }
            if let Some(text) = link.description.clone().filter(|t| !t.trim().is_empty()) {
                // Markdown like Kick's panels; bare URLs are links too.
                card = card.child(
                    gpui_component::text::TextView::markdown(
                        SharedString::from(format!("panel-md-{}-{i}", d.slug)),
                        text,
                        window,
                        cx,
                    )
                    .text_sm()
                    .text_color(theme::muted())
                    .w_full()
                    .min_w_0()
                    .style(
                        gpui_component::text::TextViewStyle::default()
                            .paragraph_gap(gpui::rems(0.5)),
                    ),
                );
            }
            items.push(card.into_any_element());
        }
        about = about
            .child(cards::section("link", t("links")).pt(px(theme::S2)).pb_0())
            // Stretched to the column: a relative width here collapsed every panel to 0 wide.
            .child(cards::grid(columns, items).w_auto());
    }
    ui::fade_in("about", about)
}

impl Render for ChannelPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page(window, cx);
        crate::ui::kit::scroll_page(&self.scroll, page)
    }
}

impl ChannelPage {
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = div()
            .id("channel")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(theme::S6))
            .pt(px(theme::S4))
            .pb(px(theme::S8));
        if self.tab == Tab::Clips
            && cards::near_bottom(&self.scroll)
            && self.clips.next.is_some()
            && self.clips.error.is_none()
        {
            cx.defer_in(window, |p, _, cx| p.load_clips(cx));
        }
        let Some(detail) = self.detail.clone() else {
            if self.region_blocked {
                return page.child(crate::player::watch::region_blocked_page(self.root.clone()));
            }
            return match self.error.clone() {
                Some(e) => page.child(cards::state_panel(kit::error(
                    "retry",
                    t("channel_load_failed"),
                    &e,
                    cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)),
                ))),
                None => {
                    let columns = cards::columns(window, 280.);
                    page.child(Self::header_skeleton())
                        .child(div().pt(px(theme::S8)).child(cards::skeleton_grid(
                            "ch-sk-grid",
                            columns,
                            columns,
                            kit::Shape::Clip,
                        )))
                }
            };
        };
        // Behind the page: the banner blurred, or the live picture when there is no banner.
        {
            let banner = detail.effective_banner_url();
            let live = detail
                .livestream
                .as_ref()
                .filter(|_| detail.is_live())
                .and_then(|l| l.thumbnail.as_ref().and_then(|t| t.best()))
                .or_else(|| self.live_thumbnail.clone());
            let own_banner = detail
                .banner_image
                .as_ref()
                .and_then(|b| b.url.as_deref())
                .or_else(|| {
                    detail
                        .offline_banner_image
                        .as_ref()
                        .and_then(|b| b.src.as_deref())
                })
                .is_some_and(|u| !u.is_empty());
            let ambient = if own_banner {
                Some(banner)
            } else {
                live.or(Some(banner))
            };
            crate::ui::backdrop::set_image(ambient.as_deref(), cx);
        }
        let tabs = tabs(&TABS, self.tab, cx, |p: &mut Self, tab, cx| {
            p.tab = tab;
            if tab == Tab::Clips && !p.clips.started {
                p.load_clips(cx);
            }
            cx.notify();
        });
        let body = match self.tab {
            Tab::Home => self.home_tab(&detail, window, cx),
            Tab::Videos => self.videos_tab(window, cx),
            Tab::Clips => self.clips_tab(window, cx),
            Tab::About => self.about_tab(&detail, window, cx),
        };
        page.child(ui::fade_in("ch-header", self.header(&detail, cx)))
            .children(self.live_card(&detail, cx))
            .child(div().pt(px(theme::S4)).child(tabs))
            .child(body)
    }
}
