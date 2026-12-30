//! The app lock gate, the window's top view: with the lock on, only the lock screen shows until the user
//! is verified (before the vault opens at start, and on re-lock). It can always reset the vault, so nobody is
//! locked out.

use crate::system::i18n::{t, tf};
use crate::system::launch::Launch;
use crate::root::Root;
use crate::account::vault::{self, LockError, Method};
use crate::{ui::theme, ui::titlebar, ui, ui::widgets};
use gpui::{
    AnyWindowHandle, App, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement,
    Pixels, Point, Render, SharedString, Styled, Subscription, WeakEntity, Window, div, img,
    prelude::*, px,
};
use gpui_component::WindowExt;
use gpui_component::input::{InputEvent, InputState};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

static LOCKED: AtomicBool = AtomicBool::new(false);
/// Keystrokes in any app window, counted as use for the auto-lock.
static KEYS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CURRENT: std::cell::RefCell<Option<WeakEntity<Gate>>> = const { std::cell::RefCell::new(None) };
}

pub fn is_locked() -> bool {
    LOCKED.load(Ordering::Acquire)
}

fn current() -> Option<Entity<Gate>> {
    CURRENT.with(|c| c.borrow().as_ref().and_then(|w| w.upgrade()))
}

/// What the lock screen asks for.
#[derive(Clone, PartialEq)]
enum Screen {
    /// The vault is locked: the lock's method opens it.
    Locked,
    /// The vault key can't be reached (see [`vault::Start::Unavailable`]).
    Unavailable(String),
}

pub struct Gate {
    window: AnyWindowHandle,
    /// The app, built on the first unlock and kept through re-locks (a stream keeps playing, unseen).
    root: Option<Entity<Root>>,
    /// What the command line asked to open, until the app is built.
    launch: Option<Launch>,
    /// `None` while unlocked.
    screen: Option<Screen>,
    password: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
    confirm_reset: bool,
    /// For the auto-lock: the last input, and the mouse and key count it was seen at.
    last_use: Instant,
    last_mouse: Point<Pixels>,
    seen_keys: u64,
    _subs: Vec<Subscription>,
}

impl Gate {
    /// `start` is how the vault came up ([`vault::start`]); `launch` opens once the app is built.
    pub fn new(
        start: vault::Start,
        launch: Option<Launch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        CURRENT.with(|c| *c.borrow_mut() = Some(cx.entity().downgrade()));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t("lock_password"))
        });
        let subs = vec![
            cx.subscribe_in(
                &password,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.unlock(window, cx);
                    }
                },
            ),
            cx.observe_keystrokes(|_, _, _, _| {
                KEYS.fetch_add(1, Ordering::Relaxed);
            }),
        ];
        let screen = match start {
            vault::Start::Open => None,
            vault::Start::Locked => Some(Screen::Locked),
            vault::Start::Unavailable(e) => {
                log::warn!("vault: {e}");
                Some(Screen::Unavailable(e))
            }
        };
        let mut gate = Gate {
            window: window.window_handle(),
            root: None,
            launch,
            screen,
            password,
            busy: false,
            error: None,
            confirm_reset: false,
            last_use: Instant::now(),
            last_mouse: window.mouse_position(),
            seen_keys: 0,
            _subs: subs,
        };
        if gate.screen.is_none() {
            gate.enter(window, cx);
        } else {
            LOCKED.store(true, Ordering::Release);
            if gate.screen == Some(Screen::Locked) && vault::method() == Method::Os {
                // The system prompt right away, once the window is up and in front.
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(450))
                        .await;
                    let _ = this.update_in(cx, |gate, window, cx| gate.unlock(window, cx));
                })
                .detach();
            } else {
                gate.password.update(cx, |p, cx| p.focus(window, cx));
            }
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if this
                    .update_in(cx, |gate, window, cx| gate.tick(window, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        gate
    }

    /// Past the lock: builds the app the first time (restoring sign-in, starting services), else shows it again.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        LOCKED.store(false, Ordering::Release);
        self.screen = None;
        self.busy = false;
        self.error = None;
        self.confirm_reset = false;
        self.last_use = Instant::now();
        self.password
            .update(cx, |p, cx| p.set_value("", window, cx));
        if self.root.is_none() {
            crate::pages::settings::vault_opened();
            let launch = self.launch.take();
            self.root = Some(cx.new(|cx| {
                let mut root = Root::new(window, cx);
                if let Some(launch) = launch {
                    root.open(launch, window, cx);
                }
                root
            }));
            crate::start_services(cx);
        }
        cx.notify();
    }

    fn relocked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Some(Screen::Locked);
        self.busy = false;
        self.error = None;
        self.confirm_reset = false;
        window.close_all_dialogs(cx);
        self.password.update(cx, |p, cx| {
            p.set_value("", window, cx);
            p.focus(window, cx);
        });
        cx.notify();
    }

    /// The lock screen's button (or Enter): the method's verification, or another try at the key.
    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.screen.clone() {
            None => {}
            Some(Screen::Unavailable(_)) => match vault::start() {
                vault::Start::Open => self.enter(window, cx),
                vault::Start::Locked => {
                    self.screen = Some(Screen::Locked);
                    self.error = None;
                    cx.notify();
                }
                vault::Start::Unavailable(e) => {
                    self.screen = Some(Screen::Unavailable(e));
                    cx.notify();
                }
            },
            Some(Screen::Locked) => {
                let job: Box<dyn FnOnce() -> Result<(), LockError> + Send> = match vault::method() {
                    Method::Password => {
                        let password = self.password.read(cx).value().to_string();
                        if password.is_empty() {
                            self.error = Some(t("lock_enter_password"));
                            cx.notify();
                            return;
                        }
                        Box::new(move || vault::unlock_with_password(&password))
                    }
                    Method::Os => {
                        let reason = t("lock_mac_reason").to_string();
                        Box::new(move || vault::unlock_with_os(&reason))
                    }
                    // Turned off meanwhile (another instance can't, but be safe): the key is the OS's.
                    Method::Off => return self.enter(window, cx),
                };
                self.busy = true;
                self.error = None;
                cx.notify();
                run_blocking(job, window, cx, |gate, result, window, cx| {
                    gate.busy = false;
                    match result {
                        Ok(()) => {
                            log::info!("app unlocked");
                            gate.enter(window, cx);
                        }
                        Err(e) => {
                            if e == LockError::WrongPassword {
                                gate.password.update(cx, |p, cx| {
                                    p.set_value("", window, cx);
                                    p.focus(window, cx);
                                });
                            }
                            gate.error = Some(error_text(&e));
                            cx.notify();
                        }
                    }
                });
            }
        }
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match reset_vault(cx) {
            Ok(()) => self.enter(window, cx),
            Err(e) => {
                self.confirm_reset = false;
                self.error = Some(tf("security_failed", &[&e]));
                cx.notify();
            }
        }
    }

    /// Every few seconds: notes use (mouse over the window, a key, a visible playing stream) and locks after the
    /// chosen idle time.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mouse = window.mouse_position();
        let keys = KEYS.load(Ordering::Relaxed);
        let playing = self.root.as_ref().is_some_and(|r| r.read(cx).is_playing())
            && !crate::system::tray::is_hidden();
        if mouse != self.last_mouse || keys != self.seen_keys || playing || is_locked() {
            self.last_mouse = mouse;
            self.seen_keys = keys;
            self.last_use = now;
            return;
        }
        let minutes = vault::auto_lock_minutes();
        if minutes > 0
            && now.duration_since(self.last_use) >= Duration::from_secs(u64::from(minutes) * 60)
        {
            log::info!("locking after {minutes} min without use");
            lock_now(cx);
        }
    }
}

/// Runs `job` on its own thread (a system prompt can wait for minutes).
fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
) -> tokio::sync::oneshot::Receiver<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}

/// Runs a vault job off the UI thread and hands its result to `done` on it.
pub(crate) fn run_blocking<V: 'static>(
    job: impl FnOnce() -> Result<(), LockError> + Send + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
    done: impl FnOnce(&mut V, Result<(), LockError>, &mut Window, &mut Context<V>) + 'static,
) {
    let result = blocking(job);
    cx.spawn_in(window, async move |this, cx| {
        let result = result
            .await
            .unwrap_or_else(|_| Err(LockError::Failed("stopped".into())));
        let _ = this.update_in(cx, |view, window, cx| done(view, result, window, cx));
    })
    .detach();
}

/// The user-facing text for a failed verification.
pub(crate) fn error_text(e: &LockError) -> SharedString {
    match e {
        LockError::Cancelled => t("security_cancelled"),
        LockError::WrongPassword => t("security_wrong_password"),
        LockError::Unavailable(e) | LockError::Failed(e) => tf("security_failed", &[e]),
    }
}

/// Shows the lock screen (Ctrl+L, the tray, Settings, the auto-lock); nothing with the lock off.
pub fn lock_now(cx: &mut App) {
    if vault::method() == Method::Off || LOCKED.swap(true, Ordering::AcqRel) {
        return;
    }
    log::info!("app locked");
    crate::system::webview::close_browser_sign_in();
    crate::system::webview::close_blerp();
    // After the caller's window update (the tray hides the window from inside one).
    cx.defer(|cx| {
        let Some(gate) = current() else { return };
        let main = gate.read(cx).window;
        for handle in cx.windows() {
            if handle.window_id() != main.window_id() {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        }
        let _ = main.update(cx, |_, window, cx| {
            gate.update(cx, |gate, cx| gate.relocked(window, cx))
        });
        cx.refresh_windows();
    });
}

/// The window was hidden to the tray: locks when configured to.
pub fn hidden_to_tray(cx: &mut App) {
    if vault::lock_on_hide() {
        lock_now(cx);
    }
}

/// Starts over: a new vault key, the lock off, saved sign-ins and the proxy password forgotten, the sign-in
/// browser profile cleared.
pub fn reset_vault(cx: &mut App) -> Result<(), String> {
    vault::reset()?;
    log::info!("saved sign-ins forgotten (vault reset)");
    crate::account::session::set(None, None);
    crate::account::session::forget_saved_token();
    crate::account::accounts::forget_all();
    crate::pages::settings::forget_proxy_password();
    crate::system::ext::reset_all();
    crate::system::webview::clear_data();
    cx.refresh_windows();
    Ok(())
}

/// The OS method's name: Windows Hello, or Touch ID on a Mac.
pub(crate) fn os_method_name() -> SharedString {
    if cfg!(target_os = "macos") {
        t("security_method_mac")
    } else {
        t("security_method_hello")
    }
}

impl Gate {
    fn lock_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        // The aurora: a page's blurred picture would hint at what's behind the lock.
        crate::ui::backdrop::set_image(None, cx);
        let method = vault::method();
        let unavailable = match &self.screen {
            Some(Screen::Unavailable(e)) => Some(e.clone()),
            _ => None,
        };
        let mac = cfg!(target_os = "macos");
        let (title, caption) = match (&unavailable, method) {
            (Some(_), _) => (t("lock_unavailable_title"), t("lock_unavailable_caption")),
            (None, Method::Os) => (
                t("lock_title"),
                if mac {
                    t("lock_caption_mac")
                } else {
                    t("lock_caption_hello")
                },
            ),
            (None, _) => (t("lock_title"), t("lock_caption_password")),
        };
        // The app icon with a green lock badge.
        let mark = div()
            .relative()
            .flex_none()
            .rounded(px(18.))
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.35),
                offset: gpui::point(px(0.), px(8.)),
                blur_radius: px(30.),
                spread_radius: px(-6.),
            }])
            .child(img(crate::pages::about::app_icon()).size(px(72.)).rounded(px(18.)))
            .child(
                div()
                    .absolute()
                    .right(px(-8.))
                    .bottom(px(-8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded_full()
                    .bg(theme::accent())
                    .border_2()
                    .border_color(gpui::rgb(0x0b0b0b))
                    .child(
                        ui::icon(
                            if unavailable.is_some() {
                                "shield-alert"
                            } else {
                                "lock-keyhole"
                            },
                            15.,
                        )
                        .text_color(theme::on_accent()),
                    ),
            );
        let head = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(theme::S2))
            .child(mark)
            .child(
                div()
                    .pt(px(theme::S4))
                    .text_size(px(24.))
                    .text_center()
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_center()
                    .text_color(theme::muted())
                    .child(caption),
            );
        let mut body = div().flex().flex_col().gap(px(theme::S3));
        if let Some(e) = &unavailable {
            body = body
                .child(widgets::notice(
                    "triangle-alert",
                    theme::warning(),
                    SharedString::from(e.clone()),
                ))
                .child(
                    crate::pages::login::accent_button(
                        "lock-retry",
                        Some("refresh-cw"),
                        t("retry"),
                        false,
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.unlock(window, cx)),
                    ),
                );
        } else if method == Method::Os {
            let (label, waiting) = if mac {
                (t("lock_unlock_mac"), t("lock_waiting_mac"))
            } else {
                (t("lock_unlock_hello"), t("lock_waiting_hello"))
            };
            let busy = self.busy;
            body = body.child(
                crate::pages::login::accent_button(
                    "lock-os",
                    Some("fingerprint"),
                    if busy { waiting } else { label },
                    busy,
                )
                .when(!busy, |b| {
                    b.on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.unlock(window, cx)),
                    )
                }),
            );
        } else {
            let busy = self.busy;
            body = body
                .child(crate::pages::login::glass_input(&self.password, "key-round", true))
                .child(
                    crate::pages::login::accent_button(
                        "lock-password",
                        Some("lock-open"),
                        if busy {
                            t("lock_checking")
                        } else {
                            t("lock_unlock")
                        },
                        busy,
                    )
                    .when(!busy, |b| {
                        b.on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| this.unlock(window, cx)),
                        )
                    }),
                );
        }
        if let Some(e) = &self.error {
            body = body.child(widgets::error_note(e.clone()));
        }
        // The way out: forget the saved sign-ins (after a confirmation).
        let footer = if self.confirm_reset {
            div()
                .flex()
                .flex_col()
                .gap(px(theme::S3))
                .child(widgets::notice(
                    "triangle-alert",
                    theme::warning(),
                    t("security_reset_confirm"),
                ))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(theme::S2))
                        .child(widgets::button("lock-reset-cancel", t("cancel")).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.confirm_reset = false;
                                cx.notify();
                            }),
                        ))
                        .child(
                            widgets::danger_button(
                                "lock-reset-go",
                                Some("trash-2"),
                                t("security_reset_button"),
                            )
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, window, cx| this.reset(window, cx),
                            )),
                        ),
                )
        } else {
            div().flex().justify_center().child(
                widgets::ghost_button("lock-forgot", Some("circle-alert"), t("lock_forgot"))
                    .text_xs()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.confirm_reset = true;
                        cx.notify();
                    })),
            )
        };
        let card = theme::glass_card_r(theme::R_PANEL + 8.)
            .w(px(440.))
            .max_w_full()
            .p(px(theme::S8 + 4.))
            .flex()
            .flex_col()
            .gap(px(theme::S6))
            .child(head)
            .child(body)
            .child(widgets::divider())
            .child(footer);
        let bar = titlebar::bar()
            .child(titlebar::drag(div().flex_1().h_full()))
            .child(titlebar::window_buttons(window));
        div()
            .id("lock-screen")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .text_color(theme::text())
            .font_family(crate::ui::font_pref::family())
            .child(crate::ui::backdrop::layer(cx))
            .child(bar)
            .child(
                div()
                    .id("lock-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(px(theme::S6))
                    .child(widgets::pop_in("lock-card", card)),
            )
            .into_any_element()
    }
}

impl Render for Gate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match (&self.root, self.screen.is_some()) {
            (Some(root), false) => div().size_full().child(root.clone()).into_any_element(),
            _ => self.lock_screen(window, cx),
        }
    }
}
