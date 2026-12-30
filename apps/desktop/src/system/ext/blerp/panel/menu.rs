//! The menu: a full-width sheet sliding down over a dim backdrop (as in the extension), with its pages, the
//! settings (preview volume, grid or list) and "Create a Blerp".

use super::*;

impl BlerpChannel {
    pub(super) fn menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let volume_row = self.volume_row(cx);
        let screen = self.panel.screen.clone();
        let board = self.info.as_ref().map(|i| i.url.clone());
        let item = |id: &'static str, icon: &'static str, label: SharedString, on: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(12.))
                .min_h(px(40.))
                .px(px(12.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(13.5))
                .when(on, |d| {
                    d.bg(white(0.1))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gpui::white())
                })
                .when(!on, |d| {
                    d.font_weight(FontWeight::SEMIBOLD)
                        .text_color(hex(TEXT2))
                        .hover(|s| s.bg(white(0.05)).text_color(gpui::white()))
                })
                .child(
                    div()
                        .size(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ui::icon(icon, 20.).text_color(if on {
                            gpui::white()
                        } else {
                            hex(TEXT2)
                        })),
                )
                .child(div().flex_1().child(label))
        };
        // Blerp's own pages for the rest of its menu (rankings, walk-ons, ...): they live on the soundboard.
        let page_item = |id: &'static str, icon: &'static str, label: SharedString| {
            let board = board.clone();
            item(id, icon, label, false)
                .child(ui::icon("external-link", 14.).text_color(hex(C5)))
                .on_click(move |_, window, _| {
                    if let Some(board) = &board {
                        Self::open_site(board, window);
                    }
                })
        };
        let close = cx.listener(|c, _: &ClickEvent, _, cx| {
            c.panel.menu_open = false;
            cx.notify();
        });
        let grid = grid_view();
        let layout_button = |id: &'static str, icon: &'static str, on: bool, value: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(px(32.))
                .h(px(24.))
                .cursor_pointer()
                .when(on, |d| d.border_b_2().border_color(gpui::white()))
                .child(ui::icon(icon, 16.).text_color(if on { gpui::white() } else { hex(C5) }))
                .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                    crate::system::ext::store::set_pref(PREF_GRID, serde_json::json!(value));
                    let _ = c;
                    cx.notify();
                }))
        };
        let sheet = div()
            .id("blerp-menu-sheet")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .max_h_full()
            .flex()
            .flex_col()
            .bg(hex(C9))
            .rounded_b(px(8.))
            .shadow(vec![
                gpui::BoxShadow {
                    color: gpui::black().opacity(0.1),
                    offset: gpui::point(px(0.), px(10.)),
                    blur_radius: px(15.),
                    spread_radius: px(-3.),
                },
                gpui::BoxShadow {
                    color: gpui::black().opacity(0.1),
                    offset: gpui::point(px(0.), px(4.)),
                    blur_radius: px(6.),
                    spread_radius: px(-4.),
                },
            ])
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(44.))
                    .border_b_1()
                    .border_color(hex(C6).opacity(0.45))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::BOLD)
                            .child(t("blerp_menu")),
                    )
                    .child(
                        div()
                            .id("blerp-menu-close")
                            .absolute()
                            .right(px(8.))
                            .top(px(6.))
                            .size(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(white(0.1)))
                            .child(ui::icon("x", 20.).text_color(gpui::white()))
                            .on_click(close),
                    ),
            )
            .child(
                div()
                    .id("blerp-menu-items")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .p(px(8.))
                    .overflow_y_scroll()
                    .child(
                        item(
                            "blerp-menu-home",
                            "house",
                            t("blerp_home"),
                            matches!(screen, Screen::Home | Screen::Sound(_)),
                        )
                        .on_click(cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Home, cx))),
                    )
                    .child(page_item(
                        "blerp-menu-rankings",
                        "trophy",
                        t("blerp_rankings"),
                    ))
                    .child(page_item(
                        "blerp-menu-pass",
                        "award",
                        t("blerp_battle_pass"),
                    ))
                    .child(
                        item(
                            "blerp-menu-library",
                            "heart",
                            t("blerp_my_library"),
                            matches!(screen, Screen::Library),
                        )
                        .on_click(
                            cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Library, cx)),
                        ),
                    )
                    .child(page_item(
                        "blerp-menu-walkon",
                        "party-popper",
                        t("blerp_walk_on"),
                    ))
                    .child(page_item(
                        "blerp-menu-personalize",
                        "sparkles",
                        t("blerp_personalize"),
                    ))
                    .child(page_item("blerp-menu-media", "tv", t("blerp_media_share")))
                    .child(page_item(
                        "blerp-menu-suggest",
                        "thumbs-up",
                        t("blerp_suggestions"),
                    ))
                    // Blerp's own soundboard page instead of this panel, as a fallback.
                    .child({
                        let board = board.clone();
                        item(
                            "blerp-menu-webview",
                            "globe",
                            t("blerp_open_webview"),
                            false,
                        )
                        .child(ui::icon("external-link", 14.).text_color(hex(C5)))
                        .on_click(cx.listener(
                            move |c, _: &ClickEvent, window, cx| {
                                c.panel.menu_open = false;
                                if let Some(board) = &board {
                                    Self::open_site(board, window);
                                }
                                cx.emit(gpui::DismissEvent);
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(8.))
                    .pt(px(8.))
                    .pb(px(4.))
                    .border_t_1()
                    .border_color(hex(C6).opacity(0.45))
                    .child(
                        div()
                            .px(px(12.))
                            .pb(px(2.))
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(hex(C5))
                            .child(t("blerp_settings").to_uppercase()),
                    )
                    .child(volume_row)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .min_h(px(36.))
                            .px(px(12.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(hex(TEXT2))
                                    .child(t("blerp_layout")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .rounded(px(4.))
                                    .bg(white(0.06))
                                    .child(layout_button(
                                        "blerp-layout-grid",
                                        "layout-grid",
                                        grid,
                                        true,
                                    ))
                                    .child(layout_button(
                                        "blerp-layout-list",
                                        "list",
                                        !grid,
                                        false,
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(hex(C6).opacity(0.45))
                    .child(
                        secondary_button("blerp-create", Some("plus"), t("blerp_create"))
                            .w_full()
                            .on_click(|_, window, _| {
                                Self::open_site(&format!("{SITE}/create"), window)
                            }),
                    ),
            )
            .with_animation(
                ("blerp-menu-in", self.panel.menu_seq as usize),
                gpui::Animation::new(Duration::from_millis(300))
                    .with_easing(gpui::ease_out_quint()),
                |el, t| el.top(px((t - 1.) * 300.)),
            );
        div()
            .id("blerp-menu")
            .absolute()
            .inset_0()
            .on_key_down(cx.listener(|c, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    c.panel.menu_open = false;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("blerp-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(gpui::black().opacity(0.5))
                    .occlude()
                    .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                        c.panel.menu_open = false;
                        cx.notify();
                    })),
            )
            .child(sheet)
            .into_any_element()
    }

    /// The preview volume: a mute button whose slider shows on hover (as in the extension).
    fn volume_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let volume = self.volume_slider(cx);
        let level = preview_volume();
        let icon = if level <= 0. {
            "volume-x"
        } else if level < 0.5 {
            "volume-1"
        } else {
            "volume-2"
        };
        let show = self.panel.volume_hover;
        div()
            .id("blerp-volume")
            .flex()
            .items_center()
            .gap(px(12.))
            .min_h(px(36.))
            .px(px(12.))
            .on_hover(cx.listener(|c, on: &bool, _, cx| {
                c.panel.volume_hover = *on;
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hex(TEXT2))
                    .child(t("blerp_preview_volume")),
            )
            .when(show, |d| {
                d.child(
                    div()
                        .w(px(100.))
                        .child(gpui_component::slider::Slider::new(&volume)),
                )
            })
            .child(
                icon_button("blerp-mute", icon, 24.)
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(t("blerp_preview_volume"))
                            .build(window, cx)
                    })
                    .on_click(cx.listener(move |c, _: &ClickEvent, window, cx| {
                        let now = preview_volume();
                        let next = if now > 0. {
                            c.panel.unmuted = Some(now);
                            0.
                        } else {
                            c.panel.unmuted.take().unwrap_or(1.)
                        };
                        set_preview_volume(next);
                        if let Some(state) = c.panel.volume.clone() {
                            state.update(cx, |s, cx| s.set_value(next * 100., window, cx));
                        }
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// The menu's preview volume slider, made on first use.
    fn volume_slider(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Entity<gpui_component::slider::SliderState> {
        if let Some(s) = &self.panel.volume {
            return s.clone();
        }
        let state = cx.new(|_| {
            gpui_component::slider::SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value((preview_volume() * 100.).round())
        });
        let sub = cx.subscribe(
            &state,
            |c, _, event: &gpui_component::slider::SliderEvent, cx| {
                let gpui_component::slider::SliderEvent::Change(value) = event;
                set_preview_volume(value.end() / 100.);
                cx.notify();
                let _ = c;
            },
        );
        self.panel._subscriptions.push(sub);
        self.panel.volume = Some(state.clone());
        state
    }
}
