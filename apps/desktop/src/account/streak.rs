//! The daily reward streak as Kick's account menu shows it: the days around today, its length, recharges,
//! and saving a broken streak. From web.kick.com `api/v1/gamification/streak*`.

use crate::system::i18n::{t, tf};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, App, FontWeight, IntoElement, ObjectFit, ParentElement, SharedString, Styled, div,
    img, prelude::*, px,
};
use kciktv_core::api_profile::{StreakCell, StreakDetails};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Days shown, as in Kick's menu.
const WINDOW: i32 = 7;
const FRESH: Duration = Duration::from_secs(90);
const ART: &str = "https://static.kick.com/gamification/streaks";

#[derive(Default)]
struct State {
    epoch: Option<u64>,
    fetched_at: Option<Instant>,
    loading: bool,
    details: Option<StreakDetails>,
    /// The "save your streak" dialog.
    open: bool,
    recharging: bool,
    recharge_error: Option<String>,
    /// Just saved: the dialog says so until closed.
    recharged: bool,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

/// Refetches the streak on the next look (after the daily reward was claimed).
pub fn invalidate() {
    STATE.lock().unwrap().fetched_at = None;
}

fn refresh(cx: &mut App) {
    if !session::signed_in() {
        return;
    }
    let epoch = session::epoch();
    {
        let mut s = STATE.lock().unwrap();
        if s.epoch != Some(epoch) {
            *s = State::default();
        } else if s.loading || s.fetched_at.is_some_and(|t| t.elapsed() < FRESH) {
            return;
        }
        s.epoch = Some(epoch);
        s.loading = true;
    }
    let job = rt::spawn(async move { rt::api().self_streak(WINDOW).await });
    cx.spawn(async move |cx| {
        let result = job.await;
        {
            let mut s = STATE.lock().unwrap();
            if s.epoch != Some(epoch) {
                return;
            }
            s.loading = false;
            s.fetched_at = Some(Instant::now());
            match result {
                Some(Ok(d)) => s.details = Some(d),
                Some(Err(e)) => log::warn!("the streak could not be loaded: {e}"),
                None => {}
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// A day's picture (Kick's slanted bar, lit when claimed).
fn cell_art(status: &str) -> Option<String> {
    let name = match status {
        "claimed" => "streak-claimed",
        "recharged" => "streak-recharged",
        "pending" => "streak-current",
        "future" | "missing" => "streak-upcoming",
        _ => return None,
    };
    Some(format!("{ART}/{name}.svg"))
}

/// The days in a row, each over its number, overlapping a little as Kick's do.
pub fn cells(cells: &[StreakCell], cx: &mut App) -> AnyElement {
    let mut row = div().flex().items_start().justify_center();
    let n = cells.len();
    for (i, c) in cells.iter().enumerate() {
        let picture = cell_art(&c.status).and_then(|u| crate::ui::images::get(&u, cx));
        let missing = c.status == "missing";
        let mut bar = div()
            .relative()
            .w(px(48.))
            .h(px(34.))
            .flex()
            .items_center()
            .justify_center();
        if let Some(image) = picture {
            bar = bar.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .when(missing, |i| i.opacity(0.55)),
            );
        }
        if missing {
            bar = bar.child(ui::icon("x", 14.).text_color(theme::danger()));
        }
        let lit = matches!(c.status.as_str(), "claimed" | "recharged" | "pending");
        row = row.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .w(px(48.))
                .flex_none()
                .when(i + 1 < n, |d| d.mr(px(-8.)))
                .child(bar)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .font_family(theme::FONT_MONO)
                        .text_color(if missing {
                            theme::danger().into()
                        } else if lit {
                            theme::text()
                        } else {
                            theme::dim()
                        })
                        .child(SharedString::from(c.streak_number.to_string())),
                ),
        );
    }
    row.into_any_element()
}

/// A small pill: a picture and a number.
fn count_pill(
    art: &str,
    text: String,
    fg: gpui::Hsla,
    bg: gpui::Hsla,
    tip: SharedString,
    id: &'static str,
    cx: &mut App,
) -> AnyElement {
    let mut pill = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .h(px(28.))
        .px(px(9.))
        .rounded(px(theme::R_SM))
        .bg(bg);
    if let Some(image) = crate::ui::images::get(art, cx) {
        pill = pill.child(
            img(image)
                .h(px(16.))
                .w(px(20.))
                .object_fit(ObjectFit::Contain),
        );
    }
    pill.child(
        div()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(fg)
            .child(text),
    )
    .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
    .into_any_element()
}

/// The streak card of the account menu and the rewards hub.
pub fn card(cx: &mut App) -> Option<AnyElement> {
    refresh(cx);
    let (details, waiting) = {
        let s = STATE.lock().unwrap();
        (s.details.clone(), s.loading && s.details.is_none())
    };
    let shell = crate::account::rewards::tile(theme::R_CARD + 2.)
        .flex()
        .flex_col()
        .bg(theme::alpha(0x000000, 0.2))
        .border_color(theme::ink(0.06));
    let Some(d) = details else {
        return waiting.then(|| {
            shell
                .p(px(theme::S3))
                .child(ui::skeleton(
                    "streak-sk",
                    gpui::relative(1.),
                    px(84.),
                    theme::R_SM,
                ))
                .into_any_element()
        });
    };
    let breaking = d.is_breaking();
    let can = d.can_recharge();
    // Broken and nothing to save it with: Kick shows it at 0.
    let days = if breaking && !can {
        0
    } else {
        d.current_streak
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(theme::S3))
        .pt(px(theme::S3))
        .child(
            div()
                .flex_1()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .child(t("streak_title")),
        )
        .child(count_pill(
            &format!("{ART}/streak-claimed.svg"),
            format!("x{days}"),
            gpui::rgb(0x9cf07a).into(),
            theme::alpha(0x53fc18, 0.12).into(),
            tf("account_streak_days", &[&days]),
            "streak-days",
            cx,
        ))
        .child(count_pill(
            &format!("{ART}/recharge-bolt.svg"),
            d.recharge.balance.to_string(),
            gpui::rgb(0x5fd4ff).into(),
            theme::alpha(0x2fb8ff, 0.12).into(),
            tf("streak_recharges", &[&d.recharge.balance]),
            "streak-recharges",
            cx,
        ));
    let footer = div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .px(px(theme::S3))
        .py(px(10.))
        .border_t_1()
        .border_color(theme::edge());
    let footer = if can {
        footer
            .child(ui::icon("triangle-alert", 14.).text_color(theme::warning()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme::muted())
                    .truncate()
                    .child(tf("streak_missed", &[&d.missed_days().unwrap_or(1)])),
            )
            .child(
                widgets::primary_button_icon("streak-recharge", Some("zap"), t("streak_recharge"))
                    .on_click(|_, _, cx| open(cx)),
            )
    } else {
        let (icon, tint, text) = if breaking {
            ("triangle-alert", theme::warning(), t("streak_breaking"))
        } else {
            ("info", theme::dim(), t("streak_keep"))
        };
        footer
            .justify_center()
            .child(ui::icon(icon, 14.).text_color(tint))
            .child(
                div()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme::muted())
                    .truncate()
                    .child(text),
            )
    };
    Some(
        shell
            .child(head)
            .child(
                div()
                    .px(px(theme::S2))
                    .pt(px(theme::S3))
                    .pb(px(theme::S3))
                    .child(cells(&d.cells(WINDOW as usize), cx)),
            )
            .child(footer)
            .into_any_element(),
    )
}

pub fn open(cx: &mut App) {
    {
        let mut s = STATE.lock().unwrap();
        s.open = true;
        s.recharge_error = None;
        s.recharged = false;
    }
    cx.refresh_windows();
}

fn close(cx: &mut App) {
    STATE.lock().unwrap().open = false;
    cx.refresh_windows();
}

fn recharge(cx: &mut App) {
    {
        let mut s = STATE.lock().unwrap();
        if s.recharging {
            return;
        }
        s.recharging = true;
        s.recharge_error = None;
    }
    cx.refresh_windows();
    let job = rt::spawn(async move { rt::api().recharge_streak().await });
    cx.spawn(async move |cx| {
        let result = job.await;
        {
            let mut s = STATE.lock().unwrap();
            s.recharging = false;
            match result {
                Some(Ok(())) => {
                    s.recharged = true;
                    s.fetched_at = None;
                }
                Some(Err(e)) => s.recharge_error = Some(e.to_string()),
                None => s.recharge_error = Some(String::new()),
            }
        }
        let _ = cx.update(|cx| {
            crate::account::account_menu::invalidate_level();
            refresh(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

pub fn dialog(cx: &mut App) -> Option<AnyElement> {
    let (details, recharging, error, recharged) = {
        let s = STATE.lock().unwrap();
        if !s.open {
            return None;
        }
        (
            s.details.clone(),
            s.recharging,
            s.recharge_error.clone(),
            s.recharged,
        )
    };
    let d = details.unwrap_or_default();
    let missed = d.missed_days().unwrap_or(1);
    let bolt = crate::ui::images::get(&format!("{ART}/recharge-bolt.svg"), cx);
    let big = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(theme::S3))
        .children(bolt.map(|b| img(b).h(px(56.)).w(px(42.)).object_fit(ObjectFit::Contain)))
        .child(
            div()
                .text_size(px(56.))
                .font_weight(FontWeight::BOLD)
                .text_color(gpui::rgb(0x5fd4ff))
                .child(SharedString::from(d.recharge.balance.to_string())),
        );
    let text = if recharged {
        t("streak_recharged")
    } else {
        tf("streak_recharge_desc", &[&missed])
    };
    let mut body = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme::S4))
        .child(big)
        .child(
            div()
                .text_center()
                .text_sm()
                .text_color(theme::muted())
                .child(text),
        )
        .child(cells(&d.cells(WINDOW as usize), cx));
    if let Some(top) = d
        .recharge
        .top_percentage_after_recharge
        .filter(|p| p.is_finite() && !recharged)
    {
        body = body.child(widgets::soft_pill(
            Some("trending-up"),
            tf("streak_top", &[&format!("{top:.0}")]),
        ));
    }
    if let Some(e) = error {
        body = body.child(widgets::error_note(tf("streak_recharge_failed", &[&e])));
    }
    let action = if recharged {
        widgets::primary_button("streak-done", t("streak_done"))
            .on_click(|_, _, cx| close(cx))
            .into_any_element()
    } else if recharging {
        widgets::busy_button("streak-save", t("streak_recharge")).into_any_element()
    } else if d.can_recharge() {
        widgets::primary_button_icon("streak-save", Some("zap"), t("streak_recharge"))
            .on_click(|_, _, cx| recharge(cx))
            .into_any_element()
    } else {
        widgets::button("streak-save-off", t("streak_recharge"))
            .opacity(0.5)
            .into_any_element()
    };
    let card = theme::float_pane_r(theme::R_PANEL + 2.)
        .id("streak-card")
        .w(px(400.))
        .max_w_full()
        .flex()
        .flex_col()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(theme::S4))
                .pt(px(theme::S4))
                .pb(px(theme::S2))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(t("streak_recharge_title")),
                )
                .child(
                    widgets::icon_button("streak-close", "x", t("chat_cancel"))
                        .on_click(|_, _, cx| close(cx)),
                ),
        )
        .child(div().px(px(theme::S4)).py(px(theme::S3)).child(body))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(theme::S2))
                .px(px(theme::S4))
                .py(px(theme::S4))
                .border_t_1()
                .border_color(theme::edge())
                .when(!recharged, |d| {
                    d.child(
                        widgets::ghost_button("streak-cancel", None, t("chat_cancel"))
                            .on_click(|_, _, cx| close(cx)),
                    )
                })
                .child(action),
        );
    Some(
        div()
            .id("streak-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme::S6))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| close(cx))
            .child(theme::veil())
            .child(widgets::pop_in("streak-pop", card))
            .into_any_element(),
    )
}
