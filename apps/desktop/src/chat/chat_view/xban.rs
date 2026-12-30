//! Cross-ban (`kciktv_core::crossban`): one user banned in every channel the viewer moderates (the list from
//! [`crate::chat::crossban`]), after a confirm, with a reason naming the origin; each outcome shows on its row.

use super::sheets::{empty_state, input, section_card};
use super::{ChatPanel, Sheet};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*, px,
};
use kciktv_core::crossban::{BanOutcome, ModChannel};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// The cross-ban sheet's state: who, which channels are left out, how each ban went.
#[derive(Default)]
pub(crate) struct XBan {
    user: String,
    /// Channels the viewer unticked.
    skipped: HashSet<String>,
    /// A ban asked for: none while it runs, then how it went.
    results: HashMap<String, Option<BanOutcome>>,
    running: bool,
    /// "Automated by KCIKTV" left out of the reason.
    no_credit: bool,
    /// The origin's chat not told when the bans are done.
    quiet: bool,
    /// A redraw is coming (the list comes, the bans move on).
    ticking: bool,
}

impl ChatPanel {
    /// Opens the cross-ban for `user` (refreshing a stale list); the card's typed ban reason, if any, becomes its own words.
    pub(super) fn open_cross_ban(&mut self, user: &str, window: &mut gpui::Window, cx: &mut Context<Self>) {
        crate::chat::crossban::ensure_fresh();
        let (no_credit, quiet) = (self.xban.no_credit, self.xban.quiet);
        self.xban = XBan { user: user.to_string(), no_credit, quiet, ..Default::default() };
        let typed = self.forms.ban_reason.read(cx).value().trim().to_string();
        self.forms.xban_note.update(cx, |i, cx| i.set_value(typed, window, cx));
        self.open_sheet(Sheet::CrossBan, cx);
    }

    /// The channel this chat is in, by the name the ban's reason gives.
    fn xban_origin(&self, list: &[ModChannel]) -> (String, String) {
        let slug = self.slug().unwrap_or_default();
        let name = list
            .iter()
            .find(|c| c.slug.eq_ignore_ascii_case(&slug))
            .map(|c| c.name.clone())
            .or_else(|| {
                crate::chat::chats::rooms()
                    .into_iter()
                    .find(|r| r.slug.eq_ignore_ascii_case(&slug))
                    .map(|r| r.name)
            })
            .unwrap_or_else(|| slug.clone());
        (slug, name)
    }

    /// The channels offered: this one first (the viewer moderates it, the sheet opened from it), then the list.
    fn xban_channels(&self) -> Vec<ModChannel> {
        let list = crate::chat::crossban::channels();
        let (slug, name) = self.xban_origin(&list);
        let mut out = vec![list
            .iter()
            .find(|c| c.slug.eq_ignore_ascii_case(&slug))
            .cloned()
            .unwrap_or(ModChannel { slug: slug.clone(), name, profile_picture: None, owner: false })];
        out.extend(list.into_iter().filter(|c| !c.slug.eq_ignore_ascii_case(&slug)));
        out.retain(|c| !c.slug.is_empty());
        out
    }

    /// Draws again in a moment while something moves (the list, the bans).
    fn xban_tick(&mut self, cx: &mut Context<Self>) {
        if self.xban.ticking {
            return;
        }
        self.xban.ticking = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update(cx, |panel, cx| {
                panel.xban.ticking = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn xban_run(&mut self, slugs: Vec<String>, reason: String, cx: &mut Context<Self>) {
        let user = self.xban.user.clone();
        let origin = self.slug().unwrap_or_default();
        self.xban.running = true;
        for s in &slugs {
            self.xban.results.insert(s.clone(), None);
        }
        let (tx, rx) = std::sync::mpsc::channel::<(String, BanOutcome)>();
        rt::handle().spawn(async move {
            rt::api()
                .cross_ban(&slugs, &user, &reason, |slug, outcome| {
                    let _ = tx.send((slug.to_string(), outcome.clone()));
                })
                .await;
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let mut ended = false;
                let mut got = Vec::new();
                loop {
                    match rx.try_recv() {
                        Ok(r) => got.push(r),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            ended = true;
                            break;
                        }
                    }
                }
                let alive = this.update(cx, |panel, cx| {
                    for (slug, outcome) in got {
                        panel.xban.results.insert(slug, Some(outcome));
                    }
                    if ended {
                        panel.xban.running = false;
                        let all = panel.xban.results.len();
                        let ok = panel
                            .xban
                            .results
                            .values()
                            .filter(|o| matches!(o, Some(BanOutcome::Banned | BanOutcome::Already)))
                            .count();
                        panel.flash(txf!("xban_done", "Banned in %1$d of %2$d channels", ok, all), ok < all);
                        // The origin's chat hears how many channels the user is banned in.
                        if !panel.xban.quiet && ok > 0 && !origin.is_empty() {
                            let text = txf!(
                                "xban_notice",
                                "%1$s has been cross-banned in %2$d channels I moderate.",
                                panel.xban.user.clone(),
                                ok
                            )
                            .to_string();
                            let origin = origin.clone();
                            panel.act(
                                async move { rt::api().cross_ban_notice(&origin, &text).await },
                                |p, result, _| {
                                    if let Err(e) = result {
                                        p.flash(e, true);
                                    }
                                },
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
                if ended || alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// The bans' progress: which one is going, and a bar filling one step per channel.
    fn xban_progress(&self, channels: &[ModChannel]) -> AnyElement {
        let all = self.xban.results.len().max(1);
        let done = self.xban.results.values().filter(|o| o.is_some()).count();
        let ok = self
            .xban
            .results
            .values()
            .filter(|o| matches!(o, Some(BanOutcome::Banned | BanOutcome::Already)))
            .count();
        // The one going now: the first asked for that has no answer yet, in the list's order.
        let now = channels
            .iter()
            .find(|c| matches!(self.xban.results.get(&c.slug), Some(None)))
            .map(|c| c.name.clone());
        let (line, tint): (SharedString, gpui::Rgba) = if self.xban.running {
            let step = txf!("xban_progress", "Banning… %1$d/%2$d", (done + 1).min(all), all);
            (match now {
                Some(n) => format!("{step}  ·  {n}").into(),
                None => step,
            }, theme::text())
        } else if ok == all {
            (txf!("xban_done", "Banned in %1$d of %2$d channels", ok, all), theme::accent())
        } else {
            (txf!("xban_done", "Banned in %1$d of %2$d channels", ok, all), theme::danger())
        };
        let fill = if self.xban.running { theme::danger() } else { tint };
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .when(self.xban.running, |d| d.child(ui::spinner("xban-run", 12.)))
                    .child(div().flex_1().min_w_0().truncate().text_xs().text_color(tint).child(line)),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.))
                    .rounded_full()
                    .bg(theme::ink(0.08))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(fill)
                            .w(gpui::relative(done as f32 / all as f32)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn cross_ban_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let user = self.xban.user.clone();
        let me = session::user().map(|u| u.username).unwrap_or_default();
        let channels = self.xban_channels();
        let (_, origin) = self.xban_origin(&channels);
        let note = self.forms.xban_note.read(cx).value().to_string();
        let reason = kciktv_core::crossban::reason_with(&note, &origin, &me, !self.xban.no_credit);
        let started = !self.xban.results.is_empty();
        let (no_credit, quiet) = (self.xban.no_credit, self.xban.quiet);
        let loading = crate::chat::crossban::loading();
        if loading || self.xban.running {
            self.xban_tick(cx);
        }
        let picked: Vec<String> = channels
            .iter()
            .filter(|c| !self.xban.skipped.contains(&c.slug))
            .map(|c| c.slug.clone())
            .collect();

        // What happens, and the reason each ban carries.
        let about = section_card("shield-ban", tx!("xban_title", "Cross-ban"))
            .child(
                div()
                    .text_sm()
                    .line_height(px(20.))
                    .text_color(theme::muted())
                    .child(txf!(
                        "xban_desc",
                        "%s is banned permanently in each channel ticked below.",
                        user
                    )),
            )
            .child(widgets::caps_label(tx!("xban_note", "Your reason")))
            .child(input(&self.forms.xban_note, 32.))
            .child(
                div()
                    .id("xban-credit")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(2.))
                    .text_sm()
                    .text_color(theme::text())
                    .when(!started, |d| {
                        d.cursor_pointer().on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.xban.no_credit = !panel.xban.no_credit;
                            cx.notify();
                        }))
                    })
                    .child(
                        ui::icon(if no_credit { "square-check" } else { "square" }, 16.)
                            .flex_none()
                            .text_color(if no_credit { theme::accent() } else { theme::dim() }),
                    )
                    .child(tx!("xban_no_credit", "Leave out \"Automated by KCIKTV\"")),
            )
            .child(
                div()
                    .id("xban-notify")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(2.))
                    .text_sm()
                    .text_color(theme::text())
                    .when(!started, |d| {
                        d.cursor_pointer().on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.xban.quiet = !panel.xban.quiet;
                            cx.notify();
                        }))
                    })
                    .child(
                        ui::icon(if quiet { "square" } else { "square-check" }, 16.)
                            .flex_none()
                            .text_color(if quiet { theme::dim() } else { theme::accent() }),
                    )
                    .child(tx!("xban_notify", "Tell the origin channel's chat when done")),
            )
            .child(widgets::caps_label(tx!("xban_reason", "Reason")))
            .child(
                div()
                    .px(px(theme::S3))
                    .py(px(theme::S2))
                    .rounded(px(theme::R_SM))
                    .bg(theme::ink(0.05))
                    .border_1()
                    .border_color(theme::edge())
                    .text_xs()
                    .font_family(theme::FONT_MONO)
                    .text_color(theme::text())
                    .child(reason.clone()),
            );

        // Kick's list: coming, failed, or how many are ticked and a way to ask again.
        let error = crate::chat::crossban::error();
        let status: AnyElement = match (loading, error) {
            // The bans under way (or over): how far along, one step per channel.
            _ if started => self.xban_progress(&channels),
            (true, _) => div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .text_xs()
                .text_color(theme::muted())
                .child(ui::spinner("xban-load", 12.))
                .child(tx!("xban_loading", "Getting the channels you moderate…"))
                .into_any_element(),
            (false, Some(e)) => div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme::danger())
                        .child(txf!("xban_load_failed", "Couldn't get the channels you moderate: %s", e)),
                )
                .child(
                    widgets::ghost_button("xban-retry", Some("refresh-cw"), tx!("chat_refresh", "Refresh"))
                        .h(px(28.))
                        .text_xs()
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            crate::chat::crossban::refresh();
                            cx.notify();
                        })),
                )
                .into_any_element(),
            (false, None) => div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme::muted())
                        .child(txf!("xban_count", "%1$d of %2$d channels ticked", picked.len(), channels.len())),
                )
                .when(!self.xban.running, |d| {
                    d.child(
                        widgets::ghost_button("xban-rescan", Some("refresh-cw"), tx!("chat_refresh", "Refresh"))
                            .h(px(28.))
                            .text_xs()
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                crate::chat::crossban::refresh();
                                cx.notify();
                            })),
                    )
                })
                .into_any_element(),
        };

        let mut list = div().flex().flex_col().gap(px(2.));
        for (i, c) in channels.iter().enumerate() {
            let on = !self.xban.skipped.contains(&c.slug);
            let result = self.xban.results.get(&c.slug).cloned();
            let slug = c.slug.clone();
            let mut tags: Vec<SharedString> = Vec::new();
            if i == 0 {
                tags.push(tx!("xban_origin", "origin"));
            }
            if c.owner {
                tags.push(tx!("xban_owner", "your channel"));
            }
            let (mark, tint, note): (&str, gpui::Rgba, Option<SharedString>) = match &result {
                None if on => ("square-check", theme::accent(), None),
                None => ("square", theme::dim(), None),
                Some(None) => ("loader-circle", theme::muted(), None),
                Some(Some(BanOutcome::Banned)) => ("circle-check", theme::accent(), Some(tx!("xban_banned", "Banned"))),
                Some(Some(BanOutcome::Already)) => ("circle-check", theme::muted(), Some(tx!("xban_already", "Already banned"))),
                Some(Some(BanOutcome::Failed(e))) => ("circle-x", theme::danger(), Some(e.clone().into())),
            };
            let failed = matches!(result, Some(Some(BanOutcome::Failed(_))));
            list = list.child(
                div()
                    .id(("xban-row", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(theme::S2))
                    .py(px(7.))
                    .rounded(px(theme::R_SM))
                    .when(!started, |d| {
                        d.cursor_pointer().hover(|s| s.bg(theme::hover())).on_click(cx.listener(
                            move |panel, _: &ClickEvent, _, cx| {
                                if !panel.xban.skipped.remove(&slug) {
                                    panel.xban.skipped.insert(slug.clone());
                                }
                                cx.notify();
                            },
                        ))
                    })
                    .child(ui::icon(mark, 16.).flex_none().text_color(tint))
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
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(c.name.clone()),
                                    )
                                    .children(tags.into_iter().map(|t| {
                                        div()
                                            .flex_none()
                                            .px(px(6.))
                                            .rounded_full()
                                            .bg(theme::ink(0.07))
                                            .text_size(px(10.5))
                                            .text_color(theme::muted())
                                            .child(t)
                                    })),
                            )
                            .children(note.map(|n| {
                                div()
                                    .text_xs()
                                    .truncate()
                                    .text_color(if failed { theme::danger() } else { theme::muted() })
                                    .child(n)
                            })),
                    ),
            );
        }
        if channels.len() <= 1 && !loading {
            list = list.child(empty_state(
                "shield",
                tx!("xban_none", "No other channel found where you are a moderator."),
            ));
        }

        // The action, behind a confirm step.
        let n = picked.len();
        let go = if started {
            None
        } else {
            let (user, reason) = (user.clone(), reason.clone());
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S2))
                    .child(
                        widgets::danger_button(
                            "xban-go",
                            Some("shield-ban"),
                            txf!("xban_go", "Ban in %d channels", n),
                        )
                        .w_full()
                        .when(n == 0 || loading, |b| b.opacity(0.5))
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            if n == 0 || crate::chat::crossban::loading() {
                                return;
                            }
                            let (slugs, reason) = (picked.clone(), reason.clone());
                            panel.ask_confirm(
                                "xban",
                                txf!(
                                    "xban_confirm",
                                    "Ban %1$s permanently in %2$d channels? This can't be undone in one step.",
                                    user,
                                    n
                                ),
                                tx!("xban_title", "Cross-ban"),
                                true,
                                move |p, cx| p.xban_run(slugs.clone(), reason.clone(), cx),
                                cx,
                            );
                        })),
                    )
                    .children(self.confirm_row("xban", cx)),
            )
        };

        div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(about)
            .child(status)
            .child(list)
            .children(go)
            .into_any_element()
    }
}
