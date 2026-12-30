//! How a new chat line comes in (Settings › chat › new message animation). Paint-only: the line keeps its
//! laid-out size so nothing jumps. GPUI can't rotate or scale elements, so mobile's flip/rotate/swing/zoom are
//! missing.

use crate::pages::settings::EntryAnimation;
use crate::ui::theme;
use gpui::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window, fill, point, px, size,
};
use std::time::Duration;

/// How long each animation runs.
pub(super) fn duration(animation: EntryAnimation) -> Duration {
    Duration::from_millis(match animation {
        EntryAnimation::None => 0,
        EntryAnimation::Fade => 260,
        EntryAnimation::SlideLeft | EntryAnimation::SlideRight => 320,
        EntryAnimation::SlideBottom | EntryAnimation::SlideTop => 300,
        EntryAnimation::Bounce => 460,
        EntryAnimation::Typewriter => 420,
        EntryAnimation::Curtain => 360,
        EntryAnimation::Expand => 340,
        EntryAnimation::Flash => 900,
    })
}

/// What a line looks like at one point of its entry.
#[derive(Clone, Copy)]
pub(super) struct Fx {
    opacity: f32,
    dx: f32,
    dy: f32,
    /// The hidden share of each side: left, top, right, bottom (0: all shown).
    clip: [f32; 4],
    /// The strength of the accent light behind the line (0: none).
    flash: f32,
}

impl Fx {
    const REST: Fx = Fx {
        opacity: 1.,
        dx: 0.,
        dy: 0.,
        clip: [0.; 4],
        flash: 0.,
    };
}

fn ease_out_cubic(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

fn ease_out_quint(t: f32) -> f32 {
    1. - (1. - t).powi(5)
}

/// Overshoots a little past the end and settles back (above 1 near the end).
fn ease_out_back(t: f32) -> f32 {
    const C1: f32 = 1.9;
    const C3: f32 = C1 + 1.;
    1. + C3 * (t - 1.).powi(3) + C1 * (t - 1.).powi(2)
}

/// The look of `animation` at linear progress `t` (0..=1).
pub(super) fn fx(animation: EntryAnimation, t: f32) -> Fx {
    let t = t.clamp(0., 1.);
    if t >= 1. {
        return Fx::REST;
    }
    let mut fx = Fx::REST;
    match animation {
        EntryAnimation::None => {}
        EntryAnimation::Fade => fx.opacity = ease_out_cubic(t),
        EntryAnimation::SlideLeft | EntryAnimation::SlideRight => {
            let e = ease_out_quint(t);
            let from = if animation == EntryAnimation::SlideLeft {
                -72.
            } else {
                72.
            };
            fx.dx = from * (1. - e);
            fx.opacity = ease_out_cubic(t);
        }
        EntryAnimation::SlideBottom | EntryAnimation::SlideTop => {
            let e = ease_out_quint(t);
            let from = if animation == EntryAnimation::SlideBottom {
                22.
            } else {
                -18.
            };
            fx.dy = from * (1. - e);
            fx.opacity = ease_out_cubic(t);
        }
        EntryAnimation::Bounce => {
            fx.dy = 26. * (1. - ease_out_back(t));
            fx.opacity = (t * 3.).min(1.);
        }
        EntryAnimation::Typewriter => {
            fx.clip[2] = 1. - ease_out_cubic(t);
            fx.opacity = (t * 4.).min(1.);
        }
        EntryAnimation::Curtain => {
            fx.clip[3] = 1. - ease_out_cubic(t);
            fx.opacity = (t * 3.).min(1.);
        }
        EntryAnimation::Expand => {
            let hidden = (1. - ease_out_cubic(t)) / 2.;
            fx.clip = [hidden, hidden, hidden, hidden];
            fx.opacity = ease_out_cubic(t);
        }
        EntryAnimation::Flash => {
            fx.opacity = (t * 5.).min(1.);
            // Lights up at once, fades out slowly.
            fx.flash = (1. - t).powi(2);
        }
    }
    fx
}

/// A chat line coming in: see the module.
pub(super) struct Entry {
    child: Option<AnyElement>,
    fx: Fx,
}

impl Entry {
    pub(super) fn new(child: AnyElement) -> Self {
        Entry {
            child: Some(child),
            fx: Fx::REST,
        }
    }

    pub(super) fn fx(mut self, fx: Fx) -> Self {
        self.fx = fx;
        self
    }
}

impl IntoElement for Entry {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Entry {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let mut child = self.child.take().expect("laid out once");
        (child.request_layout(window, cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_element_offset(point(px(self.fx.dx), px(self.fx.dy)), |window| {
            child.prepaint(window, cx)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let fx = self.fx;
        let moved = Bounds {
            origin: bounds.origin + point(px(fx.dx), px(fx.dy)),
            size: bounds.size,
        };
        let (w, h) = (moved.size.width, moved.size.height);
        let [l, t, r, b] = fx.clip;
        let shown = Bounds {
            origin: moved.origin + point(w * l, h * t),
            size: size(w * (1. - l - r).max(0.), h * (1. - t - b).max(0.)),
        };
        window.with_content_mask(Some(ContentMask { bounds: shown }), |window| {
            window.with_element_opacity(Some(fx.opacity), |window| {
                if fx.flash > 0. {
                    let mut light = theme::accent();
                    light.a = 0.2 * fx.flash;
                    window.paint_quad(fill(moved, light).corner_radii(px(8.)));
                }
                child.paint(window, cx);
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [EntryAnimation; 11] = [
        EntryAnimation::None,
        EntryAnimation::Fade,
        EntryAnimation::SlideLeft,
        EntryAnimation::SlideRight,
        EntryAnimation::SlideBottom,
        EntryAnimation::SlideTop,
        EntryAnimation::Bounce,
        EntryAnimation::Typewriter,
        EntryAnimation::Curtain,
        EntryAnimation::Expand,
        EntryAnimation::Flash,
    ];

    #[test]
    fn every_animation_ends_at_rest() {
        for animation in ALL {
            let end = fx(animation, 1.);
            assert_eq!(
                (end.opacity, end.dx, end.dy, end.clip, end.flash),
                (1., 0., 0., [0.; 4], 0.),
                "{animation:?}"
            );
        }
    }

    #[test]
    fn the_wipes_show_more_as_they_go() {
        for animation in [
            EntryAnimation::Typewriter,
            EntryAnimation::Curtain,
            EntryAnimation::Expand,
        ] {
            let hidden = |t: f32| fx(animation, t).clip.iter().sum::<f32>();
            assert!(
                hidden(0.) > hidden(0.5) && hidden(0.5) > hidden(0.9),
                "{animation:?}"
            );
        }
    }

    #[test]
    fn bounce_overshoots_then_settles() {
        assert!((0..100).any(|i| fx(EntryAnimation::Bounce, i as f32 / 100.).dy < 0.));
        assert!(fx(EntryAnimation::Bounce, 0.).dy > 20.);
    }
}
