//! The player's settings panel (the gear) and its captions part (also the CC button's right click): a list
//! whose rows open pages, kept inside the player (it scrolls when the player is short).

use crate::player::caption_look::{BACKGROUNDS, TEXT_COLORS};
use crate::system::i18n::t;
use crate::player::player_prefs::{
    self, CaptionAlign, CaptionEdge, CaptionSize, CaptionStyle, GameMode, TranslateEngine,
    TranslateShow,
};
use crate::player::player_view::{self as pv, MenuAction, language_name};
use crate::{ui::theme, ui};
use gpui::{
    App, ClickEvent, Context, Div, ElementId, FontWeight, IntoElement, MouseButton, ParentElement,
    Render, SharedString, Stateful, Styled, Window, div, prelude::*, px, rgb,
};
use gpui_component::switch::Switch;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// The gear's list (only with [`PlayerSettings`]).
    Settings,
    Quality,
    /// Catch-up on a live stream, speed on a recording.
    Pace,
    Fit,
    /// The captions list.
    Main,
    Spoken,
    Target,
    Show,
    Engine,
    Size,
    Look,
    GameMode,
}

/// What the gear's list shows and does, read from the player page each time the panel is drawn.
pub struct PlayerSettings {
    /// "Auto", with the height playing when known.
    pub auto_label: SharedString,
    pub heights: Vec<i32>,
    pub rates: Vec<(i32, f32)>,
    /// The chosen height, 0 for automatic.
    pub chosen: i32,
    pub audio_only: bool,
    /// `pick(0)` is automatic, `pick(-1)` audio only (on or off).
    pub pick: Rc<dyn Fn(i32, &mut App)>,
    /// A recording: speed in place of catch-up.
    pub recording: bool,
    pub open_sound: MenuAction,
    pub stats: bool,
    pub toggle_stats: MenuAction,
    /// On a narrow player, where the bar has no room for them.
    pub screenshot: Option<MenuAction>,
    pub pop_out: Option<MenuAction>,
    pub reload: Option<MenuAction>,
}

pub type SettingsSource = Rc<dyn Fn(&Window, &App) -> Option<PlayerSettings>>;

pub struct CaptionsPanel {
    page: Page,
    on_close: MenuAction,
    settings: Option<SettingsSource>,
}

impl CaptionsPanel {
    /// The captions list alone.
    pub fn new(on_close: MenuAction) -> Self {
        CaptionsPanel {
            page: Page::Main,
            on_close,
            settings: None,
        }
    }

    /// The gear's list, captions one of its pages.
    pub fn with_settings(on_close: MenuAction, settings: SettingsSource) -> Self {
        CaptionsPanel {
            page: Page::Settings,
            on_close,
            settings: Some(settings),
        }
    }

    /// Straight to the quality choices (the bar's quality badge).
    pub fn show_quality(&mut self, cx: &mut Context<Self>) {
        self.go(Page::Quality, cx);
    }

    pub fn on_quality(&self) -> bool {
        self.page == Page::Quality
    }

    pub fn has_settings(&self) -> bool {
        self.settings.is_some()
    }

    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    /// The first page: closed from, not gone back from.
    fn root(&self) -> Page {
        if self.settings.is_some() {
            Page::Settings
        } else {
            Page::Main
        }
    }

    /// Where the arrow goes back to.
    fn parent(&self) -> Page {
        match self.page {
            Page::Settings | Page::Quality | Page::Pace | Page::Fit => Page::Settings,
            Page::Main => self.root(),
            _ => Page::Main,
        }
    }
}

/// A row of the list: `label` on the left, then whatever is added.
fn row(id: impl Into<ElementId>, label: SharedString) -> Stateful<Div> {
    row_with(id, None, label)
}

/// A row with an icon before its label.
fn row_with(id: impl Into<ElementId>, icon: Option<&str>, label: SharedString) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::S2))
        .h(px(36.))
        .px(px(theme::S3))
        .rounded(px(theme::R_MD))
        .cursor_pointer()
        .text_sm()
        .hover(|s| s.bg(theme::glass_fill_hover()))
        .children(icon.map(|icon| ui::icon(icon, 16.).text_color(theme::muted())))
        .child(div().flex_1().min_w_0().truncate().child(label))
}

/// A row that opens a page: its current value (short, cut if long) and an arrow.
fn nav_row(id: &'static str, label: SharedString, value: SharedString) -> Stateful<Div> {
    nav_with(id, None, label, value)
}

fn nav_with(
    id: &'static str,
    icon: Option<&str>,
    label: SharedString,
    value: SharedString,
) -> Stateful<Div> {
    row_with(id, icon, label)
        .child(
            div()
                .max_w(px(130.))
                .truncate()
                .text_xs()
                .text_color(theme::muted())
                .child(value),
        )
        .child(ui::icon("chevron-right", 14.).text_color(theme::muted()))
}

/// A row with a switch.
fn toggle_row(id: &'static str, label: SharedString, on: bool) -> Stateful<Div> {
    toggle_with(id, None, label, on)
}

fn toggle_with(
    id: &'static str,
    icon: Option<&str>,
    label: SharedString,
    on: bool,
) -> Stateful<Div> {
    row_with(id, icon, label)
        .child(Switch::new(SharedString::from(format!("{id}-switch"))).checked(on))
}

/// A choice in a page: a check by the chosen one.
fn choice_row(id: impl Into<ElementId>, label: SharedString, chosen: bool) -> Stateful<Div> {
    let row = row(id, label);
    if chosen {
        row.text_color(theme::accent())
            .child(ui::icon("check", 14.).text_color(theme::accent()))
    } else {
        row
    }
}

fn chip(id: impl Into<ElementId>, label: SharedString, on: bool) -> Stateful<Div> {
    let chip = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(px(26.))
        .px(px(10.))
        .rounded_full()
        .border_1()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .child(label);
    if on {
        chip.bg(theme::selected())
            .border_color(theme::alpha(theme::accent_hex(), 0.40))
            .text_color(theme::accent())
    } else {
        chip.bg(theme::glass_fill())
            .border_color(theme::edge())
            .text_color(theme::muted())
            .hover(|s| s.bg(theme::glass_fill_hover()).text_color(theme::text()))
    }
}

fn swatch(id: impl Into<ElementId>, color: u32, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(22.))
        .flex_none()
        .rounded_full()
        .bg(rgb(color))
        .border_2()
        .border_color(if on {
            gpui::Hsla::from(theme::accent())
        } else {
            theme::edge_strong().into()
        })
        .cursor_pointer()
}

/// A titled group of chips or swatches in the Look page.
fn group(title: SharedString, items: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(theme::S3))
        .py(px(6.))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::muted())
                .child(title),
        )
        .child(items.flex().flex_wrap().gap(px(6.)))
}

fn restyle(
    change: impl Fn(&mut CaptionStyle) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
    move |_, window, _| {
        player_prefs::update_soon(|p| change(&mut p.caption_style));
        window.refresh();
    }
}

fn spoken_value(chosen: &str) -> SharedString {
    if chosen == "auto" {
        match crate::player::captions::heard_language() {
            Some(code) => format!("{} · {}", t("captions_auto"), language_name(&code)).into(),
            None => t("captions_auto"),
        }
    } else {
        language_name(chosen)
    }
}

fn show_label(show: TranslateShow) -> SharedString {
    match show {
        TranslateShow::Both => t("translate_show_both"),
        TranslateShow::Translation => t("translate_show_only"),
    }
}

fn engine_label(engine: TranslateEngine) -> SharedString {
    match engine {
        TranslateEngine::Local => t("translate_engine_local"),
        TranslateEngine::Openai => t("translate_engine_openai"),
        TranslateEngine::Deepl => "DeepL".into(),
        TranslateEngine::Google => "Google".into(),
    }
}

fn size_label(size: CaptionSize) -> SharedString {
    match size {
        CaptionSize::Small => t("captions_size_small"),
        CaptionSize::Medium => t("captions_size_medium"),
        CaptionSize::Large => t("captions_size_large"),
    }
}

fn mode_label(mode: GameMode) -> SharedString {
    match mode {
        GameMode::Auto => t("captions_game_mode_auto"),
        GameMode::On => t("captions_game_mode_on"),
        GameMode::Off => t("captions_game_mode_off"),
    }
}

impl CaptionsPanel {
    fn settings_page(
        &self,
        info: &PlayerSettings,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let prefs = player_prefs::get();
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        if !info.heights.is_empty() || info.audio_only {
            let value = if info.audio_only {
                t("quality_audio_only")
            } else if info.chosen == 0 {
                info.auto_label.clone()
            } else {
                pv::quality_name(info.chosen, &info.rates).into()
            };
            rows.push(
                nav_with("ps-quality", Some("monitor"), t("quality_selection"), value)
                    .on_click(cx.listener(|p, _, _, cx| p.go(Page::Quality, cx)))
                    .into_any_element(),
            );
        }
        let pace = if info.recording {
            nav_with(
                "ps-pace",
                Some("gauge"),
                t("playback_speed_title"),
                pv::speed_label(prefs.speed),
            )
        } else {
            nav_with(
                "ps-pace",
                Some("fast-forward"),
                t("setting_catch_up"),
                pv::catch_up_label(prefs.catch_up),
            )
        };
        rows.push(
            pace.on_click(cx.listener(|p, _, _, cx| p.go(Page::Pace, cx)))
                .into_any_element(),
        );
        rows.push(
            nav_with(
                "ps-fit",
                Some(if prefs.fill { "maximize" } else { "minimize" }),
                t("player_picture_size"),
                pv::fit_label(prefs.fill),
            )
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::Fit, cx)))
            .into_any_element(),
        );
        rows.push(
            nav_with(
                "ps-captions",
                Some("captions"),
                t("captions_title"),
                pv::captions_value(),
            )
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::Main, cx)))
            .into_any_element(),
        );
        rows.push(divider());
        let sound_on = prefs.eq_on || prefs.denoise != player_prefs::DenoiseLevel::Off;
        let open_sound = info.open_sound.clone();
        rows.push(
            row_with(
                "ps-sound",
                Some("sliders-horizontal"),
                t("player_sound_effects"),
            )
            .when(sound_on, |r| {
                r.child(ui::icon("check", 14.).text_color(theme::accent()))
            })
            .child(ui::icon("chevron-right", 14.).text_color(theme::muted()))
            .on_click(move |_, window, cx| open_sound(window, cx))
            .into_any_element(),
        );
        let toggle_stats = info.toggle_stats.clone();
        rows.push(
            toggle_with(
                "ps-stats",
                Some("activity"),
                t("player_stats_title"),
                info.stats,
            )
            .on_click(move |_, window, cx| toggle_stats(window, cx))
            .into_any_element(),
        );
        if let Some(action) = info.screenshot.clone() {
            rows.push(
                row_with("ps-shot", Some("camera"), t("player_screenshot"))
                    .on_click(move |_, window, cx| action(window, cx))
                    .into_any_element(),
            );
        }
        if let Some(action) = info.pop_out.clone() {
            rows.push(
                row_with("ps-pop", Some("picture-in-picture-2"), t("player_pop_out"))
                    .on_click(move |_, window, cx| action(window, cx))
                    .into_any_element(),
            );
        }
        if let Some(action) = info.reload.clone() {
            rows.push(
                row_with("ps-reload", Some("refresh-cw"), t("player_reload"))
                    .on_click(move |_, window, cx| action(window, cx))
                    .into_any_element(),
            );
        }
        rows
    }

    fn main_page(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let prefs = player_prefs::get();
        let on = prefs.captions;
        let translating = prefs.translate;
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        // Game mode, in a word (the game's name cut to fit).
        if on && crate::system::gaming::light() {
            let game = crate::system::gaming::detected().unwrap_or_default();
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(theme::S3))
                    .text_xs()
                    .child(ui::icon("gamepad-2", 14.).text_color(theme::accent()))
                    .child(
                        div()
                            .flex_none()
                            .text_color(theme::accent())
                            .child(t("captions_game_on")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme::dim())
                            .child(game),
                    )
                    .into_any_element(),
            );
        }
        rows.push(
            toggle_row("cp-on", t("captions_title"), on)
                .on_click(move |_, window, cx| {
                    player_prefs::update(|p| p.captions = !on);
                    crate::player::captions::retry();
                    if !on {
                        crate::player::models::ask_for_speech(cx);
                    }
                    window.refresh();
                })
                .into_any_element(),
        );
        rows.push(
            nav_row(
                "cp-spoken",
                t("captions_language"),
                spoken_value(&prefs.caption_language),
            )
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::Spoken, cx)))
            .into_any_element(),
        );
        rows.push(divider());
        rows.push(
            toggle_row("cp-translate", t("translate_title"), on && translating)
                .on_click(move |_, window, cx| {
                    player_prefs::update(|p| {
                        p.translate = !translating;
                        p.captions |= !translating;
                    });
                    crate::player::translate::reset();
                    crate::player::translate_local::retry();
                    crate::player::captions::retry();
                    if !translating {
                        crate::player::models::ask_for_translation(cx);
                    }
                    window.refresh();
                })
                .into_any_element(),
        );
        let dim = |d: Stateful<Div>| d.when(!translating, |d| d.opacity(0.5));
        rows.push(
            dim(nav_row(
                "cp-target",
                t("translate_to"),
                language_name(&crate::player::translate::target()),
            ))
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::Target, cx)))
            .into_any_element(),
        );
        rows.push(
            dim(nav_row(
                "cp-show",
                t("translate_show"),
                show_label(prefs.translate_show),
            ))
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::Show, cx)))
            .into_any_element(),
        );
        rows.push(
            dim(nav_row(
                "cp-engine",
                t("translate_engine"),
                engine_label(prefs.translate_engine),
            ))
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::Engine, cx)))
            .into_any_element(),
        );
        rows.push(divider());
        rows.push(
            nav_row(
                "cp-size",
                t("captions_size"),
                size_label(prefs.caption_size),
            )
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::Size, cx)))
            .into_any_element(),
        );
        rows.push(
            nav_row("cp-look", t("caption_look"), SharedString::default())
                .on_click(cx.listener(|p, _, _, cx| p.go(Page::Look, cx)))
                .into_any_element(),
        );
        rows.push(
            nav_row(
                "cp-game",
                t("captions_game_mode"),
                mode_label(prefs.caption_game_mode),
            )
            .on_click(cx.listener(|p, _, _, cx| p.go(Page::GameMode, cx)))
            .into_any_element(),
        );
        rows.push(divider());
        rows.push(
            row("cp-settings", t("captions_all_settings"))
                .child(ui::icon("settings", 14.).text_color(theme::muted()))
                .on_click(|_, _, cx| crate::pages::settings::open_captions(cx))
                .into_any_element(),
        );
        rows
    }

    /// The choices of a page; picking one goes back to the list.
    fn choices<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        items: Vec<(T, SharedString)>,
        chosen: T,
        set: impl Fn(T, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let set = std::rc::Rc::new(set);
        items
            .into_iter()
            .enumerate()
            .map(|(ix, (value, label))| {
                let set = set.clone();
                choice_row((id, ix), label, value == chosen)
                    .on_click(cx.listener(move |p, _, window, cx| {
                        set(value, cx);
                        let back = p.parent();
                        p.go(back, cx);
                        window.refresh();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn look_page(&self) -> Vec<gpui::AnyElement> {
        let style = player_prefs::get().caption_style;
        let mut text = div();
        for (ix, &(color, _)) in TEXT_COLORS.iter().enumerate() {
            text = text.child(
                swatch(("cp-text", ix), color, style.text == color)
                    .on_click(restyle(move |s| s.text = color)),
            );
        }
        let mut translation = div();
        for (ix, &(color, _)) in TEXT_COLORS.iter().enumerate() {
            translation = translation.child(
                swatch(("cp-tr", ix), color, style.translation == color)
                    .on_click(restyle(move |s| s.translation = color)),
            );
        }
        let mut background = div();
        for (ix, (level, name)) in [
            (0.0, "caption_background_none"),
            (0.45, "caption_background_light"),
            (0.74, "caption_background_dark"),
            (1.0, "caption_background_solid"),
        ]
        .into_iter()
        .enumerate()
        {
            background = background.child(
                chip(("cp-bg", ix), t(name), (style.opacity - level).abs() < 0.02)
                    .on_click(restyle(move |s| s.opacity = level)),
            );
        }
        for (ix, &(color, _)) in BACKGROUNDS.iter().enumerate() {
            background = background.child(
                swatch(("cp-bgc", ix), color, style.background == color)
                    .on_click(restyle(move |s| s.background = color)),
            );
        }
        let mut edge = div();
        for (ix, (value, name)) in [
            (CaptionEdge::None, "caption_edge_none"),
            (CaptionEdge::Shadow, "caption_edge_shadow"),
            (CaptionEdge::Outline, "caption_edge_outline"),
        ]
        .into_iter()
        .enumerate()
        {
            edge = edge.child(
                chip(("cp-edge", ix), t(name), style.edge == value)
                    .on_click(restyle(move |s| s.edge = value)),
            );
        }
        let mut align = div();
        for (ix, (value, name)) in [
            (CaptionAlign::Left, "caption_align_left"),
            (CaptionAlign::Center, "caption_align_center"),
            (CaptionAlign::Right, "caption_align_right"),
        ]
        .into_iter()
        .enumerate()
        {
            align = align.child(
                chip(("cp-align", ix), t(name), style.align == value)
                    .on_click(restyle(move |s| s.align = value)),
            );
        }
        let steady = style.steady;
        let bold = style.bold;
        vec![
            group(t("caption_text_color"), text).into_any_element(),
            group(t("caption_translation_color"), translation).into_any_element(),
            group(t("caption_background"), background).into_any_element(),
            group(t("caption_edge"), edge).into_any_element(),
            group(t("caption_align"), align).into_any_element(),
            toggle_row("cp-steady", t("caption_steady"), steady)
                .on_click(restyle(move |s| s.steady = !steady))
                .into_any_element(),
            toggle_row("cp-bold", t("caption_bold"), bold)
                .on_click(restyle(move |s| s.bold = !bold))
                .into_any_element(),
            divider(),
            row("cp-reset", t("caption_style_reset"))
                .on_click(restyle(|s| *s = CaptionStyle::default()))
                .into_any_element(),
        ]
    }
}

fn divider() -> gpui::AnyElement {
    div()
        .h(px(1.))
        .mx(px(theme::S2))
        .my(px(4.))
        .bg(theme::edge())
        .into_any_element()
}

impl Render for CaptionsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = player_prefs::get();
        let info = self.settings.as_ref().and_then(|source| source(window, cx));
        let (title, rows) = match self.page {
            Page::Settings => (
                t("settings"),
                info.as_ref()
                    .map(|info| self.settings_page(info, cx))
                    .unwrap_or_default(),
            ),
            Page::Quality => {
                let rows = match &info {
                    Some(info) => {
                        let mut items = vec![(0, info.auto_label.clone())];
                        items.extend(
                            info.heights
                                .iter()
                                .filter(|h| **h > 0)
                                .map(|&h| (h, pv::quality_name(h, &info.rates).into())),
                        );
                        items.push((-1, t("quality_audio_only")));
                        let chosen = if info.audio_only { -1 } else { info.chosen };
                        let pick = info.pick.clone();
                        let audio_only = info.audio_only;
                        self.choices(
                            "ps-quality-item",
                            items,
                            chosen,
                            move |h, cx| {
                                // Audio only is a switch: picking it again keeps it.
                                if !(h < 0 && audio_only) {
                                    pick(h, cx)
                                }
                            },
                            cx,
                        )
                    }
                    None => Vec::new(),
                };
                (t("quality_selection"), rows)
            }
            Page::Pace if info.as_ref().is_some_and(|i| i.recording) => {
                let chosen = pv::SPEEDS
                    .iter()
                    .position(|s| (s - prefs.speed).abs() < 1e-3)
                    .unwrap_or(usize::MAX);
                (
                    t("playback_speed_title"),
                    self.choices(
                        "ps-speed-item",
                        (0..pv::SPEEDS.len())
                            .map(|ix| (ix, pv::speed_label(pv::SPEEDS[ix])))
                            .collect(),
                        chosen,
                        |ix, _| player_prefs::update(|p| p.speed = pv::SPEEDS[ix]),
                        cx,
                    ),
                )
            }
            Page::Pace => (
                t("setting_catch_up"),
                self.choices(
                    "ps-catch-up-item",
                    player_prefs::CatchUp::ALL
                        .into_iter()
                        .map(|m| (m, pv::catch_up_label(m)))
                        .collect(),
                    prefs.catch_up,
                    |mode, _| player_prefs::update(|p| p.catch_up = mode),
                    cx,
                ),
            ),
            Page::Fit => (
                t("player_picture_size"),
                self.choices(
                    "ps-fit-item",
                    vec![(false, t("player_fit_desc")), (true, t("player_fill_desc"))],
                    prefs.fill,
                    |fill, _| player_prefs::update(|p| p.fill = fill),
                    cx,
                ),
            ),
            Page::Main => (t("captions_title"), self.main_page(cx)),
            Page::Spoken => {
                let mut items = vec![("auto", t("captions_auto"))];
                items.extend(
                    kciktv_captions::LANGUAGES
                        .iter()
                        .map(|&code| (code, language_name(code))),
                );
                let chosen = kciktv_captions::LANGUAGES
                    .iter()
                    .copied()
                    .find(|&c| c == prefs.caption_language)
                    .unwrap_or("auto");
                (
                    t("captions_language"),
                    self.choices(
                        "cp-spoken-item",
                        items,
                        chosen,
                        |code, cx| {
                            player_prefs::update(|p| {
                                p.captions = true;
                                p.caption_language = code.into();
                            });
                            crate::player::captions::retry();
                            crate::player::models::ask_for_speech(cx);
                        },
                        cx,
                    ),
                )
            }
            Page::Target => {
                let target = crate::player::translate::target();
                let chosen = crate::player::translate::TARGETS
                    .iter()
                    .copied()
                    .find(|&c| c == target)
                    .unwrap_or("");
                let items = crate::player::translate::TARGETS
                    .iter()
                    .map(|&code| (code, language_name(code)))
                    .collect();
                (
                    t("translate_to"),
                    self.choices(
                        "cp-target-item",
                        items,
                        chosen,
                        |code, cx| {
                            player_prefs::update(|p| {
                                p.translate_to = code.into();
                                p.translate = true;
                                p.captions = true;
                            });
                            crate::player::translate::reset();
                            crate::player::captions::retry();
                            crate::player::models::ask_for_translation(cx);
                        },
                        cx,
                    ),
                )
            }
            Page::Show => (
                t("translate_show"),
                self.choices(
                    "cp-show-item",
                    [TranslateShow::Both, TranslateShow::Translation]
                        .into_iter()
                        .map(|s| (s, show_label(s)))
                        .collect(),
                    prefs.translate_show,
                    |show, _| player_prefs::update(|p| p.translate_show = show),
                    cx,
                ),
            ),
            Page::Engine => (
                t("translate_engine"),
                self.choices(
                    "cp-engine-item",
                    [
                        TranslateEngine::Local,
                        TranslateEngine::Google,
                        TranslateEngine::Deepl,
                        TranslateEngine::Openai,
                    ]
                    .into_iter()
                    .map(|e| (e, engine_label(e)))
                    .collect(),
                    prefs.translate_engine,
                    |engine, cx| {
                        player_prefs::update(|p| p.translate_engine = engine);
                        crate::player::translate::reset();
                        crate::player::translate_local::retry();
                        if engine == TranslateEngine::Local {
                            crate::player::models::ask_for_translation(cx);
                        }
                    },
                    cx,
                ),
            ),
            Page::Size => (
                t("captions_size"),
                self.choices(
                    "cp-size-item",
                    [CaptionSize::Small, CaptionSize::Medium, CaptionSize::Large]
                        .into_iter()
                        .map(|s| (s, size_label(s)))
                        .collect(),
                    prefs.caption_size,
                    |size, _| player_prefs::update(|p| p.caption_size = size),
                    cx,
                ),
            ),
            Page::Look => (t("caption_look"), self.look_page()),
            Page::GameMode => (
                t("captions_game_mode"),
                self.choices(
                    "cp-game-item",
                    [GameMode::Auto, GameMode::On, GameMode::Off]
                        .into_iter()
                        .map(|m| (m, mode_label(m)))
                        .collect(),
                    prefs.caption_game_mode,
                    |mode, _| {
                        player_prefs::update(|p| p.caption_game_mode = mode);
                        crate::player::captions::retry();
                    },
                    cx,
                ),
            ),
        };
        let on_close = self.on_close.clone();
        let header = if self.page == self.root() {
            div()
                .flex()
                .items_center()
                .h(px(40.))
                .pl(px(theme::S3))
                .pr(px(4.))
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .id("cp-close")
                        .size(px(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::glass_fill_hover()))
                        .child(ui::icon("x", 16.).text_color(theme::muted()))
                        .on_click(move |_, window, cx| on_close(window, cx)),
                )
        } else {
            div().flex().items_center().h(px(40.)).px(px(4.)).child(
                div()
                    .id("cp-back")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(32.))
                    .pl(px(4.))
                    .pr(px(theme::S3))
                    .rounded(px(theme::R_MD))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::glass_fill_hover()))
                    .child(ui::icon("chevron-left", 16.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .on_click(cx.listener(|p, _, _, cx| {
                        let back = p.parent();
                        p.go(back, cx)
                    })),
            )
        };
        theme::float_pane_r(theme::R_PANEL)
            .id("captions-panel")
            .occlude()
            .w(px(300.))
            .max_h_full()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(header.border_b_1().border_color(theme::edge()))
            .child(
                div()
                    .id(("captions-panel-body", self.page as usize))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(4.))
                    .children(rows),
            )
    }
}
