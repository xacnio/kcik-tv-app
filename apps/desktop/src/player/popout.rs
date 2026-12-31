//! The pop-out player: a small always-on-top window drawing the same picture as its page. With automatic
//! pop-out on, minimizing the main window while playing opens it and restoring the window closes it ([`AutoPop`]).

use crate::system::i18n::t;
use crate::player::player_view::{self as pv, Overlay};
use crate::root::{Root, Route};
use crate::ui::theme;
use crate::player::vod::VodPage;
use crate::player::watch::Watch;
use gpui::{
    AnyWindowHandle, App, Bounds, ClickEvent, Context, CursorStyle, FontWeight, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, Render,
    SharedString, Styled, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions, div,
    point, prelude::*, px, size,
};

/// How far the mouse moves with the button down before the window follows it (less is a click).
const DRAG_START: f32 = 4.;

/// The page whose player the window shows.
#[derive(Clone)]
pub enum Source {
    Live(WeakEntity<Watch>),
    Vod(WeakEntity<VodPage>),
}

/// What the window draws, read from the page.
pub struct View {
    pub texture: Option<pv::Picture>,
    pub title: String,
    pub paused: bool,
    pub note: Option<String>,
    pub muted: bool,
    pub audio_only: bool,
    /// Live: whether the picture is behind the live edge (rewound or paused). None for recordings.
    pub behind_live: Option<bool>,
    /// The automatic caption on screen.
    pub caption: Option<SharedString>,
}

impl Source {
    fn view(&self, cx: &App) -> Option<View> {
        match self {
            Source::Live(w) => w.upgrade().map(|w| w.read(cx).popout_view()),
            Source::Vod(p) => p.upgrade().map(|p| p.read(cx).popout_view()),
        }
    }

    fn toggle_pause(&self, cx: &mut App) {
        match self {
            Source::Live(w) => drop(w.update(cx, |w, cx| w.toggle_pause(cx))),
            Source::Vod(p) => drop(p.update(cx, |p, cx| p.toggle_pause(cx))),
        }
    }

    fn toggle_mute(&self, cx: &mut App) {
        match self {
            Source::Live(w) => drop(w.update(cx, |w, cx| w.toggle_mute(cx))),
            Source::Vod(p) => drop(p.update(cx, |p, cx| p.toggle_mute(cx))),
        }
    }

    fn toggle_audio_only(&self, cx: &mut App) {
        match self {
            Source::Live(w) => drop(w.update(cx, |w, cx| w.toggle_audio_only(cx))),
            Source::Vod(p) => drop(p.update(cx, |p, cx| p.toggle_audio_only(cx))),
        }
    }

    fn go_live(&self, cx: &mut App) {
        if let Source::Live(w) = self {
            let _ = w.update(cx, |w, cx| w.return_to_live(cx));
        }
    }

    /// The page forgets the window (it shows its picture itself again).
    fn release(&self, cx: &mut App) {
        match self {
            Source::Live(w) => drop(w.update(cx, |w, cx| w.set_popped(None, cx))),
            Source::Vod(p) => drop(p.update(cx, |p, cx| p.set_popped(None, cx))),
        }
    }

    fn route(&self, cx: &App) -> Option<Route> {
        match self {
            Source::Live(w) => w.upgrade().map(|w| Route::Watch {
                slug: w.read(cx).slug().to_string(),
            }),
            Source::Vod(p) => p.upgrade().map(|p| Route::Vod(p.read(cx).target().clone())),
        }
    }
}

pub struct PopOut {
    source: Source,
    root: WeakEntity<Root>,
    overlay: Overlay,
    /// Where the left button went down on the picture: moving from there drags the window.
    press: Option<Point<Pixels>>,
}

/// Opens the window for `source`, above the others in the bottom-right corner of the screen.
pub fn open(source: Source, root: WeakEntity<Root>, cx: &mut App) -> Option<AnyWindowHandle> {
    crate::system::analytics::event("popout_player");
    // The picture's shape (16:9), which resizing keeps.
    let window_size = size(px(480.), px(270.));
    let bounds = match cx.primary_display() {
        Some(display) => {
            let screen = display.bounds();
            Bounds {
                origin: point(
                    screen.origin.x + screen.size.width - window_size.width - px(24.),
                    screen.origin.y + screen.size.height - window_size.height - px(72.),
                ),
                size: window_size,
            }
        }
        None => Bounds::centered(None, window_size, cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // No system title bar: the picture fills the window, dragging it moves the window, and the
        // buttons over it go back or close. The resize borders stay the system's.
        titlebar: Some(TitlebarOptions {
            title: Some("KCIKTV".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
        window_min_size: Some(size(px(240.), px(150.))),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        keep_on_top(window);
        keep_shape(window);
        cx.new(|_| PopOut {
            source,
            root,
            overlay: Overlay::default(),
            press: None,
        })
    });
    match opened {
        Ok(handle) => Some(handle.into()),
        Err(e) => {
            log::warn!("the pop-out window could not be opened: {e}");
            None
        }
    }
}

fn keep_on_top(window: &Window) {
    set_on_top(window, true);
}

/// Keeps `window` above all others (`on`) or lets it go behind them again.
#[cfg(windows)]
pub fn set_on_top(window: &Window, on: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    let hwnd = crate::player::media_controls::native_handle(window);
    if hwnd != 0 {
        if let Err(e) = unsafe {
            SetWindowPos(
                HWND(hwnd as _),
                Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE,
            )
        } {
            log::warn!("the pop-out window could not stay on top: {e}");
        }
    }
}

#[cfg(not(windows))]
pub fn set_on_top(_: &Window, _: bool) {}

/// Width over height of the picture area, which resizing keeps.
#[cfg(windows)]
const SHAPE: f64 = 16. / 9.;

/// The window procedures the pop-out windows had before [`keep_shape`] (to pass everything on to).
#[cfg(windows)]
static ORIGINAL_PROCS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<isize, isize>>,
> = std::sync::LazyLock::new(Default::default);

/// Makes resizing keep the picture's shape: the system's resize (WM_SIZING) is reshaped before GPUI sees it.
#[cfg(windows)]
fn keep_shape(window: &Window) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GWLP_WNDPROC, SetWindowLongPtrW};
    let hwnd = crate::player::media_controls::native_handle(window);
    if hwnd == 0 {
        return;
    }
    let previous = unsafe {
        SetWindowLongPtrW(
            HWND(hwnd as _),
            GWLP_WNDPROC,
            shaped_proc as *const () as usize as isize,
        )
    };
    if previous != 0 {
        ORIGINAL_PROCS.lock().unwrap().insert(hwnd, previous);
    }
}

#[cfg(not(windows))]
fn keep_shape(_: &Window) {}

#[cfg(windows)]
unsafe extern "system" fn shaped_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::{LRESULT, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetClientRect, GetWindowRect, WM_NCDESTROY, WM_SIZING,
        WMSZ_BOTTOM, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WNDPROC,
    };
    let key = hwnd.0 as isize;
    let original = ORIGINAL_PROCS.lock().unwrap().get(&key).copied();
    let Some(original) = original else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    if msg == WM_SIZING && lparam.0 != 0 {
        // The frame around the picture (the invisible resize borders), which the shape leaves out.
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        if unsafe {
            GetWindowRect(hwnd, &mut outer).is_ok() && GetClientRect(hwnd, &mut inner).is_ok()
        } {
            let frame_w = (outer.right - outer.left) - (inner.right - inner.left);
            let frame_h = (outer.bottom - outer.top) - (inner.bottom - inner.top);
            let rect = unsafe { &mut *(lparam.0 as *mut RECT) };
            let edge = wparam.0 as u32;
            if edge == WMSZ_TOP || edge == WMSZ_BOTTOM {
                // Height leads: the width follows, growing to the right.
                let height = (rect.bottom - rect.top - frame_h).max(1) as f64;
                rect.right = rect.left + (height * SHAPE).round() as i32 + frame_w;
            } else {
                // Width leads: the height follows, from the edge being dragged.
                let width = (rect.right - rect.left - frame_w).max(1) as f64;
                let height = (width / SHAPE).round() as i32 + frame_h;
                if edge == WMSZ_TOPLEFT || edge == WMSZ_TOPRIGHT {
                    rect.top = rect.bottom - height;
                } else {
                    rect.bottom = rect.top + height;
                }
            }
            return LRESULT(1);
        }
    }
    let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(original) };
    let result = unsafe { CallWindowProcW(proc, hwnd, msg, wparam, lparam) };
    if msg == WM_NCDESTROY {
        ORIGINAL_PROCS.lock().unwrap().remove(&key);
    }
    result
}

/// Starts the system's window move from the cursor; posted, not sent, since its loop can't run inside GPUI's mouse event.
#[cfg(windows)]
fn move_window(window: &Window) {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, HTCAPTION, PostMessageW, WM_NCLBUTTONDOWN,
    };
    let hwnd = crate::player::media_controls::native_handle(window);
    if hwnd == 0 {
        return;
    }
    let mut at = POINT::default();
    unsafe {
        if GetCursorPos(&mut at).is_err() {
            return;
        }
        let _ = ReleaseCapture();
        let packed = ((at.y as u16 as u32) << 16) | (at.x as u16 as u32);
        let _ = PostMessageW(
            Some(HWND(hwnd as _)),
            WM_NCLBUTTONDOWN,
            WPARAM(HTCAPTION as usize),
            LPARAM(packed as isize),
        );
    }
}

#[cfg(not(windows))]
fn move_window(window: &Window) {
    window.start_window_move();
}

impl PopOut {
    /// Back to the main window, which plays the picture again.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.source.release(cx);
        if let Some(route) = self.source.route(cx) {
            crate::root::go(&self.root, route, cx);
        }
        if let Some(main) = cx.windows().into_iter().next() {
            let _ = main.update(cx, |_, window, _| window.activate_window());
        }
        window.remove_window();
    }

    /// Stops the stream (live) or leaves the video (recorded).
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.source.release(cx);
        match &self.source {
            Source::Live(_) => drop(self.root.update(cx, |root, cx| root.close_player(cx))),
            Source::Vod(page) => {
                // In the mini player: it stops there; else the page is left.
                let mini = self.root.upgrade().is_some_and(|r| {
                    r.read(cx)
                        .vod_mini()
                        .is_some_and(|m| m.downgrade() == *page)
                });
                if mini {
                    drop(self.root.update(cx, |root, cx| root.close_player(cx)));
                } else {
                    crate::root::go(&self.root, Route::Home, cx);
                }
            }
        }
        window.remove_window();
    }
}

impl Render for PopOut {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.source.view(cx) else {
            // The page is gone (closed in the main window).
            window.remove_window();
            return div().into_any_element();
        };
        window.set_window_title(&format!("{} · KCIKTV", view.title));
        let show = self.overlay.recent() || view.paused || view.texture.is_none();
        let mut stage = div()
            .id("popout")
            .relative()
            .size_full()
            .bg(gpui::black())
            .font_family(crate::ui::font_pref::family())
            .text_color(theme::text())
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, event: &MouseDownEvent, _, _| p.press = Some(event.position)),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|p, _, _, _| p.press = None))
            .on_mouse_move(cx.listener(|p, event: &MouseMoveEvent, window, cx| {
                // Dragging the picture moves the window; a click (or double-click) stays one.
                if let Some(from) = p.press {
                    if !event.dragging() {
                        p.press = None;
                    } else if (event.position - from).magnitude() as f32 >= DRAG_START {
                        p.press = None;
                        move_window(window);
                        return;
                    }
                }
                if p.overlay.poke() {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|p, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    p.go_back(window, cx);
                }
            }))
            .when(!show, |d| d.cursor(CursorStyle::None));
        match view.texture {
            Some(texture) => stage = stage.child(pv::picture(texture, window)),
            None => {
                stage = stage.child(pv::opening(
                    "popout-opening",
                    None,
                    view.note.map(SharedString::from),
                    0.,
                ))
            }
        }
        // Captions above the buttons while they show.
        let height = f32::from(window.viewport_size().height);
        stage = stage.children(pv::small_captions(
            view.caption.as_ref(),
            height,
            if show { 52. } else { 10. },
        ));
        if show {
            let source = self.source.clone();
            stage = stage
                .child(
                    pv::top_scrim(true)
                        .top(px(theme::S2))
                        .left(px(theme::S2))
                        .right(px(theme::S2))
                        .gap(px(theme::S1))
                        .pl(px(theme::S3))
                        .pr(px(4.))
                        .py(px(4.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(view.title),
                        )
                        .child(
                            pv::ctrl("popout-back", "minimize-2", t("player_return_main"))
                                .on_click(cx.listener(|p, _: &ClickEvent, window, cx| {
                                    p.go_back(window, cx)
                                })),
                        )
                        .child(pv::ctrl("popout-close", "x", t("close")).on_click(
                            cx.listener(|p, _: &ClickEvent, window, cx| p.close(window, cx)),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            pv::glass_disc(
                                "popout-pause",
                                if view.paused { "play" } else { "pause" },
                                56.,
                                24.,
                            )
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                source.toggle_pause(cx)
                            }),
                        ),
                );
            // Bottom: mute and sound only on the left, back to live on the right.
            let (mute_source, audio_source, live_source) = (
                self.source.clone(),
                self.source.clone(),
                self.source.clone(),
            );
            let mute_tip = if view.muted {
                t("pip_action_unmute")
            } else {
                t("pip_action_mute")
            };
            let buttons = theme::float_pane_r(theme::R_LG)
                .flex()
                .items_center()
                .gap(px(2.))
                .p(px(3.))
                .child(
                    pv::ctrl(
                        "popout-mute",
                        if view.muted { "volume-x" } else { "volume-2" },
                        mute_tip,
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        mute_source.toggle_mute(cx)
                    }),
                )
                .child(
                    pv::ctrl_on(
                        "popout-audio",
                        "music-2",
                        t("pip_action_audio_only"),
                        view.audio_only,
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        audio_source.toggle_audio_only(cx)
                    }),
                );
            let live = view.behind_live.map(|behind| {
                pv::live_pill("popout-live", !behind)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .when(behind, |p| {
                        p.on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            live_source.go_live(cx)
                        })
                    })
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(t("pip_action_return_to_live"))
                            .build(window, cx)
                    })
            });
            stage = stage.child(
                div()
                    .absolute()
                    .left(px(theme::S2))
                    .right(px(theme::S2))
                    .bottom(px(theme::S2))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(buttons)
                    .children(live),
            );
        }
        stage.into_any_element()
    }
}

/// What [`AutoPop::step`] asks the page to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoPopAction {
    None,
    /// The main window was just minimized while playing: open the pop-out.
    Open,
    /// The main window is back: close the pop-out it opened.
    Close,
}

/// Automatic pop-out, stepped on each tick of a playing page.
#[derive(Default)]
pub struct AutoPop {
    was_minimized: bool,
    /// The pop-out open now was opened by this (and is closed again when the window comes back).
    opened: bool,
}

impl AutoPop {
    /// `minimized`: the main window is; `playing`: not paused; `popped`: a pop-out is open.
    pub fn step(
        &mut self,
        enabled: bool,
        minimized: bool,
        playing: bool,
        popped: bool,
    ) -> AutoPopAction {
        let just_minimized = minimized && !self.was_minimized;
        let restored = !minimized && self.was_minimized;
        self.was_minimized = minimized;
        if !popped {
            self.opened = false;
        }
        if just_minimized && enabled && playing && !popped {
            self.opened = true;
            return AutoPopAction::Open;
        }
        if restored && self.opened && popped {
            self.opened = false;
            return AutoPopAction::Close;
        }
        AutoPopAction::None
    }
}

/// Whether the main window (`hwnd`) is minimized (elsewhere than Windows: as of the last second, where the
/// platform tells, see [`crate::system::background::minimized`]).
pub fn minimized(hwnd: isize) -> bool {
    #[cfg(windows)]
    if hwnd != 0 {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsIconic;
        // SAFETY: only reads the state of our own window.
        return unsafe { IsIconic(HWND(hwnd as *mut _)).as_bool() };
    }
    let _ = hwnd;
    !cfg!(windows) && crate::system::background::minimized()
}

/// Closes the pop-out window `handle` (the page shows its picture again).
pub fn close(handle: AnyWindowHandle, cx: &mut App) {
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// Whether the pop-out window `handle` is still open.
pub fn is_open(handle: &AnyWindowHandle, cx: &mut App) -> bool {
    handle.update(cx, |_, _, _| ()).is_ok()
}
