//! Sign-in by email (posted from the hidden kick.com browser so Kasada's script signs it), Kick's TV-link
//! QR, a browser window (its `session_token` cookie) or a pasted token; plus session restore and checks.
//! The account button in the top bar is drawn by `crate::account::account_menu`.

use crate::system::i18n::{t, tf};
use crate::system::kasada::{self, Login};
use crate::root::{Root, Route, go};
use crate::account::session::{self, User};
use crate::{system::rt, ui::theme, ui, system::webview, ui::widgets};
use gpui::Entity;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, ClipboardItem, Context, FocusHandle,
    FontWeight, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Stateful, Styled,
    Transformation, WeakEntity, Window, div, percentage, prelude::*, px,
};
use gpui_component::Sizable;
use gpui_component::input::{Input, InputEvent, InputState};
use kciktv_core::api_account::tv_login_url;
use kciktv_core::chat::events::short_event_name;
use kciktv_core::chat::{ChatClient, ChatListener, Publication};
use kciktv_core::http::UnauthorizedHandler;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

const CODE_TTL: Duration = Duration::from_secs(10 * 60);
const QR_MODULE: f32 = 6.;
const CODE_LEN: usize = 6;
const FIELD_H: f32 = 44.;

enum TvMsg {
    Subscribed(String),
    Setup,
    Status(String),
}

struct TvListener(Mutex<Sender<TvMsg>>);

impl TvListener {
    fn send(&self, m: TvMsg) {
        let _ = self.0.lock().unwrap().send(m);
    }
}

impl ChatListener for TvListener {
    fn auth_token(&self) -> Option<String> {
        None
    }
    fn user_id(&self) -> i64 {
        0
    }
    fn on_connected(&self) {
        self.send(TvMsg::Status(String::new()));
    }
    fn on_disconnected(&self, reason: String) {
        self.send(TvMsg::Status(
            tf("login_disconnected", &[&reason]).to_string(),
        ));
    }
    fn on_reconnecting(&self, attempt: u32, max: u32) {
        self.send(TvMsg::Status(
            tf("login_reconnecting", &[&attempt, &max]).to_string(),
        ));
    }
    fn on_max_retries_reached(&self) {
        self.send(TvMsg::Status(t("login_realtime_unreachable").to_string()));
    }
    fn on_subscribed(&self, channel: String) {
        self.send(TvMsg::Subscribed(channel));
    }
    fn on_event(&self, p: Publication) {
        let Some(event) = p.event.as_deref() else {
            return;
        };
        log::debug!("tv-setup event {event}");
        if short_event_name(event) == "SetupTvEvent" {
            self.send(TvMsg::Setup);
        }
    }
}

#[derive(Clone, PartialEq)]
enum Phase {
    /// Showing the code, listening for the approval.
    Waiting,
    /// Approved: trading the code for the token.
    Exchanging,
    Failed(String),
    Done,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Email,
    Qr,
    Browser,
    Token,
}

#[derive(Clone, PartialEq)]
enum TokenPhase {
    Idle,
    Checking,
    Failed(String),
}

/// Which code Kick asked for after the password.
#[derive(Clone, Copy, PartialEq, Debug)]
enum CodeKind {
    TwoFactor,
    Email,
}

#[derive(Clone, Copy, PartialEq)]
enum EmailBusy {
    SigningIn,
    Verifying,
    Resending,
    /// Kick gave a token: reading the account.
    Finishing,
}

#[derive(Clone, PartialEq)]
enum BrowserPhase {
    Idle,
    Waiting,
    /// It gave a token: reading the account.
    Checking,
    Failed(String),
}

pub struct LoginPage {
    root: WeakEntity<Root>,
    tab: Tab,
    token_input: Entity<InputState>,
    token_phase: TokenPhase,
    email_input: Entity<InputState>,
    password_input: Entity<InputState>,
    /// The code step, when Kick asked for one.
    code_kind: Option<CodeKind>,
    code: String,
    code_focus: FocusHandle,
    email_busy: Option<EmailBusy>,
    email_error: Option<String>,
    email_notice: Option<String>,
    /// The hidden browser's state, for the hint under the button.
    bridge: webview::Status,
    browser: BrowserPhase,
    _subs: Vec<gpui::Subscription>,
    client: Option<ChatClient>,
    uuid: String,
    code_tv: String,
    issued: Instant,
    /// Dark QR modules, row by row.
    qr: Vec<Vec<bool>>,
    subscribed: bool,
    status: Option<String>,
    phase: Phase,
}

fn new_code() -> (String, String) {
    let id = uuid::Uuid::new_v4();
    let code = 100_000 + (id.as_u128() >> 64) as u64 % 900_000;
    (id.to_string().to_uppercase(), code.to_string())
}

fn qr_modules(text: &str) -> Vec<Vec<bool>> {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return Vec::new();
    };
    let w = code.width();
    let colors = code.to_colors();
    colors
        .chunks(w)
        .map(|row| row.iter().map(|c| *c == qrcode::Color::Dark).collect())
        .collect()
}

/// Digits only, at most [`CODE_LEN`] (a pasted "123 456" or "123-456" too).
fn code_digits(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_digit)
        .take(CODE_LEN)
        .collect()
}

impl LoginPage {
    pub fn new(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("login_token_placeholder"))
                .masked(true)
        });
        let email_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("login_email_placeholder")));
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("login_password_placeholder"))
                .masked(true)
        });
        let subs = vec![
            cx.subscribe_in(
                &token_input,
                window,
                |page: &mut Self, _, event: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        page.sign_in_with_token(cx);
                    }
                },
            ),
            cx.subscribe_in(
                &email_input,
                window,
                |page: &mut Self, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => page
                        .password_input
                        .update(cx, |input, cx| input.focus(window, cx)),
                    InputEvent::Change => page.clear_email_error(cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &password_input,
                window,
                |page: &mut Self, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => page.sign_in_with_email(window, cx),
                    InputEvent::Change => page.clear_email_error(cx),
                    _ => {}
                },
            ),
        ];
        // Load Kick's page and Kasada while the user types.
        webview::warm_up();
        let (tx, rx) = channel();
        let client = ChatClient::new(
            rt::handle(),
            rt::http(),
            Arc::new(TvListener(Mutex::new(tx))),
        );
        client.connect();
        let mut page = LoginPage {
            root,
            tab: Tab::Email,
            token_input,
            token_phase: TokenPhase::Idle,
            email_input,
            password_input,
            code_kind: None,
            code: String::new(),
            code_focus: cx.focus_handle(),
            email_busy: None,
            email_error: None,
            email_notice: None,
            bridge: webview::status(),
            browser: BrowserPhase::Idle,
            _subs: subs,
            client: Some(client),
            uuid: String::new(),
            code_tv: String::new(),
            issued: Instant::now(),
            qr: Vec::new(),
            subscribed: false,
            status: Some(t("connecting_ellipsis").to_string()),
            phase: Phase::Waiting,
        };
        page.regenerate();
        Self::drain(rx, cx);
        page.email_input
            .update(cx, |input, cx| input.focus(window, cx));
        page.self_test(window, cx);
        page
    }

    /// Debug builds: `KCIKTV_LOGIN_SELFTEST` = `kasada` (fake sign-in, follow and clip to see if Kasada lets
    /// them through), `browser`, `tab=qr|browser|token` or `code=2fa|email`.
    fn self_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(debug_assertions) {
            return;
        }
        let Ok(test) = std::env::var("KCIKTV_LOGIN_SELFTEST") else {
            return;
        };
        log::info!("login self-test: {test}");
        match test.as_str() {
            "kasada" => {
                self.email_input.update(cx, |i, cx| {
                    i.set_value("kciktv.selftest@example.com", window, cx)
                });
                self.password_input
                    .update(cx, |i, cx| i.set_value("not-the-password-1", window, cx));
                self.sign_in_with_email(window, cx);
                let _ = rt::spawn(async {
                    use kciktv_core::Endpoint;
                    let http = rt::http();
                    let token = "Bearer 1|kciktv-selftest-not-a-token".to_string();
                    let follow = http
                        .send(
                            Endpoint::FollowChannel {
                                slug: "eddie".into(),
                                token: token.clone(),
                            }
                            .request(),
                        )
                        .await;
                    log::info!(
                        "self-test follow -> {:?}",
                        follow.as_ref().map(|r| (
                            r.status,
                            r.body.chars().take(160).collect::<String>(),
                            r.headers.iter().map(|h| h.name.clone()).collect::<Vec<_>>()
                        ))
                    );
                    let bridged = webview::kasada_fetch(
                        "POST",
                        "https://kick.com/api/v2/channels/eddie/follow",
                        vec![
                            ("Authorization".into(), token.clone()),
                            ("Accept".into(), "application/json".into()),
                            ("Content-Type".into(), "application/json".into()),
                        ],
                        Some("{}".into()),
                    )
                    .await;
                    log::info!(
                        "self-test follow in the bridge -> {:?}",
                        bridged
                            .as_ref()
                            .map(|r| (r.status, r.body.chars().take(160).collect::<String>()))
                    );
                    let clip = http
                        .send(
                            Endpoint::CreateClipDraft {
                                slug: "eddie".into(),
                                token,
                                body: r#"{"duration":180}"#.into(),
                            }
                            .request(),
                        )
                        .await;
                    log::info!(
                        "self-test clip -> {:?}",
                        clip.as_ref()
                            .map(|r| (r.status, r.body.chars().take(160).collect::<String>()))
                    );
                });
            }
            "browser" => {
                self.tab = Tab::Browser;
                self.open_browser(window, cx);
            }
            "tab=qr" => self.tab = Tab::Qr,
            "tab=browser" => self.tab = Tab::Browser,
            "tab=token" => self.tab = Tab::Token,
            "code=2fa" | "code=email" => {
                self.code_kind = Some(if test == "code=2fa" {
                    CodeKind::TwoFactor
                } else {
                    CodeKind::Email
                });
                self.code = "482".into();
                self.code_focus.focus(window);
            }
            _ => {}
        }
    }

    /// A new UUID and code; the old ones stop listening.
    fn regenerate(&mut self) {
        let Some(client) = &self.client else { return };
        if !self.uuid.is_empty() {
            client.unsubscribe_from_tv_setup(&self.uuid);
        }
        let (uuid, code) = new_code();
        client.subscribe_to_tv_setup(&uuid);
        log::info!("TV sign-in: listening on tv-setup-{uuid}");
        self.qr = qr_modules(&tv_login_url(&uuid, &code));
        self.uuid = uuid;
        self.code_tv = code;
        self.issued = Instant::now();
        self.subscribed = false;
        self.phase = Phase::Waiting;
    }

    fn drain(rx: Receiver<TvMsg>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut last_second = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let msgs: Vec<TvMsg> = rx.try_iter().collect();
                let alive = this.update(cx, |page, cx| {
                    let mut changed = false;
                    for m in msgs {
                        changed = true;
                        match m {
                            TvMsg::Subscribed(ch) => {
                                if ch == format!("tv-setup-{}", page.uuid) {
                                    log::info!("TV sign-in: subscribed to {ch}");
                                    page.subscribed = true;
                                }
                            }
                            TvMsg::Status(s) => page.status = (!s.is_empty()).then_some(s),
                            TvMsg::Setup => {
                                if page.phase == Phase::Waiting {
                                    log::info!("TV sign-in: approved, exchanging the code");
                                    page.exchange(cx);
                                }
                            }
                        }
                    }
                    if page.phase == Phase::Waiting && page.issued.elapsed() >= CODE_TTL {
                        page.regenerate();
                        changed = true;
                    }
                    // The QR tab's countdown ticks every second; the rest redraws on change.
                    let second = page.issued.elapsed().as_secs();
                    if second != last_second && page.tab == Tab::Qr {
                        last_second = second;
                        changed = true;
                    }
                    let bridge = webview::status();
                    if bridge != page.bridge {
                        page.bridge = bridge;
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                    page.phase != Phase::Done
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn exchange(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Exchanging;
        let (uuid, code) = (self.uuid.clone(), self.code_tv.clone());
        let work = rt::spawn(async move {
            let api = rt::api();
            let token = api.tv_link_authenticate(&uuid, &code).await?;
            let user = api.user_for_token(&token).await?;
            Ok::<_, kciktv_core::Error>((token, user))
        });
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |page, cx| {
                match result {
                    Some(Ok((token, user))) => {
                        crate::account::accounts::activate(&token, User::from_kick(&user), cx);
                        page.finish();
                        go(&root, Route::Home, cx);
                    }
                    Some(Err(e)) => {
                        log::warn!("TV sign-in failed: {e}");
                        page.phase = Phase::Failed(tf("login_failed_error", &[&e]).to_string());
                    }
                    None => page.phase = Phase::Failed(t("login_cancelled").to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Signed in by any method: the TV link stops listening.
    fn finish(&mut self) {
        self.phase = Phase::Done;
        if let Some(client) = self.client.take() {
            if !self.uuid.is_empty() {
                client.unsubscribe_from_tv_setup(&self.uuid);
            }
            client.disconnect();
        }
    }

    /// Reads the account behind `token` and signs in with it; `on_fail` gets the message.
    fn sign_in_with(
        &mut self,
        token: String,
        on_fail: fn(&mut Self, String),
        cx: &mut Context<Self>,
    ) {
        let check = rt::spawn({
            let token = token.clone();
            async move { rt::api().user_for_token(&token).await }
        });
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let result = check.await;
            let _ = this.update(cx, |page, cx| {
                match result {
                    Some(Ok(user)) if user.id.is_some() => {
                        crate::account::accounts::activate(&token, User::from_kick(&user), cx);
                        page.finish();
                        go(&root, Route::Home, cx);
                    }
                    Some(Ok(_)) => on_fail(page, t("login_token_unknown").to_string()),
                    Some(Err(e)) => on_fail(page, tf("login_failed_error", &[&e]).to_string()),
                    None => on_fail(page, t("login_cancelled").to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_email_error(&mut self, cx: &mut Context<Self>) {
        if self.email_error.take().is_some() {
            cx.notify();
        }
    }

    fn sign_in_with_email(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.email_busy.is_some() {
            return;
        }
        let email = self.email_input.read(cx).value().trim().to_string();
        let password = self.password_input.read(cx).value().to_string();
        if email.is_empty() || password.is_empty() {
            self.email_error = Some(t("login_fields_required").to_string());
            let empty = if email.is_empty() {
                &self.email_input
            } else {
                &self.password_input
            };
            empty.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        }
        self.send_login(EmailBusy::SigningIn, None, window, cx);
    }

    fn submit_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.email_busy.is_some() || self.code_kind.is_none() {
            return;
        }
        if self.code.len() != CODE_LEN {
            self.email_error = Some(t("enter_6_digit_code").to_string());
            cx.notify();
            return;
        }
        self.send_login(EmailBusy::Verifying, Some(self.code.clone()), window, cx);
    }

    /// Resends the emailed code: the same sign-in without a code makes Kick send a new one.
    fn resend_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.email_busy.is_none() {
            self.send_login(EmailBusy::Resending, None, window, cx);
        }
    }

    fn send_login(
        &mut self,
        busy: EmailBusy,
        code: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let email = self.email_input.read(cx).value().trim().to_string();
        let password = self.password_input.read(cx).value().to_string();
        self.email_busy = Some(busy);
        self.email_error = None;
        self.email_notice = None;
        cx.notify();
        let work =
            rt::spawn(
                async move { kasada::mobile_login(&email, &password, code.as_deref()).await },
            );
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.login_answered(busy, result, cx);
                // Typing goes to the digits as soon as they show.
                if page.code_kind.is_some() {
                    page.code_focus.focus(window);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn login_answered(
        &mut self,
        busy: EmailBusy,
        result: Option<Result<Login, String>>,
        cx: &mut Context<Self>,
    ) {
        self.email_busy = None;
        let in_code = self.code_kind.is_some();
        let login = match result {
            Some(Ok(login)) => login,
            Some(Err(e)) => {
                log::warn!("email sign-in: {e}");
                self.email_error = Some(tf("login_bridge_error", &[&e]).to_string());
                return;
            }
            None => {
                self.email_error = Some(t("login_cancelled").to_string());
                return;
            }
        };
        match login {
            Login::Token(token) => {
                log::info!("email sign-in: Kick gave a token");
                self.email_busy = Some(EmailBusy::Finishing);
                self.sign_in_with(
                    token,
                    |page, e| {
                        page.email_busy = None;
                        page.email_error = Some(e);
                    },
                    cx,
                );
            }
            Login::TwoFactor | Login::EmailCode => {
                let kind = if login == Login::TwoFactor {
                    CodeKind::TwoFactor
                } else {
                    CodeKind::Email
                };
                log::info!("email sign-in: Kick asks for a code ({kind:?})");
                if busy == EmailBusy::Verifying {
                    // Asked again after a code: the code was wrong.
                    self.email_error = Some(t("login_code_invalid").to_string());
                } else if busy == EmailBusy::Resending {
                    self.email_notice = Some(t("login_code_resent").to_string());
                }
                self.code_kind = Some(kind);
                self.code.clear();
            }
            Login::Invalid(message) => {
                log::info!(
                    "email sign-in refused: {}",
                    message.as_deref().unwrap_or("-")
                );
                self.email_error = Some(
                    if in_code {
                        t("login_code_invalid")
                    } else {
                        t("error_invalid_credentials")
                    }
                    .to_string(),
                );
                if in_code {
                    self.code.clear();
                }
            }
            Login::RateLimited(Some(secs)) => {
                self.email_error = Some(tf("login_rate_limited_secs", &[&secs]).to_string())
            }
            Login::RateLimited(None) => {
                self.email_error = Some(t("login_rate_limited").to_string())
            }
            Login::Blocked => self.email_error = Some(t("login_blocked").to_string()),
            Login::Failed(status, message) => {
                self.email_error = Some(match message {
                    Some(m) => tf("login_failed_detail", &[&status, &m]).to_string(),
                    None => tf("login_failed_code", &[&status]).to_string(),
                })
            }
        }
    }

    fn leave_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.code_kind = None;
        self.code.clear();
        self.email_error = None;
        self.email_notice = None;
        self.password_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn code_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        if self.email_busy.is_some() {
            return;
        }
        if (mods.secondary() || mods.control) && key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                let digits = code_digits(&text);
                if !digits.is_empty() {
                    self.code = digits;
                }
            }
        } else if key == "backspace" {
            self.code.pop();
        } else if key == "escape" {
            self.code.clear();
        } else if key == "enter" {
            self.submit_code(window, cx);
            return;
        } else if let Some(ch) = event
            .keystroke
            .key_char
            .as_deref()
            .and_then(|c| c.chars().next())
            .filter(char::is_ascii_digit)
        {
            if self.code.len() < CODE_LEN {
                self.code.push(ch);
            }
        } else {
            return;
        }
        self.email_error = None;
        cx.notify();
        // Submits as soon as the last digit is in, like Android.
        if self.code.len() == CODE_LEN {
            self.submit_code(window, cx);
        }
    }

    fn open_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.browser == BrowserPhase::Waiting || self.browser == BrowserPhase::Checking {
            return;
        }
        self.browser = BrowserPhase::Waiting;
        cx.notify();
        #[cfg(windows)]
        let near = crate::system::tray::hwnd(window).map(|h| h.0 as isize);
        #[cfg(not(windows))]
        let near = {
            let _ = window;
            None
        };
        let outcome = rt::spawn(webview::browser_sign_in(
            t("login_browser_window_title").to_string(),
            near,
        ));
        cx.spawn(async move |this, cx| {
            let outcome = outcome.await;
            let _ = this.update(cx, |page, cx| {
                match outcome {
                    Some(webview::BrowserOutcome::Token(token)) => {
                        page.browser = BrowserPhase::Checking;
                        page.sign_in_with(
                            token,
                            |page, e| page.browser = BrowserPhase::Failed(e),
                            cx,
                        );
                    }
                    Some(webview::BrowserOutcome::Closed) | None => {
                        page.browser = if page.browser == BrowserPhase::Waiting {
                            BrowserPhase::Idle
                        } else {
                            page.browser.clone()
                        };
                    }
                    Some(webview::BrowserOutcome::Failed(e)) => {
                        page.browser =
                            BrowserPhase::Failed(tf("login_bridge_error", &[&e]).to_string())
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sign_in_with_token(&mut self, cx: &mut Context<Self>) {
        if self.token_phase == TokenPhase::Checking {
            return;
        }
        let token = clean_pasted_token(&self.token_input.read(cx).value());
        if token.is_empty() {
            self.token_phase = TokenPhase::Failed(t("login_token_empty").to_string());
            cx.notify();
            return;
        }
        self.token_phase = TokenPhase::Checking;
        cx.notify();
        let check = rt::spawn({
            let token = token.clone();
            async move { rt::api().user_for_token(&token).await }
        });
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let result = check.await;
            let _ = this.update(cx, |page, cx| {
                page.token_phase = match result {
                    Some(Ok(user)) if user.id.is_some() => {
                        crate::account::accounts::activate(&token, User::from_kick(&user), cx);
                        page.finish();
                        go(&root, Route::Home, cx);
                        TokenPhase::Idle
                    }
                    Some(Ok(_)) => TokenPhase::Failed(t("login_token_unknown").to_string()),
                    Some(Err(e)) if e.status() == Some(429) => {
                        TokenPhase::Failed(t("login_token_rate_limited").to_string())
                    }
                    Some(Err(e)) if matches!(e.status(), Some(401 | 403)) => {
                        TokenPhase::Failed(t("login_token_rejected").to_string())
                    }
                    Some(Err(e)) => {
                        TokenPhase::Failed(tf("login_token_check_failed", &[&e]).to_string())
                    }
                    None => TokenPhase::Failed(t("login_token_cancelled").to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn email_view(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(kind) = self.code_kind {
            return self.code_view(kind, window, cx);
        }
        let busy = self.email_busy;
        let button = match busy {
            Some(EmailBusy::Finishing) => {
                accent_button("email-sign-in", None, t("login_finishing"), true)
            }
            Some(_) => accent_button("email-sign-in", None, t("logging_in"), true),
            None => accent_button("email-sign-in", Some("log-in"), t("sign_in"), false).on_click(
                cx.listener(|page, _: &ClickEvent, window, cx| page.sign_in_with_email(window, cx)),
            ),
        };
        let mut parts: Vec<AnyElement> = vec![
            card_head(
                "at-sign",
                t("login_email_title"),
                Some(t("login_email_caption")),
            )
            .into_any_element(),
            field(
                t("email_or_username_label"),
                glass_input(&self.email_input, "at-sign", false),
            )
            .into_any_element(),
            field(
                t("password_label"),
                glass_input(&self.password_input, "lock", true),
            )
            .into_any_element(),
        ];
        parts.extend(
            self.email_error
                .clone()
                .map(|e| widgets::error_note(e).into_any_element()),
        );
        parts.push(div().pt(px(4.)).child(button).into_any_element());
        parts.extend(self.bridge_line());
        parts.push(or_divider().into_any_element());
        parts.push(
            div()
                .id("email-to-browser")
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .h(px(40.))
                .rounded_full()
                .text_sm()
                .text_color(theme::muted())
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                .child(ui::icon("globe", 16.).text_color(theme::accent()))
                .child(t("login_or_browser"))
                .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                    page.tab = Tab::Browser;
                    cx.notify();
                }))
                .into_any_element(),
        );
        widgets::stack(theme::S4, parts).into_any_element()
    }

    fn bridge_line(&self) -> Option<AnyElement> {
        let line = |icon: AnyElement, text: SharedString, color: gpui::Rgba| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .text_xs()
                .text_color(color)
                .child(icon)
                .child(text)
                .into_any_element()
        };
        match &self.bridge {
            webview::Status::Idle => None,
            webview::Status::Loading => Some(line(
                ui::spinner("bridge-spin", 13.).into_any_element(),
                t("login_bridge_loading"),
                theme::dim(),
            )),
            webview::Status::Ready { .. } => Some(line(
                ui::icon("shield-check", 13.)
                    .text_color(theme::accent())
                    .into_any_element(),
                t("login_bridge_ready"),
                theme::dim(),
            )),
            webview::Status::Failed(e) => Some(
                widgets::notice(
                    "triangle-alert",
                    theme::warning(),
                    tf("login_bridge_failed", &[e]),
                )
                .into_any_element(),
            ),
        }
    }

    fn code_view(&self, kind: CodeKind, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (title, desc) = match kind {
            CodeKind::TwoFactor => (t("verify_2fa_title"), t("verify_2fa_desc")),
            CodeKind::Email => (t("otp_required_title"), t("otp_required_desc")),
        };
        let focused = self.code_focus.is_focused(window);
        let busy = self.email_busy;
        let focus = self.code_focus.clone();
        let digits = div()
            .id("code-digits")
            .track_focus(&self.code_focus)
            .on_key_down(cx.listener(|page, event: &KeyDownEvent, window, cx| {
                page.code_key(event, window, cx)
            }))
            .on_click(move |_, window, _| focus.focus(window))
            .flex()
            .justify_center()
            .cursor_text()
            .child(code_input_boxes(&self.code, focused && busy.is_none()));
        let button = match busy {
            Some(EmailBusy::Verifying) => accent_button("code-verify", None, t("verifying"), true),
            Some(EmailBusy::Finishing) => {
                accent_button("code-verify", None, t("login_finishing"), true)
            }
            _ => accent_button(
                "code-verify",
                Some("shield-check"),
                t("login_verify"),
                false,
            )
            .on_click(cx.listener(|page, _: &ClickEvent, window, cx| page.submit_code(window, cx))),
        };
        let mut actions = div().flex().flex_wrap().justify_center().gap(px(theme::S2));
        if kind == CodeKind::Email {
            actions =
                actions.child(if busy == Some(EmailBusy::Resending) {
                    widgets::busy_button("code-resend", t("login_resending")).into_any_element()
                } else {
                    widgets::button_icon("code-resend", Some("refresh-cw"), t("login_resend_code"))
                        .on_click(cx.listener(|page, _: &ClickEvent, window, cx| {
                            page.resend_code(window, cx)
                        }))
                        .into_any_element()
                });
        }
        actions = actions.child(
            widgets::ghost_button("code-back", Some("arrow-left"), t("back")).on_click(
                cx.listener(|page, _: &ClickEvent, window, cx| page.leave_code(window, cx)),
            ),
        );
        let mut parts: Vec<AnyElement> = vec![
            card_head(
                if kind == CodeKind::Email {
                    "inbox"
                } else {
                    "shield-check"
                },
                title,
                Some(desc),
            )
            .into_any_element(),
            digits.into_any_element(),
            div()
                .flex()
                .justify_center()
                .text_xs()
                .text_color(theme::dim())
                .child(t("login_code_hint"))
                .into_any_element(),
        ];
        parts.extend(
            self.email_error
                .clone()
                .map(|e| widgets::error_note(e).into_any_element()),
        );
        parts.extend(
            self.email_notice
                .clone()
                .map(|n| widgets::notice("circle-check", theme::accent(), n).into_any_element()),
        );
        parts.push(button.into_any_element());
        parts.push(actions.into_any_element());
        widgets::stack(theme::S4, parts).into_any_element()
    }

    fn browser_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let button: AnyElement = match &self.browser {
            BrowserPhase::Waiting => div()
                .flex()
                .flex_col()
                .gap(px(theme::S2))
                .child(accent_button(
                    "browser-open",
                    None,
                    t("login_browser_waiting"),
                    true,
                ))
                .child(
                    widgets::button_icon("browser-close", Some("x"), t("login_browser_close"))
                        .h(px(40.))
                        .on_click(|_, _, _| webview::close_browser_sign_in()),
                )
                .into_any_element(),
            BrowserPhase::Checking => {
                accent_button("browser-open", None, t("login_finishing"), true).into_any_element()
            }
            BrowserPhase::Idle | BrowserPhase::Failed(_) => accent_button(
                "browser-open",
                Some("external-link"),
                t("login_browser_open"),
                false,
            )
            .on_click(cx.listener(|page, _: &ClickEvent, window, cx| page.open_browser(window, cx)))
            .into_any_element(),
        };
        let mut parts: Vec<AnyElement> = vec![
            card_head(
                "globe",
                t("login_browser_title"),
                Some(t("login_browser_caption")),
            )
            .into_any_element(),
            steps(&[
                t("login_browser_step1"),
                t("login_browser_step2"),
                t("login_browser_step3"),
            ])
            .into_any_element(),
        ];
        if let BrowserPhase::Failed(e) = &self.browser {
            parts.push(widgets::error_note(e.clone()).into_any_element());
        }
        parts.push(button);
        parts.push(
            widgets::notice("lock", theme::info(), t("login_browser_private")).into_any_element(),
        );
        widgets::stack(theme::S4, parts).into_any_element()
    }

    fn token_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let checking = matches!(self.token_phase, TokenPhase::Checking);
        let status: Option<AnyElement> = match &self.token_phase {
            TokenPhase::Idle | TokenPhase::Checking => None,
            TokenPhase::Failed(e) => Some(widgets::error_note(e.clone()).into_any_element()),
        };
        let mut parts: Vec<AnyElement> = vec![
            card_head("key-round", t("login_token_title"), None).into_any_element(),
            steps(&[
                t("login_token_step1"),
                t("login_token_step2"),
                t("login_token_step3"),
            ])
            .into_any_element(),
            glass_input(&self.token_input, "key-round", false).into_any_element(),
            if checking {
                accent_button("token-sign-in", None, t("login_token_checking"), true)
                    .into_any_element()
            } else {
                accent_button("token-sign-in", Some("log-in"), t("sign_in"), false)
                    .on_click(
                        cx.listener(|page, _: &ClickEvent, _, cx| page.sign_in_with_token(cx)),
                    )
                    .into_any_element()
            },
        ];
        parts.extend(status);
        parts.push(
            widgets::notice("lock", theme::info(), t("login_token_private")).into_any_element(),
        );
        widgets::stack(theme::S4, parts).into_any_element()
    }

    fn qr_view(&self) -> AnyElement {
        let mut grid = div()
            .flex()
            .flex_col()
            .p(px(QR_MODULE * 3.))
            .bg(gpui::white())
            .rounded(px(theme::R_LG + 2.));
        for row in &self.qr {
            let mut line = div().flex().h(px(QR_MODULE));
            // Runs of one colour as one box: far fewer elements than a box per module.
            let mut i = 0;
            while i < row.len() {
                let dark = row[i];
                let mut n = 1;
                while i + n < row.len() && row[i + n] == dark {
                    n += 1;
                }
                let run = div().w(px(QR_MODULE * n as f32)).h_full();
                line = line.child(if dark { run.bg(gpui::black()) } else { run });
                i += n;
            }
            grid = grid.child(line);
        }
        theme::glass_card_r(theme::R_LG + 10.)
            .p(px(10.))
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.3),
                offset: gpui::point(px(0.), px(10.)),
                blur_radius: px(36.),
                spread_radius: px(-8.),
            }])
            .child(grid)
            .into_any_element()
    }

    fn qr_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let url = tv_login_url(&self.uuid, &self.code_tv);
        let left = CODE_TTL.saturating_sub(self.issued.elapsed()).as_secs();

        let state_line: AnyElement = match &self.phase {
            Phase::Waiting => div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .text_sm()
                .text_color(theme::muted())
                .child(ui::spinner("login-wait", 16.))
                .child(if self.subscribed {
                    tf(
                        "login_waiting",
                        &[&format!("{}:{:02}", left / 60, left % 60)],
                    )
                    .to_string()
                } else {
                    self.status
                        .clone()
                        .unwrap_or_else(|| t("connecting_ellipsis").to_string())
                })
                .into_any_element(),
            Phase::Exchanging => {
                widgets::notice("circle-check", theme::accent(), t("login_approved"))
                    .into_any_element()
            }
            Phase::Failed(e) => widgets::error_note(e.clone()).into_any_element(),
            Phase::Done => widgets::notice("circle-check", theme::accent(), t("login_signed_in"))
                .into_any_element(),
        };

        let link_url = url.clone();
        let copy_url = url.clone();
        let info = div()
            .flex()
            .flex_col()
            .flex_1()
            .flex_basis(px(320.))
            .min_w(px(300.))
            .gap(px(theme::S4))
            .child(steps(&[
                t("login_tv_step1"),
                t("login_tv_step2"),
                t("login_tv_step3"),
            ]))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S2))
                    .child(widgets::caps_label(t("login_your_code")))
                    .child(code_boxes(&self.code_tv)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S2))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::dim())
                            .child(t("login_open_link_hint")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .h(px(38.))
                            .pl(px(14.))
                            .pr(px(2.))
                            .rounded_full()
                            .bg(theme::field())
                            .border_1()
                            .border_color(theme::edge())
                            .child(ui::icon("link", 14.).text_color(theme::dim()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme::FONT_MONO)
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .child(url),
                            )
                            .child(
                                widgets::icon_button("copy-link", "copy", t("copy_link"))
                                    .size(px(32.))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_url.clone(),
                                        ))
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::S2))
                    .child(
                        widgets::button_icon(
                            "open-link",
                            Some("external-link"),
                            t("open_in_browser"),
                        )
                        .on_click(move |_, _, cx| cx.open_url(&link_url)),
                    )
                    .child(
                        widgets::button_icon("new-code", Some("refresh-cw"), t("login_new_code"))
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                                page.regenerate();
                                cx.notify();
                            })),
                    ),
            )
            .child(state_line);

        // A bar under the QR runs down until the code renews.
        let qr = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(theme::S3))
            .items_center()
            .child(self.qr_view())
            .child(div().w(px(QR_MODULE * (self.qr.len() as f32 + 6.))).child(
                crate::account::rewards::accent_bar(left as f32 / CODE_TTL.as_secs() as f32, 4.),
            ));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(40.))
            .child(qr)
            .child(info)
            .into_any_element()
    }

    fn tabs(&self, cx: &mut Context<Self>) -> gpui::Div {
        let tab = self.tab;
        let segment = |id: &'static str, icon: &'static str, label: SharedString, which: Tab| {
            let active = tab == which;
            div()
                .id(id)
                .relative()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .h(px(36.))
                .px(px(10.))
                .rounded_full()
                .border_1()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(theme::sheen(0.17), 0.),
                        gpui::linear_color_stop(theme::sheen(0.08), 1.),
                    ))
                    .border_color(theme::ink(0.16))
                    .text_color(theme::text())
                    .shadow(vec![gpui::BoxShadow {
                        color: theme::alpha(0x000000, 0.3),
                        offset: gpui::point(px(0.), px(3.)),
                        blur_radius: px(12.),
                        spread_radius: px(-4.),
                    }])
                    .child(theme::rim(18.))
                })
                .when(!active, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(theme::muted())
                        .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                })
                .child(ui::icon(icon, 15.).text_color(if active {
                    theme::accent()
                } else {
                    theme::muted()
                }))
                .child(div().whitespace_nowrap().child(label))
                .on_click(cx.listener(move |page, _: &ClickEvent, window, cx| {
                    page.tab = which;
                    match which {
                        Tab::Token => page
                            .token_input
                            .update(cx, |input, cx| input.focus(window, cx)),
                        Tab::Email if page.code_kind.is_some() => page.code_focus.focus(window),
                        Tab::Email => page
                            .email_input
                            .update(cx, |input, cx| input.focus(window, cx)),
                        _ => {}
                    }
                    cx.notify();
                }))
        };
        div()
            .relative()
            .flex()
            .w(px(600.))
            .max_w_full()
            .p(px(4.))
            .gap(px(4.))
            .rounded_full()
            .bg(theme::field())
            .border_1()
            .border_color(theme::edge())
            .child(theme::rim(22.))
            .child(segment(
                "login-tab-email",
                "at-sign",
                t("login_tab_email"),
                Tab::Email,
            ))
            .child(segment(
                "login-tab-qr",
                "qr-code",
                t("login_tab_qr"),
                Tab::Qr,
            ))
            .child(segment(
                "login-tab-browser",
                "globe",
                t("login_tab_browser"),
                Tab::Browser,
            ))
            .child(segment(
                "login-tab-token",
                "key-round",
                t("login_tab_token"),
                Tab::Token,
            ))
    }
}

/// A title and caption heading each tab's card.
fn card_head(_icon: &str, title: SharedString, caption: Option<SharedString>) -> gpui::Div {
    div().flex().items_center().gap(px(theme::S3 + 2.)).child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(3.))
            .min_w_0()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
            .when_some(caption, |d, c| {
                d.child(div().text_sm().text_color(theme::muted()).child(c))
            }),
    )
}

fn field(label: SharedString, input: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(
            div()
                .pl(px(4.))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::muted())
                .child(label),
        )
        .child(input)
}

/// A sunken glass text field (green ring when focused, from the component theme).
pub(crate) fn glass_input(state: &Entity<InputState>, icon: &str, password: bool) -> Input {
    // Large: 44 px, the height of the card's button.
    let input = Input::new(state)
        .prefix(ui::icon(icon, 16.).text_color(theme::dim()))
        .large()
        .rounded(px(14.))
        .px(px(14.));
    if password { input.mask_toggle() } else { input }
}

/// A card's main action in Kick green; while `busy`, a spinner and not clickable.
pub(crate) fn accent_button(
    id: &'static str,
    icon: Option<&'static str>,
    label: SharedString,
    busy: bool,
) -> Stateful<gpui::Div> {
    let b = div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .w_full()
        .h(px(FIELD_H))
        .rounded_full()
        .bg(theme::accent_fill())
        .text_color(theme::on_accent())
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD);
    if busy {
        b.opacity(0.88)
            .cursor_default()
            .child(dark_spinner(id))
            .child(label)
    } else {
        b.cursor_pointer()
            .hover(|s| s.bg(theme::accent_fill_hover()))
            .active(|s| s.bg(gpui::rgb(theme::shade(theme::accent_hex(), -0.14))))
            .when_some(icon, |b, name| {
                b.child(ui::icon(name, 17.).text_color(theme::on_accent()))
            })
            .child(label)
    }
}

/// [`ui::spinner`] in the dark ink of accent buttons.
fn dark_spinner(id: &'static str) -> impl IntoElement {
    ui::icon("loader-circle", 17.)
        .text_color(theme::on_accent())
        .with_animation(
            gpui::ElementId::NamedChild(Box::new(id.into()), "spin".into()),
            Animation::new(Duration::from_millis(900)).repeat(),
            |this, delta| this.with_transformation(Transformation::rotate(percentage(delta))),
        )
}

fn or_divider() -> gpui::Div {
    let line = || div().flex_1().h(px(1.)).bg(theme::edge());
    div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .child(line())
        .child(
            div()
                .text_xs()
                .text_color(theme::dim())
                .child(t("login_or")),
        )
        .child(line())
}

/// Numbered steps; a leading "1. " in the text is dropped (the number is drawn in a disc).
fn steps(lines: &[SharedString]) -> gpui::Div {
    widgets::stack(
        10.,
        lines.iter().enumerate().map(|(i, line)| {
            let text = line
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches('.')
                .trim_start()
                .to_string();
            div()
                .relative()
                .pl(px(32.))
                .min_h(px(22.))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(22.))
                        .rounded_full()
                        .bg(gpui::linear_gradient(
                            160.,
                            gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.26), 0.),
                            gpui::linear_color_stop(theme::alpha(theme::accent_hex(), 0.08), 1.),
                        ))
                        .border_1()
                        .border_color(theme::alpha(theme::accent_hex(), 0.35))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent())
                        .child(format!("{}", i + 1)),
                )
                .child(
                    div()
                        .pt(px(2.))
                        .text_sm()
                        .text_color(theme::muted())
                        .child(text),
                )
                .into_any_element()
        }),
    )
}

/// One glass code digit; `lit` marks the focused slot.
fn glass_digit(ch: Option<char>, lit: bool) -> gpui::Div {
    let filled = ch.is_some();
    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(48.))
        .h(px(58.))
        .rounded(px(13.))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(
                theme::alpha(theme::accent_hex(), if filled || lit { 0.14 } else { 0.05 }),
                0.,
            ),
            gpui::linear_color_stop(theme::sheen(0.025), 1.),
        ))
        .border_1()
        .border_color(if lit {
            theme::alpha(theme::accent_hex(), 0.85)
        } else if filled {
            theme::alpha(theme::accent_hex(), 0.32)
        } else {
            theme::edge_strong()
        })
        .shadow(vec![gpui::BoxShadow {
            color: theme::alpha(
                theme::accent_hex(),
                if lit {
                    0.28
                } else if filled {
                    0.12
                } else {
                    0.
                },
            ),
            offset: gpui::point(px(0.), px(4.)),
            blur_radius: px(if lit { 18. } else { 14. }),
            spread_radius: px(-4.),
        }])
        .child(if filled {
            accent_rim(13.)
        } else {
            theme::rim(13.)
        })
        .font_family(theme::FONT_MONO)
        .text_size(px(26.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme::accent())
        .when_some(ch, |d, c| d.child(c.to_string()))
        .when(lit && !filled, |d| {
            d.child(
                div()
                    .w(px(2.))
                    .h(px(26.))
                    .rounded_full()
                    .bg(theme::accent()),
            )
        })
}

/// The code being typed, the next digit lit while focused.
fn code_input_boxes(code: &str, focused: bool) -> gpui::Div {
    let chars: Vec<char> = code.chars().collect();
    let mut row = div().flex().items_center().gap(px(8.));
    for i in 0..CODE_LEN {
        if i == CODE_LEN / 2 {
            row = row.child(div().w(px(8.)).h(px(2.)).rounded_full().bg(theme::dim()));
        }
        let lit = focused && (i == chars.len() || (i == CODE_LEN - 1 && chars.len() == CODE_LEN));
        row = row.child(glass_digit(chars.get(i).copied(), lit));
    }
    row
}

fn code_boxes(code: &str) -> gpui::Div {
    let mut row = div().flex().items_center().gap(px(6.));
    for (i, ch) in code.chars().enumerate() {
        if i == 3 {
            row = row.child(div().w(px(8.)).h(px(2.)).rounded_full().bg(theme::dim()));
        }
        row = row.child(glass_digit(Some(ch), false).w(px(44.)).h(px(54.)));
    }
    row
}

/// A 1 px green highlight along the top edge, fading out to the corners (the parent is relative).
fn accent_rim(radius: f32) -> gpui::Div {
    let inset = (radius * 0.7).max(4.);
    let (clear, lit) = (theme::alpha(0x8dff5c, 0.), theme::alpha(0x8dff5c, 0.75));
    div()
        .absolute()
        .top(px(-1.))
        .left(px(inset))
        .right(px(inset))
        .h(px(1.))
        .flex()
        .child(div().flex_1().h_full().bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(clear, 0.),
            gpui::linear_color_stop(lit, 1.),
        )))
        .child(div().flex_1().h_full().bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(lit, 0.),
            gpui::linear_color_stop(clear, 1.),
        )))
}

impl Drop for LoginPage {
    fn drop(&mut self) {
        if let Some(client) = self.client.take() {
            if !self.uuid.is_empty() {
                client.unsubscribe_from_tv_setup(&self.uuid);
            }
            client.disconnect();
        }
        // Leaving the page while the sign-in window waits closes it.
        if self.browser == BrowserPhase::Waiting {
            webview::close_browser_sign_in();
        }
    }
}

impl Render for LoginPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab;
        let header = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(theme::S3))
            .child(
                div()
                    .rounded(px(16.))
                    .shadow(vec![gpui::BoxShadow {
                        color: theme::alpha(0x000000, 0.3),
                        offset: gpui::point(px(0.), px(8.)),
                        blur_radius: px(30.),
                        spread_radius: px(-6.),
                    }])
                    .child(
                        gpui::img(crate::pages::about::app_icon())
                            .size(px(60.))
                            .rounded(px(16.)),
                    ),
            )
            .child(
                div()
                    .pt(px(4.))
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(t("login_tv_title")),
            )
            .child(self.tabs(cx));
        let adding = session::user()
            .filter(|_| session::signed_in())
            .map(|user| {
                widgets::notice(
                    "users",
                    theme::info(),
                    tf("login_adding_account", &[&user.username]),
                )
            });
        let (body, key): (AnyElement, &'static str) = match tab {
            Tab::Email => (
                self.email_view(window, cx),
                if self.code_kind.is_some() {
                    "login-body-code"
                } else {
                    "login-body-email"
                },
            ),
            Tab::Qr => (self.qr_tab(cx), "login-body-qr"),
            Tab::Browser => (self.browser_view(cx), "login-body-browser"),
            Tab::Token => (self.token_view(cx), "login-body-token"),
        };
        let card = theme::glass_card_r(theme::R_PANEL + 8.)
            .w(px(if tab == Tab::Qr { 860. } else { 520. }))
            .max_w_full()
            .p(px(theme::S8 + 4.))
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.3),
                offset: gpui::point(px(0.), px(-6.)),
                blur_radius: px(48.),
                spread_radius: px(-12.),
            }])
            .child(widgets::stack(
                theme::S4,
                adding
                    .map(|a| a.into_any_element())
                    .into_iter()
                    .chain([widgets::fade_in_col(key, body)]),
            ));
        div()
            .id("login-page")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S6))
                    .px(px(theme::S6))
                    .py(px(40.))
                    .child(header)
                    .child(div().flex().flex_none().justify_center().child(card)),
            )
    }
}

/// Set by the HTTP client when Kick rejects a token; checked on the UI thread.
static REJECTED: AtomicBool = AtomicBool::new(false);
static REJECTED_HEADER: Mutex<Option<String>> = Mutex::new(None);

struct OnUnauthorized;

impl UnauthorizedHandler for OnUnauthorized {
    fn on_unauthorized(&self, auth_header: Option<String>, url: String) {
        log::warn!("Kick rejected the token ({url})");
        *REJECTED_HEADER.lock().unwrap() = auth_header;
        REJECTED.store(true, Ordering::Release);
    }
}

fn same_token(header: Option<&str>, token: Option<&str>) -> bool {
    let strip = |s: &str| s.trim().trim_start_matches("Bearer ").trim().to_string();
    match (header, token) {
        (Some(h), Some(t)) => strip(h) == strip(t),
        _ => false,
    }
}

/// Signs the active account out here and on disk; the next saved account, if any, takes over.
pub fn sign_out(cx: &mut App) {
    crate::account::accounts::sign_out_active(cx);
}

/// Checks the active token now (after switching accounts).
pub fn check_session(cx: &mut App) {
    validate(0, cx);
}

/// Checks the token with `api/v1/user`: valid fills in the user, 401 signs out, a network error retries later.
fn validate(attempt: u32, cx: &mut App) {
    let Some(token) = session::token() else {
        return;
    };
    let check = rt::spawn({
        let token = token.clone();
        async move { rt::api().user_for_token(&token).await }
    });
    cx.spawn(async move |cx| {
        let result = check.await;
        let retry = cx
            .update(|cx| {
                // Signed out or switched accounts meanwhile: nothing to do.
                if session::token().as_deref() != Some(token.as_str()) {
                    return false;
                }
                match result {
                    // Kick answers a dead token with `200 {}`.
                    Some(Ok(user)) if user.id.is_none() => {
                        log::warn!("the saved sign-in is no longer valid (no user)");
                        sign_out(cx);
                        false
                    }
                    Some(Ok(user)) => {
                        let user = User::from_kick(&user);
                        crate::account::accounts::remember(&token, &user);
                        session::set_user(Some(user));
                        cx.refresh_windows();
                        false
                    }
                    Some(Err(e)) if e.status() == Some(401) => {
                        log::warn!("the saved sign-in is no longer valid");
                        sign_out(cx);
                        false
                    }
                    Some(Err(e)) => {
                        log::warn!("checking the sign-in failed: {e}");
                        true
                    }
                    None => false,
                }
            })
            .unwrap_or(false);
        if retry && attempt < 5 {
            cx.background_executor()
                .timer(Duration::from_secs(20))
                .await;
            let _ = cx.update(|cx| validate(attempt + 1, cx));
        }
    })
    .detach();
}

/// Restores the saved token at start and watches for Kick rejecting it later.
pub fn restore(root: WeakEntity<Root>, cx: &mut App) {
    crate::system::discord::start(root.clone(), cx);
    crate::system::presence::start(root, cx);
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        rt::http().set_unauthorized_handler(Some(Arc::new(OnUnauthorized)));
    });
    // Calls that hit a Kasada challenge retry through the hidden browser.
    kasada::install();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if !REJECTED.swap(false, Ordering::AcqRel) {
                continue;
            }
            let header = REJECTED_HEADER.lock().unwrap().take();
            if !same_token(header.as_deref(), session::token().as_deref()) {
                continue;
            }
            // One 401 can be a single endpoint's quirk: the session check decides.
            if cx.update(|cx| validate(5, cx)).is_err() {
                return;
            }
        }
    })
    .detach();

    if let Some(token) = session::load_saved_token() {
        log::info!("restoring the saved sign-in");
        // The name and picture from the account list until Kick confirms the token.
        let user = crate::account::accounts::user_for_token(&token);
        session::set(Some(token), user);
        validate(0, cx);
        cx.refresh_windows();
    } else if kciktv_core::http::demo_server().is_some() {
        // Demo mode (screenshots against a local made-up Kick): signed in as its made-up user.
        const DEMO_TOKEN: &str = "demo";
        let check = rt::spawn(async { rt::api().user_for_token(DEMO_TOKEN).await });
        cx.spawn(async move |cx| {
            if let Some(Ok(user)) = check.await {
                if user.id.is_some() {
                    let _ = cx.update(|cx| {
                        crate::account::accounts::activate(DEMO_TOKEN, User::from_kick(&user), cx)
                    });
                }
            }
        })
        .detach();
    }
}

/// "Sign in", or the signed-in user's name and avatar with the account menu.
pub fn account_button(root: WeakEntity<Root>, cx: &mut App) -> AnyElement {
    crate::account::account_menu::account_button(root, cx)
}

/// Reduces a pasted `session_token` cookie (URL-encoded, maybe quoted, named or `Bearer `) to the bare token.
fn clean_pasted_token(text: &str) -> String {
    let mut t = text
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == ';')
        .trim();
    if let Some(rest) = t.strip_prefix("session_token=") {
        t = rest;
    }
    if let Some(rest) = t.strip_prefix("Bearer ") {
        t = rest;
    }
    let bytes = t.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_tokens() {
        let (uuid, code) = new_code();
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid, uuid.to_uppercase());
        assert_eq!(code.len(), 6);
        assert!(!qr_modules(&tv_login_url(&uuid, &code)).is_empty());
        assert!(same_token(Some("Bearer abc"), Some("abc")));
        assert!(!same_token(Some("Bearer abc"), Some("Bearer xyz")));
        assert!(!same_token(None, Some("abc")));
        assert_eq!(clean_pasted_token(" \"123%7Cabc\" "), "123|abc");
        assert_eq!(clean_pasted_token("session_token=1%7Cx;"), "1|x");
        assert_eq!(clean_pasted_token("Bearer 5|y"), "5|y");
        assert_eq!(clean_pasted_token("a%7"), "a%7");
    }
}
