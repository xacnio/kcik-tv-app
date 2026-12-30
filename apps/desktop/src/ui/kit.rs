//! Styled glass pieces for the discovery pages: buttons, chips, pills, avatars with a live ring, section
//! headers, skeleton grids and the empty / error states.

use crate::{chat::badges, ui::theme, ui};
use gpui::{
    AnimationExt as _, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, IntoElement,
    ParentElement, SharedString, Stateful, Styled, Window, div, prelude::*, px, relative,
};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use gpui_component::tooltip::Tooltip;

/// `page` (a scrolling div tracking `handle`) with a draggable, clickable scrollbar that hides when everything fits.
pub fn scroll_page(handle: &gpui::ScrollHandle, page: impl IntoElement) -> Div {
    div()
        .relative()
        .size_full()
        .child(page)
        .child(page_scrollbar(handle))
}

/// The bar of [`scroll_page`] alone, over a `relative()` parent whose right edge and height are the scroller's.
pub fn page_scrollbar(handle: &gpui::ScrollHandle) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .child(
            Scrollbar::vertical(handle)
                .id("page-scrollbar")
                .scrollbar_show(ScrollbarShow::Always),
        )
}

/// `el` drawn `(dx, dy)` off its place without moving anything else (a margin would reflow the row and page).
pub fn nudge<E: Styled>(mut el: E, dx: f32, dy: f32) -> E {
    let style = el.style();
    style.position = Some(gpui::Position::Relative);
    style.inset.left = Some(px(dx).into());
    style.inset.top = Some(px(dy).into());
    el
}

/// `child` rising into place without a fade: a cached view inside an opacity animation keeps the opacity it was
/// recorded at.
pub fn rise_in(id: impl Into<ElementId>, child: impl IntoElement) -> AnyElement {
    div()
        .child(child)
        .with_animation(
            id,
            gpui::Animation::new(std::time::Duration::from_millis(220))
                .with_easing(gpui::ease_in_out),
            |this, delta| nudge(this, 0., (1. - delta) * 6.),
        )
        .into_any_element()
}

/// `aspect(w / h)`: GPUI keeps the ratio in its style but has no builder for it.
pub trait Aspect: Styled + Sized {
    fn aspect(mut self, ratio: f32) -> Self {
        self.style().aspect_ratio = Some(ratio);
        self
    }
}

impl<T: Styled> Aspect for T {}

pub fn button(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let mut b = div()
        .id(id)
        .group("kit-button")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(34.))
        .px(px(15.))
        .rounded_full()
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge_strong())
        .text_color(theme::text())
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| {
            s.bg(theme::glass_fill_hover())
                .border_color(theme::ink(0.2))
        })
        .active(|s| s.bg(theme::pressed()));
    if let Some(name) = icon {
        b = b.child(ui::icon(name, 16.).text_color(theme::muted()));
    }
    b.child(label.into())
}

pub fn primary(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let mut b = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(34.))
        .px(px(17.))
        .rounded_full()
        .bg(theme::accent_fill())
        .shadow(theme::accent_glow())
        .text_color(theme::on_accent())
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.bg(theme::accent_fill_hover()))
        .active(|s| s.bg(gpui::rgb(theme::shade(theme::accent_hex(), -0.14))));
    if let Some(name) = icon {
        b = b.child(ui::icon(name, 16.).text_color(theme::on_accent()));
    }
    b.child(label.into())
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
        .size(px(34.))
        .rounded_full()
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge_strong())
        .cursor_pointer()
        .hover(|s| {
            s.bg(theme::glass_fill_hover())
                .border_color(theme::ink(0.2))
        })
        .active(|s| s.bg(theme::pressed()))
        .child(ui::icon(icon, 16.).text_color(theme::text()))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

pub fn icon_primary(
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
        .size(px(34.))
        .rounded_full()
        .bg(theme::accent_fill())
        .cursor_pointer()
        .hover(|s| s.bg(theme::accent_fill_hover()))
        .active(|s| s.bg(gpui::rgb(theme::shade(theme::accent_hex(), -0.14))))
        .child(ui::icon(icon, 16.).text_color(theme::on_accent()))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// Spins and takes no clicks while `busy`.
pub fn refresh_button(id: impl Into<ElementId>, busy: bool) -> Stateful<Div> {
    let id = id.into();
    if busy {
        return div()
            .id(id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(34.))
            .rounded_full()
            .bg(theme::glass_fill())
            .border_1()
            .border_color(theme::edge_strong())
            .child(ui::spinner(id, 16.));
    }
    icon_button(id, "refresh-cw", crate::system::i18n::t("refresh"))
}

/// A filter or tab chip; the active one is washed green.
pub fn chip(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let mut c = div()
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
        .cursor_pointer();
    c = if active {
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
    if let Some(name) = icon {
        c = c.child(ui::icon(name, 14.).text_color(if active {
            theme::accent()
        } else {
            theme::muted()
        }));
    }
    c.child(label.into())
}

/// The LIVE pill over pictures (see `widgets::live_glass`).
pub fn live_pill() -> Div {
    crate::ui::widgets::live_glass()
}

pub fn soft_chip(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(8.))
        .py(px(1.))
        .rounded_full()
        .bg(theme::ink(0.08))
        .border_1()
        .border_color(theme::edge())
        .text_color(theme::muted())
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

/// An icon and a caption (`eye 1.2K`, `clock 3h`).
pub fn meta(icon: &str, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .text_sm()
        .text_color(theme::muted())
        .child(ui::icon(icon, 14.).text_color(theme::dim()))
        .child(text.into())
}

/// A round picture with a green ring while `live`; the box is the same size either way.
pub fn avatar(url: &str, size: f32, live: bool, cx: &mut App) -> Div {
    let ring = if size >= 64. { 3. } else { 2. };
    let rings = if live {
        vec![Ring {
            out: 2. * ring,
            width: ring,
            color: theme::accent().into(),
        }]
    } else {
        vec![]
    };
    div()
        .flex_none()
        .p(px(2. * ring))
        .child(ringed_picture(url, size, rings, cx))
}

/// A circle around a round picture: its outer edge `out` px past the picture's, `width` px wide.
pub struct Ring {
    pub out: f32,
    pub width: f32,
    pub color: gpui::Hsla,
}

/// A round picture with `rings` outside its box (first drawn under the rest). Drawn from the picture's own
/// bounds so they stay concentric: as boxes they rounded to whole pixels and sat off-centre at fractional scales.
pub fn ringed_picture(url: &str, size: f32, rings: Vec<Ring>, cx: &mut App) -> Div {
    let mut pic = div()
        .size_full()
        .rounded_full()
        .overflow_hidden()
        .bg(theme::ink(0.08));
    // No picture (or a broken one): Kick's default instead of an empty disc.
    let url = crate::ui::images::avatar_or_default(url, url);
    if let Some(image) = crate::ui::images::get_round(&url, size, cx) {
        // A frame baked into a square picture would show dark nicks where the circle meets its edges.
        pic = pic.child(
            gpui::img(image)
                .size_full()
                .rounded_full()
                .object_fit(gpui::ObjectFit::Cover)
                .trim_edges(0.03),
        );
    }
    // Painted over the picture (they lie outside its circle): underneath, its anti-aliased edge ate into them.
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(pic)
        .when(!rings.is_empty(), |d| {
            d.child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        for ring in &rings {
                            let b = bounds.dilate(px(ring.out));
                            window.paint_quad(gpui::quad(
                                b,
                                b.size.width / 2.,
                                gpui::transparent_black(),
                                px(ring.width),
                                ring.color,
                                gpui::BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
}

pub fn verified(size: f32, cx: &mut App) -> Option<AnyElement> {
    badges::badge("verified", None, None, px(size), cx)
}

pub fn name_line(
    name: impl Into<SharedString>,
    verified_channel: bool,
    size: f32,
    cx: &mut App,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .min_w_0()
        .child(div().truncate().child(name.into()))
        .when(verified_channel, |d| d.children(verified(size, cx)))
}

pub fn page_title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(28.))
        .font_weight(FontWeight::BOLD)
        .line_height(relative(1.2))
        .child(text.into())
}

pub fn section(icon: &str, title: impl Into<SharedString>) -> Div {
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
                .child(title.into()),
        )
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
        .child(crate::ui::widgets::state_disc(icon, tint))
        .child(
            div()
                .pt(px(4.))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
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

pub fn empty(icon: &str, title: impl Into<SharedString>, message: Option<SharedString>) -> Div {
    state(icon, theme::muted(), title, message, None)
}

/// Whether `error` (a core error's text) is Kick's rate limit: "HTTP 429", not any 429 in it.
pub fn rate_limited(error: &str) -> bool {
    error.contains("HTTP 429")
}

pub fn error(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    error: &str,
    retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let (title, message): (SharedString, SharedString) = if rate_limited(error) {
        (title.into(), crate::system::i18n::t("follow_rate_limited"))
    } else {
        (title.into(), error.to_string().into())
    };
    let icon = if rate_limited(error) {
        "hourglass"
    } else {
        "triangle-alert"
    };
    state(
        icon,
        theme::warning(),
        title,
        Some(message),
        Some(
            button(id, Some("refresh-cw"), crate::system::i18n::t("retry"))
                .on_click(retry)
                .into_any_element(),
        ),
    )
}

#[derive(Clone, Copy)]
pub enum Shape {
    Stream,
    Category,
    Clip,
    Row,
}

/// [`ui::skeleton`] for raised surfaces (dropdowns, dialogs), where the usual tone would vanish.
pub fn skeleton_raised(
    id: impl Into<ElementId>,
    w: impl Into<gpui::Length>,
    h: impl Into<gpui::Length>,
    radius: f32,
) -> impl IntoElement {
    ui::shimmer_block(id, w, h, radius, gpui::rgba(0xffffff1a))
}

/// What opens a [`confirm`] popover: any clickable element.
#[derive(IntoElement)]
pub struct PopTrigger(pub Stateful<Div>);

impl gpui_component::Selectable for PopTrigger {
    fn selected(self, _: bool) -> Self {
        self
    }

    fn is_selected(&self) -> bool {
        false
    }
}

impl RenderOnce for PopTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.0
    }
}

/// `trigger` opening a small "are you sure?" pane with Cancel and a red `action` button running `on_confirm`.
pub fn confirm(
    id: impl Into<ElementId>,
    trigger: Stateful<Div>,
    anchor: gpui::Corner,
    title: impl Into<SharedString>,
    message: Option<SharedString>,
    action: impl Into<SharedString>,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (title, action) = (title.into(), action.into());
    let on_confirm = std::rc::Rc::new(on_confirm);
    gpui_component::popover::Popover::new(id)
        .appearance(false)
        .anchor(anchor)
        .trigger(PopTrigger(trigger))
        .content(move |_, _, cx| {
            let popover = cx.entity();
            let cancel = popover.clone();
            let run = on_confirm.clone();
            crate::ui::widgets::pop_in(
                "confirm-pane",
                theme::menu_pane()
                    .relative()
                    .child(theme::rim(theme::R_FLOAT))
                    .w(px(280.))
                    .my(px(4.))
                    .p(px(theme::S4))
                    .flex()
                    .flex_col()
                    .gap(px(theme::S2))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.clone()),
                    )
                    .when_some(message.clone(), |d, m| {
                        d.child(div().text_xs().text_color(theme::muted()).child(m))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(theme::S2))
                            .pt(px(theme::S2))
                            .child(
                                crate::ui::widgets::ghost_button(
                                    "confirm-cancel",
                                    None,
                                    crate::system::i18n::t("cancel"),
                                )
                                .on_click(move |_, window, cx| {
                                    cancel.update(cx, |p, cx| p.dismiss(window, cx));
                                }),
                            )
                            .child(
                                crate::ui::widgets::danger_button("confirm-ok", None, action.clone())
                                    .on_click(move |_, window, cx| {
                                        popover.update(cx, |p, cx| p.dismiss(window, cx));
                                        run(window, cx);
                                    }),
                            ),
                    ),
            )
        })
        .into_any_element()
}
