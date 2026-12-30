//! The Unicode emoji picker: Recent and the groups of `data/emoji/emoji.txt` as tabs, search by English name,
//! and a grid. With [`EmojiPicker::with_kick`] it also offers Kick's global emotes as `[emote:<id>:<name>]`
//! tags; [`pieces`] and [`plain`] read those back.

use crate::system::i18n::t;
use crate::{ui::images, system::prefs, system::rt, account::session, ui::theme, ui};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, EventEmitter, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, Styled, Subscription, Window, div, img, point, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::tooltip::Tooltip;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

const RAW: &str = include_str!("../../../../data/emoji/emoji.txt");

/// A cell: 32 px tall, columns as many as fit the width (2 px apart).
const CELL: f32 = 32.;
const GAP: f32 = 2.;
/// The most a search shows.
const MAX_FOUND: usize = 240;

/// A colour emoji font where the system surely has one (elsewhere the fallback finds it).
#[cfg(target_os = "windows")]
const EMOJI_FONT: Option<&str> = Some("Segoe UI Emoji");
#[cfg(target_os = "macos")]
const EMOJI_FONT: Option<&str> = Some("Apple Color Emoji");
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const EMOJI_FONT: Option<&str> = None;

/// A group: its key (`smileys`, `people`, …) and its emoji with their names.
struct Group {
    key: &'static str,
    emoji: Vec<(&'static str, &'static str)>,
}

struct Data {
    groups: Vec<Group>,
    /// Emoji to name (Recent's tooltips).
    names: HashMap<&'static str, &'static str>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut groups: Vec<Group> = Vec::new();
        let mut names = HashMap::new();
        for line in RAW.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(key) = line.strip_prefix('@') {
                groups.push(Group {
                    key: key.trim(),
                    emoji: Vec::new(),
                });
                continue;
            }
            let (Some(group), Some((emoji, name))) = (groups.last_mut(), line.split_once(' '))
            else {
                continue;
            };
            group.emoji.push((emoji, name));
            names.entry(emoji).or_insert(name);
        }
        Data { groups, names }
    })
}

/// A piece of a message: text, or a Kick emote tag.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece<'a> {
    Text(&'a str),
    Emote { id: u64, name: &'a str },
}

/// The emote tag at the start of `s` (`[emote:<digits>:<name>]`) and its length; a name has no brackets, spaces or colons.
/// Looks at most 20 digits and 64 name characters ahead, so [`pieces`] stays linear on hostile text.
fn tag_at(s: &str) -> Option<(u64, &str, usize)> {
    let rest = s.strip_prefix("[emote:")?;
    let colon = rest.bytes().take(20).position(|b| b == b':')?;
    let digits = &rest[..colon];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let id: u64 = digits.parse().ok()?;
    let after = &rest[colon + 1..];
    let mut close = None;
    for (n, (i, c)) in after.char_indices().enumerate() {
        if c == ']' {
            close = Some(i);
            break;
        }
        if n >= 64 || c.is_whitespace() || matches!(c, '[' | ':') {
            return None;
        }
    }
    let close = close.filter(|c| *c > 0)?;
    Some((id, &after[..close], "[emote:".len() + colon + 1 + close + 1))
}

/// `text` split into text and Kick emote tags.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let (mut start, mut at) = (0, 0);
    while let Some(found) = text[at..].find("[emote:") {
        let i = at + found;
        match tag_at(&text[i..]) {
            Some((id, name, len)) => {
                if i > start {
                    out.push(Piece::Text(&text[start..i]));
                }
                out.push(Piece::Emote { id, name });
                start = i + len;
                at = start;
            }
            None => at = i + 1,
        }
    }
    if start < text.len() {
        out.push(Piece::Text(&text[start..]));
    }
    out
}

/// `text` with each emote tag as its name (list previews, toasts).
pub fn plain(text: &str) -> String {
    pieces(text)
        .into_iter()
        .map(|p| match p {
            Piece::Text(t) => t,
            Piece::Emote { name, .. } => name,
        })
        .collect()
}

/// A Kick emote's picture (its id is only ever digits).
pub fn emote_url(id: u64) -> String {
    format!("https://files.kick.com/emotes/{id}/fullsize")
}

/// The emote's picture at `size` (a still of it), or an empty box of that size while it loads.
pub fn emote_image(id: u64, size: f32, cx: &mut gpui::App) -> AnyElement {
    match images::still(&emote_url(id), size, cx) {
        Some(image) => img(image)
            .size(px(size))
            .object_fit(gpui::ObjectFit::Contain)
            .into_any_element(),
        None => div().size(px(size)).into_any_element(),
    }
}

/// One of Kick's sets everyone can use: its i18n key and its emotes (id, name).
struct KickSet {
    key: &'static str,
    emotes: Vec<(u64, SharedString)>,
}

enum KickLoad {
    Idle,
    Loading,
    Ready(Arc<Vec<KickSet>>),
}

/// Kick's Global and Emojis sets, fetched once a session.
static KICK: Mutex<KickLoad> = Mutex::new(KickLoad::Idle);

fn kick_sets() -> Option<Arc<Vec<KickSet>>> {
    match &*KICK.lock().unwrap() {
        KickLoad::Ready(sets) => Some(sets.clone()),
        _ => None,
    }
}

/// A tab of the picker.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Recent,
    /// One of Kick's sets.
    Kick(usize),
    Group(usize),
}

/// A cell of the grid.
enum Item {
    Emoji(SharedString, &'static str),
    Emote(u64, SharedString),
}

impl Item {
    /// What goes in the box.
    fn text(&self) -> SharedString {
        match self {
            Item::Emoji(e, _) => e.clone(),
            Item::Emote(id, name) => format!("[emote:{id}:{name}]").into(),
        }
    }
}

/// Something was picked: the host puts it in its box.
pub struct Picked(pub SharedString);

pub struct EmojiPicker {
    tab: Tab,
    search: Entity<InputState>,
    scroll: ScrollHandle,
    /// The grid's height.
    grid_h: f32,
    /// Kick's emotes for everyone are offered too (tags).
    kick: bool,
    /// Kick's emotes were asked for since the picker opened (a failure is tried again on the next open).
    kick_asked: bool,
    /// The UI language the placeholder is in.
    lang: u64,
    _subscription: Subscription,
}

impl EventEmitter<Picked> for EmojiPicker {}

impl EmojiPicker {
    pub fn new(grid_h: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("emoji_search")));
        let subscription = cx.subscribe(&search, |this, _, e: &InputEvent, cx| match e {
            InputEvent::Change => {
                this.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
            // Enter takes the first match.
            InputEvent::PressEnter { .. } => {
                if let Some(text) = this.shown(cx).first().map(Item::text) {
                    this.pick(text, cx);
                }
            }
            _ => {}
        });
        let mut picker = EmojiPicker {
            tab: Tab::Recent,
            search,
            scroll: ScrollHandle::new(),
            grid_h,
            kick: false,
            kick_asked: false,
            lang: crate::system::i18n::generation(),
            _subscription: subscription,
        };
        picker.tab = picker.first_tab();
        picker
    }

    /// Offers Kick's Global and Emojis emotes too.
    pub fn with_kick(mut self) -> Self {
        self.kick = true;
        self.tab = self.first_tab();
        self
    }

    /// Recent when there is something in it, else the first group.
    fn first_tab(&self) -> Tab {
        if self.recent().is_empty() {
            Tab::Group(0)
        } else {
            Tab::Recent
        }
    }

    /// Opened again: no search left over, Recent first when there is one.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.tab = self.first_tab();
        self.kick_asked = false;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn pick(&mut self, text: SharedString, cx: &mut Context<Self>) {
        prefs::remember_emoji(&text);
        cx.emit(Picked(text));
        cx.notify();
    }

    fn query(&self, cx: &Context<Self>) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// The recent picks this picker offers (emote tags only with Kick's emotes on).
    fn recent(&self) -> Vec<Item> {
        let names = &data().names;
        prefs::recent_emoji()
            .into_iter()
            .filter_map(|e| match tag_at(&e) {
                Some((id, name, len)) if len == e.len() => {
                    self.kick.then(|| Item::Emote(id, name.to_string().into()))
                }
                _ => {
                    let name = names.get(e.as_str()).copied().unwrap_or("");
                    Some(Item::Emoji(e.into(), name))
                }
            })
            .collect()
    }

    /// Kick's sets, asked for the first time they're wanted.
    fn kick_sets(&mut self, cx: &mut Context<Self>) -> Option<Arc<Vec<KickSet>>> {
        if !self.kick {
            return None;
        }
        if let Some(sets) = kick_sets() {
            return Some(sets);
        }
        if self.kick_asked {
            return None;
        }
        self.kick_asked = true;
        {
            let mut load = KICK.lock().unwrap();
            if !matches!(*load, KickLoad::Idle) {
                return None;
            }
            *load = KickLoad::Loading;
        }
        // Any channel's emotes carry Global and Emojis: the user's own.
        let slug = session::user()
            .map(|u| u.slug)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "kick".into());
        let fetch = rt::spawn(async move { rt::api().emotes(&slug).await });
        cx.spawn(async move |this, cx| {
            let sets = match fetch.await {
                Some(Ok(cats)) => {
                    let set = |key: &'static str, global: bool| {
                        let emotes = cats
                            .iter()
                            .filter(|c| if global { c.is_global() } else { c.is_emoji() })
                            .flat_map(|c| c.emotes.iter())
                            .filter(|e| e.id > 0 && !e.subscribers_only && !e.name.is_empty())
                            .filter(|e| tag_at(&e.tag()).is_some())
                            .map(|e| (e.id as u64, SharedString::from(e.name.clone())))
                            .collect::<Vec<_>>();
                        KickSet { key, emotes }
                    };
                    let sets: Vec<KickSet> = [
                        set("emoji_kick_global", true),
                        set("emoji_kick_emojis", false),
                    ]
                    .into_iter()
                    .filter(|s| !s.emotes.is_empty())
                    .collect();
                    Some(sets)
                }
                Some(Err(e)) => {
                    log::warn!("kick emotes for the emoji picker: {e}");
                    None
                }
                None => None,
            };
            *KICK.lock().unwrap() = match sets {
                Some(sets) => KickLoad::Ready(Arc::new(sets)),
                None => KickLoad::Idle,
            };
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        None
    }

    /// What the grid shows: the search's matches, else the open tab's.
    fn shown(&self, cx: &Context<Self>) -> Vec<Item> {
        let data = data();
        let query = self.query(cx);
        let kick = if self.kick { kick_sets() } else { None };
        if !query.is_empty() {
            let words: Vec<&str> = query.split_whitespace().collect();
            let emotes = kick.iter().flat_map(|sets| sets.iter()).flat_map(|s| {
                s.emotes
                    .iter()
                    .filter(|(_, name)| name.to_lowercase().contains(&query))
                    .map(|(id, name)| Item::Emote(*id, name.clone()))
            });
            let emoji = data
                .groups
                .iter()
                .flat_map(|g| g.emoji.iter())
                .filter(|(_, name)| words.iter().all(|w| name.contains(w)))
                .map(|(e, name)| Item::Emoji(SharedString::from(*e), *name));
            return emotes.chain(emoji).take(MAX_FOUND).collect();
        }
        match self.tab {
            Tab::Recent => self.recent(),
            Tab::Kick(i) => kick
                .and_then(|sets| {
                    sets.get(i).map(|s| {
                        s.emotes
                            .iter()
                            .map(|(id, name)| Item::Emote(*id, name.clone()))
                            .collect()
                    })
                })
                .unwrap_or_default(),
            Tab::Group(i) => data
                .groups
                .get(i)
                .map(|g| {
                    g.emoji
                        .iter()
                        .map(|(e, name)| Item::Emoji(SharedString::from(*e), *name))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The open tab's name (over the grid).
    fn label(&self, kick: Option<&Arc<Vec<KickSet>>>) -> SharedString {
        match self.tab {
            Tab::Recent => t("emoji_recent"),
            Tab::Kick(i) => kick
                .and_then(|sets| sets.get(i))
                .map(|s| t(s.key))
                .unwrap_or_default(),
            Tab::Group(i) => data()
                .groups
                .get(i)
                .map(|g| t(&format!("emoji_group_{}", g.key)))
                .unwrap_or_default(),
        }
    }

    fn tab_row(
        &self,
        searching: bool,
        kick: Option<&Arc<Vec<KickSet>>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut tabs: Vec<(Tab, AnyElement, SharedString)> = Vec::new();
        let on = |tab: Tab| !searching && tab == self.tab;
        tabs.push((
            Tab::Recent,
            ui::icon("history", 16.)
                .text_color(if on(Tab::Recent) {
                    theme::accent()
                } else {
                    theme::text()
                })
                .into_any_element(),
            t("emoji_recent"),
        ));
        for (i, set) in kick.iter().flat_map(|sets| sets.iter()).enumerate() {
            let face = match set.emotes.first() {
                Some((id, _)) => emote_image(*id, 20., cx),
                None => ui::icon("smile", 16.).into_any_element(),
            };
            tabs.push((Tab::Kick(i), face, t(set.key)));
        }
        for (i, g) in data().groups.iter().enumerate() {
            tabs.push((
                Tab::Group(i),
                emoji_text(g.emoji.first().map(|(e, _)| *e).unwrap_or(""), 17.).into_any_element(),
                t(&format!("emoji_group_{}", g.key)),
            ));
        }
        let kick_count = kick.map_or(0, |s| s.len());
        let mut row = div()
            .id("emoji-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .overflow_x_scroll();
        for (n, (tab, face, tip)) in tabs.into_iter().enumerate() {
            let lit = on(tab);
            // A thin rule between Kick's emotes and the emoji groups.
            if kick_count > 0 && tab == Tab::Group(0) {
                row = row.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(16.))
                        .mx(px(3.))
                        .bg(theme::edge_strong()),
                );
            }
            row = row.child(
                div()
                    .id(("emoji-tab", n))
                    .relative()
                    .flex_none()
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(9.))
                    .cursor_pointer()
                    .when(lit, |d| d.bg(theme::ink(0.10)))
                    .when(!lit, |d| {
                        d.opacity(0.55).hover(|s| s.opacity(0.9).bg(theme::hover()))
                    })
                    .child(face)
                    // The open tab's mark: a short accent line under it.
                    .when(lit, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(1.))
                                .left(px(11.))
                                .w(px(10.))
                                .h(px(2.))
                                .rounded_full()
                                .bg(theme::accent()),
                        )
                    })
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.tab = tab;
                        this.scroll.set_offset(point(px(0.), px(0.)));
                        if !this.query(cx).is_empty() {
                            this.search.update(cx, |s, cx| s.set_value("", window, cx));
                        }
                        cx.notify();
                    })),
            );
        }
        row.into_any_element()
    }

    fn search_field(&self, searching: bool, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(30.))
            .pl(px(10.))
            .pr(px(4.))
            .rounded_full()
            .bg(theme::field())
            .border_1()
            .border_color(theme::edge())
            .child(ui::icon("search", 13.).text_color(theme::dim()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .child(Input::new(&self.search).appearance(false).h(px(28.))),
            )
            .when(searching, |d| {
                d.child(
                    div()
                        .id("emoji-search-clear")
                        .flex_none()
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::hover()))
                        .child(ui::icon("x", 12.).text_color(theme::muted()))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.search.update(cx, |s, cx| s.set_value("", window, cx));
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }
}

/// An emoji as text at `size`, in the colour emoji font.
pub fn emoji_text(emoji: impl Into<SharedString>, size: f32) -> gpui::Div {
    div()
        .when_some(EMOJI_FONT, |d, font| d.font_family(font))
        .text_size(px(size))
        .line_height(px(size * 1.25))
        .child(emoji.into())
}

impl Render for EmojiPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.lang != crate::system::i18n::generation() {
            self.lang = crate::system::i18n::generation();
            self.search
                .update(cx, |s, cx| s.set_placeholder(t("emoji_search"), window, cx));
        }
        let kick = self.kick_sets(cx);
        let searching = !self.query(cx).is_empty();
        let shown = self.shown(cx);
        let loading = !searching && matches!(self.tab, Tab::Kick(_)) && kick.is_none();
        let label = if searching {
            t("emoji_search")
        } else {
            self.label(kick.as_ref())
        };
        // Columns from the grid's width at the last frame (a first frame measures, then draws again).
        let width = f32::from(self.scroll.bounds().size.width);
        let cols = if width > 0. {
            ((width + GAP) / (CELL + GAP)).floor().max(1.) as u16
        } else {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
            8
        };
        let mut body = div().w_full().flex().flex_col().gap(px(4.)).child(
            div()
                .px(px(4.))
                .pt(px(2.))
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::dim())
                .child(label),
        );
        if loading {
            body = body.child(
                div()
                    .w_full()
                    .pt(px(28.))
                    .flex()
                    .justify_center()
                    .child(ui::spinner("emoji-kick-loading", 18.)),
            );
        } else if shown.is_empty() {
            body = body.child(
                div()
                    .w_full()
                    .pt(px(28.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        ui::icon(if searching { "search-x" } else { "history" }, 20.)
                            .text_color(theme::dim()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::muted())
                            .child(t(if searching {
                                "emoji_none"
                            } else {
                                "emoji_recent_empty"
                            })),
                    ),
            );
        } else {
            let mut grid = div().w_full().grid().grid_cols(cols).gap(px(GAP));
            for (i, item) in shown.into_iter().enumerate() {
                let picked = item.text();
                let (face, tip): (AnyElement, SharedString) = match item {
                    Item::Emoji(emoji, name) => {
                        (emoji_text(emoji, 20.).into_any_element(), name.into())
                    }
                    Item::Emote(id, name) => (emote_image(id, 24., cx), name),
                };
                grid = grid.child(
                    div()
                        .id(("emoji", i))
                        .h(px(CELL))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::hover()))
                        .active(|s| s.bg(theme::pressed()))
                        .child(face)
                        .when(!tip.is_empty(), |d| {
                            d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pick(picked.clone(), cx)
                        })),
                );
            }
            body = body.child(grid);
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.search_field(searching, cx))
            .child(self.tab_row(searching, kick.as_ref(), cx))
            .child(
                div()
                    .id("emoji-grid")
                    .w_full()
                    .h(px(self.grid_h))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emote_tags_are_read() {
        assert_eq!(
            pieces("hi [emote:37226:KEKW][emote:1:LUL] x"),
            vec![
                Piece::Text("hi "),
                Piece::Emote {
                    id: 37226,
                    name: "KEKW"
                },
                Piece::Emote { id: 1, name: "LUL" },
                Piece::Text(" x"),
            ]
        );
        // Not digits, an empty name or a broken tag: text.
        for s in [
            "[emote:12a:X]",
            "[emote::X]",
            "[emote:1:]",
            "[emote:1:a b]",
            "[emote:1:X",
        ] {
            assert_eq!(pieces(s), vec![Piece::Text(s)]);
        }
        assert_eq!(plain("a [emote:5:Wave] b"), "a Wave b");
        // A 20-digit id or a 65-character name is too long.
        assert_eq!(pieces("[emote:12345678901234567890:X]").len(), 1);
        let long = format!("[emote:1:{}]", "a".repeat(65));
        assert_eq!(pieces(&long), vec![Piece::Text(&long)]);
        let max = format!("[emote:1:{}]", "a".repeat(64));
        assert!(matches!(pieces(&max)[..], [Piece::Emote { id: 1, .. }]));
        // Hostile text without closing brackets is read in linear time.
        let hostile = "[emote:1:".repeat(200_000);
        let started = std::time::Instant::now();
        assert_eq!(pieces(&hostile).len(), 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(data().groups.len() == 9 && data().groups[0].key == "smileys");
    }
}
