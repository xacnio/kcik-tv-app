//! Small shared glass pieces: buttons, chips, tabs, pills, headers, notes, states and avatars.
//! Surfaces (`glass_card`, `float_pane`, ...) live in `crate::ui::theme`.

use crate::{ui::theme, ui};
use gpui::{
    AnimationExt, AnyElement, App, Div, ElementId, FontWeight, Hsla, IntoElement, ParentElement,
    SharedString, Stateful, Styled, div, prelude::*, px, relative,
};
use gpui_component::tooltip::Tooltip;

const CONTROL_H: f32 = 34.;

fn base_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(CONTROL_H))
        .px(px(15.))
        .rounded_full()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        // A label never wraps inside the pill (it would spill out of its height): rows wrap instead.
        .whitespace_nowrap()
        .cursor_pointer()
}

/// A filled Kick-green button (a page's main action).
pub fn primary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    primary_button_icon(id, None, label)
}

pub fn primary_button_icon(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    base_button(id)
        .px(px(17.))
        .bg(theme::accent_fill())
        .shadow(theme::accent_glow())
        .text_color(theme::on_accent())
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.bg(theme::accent_fill_hover()))
        .active(|s| s.bg(gpui::rgb(theme::shade(theme::accent_hex(), -0.14))))
        .when_some(icon, |b, name| {
            b.child(ui::icon(name, 16.).text_color(theme::on_accent()))
        })
        .child(label.into())
}

/// A glass button (secondary actions).
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    button_icon(id, None, label)
}

pub fn button_icon(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    base_button(id)
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge_strong())
        .text_color(theme::text())
        .hover(|s| {
            s.bg(theme::glass_fill_hover())
                .border_color(theme::ink(0.2))
        })
        .active(|s| s.bg(theme::pressed()))
        .when_some(icon, |b, name| {
            b.child(ui::icon(name, 16.).text_color(theme::muted()))
        })
        .child(label.into())
}

/// A borderless button that only shows a background on hover (menus, toolbars).
pub fn ghost_button(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    base_button(id)
        .px(px(10.))
        .text_color(theme::muted())
        .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
        .active(|s| s.bg(theme::pressed()))
        .when_some(icon, |b, name| {
            b.child(ui::icon(name, 16.).text_color(theme::muted()))
        })
        .child(label.into())
}

/// A red-tinted button for removing or signing out.
pub fn danger_button(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    base_button(id)
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(theme::alpha(0xff5a5c, 0.16), 0.),
            gpui::linear_color_stop(theme::alpha(0xff5a5c, 0.08), 1.),
        ))
        .border_1()
        .border_color(gpui::rgba(0xff5a5c4d))
        .text_color(theme::danger())
        .hover(|s| s.bg(gpui::rgba(0xff5a5c33)))
        .when_some(icon, |b, name| {
            b.child(ui::icon(name, 16.).text_color(theme::danger()))
        })
        .child(label.into())
}

pub fn icon_button(
    id: impl Into<ElementId>,
    icon: &str,
    tip: impl Into<SharedString>,
) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(CONTROL_H))
        .rounded_full()
        .text_color(theme::muted())
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
        .active(|s| s.bg(theme::pressed()))
        .child(ui::icon(icon, 18.).text_color(theme::muted()))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// An inline wait inside a button: spinner and label, not clickable.
pub fn busy_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let id: ElementId = id.into();
    base_button(id.clone())
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge())
        .text_color(theme::muted())
        .cursor_default()
        .child(ui::spinner(
            ElementId::NamedChild(Box::new(id), "spin".into()),
            16.,
        ))
        .child(label.into())
}

/// A tab or filter chip; the active one is washed green.
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    chip_icon(id, None, label, active)
}

pub fn chip_icon(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let c = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(32.))
        .px(px(12.))
        .rounded_full()
        .border_1()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .cursor_pointer();
    let c = if active {
        c.bg(theme::selected())
            .border_color(theme::alpha(theme::accent_hex(), 0.44))
            .text_color(theme::accent())
    } else {
        c.bg(theme::glass_fill())
            .border_color(theme::edge())
            .text_color(theme::muted())
            .hover(|s| {
                s.bg(theme::glass_fill_hover())
                    .border_color(theme::edge_strong())
                    .text_color(theme::text())
            })
            .active(|s| s.bg(theme::pressed()))
    };
    c.when_some(icon, |c, name| {
        c.child(ui::icon(name, 14.).text_color(if active {
            theme::accent()
        } else {
            theme::muted()
        }))
    })
    .child(label.into())
}

/// A small rounded label: `fg` text and icon on a `bg` wash.
pub fn pill(
    icon: Option<&str>,
    text: impl Into<SharedString>,
    fg: impl Into<Hsla>,
    bg: impl Into<Hsla>,
) -> Div {
    let fg: Hsla = fg.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .h(px(22.))
        .px(px(8.))
        .rounded_full()
        .bg(Into::<Hsla>::into(bg))
        .text_color(fg)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .when_some(icon, |p, name| p.child(ui::icon(name, 12.).text_color(fg)))
        .child(text.into())
}

/// A green pill (ready, claimed, active).
pub fn accent_pill(icon: Option<&str>, text: impl Into<SharedString>) -> Div {
    pill(icon, text, theme::accent(), theme::accent_soft())
}

/// A grey pill (counts, states).
pub fn soft_pill(icon: Option<&str>, text: impl Into<SharedString>) -> Div {
    pill(icon, text, theme::muted(), theme::ink(0.08))
        .border_1()
        .border_color(theme::edge())
}

/// LIVE beside a name: a red dot and the word, no pill.
pub fn live_tag() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::muted())
        .child(live_dot())
        .child(crate::system::i18n::t("live_badge"))
}

pub fn live_dot() -> Div {
    div()
        .flex_none()
        .size(px(6.))
        .rounded_full()
        .bg(theme::live())
}

/// The LIVE pill over pictures: smoked, flat, the red only in its dot.
pub fn live_glass() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(20.))
        .px(px(7.))
        .rounded(px(6.))
        .bg(crate::player::player_view::black(0.62))
        .text_color(gpui::white())
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(live_dot())
        .child(crate::system::i18n::t("live_badge"))
}

pub fn badge_verified(size: f32, cx: &mut App) -> Option<AnyElement> {
    crate::chat::badges::badge("verified", None, None, px(size), cx)
}

/// A page header: the title and a caption under it.
pub fn page_header(
    _icon: &str,
    title: impl Into<SharedString>,
    caption: Option<SharedString>,
) -> Div {
    div().flex().items_center().pb(px(theme::S6)).child(
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w_0()
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .line_height(relative(1.2))
                    .child(title.into()),
            )
            .when_some(caption, |d, c| {
                d.child(div().text_sm().text_color(theme::muted()).child(c))
            }),
    )
}

/// A plain tinted icon for a row or card head, sized for a `size` slot (no box, despite the name).
pub fn icon_tile(icon: &str, size: f32, tint: gpui::Rgba) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(ui::glyph(icon, (size * 0.5).round().max(14.), tint))
}

#[allow(dead_code)]
pub fn section_header(icon: &str, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .pt(px(theme::S6))
        .pb(px(theme::S3))
        .child(ui::icon(icon, 18.).text_color(theme::accent()))
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text.into()),
        )
}

/// A small upper-case label in `dim` (sidebar groups, menu groups).
pub fn caps_label(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::dim())
        .child(SharedString::from(text.to_uppercase()))
}

/// A thin rounded progress bar, `value` 0..=1, filled with `fill`.
pub fn progress(value: f32, height: f32, fill: impl Into<Hsla>) -> Div {
    let value = value.clamp(0., 1.);
    div()
        .w_full()
        .h(px(height))
        .flex_none()
        .rounded_full()
        .bg(theme::ink(0.1))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(value))
                .rounded_full()
                .bg(Into::<Hsla>::into(fill)),
        )
}

pub fn divider() -> Div {
    div().h(px(1.)).w_full().flex_none().bg(theme::edge())
}

pub fn error_note(text: impl Into<SharedString>) -> Div {
    notice("circle-alert", theme::danger(), text)
}

/// An inline notice: icon and text on a soft wash of `tint`.
pub fn notice(icon: &str, tint: gpui::Rgba, text: impl Into<SharedString>) -> Div {
    // A padded block with an absolute icon, no `w_full`: a padded flex row measures wrapped text one line short.
    div()
        .relative()
        .pl(px(theme::S3 + 16. + theme::S2))
        .pr(px(theme::S3))
        .py(px(10.))
        .rounded(px(theme::R_MD))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(gpui::Rgba { a: 0.13, ..tint }, 0.),
            gpui::linear_color_stop(gpui::Rgba { a: 0.06, ..tint }, 1.),
        ))
        .border_1()
        .border_color(gpui::Rgba { a: 0.28, ..tint })
        .text_sm()
        .text_color(theme::text())
        .child(
            div()
                .absolute()
                .left(px(theme::S3))
                .top(px(12.))
                .child(ui::icon(icon, 16.).text_color(tint)),
        )
        .child(text.into())
}

/// An empty or error state: an icon in a disc, a title, a line of text and maybe an action.
pub fn state(
    icon: &str,
    tint: gpui::Rgba,
    title: impl Into<SharedString>,
    message: Option<SharedString>,
    action: Option<AnyElement>,
) -> Div {
    div()
        .w_full()
        .py(px(48.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(state_disc(icon, tint))
        .child(
            div()
                .pt(px(4.))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_center()
                .child(title.into()),
        )
        .when_some(message, |d, m| {
            d.child(
                div()
                    .max_w(px(460.))
                    .text_sm()
                    .text_center()
                    .text_color(theme::muted())
                    .child(m),
            )
        })
        .when_some(action, |d, a| d.child(div().pt(px(6.)).child(a)))
}

/// The icon of an empty / error state, dimmed toward its tint (no disc, despite the name).
pub fn state_disc(icon: &str, tint: gpui::Rgba) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .child(ui::icon(icon, 30.).text_color(gpui::Rgba { a: 0.8, ..tint }))
}

/// A page tab: label with a green bar under the active one. `.on_click` it.
#[allow(dead_code)] // Kit for the pages.
pub fn tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(38.))
        .px(px(14.))
        .rounded_full()
        .text_sm()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .cursor_pointer()
        .when(active, |d| {
            d.bg(theme::selected()).text_color(theme::text())
        })
        .when(!active, |d| {
            d.text_color(theme::muted())
                .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
        })
        .child(label.into())
}

/// A segmented control's track: sunken glass holding [`segment`]s.
#[allow(dead_code)] // Kit for the pages.
pub fn segmented() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded_full()
        .bg(theme::field())
        .border_1()
        .border_color(theme::edge())
}

/// One choice in a [`segmented`] track; the chosen one is a raised glass thumb.
#[allow(dead_code)] // Kit for the pages.
pub fn segment(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(30.))
        .px(px(12.))
        .rounded_full()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .border_1()
        .when(on, |d| {
            d.bg(theme::glass_fill_hover())
                .border_color(theme::edge_strong())
                .text_color(theme::text())
        })
        .when(!on, |d| {
            d.border_color(gpui::transparent_black())
                .text_color(theme::muted())
                .hover(|s| s.text_color(theme::text()))
        })
        .when_some(icon, |d, name| {
            d.child(ui::icon(name, 15.).text_color(if on {
                theme::accent()
            } else {
                theme::muted()
            }))
        })
        .child(label.into())
}

/// A round avatar of `size`, or a grey disc while it loads.
pub fn avatar(url: &str, size: f32, cx: &mut App) -> Div {
    let mut d = div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(theme::ink(0.08));
    // No picture (or a broken one): Kick's default instead of an empty disc.
    let url = crate::ui::images::avatar_or_default(url, url);
    // Shrunk to the drawn size (channel and user pictures come full size).
    if let Some(image) = crate::ui::images::get_round(&url, size, cx) {
        d = d.child(
            gpui::img(image)
                .size_full()
                .rounded_full()
                .object_fit(gpui::ObjectFit::Cover),
        );
    }
    d
}

/// An avatar with a ring: green while `live`, else a transparent one of the same width (no shift).
pub fn avatar_ring(url: &str, size: f32, live: bool, cx: &mut App) -> Div {
    let ring = if size >= 64. { 3. } else { 2. };
    div()
        .flex_none()
        .p(px(ring))
        .rounded_full()
        .border(px(ring))
        .border_color(if live {
            theme::accent().into()
        } else {
            gpui::transparent_black()
        })
        .child(avatar(url, size, cx))
}

/// A quick open animation for menus, popovers and dialogs (150 ms fade and 4 px drop).
pub fn pop_in(id: impl Into<ElementId>, child: impl IntoElement) -> AnyElement {
    div()
        .child(child)
        .with_animation(
            id,
            gpui::Animation::new(std::time::Duration::from_millis(150))
                .with_easing(gpui::ease_out_quint()),
            |this, delta| this.opacity(delta).mt(px((delta - 1.) * 4.)),
        )
        .into_any_element()
}

/// Like `ui::fade_in`, but a flex column (so text inside wraps and sizes right) and only the opacity animates.
pub fn fade_in_col(id: impl Into<ElementId>, child: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(child)
        .with_animation(
            id,
            gpui::Animation::new(std::time::Duration::from_millis(220))
                .with_easing(gpui::ease_out_quint()),
            |this, delta| this.opacity(delta),
        )
        .into_any_element()
}

/// Children as blocks `gap` px apart, for wrapping text in a card: a flex column measures it one line short.
pub fn stack(gap: f32, children: impl IntoIterator<Item = AnyElement>) -> Div {
    let mut d = div();
    for (i, child) in children.into_iter().enumerate() {
        d = d.child(div().when(i > 0, |d| d.pt(px(gap))).child(child));
    }
    d
}

/// An icon before wrapping text: the icon is absolute and the text a block, so the height measures right.
pub fn icon_text(
    icon: &str,
    size: f32,
    tint: impl Into<Hsla>,
    text: impl Into<SharedString>,
) -> Div {
    div()
        .relative()
        .pl(px(size + 8.))
        .min_h(px(size + 2.))
        .child(
            div()
                .absolute()
                .left_0()
                .top(px(2.))
                .child(ui::icon(icon, size).text_color(tint.into())),
        )
        .child(text.into())
}

/// A fixed box left of wrapping content: the box is absolute, the content a block with a minimum height.
pub fn media_row(
    media: impl IntoElement,
    media_w: f32,
    media_h: f32,
    gap: f32,
    content: impl IntoElement,
) -> Div {
    div()
        .relative()
        .pl(px(media_w + gap))
        .min_h(px(media_h))
        .child(div().absolute().left_0().top_0().child(media))
        .child(content)
}
