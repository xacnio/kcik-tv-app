//! Drops: Kick's campaigns, active and ended, with the user's progress and claims (Android's
//! `DropsManager`). Watch time counts through the viewer socket in `crate::system::presence`.

use crate::system::i18n::{t, tf};
use crate::account::rewards::{day_of, fmt_minutes, fmt_span, secs_until};
use crate::root::{Root, Route, go};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, ObjectFit, ParentElement,
    Render, SharedString, Styled, WeakEntity, Window, div, img, prelude::*, px, relative,
};
use kciktv_core::api_discovery::{DropCampaign, drop_reward_image_url};
use kciktv_core::api_gamification::DropCampaignProgress;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct DropsPage {
    root: WeakEntity<Root>,
    campaigns: Vec<DropCampaign>,
    progress: HashMap<String, DropCampaignProgress>,
    loading: bool,
    error: Option<String>,
    ended: bool,
    epoch: u64,
    claiming: HashSet<String>,
    notice: Option<(String, bool)>,
    /// `campaigns` indices: active soonest-ending first, ended latest first.
    active_ix: Vec<usize>,
    ended_ix: Vec<usize>,
    /// Bumped per load; keys the list's fade-in.
    generation: u64,
    /// Shown as a rewards hub tab: no title of its own.
    pub embedded: bool,
}

/// The last fetch, kept when the page closes (a few KB) so reopening shows it at once and refreshes it
/// quietly past [`FRESH`]. Dropped when the account changes.
struct Cached {
    epoch: u64,
    at: Instant,
    campaigns: Vec<DropCampaign>,
    progress: HashMap<String, DropCampaignProgress>,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

/// How long a fetch is shown without asking again.
const FRESH: Duration = Duration::from_secs(120);

impl DropsPage {
    pub fn new(root: WeakEntity<Root>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = DropsPage {
            root,
            campaigns: Vec::new(),
            progress: HashMap::new(),
            loading: false,
            error: None,
            ended: false,
            epoch: session::epoch(),
            claiming: HashSet::new(),
            notice: None,
            active_ix: Vec::new(),
            ended_ix: Vec::new(),
            generation: 0,
            embedded: false,
        };
        let fresh = match CACHE
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.epoch == page.epoch)
        {
            Some(cached) => {
                page.campaigns = cached.campaigns.clone();
                page.progress = cached.progress.clone();
                page.sort();
                cached.at.elapsed() < FRESH
            }
            None => false,
        };
        if !fresh {
            page.load(cx);
        }
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.epoch = session::epoch();
        let epoch = self.epoch;
        let signed_in = session::signed_in();
        let fetch = rt::spawn(async move {
            let api = rt::api();
            let campaigns = api.drop_campaigns().await;
            let progress = if signed_in {
                Some(api.drop_progress().await)
            } else {
                None
            };
            (campaigns, progress)
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                if page.epoch != epoch {
                    return;
                }
                page.loading = false;
                match result {
                    Some((Ok(campaigns), progress)) => {
                        page.error = None;
                        // Fade in only when the list first comes or changes, not on an identical refetch.
                        if campaigns != page.campaigns {
                            page.campaigns = campaigns;
                            page.sort();
                            page.generation += 1;
                        }
                        page.progress = match progress {
                            Some(Ok(list)) => list.into_iter().map(|p| (p.id.clone(), p)).collect(),
                            Some(Err(e)) => {
                                log::warn!("drops progress: {e}");
                                HashMap::new()
                            }
                            None => HashMap::new(),
                        };
                        *CACHE.lock().unwrap() = Some(Cached {
                            epoch,
                            at: Instant::now(),
                            campaigns: page.campaigns.clone(),
                            progress: page.progress.clone(),
                        });
                    }
                    // With a list already shown, it stays and the failure is a note above it.
                    Some((Err(e), _)) if !page.campaigns.is_empty() => {
                        page.notice = Some((tf("drops_load_failed", &[&e]).to_string(), true))
                    }
                    Some((Err(e), _)) => {
                        page.error = Some(tf("drops_load_failed", &[&e]).to_string())
                    }
                    None => page.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sort(&mut self) {
        let ends = |c: &DropCampaign| secs_until(c.ends_at.as_deref());
        let (mut active, mut ended): (Vec<usize>, Vec<usize>) =
            (0..self.campaigns.len()).partition(|i| self.campaigns[*i].is_active());
        active.sort_by_key(|i| ends(&self.campaigns[*i]).unwrap_or(i64::MAX));
        ended.sort_by_key(|i| std::cmp::Reverse(ends(&self.campaigns[*i]).unwrap_or(i64::MIN)));
        self.active_ix = active;
        self.ended_ix = ended;
    }

    fn claim(&mut self, campaign_id: String, reward_id: String, cx: &mut Context<Self>) {
        if !self.claiming.insert(reward_id.clone()) {
            return;
        }
        self.notice = None;
        cx.notify();
        let work = rt::spawn({
            let (c, r) = (campaign_id.clone(), reward_id.clone());
            async move { rt::api().claim_drop_reward(&c, &r).await }
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |page, cx| {
                page.claiming.remove(&reward_id);
                match result {
                    Some(Ok(())) => {
                        page.notice = Some((t("drops_claim_success").to_string(), false));
                        if let Some(r) = page
                            .progress
                            .get_mut(&campaign_id)
                            .and_then(|p| p.rewards.iter_mut().find(|r| r.id == reward_id))
                        {
                            r.claimed = Some(true);
                        }
                        page.load(cx);
                    }
                    Some(Err(e)) => {
                        page.notice = Some((format!("{}: {e}", t("drops_claim_error")), true))
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn campaign(&self, c: &DropCampaign, cx: &mut Context<Self>) -> AnyElement {
        let progress = self.progress.get(&c.id);
        let signed_in = session::signed_in();
        let category = c.category.clone().unwrap_or_default();
        let mut picture = div()
            .w(px(72.))
            .h(px(96.))
            .flex_none()
            .rounded(px(theme::R_CARD))
            .overflow_hidden()
            .bg(theme::alpha(0x000000, 0.25))
            .border_1()
            .border_color(theme::edge_strong());
        match category.image_url.as_deref() {
            Some(u) => match crate::ui::images::get(u, cx) {
                Some(image) => {
                    picture = picture.child(
                        img(image)
                            .size_full()
                            .rounded(px(theme::R_CARD - 1.))
                            .object_fit(ObjectFit::Cover),
                    )
                }
                None => {
                    picture = picture.child(ui::skeleton(
                        SharedString::from(format!("drop-art-{}", c.id)),
                        relative(1.),
                        relative(1.),
                        theme::R_CARD - 1.,
                    ))
                }
            },
            None => {
                picture = picture
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::icon("gamepad-2", 28.).text_color(theme::dim()))
            }
        }
        let time_pill = match secs_until(c.starts_at.as_deref()).filter(|s| *s > 0) {
            Some(s) => widgets::pill(
                Some("calendar-clock"),
                tf("drops_starts_in", &[&fmt_span(s)]),
                theme::info(),
                gpui::rgba(0x3aa0ff1f),
            ),
            None => match secs_until(c.ends_at.as_deref()) {
                Some(s) if s > 0 && !self.ended => {
                    widgets::accent_pill(Some("clock"), tf("drops_ends_in", &[&fmt_span(s)]))
                }
                _ => widgets::soft_pill(
                    Some("calendar"),
                    tf("drops_ended_on", &[&day_of(c.ends_at.as_deref())]),
                ),
            },
        };
        let org = c
            .organization
            .as_ref()
            .and_then(|o| o.name.clone())
            .filter(|o| !o.is_empty() && Some(o) != category.name.as_ref());
        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme::S3))
            .child(time_pill)
            .when_some(org, |d, org| d.child(meta_item("building-2", org)))
            .when_some(category.name.clone(), |d, name| {
                d.child(meta_item("gamepad-2", name))
            });

        let mut actions = div().flex().flex_wrap().gap(px(theme::S2));
        if let Some(slug) = category.slug.clone().filter(|s| !s.is_empty()) {
            let root = self.root.clone();
            actions = actions.child(
                widgets::button_icon(
                    SharedString::from(format!("drop-cat-{}", c.id)),
                    Some("tv-minimal-play"),
                    t("drops_watch_category"),
                )
                .on_click(move |_, _, cx| go(&root, Route::Category { slug: slug.clone() }, cx)),
            );
        }
        if let Some(url) = c.connect_url.clone().filter(|u| !u.is_empty()) {
            actions = actions.child(
                widgets::button_icon(
                    SharedString::from(format!("drop-connect-{}", c.id)),
                    Some("link-2"),
                    t("drops_connect_account"),
                )
                .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx)),
            );
        }
        if let Some(url) = c.url.clone().filter(|u| !u.is_empty()) {
            actions = actions.child(
                widgets::ghost_button(
                    SharedString::from(format!("drop-details-{}", c.id)),
                    Some("external-link"),
                    t("drops_details"),
                )
                .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx)),
            );
        }

        let mut details: Vec<AnyElement> = vec![
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    c.name
                        .clone()
                        .unwrap_or_else(|| t("drops_title").to_string()),
                )
                .into_any_element(),
            meta.into_any_element(),
        ];
        // Rule 1 is "watch to redeem" (translated, as on Android); others show Kick's own name.
        let rule = c.rule.as_ref().and_then(|r| {
            if r.id == Some(1) {
                Some(t("drops_rule_watch").to_string())
            } else {
                r.name.clone()
            }
        });
        if let Some(rule) = rule.filter(|r| !r.trim().is_empty()) {
            details.push(
                widgets::icon_text("info", 12., theme::dim(), rule)
                    .text_xs()
                    .text_color(theme::dim())
                    .into_any_element(),
            );
        }
        if let Some(units) = progress
            .and_then(|p| p.progress_units)
            .filter(|_| signed_in)
        {
            details.push(
                widgets::icon_text(
                    "eye",
                    13.,
                    theme::accent(),
                    tf("drops_you_watched", &[&fmt_minutes(units)]),
                )
                .text_xs()
                .text_color(theme::accent())
                .into_any_element(),
            );
        }
        details.push(div().pt(px(4.)).child(actions).into_any_element());
        let mut parts: Vec<AnyElement> = vec![
            widgets::media_row(
                picture,
                72.,
                96.,
                theme::S4,
                widgets::stack(theme::S2, details),
            )
            .into_any_element(),
        ];
        let card = theme::glass_card_r(theme::R_PANEL).p(px(theme::S4 + 4.));

        if !c.channels.is_empty() {
            let mut row = div().flex().flex_wrap().items_center().gap(px(6.)).child(
                div()
                    .pr(px(4.))
                    .child(widgets::caps_label(t("drops_channels"))),
            );
            for ch in c.channels.iter().take(8) {
                let Some(slug) = ch.slug.clone() else {
                    continue;
                };
                let user = ch.user.clone().unwrap_or_default();
                let root = self.root.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(format!("drop-ch-{}-{slug}", c.id)))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(28.))
                        .pl(px(3.))
                        .pr(px(10.))
                        .rounded_full()
                        .bg(theme::glass_fill())
                        .border_1()
                        .border_color(theme::edge())
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(theme::glass_fill_hover())
                                .border_color(theme::edge_strong())
                        })
                        .active(|s| s.bg(theme::pressed()))
                        .on_click(move |_, _, cx| {
                            go(&root, Route::Channel { slug: slug.clone() }, cx)
                        })
                        .child(widgets::avatar(
                            &crate::ui::images::avatar_or_default(
                                user.profile_picture.as_deref().unwrap_or(""),
                                user.username.as_deref().unwrap_or_default(),
                            ),
                            22.,
                            cx,
                        ))
                        .child(
                            div().text_xs().font_weight(FontWeight::MEDIUM).child(
                                user.username
                                    .clone()
                                    .or(ch.slug.clone())
                                    .unwrap_or_default(),
                            ),
                        ),
                );
            }
            if c.channels.len() > 8 {
                row = row.child(widgets::soft_pill(
                    None,
                    tf("drops_more_channels", &[&(c.channels.len() - 8)]),
                ));
            }
            parts.push(row.into_any_element());
        }

        let mut rewards = div().flex().flex_wrap().gap(px(theme::S3));
        for r in &c.rewards {
            let state = progress.and_then(|p| p.rewards.iter().find(|x| x.id == r.id));
            let fraction = state.and_then(|s| s.progress).unwrap_or(0.) as f32;
            let claimed = state.and_then(|s| s.claimed).unwrap_or(false);
            let mut picture = div()
                .flex()
                .items_center()
                .justify_center()
                .w_full()
                .h(px(112.))
                .rounded(px(theme::R_CARD))
                .overflow_hidden()
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(theme::alpha(0x000000, 0.3), 0.),
                    gpui::linear_color_stop(theme::alpha(0x000000, 0.14), 1.),
                ));
            match r.image_url.as_deref().and_then(drop_reward_image_url) {
                Some(u) => match crate::ui::images::get(&u, cx) {
                    Some(image) => {
                        picture =
                            picture.child(img(image).size(px(96.)).object_fit(ObjectFit::Contain))
                    }
                    None => {
                        picture = picture.child(ui::skeleton(
                            SharedString::from(format!("drop-rw-{}", r.id)),
                            px(96.),
                            px(96.),
                            theme::R_SM,
                        ))
                    }
                },
                None => picture = picture.child(ui::icon("gift", 32.).text_color(theme::dim())),
            }
            if claimed {
                picture = picture.relative().child(
                    div().absolute().top(px(6.)).right(px(6.)).child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(22.))
                            .rounded_full()
                            .bg(theme::accent_fill())
                            .shadow(theme::accent_glow())
                            .child(ui::icon("check", 14.).text_color(theme::on_accent())),
                    ),
                );
            }
            let mut tile = crate::account::rewards::tile(theme::R_CARD + 2.)
                .flex()
                .flex_col()
                .gap(px(7.))
                .w(px(168.))
                .p(px(theme::S2))
                .when(claimed, |d| {
                    d.border_color(theme::alpha(theme::accent_hex(), 0.35)).bg(
                        gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.12), 0.),
                            gpui::linear_color_stop(theme::sheen(0.025), 1.),
                        ),
                    )
                })
                .child(theme::rim(theme::R_CARD + 2.))
                .child(picture)
                .child(
                    div()
                        .h(px(36.))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(18.))
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(r.name.clone().unwrap_or_default()),
                )
                .child(meta_item(
                    "clock",
                    tf(
                        "drops_watch_time",
                        &[&fmt_minutes(r.required_units.unwrap_or(0))],
                    ),
                ));
            if signed_in && !self.ended && !claimed {
                tile = tile.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .child(crate::account::rewards::accent_bar(fraction, 5.)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::FONT_MONO)
                                .text_color(theme::dim())
                                .child(format!("{:.0}%", fraction.clamp(0., 1.) * 100.)),
                        ),
                );
            }
            tile = if claimed {
                tile.child(widgets::accent_pill(
                    Some("circle-check"),
                    t("drops_reward_claimed"),
                ))
            } else if signed_in && fraction >= 1. && !self.ended {
                let (cid, rid) = (c.id.clone(), r.id.clone());
                let id = SharedString::from(format!("drop-claim-{}", r.id));
                if self.claiming.contains(&r.id) {
                    tile.child(
                        widgets::busy_button(id, t("daily_reward_claiming_button"))
                            .w_full()
                            .h(px(30.)),
                    )
                } else {
                    tile.child(
                        widgets::primary_button_icon(id, Some("gift"), t("drops_claim"))
                            .w_full()
                            .h(px(30.))
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                page.claim(cid.clone(), rid.clone(), cx)
                            })),
                    )
                }
            } else {
                tile
            };
            rewards = rewards.child(tile);
        }
        parts.push(rewards.into_any_element());
        card.child(widgets::stack(theme::S4, parts))
            .into_any_element()
    }
}

fn meta_item(icon: &str, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .text_xs()
        .text_color(theme::muted())
        .child(ui::icon(icon, 13.).text_color(theme::dim()))
        .child(text.into())
}

fn skeleton_campaign(i: usize) -> Div {
    let id = |s: &str| SharedString::from(format!("drop-sk-{i}-{s}"));
    theme::glass_card_r(theme::R_PANEL)
        .flex()
        .flex_col()
        .gap(px(theme::S4))
        .p(px(theme::S4 + 4.))
        .child(
            div()
                .flex()
                .gap(px(theme::S4))
                .child(ui::skeleton(id("art"), px(72.), px(96.), theme::R_MD))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(10.))
                        .child(ui::skeleton(id("title"), relative(0.45), px(18.), 4.))
                        .child(
                            div()
                                .flex()
                                .gap(px(theme::S2))
                                .child(ui::skeleton(id("p1"), px(110.), px(22.), 11.))
                                .child(ui::skeleton(id("p2"), px(90.), px(22.), 11.)),
                        )
                        .child(ui::skeleton(id("rule"), relative(0.3), px(10.), 4.))
                        .child(
                            div()
                                .flex()
                                .gap(px(theme::S2))
                                .child(ui::skeleton(id("b1"), px(150.), px(34.), 17.))
                                .child(ui::skeleton(id("b2"), px(120.), px(34.), 17.)),
                        ),
                ),
        )
        .child(
            div().flex().gap(px(theme::S3)).children((0..4).map(|n| {
                ui::skeleton(id(&format!("rw{n}")), px(168.), px(196.), theme::R_MD + 2.)
            })),
        )
}

impl Render for DropsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.epoch != session::epoch() && !self.loading {
            self.load(cx);
        }
        let shown = if self.ended {
            &self.ended_ix
        } else {
            &self.active_ix
        };
        // The first campaign's game art, blurred, behind the page.
        let art = shown
            .first()
            .and_then(|&i| self.campaigns[i].category.as_ref())
            .and_then(|c| c.image_url.clone());
        crate::ui::backdrop::set_image(art.as_deref(), cx);
        let (n_active, n_ended) = (self.active_ix.len(), self.ended_ix.len());
        let refresh: AnyElement = if self.loading {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .child(ui::spinner("drops-refresh-spin", 18.))
                .into_any_element()
        } else {
            widgets::icon_button("drops-refresh", "refresh-cw", t("refresh"))
                .on_click(cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)))
                .into_any_element()
        };
        let mut page: Div = div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .p(px(theme::S6 + 4.))
            .max_w(px(1200.))
            .when(self.embedded, |d| d.pt(px(theme::S3)));
        // In the hub the refresh sits at the end of the tabs row instead.
        let mut refresh = Some(refresh);
        if !self.embedded {
            page = page.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::S4))
                    .child(div().flex_1().min_w_0().child(crate::pages::settings::page_head(
                        "gift",
                        t("drops_title"),
                        Some(t("drops_page_description")),
                    )))
                    .children(refresh.take()),
            );
        }
        if !session::signed_in() {
            let root = self.root.clone();
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .relative()
                    .p(px(theme::S3))
                    .pl(px(theme::S4))
                    .rounded(px(theme::R_PANEL))
                    .bg(gpui::linear_gradient(
                        100.,
                        gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.16), 0.),
                        gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.04), 1.),
                    ))
                    .border_1()
                    .border_color(theme::alpha(theme::accent_hex(), 0.28))
                    .child(theme::rim(theme::R_PANEL))
                    .child(ui::icon("user", 18.).text_color(theme::accent()))
                    .child(div().flex_1().text_sm().child(t("drops_sign_in_hint")))
                    .child(
                        widgets::primary_button_icon("drops-sign-in", Some("log-in"), t("sign_in"))
                            .on_click(move |_, _, cx| go(&root, Route::Login, cx)),
                    ),
            );
        }
        page = page.child(
            div()
                .flex()
                .gap(px(theme::S2))
                .child(
                    widgets::chip_icon(
                        "drops-tab-active",
                        Some("zap"),
                        format!("{} · {n_active}", t("drops_tab_active")),
                        !self.ended,
                    )
                    .on_click(cx.listener(|p, _: &ClickEvent, _, cx| {
                        p.ended = false;
                        cx.notify();
                    })),
                )
                .child(
                    widgets::chip_icon(
                        "drops-tab-ended",
                        Some("history"),
                        format!("{} · {n_ended}", t("drops_tab_ended")),
                        self.ended,
                    )
                    .on_click(cx.listener(|p, _: &ClickEvent, _, cx| {
                        p.ended = true;
                        cx.notify();
                    })),
                )
                .when_some(refresh, |d, r| d.child(div().flex_1()).child(r)),
        );
        if let Some((text, error)) = &self.notice {
            page = page.child(if *error {
                widgets::error_note(text.clone())
            } else {
                widgets::notice("circle-check", theme::accent(), text.clone())
            });
        }
        if let Some(e) = &self.error {
            let limited = crate::ui::kit::rate_limited(e);
            page = page.child(widgets::state(
                if limited {
                    "hourglass"
                } else {
                    "triangle-alert"
                },
                theme::warning(),
                if limited {
                    t("follow_rate_limited").to_string()
                } else {
                    e.clone()
                },
                None,
                Some(
                    widgets::button_icon("drops-retry", Some("refresh-cw"), t("retry"))
                        .on_click(cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)))
                        .into_any_element(),
                ),
            ));
        } else if self.loading && self.campaigns.is_empty() {
            page = page.children((0..3).map(skeleton_campaign));
        } else if shown.is_empty() {
            page = page.child(widgets::state(
                if self.ended { "history" } else { "gift" },
                theme::muted(),
                if self.ended {
                    t("drops_empty_ended")
                } else {
                    t("drops_empty")
                },
                None,
                None,
            ));
        } else {
            let cards: Vec<AnyElement> = shown
                .iter()
                .map(|&i| self.campaign(&self.campaigns[i], cx))
                .collect();
            page = page.child(widgets::fade_in_col(
                SharedString::from(format!("drops-list-{}-{}", self.ended, self.generation)),
                div().flex().flex_col().gap(px(theme::S4)).children(cards),
            ));
        }
        div()
            .id("drops-page")
            .size_full()
            .overflow_y_scroll()
            .child(page)
    }
}
