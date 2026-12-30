//! The rewards hub like kick.com/rewards-hub: tabs for cases and level, the inventory (`api/v2/rewards`
//! on Kick's card frames), and the drops and collection pages under the hub's head.

use crate::pages::browse::tabs;
use crate::pages::collectibles::CollectiblesPage;
use crate::pages::drops::DropsPage;
use crate::system::i18n::t;
use crate::account::rewards::{rarity_color, rarity_name};
use crate::root::{Root, Route, go};
use crate::{ui::cards, system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, IntoElement, ObjectFit, ParentElement,
    Render, ScrollHandle, SharedString, Styled, WeakEntity, Window, div, img, prelude::*, px,
};
use kciktv_core::api_events::InventoryReward;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HubTab {
    Overview,
    Inventory,
    Drops,
    Collection,
}

impl HubTab {
    pub fn of(route: &Route) -> Option<HubTab> {
        Some(match route {
            Route::Rewards => HubTab::Overview,
            Route::Inventory => HubTab::Inventory,
            Route::Drops => HubTab::Drops,
            Route::Collectibles => HubTab::Collection,
            _ => return None,
        })
    }

    fn route(self) -> Route {
        match self {
            HubTab::Overview => Route::Rewards,
            HubTab::Inventory => Route::Inventory,
            HubTab::Drops => Route::Drops,
            HubTab::Collection => Route::Collectibles,
        }
    }
}

const TABS: [(HubTab, &str, &str); 4] = [
    (HubTab::Overview, "hub_tab_overview", "trophy"),
    (HubTab::Inventory, "hub_tab_inventory", "package"),
    (HubTab::Drops, "drops_title", "gift"),
    (HubTab::Collection, "collectibles_title", "gem"),
];

/// The last inventory fetched (a few KB), shown at once on return and refetched past [`FRESH`].
struct Cached {
    epoch: u64,
    at: Instant,
    items: Vec<InventoryReward>,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
const FRESH: Duration = Duration::from_secs(120);

/// Kick's order of rarities and kinds.
const RARITIES: [&str; 6] = ["mythic", "legendary", "epic", "rare", "uncommon", "common"];
const KINDS: [&str; 6] = [
    "badge",
    "emote",
    "kicks",
    "redeemable_code",
    "streak_recharge",
    "skin",
];

fn rarity_rank(r: &str) -> usize {
    let r = r.to_ascii_lowercase();
    let r = if r == "mythical" {
        "mythic".to_string()
    } else {
        r
    };
    RARITIES
        .iter()
        .position(|x| *x == r)
        .unwrap_or(RARITIES.len())
}

fn kind_rank(k: &str) -> usize {
    KINDS.iter().position(|x| *x == k).unwrap_or(KINDS.len())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Rarity,
    Newest,
    Name,
}

impl Sort {
    const ALL: [Sort; 3] = [Sort::Rarity, Sort::Newest, Sort::Name];
    fn label(self) -> SharedString {
        t(match self {
            Sort::Rarity => "inventory_sort_rarity",
            Sort::Newest => "inventory_sort_newest",
            Sort::Name => "inventory_sort_name",
        })
    }
}

fn kind_name(kind: &str) -> SharedString {
    t(match kind {
        "badge" => "reward_type_badge",
        "emote" => "reward_type_emote",
        "kicks" => "reward_type_kicks",
        "redeemable_code" => "reward_type_code",
        "skin" => "reward_type_skin",
        "streak_recharge" => "reward_type_streak_recharge",
        _ => "collectibles_type_other",
    })
}

fn kinds_name(kind: &str) -> SharedString {
    t(match kind {
        "badge" => "reward_types_badge",
        "emote" => "reward_types_emote",
        "kicks" => "reward_type_kicks",
        "redeemable_code" => "reward_types_code",
        "skin" => "reward_types_skin",
        "streak_recharge" => "reward_types_streak_recharge",
        _ => "collectibles_type_other",
    })
}

fn source_name(source: &str) -> (&'static str, SharedString) {
    match source {
        "drops" => ("droplet", t("reward_source_drops")),
        "gamification_reward_chest" => ("package", t("reward_source_chest")),
        "daily_rewards" => ("calendar", t("reward_source_daily")),
        "seasonal_rewards" => ("sparkles", t("reward_source_seasonal")),
        _ => ("gift", t("reward_source_manual")),
    }
}

/// Asks Kick's image service for the drawn size: a mythic card frame is 750 KB full size, 15 KB at this one.
pub(crate) fn sized(url: &str, width: u32) -> String {
    let resizable = [
        "https://static.kick.com/",
        "https://ext.cdn.kick.com/",
        "https://content.kick.com/",
    ]
    .iter()
    .any(|h| url.starts_with(h));
    if resizable && !url.contains('?') {
        format!("{url}?width={width},format=webp,quality=70")
    } else {
        url.to_string()
    }
}

/// A picture, or a placeholder while it loads.
fn picture(url: &str, id: SharedString, cx: &mut gpui::App) -> AnyElement {
    match crate::ui::images::get(url, cx) {
        Some(image) => img(image)
            .size_full()
            .object_fit(ObjectFit::Contain)
            .id(id)
            .into_any_element(),
        None => ui::skeleton(id, gpui::relative(1.), gpui::relative(1.), 6.).into_any_element(),
    }
}

/// Kick's card frame, width : height.
const FRAME_RATIO: f32 = 1563. / 1178.;
pub(crate) const FRAME_W: f32 = 132.;

/// One reward on Kick's card frame for its rarity, laid out as kick.com does.
pub(crate) fn framed_card(r: &InventoryReward, cx: &mut gpui::App) -> gpui::Div {
    let (w, h) = (FRAME_W, FRAME_W * FRAME_RATIO);
    let rarity = r.rarity.to_ascii_lowercase();
    let rarity = if rarity == "mythical" {
        "mythic".to_string()
    } else {
        rarity
    };
    let frame_url = sized(
        &format!("https://static.kick.com/gamification/rewards/cards/{rarity}.png"),
        280,
    );
    let thumb = r
        .thumbnail_url
        .as_deref()
        .map(|u| sized(u, 200))
        .unwrap_or_default();
    let mut card = div().relative().flex_none().w(px(w)).h(px(h));
    if let Some(frame) = crate::ui::images::get(&frame_url, cx) {
        card = card.child(
            img(frame)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover),
        );
    } else {
        card = card.child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(10.))
                .bg(theme::alpha(0x000000, 0.3))
                .border_1()
                .border_color(rarity_color(&rarity)),
        );
    }
    let id = SharedString::from(format!("inv-{}", r.id));
    let emote = r.kind == "emote";
    if emote {
        // The shield: 88.3% of the card wide, centred 47.1% down; the emote 70% of it, centred 45% down it.
        let sw = w * 0.883;
        let sh = sw * 1024. / 1030.;
        let (sx, sy) = ((w - sw) / 2., h * 0.471 - sh / 2.);
        let mut shield = div()
            .absolute()
            .left(px(sx))
            .top(px(sy))
            .w(px(sw))
            .h(px(sh));
        if let Some(s) = crate::ui::images::get(
            &sized(
                &format!("https://static.kick.com/gamification/rewards/shields/{rarity}.png"),
                260,
            ),
            cx,
        ) {
            shield = shield.child(img(s).absolute().inset_0().size_full());
        }
        let ew = sw * 0.7;
        shield = shield.child(
            div()
                .absolute()
                .left(px((sw - ew) / 2.))
                .top(px(sh * 0.45 - ew / 2.))
                .size(px(ew))
                .child(picture(&thumb, id.clone(), cx)),
        );
        card = card.child(shield);
    } else {
        // Badges, skins and the rest: 46% of the card wide, centred 42% down.
        let pw = w * 0.46;
        card = card.child(
            div()
                .absolute()
                .left(px((w - pw) / 2.))
                .top(px(h * 0.42 - pw / 2.))
                .size(px(pw))
                .child(picture(&thumb, id.clone(), cx)),
        );
    }
    // The kind in the frame's top notch, the name in its bottom band (upper case, heavy, as on Kick).
    let label = |text: SharedString, center_y: f32, size: f32, max_w: f32| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(center_y - size))
            .h(px(size * 2.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .max_w(px(max_w))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(size))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(gpui::white())
                    .child(text),
            )
    };
    card.child(label(
        kind_name(&r.kind).to_uppercase().into(),
        h * 0.045,
        w * 0.042,
        w * 0.38,
    ))
    .child(label(
        r.display_label.to_uppercase().into(),
        h * 0.897,
        w * 0.056,
        w * if emote { 0.84 } else { 0.5 },
    ))
}

fn inventory_cell(r: &InventoryReward, cx: &mut gpui::App) -> AnyElement {
    let (icon, source) = source_name(&r.source);
    let tip: SharedString = if r.source_label.is_empty() {
        source.clone()
    } else {
        format!("{source} · {}", r.source_label).into()
    };
    let tint = rarity_color(&r.rarity);
    let rarity = rarity_name(&r.rarity);
    div()
        .id(SharedString::from(format!("inv-cell-{}", r.id)))
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .p(px(theme::S3))
        .rounded(px(theme::R_CARD))
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge())
        .hover(|s| {
            s.bg(theme::glass_fill_hover())
                .border_color(theme::edge_strong())
        })
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(format!("{tip}\n{rarity}")).build(window, cx)
        })
        .child(div().flex().justify_center().child(framed_card(r, cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .min_w_0()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::dim())
                        .child(ui::icon(icon, 12.).text_color(gpui::Rgba { a: 0.9, ..tint }))
                        .child(div().min_w_0().truncate().child(source)),
                )
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(div().min_w_0().truncate().child(r.display_label.clone())),
                ),
        )
        .into_any_element()
}

fn inventory_skeleton(columns: usize) -> AnyElement {
    let cell = |i: usize| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(theme::S2))
            .p(px(theme::S3))
            .rounded(px(theme::R_CARD))
            .bg(theme::glass_fill())
            .child(ui::skeleton(
                gpui::ElementId::NamedInteger("inv-sk".into(), i as u64),
                px(FRAME_W),
                px(FRAME_W * FRAME_RATIO),
                10.,
            ))
            .child(div().w_full().child(ui::skeleton(
                gpui::ElementId::NamedInteger("inv-sk-t".into(), i as u64),
                gpui::relative(0.6),
                px(12.),
                4.,
            )))
            .into_any_element()
    };
    cards::grid_lazy_keyed("inv-skeleton", columns, columns * 2, &mut |i| cell(i))
        .into_any_element()
}

pub struct RewardsHub {
    root: WeakEntity<Root>,
    tab: HubTab,
    drops: Option<Entity<DropsPage>>,
    collection: Option<Entity<CollectiblesPage>>,
    scroll: ScrollHandle,
    items: Vec<InventoryReward>,
    loading: bool,
    error: Option<String>,
    loaded: bool,
    epoch: u64,
    kind: Option<String>,
    sort: Sort,
}

impl RewardsHub {
    pub fn new(
        tab: HubTab,
        root: WeakEntity<Root>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut hub = RewardsHub {
            root,
            tab: HubTab::Overview,
            drops: None,
            collection: None,
            scroll: ScrollHandle::new(),
            items: Vec::new(),
            loading: false,
            error: None,
            loaded: false,
            epoch: session::epoch(),
            kind: None,
            sort: Sort::Rarity,
        };
        hub.set_tab(tab, window, cx);
        hub
    }

    /// A tab switch is a navigation, so Back returns to the previous tab.
    pub fn set_tab(&mut self, tab: HubTab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        let root = self.root.clone();
        match tab {
            HubTab::Overview | HubTab::Inventory => self.ensure_inventory(cx),
            HubTab::Drops if self.drops.is_none() => {
                self.drops = Some(cx.new(|cx| {
                    let mut page = DropsPage::new(root, window, cx);
                    page.embedded = true;
                    page
                }))
            }
            HubTab::Collection if self.collection.is_none() => {
                self.collection = Some(cx.new(|cx| {
                    let mut page = CollectiblesPage::new(root, window, cx);
                    page.embedded = true;
                    page
                }))
            }
            _ => {}
        }
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    /// The inventory from the cache, fetched when missing or stale.
    fn ensure_inventory(&mut self, cx: &mut Context<Self>) {
        if self.loaded && self.epoch == session::epoch() {
            return;
        }
        self.epoch = session::epoch();
        let fresh = match CACHE
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.epoch == self.epoch)
        {
            Some(cached) => {
                self.items = cached.items.clone();
                self.loaded = true;
                cached.at.elapsed() < FRESH
            }
            None => false,
        };
        if !fresh {
            self.load_inventory(cx);
        }
    }

    fn load_inventory(&mut self, cx: &mut Context<Self>) {
        if self.loading || !session::signed_in() {
            return;
        }
        self.loading = true;
        let epoch = self.epoch;
        let fetch = rt::spawn(async move { rt::api().reward_inventory().await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |hub, cx| {
                if hub.epoch != epoch {
                    return;
                }
                hub.loading = false;
                match result {
                    Some(Ok(items)) => {
                        hub.items = items;
                        hub.loaded = true;
                        hub.error = None;
                        *CACHE.lock().unwrap() = Some(Cached {
                            epoch,
                            at: Instant::now(),
                            items: hub.items.clone(),
                        });
                    }
                    Some(Err(e)) => hub.error = Some(e.to_string()),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sign_in_state(&self, text: SharedString) -> AnyElement {
        let root = self.root.clone();
        cards::state_panel(widgets::state(
            "lock",
            theme::muted(),
            text,
            None,
            Some(
                widgets::primary_button_icon("hub-sign-in", Some("log-in"), t("sign_in"))
                    .on_click(move |_, _, cx| go(&root, Route::Login, cx))
                    .into_any_element(),
            ),
        ))
        .into_any_element()
    }

    fn shown(&self) -> Vec<&InventoryReward> {
        let mut list: Vec<&InventoryReward> = self
            .items
            .iter()
            .filter(|r| self.kind.as_deref().is_none_or(|k| r.kind == k))
            .collect();
        match self.sort {
            Sort::Rarity => list.sort_by(|a, b| {
                (rarity_rank(&a.rarity), kind_rank(&a.kind))
                    .cmp(&(rarity_rank(&b.rarity), kind_rank(&b.kind)))
                    .then_with(|| b.obtained_at.cmp(&a.obtained_at))
            }),
            Sort::Newest => list.sort_by(|a, b| b.obtained_at.cmp(&a.obtained_at)),
            Sort::Name => list.sort_by_key(|r| r.display_label.to_lowercase()),
        }
        list
    }

    fn overview(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !session::signed_in() {
            return self.sign_in_state(t("hub_sign_in"));
        }
        let snap = crate::account::rewards::snapshot(cx);
        let mut body = div().flex().flex_col();
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::S4))
                .child(
                    div()
                        .w(px(420.))
                        .max_w_full()
                        .child(crate::account::account_menu::level_card(cx)),
                )
                .children(crate::account::streak::card(cx).map(|c| div().w(px(420.)).max_w_full().child(c))),
        );
        body = body.child(cards::section_row("package", t("hub_cases"), None));
        if snap.challenges.is_empty() {
            body = body.child(if snap.waiting {
                div()
                    .flex()
                    .gap(px(theme::S4))
                    .children((0..3).map(|i| {
                        ui::skeleton(
                            gpui::ElementId::NamedInteger("hub-case-sk".into(), i),
                            gpui::relative(0.33),
                            px(220.),
                            theme::R_CARD,
                        )
                    }))
                    .into_any_element()
            } else {
                match &snap.error {
                    Some(e) => widgets::notice(
                        "triangle-alert",
                        theme::warning(),
                        format!("{}: {e}", t("daily_reward_load_error")),
                    )
                    .into_any_element(),
                    None => {
                        widgets::state("calendar", theme::muted(), t("hub_no_cases"), None, None)
                            .into_any_element()
                    }
                }
            });
        } else {
            // Rows of cases, each card as tall as the tallest beside it.
            let columns = cards::columns(window, 340.).min(3).max(1);
            let mut rows = div().flex().flex_col().gap(px(theme::S4));
            for row in snap.challenges.chunks(columns) {
                let mut line = div().flex().gap(px(theme::S4));
                for c in row {
                    let claiming = snap.claiming.as_deref() == Some(c.id.as_str());
                    line = line.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(crate::account::rewards::case_card(c, claiming, cx)),
                    );
                }
                for _ in row.len()..columns {
                    line = line.child(div().flex_1().min_w_0());
                }
                rows = rows.child(line);
            }
            body = body.child(rows);
        }
        if let Some(e) = snap.claim_error {
            body = body.child(div().pt(px(theme::S3)).child(widgets::error_note(e)));
        }
        let mut recent: Vec<&InventoryReward> = self.items.iter().collect();
        recent.sort_by(|a, b| b.obtained_at.cmp(&a.obtained_at));
        let columns = cards::columns(window, 176.);
        let root = self.root.clone();
        let see_all = widgets::button_icon("hub-see-all", Some("arrow-right"), t("hub_see_all"))
            .on_click(move |_, _, cx| go(&root, Route::Inventory, cx))
            .into_any_element();
        body = body.child(cards::section_row(
            "sparkles",
            t("hub_recent"),
            Some(see_all),
        ));
        if recent.is_empty() {
            body = body.child(if self.loading || !self.loaded {
                inventory_skeleton(columns)
            } else {
                widgets::state("package", theme::muted(), t("inventory_empty"), None, None)
                    .into_any_element()
            });
        } else {
            let recent: Vec<InventoryReward> = recent.into_iter().take(columns).cloned().collect();
            body = body.child(cards::grid_lazy_keyed(
                "hub-recent",
                columns,
                recent.len(),
                &mut |i| inventory_cell(&recent[i], cx),
            ));
        }
        body.into_any_element()
    }

    fn inventory(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !session::signed_in() {
            return self.sign_in_state(t("inventory_sign_in"));
        }
        let columns = cards::columns(window, 176.);
        // The kinds present, in Kick's order, each with its count.
        let mut kinds: Vec<(String, usize)> = Vec::new();
        for r in &self.items {
            match kinds.iter_mut().find(|(k, _)| *k == r.kind) {
                Some((_, n)) => *n += 1,
                None => kinds.push((r.kind.clone(), 1)),
            }
        }
        kinds.sort_by_key(|(k, _)| kind_rank(k));
        let me = cx.entity().downgrade();
        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme::S2))
            .pb(px(theme::S4))
            .child(
                widgets::chip_icon(
                    "inv-all",
                    Some("layout-grid"),
                    format!("{} · {}", t("clip_filter_all"), self.items.len()),
                    self.kind.is_none(),
                )
                .on_click(cx.listener(|hub, _: &ClickEvent, _, cx| {
                    hub.kind = None;
                    cx.notify();
                })),
            );
        for (i, (kind, n)) in kinds.iter().enumerate() {
            let k = kind.clone();
            bar = bar.child(
                widgets::chip_icon(
                    ("inv-kind", i),
                    None,
                    format!("{} · {n}", kinds_name(kind)),
                    self.kind.as_deref() == Some(kind.as_str()),
                )
                .on_click(cx.listener(move |hub, _: &ClickEvent, _, cx| {
                    hub.kind = Some(k.clone());
                    cx.notify();
                })),
            );
        }
        let sort = crate::ui::filter_bar::choice_menu(
            "inv-sort",
            "sort-descending",
            self.sort,
            Sort::ALL.iter().map(|s| (*s, s.label())).collect(),
            move |s, _, cx| {
                let _ = me.update(cx, |hub, cx| {
                    hub.sort = s;
                    cx.notify();
                });
            },
        );
        let refresh: AnyElement = if self.loading {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .child(ui::spinner("inv-refresh-spin", 18.))
                .into_any_element()
        } else {
            widgets::icon_button("inv-refresh", "refresh-cw", t("refresh"))
                .on_click(cx.listener(|hub, _: &ClickEvent, _, cx| hub.load_inventory(cx)))
                .into_any_element()
        };
        bar = bar.child(div().flex_1()).child(sort).child(refresh);
        let mut body = div().flex().flex_col().child(bar);
        if let Some(e) = self.error.clone().filter(|_| self.items.is_empty()) {
            return body
                .child(cards::state_panel(crate::ui::kit::error(
                    "inv-retry",
                    t("inventory_load_failed"),
                    &e,
                    cx.listener(|hub, _: &ClickEvent, _, cx| hub.load_inventory(cx)),
                )))
                .into_any_element();
        }
        if self.items.is_empty() {
            return body
                .child(if self.loading || !self.loaded {
                    inventory_skeleton(columns)
                } else {
                    widgets::state("package", theme::muted(), t("inventory_empty"), None, None)
                        .into_any_element()
                })
                .into_any_element();
        }
        let shown: Vec<InventoryReward> = self.shown().into_iter().cloned().collect();
        let key = format!(
            "inv-{:?}-{}",
            self.kind,
            Sort::ALL.iter().position(|s| *s == self.sort).unwrap_or(0)
        );
        body = body.child(cards::grid_lazy_keyed(
            &key,
            columns,
            shown.len(),
            &mut |i| inventory_cell(&shown[i], cx),
        ));
        body.into_any_element()
    }
}

impl Render for RewardsHub {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.epoch != session::epoch() {
            self.items.clear();
            self.loaded = false;
            self.error = None;
            if matches!(self.tab, HubTab::Overview | HubTab::Inventory) {
                self.ensure_inventory(cx);
            }
        }
        if matches!(self.tab, HubTab::Overview | HubTab::Inventory) {
            crate::ui::backdrop::set_image(None, cx);
        }
        let root = self.root.clone();
        let strip = tabs(&TABS, self.tab, cx, move |_hub: &mut Self, tab, cx| {
            go(&root, tab.route(), cx)
        });
        let head = div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .pb(px(theme::S2))
            .child(crate::pages::settings::page_head(
                "trophy",
                t("hub_title"),
                Some(t("hub_hint")),
            ))
            .child(div().flex().child(strip));
        // Drops and the collection scroll on their own under a fixed title; the overview and inventory scroll
        // with the title like other pages.
        let fixed_head = |head: gpui::Div, body: AnyElement| {
            div()
                .flex()
                .flex_col()
                .size_full()
                .child(head.px(px(theme::S6 + 4.)).pt(px(theme::S6)))
                .child(div().flex_1().min_h_0().child(body))
                .into_any_element()
        };
        match self.tab {
            HubTab::Drops => fixed_head(
                head,
                self.drops
                    .clone()
                    .map(|p| p.into_any_element())
                    .unwrap_or_else(|| div().into_any_element()),
            ),
            HubTab::Collection => fixed_head(
                head,
                self.collection
                    .clone()
                    .map(|p| p.into_any_element())
                    .unwrap_or_else(|| div().into_any_element()),
            ),
            HubTab::Overview | HubTab::Inventory => {
                let content = if self.tab == HubTab::Overview {
                    self.overview(window, cx)
                } else {
                    self.inventory(window, cx)
                };
                let page = div()
                    .id(("hub-scroll", self.tab as usize))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(theme::S6 + 4.))
                    .pt(px(theme::S6))
                    .pb(px(theme::S8))
                    .child(head)
                    .child(div().pt(px(theme::S3)).child(content));
                crate::ui::kit::scroll_page(&self.scroll, page).into_any_element()
            }
        }
    }
}
