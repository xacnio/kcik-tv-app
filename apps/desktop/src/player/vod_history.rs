//! Where each past broadcast was left, so it resumes there (rules in kciktv-core's `vod_progress`). The last 50
//! are kept in `<config dir>/KCIKTV/vod_history.json`, written at most once a minute while playing and at once
//! when paused or left.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};

use kciktv_core::vod_progress as rules;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VodProgress {
    pub uuid: String,
    pub channel_slug: String,
    pub channel_name: String,
    pub title: String,
    pub thumbnail: String,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
    /// When it was last watched (ms since the epoch).
    pub updated_ms: i64,
}

impl VodProgress {
    /// 0-1 of the way through.
    pub fn fraction(&self) -> f32 {
        if self.duration > 0.0 {
            (self.position / self.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    fn unfinished(&self) -> bool {
        rules::resumable(self.position, self.duration)
    }

    /// The route that opens it (it resumes by itself).
    pub fn route(&self) -> crate::root::Route {
        crate::root::Route::Vod(crate::player::vod::VodTarget::Video {
            uuid: self.uuid.clone(),
            channel_slug: self.channel_slug.clone(),
        })
    }
}

static HISTORY: LazyLock<RwLock<Vec<VodProgress>>> = LazyLock::new(|| RwLock::new(read()));
/// The "Continue watching" row shows every entry ("See all") instead of one line.
static EXPANDED: AtomicBool = AtomicBool::new(false);

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("vod_history.json"))
}

fn read() -> Vec<VodProgress> {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(list: &[VodProgress]) {
    if let (Some(path), Ok(text)) = (path(), serde_json::to_string(list)) {
        if let Err(e) = std::fs::write(path, text) {
            log::warn!("watch progress not saved: {e}");
        }
    }
}

/// Past broadcasts started and not finished, the latest first.
pub fn continue_watching() -> Vec<VodProgress> {
    HISTORY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|p| p.unfinished())
        .cloned()
        .collect()
}

/// Where to resume `uuid`, if it was left part-way.
pub fn resume_at(uuid: &str) -> Option<f64> {
    let list = HISTORY.read().unwrap_or_else(|e| e.into_inner());
    list.iter()
        .find(|p| p.uuid.eq_ignore_ascii_case(uuid))
        .filter(|p| p.unfinished())
        .map(|p| p.position)
}

/// When the list was last written to the file, and whether it changed since.
static STORED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
static DIRTY: AtomicBool = AtomicBool::new(false);

/// Writes the list if it changed since it was last written (a paused or left video).
pub fn flush() {
    if DIRTY.swap(false, Ordering::Relaxed) {
        let snapshot = HISTORY.read().unwrap_or_else(|e| e.into_inner()).clone();
        save(&snapshot);
        *STORED.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
    }
}

/// Records `progress` in memory; writes the file now if `store_now` or a minute has passed, else on [`flush`].
pub fn record(mut progress: VodProgress, store_now: bool) {
    if progress.uuid.is_empty() {
        return;
    }
    progress.updated_ms = kciktv_core::format::now_ms();
    {
        let mut list = HISTORY.write().unwrap_or_else(|e| e.into_inner());
        list.retain(|p| !p.uuid.eq_ignore_ascii_case(&progress.uuid));
        list.insert(0, progress);
        list.truncate(rules::KEEP);
    }
    DIRTY.store(true, Ordering::Relaxed);
    let due = STORED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_none_or(|at| at.elapsed().as_secs() >= rules::STORE_EVERY_SECS);
    if store_now || due {
        flush();
    }
}

/// Forgets where `uuid` was left (it leaves the "Continue watching" row and starts over next time).
pub fn remove(uuid: &str) {
    let snapshot = {
        let mut list = HISTORY.write().unwrap_or_else(|e| e.into_inner());
        list.retain(|p| !p.uuid.eq_ignore_ascii_case(uuid));
        list.clone()
    };
    save(&snapshot);
}

/// Forgets every past broadcast's progress.
pub fn clear() {
    HISTORY.write().unwrap_or_else(|e| e.into_inner()).clear();
    EXPANDED.store(false, Ordering::Relaxed);
    save(&[]);
}

/// The "Continue watching" row: as many past broadcasts as fit, with progress; `None` when there is nothing to resume.
#[allow(dead_code)] // Not on any page for now; kept for later.
pub fn row(
    root: &gpui::WeakEntity<crate::root::Root>,
    window: &gpui::Window,
    cx: &mut gpui::App,
) -> Option<gpui::AnyElement> {
    use crate::system::i18n::{t, tf};
    use crate::{ui::theme, ui};
    use gpui::{FontWeight, div, prelude::*, px, relative};
    let list = continue_watching();
    if list.is_empty() {
        return None;
    }
    let columns = crate::ui::cards::columns(window, 240.);
    let total = list.len();
    let expanded = EXPANDED.load(Ordering::Relaxed) && total > columns;
    let items =
        list.into_iter()
            .take(if expanded { total } else { columns })
            .enumerate()
            .map(|(i, entry)| {
                let left = (entry.duration - entry.position).max(0.);
                let picture = crate::ui::cards::picture(&entry.thumbnail, 9. / 16., cx)
                    .child(
                        div()
                            .absolute()
                            .top_2()
                            .left_2()
                            .child(crate::ui::cards::over_pill(
                                Some("history"),
                                crate::player::player_view::clock(entry.position),
                            )),
                    )
                    .child(div().absolute().bottom(px(14.)).right_2().child(
                        crate::ui::cards::over_pill(
                            Some("clock"),
                            tf("player_time_left", &[&crate::player::player_view::clock(left)]),
                        ),
                    ))
                    // How far it got: a slim glass track along the foot of the picture.
                    .child(
                        div()
                            .absolute()
                            .left(px(8.))
                            .right(px(8.))
                            .bottom(px(6.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(theme::alpha(0x000000, 0.45))
                            .border_1()
                            .border_color(theme::ink(0.1))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(entry.fraction()))
                                    .rounded_full()
                                    .bg(theme::accent_fill()),
                            ),
                    )
                    // Hover: a light sheen and a green play disc in the middle.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(crate::ui::cards::PIC_R))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .opacity(0.)
                            .group_hover("continue-card", |s| {
                                s.opacity(1.)
                                    .border_color(theme::ink(0.22))
                                    .bg(theme::alpha(0x000000, 0.22))
                            })
                            .child(
                                div()
                                    .size(px(46.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(theme::accent_fill())
                                    .shadow(theme::accent_glow())
                                    .child(
                                        ui::icon("play", 20.)
                                            .text_color(theme::on_accent())
                                            .ml(px(2.)),
                                    ),
                            ),
                    );
                // Hover: an X at the top right that forgets the entry.
                let uuid = entry.uuid.clone();
                let picture = picture.child(
                    div()
                        .id(("continue-remove", i))
                        .absolute()
                        .top_2()
                        .right_2()
                        .size(px(26.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::scrim())
                        .border_1()
                        .border_color(theme::edge_strong())
                        .cursor_pointer()
                        .opacity(0.)
                        .group_hover("continue-card", |s| s.opacity(1.))
                        .hover(|s| s.bg(theme::danger()).border_color(theme::danger()))
                        .tooltip(|window, cx| {
                            gpui_component::tooltip::Tooltip::new(t("remove")).build(window, cx)
                        })
                        .child(ui::icon("x", 14.).text_color(theme::text()))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            remove(&uuid);
                            cx.refresh_windows();
                        }),
                );
                let root = root.clone();
                let route = entry.route();
                let title = if entry.title.is_empty() {
                    t("player_past_broadcast")
                } else {
                    entry.title.clone().into()
                };
                // Lines go straight in the card's column so they truncate to the card's width.
                theme::glass_card_r(crate::ui::cards::CARD_R)
                    .id(("continue", i))
                    .group("continue-card")
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .p(px(crate::ui::cards::CARD_PAD))
                    .pb(px(12.))
                    .cursor_pointer()
                    .hover(theme::lift)
                    .on_click(move |_, _, cx| crate::root::go(&root, route.clone(), cx))
                    .child(picture.mb(px(7.)))
                    .child(
                        div()
                            .px(px(6.))
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .group_hover("continue-card", |s| s.text_color(theme::accent()))
                            .child(title),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .text_sm()
                            .text_color(theme::muted())
                            .truncate()
                            .child(entry.channel_name.clone()),
                    )
                    .into_any_element()
            })
            .collect();
    let mut actions = div().flex().items_center().gap(px(theme::S2));
    if total > columns {
        let (icon, label) = if expanded {
            ("chevron-up", t("show_less"))
        } else {
            ("arrow-right", tf("see_all_count", &[&total]))
        };
        actions = actions.child(
            crate::ui::kit::button("continue-all", Some(icon), label).on_click(move |_, _, cx| {
                EXPANDED.store(!expanded, Ordering::Relaxed);
                cx.refresh_windows();
            }),
        );
    }
    actions = actions.child(crate::ui::kit::confirm(
        "continue-clear",
        crate::ui::kit::button("continue-clear-btn", Some("trash-2"), t("clear_all")),
        gpui::Corner::TopRight,
        t("continue_watching_clear_title"),
        Some(t("continue_watching_clear_message")),
        t("clear_all"),
        |_, cx| {
            clear();
            cx.refresh_windows();
        },
    ));
    Some(
        div()
            .w_full()
            .child(crate::ui::cards::section_row(
                "history",
                t("continue_watching"),
                Some(actions.into_any_element()),
            ))
            .child(crate::ui::cards::grid(columns, items))
            .into_any_element(),
    )
}
