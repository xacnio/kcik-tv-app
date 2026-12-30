//! Settings › Extensions: each extension's info, permissions, switch (all off until turned on) and own
//! rows, then the web extensions folder.

use super::{SettingsPage, row};
use crate::system::ext::{self, Kind, Permission, SettingControl};
use crate::system::i18n::{t, tf};
use crate::{ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*, px,
};
use gpui_component::switch::Switch;

/// A permission's icon and description.
fn permission(p: &Permission) -> (&'static str, SharedString) {
    match p {
        Permission::Identity => ("user", t("ext_perm_identity")),
        Permission::KickSession(to) => ("key-round", tf("ext_perm_kick_session", &[to])),
        Permission::Network(host) => ("globe", tf("ext_perm_network", &[host])),
        Permission::Currency(what) => ("coins", tf("ext_perm_currency", &[what])),
    }
}

fn chip(icon: &'static str, text: SharedString) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(22.))
        .px(px(8.))
        .rounded_full()
        .bg(theme::ink(0.06))
        .border_1()
        .border_color(theme::edge())
        .text_xs()
        .text_color(theme::muted())
        .child(ui::icon(icon, 12.).text_color(theme::dim()))
        .child(text)
}

impl SettingsPage {
    pub(super) fn third_party_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (i, e) in ext::all().into_iter().enumerate() {
            let m = e.manifest().clone();
            let on = ext::enabled(&m.id);
            let id = m.id.clone();
            let kind = match m.kind {
                Kind::Native => chip("shield-check", t("ext_kind_native")),
                Kind::Web => chip("globe", t("ext_kind_web")),
            };
            let mut meta = div().flex().flex_wrap().gap(px(6.)).pt(px(4.)).child(kind);
            for p in &m.permissions {
                let (icon, text) = permission(p);
                meta = meta.child(chip(icon, text));
            }
            let byline = if m.author.is_empty() {
                format!("v{}", m.version)
            } else {
                format!("v{} · {}", m.version, m.author)
            };
            let mut card = div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .py(px(theme::S3))
                .when(i > 0, |d| d.border_t_1().border_color(theme::edge()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S3))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(m.name.clone()),
                                        )
                                        .child(
                                            div().text_xs().text_color(theme::dim()).child(byline),
                                        ),
                                )
                                .when(!m.description.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .line_height(px(16.))
                                            .text_color(theme::muted())
                                            .child(m.description.clone()),
                                    )
                                }),
                        )
                        .when_some(m.homepage.clone(), |d, url| {
                            d.child(
                                crate::ui::kit::icon_button(
                                    SharedString::from(format!("ext-home-{id}")),
                                    "external-link",
                                    t("ext_homepage"),
                                )
                                .on_click(move |_, _, cx| crate::ui::link_prompt::ask(&url, cx)),
                            )
                        })
                        .child(
                            Switch::new(SharedString::from(format!("ext-on-{id}")))
                                .checked(on)
                                .on_click(move |on, window, _| {
                                    ext::set_enabled(&id, *on);
                                    window.refresh();
                                }),
                        ),
                )
                .child(meta);
            if on {
                for (j, s) in e.settings().into_iter().enumerate() {
                    let control: AnyElement = match s.control {
                        SettingControl::Pill(icon, label) => {
                            widgets::soft_pill(Some(icon), label).into_any_element()
                        }
                        SettingControl::Button(icon, label, run) => widgets::button_icon(
                            SharedString::from(format!("ext-set-{}-{j}", m.id)),
                            Some(icon),
                            label,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            run(cx);
                            this.third_party_note = Some(t("ext_done"));
                            cx.notify();
                        }))
                        .into_any_element(),
                    };
                    card = card.child(row(s.title, s.description, control));
                }
            }
            rows.push(card.into_any_element());
        }
        // Web extensions: the folder, rescanning it, how to write one.
        let folder = ext::web::folder();
        rows.push(row(
            t("ext_folder"),
            Some(
                folder
                    .as_ref()
                    .map(|f| SharedString::from(f.display().to_string()))
                    .unwrap_or_else(|| t("ext_folder_desc")),
            ),
            div()
                .flex()
                .gap(px(6.))
                .child(
                    widgets::button_icon(
                        "ext-open-folder",
                        Some("folder-open"),
                        t("ext_open_folder"),
                    )
                    .on_click(move |_, _, _| {
                        if let Some(f) = &folder {
                            let _ = std::fs::create_dir_all(f);
                            open_folder(f);
                        }
                    }),
                )
                .child(
                    widgets::button_icon("ext-rescan", Some("refresh-cw"), t("ext_rescan"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            ext::rescan();
                            this.third_party_note = Some(tf("ext_found", &[&ext::all().len()]));
                            window.refresh();
                            cx.notify();
                        })),
                ),
        ));
        if let Some(note) = &self.third_party_note {
            rows.push(
                div()
                    .pb(px(theme::S3))
                    .child(widgets::notice(
                        "circle-check",
                        theme::accent(),
                        note.clone(),
                    ))
                    .into_any_element(),
            );
        }
        rows
    }
}

/// Shows a folder in the system's file manager.
fn open_folder(path: &std::path::Path) {
    #[cfg(windows)]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = "xdg-open";
    if let Err(e) = std::process::Command::new(program).arg(path).spawn() {
        log::warn!("opening {} failed: {e}", path.display());
    }
}
