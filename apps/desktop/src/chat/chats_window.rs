//! A followed chat in a window of its own, with its own chat connection: one window per chat (opening it
//! again brings it forward).

use crate::chat::chat_view::{ChatPanel, ChatTarget};
use crate::chat::chats::Room;
use crate::system::i18n::t;
use crate::root::Root;
use crate::{ui::kit, ui::theme, ui};
use gpui::{
    AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement, Render, SharedString, Styled, TitlebarOptions, WeakEntity, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use std::cell::RefCell;
use std::collections::HashMap;

const BAR_H: f32 = 40.;
const OPACITY_STEPS: [f32; 5] = [1., 0.85, 0.7, 0.55, 0.4];
const OPACITY_MIN: f32 = 0.2;

thread_local! {
    /// The open windows, by chatroom.
    static OPEN: RefCell<HashMap<i64, AnyWindowHandle>> = RefCell::new(HashMap::new());
}

pub struct ChatsWindow {
    room: Room,
    chat: Entity<ChatPanel>,
    on_top: bool,
    opacity: f32,
}

/// Opens `room`'s chat in its own window, or brings its open one forward.
pub fn open(room: Room, root: WeakEntity<Root>, cx: &mut App) {
    let id = room.chatroom_id;
    if let Some(handle) = OPEN.with_borrow(|o| o.get(&id).copied()) {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
        OPEN.with_borrow_mut(|o| o.remove(&id));
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(420.), px(700.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("KCIKTV - {}", room.name).into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
        window_min_size: Some(size(px(280.), px(240.))),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_background_appearance(gpui::WindowBackgroundAppearance::Transparent);
        window.on_window_should_close(cx, move |_, _| {
            OPEN.with_borrow_mut(|o| o.remove(&id));
            true
        });
        let chat = cx.new(|cx| ChatPanel::new(root, window, cx));
        chat.update(cx, |p, cx| {
            p.set_bubbles(true, cx);
            p.set_channel(
                ChatTarget {
                    slug: room.slug.clone(),
                    channel_id: Some(room.channel_id),
                    chatroom_id: room.chatroom_id,
                },
                cx,
            )
        });
        let view = cx.new(|_| ChatsWindow {
            room,
            chat,
            on_top: false,
            opacity: crate::system::prefs::get()
                .widget_opacity
                .unwrap_or(1.)
                .clamp(OPACITY_MIN, 1.),
        });
        // gpui-component's menus, popovers and inputs look for its root as the window's first layer.
        cx.new(|cx| gpui_component::Root::new(view, window, cx).see_through())
    });
    match opened {
        Ok(handle) => {
            OPEN.with_borrow_mut(|o| o.insert(id, handle.into()));
        }
        Err(e) => log::warn!("the chat window could not be opened: {e}"),
    }
}

/// The chat was taken off the list: its window goes too.
pub fn close(chatroom_id: i64, cx: &mut App) {
    if let Some(handle) = OPEN.with_borrow_mut(|o| o.remove(&chatroom_id)) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

impl ChatsWindow {
    fn set_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        let opacity = ((opacity * 20.).round() / 20.).clamp(OPACITY_MIN, 1.);
        self.opacity = opacity;
        crate::system::prefs::update(|p| p.widget_opacity = Some(opacity));
        cx.notify();
    }
}

fn bar_button(
    id: &'static str,
    icon: &'static str,
    tip: SharedString,
    on: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()))
        .when(on, |d| d.bg(theme::alpha(theme::accent_hex(), 0.14)))
        .child(ui::icon(icon, 15.).text_color(if on { theme::accent() } else { theme::muted() }))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
}

impl Render for ChatsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = crate::ui::titlebar::drag(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap(px(theme::S2))
                .pl(px(theme::S3))
                .child(kit::avatar(&self.room.avatar, 22., false, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(kit::name_line(
                            self.room.name.clone(),
                            self.room.verified,
                            13.,
                            cx,
                        )),
                ),
        );
        let percent = (self.opacity * 100.).round() as u32;
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(BAR_H))
            .pr(px(6.))
            .border_b_1()
            .border_color(theme::edge())
            .child(title)
            .child(
                div()
                    .id("cw-opacity")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .h(px(30.))
                    .px(px(7.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .when(self.opacity < 1., |d| {
                        d.bg(theme::alpha(theme::accent_hex(), 0.14))
                    })
                    .child(ui::icon("droplet", 15.).text_color(if self.opacity < 1. {
                        theme::accent()
                    } else {
                        theme::muted()
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_family(theme::FONT_MONO)
                            .text_color(theme::muted())
                            .child(SharedString::from(format!("{percent}%"))),
                    )
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(t("widget_opacity")).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let next = OPACITY_STEPS
                            .iter()
                            .copied()
                            .find(|s| *s < this.opacity - 0.01)
                            .unwrap_or(1.);
                        this.set_opacity(next, cx);
                    }))
                    .on_scroll_wheel(cx.listener(
                        |this, e: &gpui::ScrollWheelEvent, window, cx| {
                            let dy = f32::from(e.delta.pixel_delta(window.line_height()).y);
                            if dy != 0. {
                                this.set_opacity(this.opacity + 0.05 * dy.signum(), cx);
                            }
                        },
                    )),
            )
            .child(
                bar_button("cw-pin", "pin", t("mod_w_keep_on_top"), self.on_top).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.on_top = !this.on_top;
                        crate::player::popout::set_on_top(window, this.on_top);
                        cx.notify();
                    }),
                ),
            )
            .child(
                bar_button("cw-min", "window-minimize", t("mod_w_minimize"), false)
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                bar_button("cw-close", "x", t("chat_close"), false).on_click(cx.listener(
                    |this, _: &ClickEvent, window, _| {
                        let id = this.room.chatroom_id;
                        OPEN.with_borrow_mut(|o| o.remove(&id));
                        window.remove_window();
                    },
                )),
            );
        let base = gpui::Rgba {
            r: 0.035,
            g: 0.035,
            b: 0.04,
            a: self.opacity,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(base)
            .text_color(theme::text())
            .font_family(crate::ui::font_pref::family())
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(div().size_full().child(self.chat.clone())),
            )
    }
}
