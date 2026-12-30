//! Settings › Appearance: accent colour, base tone, the backdrop (clouds or a custom picture) and page pictures.

use super::{SettingsPage, block, row, segmented};
use crate::ui::appearance::{self, ACCENTS, BASES, Backdrop};
use crate::system::i18n::t;
use crate::{ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, Context, Entity, FontWeight, ParentElement, SharedString, Styled, Subscription,
    Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use gpui_component::switch::Switch;

pub(super) struct AppearanceUi {
    hex: Entity<InputState>,
    blur: Entity<SliderState>,
    dim: Entity<SliderState>,
    /// The typed colour could not be parsed.
    hex_error: bool,
}

impl AppearanceUi {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) -> (AppearanceUi, Vec<Subscription>) {
        let a = appearance::get();
        let hex = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("#53fc18")
                .default_value(appearance::hex_text(a.accent))
        });
        let blur = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(a.image_blur * 100.)
        });
        let dim = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(a.image_dim * 100.)
        });
        let mut subs = vec![cx.subscribe_in(
            &hex,
            window,
            |page, input, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    let text = input.read(cx).value().to_string();
                    match appearance::parse_hex(&text) {
                        Some(color) => {
                            page.appearance.hex_error = false;
                            appearance::update(|a| a.accent = color, cx);
                        }
                        None => page.appearance.hex_error = !text.trim().is_empty(),
                    }
                    cx.notify();
                }
                _ => {}
            },
        )];
        for (slider, set) in [
            (
                &blur,
                (|a: &mut appearance::Appearance, v| a.image_blur = v)
                    as fn(&mut appearance::Appearance, f32),
            ),
            (&dim, |a, v| a.image_dim = v),
        ] {
            subs.push(cx.subscribe(slider, move |_, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event;
                let value = (value.start() / 100.).clamp(0., 1.);
                appearance::update(|a| set(a, value), cx);
                cx.notify();
            }));
        }
        (
            AppearanceUi {
                hex,
                blur,
                dim,
                hex_error: false,
            },
            subs,
        )
    }
}

/// A round colour swatch; the chosen one ringed and ticked.
fn swatch(
    id: impl Into<gpui::ElementId>,
    color: u32,
    tip: SharedString,
    on: bool,
) -> gpui::Stateful<gpui::Div> {
    let tick = if theme::luminance(color) > 0.36 {
        gpui::rgb(0x0d0d0d)
    } else {
        gpui::rgb(0xffffff)
    };
    div()
        .id(id)
        .size(px(34.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .cursor_pointer()
        .map(|d| {
            if on {
                d.border_color(theme::text())
            } else {
                d.border_color(gpui::transparent_black())
                    .hover(|s| s.border_color(theme::ink(0.35)))
            }
        })
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(
            div()
                .size(px(26.))
                .rounded_full()
                .bg(gpui::rgb(color))
                .border_1()
                // Dark tones need a visible edge on the dark page.
                .border_color(theme::ink(if theme::luminance(color) < 0.02 {
                    0.3
                } else {
                    0.12
                }))
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.child(ui::icon("check", 14.).text_color(tick))),
        )
}

/// A small sample of accent-coloured controls, to judge a pick at once.
fn preview() -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(theme::S2))
        .p(px(theme::S3))
        .rounded(px(theme::R_CARD))
        .bg(theme::field())
        .border_1()
        .border_color(theme::edge())
        .child(widgets::primary_button(
            "appearance-sample-follow",
            t("follow"),
        ))
        .child(widgets::chip(
            "appearance-sample-chip",
            t("appearance_sample_chip"),
            true,
        ))
        .child(
            div()
                .w(px(120.))
                .child(widgets::progress(0.62, 4., theme::accent())),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::accent())
                .child("KCIKTV"),
        )
}

impl SettingsPage {
    pub(super) fn appearance_rows(&mut self, cx: &mut Context<SettingsPage>) -> Vec<AnyElement> {
        let a = appearance::get();
        let ui = &self.appearance;

        let mut swatches = div().flex().flex_wrap().items_center().gap(px(6.));
        for (color, key) in ACCENTS {
            swatches = swatches.child(
                swatch(
                    SharedString::from(format!("accent-{color:06x}")),
                    color,
                    t(key),
                    a.accent == color,
                )
                .on_click(cx.listener(move |page, _, window, cx| {
                    appearance::update(|a| a.accent = color, cx);
                    page.appearance.hex_error = false;
                    let text = appearance::hex_text(color);
                    page.appearance
                        .hex
                        .update(cx, |input, cx| input.set_value(text, window, cx));
                    cx.notify();
                })),
            );
        }
        let custom = !ACCENTS.iter().any(|(c, _)| *c == a.accent);
        let hex_row = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .size(px(26.))
                    .flex_none()
                    .rounded_full()
                    .bg(theme::accent())
                    .border_1()
                    .border_color(if custom {
                        theme::text().into()
                    } else {
                        theme::ink(0.12)
                    }),
            )
            .child(div().w(px(140.)).child(Input::new(&ui.hex).h(px(32.))))
            .when(ui.hex_error, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(theme::danger())
                        .child(t("appearance_hex_invalid")),
                )
            })
            .when(a.accent != theme::KICK_GREEN, |d| {
                d.child(
                    widgets::button("accent-reset", t("appearance_reset")).on_click(cx.listener(
                        |page, _, window, cx| {
                            appearance::update(|a| a.accent = theme::KICK_GREEN, cx);
                            page.appearance.hex_error = false;
                            page.appearance.hex.update(cx, |input, cx| {
                                input.set_value(appearance::hex_text(theme::KICK_GREEN), window, cx)
                            });
                            cx.notify();
                        },
                    )),
                )
            });
        let accent = block(
            t("appearance_accent"),
            Some(t("appearance_accent_hint")),
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(theme::S3))
                .child(swatches)
                .child(hex_row)
                .child(preview()),
        );

        let style = row(
            t("appearance_backdrop"),
            Some(t("appearance_backdrop_hint")),
            segmented(
                "backdrop-style",
                a.backdrop,
                vec![
                    (Backdrop::Aurora, t("appearance_backdrop_aurora")),
                    (Backdrop::Glow, t("appearance_backdrop_glow")),
                    (Backdrop::Plain, t("appearance_backdrop_plain")),
                    (Backdrop::Image, t("appearance_backdrop_image")),
                ],
                |style, _, cx| appearance::update(|a| a.backdrop = style, cx),
            ),
        );
        let mut bases = div().flex().items_center().gap(px(4.));
        for (color, key) in BASES {
            bases = bases.child(
                swatch(
                    SharedString::from(format!("base-{color:06x}")),
                    color,
                    t(key),
                    a.base == color,
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    appearance::update(|a| a.base = color, cx);
                    cx.notify();
                })),
            );
        }
        let base = row(t("appearance_base"), Some(t("appearance_base_hint")), bases);
        let mut rows = vec![accent, style];

        if a.backdrop == Backdrop::Image {
            let name: SharedString = a
                .image
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| t("appearance_image_none").to_string())
                .into();
            let has_image = a.image.is_some();
            let chooser = div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .min_w_0()
                .child(ui::icon("image", 16.).text_color(theme::muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(if has_image {
                            theme::text()
                        } else {
                            theme::dim()
                        })
                        .child(name),
                )
                .child(
                    widgets::button("appearance-pick-image", t("appearance_image_pick")).on_click(
                        cx.listener(|_, _, _, cx| {
                            let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: true,
                                directories: false,
                                multiple: false,
                                prompt: Some(t("appearance_image_pick")),
                            });
                            cx.spawn(async move |page, cx| {
                                let Ok(Ok(Some(paths))) = picked.await else {
                                    return;
                                };
                                let Some(path) = paths.into_iter().next() else {
                                    return;
                                };
                                let _ = page.update(cx, |_, cx| {
                                    appearance::update(
                                        |a| a.image = Some(path.to_string_lossy().to_string()),
                                        cx,
                                    );
                                    cx.notify();
                                });
                            })
                            .detach();
                        }),
                    ),
                )
                .when(has_image, |d| {
                    d.child(
                        widgets::icon_button(
                            "appearance-clear-image",
                            "x",
                            t("appearance_image_remove"),
                        )
                        .on_click(cx.listener(|_, _, _, cx| {
                            appearance::update(|a| a.image = None, cx);
                            cx.notify();
                        })),
                    )
                });
            rows.push(block(
                t("appearance_image"),
                Some(t("appearance_image_hint")),
                div().w_full().child(chooser),
            ));
            let slider = |label: SharedString, state: &Entity<SliderState>, value: f32| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .w(px(300.))
                    .child(
                        div()
                            .w(px(80.))
                            .flex_none()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(label),
                    )
                    .child(div().flex_1().child(Slider::new(state)))
                    .child(
                        div()
                            .w(px(40.))
                            .flex_none()
                            .text_xs()
                            .text_right()
                            .font_family(theme::FONT_MONO)
                            .child(format!("{:.0}%", value * 100.)),
                    )
            };
            rows.push(row(
                t("appearance_image_look"),
                None,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S2))
                    .child(slider(t("appearance_image_blur"), &ui.blur, a.image_blur))
                    .child(slider(t("appearance_image_dim"), &ui.dim, a.image_dim)),
            ));
        } else {
            rows.push(base);
        }
        rows.push(row(
            t("appearance_page_pictures"),
            Some(t("appearance_page_pictures_hint")),
            Switch::new("appearance-page-pictures")
                .checked(a.page_pictures)
                .on_click(|on, _, cx| {
                    let on = *on;
                    appearance::update(|a| a.page_pictures = on, cx);
                }),
        ));
        rows
    }
}
