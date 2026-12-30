//! The top bar's account popup (Android's `layout_account_popup`): profile, level, watch time and streak,
//! saved accounts and sign-out, plus the daily reward button beside it.

use crate::account::accounts;
use crate::system::i18n::{minutes_short, t, tf};
use crate::root::{Root, Route, go};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, App, Corner, Div, FontWeight, IntoElement, ObjectFit, ParentElement, SharedString,
    Styled, WeakEntity, Window, div, img, prelude::*, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::popover::Popover;
use kciktv_core::api_gamification::UserLevel;
use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

const LEVEL_REFRESH: Duration = Duration::from_secs(90);

#[derive(Default)]
struct LevelCache {
    epoch: Option<u64>,
    fetched_at: Option<Instant>,
    loading: bool,
    level: Option<UserLevel>,
    streak: Option<i64>,
    error: Option<String>,
}

static LEVEL: LazyLock<RwLock<LevelCache>> = LazyLock::new(Default::default);

static COMPACT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The top bar is short of room: the account button shows only the picture.
pub fn set_compact(compact: bool) {
    COMPACT.store(compact, std::sync::atomic::Ordering::Relaxed);
}

/// The signed-in user's level, once the menu has loaded it.
pub fn my_level() -> Option<i64> {
    LEVEL.read().unwrap().level.as_ref().map(|l| l.level)
}

/// Refetches the level on the next look (after a claim).
pub fn invalidate_level() {
    LEVEL.write().unwrap().fetched_at = None;
}

/// Fetches the level and streak when the popup opens and they are stale.
fn refresh_level(cx: &mut App) {
    if !session::signed_in() {
        return;
    }
    let epoch = session::epoch();
    {
        let mut c = LEVEL.write().unwrap();
        if c.epoch != Some(epoch) {
            *c = LevelCache::default();
        } else if c.loading || c.fetched_at.is_some_and(|t| t.elapsed() < LEVEL_REFRESH) {
            return;
        }
        c.epoch = Some(epoch);
        c.loading = true;
    }
    let user_id = session::user().map(|u| u.id).unwrap_or(0);
    let fetch = rt::spawn(async move {
        let api = rt::api();
        let level = api.user_level().await;
        let id = if user_id != 0 {
            user_id
        } else {
            level.as_ref().map(|l| l.user_id).unwrap_or(0)
        };
        let streak = if id != 0 {
            api.user_streak(id).await.ok()
        } else {
            None
        };
        (level, streak)
    });
    cx.spawn(async move |cx| {
        let result = fetch.await;
        {
            let mut c = LEVEL.write().unwrap();
            if c.epoch != Some(epoch) {
                return;
            }
            c.loading = false;
            c.fetched_at = Some(Instant::now());
            if let Some((level, streak)) = result {
                match level {
                    Ok(l) => {
                        c.level = Some(l);
                        c.error = None;
                    }
                    Err(e) => {
                        log::warn!("the account level could not be loaded: {e}");
                        c.error = Some(e.to_string());
                    }
                }
                c.streak = streak.or(c.streak);
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

pub(crate) fn level_card(cx: &mut App) -> AnyElement {
    refresh_level(cx);
    let c = LEVEL.read().unwrap();
    let (level, error) = (c.level.clone(), c.error.clone());
    let waiting = c.loading || (c.error.is_none() && c.fetched_at.is_none());
    drop(c);
    let card = crate::account::rewards::tile(theme::R_CARD + 2.)
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(theme::S3 + 2.))
        .bg(gpui::linear_gradient(
            160.,
            gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.10), 0.),
            gpui::linear_color_stop(theme::sheen(0.025), 1.),
        ))
        .border_color(theme::ink(0.06))
        .child(theme::rim(theme::R_CARD + 2.));
    let Some(l) = level else {
        if waiting {
            return card
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S3))
                        .child(ui::skeleton("lvl-sk-badge", px(36.), px(36.), theme::R_SM))
                        .child(div().flex_1().child(ui::skeleton_lines("lvl-sk", 2, 10.))),
                )
                .child(ui::skeleton("lvl-sk-bar", gpui::relative(1.), px(8.), 4.))
                .child(div().flex().gap(px(6.)).children((0..3).map(|i| {
                    ui::skeleton(
                        gpui::ElementId::NamedInteger("lvl-sk-stat".into(), i),
                        gpui::relative(0.33),
                        px(46.),
                        theme::R_SM + 2.,
                    )
                })))
                .into_any_element();
        }
        let text = match error {
            Some(e) => tf("account_level_unavailable_error", &[&e]),
            None => t("account_level_unavailable"),
        };
        return card
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .text_sm()
                    .text_color(theme::muted())
                    .child(ui::icon("circle-alert", 16.).text_color(theme::warning()))
                    .child(div().flex_1().min_w_0().child(text)),
            )
            .into_any_element();
    };
    let badge_url = l
        .badge
        .as_ref()
        .and_then(|b| b.image_url.clone())
        .unwrap_or_default();
    let badge: AnyElement = match crate::ui::images::still(&badge_url, 36., cx) {
        Some(image) => img(image)
            .size(px(36.))
            .flex_none()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => widgets::icon_tile("trophy", 36., theme::accent()).into_any_element(),
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .child(badge)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .child(tf("level_format", &[&l.level])),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::dim())
                        .font_family(theme::FONT_MONO)
                        .child(tf(
                            "account_xp_progress",
                            &[&l.progress_xp, &(l.progress_xp + l.xp_to_next_level)],
                        )),
                ),
        )
        .child(widgets::accent_pill(
            None,
            format!("{}%", (l.progress() * 100.).round() as i64),
        ));
    let stat = |icon: &str, value: SharedString, label: SharedString| {
        crate::account::rewards::tile(theme::R_SM + 2.)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(3.))
            .px(px(9.))
            .py(px(8.))
            .bg(theme::alpha(0x000000, 0.18))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(value),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .child(ui::icon(icon, 12.).text_color(theme::accent()))
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme::dim())
                            .truncate()
                            .child(label),
                    ),
            )
    };
    let stats = div()
        .flex()
        .gap(px(6.))
        .child(stat(
            "clock",
            minutes_short(l.watched_minutes()),
            t("account_stat_watched"),
        ))
        .child(stat(
            "trending-up",
            minutes_short(l.minutes_to_next_level()),
            tf("account_stat_next_level", &[&(l.level + 1)]),
        ));
    card.child(head)
        .child(crate::account::rewards::accent_bar(l.progress(), 8.))
        .child(stats)
        .into_any_element()
}

fn item(
    id: impl Into<SharedString>,
    icon: &'static str,
    label: impl Into<SharedString>,
    danger: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id: SharedString = id.into();
    let group: SharedString = format!("{id}-g").into();
    let tint = if danger {
        theme::danger()
    } else {
        theme::muted()
    };
    div()
        .id(gpui::ElementId::Name(id))
        .group(group.clone())
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(36.))
        .px(px(10.))
        .rounded(px(10.))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .text_color(if danger {
            theme::danger()
        } else {
            theme::text()
        })
        .hover(move |s| {
            s.bg(if danger {
                gpui::rgba(0xff5a5c1f).into()
            } else {
                theme::hover()
            })
        })
        .active(|s| s.bg(theme::pressed()))
        .child(
            ui::icon(icon, 16.)
                .text_color(tint)
                .group_hover(group, move |s| {
                    s.text_color(if danger {
                        theme::danger()
                    } else {
                        theme::text()
                    })
                }),
        )
        .child(label.into())
        .on_click(move |_, window, cx| on_click(window, cx))
}

fn separator() -> Div {
    div().my(px(6.)).child(widgets::divider())
}

/// "Sign in" (daily reward hidden), or the reward button and the account popup.
pub fn account_button(root: WeakEntity<Root>, cx: &mut App) -> AnyElement {
    let banner = crate::system::updater::banner(root.clone(), cx);
    if !session::signed_in() {
        let sign_in_root = root.clone();
        return div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .children(banner)
            .child(
                widgets::primary_button_icon("account", Some("user"), t("sign_in"))
                    .on_click(move |_, _, cx| go(&sign_in_root, Route::Login, cx)),
            )
            .into_any_element();
    }
    let user = session::user();
    let name = user
        .as_ref()
        .map(|u| u.username.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| t("account").to_string());
    let avatar = user.as_ref().map(|u| u.picture()).unwrap_or_default();
    let trigger = Button::new("account-button").ghost().child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(widgets::avatar(&avatar, 28., cx))
            .when(!COMPACT.load(std::sync::atomic::Ordering::Relaxed), |d| {
                d.child(
                    div()
                        .max_w(px(140.))
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
            })
            .child(ui::icon("chevron-down", 14.).text_color(theme::muted())),
    );
    let menu_root = root.clone();
    let popover = Popover::new("account-menu")
        .appearance(false)
        .anchor(Corner::TopRight)
        .trigger(trigger)
        .content(move |_, window, cx| {
            let popover = cx.entity();
            let root = menu_root.clone();
            let close = move |window: &mut Window, cx: &mut App| {
                popover.update(cx, |p, cx| p.dismiss(window, cx))
            };
            // No taller than the room under the title bar: on a short window the menu scrolls inside.
            let room = (f32::from(window.viewport_size().height) - crate::ui::titlebar::HEIGHT - 16.)
                .max(160.);
            widgets::pop_in(
                "account-menu-anim",
                theme::menu_pane()
                    .relative()
                    .flex()
                    .flex_col()
                    .max_h(px(room))
                    .overflow_hidden()
                    .child(theme::rim(theme::R_FLOAT))
                    .child(
                        div()
                            .id("account-menu-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(theme::S2 + 2.))
                            .child(menu(root, close, cx)),
                    ),
            )
        });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .children(banner)
        .child(crate::account::rewards::button(root, cx))
        .child(popover)
        .into_any_element()
}

fn menu(
    root: WeakEntity<Root>,
    close: impl Fn(&mut Window, &mut App) + Clone + 'static,
    cx: &mut App,
) -> Div {
    let user = session::user().unwrap_or_default();
    let name = if user.username.is_empty() {
        t("account").to_string()
    } else {
        user.username.clone()
    };
    let nav = |id: &'static str, icon: &'static str, label: SharedString, route: Route| {
        let (root, close) = (root.clone(), close.clone());
        item(id, icon, label, false, move |window, cx| {
            close(window, cx);
            go(&root, route.clone(), cx);
        })
    };

    // The user's profile theme behind their name, like Kick's menu.
    let skin = crate::account::skins::user_skin(user.id, cx);
    // No theme: the level's pattern, like Kick's menu.
    let backdrop: Option<AnyElement> = match skin {
        Some(url) => Some(crate::account::skins::shaded_backdrop(url, theme::R_CARD).into_any_element()),
        None => crate::account::skins::my_tier()
            .and_then(|t| crate::account::skins::tier_backdrop(&t, theme::R_CARD, None, cx)),
    };
    let skin = backdrop.is_some().then_some(());
    let themes = {
        let close = close.clone();
        widgets::icon_button("menu-skins-edit", "palette", t("skins_title"))
            .bg(theme::alpha(0x000000, 0.45))
            .on_click(move |_, window, cx| {
                close(window, cx);
                crate::account::skins::open(cx);
            })
    };
    // The avatar and name lead to the user's own channel (no separate "My channel" item).
    let channel = (!user.slug.is_empty()).then(|| Route::Channel {
        slug: user.slug.clone(),
    });
    let profile = div()
        .id("menu-profile")
        .group("menu-profile")
        .relative()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(theme::S3))
        .child(widgets::avatar_ring(&user.picture(), 46., true, cx))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .when(channel.is_some(), |d| {
                            d.group_hover("menu-profile", |s| s.text_color(theme::accent()))
                        })
                        .child(name),
                )
                .when(!user.slug.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme::dim())
                            .truncate()
                            .child(format!("kick.com/{}", user.slug)),
                    )
                }),
        )
        .when_some(channel, |d, route| {
            let (root, close) = (root.clone(), close.clone());
            d.cursor_pointer().on_click(move |_, window, cx| {
                close(window, cx);
                go(&root, route.clone(), cx);
            })
        });
    let mut m = div()
        .flex()
        .flex_col()
        .w(px(344.))
        .gap(px(2.))
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .px(px(if skin.is_some() { 12. } else { 6. }))
                .pt(px(if skin.is_some() { 12. } else { 4. }))
                .pb(px(theme::S3))
                .mb(px(if skin.is_some() { 6. } else { 0. }))
                .rounded(px(theme::R_CARD))
                .when_some(backdrop, |d, back| {
                    d.child(back)
                        .child(div().absolute().inset_0().rounded(px(theme::R_CARD)).bg(
                            gpui::linear_gradient(
                                90.,
                                gpui::linear_color_stop(theme::alpha(0x000000, 0.78), 0.),
                                gpui::linear_color_stop(theme::alpha(0x000000, 0.35), 1.),
                            ),
                        ))
                })
                .child(profile)
                .child(themes),
        )
        .child(level_card(cx))
        .children(crate::account::streak::card(cx).map(|c| div().mt(px(6.)).child(c)))
        .child(separator());
    // Only what isn't a click away already: rewards, inventory, drops and Following are in the top bar, and
    // profile themes open from the palette by the name above.
    m = m
        .child(nav(
            "menu-settings",
            "settings",
            t("settings"),
            Route::Settings,
        ))
        .child({
            // Approving a TV's sign-in lives in Settings › Account.
            let (root, close) = (root.clone(), close.clone());
            item(
                "menu-tv-approve",
                "qr-code",
                t("tv_qr_login"),
                false,
                move |window, cx| {
                    close(window, cx);
                    crate::pages::settings::open_account(&root, cx);
                },
            )
        })
        .child(nav("menu-about", "info", t("about_title"), Route::About))
        .child(separator())
        .child(
            div()
                .px(px(10.))
                .pt(px(2.))
                .pb(px(4.))
                .child(widgets::caps_label(t("switch_account"))),
        );

    let active = session::token();
    for (i, account) in accounts::list().into_iter().enumerate() {
        let is_active = active.as_deref() == Some(account.token.as_str());
        let id = account.user.id;
        let label = if account.user.username.is_empty() {
            tf("account_number", &[&(i + 1)]).to_string()
        } else {
            account.user.username.clone()
        };
        let switch_close = close.clone();
        let remove_close = close.clone();
        let group: SharedString = format!("menu-account-g{i}").into();
        m = m.child(
            div()
                .id(SharedString::from(format!("menu-account-{i}")))
                .group(group.clone())
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(40.))
                .pl(px(8.))
                .pr(px(4.))
                .rounded(px(10.))
                .border_1()
                .map(|d| {
                    if is_active {
                        d.bg(theme::selected_fill()).border_color(theme::ink(0.06))
                    } else {
                        d.border_color(gpui::transparent_black())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .active(|s| s.bg(theme::pressed()))
                    }
                })
                .on_click(move |_, window, cx| {
                    if !is_active {
                        switch_close(window, cx);
                        accounts::switch_to(id, cx);
                    }
                })
                .child(widgets::avatar(&account.user.picture(), 26., cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .when(is_active, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(label),
                )
                .when(is_active, |d| {
                    d.child(widgets::accent_pill(Some("check"), t("account_active")))
                })
                .child(
                    div()
                        .id(SharedString::from(format!("menu-account-remove-{i}")))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(28.))
                        .rounded(px(theme::R_SM))
                        .opacity(0.)
                        .group_hover(group, |s| s.opacity(1.))
                        .cursor_pointer()
                        .hover(|s| s.bg(gpui::rgba(0xff4d4f1f)))
                        .child(ui::icon("trash-2", 14.).text_color(theme::muted()))
                        .tooltip(|window, cx| {
                            gpui_component::tooltip::Tooltip::new(t("account_remove"))
                                .build(window, cx)
                        })
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            remove_close(window, cx);
                            accounts::remove(id, cx);
                        }),
                ),
        );
    }
    let (add_root, add_close) = (root.clone(), close.clone());
    m.child(item(
        "menu-add-account",
        "user-plus",
        t("add_account"),
        false,
        move |window, cx| {
            add_close(window, cx);
            go(&add_root, Route::Login, cx);
        },
    ))
    .child(separator())
    .child(item(
        "menu-sign-out",
        "log-out",
        t("logout"),
        true,
        move |window, cx| {
            close(window, cx);
            crate::pages::login::sign_out(cx);
        },
    ))
}
