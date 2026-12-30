//! Kick's mod view on the watch page, for moderators: the preview and widgets in a left column, the chat, a
//! right column and a rail of widget icons. In edit mode widgets are moved by their title bar and dropped in
//! place; borders drag any time. The layout is kept in the prefs.

use super::Watch;
use crate::chat::chat_view::ModPane;
use crate::chat::chat_view::dock::{PaneHead, PaneView};
use crate::system::i18n::t;
use crate::player::player_view as pv;
use crate::system::prefs::{self, ModLayoutPref};
use crate::{ui::theme, ui};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, Window, div, prelude::*, px,
};
use std::collections::HashMap;

/// The column right of the chat, by default, and how far it can be dragged.
pub(super) const RIGHT_W: f32 = 320.;
const RIGHT_MIN: f32 = 240.;
const RIGHT_MAX: f32 = 560.;
/// The preview's share of the left column, by default and dragged.
const PREVIEW_FRAC: f32 = 0.62;
const PREVIEW_MIN: f32 = 0.25;
const PREVIEW_MAX: f32 = 0.92;
/// The smallest a widget gets when the border beside it is dragged.
const WIDGET_MIN: f32 = 110.;
/// The widget rail at the right edge.
pub(super) const RAIL_W: f32 = 44.;
/// A widget's title bar.
pub(super) const HEAD_H: f32 = 40.;
/// The chat's own header height (`ChatPanel::header`): its edit-mode bar covers just that.
const CHAT_HEAD_H: f32 = 44.;
/// A widget opened from the rail.
const POPOVER_W: f32 = 360.;
const POPOVER_H: f32 = 480.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Widget {
    Preview,
    Chat,
    Activity,
    ModLog,
    StreamInfo,
    ChannelActions,
    Queue,
    Bans,
    Chatters,
}

impl Widget {
    /// The rail's order.
    const ALL: [Widget; 9] = [
        Widget::Preview,
        Widget::Chat,
        Widget::Activity,
        Widget::ModLog,
        Widget::StreamInfo,
        Widget::ChannelActions,
        Widget::Queue,
        Widget::Bans,
        Widget::Chatters,
    ];

    fn key(self) -> &'static str {
        match self {
            Widget::Preview => "preview",
            Widget::Chat => "chat",
            Widget::Activity => "activity",
            Widget::ModLog => "mod_log",
            Widget::StreamInfo => "stream_info",
            Widget::ChannelActions => "channel_actions",
            Widget::Queue => "queue",
            Widget::Bans => "bans",
            Widget::Chatters => "chatters",
        }
    }

    fn from_key(key: &str) -> Option<Widget> {
        Widget::ALL.into_iter().find(|w| w.key() == key)
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Widget::Preview => "tv",
            Widget::Chat => "message-square",
            Widget::Activity => "activity",
            Widget::ModLog => "history",
            Widget::StreamInfo => "info",
            Widget::ChannelActions => "shield",
            Widget::Queue => "inbox",
            Widget::Bans => "ban",
            Widget::Chatters => "users",
        }
    }

    pub(super) fn title(self) -> SharedString {
        t(match self {
            Widget::Preview => "mod_w_preview",
            Widget::Chat => "mod_w_chat",
            Widget::Activity => "chat_activity_feed",
            Widget::ModLog => "chat_mod_log",
            Widget::StreamInfo => "mod_w_stream_info",
            Widget::ChannelActions => "mod_w_channel_actions",
            Widget::Queue => "chat_reward_queue",
            Widget::Bans => "chat_banned_users",
            Widget::Chatters => "chat_active_chatters",
        })
    }

    pub(super) fn pane(self) -> Option<ModPane> {
        Some(match self {
            Widget::Preview | Widget::Chat => return None,
            Widget::Activity => ModPane::Activity,
            Widget::ModLog => ModPane::ModLog,
            Widget::StreamInfo => ModPane::StreamInfo,
            Widget::ChannelActions => ModPane::ChannelActions,
            Widget::Queue => ModPane::Queue,
            Widget::Bans => ModPane::Bans,
            Widget::Chatters => ModPane::Chatters,
        })
    }
}

/// Where the widgets are.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layout {
    preview: bool,
    /// Side by side under the preview.
    left: Vec<Widget>,
    /// Stacked in the middle (the chat, by default; its width is the chat's, dragged by its left edge).
    middle: Vec<Widget>,
    /// Stacked right of the middle.
    right: Vec<Widget>,
    right_w: f32,
    preview_frac: f32,
    /// Each widget's share of its column or row (1 when missing).
    weights: HashMap<Widget, f32>,
}

impl Default for Layout {
    /// Kick's default: the preview with the activity feed and mod actions under it; stream info and channel actions right of the chat.
    fn default() -> Self {
        Layout {
            preview: true,
            left: vec![Widget::Activity, Widget::ModLog],
            middle: vec![Widget::Chat],
            right: vec![Widget::StreamInfo, Widget::ChannelActions],
            right_w: RIGHT_W,
            preview_frac: PREVIEW_FRAC,
            weights: HashMap::from([(Widget::ChannelActions, 2.)]),
        }
    }
}

impl Layout {
    fn load() -> Self {
        let Some(saved) = prefs::get().mod_layout else {
            return Layout::default();
        };
        let keys = |list: &[String]| -> Vec<Widget> {
            let mut out: Vec<Widget> = Vec::new();
            for w in list
                .iter()
                .filter_map(|k| Widget::from_key(k))
                .filter(|w| *w != Widget::Preview)
            {
                if !out.contains(&w) {
                    out.push(w);
                }
            }
            out
        };
        let left = keys(&saved.left);
        let middle: Vec<Widget> = match &saved.middle {
            Some(list) => keys(list)
                .into_iter()
                .filter(|w| !left.contains(w))
                .collect(),
            None => vec![Widget::Chat],
        };
        let right: Vec<Widget> = keys(&saved.right)
            .into_iter()
            .filter(|w| !left.contains(w) && !middle.contains(w))
            .collect();
        let weights = saved
            .weights
            .iter()
            .filter_map(|(k, v)| Some((Widget::from_key(k)?, v.clamp(0.05, 20.))))
            .collect();
        Layout {
            preview: saved.preview,
            left,
            middle,
            right,
            right_w: saved.right_w.unwrap_or(RIGHT_W).clamp(RIGHT_MIN, RIGHT_MAX),
            preview_frac: saved
                .preview_frac
                .unwrap_or(PREVIEW_FRAC)
                .clamp(PREVIEW_MIN, PREVIEW_MAX),
            weights,
        }
    }

    fn save(&self) {
        let pref = ModLayoutPref {
            preview: self.preview,
            left: self.left.iter().map(|w| w.key().to_string()).collect(),
            right: self.right.iter().map(|w| w.key().to_string()).collect(),
            middle: Some(self.middle.iter().map(|w| w.key().to_string()).collect()),
            right_w: Some(self.right_w),
            preview_frac: Some(self.preview_frac),
            weights: self
                .weights
                .iter()
                .map(|(w, v)| (w.key().to_string(), *v))
                .collect(),
        };
        prefs::update(|p| p.mod_layout = Some(pref));
    }

    fn weight(&self, w: Widget) -> f32 {
        self.weights.get(&w).copied().unwrap_or(1.)
    }

    /// The border between neighbours `a` and `b` dragged to `mouse`; `start` and `len` span the list's container along the drag.
    fn split(&mut self, list: &[Widget], a: Widget, b: Widget, start: f32, len: f32, mouse: f32) {
        let gap = pv::PAGE_GAP;
        let n = list.len();
        if n < 2 {
            return;
        }
        let avail = len - (n - 1) as f32 * gap;
        let total: f32 = list.iter().map(|w| self.weight(*w)).sum();
        let size = |w: f32| avail * w / total;
        let mut pos = start;
        for w in list {
            if *w == a {
                break;
            }
            pos += size(self.weight(*w)) + gap;
        }
        let (wa, wb) = (self.weight(a), self.weight(b));
        let pair = size(wa) + size(wb);
        if pair < 2. * WIDGET_MIN {
            return;
        }
        let ha = (mouse - pos - gap / 2.).clamp(WIDGET_MIN, pair - WIDGET_MIN);
        let sum = wa + wb;
        let na = sum * ha / pair;
        self.weights.insert(a, na);
        self.weights.insert(b, sum - na);
    }

    fn placed(&self, w: Widget) -> bool {
        if w == Widget::Preview {
            self.preview
        } else {
            self.area_of(w).is_some()
        }
    }

    fn remove(&mut self, w: Widget) {
        if w == Widget::Preview {
            self.preview = false;
        }
        self.left.retain(|x| *x != w);
        self.middle.retain(|x| *x != w);
        self.right.retain(|x| *x != w);
    }

    /// Placed: the preview back on top, the chat in the middle, anything else at the end of the right column.
    fn add(&mut self, w: Widget) {
        if self.placed(w) {
            return;
        }
        match w {
            Widget::Preview => self.preview = true,
            Widget::Chat => self.middle.insert(0, w),
            _ => self.right.push(w),
        }
    }

    /// `w` put at `index` of `area` (taken from where it was).
    fn place(&mut self, w: Widget, area: usize, index: usize) {
        if w == Widget::Preview {
            return;
        }
        let mut index = index;
        if let Some(from) = self.area_of(w) {
            let list = self.area_mut(from);
            if let Some(i) = list.iter().position(|x| *x == w) {
                list.remove(i);
                if from == area && i < index {
                    index -= 1;
                }
            }
        }
        let list = self.area_mut(area);
        let index = index.min(list.len());
        list.insert(index, w);
    }

    /// Which area `w` is in: 0 the left row, 1 the middle, 2 the right column.
    fn area_of(&self, w: Widget) -> Option<usize> {
        [&self.left, &self.middle, &self.right]
            .iter()
            .position(|list| list.contains(&w))
    }

    fn area_mut(&mut self, area: usize) -> &mut Vec<Widget> {
        match area {
            0 => &mut self.left,
            1 => &mut self.middle,
            _ => &mut self.right,
        }
    }
}

/// The mod view's state on the watch page.
pub(super) struct ModView {
    layout: Layout,
    /// Edit mode: widgets are moved, placed and closed.
    editing: bool,
    /// A widget held by its title bar (or rail icon): the drop places show.
    dragging: Option<Widget>,
    /// A widget opened from the rail, and its icon's top (the popover lines up with it).
    popover: Option<(Widget, f32)>,
    /// The popover a click outside just closed (a click on its own icon closes it, not reopens it).
    closed: Option<(Widget, std::time::Instant)>,
    panes: HashMap<ModPane, Entity<PaneView>>,
    heads: HashMap<ModPane, Entity<PaneHead>>,
    /// A border is being dragged (the layout is kept when the drag ends).
    resizing: bool,
    /// When the mod view opened (widgets come in one after another) and when it started to close.
    opened: std::time::Instant,
    leaving: Option<std::time::Instant>,
    /// Widgets in windows of their own (see `widget_window`).
    popped: HashMap<Widget, gpui::AnyWindowHandle>,
    /// Each placed widget's size as last drawn: held, the widget follows the mouse at it.
    sizes: std::rc::Rc<std::cell::RefCell<HashMap<Widget, gpui::Size<gpui::Pixels>>>>,
}

/// A widget held by its title bar or rail icon.
#[derive(Clone, Copy)]
struct WidgetDrag(Widget);

/// What follows the mouse while a widget is held: the widget itself, at its size (its place shows empty).
struct DragGhost {
    w: Widget,
    size: gpui::Size<gpui::Pixels>,
    /// Its count and filter (the panes'), and its content.
    head: Option<gpui::AnyView>,
    body: Option<gpui::AnyView>,
}

/// A widget held that wasn't placed (from the rail): its size while it follows the mouse.
const GHOST_W: f32 = 320.;
const GHOST_H: f32 = 420.;

impl gpui::Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Not cached: drawn once here (its place shows empty).
        let body = self.body.clone().map(|v| div().size_full().child(v));
        let card = div()
            .flex()
            .flex_col()
            .w(self.size.width)
            .h(self.size.height)
            .overflow_hidden()
            .rounded(px(theme::R_PANEL))
            .border_1()
            .border_color(theme::accent())
            .backdrop_blur(px(20.))
            .bg(theme::glass_fill())
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.55),
                offset: gpui::point(px(0.), px(12.)),
                blur_radius: px(32.),
                spread_radius: px(0.),
            }])
            // Drawn on its own (outside the window's root): the root's text style set again.
            .text_color(theme::text())
            .font_family(crate::ui::font_pref::family())
            .cursor(gpui::CursorStyle::ClosedHand);
        // The chat has its own header (in its body).
        let card = if self.w == Widget::Chat {
            card
        } else {
            card.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(theme::S2))
                    .h(px(HEAD_H))
                    .pl(px(theme::S3))
                    .pr(px(6.))
                    .border_b_1()
                    .border_color(theme::edge())
                    .child(ui::icon("grip", 15.).flex_none().text_color(theme::muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.w.title()),
                    )
                    .children(self.head.clone()),
            )
        };
        card.child(div().flex().flex_col().flex_1().min_h_0().children(body))
    }
}

/// A widget taken up: the drop places show, and the widget itself follows the mouse.
fn hold(watch: &gpui::WeakEntity<Watch>, w: Widget, cx: &mut gpui::App) -> Entity<DragGhost> {
    let ghost = watch
        .update(cx, |this, cx| {
            let chat = this.chat.clone();
            let mv = this.mod_view.as_mut()?;
            mv.dragging = Some(w);
            mv.popover = None;
            let size = mv
                .sizes
                .borrow()
                .get(&w)
                .copied()
                .unwrap_or(gpui::size(px(GHOST_W), px(GHOST_H)));
            let (head, body) = match w.pane() {
                Some(pane) => (
                    mv.heads.get(&pane).cloned().map(gpui::AnyView::from),
                    mv.panes.get(&pane).cloned().map(gpui::AnyView::from),
                ),
                None if w == Widget::Chat => (None, Some(gpui::AnyView::from(chat))),
                None => (None, None),
            };
            cx.notify();
            Some(DragGhost {
                w,
                size,
                head,
                body,
            })
        })
        .ok()
        .flatten()
        .unwrap_or(DragGhost {
            w,
            size: gpui::size(px(GHOST_W), px(GHOST_H)),
            head: None,
            body: None,
        });
    cx.new(|_| ghost)
}

/// Dragging a border of the mod view.
#[derive(Clone, Copy)]
enum ModResize {
    /// The right column's left edge.
    Right,
    /// Between the preview and the widgets under it.
    Preview,
    /// Between two widgets next to each other (`vertical`: stacked in the right column).
    Pair {
        a: Widget,
        b: Widget,
        vertical: bool,
    },
}

/// The widgets coming in: each `ENTER_MS` long, the next `ENTER_STEP_MS` after the one before.
const ENTER_MS: f32 = 340.;
const ENTER_STEP_MS: f32 = 55.;
/// And going: all together, quicker.
const LEAVE_MS: f32 = 220.;
/// The most widgets in one order (the right column's or the row's length, plus the preview and the chat).
const MAX_ORDER: f32 = 10.;
/// How long the closing takes before the watch page is back.
pub(super) const LEAVE_TOTAL_MS: u64 = LEAVE_MS as u64;

impl ModView {
    /// How far the widget `order`-th to come in is shown (0 gone, 1 in place).
    fn shown(&self, order: usize) -> f32 {
        let order = (order as f32).min(MAX_ORDER);
        if let Some(at) = self.leaving {
            let t = (at.elapsed().as_secs_f32() * 1000. / LEAVE_MS).clamp(0., 1.);
            return 1. - t * t * t;
        }
        let ms = self.opened.elapsed().as_secs_f32() * 1000. - order * ENTER_STEP_MS;
        let t = (ms / ENTER_MS).clamp(0., 1.);
        1. - (1. - t).powi(3)
    }

    /// The widgets are coming in or going.
    pub(super) fn animating(&self) -> bool {
        self.leaving.is_some()
            || self.opened.elapsed().as_secs_f32() * 1000. < ENTER_MS + ENTER_STEP_MS * MAX_ORDER
    }

    pub(super) fn new() -> Self {
        ModView {
            layout: Layout::load(),
            editing: false,
            dragging: None,
            popover: None,
            closed: None,
            panes: HashMap::new(),
            heads: HashMap::new(),
            resizing: false,
            popped: HashMap::new(),
            sizes: Default::default(),
            opened: std::time::Instant::now(),
            leaving: None,
        }
    }

    /// What the mod view takes right of the chat: the right column (when it has widgets) and the rail, with gaps.
    pub(super) fn room_right(&self) -> f32 {
        let right = if self.layout.right.is_empty() {
            0.
        } else {
            self.layout.right_w + pv::PAGE_GAP
        };
        right + RAIL_W + pv::PAGE_GAP
    }

    /// The middle column is there (the chat's width, dragged).
    pub(super) fn has_middle(&self) -> bool {
        !self.layout.middle.is_empty()
    }

    pub(super) fn has_left(&self) -> bool {
        !self.layout.left.is_empty()
    }

    /// The preview's share of the left column's height (with widgets under it).
    pub(super) fn preview_frac(&self) -> f32 {
        self.layout.preview_frac
    }
}

impl Watch {
    /// The mod view's page: the left column (preview, widgets), the chat, the right column and the rail.
    pub(super) fn mod_view_page(
        &mut self,
        stage: AnyElement,
        chat_w: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        // The widgets coming in or going: drawn again each frame until they're done.
        let calm = !self.mod_view.as_ref().is_some_and(|m| m.animating());
        if !calm {
            window.request_animation_frame();
        }
        // A border's drag ended (wherever the mouse was let go): keep the layout.
        if let Some(mv) = self
            .mod_view
            .as_mut()
            .filter(|m| m.resizing && !cx.has_active_drag())
        {
            mv.resizing = false;
            mv.layout.save();
        }
        // A held widget let go anywhere but a drop place: nothing moves.
        if let Some(mv) = self
            .mod_view
            .as_mut()
            .filter(|m| m.dragging.is_some() && !cx.has_active_drag())
        {
            mv.dragging = None;
        }
        let Some(mv) = self.mod_view.as_ref() else {
            return div().id("watch");
        };
        let (layout, dragging, popover, editing) =
            (mv.layout.clone(), mv.dragging, mv.popover, mv.editing);

        // The left column: the preview on top, the widgets side by side under it; the borders between them
        // are dragged.
        let mut left = div()
            .id("mod-left")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full();
        if layout.preview {
            // The video stays while the rest goes.
            let p = self
                .mod_view
                .as_ref()
                .map_or(1., |m| if m.leaving.is_some() { 1. } else { m.shown(0) });
            left = left.child(arrive(
                self.mod_frame(Widget::Preview, stage, None, editing, cx)
                    .flex_none(),
                p,
                0.,
                -18.,
            ));
        }
        if !layout.left.is_empty() {
            if layout.preview {
                left = left.child(resize_handle(
                    calm,
                    "mod-split-preview",
                    true,
                    ModResize::Preview,
                ));
            }
            let mut row = div().id("mod-row").flex().flex_1().min_h(px(WIDGET_MIN));
            for (i, w) in layout.left.iter().enumerate() {
                if i > 0 {
                    let a = layout.left[i - 1];
                    row = row.child(resize_handle(
                        calm,
                        ("mod-split-left", i),
                        false,
                        ModResize::Pair {
                            a,
                            b: *w,
                            vertical: false,
                        },
                    ));
                }
                let mut frame = self
                    .widget_el(*w, (0, i), dragging, cx)
                    .flex_basis(px(0.))
                    .flex_shrink()
                    .min_w_0()
                    .h_full();
                frame.style().flex_grow = Some(layout.weight(*w));
                row = row.child(frame);
            }
            let list = layout.left.clone();
            left = left.child(row.on_drag_move::<ModResize>(cx.listener(
                move |this, e: &gpui::DragMoveEvent<ModResize>, _, cx| {
                    let ModResize::Pair {
                        a,
                        b,
                        vertical: false,
                    } = *e.drag(cx)
                    else {
                        return;
                    };
                    if !list.contains(&a) {
                        return;
                    }
                    let Some(mv) = this.mod_view.as_mut() else {
                        return;
                    };
                    mv.layout.split(
                        &list,
                        a,
                        b,
                        f32::from(e.bounds.left()),
                        f32::from(e.bounds.size.width),
                        f32::from(e.event.position.x),
                    );
                    mv.resizing = true;
                    cx.notify();
                },
            )));
        }
        // Nothing under the preview yet: while a widget is held, a place to drop it there.
        if layout.left.is_empty() && dragging.is_some() {
            if layout.preview {
                left = left.child(div().h(px(pv::PAGE_GAP)));
            }
            left = left.child(self.drop_area("mod-drop-left", 0, cx).flex_1());
        }
        let left = left.on_drag_move::<ModResize>(cx.listener(
            |this, e: &gpui::DragMoveEvent<ModResize>, window, cx| {
                let ModResize::Preview = *e.drag(cx) else {
                    return;
                };
                let Some(mv) = this.mod_view.as_mut() else {
                    return;
                };
                // The stage's height from the column's top, as a share of what `stage_height` divides.
                let vh = f32::from(window.viewport_size().height);
                let room = vh - crate::ui::titlebar::HEIGHT - 2. * pv::PAGE_GAP - HEAD_H - 12.;
                let stage = f32::from(e.event.position.y - e.bounds.top())
                    - HEAD_H
                    - 12.
                    - pv::PAGE_GAP / 2.;
                mv.layout.preview_frac = (stage / room.max(1.)).clamp(PREVIEW_MIN, PREVIEW_MAX);
                mv.resizing = true;
                cx.notify();
            },
        ));

        // The middle (the chat's width) and right columns: stacked, the borders between them dragged.
        // An empty one shows (narrow) only to drop a held widget in.
        let middle = if !layout.middle.is_empty() {
            Some(
                self.mod_stack("mod-middle", &layout, 1, chat_w, dragging, cx)
                    .into_any_element(),
            )
        } else {
            dragging.map(|_| {
                self.drop_area("mod-drop-middle", 1, cx)
                    .w(px(140.))
                    .flex_none()
                    .h_full()
                    .into_any_element()
            })
        };
        let right = if !layout.right.is_empty() {
            Some(
                self.mod_stack("mod-right", &layout, 2, layout.right_w, dragging, cx)
                    .into_any_element(),
            )
        } else {
            dragging.map(|_| {
                self.drop_area("mod-drop-right", 2, cx)
                    .w(px(140.))
                    .flex_none()
                    .h_full()
                    .into_any_element()
            })
        };
        // The right column's left edge.
        let right_edge = (!layout.right.is_empty()).then(|| {
            div()
                .absolute()
                .top(px(pv::PAGE_GAP))
                .bottom(px(pv::PAGE_GAP))
                .right(px(pv::PAGE_GAP + RAIL_W + pv::PAGE_GAP + layout.right_w))
                .w(px(pv::PAGE_GAP))
                .child(resize_handle(calm, "mod-split-col", false, ModResize::Right).h_full())
        });

        // The chat's sheets (a user's card, a new poll…) open over the right column, else over the left
        // column's right edge: never over the chat.
        let dock = self.dock_open.then(|| {
            let middle_w = if layout.middle.is_empty() {
                0.
            } else {
                chat_w + pv::PAGE_GAP
            };
            let right_edge = pv::PAGE_GAP
                + RAIL_W
                + pv::PAGE_GAP
                + if layout.right.is_empty() {
                    middle_w
                } else {
                    0.
                };
            div()
                .id("mod-dock")
                .absolute()
                .top(px(pv::PAGE_GAP))
                .bottom(px(pv::PAGE_GAP))
                .right(px(right_edge))
                .w(px(layout.right_w.max(340.)))
                // The widgets under it take no hover or click (its ×, over a widget's pop-out button, reached
                // both).
                .occlude()
                // Over the widgets: what's under it blurred (the glass stays see-through).
                .rounded(px(theme::R_FLOAT))
                .backdrop_blur(px(28.))
                .child(self.view_el(
                    gpui::AnyView::from(self.dock.clone()),
                    gpui::StyleRefinement::default().size_full(),
                ))
        });

        let popover_el = popover.map(|(w, y)| self.mod_popover(w, y, window, cx));

        let room_right = self.mod_view.as_ref().map_or(0., |m| m.room_right());
        let page = div()
            .id("watch")
            .relative()
            .flex()
            .size_full()
            .gap(px(pv::PAGE_GAP))
            .p(px(pv::PAGE_GAP))
            .child(left)
            .children(middle)
            .children(right)
            .child({
                let p = self.mod_view.as_ref().map_or(1., |m| m.shown(1));
                arrive(self.mod_rail(&layout, cx), p, 28., 0.)
            });
        let page = if layout.middle.is_empty() {
            page
        } else {
            self.with_chat_resize(page, chat_w, room_right, cx)
        };
        page.children(right_edge)
            .on_drag_move::<ModResize>(cx.listener(
                |this, e: &gpui::DragMoveEvent<ModResize>, _, cx| {
                    let ModResize::Right = *e.drag(cx) else {
                        return;
                    };
                    let Some(mv) = this.mod_view.as_mut() else {
                        return;
                    };
                    let width = f32::from(e.bounds.right() - e.event.position.x)
                        - pv::PAGE_GAP
                        - RAIL_W
                        - pv::PAGE_GAP
                        - pv::PAGE_GAP / 2.;
                    mv.layout.right_w = width.clamp(RIGHT_MIN, RIGHT_MAX);
                    mv.resizing = true;
                    cx.notify();
                },
            ))
            .children(dock)
            .children(popover_el)
    }

    /// The middle (`area` 1) or right (2) column, `width` wide: its widgets stacked with dragged borders.
    fn mod_stack(
        &mut self,
        id: &'static str,
        layout: &Layout,
        area: usize,
        width: f32,
        dragging: Option<Widget>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let calm = !self.mod_view.as_ref().is_some_and(|m| m.animating());
        let list = if area == 1 {
            layout.middle.clone()
        } else {
            layout.right.clone()
        };
        let mut col = div()
            .id(id)
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .h_full();
        for (i, w) in list.iter().enumerate() {
            if i > 0 {
                col = col.child(resize_handle(
                    calm,
                    (id, i),
                    true,
                    ModResize::Pair {
                        a: list[i - 1],
                        b: *w,
                        vertical: true,
                    },
                ));
            }
            let mut frame = self
                .widget_el(*w, (area, i), dragging, cx)
                .flex_basis(px(0.))
                .flex_shrink()
                .min_h_0();
            frame.style().flex_grow = Some(layout.weight(*w));
            col = col.child(frame);
        }
        col.on_drag_move::<ModResize>(cx.listener(
            move |this, e: &gpui::DragMoveEvent<ModResize>, _, cx| {
                let ModResize::Pair {
                    a,
                    b,
                    vertical: true,
                } = *e.drag(cx)
                else {
                    return;
                };
                if !list.contains(&a) {
                    return;
                }
                let Some(mv) = this.mod_view.as_mut() else {
                    return;
                };
                mv.layout.split(
                    &list,
                    a,
                    b,
                    f32::from(e.bounds.top()),
                    f32::from(e.bounds.size.height),
                    f32::from(e.event.position.y),
                );
                mv.resizing = true;
                cx.notify();
            },
        ))
    }

    /// A placed widget at `at` (area, index), framed, with drop places before and after it.
    fn widget_el(
        &mut self,
        w: Widget,
        at: (usize, usize),
        dragging: Option<Widget>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        if dragging == Some(w) {
            // Held: it follows the mouse (see `hold`), its place shows empty.
            return div()
                .rounded(px(theme::R_PANEL))
                .border_1()
                .border_color(theme::alpha(theme::accent_hex(), 0.45))
                .bg(theme::alpha(theme::accent_hex(), 0.05));
        }
        let body = self.pane_body(w, cx);
        let editing = self.mod_view.as_ref().is_some_and(|m| m.editing);
        let el = self.mod_frame(w, body, Some(at), editing, cx).relative();
        // Its size kept for when it's held.
        let el = match self.mod_view.as_ref() {
            Some(mv) => {
                let sizes = mv.sizes.clone();
                el.child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            sizes.borrow_mut().insert(w, bounds.size);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            }
            None => el,
        };
        let el = match dragging {
            Some(_) => el.child(self.drop_halves(w, at, cx)),
            None => el,
        };
        // Coming in one after another: the chat first, then the column and the row (from the right and from
        // under the preview).
        let (area, index) = at;
        let (order, dx, dy) = match area {
            0 => (2 + index, 0., 28.),
            1 => (1 + index, 36., 0.),
            _ => (2 + index, 36., 0.),
        };
        let p = self.mod_view.as_ref().map_or(1., |m| m.shown(order));
        arrive(el, p, dx, dy)
    }

    /// Over a placed widget while another is held: its first half drops before it, its second after.
    fn drop_halves(
        &mut self,
        w: Widget,
        (area, index): (usize, usize),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let across = area == 0;
        let half = |id: &'static str, after: bool, cx: &mut Context<Self>| {
            div()
                .id((id, key_ix(w.key())))
                .flex_1()
                .drag_over::<WidgetDrag>(move |s, _, _, _| {
                    let s = s
                        .bg(theme::alpha(theme::accent_hex(), 0.12))
                        .border_color(theme::accent());
                    match (across, after) {
                        (true, false) => s.border_l_4(),
                        (true, true) => s.border_r_4(),
                        (false, false) => s.border_t_4(),
                        (false, true) => s.border_b_4(),
                    }
                })
                .on_drop(cx.listener(move |this, drag: &WidgetDrag, _, cx| {
                    this.drop_widget(drag.0, area, index + after as usize, cx)
                }))
        };
        let (a, b) = (
            half("mod-drop-before", false, cx),
            half("mod-drop-after", true, cx),
        );
        div()
            .absolute()
            .inset_0()
            .flex()
            .when(!across, |d| d.flex_col())
            .rounded(px(theme::R_PANEL))
            .overflow_hidden()
            .child(a)
            .child(b)
    }

    /// An empty area while a widget is held: dropped here, it goes in.
    fn drop_area(
        &mut self,
        id: &'static str,
        area: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::R_PANEL))
            .border_1()
            .border_color(theme::alpha(theme::accent_hex(), 0.35))
            .bg(theme::alpha(theme::accent_hex(), 0.05))
            .drag_over::<WidgetDrag>(|s, _, _, _| {
                s.bg(theme::alpha(theme::accent_hex(), 0.14))
                    .border_color(theme::accent())
            })
            .child(ui::icon("plus", 18.).text_color(theme::accent()))
            .on_drop(cx.listener(move |this, drag: &WidgetDrag, _, cx| {
                this.drop_widget(drag.0, area, usize::MAX, cx)
            }))
    }

    /// A held widget dropped at `index` of `area` (its end for `usize::MAX`).
    fn drop_widget(&mut self, w: Widget, area: usize, index: usize, cx: &mut Context<Self>) {
        if let Some(mv) = self.mod_view.as_mut() {
            mv.dragging = None;
            mv.popover = None;
            mv.layout.place(w, area, index);
            mv.layout.save();
        }
        cx.notify();
    }

    /// A widget's content view (made the first time it shows).
    fn pane_body(&mut self, w: Widget, cx: &mut Context<Self>) -> AnyElement {
        if self.widget_popped(w) {
            return self.popped_note(w, cx);
        }
        if w == Widget::Chat {
            // Cached: the video's redraws reuse it as drawn.
            return self.view_el(
                gpui::AnyView::from(self.chat.clone()),
                gpui::StyleRefinement::default().size_full(),
            );
        }
        let Some(pane) = w.pane() else {
            return div().into_any_element();
        };
        let chat = self.chat.clone();
        let Some(mv) = self.mod_view.as_mut() else {
            return div().into_any_element();
        };
        let view = mv
            .panes
            .entry(pane)
            .or_insert_with(|| cx.new(|cx| PaneView::new(&chat, pane, cx)))
            .clone();
        self.view_el(
            gpui::AnyView::from(view),
            gpui::StyleRefinement::default().size_full(),
        )
    }

    /// A widget's frame: title bar and `body`; `at` is where it's placed (`None`: the preview or a rail popover).
    fn mod_frame(
        &mut self,
        w: Widget,
        body: AnyElement,
        at: Option<(usize, usize)>,
        editing: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let chat = w == Widget::Chat;
        let ix = key_ix(w.key());
        let mut head = div()
            .id(("mod-head", ix))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S2))
            .h(px(HEAD_H))
            .pl(px(theme::S3))
            .pr(px(6.))
            .border_b_1()
            .border_color(theme::edge())
            .child(
                ui::icon(
                    if editing && w != Widget::Preview {
                        "grip"
                    } else {
                        w.icon()
                    },
                    15.,
                )
                .flex_none()
                .text_color(theme::muted()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(w.title()),
            );
        // In edit mode, held by its title bar it moves (not the preview: it stays on top).
        if editing && w != Widget::Preview {
            let watch = cx.weak_entity();
            head = head
                .cursor(gpui::CursorStyle::OpenHand)
                .on_drag(WidgetDrag(w), move |drag: &WidgetDrag, _, _, cx| {
                    hold(&watch, drag.0, cx)
                });
        }
        let button = |id: &'static str, icon: &'static str, tip: SharedString| {
            crate::chat::chat_view::glass_button((id, ix), icon, tip, false)
        };
        if let Some(pane) = w.pane() {
            // The count and filter from the chat (its own view: it follows the chat), then refresh.
            let chat_entity = self.chat.clone();
            if let Some(mv) = self.mod_view.as_mut() {
                let view = mv
                    .heads
                    .entry(pane)
                    .or_insert_with(|| cx.new(|cx| PaneHead::new(&chat_entity, pane, cx)))
                    .clone();
                head = head.child(view);
            }
            if !matches!(pane, ModPane::Chatters) {
                let chat_entity = self.chat.clone();
                head = head.child(
                    button("mod-w-refresh", "refresh-cw", t("chat_refresh")).on_click(
                        move |_, _, cx| {
                            chat_entity.update(cx, |chat, cx| chat.mod_pane_reload(pane, cx));
                        },
                    ),
                );
            }
        }
        // Out into a window of its own (not the preview: the player has its own pop-out).
        if !editing && w != Widget::Preview && !self.widget_popped(w) {
            head = head.child(
                button("mod-w-pop", "picture-in-picture-2", t("mod_w_pop_out")).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.pop_widget(w, cx)),
                ),
            );
        }
        // In edit mode a placed one closes from its bar.
        let closable = editing && (at.is_some() || w == Widget::Preview);
        if closable {
            head = head.child(button("mod-w-remove", "x", t("mod_w_remove")).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.edit_layout(cx, |l| l.remove(w))
                }),
            ));
        }
        if chat {
            // The chat is its own card (its own header). In edit mode a bar over its header is held to move it.
            let watch = cx.weak_entity();
            let cover = (editing && at.is_some()).then(|| {
                div()
                    .id(("mod-chat-cover", ix))
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(CHAT_HEAD_H))
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .pl(px(theme::S3))
                    .pr(px(6.))
                    .rounded_t(px(theme::R_PANEL))
                    .border_1()
                    .border_color(theme::alpha(theme::accent_hex(), 0.6))
                    .backdrop_blur(px(12.))
                    .bg(theme::alpha(0x000000, 0.55))
                    .cursor(gpui::CursorStyle::OpenHand)
                    .child(ui::icon("grip", 15.).flex_none().text_color(theme::muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(w.title()),
                    )
                    .when(!self.widget_popped(w), |d| {
                        d.child(
                            button("mod-w-pop-chat", "picture-in-picture-2", t("mod_w_pop_out"))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.pop_widget(w, cx)
                                })),
                        )
                    })
                    .child(
                        button("mod-w-remove-chat", "x", t("mod_w_remove")).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.edit_layout(cx, |l| l.remove(w))
                            },
                        )),
                    )
                    .on_drag(WidgetDrag(w), move |drag: &WidgetDrag, _, _, cx| {
                        hold(&watch, drag.0, cx)
                    })
            });
            return div()
                .relative()
                .flex()
                .flex_col()
                .child(div().flex().flex_col().flex_1().min_h_0().child(body))
                .children(cover);
        }
        let framed = theme::glass_card_r(theme::R_PANEL)
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(head);
        let framed = if w == Widget::Preview {
            // The stage keeps its 16:9 (its height is the watch page's, see `stage_height`).
            framed.child(div().p(px(6.)).child(body))
        } else {
            framed.child(div().flex().flex_col().flex_1().min_h_0().child(body))
        };
        framed.when(editing, |d| {
            d.border_color(theme::alpha(theme::accent_hex(), 0.6))
        })
    }

    /// The rail: edit mode, every widget's icon (placed ones lit) and leaving the mod view; a widget dropped on it goes.
    fn mod_rail(&mut self, layout: &Layout, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let editing = self.mod_view.as_ref().is_some_and(|m| m.editing);
        let mut rail = div()
            .id("mod-rail")
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .w(px(RAIL_W))
            .h_full()
            .py(px(6.))
            .rounded(px(theme::R_PANEL))
            .bg(theme::chrome())
            .border_1()
            .border_color(theme::edge())
            .drag_over::<WidgetDrag>(|s, _, _, _| {
                s.border_color(theme::danger())
                    .bg(theme::alpha(0xef4444, 0.10))
            })
            .on_drop(cx.listener(|this, drag: &WidgetDrag, _, cx| {
                let w = drag.0;
                if let Some(mv) = this.mod_view.as_mut() {
                    mv.dragging = None;
                }
                this.edit_layout(cx, |l| l.remove(w));
            }))
            .child(
                crate::chat::chat_view::glass_button(
                    "mod-edit",
                    if editing {
                        "check"
                    } else {
                        "sliders-horizontal"
                    },
                    t(if editing {
                        "mod_view_done"
                    } else {
                        "mod_view_edit"
                    }),
                    editing,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(mv) = this.mod_view.as_mut() {
                        mv.editing = !mv.editing;
                        mv.dragging = None;
                        mv.popover = None;
                    }
                    cx.notify();
                })),
            )
            .when(editing, |rail| {
                // Kick's arrangement back (asks first: the custom layout is lost).
                let watch = cx.weak_entity();
                rail.child(crate::ui::kit::confirm(
                    "mod-reset-pop",
                    crate::chat::chat_view::glass_button(
                        "mod-reset",
                        "undo-2",
                        t("mod_view_reset_layout"),
                        false,
                    ),
                    gpui::Corner::TopLeft,
                    t("mod_view_reset_layout_title"),
                    Some(t("mod_view_reset_layout_message")),
                    t("mod_view_reset"),
                    move |_, cx| {
                        let _ = watch.update(cx, |this, cx| {
                            this.edit_layout(cx, |l| *l = Layout::default())
                        });
                    },
                ))
            })
            .child(div().w(px(20.)).h(px(1.)).my(px(2.)).bg(theme::edge()));
        let open = self
            .mod_view
            .as_ref()
            .and_then(|m| m.popover.map(|(w, _)| w));
        for (i, w) in Widget::ALL.into_iter().enumerate() {
            let placed = layout.placed(w);
            let tip = w.title();
            let lit = placed || open == Some(w);
            let watch = cx.weak_entity();
            rail = rail.child(
                div()
                    .id(("mod-rail", i))
                    // Held, it's dropped in place (the preview has its own place: a click puts it back).
                    .when(editing && w != Widget::Preview, |d| {
                        d.on_drag(WidgetDrag(w), move |drag: &WidgetDrag, _, _, cx| {
                            hold(&watch, drag.0, cx)
                        })
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if lit {
                        theme::accent().into()
                    } else {
                        theme::edge()
                    })
                    .when(open == Some(w), |d| {
                        d.bg(theme::alpha(theme::accent_hex(), 0.16))
                    })
                    .hover(|s| s.bg(theme::hover()))
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .child(ui::icon(w.icon(), 15.).text_color(if lit {
                        theme::accent().into()
                    } else {
                        theme::muted()
                    }))
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        let Some(mv) = this.mod_view.as_mut() else {
                            return;
                        };
                        if w == Widget::Preview {
                            if !mv.layout.placed(w) {
                                mv.layout.add(w);
                                mv.layout.save();
                            }
                        } else if !mv.layout.placed(w) && mv.editing {
                            // In edit mode a click places it (see `Layout::add`).
                            mv.popover = None;
                            mv.layout.add(w);
                            mv.layout.save();
                        } else if !mv.layout.placed(w) {
                            // Not placed: it opens beside its icon (again: it closes).
                            let y = f32::from(e.position().y);
                            let just_closed = mv
                                .closed
                                .take()
                                .is_some_and(|(c, at)| c == w && at.elapsed().as_millis() < 400);
                            mv.popover = if just_closed || mv.popover.is_some_and(|(o, _)| o == w) {
                                None
                            } else {
                                Some((w, y))
                            };
                        }
                        cx.notify();
                    })),
            );
        }
        rail.child(div().flex_1()).child(
            crate::chat::chat_view::glass_button("mod-exit", "log-out", t("mod_view_exit"), false)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_mod_view(cx))),
        )
    }

    /// A widget opened from the rail, beside its icon; a click elsewhere closes it.
    fn mod_popover(
        &mut self,
        w: Widget,
        y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let vh = f32::from(window.viewport_size().height);
        let height = POPOVER_H.min(vh - crate::ui::titlebar::HEIGHT - 2. * pv::PAGE_GAP);
        // Its top lines up with the icon, kept inside the window.
        let top = (y - crate::ui::titlebar::HEIGHT - 20.).clamp(
            pv::PAGE_GAP,
            (vh - crate::ui::titlebar::HEIGHT - height - pv::PAGE_GAP).max(pv::PAGE_GAP),
        );
        let body = self.pane_body(w, cx);
        let frame = self.mod_frame(w, body, None, false, cx);
        // Not `deferred`: the page's last child already paints over the rest, and its own menus (the filter,
        // the bans' actions) are deferred, which can't nest in a deferred draw (gpui panics).
        div()
            .absolute()
            .top(px(top))
            .right(px(pv::PAGE_GAP + RAIL_W + 8.))
            .w(px(POPOVER_W))
            .h(px(height))
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if let Some(mv) = this.mod_view.as_mut() {
                    mv.closed = mv
                        .popover
                        .take()
                        .map(|(w, _)| (w, std::time::Instant::now()));
                }
                cx.notify();
            }))
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.5),
                offset: gpui::point(px(0.), px(8.)),
                blur_radius: px(28.),
                spread_radius: px(0.),
            }])
            .rounded(px(theme::R_PANEL))
            // Over the widgets: what's under it blurred (the glass stays see-through).
            .backdrop_blur(px(28.))
            .child(frame.size_full())
            .into_any_element()
    }

    /// Whether `w` is in a window of its own (one closed meanwhile is forgotten).
    pub(super) fn widget_popped(&self, w: Widget) -> bool {
        self.mod_view
            .as_ref()
            .is_some_and(|m| m.popped.contains_key(&w))
    }

    /// Opens `w` in a window of its own (or brings its window forward).
    pub(super) fn pop_widget(&mut self, w: Widget, cx: &mut Context<Self>) {
        if let Some(handle) = self
            .mod_view
            .as_ref()
            .and_then(|m| m.popped.get(&w).copied())
        {
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
        }
        let handle = super::widget_window::open(cx.weak_entity(), self.chat.clone(), w, cx);
        if let (Some(handle), Some(mv)) = (handle, self.mod_view.as_mut()) {
            mv.popover = None;
            mv.popped.insert(w, handle);
        }
        cx.notify();
    }

    /// `w`'s window closed: the mod view shows it again.
    pub(super) fn widget_window_closed(&mut self, w: Widget, cx: &mut Context<Self>) {
        if let Some(mv) = self.mod_view.as_mut() {
            mv.popped.remove(&w);
        }
        if w == Widget::Chat {
            self.chat_window = None;
        }
        cx.notify();
    }

    /// Where a widget in its own window was: a note, its window brought forward or the widget back.
    fn popped_note(&mut self, w: Widget, cx: &mut Context<Self>) -> AnyElement {
        let ix = key_ix(w.key());
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(theme::S3))
            .p(px(theme::S4))
            .child(ui::icon("picture-in-picture-2", 22.).text_color(theme::muted()))
            .child(
                div()
                    .text_sm()
                    .text_color(theme::muted())
                    .text_center()
                    .child(t("mod_w_popped")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(theme::S2))
                    .child(
                        crate::ui::widgets::button_icon(
                            ("mod-w-show", ix),
                            Some("eye"),
                            t("mod_w_show_window"),
                        )
                        .on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| this.pop_widget(w, cx)),
                        ),
                    )
                    .child(
                        crate::ui::widgets::button_icon(
                            ("mod-w-back", ix),
                            Some("panel-left"),
                            t("mod_w_dock_back"),
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                if let Some(handle) =
                                    this.mod_view.as_mut().and_then(|m| m.popped.remove(&w))
                                {
                                    crate::player::popout::close(handle, cx);
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    /// Changes the layout and keeps it.
    fn edit_layout(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Layout)) {
        if let Some(mv) = self.mod_view.as_mut() {
            change(&mut mv.layout);
            mv.layout.save();
        }
        cx.notify();
    }

    /// A channel left in the mod view opens in it directly; its moderators are trusted until the chat says otherwise.
    pub(super) fn restore_mod_view(&mut self, cx: &mut Context<Self>) {
        let slug = self.info.slug.to_lowercase();
        if slug.is_empty()
            || !crate::account::session::signed_in()
            || !prefs::get().mod_view_channels.contains(&slug)
        {
            return;
        }
        let mut mv = ModView::new();
        mv.opened = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(10))
            .unwrap_or(mv.opened);
        self.mod_view = Some(mv);
        self.theater = false;
        self.chat.update(cx, |chat, cx| chat.set_mod_view(true, cx));
        let root = self.root.clone();
        cx.defer(move |cx| {
            let _ = root.update(cx, |_, cx| cx.notify());
        });
    }

    /// A channel left in the mod view reopens in it once the viewer is known to moderate it, else goes back.
    pub(super) fn reopen_mod_view(&mut self, cx: &mut Context<Self>) {
        let restored = self.mod_view.as_ref().is_some_and(|m| m.leaving.is_none());
        if restored && self.mod_view_checked.is_none() {
            let (known, moderates) = {
                let chat = self.chat.read(cx);
                (chat.me_known(), chat.can_moderate())
            };
            if known {
                self.mod_view_checked = Some(self.info.slug.to_lowercase());
                if !moderates {
                    Self::remember_mod_view(&self.info.slug, false);
                    if let Some(mv) = self.mod_view.take() {
                        for (_, handle) in mv.popped {
                            crate::player::popout::close(handle, cx);
                        }
                    }
                    self.chat
                        .update(cx, |chat, cx| chat.set_mod_view(false, cx));
                    let root = self.root.clone();
                    cx.defer(move |cx| {
                        let _ = root.update(cx, |_, cx| cx.notify());
                    });
                    cx.notify();
                }
            }
            return;
        }
        let slug = self.info.slug.to_lowercase();
        if slug.is_empty()
            || self.mod_view_checked.as_deref() == Some(slug.as_str())
            || !self.chat.read(cx).can_moderate()
        {
            return;
        }
        self.mod_view_checked = Some(slug.clone());
        if self.mod_view.is_none() && prefs::get().mod_view_channels.contains(&slug) {
            // After this frame (it is being drawn).
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.mod_view.is_none() {
                        this.toggle_mod_view(cx)
                    }
                });
            })
            .detach();
        }
    }

    /// Remembers whether `slug` was left in the mod view.
    fn remember_mod_view(slug: &str, on: bool) {
        let slug = slug.to_lowercase();
        if slug.is_empty() || prefs::get().mod_view_channels.contains(&slug) == on {
            return;
        }
        prefs::update(|p| {
            p.mod_view_channels.retain(|s| *s != slug);
            if on {
                p.mod_view_channels.push(slug);
            }
        });
    }

    /// Into the mod view or back to the watch page.
    pub(super) fn toggle_mod_view(&mut self, cx: &mut Context<Self>) {
        if let Some(mv) = self.mod_view.as_mut() {
            // Its widgets go first, then the watch page is back.
            if mv.leaving.is_none() {
                Self::remember_mod_view(&self.info.slug, false);
                mv.leaving = Some(std::time::Instant::now());
                mv.popover = None;
                mv.dragging = None;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(LEAVE_TOTAL_MS))
                        .await;
                    let _ = this.update(cx, |this, cx| this.leave_mod_view(cx));
                })
                .detach();
                cx.notify();
            }
            return;
        }
        Self::remember_mod_view(&self.info.slug, true);
        let mut mv = ModView::new();
        // The chat already in a window of its own stays there, as the mod view's.
        if let Some(handle) = self.chat_window.take() {
            mv.popped.insert(Widget::Chat, handle);
        }
        self.mod_view = Some(mv);
        self.theater = false;
        self.chat.update(cx, |chat, cx| chat.set_mod_view(true, cx));
        let root = self.root.clone();
        cx.defer(move |cx| {
            let _ = root.update(cx, |_, cx| cx.notify());
        });
        cx.notify();
    }

    /// The mod view's widgets gone: back to the watch page.
    fn leave_mod_view(&mut self, cx: &mut Context<Self>) {
        if !self.mod_view.as_ref().is_some_and(|m| m.leaving.is_some()) {
            return;
        }
        if let Some(mv) = self.mod_view.take() {
            for (w, handle) in mv.popped {
                // The chat's window stays (the watch page's chat is in it); the other widgets go back.
                if w == Widget::Chat {
                    self.chat_window = Some(handle);
                } else {
                    crate::player::popout::close(handle, cx);
                }
            }
        }
        self.back_at = Some(std::time::Instant::now());
        self.chat
            .update(cx, |chat, cx| chat.set_mod_view(false, cx));
        let root = self.root.clone();
        cx.defer(move |cx| {
            let _ = root.update(cx, |_, cx| cx.notify());
        });
        cx.notify();
    }
}

/// `el` coming in (or going) at `p` (see `ModView::shown`): faded, and moved by `(dx, dy)` from its place.
pub(super) fn arrive<E: Styled>(el: E, p: f32, dx: f32, dy: f32) -> E {
    if p >= 1. {
        return el;
    }
    let el = el.opacity(p);
    let mut el = el;
    let style = el.style();
    style.position = Some(gpui::Position::Relative);
    style.inset.left = Some(px(dx * (1. - p)).into());
    style.inset.top = Some(px(dy * (1. - p)).into());
    el
}

/// A border between the mod view's panels (the page's gap): dragged, the panels on both sides change size.
fn resize_handle(
    calm: bool,
    id: impl Into<gpui::ElementId>,
    rows: bool,
    what: ModResize,
) -> gpui::Stateful<gpui::Div> {
    let group: SharedString = "mod-resize".into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .map(|d| {
            if rows {
                d.h(px(pv::PAGE_GAP)).w_full().cursor_row_resize()
            } else {
                d.w(px(pv::PAGE_GAP)).h_full().cursor_col_resize()
            }
        })
        .group(group.clone())
        .on_drag(what, |_, _, _, cx| cx.new(|_| crate::ui::NoDragImage))
        // Not while the widgets come in or go (its line would stand alone).
        .when(!calm, |d| d.invisible())
        .child(
            div()
                .rounded(px(1.))
                .map(|d| {
                    if rows {
                        d.h(px(2.)).w(px(36.))
                    } else {
                        d.w(px(2.)).h(px(36.))
                    }
                })
                .bg(theme::ink(0.10))
                .group_hover(group, |s| s.bg(theme::ink(0.32))),
        )
}

/// An element id's number for a widget's key (its buttons are told apart by it).
fn key_ix(key: &str) -> usize {
    Widget::ALL.iter().position(|w| w.key() == key).unwrap_or(0)
}
