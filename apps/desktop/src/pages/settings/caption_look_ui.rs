//! Settings › Captions › Look: a draggable preview and the caption's size, colours, background, edge,
//! weight and position.

use super::{SettingsPage, block, segmented};
use crate::player::caption_look::{self, BACKGROUNDS, TEXT_COLORS};
use crate::system::i18n::t;
use crate::player::player_prefs::{self, CaptionAlign, CaptionEdge, CaptionSize, CaptionStyle};
use crate::ui::theme;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, ParentElement, SharedString, Styled, Subscription,
    Window, div, prelude::*, px,
};
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use gpui_component::switch::Switch;

/// The sliders: size, background opacity, and horizontal and vertical position.
pub(super) struct CaptionLookUi {
    scale: Entity<SliderState>,
    opacity: Entity<SliderState>,
    x: Entity<SliderState>,
    y: Entity<SliderState>,
}

type Set = fn(&mut CaptionStyle, f32);

impl CaptionLookUi {
    pub(super) fn new(cx: &mut Context<SettingsPage>) -> (CaptionLookUi, Vec<Subscription>) {
        let style = player_prefs::get().caption_style;
        let slider = |cx: &mut Context<SettingsPage>, min: f32, max: f32, value: f32| {
            cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(1.)
                    .default_value(value)
            })
        };
        let scale = slider(cx, 50., 250., style.scale * 100.);
        let opacity = slider(cx, 0., 100., style.opacity * 100.);
        let x = slider(cx, 0., 100., style.x * 100.);
        let y = slider(cx, 0., 100., style.y * 100.);
        let mut subs = Vec::new();
        for (state, set) in [
            (&scale, (|s: &mut CaptionStyle, v: f32| s.scale = v) as Set),
            (&opacity, |s, v| s.opacity = v),
            (&x, |s, v| s.x = v),
            (&y, |s, v| s.y = v),
        ] {
            subs.push(cx.subscribe(state, move |_, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event;
                let value = value.start() / 100.;
                // Saved once the slider rests, not on every step.
                player_prefs::update_soon(|p| set(&mut p.caption_style, value));
                cx.notify();
            }));
        }
        (
            CaptionLookUi {
                scale,
                opacity,
                x,
                y,
            },
            subs,
        )
    }

    /// The sliders follow changes made elsewhere (a dragged caption, the quick menu, a reset).
    pub(super) fn sync(&self, window: &mut Window, cx: &mut Context<SettingsPage>) {
        let style = player_prefs::get().caption_style;
        for (state, value) in [
            (&self.scale, style.scale),
            (&self.opacity, style.opacity),
            (&self.x, style.x),
            (&self.y, style.y),
        ] {
            let want = (value * 100.).round();
            if (state.read(cx).value().start() - want).abs() >= 1. {
                state.update(cx, |s, cx| s.set_value(want, window, cx));
            }
        }
    }
}

impl SettingsPage {
    pub(super) fn caption_look_rows(&mut self) -> Vec<AnyElement> {
        let prefs = player_prefs::get();
        let style = prefs.caption_style.clone();
        let ui = &self.caption_look;
        let sample: SharedString = format!(
            "{}\n\u{2}{}",
            t("caption_sample"),
            t("caption_sample_translation")
        )
        .into();

        let controls = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(240.))
            .gap(px(theme::S3))
            .child(line(
                t("captions_size"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div().flex().child(segmented(
                            "caption-size",
                            prefs.caption_size,
                            CaptionSize::ALL
                                .iter()
                                .map(|&s| {
                                    (
                                        s,
                                        match s {
                                            CaptionSize::Small => t("captions_size_small"),
                                            CaptionSize::Medium => t("captions_size_medium"),
                                            CaptionSize::Large => t("captions_size_large"),
                                        },
                                    )
                                })
                                .collect(),
                            |s, window, _| {
                                // A preset resets the fine size.
                                player_prefs::update(|p| {
                                    p.caption_size = s;
                                    p.caption_style.scale = 1.0;
                                });
                                window.refresh();
                            },
                        )),
                    )
                    .child(slider_line(&ui.scale, style.scale)),
            ))
            .child(line(
                t("caption_text_color"),
                swatches("caption-text", style.text, TEXT_COLORS, |s, c| s.text = c),
            ))
            .child(line(
                t("caption_translation_color"),
                swatches(
                    "caption-translation",
                    style.translation,
                    TEXT_COLORS,
                    |s, c| s.translation = c,
                ),
            ))
            .child(line(
                t("caption_background"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(swatches(
                        "caption-background",
                        style.background,
                        BACKGROUNDS,
                        |s, c| s.background = c,
                    ))
                    .child(slider_line(&ui.opacity, style.opacity)),
            ))
            .child(line(
                t("caption_edge"),
                div().flex().child(segmented(
                    "caption-edge",
                    style.edge,
                    vec![
                        (CaptionEdge::None, t("caption_edge_none")),
                        (CaptionEdge::Shadow, t("caption_edge_shadow")),
                        (CaptionEdge::Outline, t("caption_edge_outline")),
                    ],
                    |edge, window, _| {
                        player_prefs::update(|p| p.caption_style.edge = edge);
                        window.refresh();
                    },
                )),
            ))
            .child(line(
                t("caption_align"),
                div().flex().child(segmented(
                    "caption-align",
                    style.align,
                    vec![
                        (CaptionAlign::Left, t("caption_align_left")),
                        (CaptionAlign::Center, t("caption_align_center")),
                        (CaptionAlign::Right, t("caption_align_right")),
                    ],
                    |align, window, _| {
                        player_prefs::update(|p| p.caption_style.align = align);
                        window.refresh();
                    },
                )),
            ))
            .child(line(
                t("caption_steady"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(
                        Switch::new("caption-steady")
                            .checked(style.steady)
                            .on_click(|on, window, _| {
                                let on = *on;
                                player_prefs::update(|p| p.caption_style.steady = on);
                                window.refresh();
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(t("caption_steady_hint")),
                    ),
            ))
            .child(line(
                t("caption_bold"),
                div()
                    .flex()
                    .child(Switch::new("caption-bold").checked(style.bold).on_click(
                        |on, window, _| {
                            let on = *on;
                            player_prefs::update(|p| p.caption_style.bold = on);
                            window.refresh();
                        },
                    )),
            ));

        // Position: nine spots, then exact horizontal and vertical sliders.
        let mut grid = div().flex().flex_col().gap(px(3.));
        for (r, y) in [0.0f32, 0.5, 1.0].into_iter().enumerate() {
            let mut cells = div().flex().gap(px(3.));
            for (c, x) in [0.0f32, 0.5, 1.0].into_iter().enumerate() {
                let on = (style.x - x).abs() < 0.02 && (style.y - y).abs() < 0.02;
                cells = cells.child(
                    div()
                        .id(("caption-spot", r * 3 + c))
                        .w(px(26.))
                        .h(px(16.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(if on {
                            theme::accent().into()
                        } else {
                            theme::edge()
                        })
                        .bg(if on {
                            theme::selected()
                        } else {
                            theme::field()
                        })
                        .cursor_pointer()
                        .hover(|d| d.bg(theme::hover()))
                        .on_click(move |_: &ClickEvent, window, _| {
                            player_prefs::update(|p| {
                                p.caption_style.x = x;
                                p.caption_style.y = y;
                            });
                            window.refresh();
                        }),
                );
            }
            grid = grid.child(cells);
        }
        let place = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .child(grid)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(t("caption_place_hint")),
                    ),
            )
            .child(labelled(t("caption_across"), slider_line(&ui.x, style.x)))
            .child(labelled(t("caption_down"), slider_line(&ui.y, style.y)));

        let preview = div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .w(px(356.))
            .flex_none()
            .child(caption_look::preview(sample))
            .child(line(t("caption_place"), place))
            .child(
                div().flex().child(
                    crate::ui::widgets::ghost_button(
                        "caption-style-reset",
                        Some("refresh-cw"),
                        t("caption_style_reset"),
                    )
                    .h(px(28.))
                    .on_click(|_: &ClickEvent, window, _| {
                        player_prefs::update(|p| p.caption_style = CaptionStyle::default());
                        window.refresh();
                    }),
                ),
            );

        vec![block(
            t("caption_look"),
            Some(t("caption_look_hint")),
            div()
                .flex()
                .flex_wrap()
                .flex_1()
                .min_w_0()
                .gap(px(theme::S4 + 4.))
                .child(preview)
                .child(controls),
        )]
    }
}

fn line(label: SharedString, control: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_xs().text_color(theme::muted()).child(label))
        .child(control)
}

fn labelled(label: SharedString, control: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .child(
            div()
                .w(px(56.))
                .flex_none()
                .text_xs()
                .text_color(theme::muted())
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(control))
}

fn slider_line(state: &Entity<SliderState>, value: f32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .child(div().flex_1().min_w(px(120.)).child(Slider::new(state)))
        .child(
            div()
                .w(px(40.))
                .flex_none()
                .text_xs()
                .text_right()
                .font_family(theme::FONT_MONO)
                .child(format!("{:.0}%", value * 100.)),
        )
}

/// Colour dots; the chosen one ringed.
fn swatches(
    id: &'static str,
    current: u32,
    colors: &'static [(u32, &'static str)],
    set: fn(&mut CaptionStyle, u32),
) -> gpui::Div {
    let mut row = div().flex().flex_wrap().gap(px(8.));
    for (i, &(color, name)) in colors.iter().enumerate() {
        let on = current == color;
        row = row.child(
            div()
                .id((id, i))
                .size(px(24.))
                .rounded_full()
                .p(px(2.))
                .border_2()
                .border_color(if on {
                    theme::accent().into()
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(t(name)).build(window, cx)
                })
                .on_click(move |_: &ClickEvent, window, _| {
                    player_prefs::update(|p| set(&mut p.caption_style, color));
                    window.refresh();
                })
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .bg(gpui::rgb(color))
                        .border_1()
                        .border_color(theme::edge_strong()),
                ),
        );
    }
    row
}
