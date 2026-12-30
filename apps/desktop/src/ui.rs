//! Shared visual building blocks: icons, loading skeletons, spinners and enter animations.
//! Show `skeleton(..)` shapes laid out like the pending content (`spinner` only for small inline
//! waits), then wrap the content in `fade_in(id, ..)` with an id that changes with it.

pub(crate) mod appearance;
pub(crate) mod backdrop;
pub(crate) mod cards;
pub(crate) mod channel_actions;
pub(crate) mod close_prompt;
pub(crate) mod filter_bar;
pub(crate) mod font_pref;
pub(crate) mod images;
pub(crate) mod kit;
pub(crate) mod link_prompt;
pub(crate) mod picture_view;
pub(crate) mod qr;
pub(crate) mod shortcuts;
pub(crate) mod sidebar;
pub(crate) mod theme;
pub(crate) mod titlebar;
pub(crate) mod widgets;

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Div, ElementId, IntoElement, ParentElement, Styled, Svg,
    Transformation, div, ease_in_out, percentage, px, svg,
};

/// Empty drag preview for edge drags: the edge itself moves.
pub struct NoDragImage;

impl gpui::Render for NoDragImage {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::Empty
    }
}

/// A Lucide icon by file name (without `.svg`), `size` px square. Colour with `.text_color(..)`.
pub fn icon(name: &str, size: f32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(theme::text())
}

/// Kick's Kicks gem, in its own colours.
pub fn kicks(size: f32) -> gpui::Img {
    gpui::img("icons/kicks.svg").size(px(size)).flex_shrink_0()
}

/// [`icon`] tinted `tint`, except `"kicks"`, which keeps Kick's colours ([`kicks`]).
pub fn glyph(name: &str, size: f32, tint: impl Into<gpui::Hsla>) -> AnyElement {
    if name == "kicks" {
        kicks(size).into_any_element()
    } else {
        icon(name, size).text_color(tint.into()).into_any_element()
    }
}

/// A glass placeholder block with a shimmer sweeping across it.
pub fn skeleton(
    id: impl Into<ElementId>,
    w: impl Into<gpui::Length>,
    h: impl Into<gpui::Length>,
    radius: f32,
) -> impl IntoElement {
    shimmer_block(id, w, h, radius, theme::skeleton())
}

/// The shimmer's start: every skeleton sweeps in step, so the light crosses the page as one band.
static SHIMMER_EPOCH: std::sync::LazyLock<std::time::Instant> =
    std::sync::LazyLock::new(std::time::Instant::now);

/// One sweep across the window, in seconds (plus a rest).
const SHIMMER_PERIOD: f32 = 1.8;

/// A placeholder with a light band sweeping left to right in window space.
pub(crate) fn shimmer_block(
    id: impl Into<ElementId>,
    w: impl Into<gpui::Length>,
    h: impl Into<gpui::Length>,
    radius: f32,
    base: gpui::Rgba,
) -> impl IntoElement {
    div()
        .relative()
        .w(w.into())
        .h(h.into())
        .flex_shrink_0()
        .rounded(px(radius))
        .bg(base)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1000)).repeat(),
            move |this, _| this.child(shimmer(radius)),
        )
}

/// The light band, clipped to the block by a content mask so its rounded corners stay.
fn shimmer(radius: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = f32::from(window.viewport_size().width).max(1.);
            let band = (width * 0.22).clamp(160., 420.);
            let phase = (SHIMMER_EPOCH.elapsed().as_secs_f32() / SHIMMER_PERIOD).fract();
            // From off the left edge to off the right, then rest a little past it.
            let center = -band + phase * (width + band * 3.);
            let x0 = f32::from(bounds.origin.x);
            let w = f32::from(bounds.size.width).max(1.);
            let (a, m, b) = (center - band / 2., center, center + band / 2.);
            if b <= x0 || a >= x0 + w {
                return;
            }
            let corners = gpui::Corners::all(px(radius));
            let glow = gpui::hsla(0., 0., 1., 0.075);
            let clear = gpui::hsla(0., 0., 1., 0.);
            let frac = |x: f32| (x - x0) / w;
            for (from, to, c0, c1) in [(a, m, clear, glow), (m, b, glow, clear)] {
                let lo = from.max(x0);
                let hi = to.min(x0 + w);
                if hi <= lo {
                    continue;
                }
                let mask = gpui::Bounds::from_corners(
                    gpui::point(px(lo), bounds.origin.y),
                    gpui::point(px(hi), bounds.origin.y + bounds.size.height),
                );
                let fill = gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(c0, frac(from)),
                    gpui::linear_color_stop(c1, frac(to)),
                );
                window.with_content_mask(Some(gpui::ContentMask { bounds: mask }), |window| {
                    window.paint_quad(gpui::quad(
                        bounds,
                        corners,
                        fill,
                        gpui::Edges::default(),
                        gpui::transparent_black(),
                        gpui::BorderStyle::default(),
                    ));
                });
            }
        },
    )
    .absolute()
    .inset_0()
}

/// A few skeleton text lines (the last one shorter).
pub fn skeleton_lines(id: &str, lines: usize, line_h: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .children((0..lines).map(|i| {
            let w = if i + 1 == lines && lines > 1 {
                gpui::relative(0.6)
            } else {
                gpui::relative(1.)
            };
            skeleton(
                ElementId::Name(format!("{id}-l{i}").into()),
                w,
                px(line_h),
                4.,
            )
        }))
}

/// A spinning loader for small inline waits.
pub fn spinner(id: impl Into<ElementId>, size: f32) -> impl IntoElement {
    icon("loader-circle", size)
        .text_color(theme::muted())
        .with_animation(
            id,
            Animation::new(Duration::from_millis(900)).repeat(),
            |this, delta| this.with_transformation(Transformation::rotate(percentage(delta))),
        )
}

/// Fades and slides content in once (220 ms).
pub fn fade_in(id: impl Into<ElementId>, child: impl IntoElement) -> AnyElement {
    div()
        .child(child)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(220)).with_easing(ease_in_out),
            |this, delta| crate::ui::kit::nudge(this.opacity(delta), 0., (1. - delta) * 6.),
        )
        .into_any_element()
}
