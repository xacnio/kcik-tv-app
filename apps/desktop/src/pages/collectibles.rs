//! Collectibles: every card of Kick's daily reward, owned ones lit up, grouped by rarity, type or
//! unlocked state (owned and rarest first), like the Android app's `CollectiblesManager`.

use crate::system::i18n::t;
use crate::account::rewards::{rarity_color, rarity_name};
use crate::root::{Root, Route, go};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ObjectFit, ParentElement, Render,
    SharedString, Styled, WeakEntity, Window, div, img, prelude::*, px, relative,
};
use kciktv_core::api_gamification::CollectibleCard;

/// Rarest first, as Kick orders its own inventory.
const RARITY_ORDER: [&str; 6] = ["mythic", "legendary", "epic", "rare", "uncommon", "common"];

/// How the cards are grouped (Android's `SortMode`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortMode {
    Rarity,
    Type,
    Unlocked,
}

impl SortMode {
    const ALL: [SortMode; 3] = [SortMode::Rarity, SortMode::Type, SortMode::Unlocked];

    fn label(self) -> SharedString {
        t(match self {
            SortMode::Rarity => "collectibles_sort_rarity",
            SortMode::Type => "collectibles_sort_type",
            SortMode::Unlocked => "collectibles_sort_unlocked",
        })
    }
}

fn rarity_rank(c: &CollectibleCard) -> usize {
    let rarity = c.rarity.as_deref().unwrap_or_default().to_ascii_lowercase();
    let rarity = if rarity == "mythical" {
        "mythic".to_string()
    } else {
        rarity
    };
    RARITY_ORDER
        .iter()
        .position(|r| *r == rarity)
        .unwrap_or(RARITY_ORDER.len())
}

/// A group's heading tint and title, and its cards (owned first, then rarest).
struct Group<'a> {
    title: SharedString,
    icon: &'static str,
    tint: gpui::Rgba,
    cards: Vec<&'a CollectibleCard>,
}

/// The cards in titled groups for `mode`, empty groups left out.
fn groups<'a>(cards: &[&'a CollectibleCard], mode: SortMode) -> Vec<Group<'a>> {
    let group = |title: SharedString,
                 icon: &'static str,
                 tint: gpui::Rgba,
                 keep: &dyn Fn(&CollectibleCard) -> bool| {
        let mut list: Vec<&'a CollectibleCard> =
            cards.iter().copied().filter(|c| keep(c)).collect();
        list.sort_by_key(|c| (!c.owned, rarity_rank(c)));
        (!list.is_empty()).then_some(Group {
            title,
            icon,
            tint,
            cards: list,
        })
    };
    let kind = |c: &CollectibleCard| c.kind.as_deref().unwrap_or_default().to_ascii_lowercase();
    match mode {
        SortMode::Rarity => {
            let mut out: Vec<Group<'a>> = RARITY_ORDER
                .iter()
                .filter_map(|r| {
                    group(rarity_name(r), "gem", rarity_color(r), &|c| {
                        rarity_rank(c) == rarity_rank_of(r)
                    })
                })
                .collect();
            out.extend(group(
                t("collectibles_type_other"),
                "gem",
                theme::muted(),
                &|c| rarity_rank(c) == RARITY_ORDER.len(),
            ));
            out
        }
        SortMode::Type => {
            let mut out: Vec<Group<'a>> = Vec::new();
            out.extend(group(
                t("collectibles_type_emote"),
                "smile",
                theme::accent(),
                &|c| kind(c) == "emote",
            ));
            out.extend(group(
                t("collectibles_type_badge"),
                "award",
                theme::accent(),
                &|c| kind(c) == "badge",
            ));
            out.extend(group(
                t("collectibles_type_other"),
                "gem",
                theme::muted(),
                &|c| !matches!(kind(c).as_str(), "emote" | "badge"),
            ));
            out
        }
        SortMode::Unlocked => [
            group(
                t("collectibles_group_unlocked"),
                "lock-open",
                theme::accent(),
                &|c| c.owned,
            ),
            group(
                t("collectibles_group_locked"),
                "lock",
                theme::muted(),
                &|c| !c.owned,
            ),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

fn rarity_rank_of(rarity: &str) -> usize {
    RARITY_ORDER
        .iter()
        .position(|r| *r == rarity)
        .unwrap_or(RARITY_ORDER.len())
}

/// A group's heading: icon or colour, title and unlocked count.
fn group_header(g: &Group, rarity_dot: bool) -> gpui::Div {
    let owned = g.cards.iter().filter(|c| c.owned).count();
    div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .pt(px(theme::S4))
        .pb(px(theme::S1))
        .child(if rarity_dot {
            div()
                .size(px(10.))
                .rounded_full()
                .bg(g.tint)
                .into_any_element()
        } else {
            ui::icon(g.icon, 16.).text_color(g.tint).into_any_element()
        })
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(g.title.clone()),
        )
        .child(
            div()
                .text_xs()
                .font_family(theme::FONT_MONO)
                .text_color(theme::dim())
                .child(format!("{owned}/{}", g.cards.len())),
        )
        .child(div().flex_1().h(px(1.)).ml(px(theme::S2)).bg(theme::edge()))
}

pub struct CollectiblesPage {
    root: WeakEntity<Root>,
    cards: Vec<CollectibleCard>,
    loading: bool,
    error: Option<String>,
    owned_only: bool,
    sort: SortMode,
    epoch: u64,
    /// Bumped per finished load; keys the grid's fade-in (0 = nothing loaded yet).
    generation: u64,
    /// Shown as a rewards hub tab: no title of its own.
    pub embedded: bool,
}

impl CollectiblesPage {
    pub fn new(root: WeakEntity<Root>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = CollectiblesPage {
            root,
            cards: Vec::new(),
            loading: false,
            error: None,
            owned_only: false,
            sort: SortMode::Rarity,
            epoch: session::epoch(),
            generation: 0,
            embedded: false,
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.epoch = session::epoch();
        if self.loading || !session::signed_in() {
            return;
        }
        self.loading = true;
        let epoch = self.epoch;
        let fetch = rt::spawn(async move { rt::api().collectibles().await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                if page.epoch != epoch {
                    return;
                }
                page.loading = false;
                page.generation += 1;
                match result {
                    Some(Ok(cards)) => {
                        page.cards = cards;
                        page.error = None;
                    }
                    Some(Err(e)) => {
                        page.error = Some(format!("{}: {e}", t("collectibles_load_error")))
                    }
                    None => page.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

const CARD_W: f32 = 156.;
const CARD_H: f32 = 218.;

fn card(c: &CollectibleCard, cx: &mut gpui::App) -> AnyElement {
    let rarity = c.rarity.clone().unwrap_or_default();
    let tint = rarity_color(&rarity);
    let id = SharedString::from(format!("collectible-{}", c.id));
    let mut picture = div()
        .relative()
        .w(px(CARD_W))
        .h(px(CARD_H))
        .rounded(px(theme::R_CARD + 2.))
        .overflow_hidden()
        .bg(theme::alpha(0x000000, 0.22))
        .border_2()
        .border_color(if c.owned {
            gpui::Rgba { a: 0.6, ..tint }.into()
        } else {
            theme::edge()
        })
        .when(c.owned, |d| {
            d.shadow(vec![gpui::BoxShadow {
                color: gpui::Rgba { a: 0.28, ..tint }.into(),
                offset: gpui::point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(-8.),
            }])
        });
    // Decoded at the drawn size: full size, a few hundred of them stalled the page.
    match c
        .card_url
        .as_deref()
        .map(|u| crate::pages::rewards_hub::sized(u, 320))
    {
        Some(u) => match crate::ui::images::get(&u, cx) {
            Some(image) => {
                picture = picture.child(
                    img(image)
                        .size_full()
                        .rounded(px(theme::R_CARD))
                        .object_fit(ObjectFit::Cover)
                        .when(!c.owned, |i| i.opacity(0.22).grayscale(true)),
                )
            }
            None => {
                picture = picture.child(ui::skeleton(
                    SharedString::from(format!("{id}-sk")),
                    relative(1.),
                    relative(1.),
                    theme::R_CARD,
                ))
            }
        },
        None => {}
    }
    if !c.owned {
        picture = picture.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .h(px(26.))
                        .px(px(10.))
                        .rounded_full()
                        .bg(theme::scrim())
                        .border_1()
                        .border_color(theme::edge_strong())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::muted())
                        .child(ui::icon("lock", 12.).text_color(theme::muted()))
                        .child(t("collectibles_locked")),
                ),
        );
    }
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .p(px(6.))
        .rounded(px(theme::R_PANEL))
        .border_1()
        .border_color(gpui::transparent_black())
        .hover(|s| s.bg(theme::glass_fill_hover()).border_color(theme::edge()))
        .child(picture)
        .when(!rarity.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(2.))
                    .child(div().size(px(8.)).rounded_full().bg(tint))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if c.owned { tint } else { theme::dim() })
                            .child(rarity_name(&rarity)),
                    ),
            )
        })
        .into_any_element()
}

fn skeleton_grid() -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(theme::S3))
        .children((0..12).map(|i| {
            div()
                .flex()
                .flex_col()
                .gap(px(theme::S2))
                .p(px(6.))
                .child(ui::skeleton(
                    gpui::ElementId::NamedInteger("coll-sk".into(), i),
                    px(CARD_W),
                    px(CARD_H),
                    theme::R_CARD + 2.,
                ))
                .child(ui::skeleton(
                    gpui::ElementId::NamedInteger("coll-sk-t".into(), i),
                    px(70.),
                    px(12.),
                    4.,
                ))
        }))
}

impl Render for CollectiblesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.epoch != session::epoch() {
            self.cards.clear();
            self.error = None;
            self.loading = false;
            self.generation += 1;
            self.load(cx);
        }
        let signed_in = session::signed_in();
        let refresh: Option<AnyElement> = signed_in.then(|| {
            if self.loading {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .child(ui::spinner("coll-refresh-spin", 18.))
                    .into_any_element()
            } else {
                widgets::icon_button("collectibles-refresh", "refresh-cw", t("refresh"))
                    .on_click(cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)))
                    .into_any_element()
            }
        });
        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .p(px(theme::S6 + 4.))
            .when(self.embedded, |d| d.pt(px(theme::S3)));
        // In the hub the refresh sits at the end of the filters row instead.
        let mut refresh = refresh;
        if !self.embedded {
            page = page.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::S4))
                    .child(div().flex_1().min_w_0().child(crate::pages::settings::page_head(
                        "gem",
                        t("collectibles_title"),
                        Some(t("collectibles_hint")),
                    )))
                    .children(refresh.take()),
            );
        }
        if !signed_in {
            let root = self.root.clone();
            return div()
                .id("collectibles-page")
                .size_full()
                .overflow_y_scroll()
                .child(
                    page.child(widgets::state(
                        "lock",
                        theme::muted(),
                        t("collectibles_sign_in_hint"),
                        None,
                        Some(
                            widgets::primary_button_icon(
                                "collectibles-sign-in",
                                Some("log-in"),
                                t("sign_in"),
                            )
                            .on_click(move |_, _, cx| go(&root, Route::Login, cx))
                            .into_any_element(),
                        ),
                    )),
                );
        }
        let owned = self.cards.iter().filter(|c| c.owned).count();
        let total = self.cards.len();
        page = page.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(theme::S2))
                .child(
                    widgets::chip_icon(
                        "collectibles-all",
                        Some("layout-grid"),
                        format!("{} · {total}", t("clip_filter_all")),
                        !self.owned_only,
                    )
                    .on_click(cx.listener(|p, _: &ClickEvent, _, cx| {
                        p.owned_only = false;
                        cx.notify();
                    })),
                )
                .child(
                    widgets::chip_icon(
                        "collectibles-owned",
                        Some("gem"),
                        format!("{} · {owned}", t("collectibles_group_unlocked")),
                        self.owned_only,
                    )
                    .on_click(cx.listener(|p, _: &ClickEvent, _, cx| {
                        p.owned_only = true;
                        cx.notify();
                    })),
                )
                .when(total > 0, |d| {
                    let me = cx.entity().downgrade();
                    let sort = crate::ui::filter_bar::choice_menu(
                        "collectibles-sort",
                        "sort-descending",
                        self.sort,
                        SortMode::ALL.iter().map(|m| (*m, m.label())).collect(),
                        move |mode, _, cx| {
                            let _ = me.update(cx, |p, cx| {
                                p.sort = mode;
                                cx.notify();
                            });
                        },
                    );
                    d.child(sort).child(div().flex_1()).child(
                        crate::account::rewards::tile(16.)
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .h(px(32.))
                            .px(px(12.))
                            .w(px(220.))
                            .child(
                                div().flex_1().child(crate::account::rewards::accent_bar(
                                    owned as f32 / total as f32,
                                    5.,
                                )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme::FONT_MONO)
                                    .text_color(theme::text())
                                    .child(format!("{owned}/{total}")),
                            ),
                    )
                })
                .children(refresh),
        );
        if let Some(e) = &self.error {
            page = page.child(widgets::state(
                "triangle-alert",
                theme::warning(),
                e.clone(),
                None,
                Some(
                    widgets::button_icon("coll-retry", Some("refresh-cw"), t("retry"))
                        .on_click(cx.listener(|p, _: &ClickEvent, _, cx| p.load(cx)))
                        .into_any_element(),
                ),
            ));
        } else if self.cards.is_empty() && (self.loading || self.generation == 0) {
            page = page.child(skeleton_grid());
        } else if self.cards.is_empty() {
            page = page.child(widgets::state(
                "gem",
                theme::muted(),
                t("collectibles_empty"),
                Some(t("collectibles_hint")),
                None,
            ));
        } else {
            let owned_only = self.owned_only;
            let shown: Vec<&CollectibleCard> = self
                .cards
                .iter()
                .filter(|c| !owned_only || c.owned)
                .collect();
            let mut sections = div().flex().flex_col().gap(px(theme::S2));
            // A lazy grid per group: only rows near the window are built and their pictures requested.
            let columns = crate::ui::cards::columns(window, CARD_W + 28.);
            let sort_key = SortMode::ALL
                .iter()
                .position(|m| *m == self.sort)
                .unwrap_or(0);
            for (gi, g) in groups(&shown, self.sort).into_iter().enumerate() {
                sections = sections.child(group_header(&g, self.sort == SortMode::Rarity));
                let list = g.cards.clone();
                let key = format!("coll-{sort_key}-{owned_only}-{gi}");
                sections = sections.child(crate::ui::cards::grid_lazy_keyed(
                    &key,
                    columns,
                    list.len(),
                    &mut |i| card(list[i], cx),
                ));
            }
            page = page.child(widgets::fade_in_col(
                SharedString::from(format!(
                    "coll-grid-{}-{owned_only}-{sort_key}",
                    self.generation
                )),
                sections,
            ));
        }
        div()
            .id("collectibles-page")
            .size_full()
            .overflow_y_scroll()
            .child(page)
    }
}
