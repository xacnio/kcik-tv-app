//! Design tokens and the liquid-glass kit in Kick green: translucent surfaces over the backdrop, no opaque pages.
//! `backdrop_blur` re-blurs the whole frame on every redraw (30–60/s under video): only a few floating surfaces
//! use it, never repeated cards or rows; anything absolute over content must blur or be opaque.

use std::borrow::Cow;

use gpui::{
    Background, BoxShadow, Div, Hsla, Rgba, StyleRefinement, Styled, div, hsla, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb, rgba,
};

/// A sunken well (segmented tracks, avatar rings, placeholders): a dark tint over the backdrop.
pub fn bg() -> Rgba {
    rgba(0x0000004d)
}
pub fn text() -> Rgba {
    rgb(0xf7f7f7)
}
/// ~70 % white on glass.
pub fn muted() -> Rgba {
    rgb(0xbcbcbc)
}
/// Kick green, the default accent.
pub const KICK_GREEN: u32 = 0x53fc18;

static ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(KICK_GREEN);

/// The accent as `0xRRGGBB` (Settings › Appearance, Kick green by default).
pub fn accent_hex() -> u32 {
    ACCENT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Sets the accent; `apply_component_theme` and a window refresh make it show everywhere.
pub fn set_accent(hex: u32) {
    ACCENT.store(hex & 0xffffff, std::sync::atomic::Ordering::Relaxed);
}

pub fn accent() -> Rgba {
    rgb(accent_hex())
}

/// Text and icons on the accent: near black on light accents, white on dark ones.
pub fn on_accent() -> Rgba {
    if luminance(accent_hex()) > 0.36 {
        rgb(0x0d0d0d)
    } else {
        rgb(0xffffff)
    }
}

/// Relative luminance (sRGB, 0–1) of `0xRRGGBB`.
pub fn luminance(hex: u32) -> f32 {
    let channel = |shift: u32| {
        let c = ((hex >> shift) & 0xff) as f32 / 255.;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// `0xRRGGBB` mixed toward white (`amount` > 0) or black (< 0).
pub fn shade(hex: u32, amount: f32) -> u32 {
    let mix = |shift: u32| {
        let c = ((hex >> shift) & 0xff) as f32;
        let target = if amount >= 0. { 255. } else { 0. };
        ((c + (target - c) * amount.abs()).round().clamp(0., 255.) as u32) << shift
    };
    mix(16) | mix(8) | mix(0)
}
pub fn live() -> Rgba {
    rgb(0xeb0400)
}
/// ~45 % white on glass: timestamps, captions.
pub fn dim() -> Rgba {
    rgb(0x888888)
}
pub fn accent_hover() -> Rgba {
    rgb(shade(accent_hex(), 0.22))
}
/// Accent wash for selected chips, active items, highlights.
pub fn accent_soft() -> Hsla {
    alpha(accent_hex(), 0.14)
}
pub fn danger() -> Rgba {
    rgb(0xff5a5c)
}
pub fn warning() -> Rgba {
    rgb(0xffb020)
}
pub fn info() -> Rgba {
    rgb(0x4aa8ff)
}
/// Dark scrim for text over video and thumbnails.
pub fn scrim() -> Rgba {
    rgba(0x000000a6)
}
/// Skeleton base; `ui::skeleton` draws the shimmer over it.
pub fn skeleton() -> Rgba {
    rgba(0xffffff12)
}

/// A chat name colour from Kick's `#rrggbb`, or a readable default.
pub fn name_color(hex: Option<&str>) -> Hsla {
    hex.and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok())
        .map(|v| rgb(v).into())
        .unwrap_or_else(|| accent().into())
}

/// Blur for panels over moving content.
#[allow(dead_code)] // Kit for the pages.
pub const GLASS_BLUR: f32 = 20.;
/// Blur for floating panes (dialogs, toasts, mini player); menus use 28 px.
pub const FLOAT_BLUR: f32 = 20.;
/// Blur of the window behind a dialog.
pub const VEIL_BLUR: f32 = 10.;
/// Panels, dialogs, the sidebar.
pub const R_PANEL: f32 = 18.;
/// Cards, thumbnails, rows.
#[allow(dead_code)] // Kit for the pages.
pub const R_CARD: f32 = 12.;
/// Menus and popovers.
pub const R_FLOAT: f32 = 14.;

/// `0xRRGGBB` at `alpha`.
pub fn alpha(color: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = alpha;
    c
}

/// White glass sheen at `strength` (0.03–0.12).
pub fn sheen(strength: f32) -> Hsla {
    hsla(0., 0., 1., strength)
}

/// Contrasting ink for edges, hover and faint marks (white on this dark theme).
pub fn ink(strength: f32) -> Hsla {
    hsla(0., 0., 1., strength)
}

/// The 1 px light edge of glass.
pub fn edge() -> Hsla {
    ink(0.085)
}

/// A brighter edge (hovered glass, floating panes).
pub fn edge_strong() -> Hsla {
    ink(0.14)
}

/// The glass fill, a little brighter at the top.
pub fn glass_fill() -> Background {
    linear_gradient(
        180.,
        linear_color_stop(sheen(0.075), 0.),
        linear_color_stop(sheen(0.032), 1.),
    )
}

/// [`glass_fill`] lifted (hover).
pub fn glass_fill_hover() -> Background {
    linear_gradient(
        180.,
        linear_color_stop(sheen(0.12), 0.),
        linear_color_stop(sheen(0.055), 1.),
    )
}

static BASE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x050505);
/// The chrome lets the user's picture through (Settings › Appearance › Picture).
static SEE_THROUGH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The window's base tone and whether the chrome is see-through.
pub fn set_base(base: u32, see_through: bool) {
    BASE.store(base & 0xffffff, std::sync::atomic::Ordering::Relaxed);
    SEE_THROUGH.store(see_through, std::sync::atomic::Ordering::Relaxed);
}

/// The top bar and sidebar fill: a shade lighter than the base tone, translucent over the user's picture.
pub fn chrome() -> Hsla {
    let mut c = alpha(
        shade(BASE.load(std::sync::atomic::Ordering::Relaxed), 0.035),
        1.,
    );
    if SEE_THROUGH.load(std::sync::atomic::Ordering::Relaxed) {
        c.a = 0.55;
    }
    c
}

/// The sidebar and other chrome: fainter than cards.
pub fn chrome_fill() -> Background {
    linear_gradient(
        180.,
        linear_color_stop(sheen(0.06), 0.),
        linear_color_stop(sheen(0.025), 1.),
    )
}

/// Floating panes: dark glass, dense so text under them stays unreadable.
pub fn float_fill() -> Background {
    linear_gradient(
        180.,
        linear_color_stop(alpha(0x242424, 0.78), 0.),
        linear_color_stop(alpha(0x171717, 0.72), 1.),
    )
}

/// The 1 px top rim highlight, fading toward the corners. Absolute (the parent must be `relative()`); not on
/// circles, whose top is a point.
pub fn rim(radius: f32) -> Div {
    let inset = (radius * 0.7).max(4.);
    div()
        .absolute()
        .top(px(-1.))
        .left(px(inset))
        .right(px(inset))
        .h(px(1.))
        .flex()
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(ink(0.), 0.),
            linear_color_stop(ink(0.3), 1.),
        )))
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(ink(0.3), 0.),
            linear_color_stop(ink(0.), 1.),
        )))
}

/// Frosted glass panel for surfaces over moving or sharp content; callers set the radius.
#[allow(dead_code)] // Kit for the pages.
pub fn glass_panel() -> Div {
    div()
        .backdrop_blur(px(GLASS_BLUR))
        .bg(glass_fill())
        .border_1()
        .border_color(edge())
}

/// [`glass_panel`] rounded by `radius`, with the top rim.
#[allow(dead_code)] // Kit for the pages.
pub fn glass_panel_r(radius: f32) -> Div {
    glass_panel()
        .relative()
        .rounded(px(radius))
        .child(rim(radius))
}

/// Glass without blur: grid cards, rows, in-flow panels over the backdrop. Cheap.
pub fn glass_card() -> Div {
    div().bg(glass_fill()).border_1().border_color(edge())
}

/// [`glass_card`] rounded by `radius`, with the top rim.
pub fn glass_card_r(radius: f32) -> Div {
    glass_card()
        .relative()
        .rounded(px(radius))
        .child(rim(radius))
}

/// Hover style for glass cards and rows, with no layout shift: `.hover(theme::lift)`.
#[allow(dead_code)] // Kit for the pages.
pub fn lift(style: StyleRefinement) -> StyleRefinement {
    style
        .bg(glass_fill_hover())
        .border_color(edge_strong())
        .shadow(vec![BoxShadow {
            color: hsla(0., 0., 0., 0.35),
            offset: point(px(0.), px(6.)),
            blur_radius: px(22.),
            spread_radius: px(-6.),
        }])
}

/// Thicker glass for dialogs, toasts, the mini player and player controls. GPUI doesn't clip children to
/// rounded corners, so nothing should sit edge to edge inside.
pub fn float_pane() -> Div {
    div()
        .backdrop_blur(px(FLOAT_BLUR))
        .bg(float_fill())
        .border_1()
        .border_color(edge_strong())
        .shadow(float_shadow())
}

pub fn float_pane_r(radius: f32) -> Div {
    float_pane()
        .relative()
        .rounded(px(radius))
        .child(rim(radius))
}

/// Dropdowns and menus, blurred heavily so text underneath doesn't read through. It occludes, so a click on
/// it doesn't also reach what's under it.
pub fn menu_pane() -> Div {
    div()
        .occlude()
        .backdrop_blur(px(28.))
        .bg(linear_gradient(
            180.,
            linear_color_stop(alpha(0x242424, 0.78), 0.),
            linear_color_stop(alpha(0x181818, 0.7), 1.),
        ))
        .border_1()
        .border_color(edge_strong())
        .shadow(float_shadow())
        .rounded(px(R_FLOAT))
}

/// Soft, deep shadow of floating panes.
pub fn float_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., 0.45),
        offset: point(px(0.), px(14.)),
        blur_radius: px(36.),
        spread_radius: px(-4.),
    }]
}

/// Dialog veil blurring and darkening what's behind; absolute over its relative parent, the dialog after it.
pub fn veil() -> Div {
    div()
        .absolute()
        .inset_0()
        .backdrop_blur(px(VEIL_BLUR))
        .bg(hsla(0., 0., 0.02, 0.6))
}

/// The primary action's fill: flat accent, no gradient or glow.
pub fn accent_fill() -> Background {
    accent().into()
}

pub fn accent_fill_hover() -> Background {
    rgb(shade(accent_hex(), 0.14)).into()
}

/// No shadow; kept as a hook so callers stay uniform.
pub fn accent_glow() -> Vec<BoxShadow> {
    Vec::new()
}

/// Selected nav row or tab: a flat light wash (the accent goes on the icon or text, not the fill).
pub fn selected_fill() -> Background {
    ink(0.08).into()
}

/// A flat selected wash (chips, segmented choices).
pub fn selected() -> Hsla {
    ink(0.10)
}

/// Text fields and sunken wells.
pub fn field() -> Hsla {
    hsla(0., 0., 0., 0.24)
}

pub fn hover() -> Hsla {
    ink(0.075)
}

pub fn pressed() -> Hsla {
    ink(0.12)
}

/// The channel sidebar's default open width.
pub const SIDEBAR_W: f32 = 240.;
/// The sidebar collapsed to avatars: by the user, or in a window narrower than [`RAIL_BELOW`] px.
pub const RAIL_W: f32 = 60.;
pub const RAIL_BELOW: f32 = 1100.;

static SIDEBAR_COLLAPSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The user's collapse button on the sidebar.
pub fn set_sidebar_collapsed(on: bool) {
    SIDEBAR_COLLAPSED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn sidebar_collapsed() -> bool {
    SIDEBAR_COLLAPSED.load(std::sync::atomic::Ordering::Relaxed)
}

static SIDEBAR_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The sidebar hidden altogether (toggled by a click on the logo).
pub fn set_sidebar_hidden(on: bool) {
    SIDEBAR_HIDDEN.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn sidebar_hidden() -> bool {
    SIDEBAR_HIDDEN.load(std::sync::atomic::Ordering::Relaxed)
}

static SIDEBAR_AUTO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SIDEBAR_AUTO_DISMISSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// A page folds the sidebar for room while it needs it; not again once the user reopened it, until
/// [`release_sidebar_auto`].
pub fn set_sidebar_auto(on: bool) {
    let on = on && !SIDEBAR_AUTO_DISMISSED.load(std::sync::atomic::Ordering::Relaxed);
    SIDEBAR_AUTO.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The page no longer needs the room: unfolded, and it may fold again next time.
pub fn release_sidebar_auto() {
    SIDEBAR_AUTO.store(false, std::sync::atomic::Ordering::Relaxed);
    SIDEBAR_AUTO_DISMISSED.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// The user opened the sidebar a page had folded: it stays open.
pub fn dismiss_sidebar_auto() {
    SIDEBAR_AUTO_DISMISSED.store(true, std::sync::atomic::Ordering::Relaxed);
    SIDEBAR_AUTO.store(false, std::sync::atomic::Ordering::Relaxed);
}

pub fn sidebar_auto() -> bool {
    SIDEBAR_AUTO.load(std::sync::atomic::Ordering::Relaxed)
}

/// The dragged open sidebar width (f32 bits; 0 = never dragged, [`SIDEBAR_W`]).
static SIDEBAR_WIDTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub const SIDEBAR_MIN_W: f32 = 200.;
pub const SIDEBAR_MAX_W: f32 = 360.;

/// The open sidebar width (prefs load it at start).
pub fn sidebar_open_w() -> f32 {
    match SIDEBAR_WIDTH.load(std::sync::atomic::Ordering::Relaxed) {
        0 => SIDEBAR_W,
        bits => f32::from_bits(bits).clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W),
    }
}

pub fn set_sidebar_open_w(width: f32) {
    SIDEBAR_WIDTH.store(
        width.clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Whether the sidebar shows only avatars: collapsed, folded for a page, or a narrow window.
pub fn sidebar_rail(window: &gpui::Window) -> bool {
    sidebar_collapsed() || sidebar_auto() || f32::from(window.viewport_size().width) < RAIL_BELOW
}

/// The sidebar's width in this window once it settles.
pub fn sidebar_target_w(window: &gpui::Window) -> f32 {
    if sidebar_hidden() {
        0.
    } else if sidebar_rail(window) {
        RAIL_W
    } else {
        sidebar_open_w()
    }
}

/// A width easing to a new value over [`Tween::DURATION`]; the pages around it follow each frame.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: std::time::Instant,
}

impl Tween {
    pub const DURATION: std::time::Duration = std::time::Duration::from_millis(240);

    pub fn at(value: f32) -> Self {
        Tween {
            from: value,
            to: value,
            start: std::time::Instant::now() - Self::DURATION,
        }
    }

    /// Eases from where it is now to `to` (a no-op when already heading there).
    pub fn retarget(&mut self, to: f32) {
        if (to - self.to).abs() >= 0.5 {
            self.from = self.value();
            self.to = to;
            self.start = std::time::Instant::now();
        }
    }

    /// Goes straight to `to` (following the mouse).
    pub fn jump(&mut self, to: f32) {
        *self = Tween::at(to);
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn value(&self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() / Self::DURATION.as_secs_f32()).min(1.);
        // Ease out (cubic): quick at first, settling softly.
        let e = 1. - (1. - t).powi(3);
        self.from + (self.to - self.from) * e
    }

    pub fn moving(&self) -> bool {
        self.start.elapsed() < Self::DURATION && (self.to - self.from).abs() >= 0.5
    }
}

static SIDEBAR_TWEEN: std::sync::Mutex<Option<Tween>> = std::sync::Mutex::new(None);
static SIDEBAR_DRAGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Its edge follows the mouse without easing while dragged.
pub fn set_sidebar_dragging(on: bool) {
    SIDEBAR_DRAGGING.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The sidebar's width in this window this frame; it eases when folding or opening.
pub fn sidebar_w(window: &gpui::Window) -> f32 {
    let target = sidebar_target_w(window);
    let mut tween = SIDEBAR_TWEEN.lock().unwrap();
    let tween = tween.get_or_insert_with(|| Tween::at(target));
    if SIDEBAR_DRAGGING.load(std::sync::atomic::Ordering::Relaxed) {
        tween.jump(target);
    } else {
        tween.retarget(target);
    }
    tween.value()
}

/// The room the page leaves for the sidebar this frame, easing with it.
pub fn sidebar_page_w(window: &gpui::Window) -> f32 {
    sidebar_w(window)
}

/// The sidebar is easing to a new width; the root requests frames until it settles.
pub fn sidebar_moving() -> bool {
    SIDEBAR_TWEEN
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|t| t.moving())
}
/// The watch page's default chat width; the user drags it between [`CHAT_MIN_W`] and [`CHAT_MAX_W`].
pub const CHAT_W: f32 = 340.;
pub const CHAT_MIN_W: f32 = 280.;
pub const CHAT_MAX_W: f32 = 640.;

/// The dragged chat width (f32 bits; 0 = never dragged, [`CHAT_W`]).
static CHAT_WIDTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The chat width the user picked (prefs load it at start).
pub fn chat_w() -> f32 {
    match CHAT_WIDTH.load(std::sync::atomic::Ordering::Relaxed) {
        0 => CHAT_W,
        bits => f32::from_bits(bits).clamp(CHAT_MIN_W, CHAT_MAX_W),
    }
}

pub fn set_chat_w(width: f32) {
    CHAT_WIDTH.store(
        width.clamp(CHAT_MIN_W, CHAT_MAX_W).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}
pub const R_SM: f32 = 8.;
pub const R_MD: f32 = 12.;
pub const R_LG: f32 = 16.;
/// Spacing scale; use these instead of ad-hoc numbers.
pub const S1: f32 = 4.;
pub const S2: f32 = 8.;
pub const S3: f32 = 12.;
pub const S4: f32 = 16.;
pub const S6: f32 = 24.;
pub const S8: f32 = 32.;
pub const FONT: &str = "Geist";
pub const FONT_MONO: &str = "Geist Mono";

/// Geist (SIL OFL 1.1, assets/fonts/OFL.txt), registered at startup.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../../assets/fonts/Geist-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../assets/fonts/Geist-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../assets/fonts/Geist-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../assets/fonts/Geist-Bold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../assets/fonts/GeistMono-Medium.ttf").as_slice()),
    ]
}

/// gpui-component's widgets in glass: sunken fields, frosted popovers and tooltips, Kick-green controls.
pub fn apply_component_theme(cx: &mut gpui::App) {
    gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
    let theme = gpui_component::Theme::global_mut(cx);
    // The user's font, Geist by default.
    theme.font_family = crate::ui::font_pref::family();
    theme.mono_font_family = FONT_MONO.into();
    theme.font_size = gpui::px(15.);
    theme.radius = gpui::px(10.);
    theme.radius_lg = gpui::px(R_FLOAT);
    theme.shadow = false;
    let c = &mut theme.colors;
    // Text fields use `background`; the window paints its own (gpui-component's Root is see-through).
    c.background = field();
    c.foreground = text().into();
    // Popovers, menus and tooltips: `popover_style` lays this over a blur, at 0.62 → 0.5.
    c.popover = rgb(0x222222).into();
    c.popover_foreground = text().into();
    c.border = edge_strong();
    c.input = ink(0.12);
    c.muted = ink(0.07);
    c.muted_foreground = muted().into();
    c.accent = ink(0.09);
    c.accent_foreground = text().into();
    c.list_hover = ink(0.07);
    c.list_active = alpha(accent_hex(), 0.16);
    c.list_active_border = alpha(accent_hex(), 0.45);
    c.secondary = ink(0.07);
    c.secondary_hover = ink(0.11);
    c.secondary_active = ink(0.14);
    c.secondary_foreground = text().into();
    c.primary = accent().into();
    c.primary_hover = accent_hover().into();
    c.primary_active = rgb(shade(accent_hex(), -0.14)).into();
    c.primary_foreground = on_accent().into();
    c.ring = alpha(accent_hex(), 0.85);
    c.caret = accent().into();
    c.selection = alpha(accent_hex(), 0.32);
    c.switch = ink(0.16);
    c.switch_thumb = gpui::white();
    c.slider_bar = accent().into();
    c.slider_thumb = gpui::white();
    c.progress_bar = accent().into();
    c.overlay = hsla(0., 0., 0., 0.5);
    c.scrollbar = gpui::transparent_black();
    c.scrollbar_thumb = ink(0.22);
    c.scrollbar_thumb_hover = ink(0.38);
    c.tab_bar = gpui::transparent_black();
    c.tab_active = ink(0.08);
    c.tab = gpui::transparent_black();
    c.title_bar = gpui::transparent_black();
}
