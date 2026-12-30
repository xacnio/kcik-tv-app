//! Settings › Security: where the vault key is kept, the app lock (Windows Hello / Touch ID or a password),
//! auto-lock, "Lock now" and the reset that forgets saved sign-ins.

use super::{SettingsPage, block, field, row, segmented};
use crate::system::i18n::t;
use crate::account::lock::{error_text, os_method_name, run_blocking};
use crate::account::vault::{self, LockError, Method, Store};
use crate::{ui::theme, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, IntoElement, ParentElement, SharedString, Styled,
    Subscription, Window, div, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::switch::Switch;

/// What the lock row asks for below it.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    None,
    /// A new app password, twice (turning the lock on).
    NewPassword,
    /// The app password (turning the lock off).
    CurrentPassword,
}

pub(super) struct Security {
    password: Entity<InputState>,
    repeat: Entity<InputState>,
    form: Form,
    /// Waiting for the system prompt or Argon2.
    busy: bool,
    note: Option<(SharedString, bool)>,
    /// Whether Windows Hello (Touch ID / Mac password) can verify the user; `None` until the system answers.
    os: Option<bool>,
    confirm_reset: bool,
}

const MIN_PASSWORD: usize = 4;
const AUTO_LOCK_MINUTES: [u32; 5] = [0, 5, 15, 30, 60];

impl Security {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) -> (Security, Vec<Subscription>) {
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let repeat = cx.new(|cx| InputState::new(window, cx).masked(true));
        let subs = [&password, &repeat]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |page, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        page.security_submit(window, cx);
                    }
                })
            })
            .collect();
        cx.spawn(async move |page, cx| {
            let available = cx
                .background_executor()
                .spawn(async { vault::os_lock_available() })
                .await;
            let _ = page.update(cx, |page, cx| {
                page.security.os = Some(available);
                cx.notify();
            });
        })
        .detach();
        (
            Security {
                password,
                repeat,
                form: Form::None,
                busy: false,
                note: None,
                os: None,
                confirm_reset: false,
            },
            subs,
        )
    }
}

impl SettingsPage {
    fn security_done(
        &mut self,
        result: Result<(), LockError>,
        ok: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = &mut self.security;
        s.busy = false;
        match result {
            Ok(()) => {
                s.form = Form::None;
                s.note = Some((ok, true));
                for input in [&s.password, &s.repeat] {
                    input.update(cx, |i, cx| i.set_value("", window, cx));
                }
            }
            Err(e) => s.note = Some((error_text(&e), false)),
        }
        cx.notify();
    }

    fn security_enable_os(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reason = t("lock_mac_reason").to_string();
        self.security.busy = true;
        self.security.note = None;
        cx.notify();
        run_blocking(
            move || vault::enable_os(&reason),
            window,
            cx,
            |page, result, window, cx| {
                page.security_done(result, t("security_lock_enabled"), window, cx)
            },
        );
    }

    fn security_open_form(&mut self, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.security;
        s.form = form;
        s.note = None;
        for input in [&s.password, &s.repeat] {
            input.update(cx, |i, cx| i.set_value("", window, cx));
        }
        s.password.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    fn security_turn_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if vault::method() == Method::Password {
            return self.security_open_form(Form::CurrentPassword, window, cx);
        }
        let reason = t("lock_mac_reason").to_string();
        self.security.busy = true;
        self.security.note = None;
        cx.notify();
        run_blocking(
            move || {
                vault::unlock_with_os(&reason)?;
                vault::disable()
            },
            window,
            cx,
            |page, result, window, cx| {
                page.security_done(result, t("security_lock_disabled"), window, cx)
            },
        );
    }

    /// The open form's button (or Enter in its fields).
    fn security_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.security;
        if s.busy {
            return;
        }
        let password = s.password.read(cx).value().to_string();
        match s.form {
            Form::None => {}
            Form::NewPassword => {
                if password.chars().count() < MIN_PASSWORD {
                    s.note = Some((t("security_password_short"), false));
                } else if password != s.repeat.read(cx).value().as_ref() {
                    s.note = Some((t("security_password_mismatch"), false));
                } else {
                    s.busy = true;
                    s.note = None;
                    run_blocking(
                        move || vault::enable_password(&password),
                        window,
                        cx,
                        |page, result, window, cx| {
                            page.security_done(result, t("security_lock_enabled"), window, cx)
                        },
                    );
                }
                cx.notify();
            }
            Form::CurrentPassword => {
                if password.is_empty() {
                    return;
                }
                s.busy = true;
                s.note = None;
                run_blocking(
                    move || {
                        vault::unlock_with_password(&password)?;
                        vault::disable()
                    },
                    window,
                    cx,
                    |page, result, window, cx| {
                        page.security_done(result, t("security_lock_disabled"), window, cx)
                    },
                );
                cx.notify();
            }
        }
    }

    fn security_reset(&mut self, cx: &mut Context<Self>) {
        let s = &mut self.security;
        s.confirm_reset = false;
        s.form = Form::None;
        s.note = Some(match crate::account::lock::reset_vault(cx) {
            Ok(()) => (t("security_reset_done"), true),
            Err(e) => (crate::system::i18n::tf("security_failed", &[&e]), false),
        });
        cx.notify();
    }

    pub(super) fn security_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let method = vault::method();
        let store = vault::store();
        let s = &self.security;
        let mac = cfg!(target_os = "macos");

        // A green pill, amber when the key is only in a file.
        let weak = method == Method::Off && store == Store::File;
        let status = match (method, store) {
            (Method::Os, _) if mac => t("security_store_os_mac"),
            (Method::Os, _) => t("security_store_hello"),
            (Method::Password, _) => t("security_store_password"),
            (_, Store::Keychain) => t("security_store_keychain"),
            (_, Store::SecretService) => t("security_store_secret_service"),
            (_, Store::File) => t("security_store_file"),
            _ => t("security_store_dpapi"),
        };
        let pill = if weak {
            widgets::pill(
                Some("shield-alert"),
                t("security_weak"),
                theme::warning(),
                theme::alpha(0xffb020, 0.14),
            )
        } else {
            widgets::pill(
                Some("shield-check"),
                t("security_encrypted"),
                theme::accent(),
                theme::alpha(theme::accent_hex(), 0.12),
            )
        };
        let mut rows = vec![row(t("security_encryption"), Some(status), pill)];

        // The lock: its methods while off, its state and "Turn off" while on.
        let os_name = os_method_name();
        let lock_control = if s.busy {
            let waiting = match (s.form, mac) {
                (Form::None, true) => t("lock_waiting_mac"),
                (Form::None, false) => t("lock_waiting_hello"),
                _ => t("lock_checking"),
            };
            widgets::busy_button("security-busy", waiting).into_any_element()
        } else if method == Method::Off {
            let mut buttons = div().flex().items_center().gap(px(theme::S2));
            if s.os == Some(true) {
                buttons = buttons.child(
                    widgets::primary_button_icon(
                        "security-os",
                        Some("fingerprint"),
                        os_name.clone(),
                    )
                    .on_click(cx.listener(
                        |page, _: &ClickEvent, window, cx| page.security_enable_os(window, cx),
                    )),
                );
            }
            buttons
                .child(
                    widgets::button_icon(
                        "security-password",
                        Some("key-round"),
                        t("security_method_password"),
                    )
                    .on_click(cx.listener(
                        |page, _: &ClickEvent, window, cx| {
                            page.security_open_form(Form::NewPassword, window, cx)
                        },
                    )),
                )
                .into_any_element()
        } else {
            let name = if method == Method::Os {
                os_name.clone()
            } else {
                t("security_method_password")
            };
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .child(widgets::accent_pill(
                    Some(if method == Method::Os {
                        "fingerprint"
                    } else {
                        "key-round"
                    }),
                    crate::system::i18n::tf("security_lock_on", &[&name]),
                ))
                .child(
                    widgets::button_icon("security-off", Some("lock-open"), t("security_turn_off"))
                        .on_click(cx.listener(|page, _: &ClickEvent, window, cx| {
                            page.security_turn_off(window, cx)
                        })),
                )
                .into_any_element()
        };
        let lock_hint = match s.os {
            Some(false) if method == Method::Off && cfg!(windows) => crate::system::i18n::tf(
                "security_app_lock_hint_missing",
                &[&t("security_hello_missing")],
            ),
            Some(false) if method == Method::Off && mac => crate::system::i18n::tf(
                "security_app_lock_hint_missing",
                &[&t("security_mac_missing")],
            ),
            _ => t("security_app_lock_hint"),
        };
        rows.push(row(t("security_app_lock"), Some(lock_hint), lock_control));

        if s.form != Form::None {
            let new = s.form == Form::NewPassword;
            let mut fields = div().flex().flex_wrap().gap(px(theme::S3)).child(field(
                if new {
                    t("security_new_password")
                } else {
                    t("security_current_password")
                },
                &s.password,
            ));
            if new {
                fields = fields.child(field(t("security_repeat_password"), &s.repeat));
            }
            let submit = if new {
                widgets::primary_button_icon(
                    "security-submit",
                    Some("lock-keyhole"),
                    t("security_turn_on"),
                )
            } else {
                widgets::primary_button_icon(
                    "security-submit",
                    Some("lock-open"),
                    t("security_turn_off"),
                )
            };
            let actions = div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .when(!s.busy, |d| {
                    d.child(
                        submit.on_click(cx.listener(|page, _: &ClickEvent, window, cx| {
                            page.security_submit(window, cx)
                        })),
                    )
                    .child(
                        widgets::button("security-cancel", t("cancel")).on_click(cx.listener(
                            |page, _: &ClickEvent, _, cx| {
                                page.security.form = Form::None;
                                page.security.note = None;
                                cx.notify();
                            },
                        )),
                    )
                });
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S3))
                    .py(px(theme::S3))
                    .child(fields)
                    .child(actions)
                    .into_any_element(),
            );
        }
        if let Some((note, ok)) = &s.note {
            rows.push(
                div()
                    .py(px(theme::S3))
                    .child(if *ok {
                        widgets::notice("circle-check", theme::accent(), note.clone())
                    } else {
                        widgets::error_note(note.clone())
                    })
                    .into_any_element(),
            );
        }

        // Auto-lock is kept while the lock is off and applies once it's on.
        let on = method != Method::Off;
        let minutes = vault::auto_lock_minutes();
        let choices = AUTO_LOCK_MINUTES
            .iter()
            .map(|&m| {
                (
                    m,
                    if m == 0 {
                        t("security_never")
                    } else {
                        crate::system::i18n::tf("security_minutes", &[&m])
                    },
                )
            })
            .collect();
        let needs_lock = (!on).then(|| t("security_needs_lock"));
        rows.push(block(
            t("security_auto_lock"),
            Some(
                needs_lock
                    .clone()
                    .unwrap_or_else(|| t("security_auto_lock_hint")),
            ),
            div().when(!on, |d| d.opacity(0.55)).child(segmented(
                "auto-lock",
                minutes,
                choices,
                |m, _, _| vault::set_auto_lock_minutes(m),
            )),
        ));
        // Only Windows has the tray.
        if cfg!(windows) {
            rows.push(row(
                t("security_lock_on_hide"),
                needs_lock.clone(),
                div().when(!on, |d| d.opacity(0.55)).child(
                    Switch::new("lock-on-hide")
                        .checked(vault::lock_on_hide())
                        .on_click(|on, window, _| {
                            vault::set_lock_on_hide(*on);
                            window.refresh();
                        }),
                ),
            ));
        }
        let lock_now = widgets::button_icon(
            "security-lock-now",
            Some("lock-keyhole"),
            t("security_lock_now"),
        );
        rows.push(row(
            t("security_lock_now"),
            Some(needs_lock.unwrap_or_else(|| t("security_lock_now_hint"))),
            if on {
                lock_now
                    .on_click(|_, _, cx| crate::account::lock::lock_now(cx))
                    .into_any_element()
            } else {
                lock_now.opacity(0.55).cursor_default().into_any_element()
            },
        ));

        // The way out for a forgotten password.
        let reset = if s.confirm_reset {
            div()
                .flex()
                .flex_col()
                .gap(px(theme::S3))
                .py(px(theme::S3))
                .child(widgets::notice(
                    "triangle-alert",
                    theme::warning(),
                    t("security_reset_confirm"),
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(theme::S2))
                        .child(
                            widgets::danger_button(
                                "security-reset-go",
                                Some("trash-2"),
                                t("security_reset_button"),
                            )
                            .on_click(
                                cx.listener(|page, _: &ClickEvent, _, cx| page.security_reset(cx)),
                            ),
                        )
                        .child(
                            widgets::button("security-reset-cancel", t("cancel")).on_click(
                                cx.listener(|page, _: &ClickEvent, _, cx| {
                                    page.security.confirm_reset = false;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element()
        } else {
            row(
                t("security_reset"),
                Some(t("security_reset_hint")),
                widgets::danger_button(
                    "security-reset",
                    Some("trash-2"),
                    t("security_reset_button"),
                )
                .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                    page.security.confirm_reset = true;
                    cx.notify();
                })),
            )
        };
        rows.push(reset);
        rows
    }
}
