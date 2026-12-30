//! Settings › Proxy, WireGuard kind: the sealed `.conf`, the tunnel's state while it runs, and a test.

use super::{SettingsPage, apply_proxy, block, get, row};
use crate::system::i18n::{t, tf};
use crate::system::wireguard::{self, Status};
use crate::{system::rt, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, ParentElement, SharedString, Styled, div, prelude::*, px,
};
use std::time::Duration;

/// How often the tunnel's state is redrawn while it shows.
const STATUS_TICK: Duration = Duration::from_secs(1);

/// `12.3 MB`, `540 KB`.
fn bytes(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n => format!("{} KB", n / 1024),
    }
}

impl SettingsPage {
    /// The configuration row and, with the proxy on, the tunnel's state.
    pub(super) fn wireguard_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let summary = wireguard::summary();
        let locked = wireguard::locked();
        let name: SharedString = match &summary {
            Some((file, endpoint, _)) if !file.is_empty() => {
                format!("{file}  ·  {endpoint}").into()
            }
            Some((_, endpoint, _)) => endpoint.clone().into(),
            None if locked => t("wireguard_locked"),
            None => t("wireguard_none"),
        };
        let chooser = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .min_w_0()
            .child(ui::icon("key-round", 16.).text_color(theme::muted()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(if summary.is_some() {
                        theme::text()
                    } else {
                        theme::dim()
                    })
                    .child(name),
            )
            .child(
                widgets::button(
                    "wireguard-pick",
                    if summary.is_some() {
                        t("wireguard_replace")
                    } else {
                        t("wireguard_pick")
                    },
                )
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                    let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: Some(t("wireguard_pick")),
                    });
                    cx.spawn(async move |page, cx| {
                        let Ok(Ok(Some(paths))) = picked.await else {
                            return;
                        };
                        let Some(path) = paths.into_iter().next() else {
                            return;
                        };
                        let _ = page.update(cx, |page, cx| {
                            page.proxy_note = Some(match wireguard::import(&path) {
                                Ok(()) => match apply_proxy() {
                                    None => (t("wireguard_imported"), true),
                                    Some(e) => (tf("settings_proxy_not_applied", &[&e]), false),
                                },
                                Err(e) => (tf("wireguard_bad_conf", &[&e]), false),
                            });
                            cx.notify();
                        });
                    })
                    .detach();
                })),
            )
            .when(summary.is_some(), |d| {
                d.child(
                    widgets::icon_button("wireguard-remove", "x", t("wireguard_remove")).on_click(
                        cx.listener(|page, _: &ClickEvent, _, cx| {
                            wireguard::remove();
                            apply_proxy();
                            page.proxy_note = None;
                            cx.notify();
                        }),
                    ),
                )
            });
        rows.push(block(
            t("wireguard_conf"),
            Some(t("wireguard_conf_hint")),
            div().w_full().child(chooser),
        ));

        if get().proxy.enabled && summary.is_some() {
            let (icon, tint, text): (&str, gpui::Rgba, SharedString) = match wireguard::status() {
                Status::Running(s) if s.handshake_done => {
                    let ago = s.since_handshake.map(|d| d.as_secs()).unwrap_or(0);
                    (
                        "circle-check",
                        theme::accent(),
                        format!(
                            "{}  ·  {}  ·  ↓ {}  ↑ {}",
                            t("wireguard_connected"),
                            tf("wireguard_handshake_ago", &[&ago]),
                            bytes(s.rx_bytes),
                            bytes(s.tx_bytes)
                        )
                        .into(),
                    )
                }
                Status::Running(s) => match s.last_error {
                    Some(e) => (
                        "triangle-alert",
                        theme::warning(),
                        format!("{}  ·  {e}", t("wireguard_connecting")).into(),
                    ),
                    None => ("loader", theme::muted(), t("wireguard_connecting")),
                },
                Status::Failed(e) => (
                    "triangle-alert",
                    theme::danger(),
                    tf("wireguard_failed", &[&e]),
                ),
                Status::Off => ("power", theme::muted(), t("wireguard_off")),
            };
            rows.push(row(
                t("wireguard_status"),
                None,
                widgets::notice(icon, tint, text),
            ));
            self.tick_wireguard(cx);
        }

        rows.push(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .py(px(theme::S3))
                .child(if self.testing {
                    widgets::busy_button("proxy-testing", t("settings_testing"))
                } else {
                    widgets::button_icon("wireguard-test", Some("activity"), t("settings_test"))
                        .on_click(
                            cx.listener(|page, _: &ClickEvent, _, cx| page.test_wireguard(cx)),
                        )
                })
                .into_any_element(),
        );
        rows
    }

    /// Redraws the state a second later, once per drawn second.
    fn tick_wireguard(&mut self, cx: &mut Context<Self>) {
        if self.wireguard_tick {
            return;
        }
        self.wireguard_tick = true;
        cx.spawn(async move |page, cx| {
            cx.background_executor().timer(STATUS_TICK).await;
            let _ = page.update(cx, |page, cx| {
                page.wireguard_tick = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Fetches kick.com through the tunnel (starting it when the proxy is off), like the proxy test.
    fn test_wireguard(&mut self, cx: &mut Context<Self>) {
        let Some(port) = wireguard::port() else {
            self.proxy_note = Some(match wireguard::status() {
                Status::Failed(e) => (tf("wireguard_failed", &[&e]), false),
                _ => (t("wireguard_none"), false),
            });
            cx.notify();
            return;
        };
        let p = kciktv_core::ProxySettings {
            enabled: true,
            kind: kciktv_core::http::ProxyKind::Socks5,
            host: "127.0.0.1".into(),
            port,
            ..Default::default()
        };
        self.testing = true;
        self.proxy_note = None;
        let fetch =
            rt::spawn(
                async move { kciktv_core::HttpClient::test_proxy(&p, "https://kick.com/").await },
            );
        cx.spawn(async move |page, cx| {
            let result = fetch.await;
            let _ = page.update(cx, |page, cx| {
                page.testing = false;
                // Started only for the test: stopped again unless the proxy uses it.
                if !(get().proxy.enabled && wireguard::selected()) {
                    wireguard::stop();
                }
                page.proxy_note = Some(match result {
                    Some(Ok(ms)) => (tf("settings_proxy_works", &[&ms]), true),
                    Some(Err(e)) => (tf("settings_proxy_failed", &[&e]), false),
                    None => (t("settings_proxy_cancelled"), false),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
