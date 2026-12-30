//! The extensions' buttons in the chat header: an icon with a short badge, lit when something waits; a click
//! opens the extension's panel under it as a menu (a web one in its own popup).

use super::{ChatPanel, ChatPanelEvent};
use crate::system::ext::{ChatButton, Icon};
use crate::{ui::theme, ui};
use gpui::{
    AnyElement, Bounds, Context, FontWeight, IntoElement, ParentElement, Pixels, SharedString,
    Styled, Window, deferred, div, img, prelude::*, px,
};
use std::cell::RefCell;
use std::collections::HashMap;

/// The widest extension panel (Blerp's, a web one's): room for it at the chat's left.
const EXT_PANEL_W: f32 = 400.;

thread_local! {
    /// Where each extension's button was last drawn (window coordinates): its panel opens there.
    static AT: RefCell<HashMap<SharedString, Bounds<Pixels>>> = RefCell::new(HashMap::new());
}

/// `bounds` of `window` on screen, in physical pixels (left, top, right, bottom).
pub(crate) fn on_screen(window: &Window, bounds: Bounds<Pixels>) -> Option<[i32; 4]> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HWND, POINT};
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        let hwnd = crate::player::media_controls::native_handle(window);
        if hwnd == 0 {
            return None;
        }
        let s = window.scale_factor();
        let mut p = POINT {
            x: (f32::from(bounds.origin.x) * s).round() as i32,
            y: (f32::from(bounds.origin.y) * s).round() as i32,
        };
        // SAFETY: a point of our own window's client area.
        if !unsafe { ClientToScreen(HWND(hwnd as _), &mut p) }.as_bool() {
            return None;
        }
        Some([
            p.x,
            p.y,
            p.x + (f32::from(bounds.size.width) * s).round() as i32,
            p.y + (f32::from(bounds.size.height) * s).round() as i32,
        ])
    }
    #[cfg(not(windows))]
    {
        let _ = (window, bounds);
        None
    }
}

impl ChatPanel {
    /// The watch page's extensions' buttons (redrawn only when one changed).
    pub fn set_ext_buttons(&mut self, buttons: Vec<ChatButton>, cx: &mut Context<Self>) {
        if self.ext_buttons != buttons {
            // An extension gone (turned off): its panel goes too.
            if let Some((id, ..)) = &self.ext_open {
                if !buttons.iter().any(|b| &b.id == id) {
                    self.ext_open = None;
                }
            }
            self.ext_buttons = buttons;
            cx.notify();
        }
    }

    /// Opens extension `id`'s panel under its button (`at`), or closes it when it is the one open.
    pub fn toggle_ext_panel(
        &mut self,
        id: SharedString,
        view: gpui::AnyView,
        at: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self._ext_dismiss = None;
        self.ext_open = match self.ext_open.take() {
            Some((open, ..)) if open == id => None,
            _ => {
                // A panel with its own close button (Blerp's X) closes itself.
                if let Ok(blerp) = view.clone().downcast::<crate::system::ext::blerp::BlerpChannel>() {
                    self._ext_dismiss = Some(cx.subscribe(
                        &blerp,
                        |panel, _, _: &gpui::DismissEvent, cx| {
                            panel.ext_open = None;
                            panel._ext_dismiss = None;
                            cx.notify();
                        },
                    ));
                }
                // Docked, it takes the sheet's column (one thing open at a time).
                if self.docked {
                    self.sheet = None;
                }
                Some((id, view, at))
            }
        };
        self.fit_ext_panel(cx);
        cx.notify();
    }

    /// Closes the open extension panel (a sheet takes its place).
    pub(super) fn close_ext_panel(&mut self) {
        self.ext_open = None;
        self._ext_dismiss = None;
    }

    /// The open panel fills the page's column when docked, else it is a menu under its button.
    pub(super) fn fit_ext_panel(&mut self, cx: &mut Context<Self>) {
        let fill = self.docked;
        if let Some((_, view, _)) = &self.ext_open {
            if let Ok(blerp) = view.clone().downcast::<crate::system::ext::blerp::BlerpChannel>() {
                blerp.update(cx, |b, cx| b.set_fill(fill, cx));
            }
        }
    }

    pub(super) fn ext_button_elements(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.ext_buttons
            .iter()
            .map(|b| self.ext_button(b, cx))
            .collect()
    }

    fn ext_button(&self, b: &ChatButton, cx: &mut Context<Self>) -> AnyElement {
        let lit = b.state.lit;
        let open = self.ext_open.as_ref().is_some_and(|(id, ..)| id == &b.id);
        let tip = b.state.tip.clone();
        let id = b.id.clone();
        let probe_id = b.id.clone();
        let tint = if lit {
            theme::on_accent()
        } else if open {
            theme::accent()
        } else {
            theme::muted()
        };
        let icon: AnyElement = match &b.icon {
            Icon::App(name) => ui::icon(name, 17.).text_color(tint).into_any_element(),
            Icon::File(path) => img(path.clone()).size(px(17.)).into_any_element(),
        };
        div()
            .relative()
            .child(
                div()
                    .id(SharedString::from(format!("chat-ext-{}", b.id)))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded(px(theme::R_SM))
                    .cursor_pointer()
                    .when(lit, |d| d.bg(theme::accent()))
                    .when(!lit && open, |d| d.bg(theme::selected()))
                    .when(!lit, |d| {
                        d.hover(|s| s.bg(theme::hover()))
                            .active(|s| s.bg(theme::pressed()))
                    })
                    .child(icon)
                    .child(
                        gpui::canvas(
                            move |bounds, _, _| {
                                AT.with(|a| a.borrow_mut().insert(probe_id.clone(), bounds));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .when(!open, |d| {
                        d.tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                        })
                    })
                    .on_click(cx.listener(move |panel, _: &gpui::ClickEvent, window, cx| {
                        // Its own web popup just went away with this click: the button closes it.
                        if crate::system::ext::blerp::session::just_closed() {
                            return;
                        }
                        let Some(at) = AT.with(|a| a.borrow().get(&id).copied()) else {
                            return;
                        };
                        let at = panel.beside_chat(at);
                        let near =
                            Some(crate::player::media_controls::native_handle(window)).filter(|h| *h != 0);
                        cx.emit(ChatPanelEvent::Extension {
                            id: id.clone(),
                            anchor: on_screen(window, at),
                            near,
                            at,
                        });
                    })),
            )
            .when_some(b.state.badge.clone(), |d, badge| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(-5.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .h(px(13.))
                                .px(px(4.))
                                .rounded_full()
                                .bg(theme::bg())
                                .border_1()
                                .border_color(theme::edge())
                                .text_color(theme::text())
                                .text_size(px(9.))
                                .line_height(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .child(badge),
                        ),
                )
            })
            .into_any_element()
    }

    /// Where an extension's panel opens for its button at `at`: left of the chat (covering no messages), else under it.
    fn beside_chat(&self, at: Bounds<Pixels>) -> Bounds<Pixels> {
        let chat = self.list.viewport_bounds();
        if chat.size.width <= px(0.) || chat.left() < px(EXT_PANEL_W + 16.) {
            return at;
        }
        Bounds::new(
            gpui::point(chat.left() - px(8.), at.top()),
            gpui::size(px(0.), at.size.height),
        )
    }

    /// The open native panel, under its button as a menu.
    pub(super) fn ext_popover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Docked: drawn in the page's column instead (`docked_sheet`).
        if self.docked {
            return None;
        }
        let (_, view, at) = self.ext_open.clone()?;
        let corner = gpui::point(at.right(), at.bottom() + px(6.));
        Some(
            deferred(
                gpui::anchored()
                    .position(corner)
                    .anchor(gpui::Corner::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .id("chat-ext-panel")
                            .occlude()
                            .on_mouse_down_out(cx.listener(|panel, _, _, cx| {
                                panel.ext_open = None;
                                cx.notify();
                            }))
                            .child(view),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}
