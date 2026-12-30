//! How captions are drawn ([`CaptionStyle`]) on the player and in Settings' preview, and editing them in place:
//! the caption box is dragged where it should sit (saved on release), and a right click opens quick choices.

use crate::system::i18n::t;
use crate::player::player_prefs::{self, CaptionAlign, CaptionEdge, CaptionStyle};
use gpui::{
    AnyElement, App, Bounds, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, SharedString, Styled, Window, canvas, div,
    prelude::*, px, relative,
};
use gpui_component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Text colours offered (0xRRGGBB, name key).
pub const TEXT_COLORS: &[(u32, &str)] = &[
    (0xFFFFFF, "caption_color_white"),
    (0xFFE14D, "caption_color_yellow"),
    (0xFFD866, "caption_color_amber"),
    (0x5CE1E6, "caption_color_cyan"),
    (0x8CF26B, "caption_color_green"),
    (0xFF9AD5, "caption_color_pink"),
];
/// Background colours offered.
pub const BACKGROUNDS: &[(u32, &str)] = &[
    (0x000000, "caption_color_black"),
    (0x2B2B2B, "caption_color_gray"),
    (0x0D1B2A, "caption_color_navy"),
];

/// Where each surface's captions may go and the box's place, as last laid out (by surface: player, preview).
#[derive(Clone, Copy, Default)]
struct Laid {
    room: Bounds<Pixels>,
    caption: Bounds<Pixels>,
}

static LAID: LazyLock<Mutex<HashMap<&'static str, Laid>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// A drag going on: the surface, where the pointer holds the box (from its corner), the place so far.
#[derive(Clone, Copy)]
struct Drag {
    surface: &'static str,
    grab: Point<Pixels>,
    x: f32,
    y: f32,
}

static DRAG: Mutex<Option<Drag>> = Mutex::new(None);

/// The last caption shown, and until when it stays after its words end (held while edited, so changes show).
static HELD: Mutex<(Option<SharedString>, Option<Instant>)> = Mutex::new((None, None));

/// The caption stays (its menu is open, it is being dragged).
fn hold() {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).1 =
        Some(Instant::now() + Duration::from_secs(600));
}

/// Editing is over: the caption goes with its words, after a moment to see the last change.
fn let_go() {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).1 =
        Some(Instant::now() + Duration::from_millis(1500));
}

/// The caption to draw: `line`, or while it is being edited the last one (its words over).
pub fn shown_line(line: Option<&SharedString>) -> Option<SharedString> {
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    match line {
        Some(line) => {
            held.0 = Some(line.clone());
            Some(line.clone())
        }
        None if held.1.is_some_and(|until| Instant::now() < until) => held.0.clone(),
        None => {
            held.0 = None;
            None
        }
    }
}

fn rgba(color: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = gpui::rgb(color).into();
    c.a = alpha;
    c
}

/// The style, with the place being dragged to (if `surface` is dragged).
fn style_now(surface: &'static str) -> CaptionStyle {
    let mut style = player_prefs::get().caption_style;
    if let Some(drag) = *DRAG.lock().unwrap_or_else(|e| e.into_inner())
        && drag.surface == surface
    {
        style.x = drag.x;
        style.y = drag.y;
    }
    style
}

/// The rows as boxes: words (newest brightest; after `\u{1}` dimmer, still changing) and translation rows
/// (marked `\u{2}`). Steady, the box keeps two word rows and two translation lines so nothing moves.
pub fn stack(text: &str, size: f32, style: &CaptionStyle) -> Div {
    if style.steady {
        return steady_stack(text, size, style);
    }
    let rows: Vec<&str> = text.split('\n').collect();
    let last = rows
        .iter()
        .rposition(|r| !r.starts_with('\u{2}'))
        .unwrap_or(0);
    let mut stack = div()
        .flex()
        .flex_col()
        .map(|d| match lined_up(style) {
            CaptionAlign::Left => d.items_start(),
            CaptionAlign::Center => d.items_center(),
            CaptionAlign::Right => d.items_end(),
        })
        .gap(px(size * 0.12));
    for (i, row) in rows.into_iter().enumerate() {
        let (body, color, scale) = match row.strip_prefix('\u{2}') {
            Some(translation) => (translation, rgba(style.translation, 0.97), 0.92),
            None => (
                row,
                rgba(style.text, if i == last { 0.97 } else { 0.72 }),
                1.0,
            ),
        };
        stack = stack.child(row_box(body, size * scale, color, style));
    }
    stack
}

fn steady_stack(text: &str, size: f32, style: &CaptionStyle) -> Div {
    let (translation, words): (Vec<&str>, Vec<&str>) =
        text.split('\n').partition(|r| r.starts_with('\u{2}'));
    let gap = size * 0.12;
    let mut stack = div()
        .flex()
        .flex_col()
        .map(|d| match lined_up(style) {
            CaptionAlign::Left => d.items_start(),
            CaptionAlign::Center => d.items_center(),
            CaptionAlign::Right => d.items_end(),
        })
        .gap(px(gap));
    // A row's height: its line and the box's padding (row_box).
    let row_height = |size: f32| size * 1.26 + size * 0.2;
    let words: Vec<&str> = words.into_iter().filter(|r| !r.is_empty()).collect();
    for _ in words.len()..2 {
        stack = stack.child(div().h(px(row_height(size))));
    }
    let last = words.len().saturating_sub(1);
    for (i, row) in words.iter().enumerate() {
        let color = rgba(style.text, if i == last { 0.97 } else { 0.72 });
        stack = stack.child(row_box(row, size, color, style));
    }
    if !translation.is_empty() {
        let small = size * 0.92;
        let body = translation
            .iter()
            .map(|r| r.trim_start_matches('\u{2}'))
            .filter(|r| !r.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        // Two lines kept for it, the text at their top.
        let mut place = div()
            .flex()
            .flex_col()
            .map(|d| match lined_up(style) {
                CaptionAlign::Left => d.items_start(),
                CaptionAlign::Center => d.items_center(),
                CaptionAlign::Right => d.items_end(),
            })
            .min_h(px(small * 1.26 * 2. + small * 0.2));
        if !body.is_empty() {
            place = place.child(row_box(&body, small, rgba(style.translation, 0.97), style));
        }
        stack = stack.child(place);
    }
    stack
}

fn row_box(row: &str, size: f32, color: Hsla, style: &CaptionStyle) -> Div {
    let text = |color: Hsla, dim: bool| {
        let mut el = div()
            .text_size(px(size))
            .line_height(px(size * 1.26))
            .font_weight(if style.bold {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(color)
            .map(|d| match lined_up(style) {
                CaptionAlign::Left => d.text_left(),
                CaptionAlign::Center => d.text_center(),
                CaptionAlign::Right => d.text_right(),
            });
        el = match row.split_once('\u{1}') {
            Some((settled, unsure)) if dim => {
                let full = format!("{settled}{unsure}");
                let from = settled.len();
                let to = full.len();
                let faded = gpui::HighlightStyle {
                    color: Some(Hsla {
                        a: color.a * 0.62,
                        ..color
                    }),
                    ..Default::default()
                };
                el.child(
                    gpui::StyledText::new(full)
                        .with_highlights((from < to).then_some((from..to, faded))),
                )
            }
            _ => el.child(row.replace('\u{1}', "")),
        };
        el
    };
    // The edge: copies of the text in black, offset, under it.
    let offsets: &[(f32, f32)] = match style.edge {
        CaptionEdge::None => &[],
        CaptionEdge::Shadow => &[(0.06, 0.07)],
        CaptionEdge::Outline => &[
            (-0.04, 0.),
            (0.04, 0.),
            (0., -0.04),
            (0., 0.04),
            (-0.03, -0.03),
            (0.03, -0.03),
            (-0.03, 0.03),
            (0.03, 0.03),
        ],
    };
    let mut letters = div().relative();
    for &(dx, dy) in offsets {
        letters = letters.child(
            div()
                .absolute()
                .left(px(size * dx))
                .top(px(size * dy))
                .w_full()
                .child(text(rgba(0x000000, 0.9), false)),
        );
    }
    letters = letters.child(text(color, true));
    div()
        .px(px(size * 0.42))
        .py(px(size * 0.1))
        .rounded(px(size * 0.2))
        .when(style.opacity > 0.0, |d| {
            d.bg(rgba(style.background, style.opacity))
        })
        .child(letters)
}

/// How rows line up: as chosen, but from the left in the steady box.
fn lined_up(style: &CaptionStyle) -> CaptionAlign {
    if style.steady && style.align == CaptionAlign::Center {
        CaptionAlign::Left
    } else {
        style.align
    }
}

/// The steady box's width for text of `size`: a full row (caption rows break at 42 characters).
pub fn steady_width(size: f32, style: &CaptionStyle) -> f32 {
    if style.steady && style.align == CaptionAlign::Center {
        42.0 * size * if style.bold { 0.53 } else { 0.5 }
    } else {
        0.0
    }
}

pub fn placed(
    surface: &'static str,
    content: Div,
    inset: [f32; 4],
    max_width: f32,
    steady: f32,
) -> AnyElement {
    let style = style_now(surface);
    // Never wider than the room the box may take.
    let room = LAID
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(surface)
        .map_or(0., |l| f32::from(l.room.size.width));
    let steady = if room > 0. {
        steady.min(room * max_width)
    } else {
        0.
    };
    let dragging = DRAG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|d| d.surface == surface);
    let grow = |d: Div, share: f32| {
        let mut d = d;
        d.style().flex_grow = Some(share.clamp(0., 1.));
        d.style().flex_shrink = Some(1.);
        d
    };
    let caption = div()
        .id(("caption-box", surface_index(surface)))
        .relative()
        .flex_none()
        .max_w(relative(max_width))
        .when(steady > 0., |d| d.w(px(steady)))
        .cursor(if dragging {
            gpui::CursorStyle::ClosedHand
        } else {
            gpui::CursorStyle::OpenHand
        })
        .child(content)
        .child(
            canvas(
                move |bounds, _, _| {
                    LAID.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .entry(surface)
                        .or_default()
                        .caption = bounds;
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            let laid = LAID
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(surface)
                .copied()
                .unwrap_or_default();
            let style = player_prefs::get().caption_style;
            hold();
            *DRAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Drag {
                surface,
                grab: e.position - laid.caption.origin,
                x: style.x,
                y: style.y,
            });
            window.refresh();
        })
        .context_menu(look_menu);
    let room = div()
        .absolute()
        .top(px(inset[0]))
        .right(px(inset[1]))
        .bottom(px(inset[2]))
        .left(px(inset[3]))
        .flex()
        .flex_col()
        .child(grow(div(), style.y))
        .child(
            div()
                .flex()
                .w_full()
                .child(grow(div(), style.x))
                .child(caption)
                .child(grow(div(), 1. - style.x)),
        )
        .child(grow(div(), 1. - style.y))
        .child(
            canvas(
                move |bounds, _, _| {
                    LAID.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .entry(surface)
                        .or_default()
                        .room = bounds;
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
    let mut layer = div().absolute().size_full().child(room);
    if dragging {
        // The whole surface follows the pointer while the box is held; letting go saves the place.
        layer = layer.child(
            div()
                .id(("caption-drag", surface_index(surface)))
                .absolute()
                .size_full()
                .occlude()
                .cursor(gpui::CursorStyle::ClosedHand)
                .on_mouse_move(move |e: &MouseMoveEvent, window, _| {
                    let laid = LAID
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(surface)
                        .copied()
                        .unwrap_or_default();
                    let mut drag = DRAG.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(d) = drag.as_mut() {
                        let corner = e.position - d.grab;
                        let free_w = f32::from(laid.room.size.width - laid.caption.size.width);
                        let free_h = f32::from(laid.room.size.height - laid.caption.size.height);
                        if free_w > 1. {
                            d.x = (f32::from(corner.x - laid.room.origin.x) / free_w).clamp(0., 1.);
                        }
                        if free_h > 1. {
                            d.y = (f32::from(corner.y - laid.room.origin.y) / free_h).clamp(0., 1.);
                        }
                    }
                    drop(drag);
                    window.refresh();
                })
                .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, window, _| {
                    end_drag(window)
                })
                .on_mouse_up_out(MouseButton::Left, move |_: &MouseUpEvent, window, _| {
                    end_drag(window)
                }),
        );
    }
    layer.into_any_element()
}

fn surface_index(surface: &str) -> usize {
    match surface {
        "player" => 0,
        _ => 1,
    }
}

fn end_drag(window: &mut Window) {
    let_go();
    let Some(drag) = DRAG.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    player_prefs::update(|p| {
        p.caption_style.x = (drag.x * 100.).round() / 100.;
        p.caption_style.y = (drag.y * 100.).round() / 100.;
    });
    window.refresh();
}

/// Changes the style (saved a moment later) and redraws.
fn restyle(
    change: impl Fn(&mut CaptionStyle) + 'static,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) {
    move |_, window, _| {
        player_prefs::update_soon(|p| change(&mut p.caption_style));
        window.refresh();
    }
}

/// The right-click menu on a caption (and the captions menu's "Look"): size, colours, background, edge, place.
pub fn look_menu(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut gpui::Context<PopupMenu>,
) -> PopupMenu {
    let style = player_prefs::get().caption_style;
    // The caption stays while this menu is open.
    hold();
    cx.on_release(|_, _| let_go()).detach();
    let mut menu = menu
        .min_w(px(210.))
        .item(
            PopupMenuItem::new(t("caption_bigger"))
                .on_click(restyle(|s| s.scale = (s.scale + 0.1).min(2.5))),
        )
        .item(
            PopupMenuItem::new(t("caption_smaller"))
                .on_click(restyle(|s| s.scale = (s.scale - 0.1).max(0.5))),
        )
        .separator();
    let text = style.text;
    menu = menu.submenu(
        t("caption_text_color"),
        window,
        cx,
        move |mut menu, _, _| {
            for &(color, name) in TEXT_COLORS {
                menu = menu.item(
                    PopupMenuItem::new(t(name))
                        .checked(text == color)
                        .on_click(restyle(move |s| s.text = color)),
                );
            }
            menu
        },
    );
    let translation = style.translation;
    menu = menu.submenu(
        t("caption_translation_color"),
        window,
        cx,
        move |mut menu, _, _| {
            for &(color, name) in TEXT_COLORS {
                menu = menu.item(
                    PopupMenuItem::new(t(name))
                        .checked(translation == color)
                        .on_click(restyle(move |s| s.translation = color)),
                );
            }
            menu
        },
    );
    let (opacity, background) = (style.opacity, style.background);
    menu = menu.submenu(
        t("caption_background"),
        window,
        cx,
        move |mut menu, _, _| {
            for (level, name) in [
                (0.0, "caption_background_none"),
                (0.45, "caption_background_light"),
                (0.74, "caption_background_dark"),
                (1.0, "caption_background_solid"),
            ] {
                menu = menu.item(
                    PopupMenuItem::new(t(name))
                        .checked((opacity - level).abs() < 0.02)
                        .on_click(restyle(move |s| s.opacity = level)),
                );
            }
            menu = menu.separator();
            for &(color, name) in BACKGROUNDS {
                menu = menu.item(
                    PopupMenuItem::new(t(name))
                        .checked(background == color)
                        .on_click(restyle(move |s| s.background = color)),
                );
            }
            menu
        },
    );
    let edge = style.edge;
    menu = menu.submenu(t("caption_edge"), window, cx, move |mut menu, _, _| {
        for (value, name) in [
            (CaptionEdge::None, "caption_edge_none"),
            (CaptionEdge::Shadow, "caption_edge_shadow"),
            (CaptionEdge::Outline, "caption_edge_outline"),
        ] {
            menu = menu.item(
                PopupMenuItem::new(t(name))
                    .checked(edge == value)
                    .on_click(restyle(move |s| s.edge = value)),
            );
        }
        menu
    });
    let align = style.align;
    menu = menu.submenu(t("caption_align"), window, cx, move |mut menu, _, _| {
        for (value, name) in [
            (CaptionAlign::Left, "caption_align_left"),
            (CaptionAlign::Center, "caption_align_center"),
            (CaptionAlign::Right, "caption_align_right"),
        ] {
            menu = menu.item(
                PopupMenuItem::new(t(name))
                    .checked(align == value)
                    .on_click(restyle(move |s| s.align = value)),
            );
        }
        menu
    });
    let steady = style.steady;
    menu = menu.item(
        PopupMenuItem::new(t("caption_steady"))
            .checked(steady)
            .on_click(restyle(move |s| s.steady = !steady)),
    );
    let bold = style.bold;
    menu.item(
        PopupMenuItem::new(t("caption_bold"))
            .checked(bold)
            .on_click(restyle(move |s| s.bold = !bold)),
    )
    .separator()
    .item(
        PopupMenuItem::new(t("caption_place_reset")).on_click(restyle(|s| {
            let default = CaptionStyle::default();
            s.x = default.x;
            s.y = default.y;
        })),
    )
    .item(
        PopupMenuItem::new(t("caption_style_reset"))
            .on_click(restyle(|s| *s = CaptionStyle::default())),
    )
    .separator()
    .item(
        PopupMenuItem::new(t("caption_settings"))
            .on_click(|_, _, cx| crate::pages::settings::open_captions(cx)),
    )
}

/// Settings' preview: a small stage with a sample caption, drawn and draggable as on the player.
pub fn preview(sample: SharedString) -> AnyElement {
    let style = style_now("preview");
    let height = 200.0;
    let size = (height * player_prefs::get().caption_size.share() * style.scale).clamp(8., 40.);
    div()
        .relative()
        .w_full()
        .max_w(px(356.))
        .h(px(height))
        .rounded(px(8.))
        .overflow_hidden()
        .bg(gpui::rgb(0x1B1F24))
        .border_1()
        .border_color(crate::ui::theme::edge())
        .child(placed(
            "preview",
            stack(&sample, size, &style),
            [8., 8., 10., 8.],
            0.9,
            steady_width(size, &style),
        ))
        .into_any_element()
}
