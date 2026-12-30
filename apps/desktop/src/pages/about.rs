//! About: version, links, licences, privacy policy and the update check with its channel.

use crate::system::i18n::{t, tf};
use crate::root::Root;
use crate::system::updater::{self, Download};
use crate::{ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, ObjectFit, ParentElement,
    Render, SharedString, Styled, WeakEntity, Window, div, img, prelude::*, px,
};
use std::sync::Arc;

const GITHUB: &str = "https://github.com/xacnio";
const SPONSOR: &str = "https://github.com/sponsors/xacnio";
const PRIVACY: &str = "https://github.com/xacnio/kcik-tv-app/blob/master/privacy_policy.md";

/// (name, licence, link)
const LICENCES: &[(&str, &str, &str)] = &[
    (
        "KCIKTV",
        "MIT",
        "https://github.com/xacnio/kcik-tv-app/blob/master/LICENSE",
    ),
    ("Lucide", "ISC", "https://lucide.dev/license"),
    (
        "GPUI, gpui-component",
        "Apache-2.0",
        "https://github.com/zed-industries/zed/blob/main/crates/gpui/LICENSE-APACHE",
    ),
];

static ICON: &[u8] = include_bytes!("../../resources/app-icon.png");
static ICON_IMAGE: std::sync::LazyLock<Arc<gpui::Image>> = std::sync::LazyLock::new(|| {
    Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        ICON.to_vec(),
    ))
});

/// Decoded once, shared by the sidebar and this page.
pub fn app_icon() -> Arc<gpui::Image> {
    ICON_IMAGE.clone()
}

pub struct AboutPage {
    _root: WeakEntity<Root>,
    icon: Arc<gpui::Image>,
    links_failed: bool,
    /// Shown as Settings › About: no own scroll or margins, and the `kciktv://` card moves to Links.
    embedded: bool,
}

impl AboutPage {
    pub fn embedded(root: WeakEntity<Root>, cx: &mut Context<Self>) -> Self {
        if !updater::status().checked {
            updater::check(cx);
        }
        AboutPage {
            _root: root,
            icon: app_icon(),
            links_failed: false,
            embedded: true,
        }
    }
}

/// A section card; `parts` are stacked as blocks so wrapped text sizes right.
fn card(icon: &str, title: SharedString, parts: Vec<AnyElement>) -> Div {
    let head = div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .pb(px(2.))
        .child(crate::pages::settings::glow_tile(icon, 34.))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .into_any_element();
    theme::glass_card_r(theme::R_PANEL)
        .p(px(theme::S4 + 4.))
        .child(widgets::stack(
            theme::S3 + 2.,
            std::iter::once(head).chain(parts),
        ))
}

fn link(
    id: &'static str,
    icon: &'static str,
    label: SharedString,
    url: &'static str,
) -> impl IntoElement {
    let group: SharedString = format!("{id}-g").into();
    div()
        .id(id)
        .group(group.clone())
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(46.))
        .px(px(theme::S3 + 2.))
        .rounded(px(theme::R_CARD))
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge())
        .cursor_pointer()
        .hover(theme::lift)
        .active(|s| s.bg(theme::pressed()))
        .on_click(move |_, _, cx| cx.open_url(url))
        .child(
            ui::icon(icon, 16.)
                .text_color(theme::muted())
                .group_hover(group.clone(), |s| s.text_color(theme::accent())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .child(
            ui::icon("arrow-up-right", 14.)
                .text_color(theme::dim())
                .group_hover(group, |s| s.text_color(theme::text())),
        )
}

fn status_line(icon: AnyElement, text: SharedString, color: gpui::Rgba) -> Div {
    widgets::media_row(
        icon,
        16.,
        18.,
        theme::S2,
        div().text_sm().text_color(color).child(text),
    )
}

impl AboutPage {
    /// Opt-in `kciktv://` registration for this Windows user, so links and notifications open the app.
    fn protocol_card(&self, cx: &mut Context<Self>) -> Div {
        use crate::system::protocol::{self, State};
        let state = protocol::state();
        let (icon, text, color) = match state {
            State::On => ("circle-check", t("about_links_on"), theme::accent()),
            State::Elsewhere => ("triangle-alert", t("about_links_other"), theme::warning()),
            State::Off => ("link-2", t("about_links_off"), theme::muted()),
        };
        let mut actions = div().flex().flex_wrap().items_center().gap(px(theme::S2));
        if state != State::On {
            actions = actions.child(
                widgets::primary_button_icon(
                    "about-links-on",
                    Some("link"),
                    t("about_links_register"),
                )
                .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                    page.links_failed = !protocol::register();
                    cx.notify();
                })),
            );
        }
        if state != State::Off {
            actions = actions.child(
                widgets::button_icon("about-links-off", Some("x"), t("about_links_unregister"))
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.links_failed = !protocol::unregister();
                        cx.notify();
                    })),
            );
        }
        let mut parts = vec![
            div()
                .text_sm()
                .text_color(theme::muted())
                .child(t("about_links_desc"))
                .into_any_element(),
            status_line(
                ui::icon(icon, 16.).text_color(color).into_any_element(),
                text,
                color,
            )
            .into_any_element(),
            actions.into_any_element(),
        ];
        if self.links_failed {
            parts.push(widgets::error_note(t("about_links_failed")).into_any_element());
        }
        card("link-2", t("about_links_title"), parts)
    }
}

impl Render for AboutPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = updater::status();
        let beta = updater::beta_channel();

        let header = theme::glass_card_r(theme::R_PANEL + 4.)
            .p(px(theme::S6))
            .bg(gpui::linear_gradient(
                120.,
                gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.10), 0.),
                gpui::linear_color_stop(theme::sheen(0.03), 0.6),
            ))
            .child(widgets::media_row(
                div()
                    .rounded(px(20.))
                    .shadow(vec![gpui::BoxShadow {
                        color: theme::alpha(0x000000, 0.3),
                        offset: gpui::point(px(0.), px(8.)),
                        blur_radius: px(30.),
                        spread_radius: px(-6.),
                    }])
                    .child(
                        img(self.icon.clone())
                            .size(px(80.))
                            .rounded(px(20.))
                            .object_fit(ObjectFit::Contain),
                    ),
                80.,
                80.,
                theme::S4 + 4.,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .min_h(px(80.))
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(t("about_desktop_title")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .child(widgets::accent_pill(
                                Some("tag"),
                                tf("app_version_label", &[&updater::current_version()]),
                            ))
                            .child(widgets::soft_pill(
                                Some("monitor"),
                                match std::env::consts::OS {
                                    "windows" => "Windows",
                                    "macos" => "macOS",
                                    "linux" => "Linux",
                                    other => other,
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::muted())
                            .child(t("about_unofficial")),
                    ),
            ));

        let channel = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .text_sm()
                    .text_color(theme::muted())
                    .child(t("setting_update_channel")),
            )
            .child(
                widgets::chip_icon("about-stable", Some("shield-check"), t("stable"), !beta)
                    .on_click(|_, _, cx| updater::set_beta_channel(false, cx)),
            )
            .child(
                widgets::chip_icon("about-beta", Some("flame"), t("beta"), beta)
                    .on_click(|_, _, cx| updater::set_beta_channel(true, cx)),
            );
        let line: Option<Div> = if status.checking {
            Some(status_line(
                ui::spinner("about-check-spin", 16.).into_any_element(),
                t("about_checking_updates"),
                theme::muted(),
            ))
        } else if let Some(e) = &status.error {
            Some(status_line(
                ui::icon("circle-alert", 16.)
                    .text_color(theme::warning())
                    .into_any_element(),
                format!("{}: {e}", t("update_check_failed")).into(),
                theme::warning(),
            ))
        } else if let Some(u) = &status.update {
            Some(status_line(
                ui::icon("sparkles", 16.)
                    .text_color(theme::accent())
                    .into_any_element(),
                tf("update_available", &[&u.version()]),
                theme::accent(),
            ))
        } else if let Some(n) = &status.newest {
            if updater::is_newer(n.version(), updater::current_version()) {
                Some(status_line(
                    ui::icon("info", 16.)
                        .text_color(theme::info())
                        .into_any_element(),
                    tf("about_no_desktop_build", &[&n.version()]),
                    theme::muted(),
                ))
            } else {
                Some(status_line(
                    ui::icon("circle-check", 16.)
                        .text_color(theme::accent())
                        .into_any_element(),
                    t("up_to_date"),
                    theme::text(),
                ))
            }
        } else if status.checked {
            Some(status_line(
                ui::icon("inbox", 16.)
                    .text_color(theme::dim())
                    .into_any_element(),
                tf(
                    "about_no_releases",
                    &[&if beta { t("beta") } else { t("stable") }],
                ),
                theme::muted(),
            ))
        } else {
            None
        };
        let mut updates: Vec<AnyElement> = vec![channel.into_any_element()];
        updates.extend(line.map(|l| {
            div()
                .w_full()
                .p(px(theme::S3))
                .rounded(px(theme::R_CARD))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(theme::alpha(0x000000, 0.24), 0.),
                    gpui::linear_color_stop(theme::alpha(0x000000, 0.12), 1.),
                ))
                .border_1()
                .border_color(theme::edge())
                .child(l)
                .into_any_element()
        }));
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(theme::S2))
            .child(if status.checking {
                widgets::busy_button("about-check", t("about_checking"))
            } else {
                widgets::primary_button_icon("about-check", Some("refresh-cw"), t("check_update"))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| updater::check(cx)))
            });
        let mut download_bar = None;
        if let Some(u) = &status.update {
            let idle = matches!(status.download, Download::Idle | Download::Failed(_));
            if idle && updater::can_install() {
                buttons = buttons.child(
                    widgets::primary_button_icon(
                        "about-install",
                        Some("download"),
                        t("update_install"),
                    )
                    .on_click(|_, _, cx| updater::install(cx)),
                );
            }
            buttons = buttons.child(match &status.download {
                Download::Idle | Download::Failed(_) => {
                    widgets::button_icon("about-download", Some("download"), t("download"))
                        .on_click(|_, _, cx| updater::download(cx))
                }
                Download::Installing => {
                    widgets::busy_button("about-installing", t("update_installing"))
                }
                Download::Running { done, total } => {
                    let fraction = total.filter(|t| *t > 0).map(|t| *done as f32 / t as f32);
                    download_bar = fraction.map(|f| crate::account::rewards::accent_bar(f, 5.));
                    widgets::busy_button(
                        "about-downloading",
                        match fraction {
                            Some(f) => {
                                tf("downloading_percent", &[&((f * 100.) as i64)]).to_string()
                            }
                            None => t("downloading").to_string(),
                        },
                    )
                }
                Download::Done(path) => {
                    let path = path.clone();
                    widgets::button_icon("about-show", Some("folder-open"), t("show_in_folder"))
                        .on_click(move |_, _, cx| cx.reveal_path(&path))
                }
            });
            let url = u.html_url.clone();
            buttons = buttons.child(
                widgets::ghost_button(
                    "about-release",
                    Some("external-link"),
                    t("about_release_page"),
                )
                .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        } else if let Some(n) = &status.newest {
            let url = n.html_url.clone();
            buttons = buttons.child(
                widgets::ghost_button(
                    "about-release",
                    Some("external-link"),
                    t("about_release_page"),
                )
                .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        } else {
            buttons = buttons.child(
                widgets::ghost_button(
                    "about-releases",
                    Some("external-link"),
                    t("about_all_releases"),
                )
                .on_click(|_, _, cx| cx.open_url(updater::RELEASES_URL)),
            );
        }
        updates.push(buttons.into_any_element());
        updates.extend(download_bar.map(|b| b.into_any_element()));
        if let Download::Failed(e) = &status.download {
            updates.push(
                widgets::error_note(format!("{}: {e}", t("download_failed"))).into_any_element(),
            );
        }
        if let Some(notes) = status
            .update
            .as_ref()
            .and_then(|u| u.body.clone())
            .filter(|b| !b.trim().is_empty())
        {
            updates.push(
                div()
                    .p(px(theme::S3))
                    .rounded(px(theme::R_CARD))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(theme::alpha(0x000000, 0.24), 0.),
                        gpui::linear_color_stop(theme::alpha(0x000000, 0.12), 1.),
                    ))
                    .border_1()
                    .border_color(theme::edge())
                    .child(widgets::caps_label(t("about_release_notes")))
                    .child(
                        div()
                            .pt(px(6.))
                            .text_sm()
                            .text_color(theme::muted())
                            .child(notes),
                    )
                    .into_any_element(),
            );
        }
        updates.push(
            widgets::icon_text("info", 12., theme::dim(), t("about_updates_note"))
                .text_xs()
                .text_color(theme::dim())
                .into_any_element(),
        );
        let updates = card("rocket", t("about_updates"), updates);

        let links = card(
            "link",
            t("links"),
            vec![
                div()
                    .w_full()
                    .grid()
                    .grid_cols(2)
                    .gap(px(theme::S2))
                    .child(link(
                        "about-repo",
                        "github",
                        t("about_source"),
                        updater::REPO_URL,
                    ))
                    .child(link(
                        "about-github",
                        "user",
                        t("about_github_label"),
                        GITHUB,
                    ))
                    .child(link(
                        "about-sponsor",
                        "hand-coins",
                        t("about_coffee_label"),
                        SPONSOR,
                    ))
                    .child(link(
                        "about-privacy",
                        "shield",
                        t("privacy_policy"),
                        PRIVACY,
                    ))
                    .into_any_element(),
            ],
        );

        let protocol =
            (crate::system::protocol::supported() && !self.embedded).then(|| self.protocol_card(cx));

        let mut licence_rows = div().flex().flex_col().gap(px(theme::S2));
        for (i, (what, licence, url)) in LICENCES.iter().enumerate() {
            let group: SharedString = format!("about-licence-g{i}").into();
            if i > 0 {
                licence_rows = licence_rows.child(widgets::divider());
            }
            licence_rows = licence_rows.child(
                div()
                    .id(SharedString::from(format!("about-licence-{i}")))
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .py(px(4.))
                    .px(px(6.))
                    .rounded(px(8.))
                    .text_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .on_click(move |_, _, cx| cx.open_url(url))
                    .child(
                        div()
                            .flex_1()
                            .group_hover(group.clone(), |s| s.text_color(theme::accent()))
                            .child(*what),
                    )
                    .child(
                        div()
                            .px(px(9.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(theme::glass_fill())
                            .border_1()
                            .border_color(theme::edge())
                            .font_family(theme::FONT_MONO)
                            .text_xs()
                            .text_color(theme::muted())
                            .child(*licence),
                    )
                    .child(ui::icon("arrow-up-right", 14.).text_color(theme::dim())),
            );
        }
        let licences = card(
            "book-open",
            t("about_licences"),
            vec![licence_rows.into_any_element()],
        );

        let column = div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .child(header)
            .child(updates)
            .child(links)
            .children(protocol)
            .child(licences);
        if self.embedded {
            return div()
                .id("about-page")
                .w_full()
                .max_w(px(800.))
                .child(column);
        }
        div()
            .id("about-page")
            .size_full()
            .overflow_y_scroll()
            .child(column.p(px(theme::S6 + 4.)).max_w(px(860.)))
    }
}
