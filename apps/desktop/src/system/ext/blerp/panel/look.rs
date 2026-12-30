//! The extension's palette and the small pieces its screens share.

use crate::ui::images;
use gpui::{
    AnyElement, FontWeight, IntoElement, ObjectFit, ParentElement, SharedString, Styled, div, img,
    prelude::*, px,
};

/// The extension's palette (its defaults; `c*` from light to dark).
pub(super) const C3: u32 = 0xD1D4DA;
pub(super) const C5: u32 = 0x9CA1AC;
pub(super) const C6: u32 = 0x5C616C;
pub(super) const C7: u32 = 0x2C2E32;
pub(super) const C8: u32 = 0x25272B;
pub(super) const C9: u32 = 0x1A1B1E;
pub(super) const C10: u32 = 0x141518;
pub(super) const NOT_BLACK: u32 = 0xF3F3F3;
pub(super) const SEAFOAM: u32 = 0x0FEBC5;
pub(super) const POPN_YELLOW: u32 = 0xFFD400;
pub(super) const IBIS_RED: u32 = 0xFE295C;
/// Secondary text (`textSecondary`, `grey2`).
pub(super) const TEXT2: u32 = 0xB7BBC4;
/// The currency marks the extension shows.
pub(super) const BEET_ICON: &str = "https://cdn.blerp.com/design/browser-extension/beet.svg";
pub(super) const POINTS_ICON: &str = "https://cdn.blerp.com/design/browser-extension/cp_sub.svg";
/// Its pictures: play confetti, the sending sound, the empty grid's ghost, the signed-out logo, the default avatar.
pub(super) const CONFETTI_GIF: &str =
    "https://cdn.blerp.com/design/browser-extension/giftconfetti.gif";
pub(super) const ENGAGING_GIF: &str = "https://cdn.blerp.com/design/emotes/angry_transparent.gif";
pub(super) const GHOST_GIF: &str = "https://cdn.blerp.com/design/emotes/ghost_gif.gif";
pub(super) const LOGO: &str =
    "https://cdn.blerp.com/design/browser-extension/blerp_logo_transp.svg";
pub(super) const NO_AVATAR: &str = "https://cdn.blerp.com/design/web/gamerblerpylarge.png";
pub(super) const SITE: &str = "https://blerp.com";
pub(super) const TILE_W: f32 = 94.;
pub(super) const TILE_H: f32 = 130.;
/// The space between tiles (across, down) and the grid's side margin.
const TILE_GAP: (f32, f32) = (20., 12.);
const GRID_SIDE: f32 = 14.;

/// Tiles in rows: four to the panel's width, the last row from the left (Blerp's soundboard grid).
pub(super) fn tile_grid() -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(TILE_GAP.0))
        .gap_y(px(TILE_GAP.1))
        .px(px(GRID_SIDE))
        .py(px(6.))
}

pub(super) fn hex(c: u32) -> gpui::Hsla {
    gpui::rgb(c).into()
}

pub(super) fn white(a: f32) -> gpui::Hsla {
    gpui::white().opacity(a)
}

/// A currency mark from Blerp's CDN, `size` square (nothing while it loads).
pub(super) fn mark(url: &str, size: f32, cx: &mut gpui::App) -> AnyElement {
    match images::get(url, cx) {
        Some(image) => img(image)
            .size(px(size))
            .flex_none()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => div().size(px(size)).flex_none().into_any_element(),
    }
}

/// `n` as the extension writes balances (`Intl.NumberFormat` compact): "1.2K" under ten units, "136K", "12M".
pub(super) fn compact(n: i64) -> String {
    let n = n.max(0);
    let units = [
        (1_000_000_000_000i64, "T"),
        (1_000_000_000, "B"),
        (1_000_000, "M"),
        (1_000, "K"),
    ];
    for (ix, (size, unit)) in units.iter().enumerate() {
        if n < *size {
            continue;
        }
        let scaled = n as f64 / *size as f64;
        let text = if scaled < 9.95 {
            let tenths = (scaled * 10.).round() as i64;
            if tenths % 10 == 0 {
                format!("{}", tenths / 10)
            } else {
                format!("{}.{}", tenths / 10, tenths % 10)
            }
        } else {
            let whole = scaled.round() as i64;
            // 999.6K is 1M.
            if whole >= 1000 && ix > 0 {
                return format!("1{}", units[ix - 1].1);
            }
            whole.to_string()
        };
        return format!("{text}{unit}");
    }
    n.to_string()
}

/// `n` with thousands separators, as en-US writes it ("1,234").
pub(super) fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

/// A path segment, percent-encoded.
pub(super) fn path_segment(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The square icon button of the extension's headers (`padding: 3px`, radius 4).
pub(super) fn icon_button(
    id: impl Into<gpui::ElementId>,
    icon: &'static str,
    size: f32,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .p(px(3.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(hex(C7)))
        .child(crate::ui::icon(icon, size).text_color(gpui::white()))
}

/// The extension's Login button (its `CurrencyLoginButton`).
pub(super) fn login_button(id: &'static str, label: SharedString) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .mx(px(4.))
        .px(px(12.))
        .py(px(4.))
        .min_h(px(28.))
        .rounded(px(100.))
        .bg(hex(NOT_BLACK))
        .text_color(gpui::black())
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|s| s.bg(gpui::white()))
        .child(label)
}

/// The extension's secondary button (36 px, outlined, bold 12.5 px).
pub(super) fn secondary_button(
    id: &'static str,
    icon: Option<&'static str>,
    label: SharedString,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(36.))
        .px(px(14.))
        .rounded(px(6.))
        .border_1()
        .border_color(hex(C6))
        .bg(hex(C8))
        .text_size(px(12.5))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
        .cursor_pointer()
        .hover(|s| s.opacity(0.8))
        .children(icon.map(|i| crate::ui::icon(i, 16.).text_color(gpui::white())))
        .child(label)
}

/// A grey block that pulses while what it stands for loads.
pub(super) fn pulse(
    id: impl Into<gpui::ElementId>,
    child: impl IntoElement,
) -> gpui::AnimationElement<gpui::Div> {
    use gpui::AnimationExt as _;
    div().child(child).with_animation(
        id,
        gpui::Animation::new(std::time::Duration::from_secs(2)).repeat(),
        |el, t| el.opacity(gpui::pulsating_between(0.45, 1.)(t)),
    )
}

/// A tile while the grid loads (the extension's skeleton: a raised top, the price pill, two lines).
pub(super) fn skeleton_tile(i: usize) -> AnyElement {
    div()
        .relative()
        .flex_none()
        .w(px(TILE_W))
        .h(px(TILE_H))
        .child(pulse(
            ("blerp-skeleton", i),
            div()
                .relative()
                .w(px(TILE_W))
                .h(px(TILE_H))
                .rounded(px(8.))
                .bg(hex(C7))
                .child(div().h(px(96.)).rounded_t(px(8.)).bg(hex(C8)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .px(px(8.))
                        .pt(px(8.))
                        .child(
                            div()
                                .w(gpui::relative(0.8))
                                .h(px(10.))
                                .rounded(px(4.))
                                .bg(white(0.18)),
                        )
                        .child(
                            div()
                                .w(gpui::relative(0.4))
                                .h(px(10.))
                                .rounded(px(4.))
                                .bg(white(0.1)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(-2.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(div().w(px(56.)).h(px(16.)).rounded_full().bg(white(0.14))),
                ),
        ))
        .into_any_element()
}

/// A list layout row while it loads.
pub(super) fn skeleton_row(i: usize) -> AnyElement {
    pulse(
        ("blerp-skeleton-row", i),
        div()
            .flex()
            .gap(px(10.))
            .mx(px(8.))
            .my(px(4.))
            .p(px(6.))
            .rounded(px(8.))
            .bg(hex(C7))
            .child(div().size(px(78.)).flex_none().rounded(px(8.)).bg(hex(C8)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(6.))
                    .child(
                        div()
                            .w(gpui::relative(0.8))
                            .h(px(10.))
                            .rounded(px(4.))
                            .bg(white(0.18)),
                    )
                    .child(
                        div()
                            .w(gpui::relative(0.4))
                            .h(px(10.))
                            .rounded(px(4.))
                            .bg(white(0.1)),
                    ),
            ),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::compact;

    #[test]
    fn compact_as_intl() {
        assert_eq!(compact(0), "0");
        assert_eq!(compact(999), "999");
        assert_eq!(compact(1_000), "1K");
        assert_eq!(compact(1_234), "1.2K");
        assert_eq!(compact(9_960), "10K");
        assert_eq!(compact(12_345), "12K");
        assert_eq!(compact(135_600), "136K");
        assert_eq!(compact(999_600), "1M");
        assert_eq!(compact(1_500_000), "1.5M");
    }
}
