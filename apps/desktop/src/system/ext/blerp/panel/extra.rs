//! Beyond the featured grid: My Library (filters, collections), the curated sections under the grid, favorites,
//! and the button rules a tile shows ("3/5", "Used up", "Ready in 0:12").

use super::*;
use api::{BlerpCollection, CuratedKind, CuratedQuery, LibraryFilter, LibraryQuery};

/// A curated section under the grid.
pub(super) struct Section {
    pub(super) kind: CuratedKind,
    pub(super) list: Vec<BlerpSound>,
    /// The page to ask for next (`None`: all shown).
    pub(super) next: Option<u32>,
    pub(super) loading: bool,
    pub(super) failed: bool,
    pub(super) open: bool,
    /// The sounds section's shuffle, kept for its pages.
    seed: u32,
}

/// Ms since the epoch (the cooldowns count from Blerp's timestamps).
pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl BlerpChannel {
    /// One page of My Library (`page` from 1 here; Blerp counts from 0).
    pub(super) fn load_library(&mut self, page: u32, generation: u64, cx: &mut Context<Self>) {
        let (Some(owner), Some(viewer)) = (
            self.owner(),
            self.info.as_ref().and_then(|i| i.viewer_id.clone()),
        ) else {
            self.panel.sounds = Sounds::Ready {
                list: Vec::new(),
                page,
                more: false,
                loading_more: false,
                more_failed: false,
            };
            cx.notify();
            return;
        };
        let search = self.panel.query.trim().to_string();
        let query = LibraryQuery {
            filter: self.panel.library_filter,
            owner_id: viewer,
            streamer_id: owner,
            profile_id: self.info.as_ref().and_then(|i| i.profile_id.clone()),
            page: page.saturating_sub(1),
            per_page: 0,
            search: (!search.is_empty()).then_some(search),
        };
        let cookies = session::session();
        let fetch =
            rt::spawn(async move { rt::api().blerp_library(&query, cookies.as_deref()).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |c, cx| {
                if c.panel.generation != generation {
                    return;
                }
                let result = result.map(|r| {
                    r.map(|got| {
                        if page == 1 {
                            c.panel.collections = got.collections;
                        } else {
                            c.panel.collections.extend(got.collections);
                        }
                        BlerpSoundPage {
                            sounds: got.sounds,
                            has_next_page: got.has_next_page,
                            current_page: None,
                        }
                    })
                });
                c.sounds_came(page, result, cx);
            });
        })
        .detach();
    }

    fn pick_filter(&mut self, filter: LibraryFilter, cx: &mut Context<Self>) {
        if self.panel.library_filter != filter {
            self.panel.library_filter = filter;
            self.panel.collections.clear();
            self.panel.scroll.set_offset(gpui::point(px(0.), px(0.)));
            self.load_sounds(1, cx);
        }
    }

    pub(super) fn library_chips(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = div()
            .id("blerp-library-chips")
            .flex()
            .flex_none()
            .gap(px(6.))
            .px(px(12.))
            .pb(px(8.))
            .pt(px(2.))
            .overflow_x_scroll();
        for (i, filter) in LibraryFilter::ALL.into_iter().enumerate() {
            let on = filter == self.panel.library_filter;
            let label = match filter {
                LibraryFilter::All => t("blerp_tab_all"),
                LibraryFilter::Favorites => t("blerp_favorites"),
                LibraryFilter::Creations => t("blerp_creations"),
                LibraryFilter::Collections => t("blerp_collections"),
                LibraryFilter::Videos => t("blerp_videos"),
                LibraryFilter::Voices => t("blerp_voices"),
            };
            chips = chips.child(
                div()
                    .id(("blerp-library-chip", i))
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(20.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(gpui::white()).text_color(gpui::black()))
                    .when(!on, |d| d.bg(hex(C8)).text_color(gpui::white()))
                    .child(label)
                    .on_click(
                        cx.listener(move |c, _: &ClickEvent, _, cx| c.pick_filter(filter, cx)),
                    ),
            );
        }
        chips.into_any_element()
    }

    /// The library's collections (a grid of three).
    pub(super) fn collections_grid(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.panel.collections.is_empty() {
            return None;
        }
        let collections: Vec<BlerpCollection> = self.panel.collections.clone();
        let mut grid = div().flex().flex_wrap().px(px(6.)).pt(px(4.));
        for (i, c) in collections.iter().enumerate() {
            let picture = c.image_url.as_deref().and_then(|u| self.picture(u, cx));
            grid = grid.child(
                div()
                    .id(("blerp-collection", i))
                    .w(gpui::relative(1. / 3.))
                    .p(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .w_full()
                            .h(px(84.))
                            .rounded(px(8.))
                            .overflow_hidden()
                            .bg(hex(C7))
                            .children(picture.map(|p| {
                                p.size_full().rounded(px(8.)).object_fit(ObjectFit::Cover)
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .line_clamp(2)
                            .child(c.title.clone()),
                    ),
            );
        }
        Some(grid.into_any_element())
    }

    /// The curated sections the extension shows now (after the featured grid ran out); rebuilt when the tab or
    /// search changes.
    pub(super) fn sync_sections(&mut self, cx: &mut Context<Self>) {
        let featured_done = matches!(
            self.panel.sounds,
            Sounds::Ready { more: false, .. }
                | Sounds::Ready {
                    more_failed: true,
                    ..
                }
        );
        let library = matches!(self.panel.screen, Screen::Library);
        let searching = !self.panel.query.trim().is_empty();
        let kinds: Vec<CuratedKind> = match &self.info {
            Some(info) if featured_done && !library && info.library_enabled => info
                .library_sections(&self.panel.tab, searching)
                .into_iter()
                // The sounds section has no search of its own here.
                .filter(|k| !(searching && *k == CuratedKind::Sounds))
                .collect(),
            _ => Vec::new(),
        };
        let have: Vec<CuratedKind> = self.panel.sections.iter().map(|s| s.kind).collect();
        if have != kinds {
            let seed = (now_ms() as u64 % 1_000_000) as u32;
            self.panel.sections = kinds
                .into_iter()
                .map(|kind| Section {
                    kind,
                    list: Vec::new(),
                    next: Some(kind.first_page()),
                    loading: false,
                    failed: false,
                    open: true,
                    seed,
                })
                .collect();
        }
        for i in 0..self.panel.sections.len() {
            let s = &self.panel.sections[i];
            if s.list.is_empty() && s.next.is_some() && !s.loading && !s.failed {
                self.load_section(i, cx);
            }
        }
    }

    /// The next page of the first open section with more (the grid's bottom reached).
    pub(super) fn more_sections(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self
            .panel
            .sections
            .iter()
            .position(|s| s.open && s.next.is_some() && !s.failed)
            && !self.panel.sections[i].loading
        {
            self.load_section(i, cx);
        }
    }

    fn load_section(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(owner) = self.owner() else { return };
        let Some(s) = self.panel.sections.get_mut(i) else {
            return;
        };
        let Some(page) = s.next else { return };
        s.loading = true;
        s.failed = false;
        let kind = s.kind;
        let search = self.panel.query.trim().to_string();
        let query = CuratedQuery {
            kind,
            streamer_id: owner,
            profile_id: self.info.as_ref().and_then(|i| i.profile_id.clone()),
            page,
            per_page: 0,
            search: (!search.is_empty()).then_some(search),
            seed: s.seed,
        };
        let generation = self.panel.generation;
        let cookies = session::session();
        let fetch =
            rt::spawn(async move { rt::api().blerp_curated(&query, cookies.as_deref()).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |c, cx| {
                if c.panel.generation != generation {
                    return;
                }
                let Some(s) = c.panel.sections.iter_mut().find(|s| s.kind == kind) else {
                    return;
                };
                s.loading = false;
                match result {
                    Some(Ok(got)) => {
                        let at = got.current_page.unwrap_or(page);
                        s.next = got.has_next_page.then_some(at + 1);
                        let have: HashSet<String> = s.list.iter().map(|x| x.id.clone()).collect();
                        s.list
                            .extend(got.sounds.into_iter().filter(|x| !have.contains(&x.id)));
                    }
                    Some(Err(e)) => {
                        log::warn!("Blerp {} section: {e}", kind.title());
                        s.failed = true;
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The sections under the grid: a header that folds it (and "Top"), its tiles.
    pub(super) fn sections_view(&self, grid: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let searching = !self.panel.query.trim().is_empty();
        let mut out = Vec::new();
        for (si, s) in self.panel.sections.iter().enumerate() {
            let kind = s.kind;
            let title = match kind {
                CuratedKind::Sounds => t("blerp_all_sounds"),
                CuratedKind::Tts => t("blerp_all_tts"),
                CuratedKind::Video => t("blerp_all_video"),
            };
            let title = if searching {
                tf("blerp_results", &[&title])
            } else {
                title
            };
            let open = s.open;
            out.push(
                div()
                    .flex()
                    .items_center()
                    .mx(px(8.))
                    .mt(px(8.))
                    .rounded(px(6.))
                    .bg(hex(C8))
                    .child(
                        div()
                            .id(("blerp-section", si))
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_h(px(32.))
                            .pl(px(8.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                                if let Some(s) = c.panel.sections.get_mut(si) {
                                    s.open = !s.open;
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .whitespace_nowrap()
                                    .child(title),
                            )
                            .child(ui::icon("chevron-right", 16.).text_color(hex(TEXT2)).when(
                                open,
                                |i| {
                                    i.with_transformation(gpui::Transformation::rotate(
                                        gpui::radians(std::f32::consts::FRAC_PI_2),
                                    ))
                                },
                            )),
                    )
                    .child(
                        div()
                            .id(("blerp-section-top", si))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .min_h(px(32.))
                            .px(px(8.))
                            .text_size(px(12.))
                            .text_color(hex(TEXT2))
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(ui::icon("arrow-up", 12.).text_color(hex(TEXT2)))
                            .child(t("blerp_top_short"))
                            .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                                c.panel.scroll.set_offset(gpui::point(px(0.), px(0.)));
                                c.panel.last_offset = 0.;
                                c.panel.chips_hidden = false;
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
            if !open {
                continue;
            }
            // Tile ids past the featured grid's.
            let base = 10_000 * (si + 1);
            if grid {
                let mut tiles = tile_grid();
                for (i, sound) in s.list.iter().enumerate() {
                    tiles = tiles.child(self.tile(base + i, sound, cx));
                }
                if s.list.is_empty() && s.loading {
                    for i in 0..6 {
                        tiles = tiles.child(skeleton_tile(base + i));
                    }
                }
                out.push(tiles.into_any_element());
            } else {
                out.push(
                    div()
                        .flex()
                        .flex_col()
                        .pt(px(4.))
                        .children(
                            s.list
                                .iter()
                                .enumerate()
                                .map(|(i, sound)| self.list_row(base + i, sound, true, cx)),
                        )
                        .into_any_element(),
                );
            }
            if s.loading && !s.list.is_empty() {
                out.push(
                    div()
                        .flex()
                        .justify_center()
                        .py(px(8.))
                        .child(ui::spinner(("blerp-section-more", si), 16.))
                        .into_any_element(),
                );
            }
            if s.failed {
                out.push(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .p(px(12.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(hex(C3))
                                .child(t("blerp_load_more_failed")),
                        )
                        .child(
                            div()
                                .id(("blerp-section-retry", si))
                                .px(px(14.))
                                .py(px(5.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(hex(SEAFOAM))
                                .text_color(hex(SEAFOAM))
                                .cursor_pointer()
                                .child(t("blerp_try_again"))
                                .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                                    c.load_section(si, cx)
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// Saves a sound to (or removes it from) the viewer's favorites: nothing is spent.
    pub(super) fn toggle_save(&mut self, sound: &BlerpSound, cx: &mut Context<Self>) {
        if !self.signed_in() {
            self.toast(ToastKind::Info, t("blerp_must_login"), cx);
            return;
        }
        let Some(cookies) = session::session() else {
            return;
        };
        if self.panel.saving.is_some() {
            return;
        }
        let bite = sound.asset_id.clone().unwrap_or_else(|| sound.id.clone());
        let id = sound.id.clone();
        let save = !sound.saved;
        self.panel.saving = Some(id.clone());
        let fetch =
            rt::spawn(async move { rt::api().blerp_save(&bite, save, Some(&cookies)).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |c, cx| {
                c.panel.saving = None;
                match result {
                    Some(Ok(got)) => c.set_saved(&id, got.saved, got.save_count),
                    Some(Err(e)) => {
                        log::warn!("Blerp favorite: {e}");
                        c.toast(ToastKind::Error, t("blerp_save_failed"), cx);
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The sound `id` is (not) a favorite now, wherever it is shown.
    fn set_saved(&mut self, id: &str, saved: bool, count: Option<i64>) {
        let apply = |s: &mut BlerpSound| {
            if s.id == id {
                s.saved = saved;
                if count.is_some() {
                    s.save_count = count;
                }
            }
        };
        if let Screen::Sound(s) = &mut self.panel.screen {
            apply(s);
        }
        if let Sounds::Ready { list, .. } = &mut self.panel.sounds {
            list.iter_mut().for_each(apply);
        }
        for section in &mut self.panel.sections {
            section.list.iter_mut().for_each(apply);
        }
    }

    /// The sound card's favorite toggle: the heart and how many saved it.
    pub(super) fn save_toggle(&self, sound: &BlerpSound, cx: &mut Context<Self>) -> AnyElement {
        let saved = sound.saved;
        let busy = self.panel.saving.as_deref() == Some(sound.id.as_str());
        let toggled = sound.clone();
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(hex(TEXT2))
            .children(sound.save_count.map(|n| tf("blerp_saves", &[&grouped(n)])))
            .child(
                div()
                    .id("blerp-save")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .opacity(if busy { 0.5 } else { 1. })
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(if saved {
                            t("blerp_remove_favorite")
                        } else {
                            t("blerp_add_favorite")
                        })
                        .build(window, cx)
                    })
                    .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        c.toggle_save(&toggled, cx)
                    }))
                    .child(ui::icon("heart", 18.).text_color(if saved {
                        hex(IBIS_RED)
                    } else {
                        hex(TEXT2)
                    })),
            )
            .into_any_element()
    }

    /// The rules over a tile's picture: used up or cooling down (a dark cover), the use count and who may press it.
    pub(super) fn rule_overlay(&self, sound: &BlerpSound) -> Option<AnyElement> {
        let rule = sound.rule.as_ref()?;
        let left = rule.ready_in_secs(now_ms());
        let cover = if rule.used_up() {
            Some(t("blerp_used_up"))
        } else if left > 0 {
            Some(tf("blerp_ready_in", &[&api::format_cooldown_left(left)]))
        } else {
            None
        };
        let mut out = div().absolute().inset_0().rounded(px(8.));
        if let Some(text) = cover {
            out = out.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(96.))
                    .rounded_t(px(8.))
                    .bg(gpui::black().opacity(0.6))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_center()
                    .child(text),
            );
        }
        let tag = |text: String| {
            div()
                .px(px(5.))
                .py(px(1.))
                .rounded(px(6.))
                .bg(gpui::black().opacity(0.7))
                .text_size(px(9.))
                .font_weight(FontWeight::BOLD)
                .child(text)
        };
        let mut tags = div()
            .absolute()
            .bottom(px(36.))
            .left(px(4.))
            .right(px(4.))
            .flex()
            .flex_wrap()
            .gap(px(2.));
        let mut any = false;
        if let Some(usage) = rule.usage().filter(|_| !rule.used_up()) {
            tags = tags.child(tag(usage));
            any = true;
        }
        if let Some(access) = rule.access_label() {
            tags = tags.child(tag(access));
            any = true;
        }
        if any {
            out = out.child(tags);
        }
        Some(out.into_any_element())
    }
}
