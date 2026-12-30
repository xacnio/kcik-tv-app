//! The header (menu, search, the streamer's tabs) and the soundboard: the featured grid or list and its states.

use super::*;
use gpui::StyledImage as _;

impl BlerpChannel {
    /// The header: menu, search and tabs (the sound screen: back, title, "More options"; the wallet: back, title).
    pub(super) fn header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if matches!(self.panel.screen, Screen::Wallet) {
            return div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(44.))
                .bg(hex(C9))
                .child(
                    div().absolute().left(px(6.)).top(px(9.)).child(
                        icon_button("blerp-wallet-back", "arrow-left", 22.).on_click(
                            cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Home, cx)),
                        ),
                    ),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("blerp_wallet_title")),
                )
                .into_any_element();
        }
        if let Screen::Sound(sound) = &self.panel.screen {
            let sound = sound.clone();
            return self.sound_header(&sound, cx);
        }
        let library = matches!(self.panel.screen, Screen::Library);
        let search = self.search_field(window, cx);
        if self.panel.search_library != library {
            self.panel.search_library = library;
            let placeholder = if library {
                t("blerp_search_library")
            } else {
                t("blerp_search_placeholder")
            };
            search.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
        }
        let has_query = !self.panel.query.trim().is_empty();
        let focused = self.panel.search_focused;
        // The library's header has a back button where the menu sits elsewhere.
        let lead = if library {
            icon_button("blerp-library-back", "arrow-left", 22.)
                .on_click(cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Home, cx)))
                .into_any_element()
        } else {
            icon_button("blerp-menu", "menu", 26.)
                .mr(px(5.))
                .mt(px(-2.))
                .tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new(t("blerp_menu")).build(window, cx)
                })
                .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                    c.panel.menu_open = true;
                    c.panel.menu_seq += 1;
                    // The menu stops a preview (as in the extension).
                    c.panel.preview = None;
                    cx.notify();
                }))
                .into_any_element()
        };
        let row = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .py(px(4.))
            .child(lead)
            .child(
                div()
                    .id("blerp-search")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(24.))
                    .pl(px(6.))
                    .pr(px(2.))
                    .rounded(px(24.))
                    .bg(hex(C8))
                    .border_1()
                    .border_color(if focused {
                        hex(NOT_BLACK)
                    } else {
                        gpui::transparent_black()
                    })
                    // Escape clears the search (as in the extension).
                    .on_key_down(cx.listener(|c, e: &gpui::KeyDownEvent, window, cx| {
                        if e.keystroke.key == "escape" && !c.panel.query.is_empty() {
                            if let Some(input) = c.panel.search.clone() {
                                input.update(cx, |s, cx| s.set_value("", window, cx));
                            }
                            cx.stop_propagation();
                        }
                    }))
                    .child(if library {
                        ui::icon("heart", 18.)
                            .text_color(gpui::white())
                            .opacity(0.5)
                            .into_any_element()
                    } else {
                        ui::icon("search", 18.)
                            .text_color(gpui::white())
                            .opacity(if focused { 1. } else { 0.7 })
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(hex(NOT_BLACK))
                            .child(
                                gpui_component::input::Input::new(&search)
                                    .appearance(false)
                                    .h(px(22.)),
                            ),
                    )
                    .when(has_query, |d| {
                        d.child(
                            div()
                                .id("blerp-search-clear")
                                .flex_none()
                                .size(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .opacity(0.7)
                                .hover(|s| s.opacity(1.))
                                .child(ui::icon("x", 18.).text_color(gpui::white()))
                                .on_click(cx.listener(|c, _: &ClickEvent, window, cx| {
                                    if let Some(input) = c.panel.search.clone() {
                                        input.update(cx, |s, cx| {
                                            s.set_value("", window, cx);
                                            s.focus(window, cx);
                                        });
                                    }
                                })),
                        )
                    }),
            )
            .child(
                icon_button("blerp-close", "x", 22.)
                    .ml(px(2.))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(gpui::DismissEvent))),
            );
        let mut head = div()
            .flex()
            .flex_none()
            .flex_col()
            .bg(hex(C9))
            .pb(px(1.))
            .child(row);
        if library {
            head = head.child(self.library_chips(cx));
        }
        let tabs = if library { Vec::new() } else { self.tabs() };
        if tabs.len() > 1 && !self.panel.chips_hidden {
            let current = if self.panel.tab.is_empty() {
                api::TAB_ALL.to_string()
            } else {
                self.panel.tab.clone()
            };
            let mut chips = div()
                .id("blerp-chips")
                .flex()
                .flex_none()
                .gap(px(2.))
                .px(px(8.))
                .pb(px(8.))
                .pt(px(2.))
                .overflow_x_scroll();
            for (i, (key, label)) in tabs.into_iter().enumerate() {
                let on = key == current;
                chips = chips.child(
                    div()
                        .id(("blerp-chip", i))
                        .flex_none()
                        .flex()
                        .items_center()
                        .h(px(20.))
                        .px(px(8.))
                        .mx(px(4.))
                        .rounded(px(8.))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .when(on, |d| d.bg(gpui::white()).text_color(gpui::black()))
                        .when(!on, |d| d.bg(hex(C8)).text_color(gpui::white()))
                        .child(label)
                        .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                            c.select_tab(key.clone(), cx)
                        })),
                );
            }
            head = head.child(chips);
        }
        head.into_any_element()
    }

    /// The soundboard: the grid (or list), more near the bottom, its states.
    pub(super) fn board(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let library = matches!(self.panel.screen, Screen::Library);
        let grid = grid_view();
        let scroll = self.panel.scroll.clone();
        let at = -f32::from(scroll.offset().y);
        // Scrolling down past 50 px hides the tab row; up brings it back.
        if (at - self.panel.last_offset).abs() > 2. {
            let hide = at > self.panel.last_offset && at > 50.;
            if hide != self.panel.chips_hidden {
                self.panel.chips_hidden = hide;
            }
            self.panel.last_offset = at;
        }
        // Near the bottom: the next page (the extension's infinite scroll, 120 px ahead).
        if let Sounds::Ready {
            more: true,
            loading_more: false,
            more_failed: false,
            page,
            ..
        } = &self.panel.sounds
        {
            let max = f32::from(scroll.max_offset().height);
            if max > 0. && at >= max - 120. {
                let next = *page + 1;
                self.load_sounds(next, cx);
            }
        }
        // The featured grid ran out: the curated sections under it (more of them near the bottom).
        self.sync_sections(cx);
        if !self.panel.sections.is_empty() {
            let max = f32::from(scroll.max_offset().height);
            if max > 0. && at >= max - 120. {
                self.more_sections(cx);
            }
        }
        let retry = |id: &'static str, more: bool, cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .p(px(12.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_center()
                        .text_color(hex(C3))
                        .child(if more {
                            t("blerp_load_more_failed")
                        } else {
                            t("blerp_load_failed")
                        }),
                )
                .child(
                    div()
                        .id(id)
                        .px(px(14.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(hex(SEAFOAM))
                        .text_color(hex(SEAFOAM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .hover(|s| s.bg(hex(SEAFOAM).opacity(0.08)))
                        .child(t("blerp_try_again"))
                        .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                            let page = match &c.panel.sounds {
                                Sounds::Ready { page, .. } if more => *page + 1,
                                _ => 1,
                            };
                            c.load_sounds(page, cx)
                        })),
                )
        };
        let content: AnyElement = match &self.panel.sounds {
            Sounds::Idle | Sounds::Loading => {
                if grid {
                    let mut tiles = tile_grid();
                    for i in 0..12 {
                        tiles = tiles.child(skeleton_tile(i));
                    }
                    tiles.into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .children((0..6).map(skeleton_row))
                        .into_any_element()
                }
            }
            Sounds::Failed => retry("blerp-retry", false, cx).into_any_element(),
            Sounds::Ready { list, .. }
                if list.is_empty() && !(library && !self.panel.collections.is_empty()) =>
            {
                if library {
                    self.library_empty()
                } else {
                    self.empty_card(cx)
                }
            }
            Sounds::Ready {
                list,
                loading_more,
                more_failed,
                more,
                ..
            } => {
                let (list, loading_more, more_failed, more) =
                    (list.clone(), *loading_more, *more_failed, *more);
                // One or two sounds and nothing more: wide cards (as in the extension).
                let wide = grid
                    && !library
                    && !more
                    && self.panel.tab.is_empty()
                    && self.panel.query.trim().is_empty()
                    && list.len() <= 2;
                let items: AnyElement = if grid && !wide {
                    let mut tiles = tile_grid();
                    for (i, sound) in list.iter().enumerate() {
                        tiles = tiles.child(self.tile(i, sound, cx));
                    }
                    tiles.into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .children(
                            list.iter()
                                .enumerate()
                                .map(|(i, sound)| self.list_row(i, sound, true, cx)),
                        )
                        .into_any_element()
                };
                div()
                    .flex()
                    .flex_col()
                    .child(items)
                    .when(loading_more, |d| {
                        d.child(
                            div()
                                .flex()
                                .justify_center()
                                .py(px(8.))
                                .child(ui::spinner("blerp-more", 16.)),
                        )
                    })
                    .when(more_failed, |d| {
                        d.child(retry("blerp-retry-more", true, cx))
                    })
                    .into_any_element()
            }
        };
        div()
            .id("blerp-board")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .on_scroll_wheel(cx.listener(|_, _: &gpui::ScrollWheelEvent, _, cx| cx.notify()))
            .children(library.then(|| self.collections_grid(cx)).flatten())
            .children((!library).then(|| self.community_wallet()).flatten())
            .child(div().pt(px(4.)).child(content))
            .children(self.sections_view(grid, cx))
            .child(div().h(px(24.)))
            .into_any_element()
    }

    /// The channel's community wallet over its Home when it takes gifts ("Send a Gift" spends money, so it's
    /// omitted).
    fn community_wallet(&self) -> Option<AnyElement> {
        let info = self.info.as_ref().filter(|i| i.gifting)?;
        let balance = grouped(info.wallet.unwrap_or(0));
        Some(
            div()
                .mx(px(14.))
                .mt(px(8.))
                .mb(px(4.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(4.))
                .min_h(px(46.))
                .rounded(px(8.))
                .bg(hex(C7))
                .border_1()
                .border_color(hex(C6).opacity(0.45))
                .child(ui::icon("landmark", 28.).text_color(gpui::white()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(gpui::white())
                                .child(t("blerp_community_wallet")),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(hex(TEXT2))
                                .child(tf("blerp_balance", &[&balance])),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Nothing found: the extension's card, with Create a Blerp and its ghost.
    fn empty_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let ghost = self.picture(GHOST_GIF, cx);
        div()
            .w(gpui::relative(0.92))
            .mx_auto()
            .my(px(4.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .py(px(12.))
            .rounded(px(12.))
            .bg(hex(C9))
            .child(
                div()
                    .px(px(12.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_center()
                    .text_color(hex(TEXT2))
                    .child(t("blerp_cant_find")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(4.))
                    .px(px(12.))
                    .text_size(px(12.))
                    .text_color(hex(TEXT2))
                    .child(
                        div()
                            .id("blerp-empty-create")
                            .underline()
                            .cursor_pointer()
                            .child(t("blerp_create"))
                            .on_click(|_, window, _| {
                                Self::open_site(&format!("{SITE}/create"), window)
                            }),
                    )
                    .child(t("blerp_get_rated")),
            )
            .children(ghost.map(|g| {
                g.w(px(40.))
                    .h(px(40.))
                    .m(px(4.))
                    .object_fit(ObjectFit::Contain)
            }))
            .into_any_element()
    }

    fn library_empty(&self) -> AnyElement {
        let searching = !self.panel.query.trim().is_empty();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .pt(px(24.))
            .px(px(16.))
            .child(
                div()
                    .max_w(gpui::relative(0.8))
                    .text_size(px(16.))
                    .text_center()
                    .text_color(hex(TEXT2))
                    .child(if searching {
                        t("blerp_no_favorites_found")
                    } else {
                        t("blerp_no_favorites")
                    }),
            )
            .when(!searching, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_center()
                        .text_color(hex(TEXT2))
                        .child(t("blerp_favorite_hint")),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(4.))
                    .pt(px(6.))
                    .text_size(px(12.))
                    .text_color(hex(TEXT2))
                    .child(t("blerp_or"))
                    .child(
                        div()
                            .id("blerp-library-create")
                            .text_color(hex(0x27AAFF))
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(t("blerp_create"))
                            .on_click(|_, window, _| {
                                Self::open_site(&format!("{SITE}/create"), window)
                            }),
                    )
                    .child(tf("blerp_suggest_to", &[&self.streamer_name()])),
            )
            .into_any_element()
    }

    /// The tile's picture, or a pulse while it loads (the band behind it is the extension's).
    fn tile_picture(
        &self,
        ix: usize,
        sound: &BlerpSound,
        size: (f32, f32),
        radius: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match sound.image_url.as_deref().and_then(|u| self.picture(u, cx)) {
            Some(picture) => picture
                .w(px(size.0))
                .h(px(size.1))
                .rounded(px(radius))
                .object_fit(ObjectFit::Cover)
                .grayscale(!sound.can_play)
                .into_any_element(),
            None => {
                pulse(
                    ("blerp-picture-wait", ix),
                    div().w(px(size.0)).h(px(size.1)).rounded(px(radius)).bg(
                        gpui::linear_gradient(
                            135.,
                            gpui::linear_color_stop(hex(C8), 0.),
                            gpui::linear_color_stop(hex(C10), 1.),
                        ),
                    ),
                )
                .into_any_element()
            }
        }
    }

    /// The preview over a picture: a big play mark with a shadow, Retry when it failed.
    fn preview_button(
        &self,
        ix: usize,
        sound: &BlerpSound,
        size: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let previewing = self
            .panel
            .preview
            .as_ref()
            .is_some_and(|(id, _)| id == &sound.id);
        let loading = self
            .panel
            .preview
            .as_ref()
            .is_some_and(|(id, p)| id == &sound.id && p.is_none());
        let failed = self.panel.preview_failed.as_deref() == Some(sound.id.as_str());
        let icon = if previewing {
            "pause-solid"
        } else {
            "play-solid"
        };
        let group: SharedString = format!("blerp-preview-{ix}").into();
        let preview_sound = sound.clone();
        div()
            .id(("blerp-preview", ix))
            .group(group.clone())
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .size(px(size * 1.3))
            .cursor_pointer()
            .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                c.toggle_preview(&preview_sound, cx)
            }))
            .child(if loading {
                ui::spinner(("blerp-preview-wait", ix), size * 0.5).into_any_element()
            } else {
                // The mark over a darker copy of itself (the extension's drop shadow).
                div()
                    .relative()
                    .size(px(size))
                    .child(
                        ui::icon(icon, size)
                            .absolute()
                            .top(px(1.))
                            .left(px(1.))
                            .text_color(gpui::black().opacity(0.35)),
                    )
                    .child(
                        ui::icon(icon, size)
                            .absolute()
                            .top_0()
                            .left_0()
                            .text_color(white(0.82))
                            .group_hover(group, |s| s.text_color(gpui::white())),
                    )
                    .into_any_element()
            })
            .when(failed, |d| {
                d.child(
                    div()
                        .mt(px(2.))
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(gpui::black())
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .child(t("blerp_retry")),
                )
            })
            .into_any_element()
    }

    /// One sound as the extension's tile (picture, title, price, preview); a click opens its screen.
    pub(super) fn tile(&self, ix: usize, sound: &BlerpSound, cx: &mut Context<Self>) -> AnyElement {
        let picked = sound.clone();
        let mut tile = div()
            .id(("blerp-tile", ix))
            .relative()
            .flex_none()
            .w(px(TILE_W))
            .h(px(TILE_H))
            .rounded(px(8.))
            .border_1()
            .border_color(gpui::transparent_black())
            .bg(hex(C7))
            .cursor_pointer()
            // Lifted and lit on hover (the extension's hover).
            .hover(|s| {
                s.border_color(white(0.4))
                    .mt(px(-2.))
                    .mb(px(2.))
                    .shadow(vec![gpui::BoxShadow {
                        color: white(0.22),
                        offset: gpui::point(px(0.), px(0.)),
                        blur_radius: px(8.),
                        spread_radius: px(0.),
                    }])
            })
            .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| c.open_sound(&picked, cx)))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(96.))
                    .rounded_t(px(8.))
                    .bg(hex(C10)),
            )
            .child(div().absolute().top_0().left_0().child(self.tile_picture(
                ix,
                sound,
                (TILE_W - 2., TILE_H - 2.),
                8.,
                cx,
            )))
            // The title over a dark fade at its foot.
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .pt(px(12.))
                    .px(px(6.))
                    .pb(px(4.))
                    .rounded_b(px(8.))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(gpui::transparent_black(), 0.),
                        gpui::linear_color_stop(gpui::black().opacity(0.85), 1.),
                    ))
                    .text_size(px(11.))
                    .line_height(px(13.75))
                    .text_center()
                    .line_clamp(2)
                    .child(sound.title.clone()),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(96.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.preview_button(ix, sound, 40., cx)),
            );
        if let Some(rules) = self.rule_overlay(sound) {
            tile = tile.child(rules);
        }
        // A favorite has its heart in the corner.
        if sound.saved {
            tile = tile.child(
                div()
                    .absolute()
                    .top(px(28.))
                    .right(px(2.))
                    .id(("blerp-favorited", ix))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(t("blerp_favorited"))
                            .build(window, cx)
                    })
                    .child(ui::icon("heart", 18.).text_color(hex(IBIS_RED))),
            );
        }
        if let Some(badge) = self.badge_or_label(ix, sound, cx) {
            tile = tile.child(
                div()
                    .absolute()
                    .top(px(4.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(badge),
            );
        }
        tile.into_any_element()
    }

    /// One sound as the extension's list row: picture with preview, title, kind and length.
    pub(super) fn list_row(
        &self,
        ix: usize,
        sound: &BlerpSound,
        open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (kind_icon, kind_label) = match sound.kind {
            BlerpKind::Sound => ("volume-2", t("blerp_purpose_sound")),
            BlerpKind::Tts => ("mic", SharedString::from("TTS")),
            BlerpKind::Video => ("video", t("blerp_purpose_video")),
            BlerpKind::Other => ("sparkles", t("blerp_tab_other")),
        };
        let mut row = div()
            .id(("blerp-row", ix))
            .relative()
            .flex()
            .gap(px(10.))
            .mx(px(8.))
            .my(px(4.))
            .p(px(6.))
            .rounded(px(8.))
            .bg(hex(C7))
            .child(
                div()
                    .relative()
                    .size(px(78.))
                    .flex_none()
                    .rounded(px(8.))
                    .bg(hex(C10))
                    .child(self.tile_picture(ix, sound, (78., 78.), 8., cx))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.preview_button(ix, sound, 30., cx)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pt(px(2.))
                    .child(
                        div()
                            .px(px(4.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(18.))
                            .line_clamp(2)
                            .child(sound.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .px(px(4.))
                            .text_size(px(12.))
                            .text_color(hex(TEXT2))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(3.))
                                    .child(ui::icon(kind_icon, 13.).text_color(hex(TEXT2)))
                                    .child(kind_label),
                            )
                            .children(sound.duration_ms.filter(|ms| *ms > 0).map(|ms| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(3.))
                                    .child(ui::icon("timer", 13.).text_color(hex(TEXT2)))
                                    .child(format!("{}s", (ms as f64 / 1000.).round() as u64))
                            })),
                    )
                    .when(!open, |d| {
                        d.child(div().px(px(4.)).child(self.save_toggle(sound, cx)))
                    }),
            );
        if let Some(badge) = self.badge_or_label(ix, sound, cx) {
            row = row.child(div().absolute().top(px(2.)).left(px(10.)).child(badge));
        }
        if open {
            let picked = sound.clone();
            row = row
                .cursor_pointer()
                .hover(|s| s.bg(hex(C8)))
                .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| c.open_sound(&picked, cx)));
        }
        row.into_any_element()
    }

    /// Opens a sound's screen (from the grid, the list or the library).
    fn open_sound(&mut self, sound: &BlerpSound, cx: &mut Context<Self>) {
        if !matches!(self.panel.screen, Screen::Sound(_)) {
            self.panel.back = self.panel.screen.clone();
        }
        self.panel.preview = None;
        self.panel.shake = None;
        self.go(Screen::Sound(sound.clone()), cx);
    }

    /// The price on a tile's top edge, or why it can't be played ("NOT PLAYABLE").
    fn badge_or_label(
        &self,
        ix: usize,
        sound: &BlerpSound,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !sound.can_play {
            return Some(
                div()
                    .flex()
                    .items_center()
                    .h(px(20.))
                    .px(px(8.))
                    .rounded(px(14.))
                    .bg(hex(C7))
                    .text_size(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui::white())
                    .child(t("blerp_not_playable"))
                    .into_any_element(),
            );
        }
        self.price_badge(ix, sound, cx)
    }

    /// The price as the extension draws it: Beets left, points right, only the chosen currency's number shown.
    /// Hover shows a part's number; a click picks that currency (and still opens the sound, as there).
    fn price_badge(
        &self,
        ix: usize,
        sound: &BlerpSound,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let points_off = self.info.as_ref().is_some_and(|i| i.points_disabled);
        let points = sound.points_cost.filter(|_| !points_off);
        let beets = sound.beets_cost;
        if points.is_none() && beets.is_none() {
            return None;
        }
        let hover = self
            .panel
            .badge_hover
            .filter(|(i, _)| *i == ix)
            .map(|(_, c)| c);
        let points_active = match hover {
            Some(Currency::Beets) => beets.is_none(),
            Some(Currency::Points) => true,
            None => self.panel.currency == Currency::Points || beets.is_none(),
        } && points.is_some();
        let mut segment =
            |id: &'static str, which: Currency, icon: &str, text: Option<String>, active: bool| {
                let long = text.as_ref().is_some_and(|t| t.trim().len() >= 7);
                let mut seg = div()
                    .id((id, ix))
                    .flex()
                    .items_center()
                    .h(px(20.))
                    .cursor_pointer()
                    .on_hover(cx.listener(move |c, on: &bool, _, cx| {
                        let now = if *on { Some((ix, which)) } else { None };
                        if *on
                            || c.panel
                                .badge_hover
                                .is_some_and(|(i, w)| i == ix && w == which)
                        {
                            c.panel.badge_hover = now;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                        c.panel.currency = which;
                        cx.notify();
                    }));
                if active {
                    seg = seg
                        .flex_1()
                        .justify_center()
                        .map(|d| match (which, long) {
                            (_, true) => d.px(px(2.)),
                            (Currency::Beets, false) => d.px(px(4.)),
                            (Currency::Points, false) => d.pl(px(3.)).pr(px(6.)),
                        })
                        .child(mark(icon, 14., cx))
                        .child(
                            div()
                                .text_size(px(if long { 10. } else { 11. }))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(gpui::white())
                                .child(text.unwrap_or_default()),
                        );
                } else {
                    seg = seg
                        .flex_none()
                        .w(px(20.))
                        .justify_center()
                        .bg(white(0.12))
                        .child(mark(icon, 14., cx));
                }
                seg
            };
        // Beets as en-US writes them ("1,000", after a space); points as they are.
        let beets_text = beets.map(|b| format!(" {}", grouped(b)));
        let points_text = points.map(|p| p.to_string());
        let single = points.is_none() || beets.is_none();
        let mut badge = div()
            .id(("blerp-badge", ix))
            .flex()
            .items_center()
            .min_w(px(if single { 44. } else { 60. }))
            .h(px(20.))
            .rounded(px(14.))
            .overflow_hidden()
            .bg(hex(C9).opacity(0.94));
        if beets.is_some() {
            badge = badge.child(segment(
                "blerp-badge-beets",
                Currency::Beets,
                BEET_ICON,
                beets_text,
                !points_active || single,
            ));
        }
        if points.is_some() {
            badge = badge.child(segment(
                "blerp-badge-points",
                Currency::Points,
                POINTS_ICON,
                points_text,
                points_active || single,
            ));
        }
        Some(badge.into_any_element())
    }
}
