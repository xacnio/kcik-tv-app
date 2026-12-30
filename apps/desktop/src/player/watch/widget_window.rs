//! A mod view widget in a window of its own (for another screen), sharing the mod view's view of the chat;
//! the mod view shows a note in its place. Closing the window (or leaving the channel) puts it back.

use super::Watch;
use super::mod_view::Widget;
use crate::chat::chat_view::dock::{PaneHead, PaneView};
use crate::chat::chat_view::{ChatPanel, ModPane};
use crate::system::i18n::t;
use crate::{ui::theme, ui};
use gpui::{
    AnyView, AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement, Render, SharedString, Styled, TitlebarOptions, WeakEntity, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};

/// The window's title bar.
const BAR_H: f32 = 40.;

pub struct WidgetWindow {
    watch: WeakEntity<Watch>,
    widget: Widget,
    chat: Entity<ChatPanel>,
    body: AnyView,
    head: Option<Entity<PaneHead>>,
    on_top: bool,
    /// The background's opacity (the text stays solid): the window can sit over a game or another stream.
    opacity: f32,
    /// The page has its mod view open; kept, since the window is made while the page is updating and can't read it.
    in_mod_view: bool,
    _gone: Option<gpui::Subscription>,
    _watch_changed: Option<gpui::Subscription>,
}

/// The opacities the button steps through (the wheel over it moves by 5 %).
const OPACITY_STEPS: [f32; 5] = [1., 0.85, 0.7, 0.55, 0.4];
const OPACITY_MIN: f32 = 0.2;

fn saved_opacity() -> f32 {
    crate::system::prefs::get()
        .widget_opacity
        .unwrap_or(1.)
        .clamp(OPACITY_MIN, 1.)
}

/// Opens `widget` of `watch`'s mod view in its own window, beside the mouse's screen centre.
pub(super) fn open(
    watch: WeakEntity<Watch>,
    chat: Entity<ChatPanel>,
    widget: Widget,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let window_size = if widget == Widget::Chat {
        size(px(400.), px(680.))
    } else {
        size(px(380.), px(540.))
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            window_size,
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("KCIKTV - {}", widget.title()).into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
        window_min_size: Some(size(px(260.), px(200.))),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        crate::player::popout::set_on_top(window, true);
        // See-through where the background is (its opacity is the user's).
        window.set_background_appearance(gpui::WindowBackgroundAppearance::Transparent);
        // Closed by the system (Alt+F4, the taskbar): the mod view shows the widget again.
        {
            let watch = watch.clone();
            window.on_window_should_close(cx, move |_, cx| {
                forget(&watch, widget, cx);
                true
            });
        }
        // The channel's page goes (another channel, the player closed): so does the window.
        let gone = watch
            .upgrade()
            .map(|w| window.observe_release(&w, cx, |_, window, _| window.remove_window()));
        let pane = widget.pane();
        let body: AnyView = match pane {
            Some(pane) => {
                let chat = chat.clone();
                cx.new(|cx| PaneView::new(&chat, pane, cx)).into()
            }
            None => chat.clone().into(),
        };
        let head = pane.map(|pane| {
            let chat = chat.clone();
            cx.new(|cx| PaneHead::new(&chat, pane, cx))
        });
        let view = cx.new(|cx| {
            let watch_changed = watch.upgrade().map(|w| {
                cx.observe(&w, |this: &mut WidgetWindow, w, cx| {
                    let in_mod_view = w.read(cx).mod_view.is_some();
                    if this.in_mod_view != in_mod_view {
                        this.in_mod_view = in_mod_view;
                        cx.notify();
                    }
                })
            });
            WidgetWindow {
                watch,
                widget,
                chat,
                body,
                head,
                on_top: true,
                opacity: saved_opacity(),
                in_mod_view: widget != Widget::Chat,
                _gone: gone,
                _watch_changed: watch_changed,
            }
        });
        // gpui-component's inputs and menus look for its root as the window's first layer.
        cx.new(|cx| gpui_component::Root::new(view, window, cx).see_through())
    });
    match opened {
        Ok(handle) => Some(handle.into()),
        Err(e) => {
            log::warn!("the widget window could not be opened: {e}");
            None
        }
    }
}

/// The mod view stops showing `widget` as away (its window closed).
fn forget(watch: &WeakEntity<Watch>, widget: Widget, cx: &mut App) {
    let watch = watch.clone();
    // Not in the middle of the window's own update.
    cx.defer(move |cx| {
        let _ = watch.update(cx, |w, cx| w.widget_window_closed(widget, cx));
    });
}

impl WidgetWindow {
    fn set_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        let opacity = (opacity * 20.).round() / 20.;
        self.opacity = opacity.clamp(OPACITY_MIN, 1.);
        let saved = self.opacity;
        crate::system::prefs::update(|p| p.widget_opacity = Some(saved));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        forget(&self.watch, self.widget, cx);
        window.remove_window();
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

impl Render for WidgetWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The channel's page is gone (another channel, or closed): so is its widget's window.
        if self.watch.upgrade().is_none() {
            window.remove_window();
            return div().into_any_element();
        }
        let widget = self.widget;
        let title = crate::ui::titlebar::drag(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap(px(theme::S2))
                .pl(px(theme::S3))
                .child(
                    ui::icon(widget.icon(), 15.)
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
                        .child(widget.title()),
                ),
        );
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(BAR_H))
            .pr(px(6.))
            .border_b_1()
            .border_color(theme::edge())
            .child(title)
            .children(self.head.clone());
        if let Some(pane) = widget.pane().filter(|p| !matches!(p, ModPane::Chatters)) {
            let chat = self.chat.clone();
            bar = bar.child(
                bar_button("ww-refresh", "refresh-cw", t("chat_refresh"), false).on_click(
                    move |_, _, cx| chat.update(cx, |chat, cx| chat.mod_pane_reload(pane, cx)),
                ),
            );
        }
        let percent = (self.opacity * 100.).round() as u32;
        // Back into the mod view, or (the watch page's chat) beside the stream.
        let back_tip = if self.in_mod_view {
            t("mod_w_dock_back")
        } else {
            t("widget_dock_back_page")
        };
        bar = bar
            .child(
                div()
                    .id("ww-opacity")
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
                        // The next step down (from the lowest, back to solid).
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
                bar_button("ww-pin", "pin", t("mod_w_keep_on_top"), self.on_top).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.on_top = !this.on_top;
                        crate::player::popout::set_on_top(window, this.on_top);
                        cx.notify();
                    }),
                ),
            )
            .child(
                bar_button("ww-min", "window-minimize", t("mod_w_minimize"), false)
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                bar_button("ww-back", "panel-left", back_tip, false).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.close(window, cx)),
                ),
            )
            .child(
                bar_button("ww-close", "x", t("chat_close"), false).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.close(window, cx)),
                ),
            );
        // The app's near-black under the chat's glass, as see-through as asked.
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
                    .child(div().size_full().child(self.body.clone())),
            )
            .into_any_element()
    }
}
