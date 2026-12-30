//! The message box and what sits around it: rules gate, ban banner, mode hints, countdowns, @ and /
//! suggestions, the reply preview, the quick emote bar, the emote picker and the points / Kicks footer. Emotes
//! go in as names and become `[emote:id:name]` tags on send; Backspace after one takes the whole name.

use super::{ChatPanel, Sheet, chat_modes, commands, frames, state};
use crate::root::{Route, go};
use crate::{ui::images, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    Animation, AnimationExt, AnyElement, ClickEvent, Context, EntityInputHandler, FontWeight,
    IntoElement, ParentElement, SharedString, Styled, Window, div, img, prelude::*, px,
};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::Input;
use kciktv_core::format::{format_number_grouped, now_ms, parse_iso_millis};
use kciktv_core::models::{Emote, EmoteCategory};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// An emote as the picker and the quick bar offer it.
#[derive(Clone)]
pub(super) struct PickEmote {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub sub_only: bool,
    /// A subscriber emote of this channel, without a subscription: shown dimmed, not insertable.
    pub locked: bool,
}

/// An emote picker tab: its name (the tooltip), icon and emotes; or the Unicode emoji, with no emotes of its own.
struct EmoteTab {
    name: SharedString,
    icon: TabIcon,
    emotes: Vec<PickEmote>,
    unicode: bool,
}

/// A tab's face: a white glyph for recents, collectibles, Global and emojis; a channel's avatar, else its first emote.
enum TabIcon {
    Glyph(&'static str),
    /// An emoji as text (the Unicode emoji tab).
    Text(&'static str),
    Avatar(String),
    Emote(String),
}

impl TabIcon {
    fn of(cat: &EmoteCategory) -> Self {
        if cat.is_collectibles() {
            Self::Glyph("collectibles")
        } else if cat.is_global() {
            Self::Glyph("globe")
        } else if cat.is_emoji() {
            Self::Glyph("smile")
        } else if let Some(pic) = cat.profile_pic().filter(|p| !p.is_empty()) {
            Self::Avatar(pic.to_string())
        } else if let Some(e) = cat.emotes.first() {
            Self::Emote(e.image_url())
        } else {
            Self::Glyph("smile")
        }
    }
}

/// Recent emotes leading the quick bar, and the most it shows.
const QUICK_RECENTS: usize = 15;
const QUICK_MAX: usize = 20;
/// The most a wide chat's quick bar shows.
const QUICK_MAX_WIDE: usize = 80;

/// How many sent messages Up can bring back.
const SENT_KEPT: usize = 50;

/// A row of the suggestions menu.
enum Pick {
    Command(&'static commands::Command),
    User(super::Chatter),
}

/// The suggestions menu's rows (each with what it puts in the box), and the command being typed.
struct Suggest {
    picks: Vec<(Pick, String)>,
    typing: Option<commands::Typing>,
}

/// A small key cap (`Tab`).
fn kbd(key: &'static str) -> gpui::Div {
    div()
        .px(px(5.))
        .h(px(16.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(theme::edge_strong())
        .bg(theme::glass_fill())
        .text_size(px(10.))
        .font_family(theme::FONT_MONO)
        .text_color(theme::muted())
        .child(key)
}

/// The id in an `[emote:id:name]` tag.
fn tag_id(tag: &str) -> Option<i64> {
    tag.strip_prefix("[emote:")?.split(':').next()?.parse().ok()
}

fn is_emote_tag(word: &str) -> bool {
    word.starts_with("[emote:") && word.ends_with(']')
}

/// Emote names (`names`: name -> id) as `[emote:id:name]` tags; adjacent emotes join without the space, staying one strip.
pub(super) fn tag_emotes(text: &str, names: &HashMap<String, i64>) -> String {
    let words: Vec<String> = text
        .split(' ')
        .map(|w| match names.get(w) {
            Some(id) if !w.is_empty() && !is_emote_tag(w) => format!("[emote:{id}:{w}]"),
            _ => w.to_string(),
        })
        .collect();
    let mut out = String::with_capacity(text.len());
    for (i, w) in words.iter().enumerate() {
        if i > 0 && !(is_emote_tag(&words[i - 1]) && is_emote_tag(w)) {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// The byte offset of a UTF-16 offset in `s`.
fn byte_at_utf16(s: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units >= utf16 {
            return i;
        }
        units += c.len_utf16();
    }
    s.len()
}

/// Kick's answer to a failed send in the UI language, and whether it says the user is banned.
pub(super) fn send_error_text(error: &str) -> (SharedString, bool) {
    let code = error.trim();
    let text = match code {
        "SUBSCRIBERS_ONLY_ERROR" => tx!(
            "chat_error_subscribers_only",
            "Chat is for subscribers only."
        ),
        "FOLLOWERS_ONLY_ERROR" => tx!("chat_error_followers_only", "Chat is for followers only."),
        "SLOW_MODE_ERROR" => tx!("chat_error_slow_mode", "Slow mode is active. Please wait."),
        "BANNED_USER_ERROR" => tx!("chat_error_banned", "You are banned from this channel."),
        "MESSAGE_TOO_LONG" => tx!("chat_error_message_too_long", "Message is too long."),
        "DUPLICATE_MESSAGE_ERROR" => tx!(
            "chat_error_duplicate_message",
            "You cannot send the same message again."
        ),
        "timeout" | "timed out" => tx!(
            "chat_error_timeout",
            "Connection timed out. Please check your internet."
        ),
        _ => txf!("chat_error_generic", "Failed to send message: %s", code),
    };
    (text, code == "BANNED_USER_ERROR")
}

impl ChatPanel {
    /// Subscribed here (or the channel's own account): this channel's subscriber emotes are open.
    fn subscribed_here(&self) -> bool {
        self.me
            .as_ref()
            .is_some_and(|m| m.is_subscribed() || m.is_broadcaster)
    }

    /// Whether `emote` (of `cat`) is this channel's subscriber emote the user can't use (others' only list when subscribed).
    fn emote_locked(&self, cat: &EmoteCategory, emote: &Emote) -> bool {
        if !emote.subscribers_only || self.subscribed_here() {
            return false;
        }
        let slug = self.target.as_ref().map(|t| t.slug.as_str()).unwrap_or("");
        let own_cat = cat.is_channel_emotes()
            && cat
                .slug
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(slug));
        own_cat || (emote.channel_id.is_some() && emote.channel_id == self.channel_id)
    }

    fn pick(&self, cat: &EmoteCategory, e: &Emote, from_mod_channel: bool) -> PickEmote {
        PickEmote {
            id: e.id,
            name: e.name.clone(),
            url: e.image_url(),
            sub_only: e.subscribers_only,
            locked: !from_mod_channel && self.emote_locked(cat, e),
        }
    }

    /// Every emote the user can send here: this channel's, Global, the rest, then the moderated channels'.
    pub(super) fn usable_emotes(&self) -> Vec<PickEmote> {
        let mut cats: Vec<(usize, &EmoteCategory)> = self.emotes.iter().enumerate().collect();
        cats.sort_by_key(|(i, c)| {
            (
                if *i == 0 {
                    0
                } else if c.is_global() {
                    1
                } else if c.is_emoji() {
                    3
                } else {
                    2
                },
                *i,
            )
        });
        let mut out = Vec::new();
        for (_, c) in cats {
            out.extend(
                c.emotes
                    .iter()
                    .map(|e| self.pick(c, e, false))
                    .filter(|e| !e.locked),
            );
        }
        for c in &self.mod_emotes {
            out.extend(c.emotes.iter().map(|e| self.pick(c, e, true)));
        }
        out
    }

    /// Names of the emotes the user can send, to their ids (the first one wins a shared name).
    pub(super) fn emote_names(&self) -> HashMap<String, i64> {
        let mut names = HashMap::new();
        for e in self.usable_emotes() {
            names.entry(e.name).or_insert(e.id);
        }
        names
    }

    /// The channel's recently used emotes the user can still use here (all of them until the emotes load).
    fn recent_picks(&self) -> Vec<PickEmote> {
        let slug = self
            .target
            .as_ref()
            .map(|t| t.slug.clone())
            .unwrap_or_default();
        let stored = state::recent_emotes(&slug);
        let usable: Option<HashMap<i64, PickEmote>> = (!self.emotes.is_empty()).then(|| {
            self.usable_emotes()
                .into_iter()
                .map(|e| (e.id, e))
                .collect()
        });
        stored
            .into_iter()
            .filter_map(|r| {
                let id = tag_id(&r.tag)?;
                match &usable {
                    Some(map) => map.get(&id).cloned().map(|e| PickEmote {
                        sub_only: false,
                        ..e
                    }),
                    None => {
                        let name = r
                            .tag
                            .rsplit(':')
                            .next()
                            .unwrap_or("")
                            .trim_end_matches(']')
                            .to_string();
                        Some(PickEmote {
                            id,
                            name,
                            url: r.url,
                            sub_only: false,
                            locked: false,
                        })
                    }
                }
            })
            .collect()
    }

    /// Sends `text` at once (an emote right-clicked), leaving what's being typed and the reply as they were.
    pub(super) fn send_now(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        let typed = self.input.read(cx).value().to_string();
        let reply = self.reply.take();
        let text = text.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.send(window, cx);
        self.input
            .update(cx, |input, cx| input.set_value(typed, window, cx));
        if self.reply.is_none() {
            self.reply = reply;
        }
        cx.notify();
    }

    /// A quick bar emote clicked: sent at once into an empty box (as the reply when answering), else typed in.
    fn quick_emote(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let empty = self.input.read(cx).value().trim().is_empty();
        if !empty || self.sending {
            self.insert_emote(name, window, cx);
            return;
        }
        self.input
            .update(cx, |input, cx| input.set_value(name.to_string(), window, cx));
        self.send(window, cx);
        cx.notify();
    }

    /// Types an emote's name at the caret, apart from the word before it.
    pub(super) fn insert_emote(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (value, cursor) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        let before = value.get(..cursor).unwrap_or(&value);
        let lead = if before.is_empty() || before.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        self.insert_text(&format!("{lead}{name} "), window, cx);
    }

    /// For a moderator: the subscriber emotes of the "mod emote channels", once per channel and list.
    pub(super) fn load_mod_emotes(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug().map(|s| s.to_lowercase()) else {
            return;
        };
        let list = crate::pages::settings::get().chat.mod_emote_channels;
        let key = (slug.clone(), list.clone());
        if self.mod_emotes_for.as_ref() == Some(&key) {
            return;
        }
        self.mod_emotes_for = Some(key);
        self.mod_emotes.clear();
        let wanted: Vec<String> = list
            .into_iter()
            .map(|s| s.to_lowercase())
            .filter(|s| *s != slug)
            .collect();
        if wanted.is_empty() {
            return;
        }
        self.act(
            async move {
                let api = crate::system::rt::api();
                let mut out = Vec::new();
                for s in wanted {
                    match api.emotes(&s).await {
                        Ok(cats) => out.extend(
                            cats.into_iter()
                                .filter(|c| {
                                    c.is_channel_emotes()
                                        && c.slug
                                            .as_deref()
                                            .is_some_and(|x| x.eq_ignore_ascii_case(&s))
                                })
                                .map(|mut c| {
                                    c.emotes.retain(|e| e.subscribers_only);
                                    c
                                })
                                .filter(|c| !c.emotes.is_empty()),
                        ),
                        Err(e) => log::warn!("mod emote channel {s}: {e}"),
                    }
                }
                Ok(out)
            },
            |panel, result: Result<Vec<EmoteCategory>, String>, _| {
                if let Ok(cats) = result {
                    // Channels whose emotes are in the list already (subscribed there) aren't added twice.
                    let have: HashSet<String> = panel
                        .emotes
                        .iter()
                        .filter_map(|c| c.slug.as_deref())
                        .map(str::to_lowercase)
                        .collect();
                    panel.mod_emotes = cats
                        .into_iter()
                        .filter(|c| {
                            !c.slug
                                .as_deref()
                                .is_some_and(|s| have.contains(&s.to_lowercase()))
                        })
                        .collect();
                }
            },
            cx,
        );
    }

    pub(super) fn delete_emote_before_cursor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let names = self.emote_names();
        if names.is_empty() {
            return false;
        }
        self.input.update(cx, |input, cx| {
            let Some(sel) = input.selected_text_range(false, window, cx) else {
                return false;
            };
            if !sel.range.is_empty() {
                return false;
            }
            let value = input.value().to_string();
            let cursor = byte_at_utf16(&value, sel.range.start);
            let end = if value[..cursor].ends_with(' ') {
                cursor - 1
            } else {
                cursor
            };
            let start = value[..end]
                .rfind(char::is_whitespace)
                .map(|i| i + 1)
                .unwrap_or(0);
            if start >= end || !names.contains_key(&value[start..end]) {
                return false;
            }
            let start16 = value[..start].encode_utf16().count();
            input.replace_text_in_range(Some(start16..sel.range.start), "", window, cx);
            true
        })
    }

    fn emote_tabs(&self) -> Vec<EmoteTab> {
        let mut tabs = Vec::new();
        let recent = self.recent_picks();
        if !recent.is_empty() {
            tabs.push(EmoteTab {
                name: tx!("chat_emotes_recent", "Recent"),
                icon: TabIcon::Glyph("history"),
                emotes: recent,
                unicode: false,
            });
        }
        // Channel emotes first (already sorted), then collectibles, then the rest, then the moderated channels'.
        let mut cats: Vec<_> = self.emotes.iter().enumerate().collect();
        cats.sort_by_key(|(i, c)| {
            (
                if *i == 0 {
                    0
                } else if c.is_collectibles() {
                    1
                } else {
                    2
                },
                *i,
            )
        });
        let named = |c: &EmoteCategory| -> SharedString {
            if c.is_collectibles() {
                tx!("chat_emotes_collectibles", "Collectibles")
            } else {
                c.display_name().to_string().into()
            }
        };
        // The Unicode emoji next to Kick's own emojis (else after this channel's tabs).
        let unicode = || EmoteTab {
            name: tx!("emoji_unicode_tab", "Standard emoji"),
            icon: TabIcon::Text("😀"),
            emotes: Vec::new(),
            unicode: true,
        };
        let mut unicode_in = false;
        for (_, c) in cats {
            tabs.push(EmoteTab {
                name: named(c),
                icon: TabIcon::of(c),
                emotes: c.emotes.iter().map(|e| self.pick(c, e, false)).collect(),
                unicode: false,
            });
            if c.is_emoji() && !unicode_in {
                unicode_in = true;
                tabs.push(unicode());
            }
        }
        if !unicode_in {
            tabs.push(unicode());
        }
        for c in &self.mod_emotes {
            tabs.push(EmoteTab {
                name: named(c),
                icon: TabIcon::of(c),
                emotes: c.emotes.iter().map(|e| self.pick(c, e, true)).collect(),
                unicode: false,
            });
        }
        tabs
    }

    /// The emote button: opens the emotes over the message box (the messages move up, nothing covers them).
    fn emote_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.emotes_open;
        Button::new("emote-button")
            .ghost()
            .compact()
            .rounded_full()
            .w(px(32.))
            .h(px(32.))
            .icon(Icon::empty().path("icons/smile.svg"))
            .when(open, |b| {
                b.bg(theme::selected()).text_color(theme::accent())
            })
            .tooltip(tx!("chat_emotes", "Emotes"))
            .on_click(cx.listener(|panel, _: &ClickEvent, window, cx| {
                panel.emotes_open = !panel.emotes_open;
                if panel.emotes_open {
                    panel.emoji.update(cx, |p, cx| p.reset(window, cx));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The open emotes, in the panel's flow over the message box.
    pub(super) fn emote_dock(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.emotes_open {
            return None;
        }
        let tabs = self.emote_tabs();
        let tab = self.emote_tab.min(tabs.len().saturating_sub(1));
        let clock = Clock {
            ms: self.view.animated.then_some(self.anim_ms),
            moving: &self.moving,
            scroll: self.emote_scroll.clone(),
        };
        Some(emote_grid(
            cx.entity(),
            tabs,
            tab,
            clock,
            self.emoji.clone(),
            cx,
        ))
    }

    /// Recent emotes one click away, then the channel's and Global ones to fill the row.
    fn quick_bar(&mut self, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        if !self.view.quick_emotes {
            return None;
        }
        // As many as the chat's width holds (a wide desktop chat fills its row), never fewer than the
        // usual few. Read here, outside the list's own drawing.
        let width = f32::from(self.list.viewport_bounds().size.width);
        let max = ((width - 8.) / 32.).floor().max(0.) as usize;
        let max = max.clamp(QUICK_MAX, QUICK_MAX_WIDE);
        // Worked out again only when what it depends on changed (it's drawn with every emote frame).
        let key = (
            max,
            self.generation,
            self.emotes.len(),
            self.mod_emotes.len(),
            self.subscribed_here(),
            state::recents_generation(),
        );
        let picks = match &self.quick_cache {
            Some((k, picks)) if *k == key => picks.clone(),
            _ => {
                let mut picks = self.recent_picks();
                picks.truncate(QUICK_RECENTS);
                let mut seen: HashSet<i64> = picks.iter().map(|e| e.id).collect();
                for e in self.usable_emotes() {
                    if picks.len() >= max {
                        break;
                    }
                    if seen.insert(e.id) {
                        picks.push(e);
                    }
                }
                self.quick_cache = Some((key, picks.clone()));
                picks
            }
        };
        if picks.is_empty() {
            return None;
        }
        let mut bar = div()
            .id("quick-emotes")
            .flex()
            .gap(px(2.))
            .overflow_x_scroll();
        for (i, e) in picks.into_iter().enumerate() {
            let name = e.name.clone();
            let quick_name = e.name.clone();
            let tip: SharedString = e.name.clone().into();
            let mut cell = div()
                .id(("quick-emote", i))
                .group("quick-emote")
                .flex_none()
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                // Nothing typed: straight to the chat; else next to what's typed.
                .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                    panel.quick_emote(&name, window, cx)
                }))
                // Right-click: straight to the chat.
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |panel, _: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        panel.send_now(&quick_name, window, cx)
                    }),
                );
            // Moving with the chat's clock when the quick bar's emotes are animated; else (and meanwhile) a small still.
            let moving = self
                .view
                .quick_animated
                .then(|| images::get_small(&e.url, 26., cx))
                .flatten()
                .and_then(|image| {
                    let panel = cx.weak_entity();
                    match frames::get(&e.url, &image, images::small_side(26.), cx, move |cx| {
                        drop(panel.update(cx, |_, cx| cx.notify()))
                    }) {
                        frames::Got::Ready(frames) => {
                            if frames.moves() {
                                self.moving.set(true);
                            }
                            Some(img(frames.at(self.anim_ms)))
                        }
                        frames::Got::Pending | frames::Got::Failed => None,
                    }
                });
            cell = match moving.or_else(|| images::still(&e.url, 26., cx).map(img)) {
                Some(picture) => cell.child(
                    picture
                        .size(px(22.))
                        .group_hover("quick-emote", |s| s.size(px(26.))),
                ),
                None => cell.child(ui::skeleton(("quick-sk", i), px(20.), px(20.), 4.)),
            };
            bar = bar.child(cell);
        }
        Some(bar)
    }

    /// Chatters whose names start with `prefix` (not the whole name typed already), the latest first.
    fn chatters_like(&self, prefix: &str) -> Vec<super::Chatter> {
        let prefix = prefix.to_lowercase();
        let mut names: Vec<_> = self
            .chatters
            .values()
            .filter(|c| {
                let name = c.name.to_lowercase();
                name.starts_with(&prefix) && name != prefix
            })
            .cloned()
            .collect();
        names.sort_by_key(|c| -c.last_ms);
        names.truncate(6);
        names
    }

    /// What the suggestions menu offers for `value`: commands, a command's arguments, or names.
    fn suggest(&self, value: &str) -> Option<Suggest> {
        if self.suggest_closed.as_deref() == Some(value) {
            return None;
        }
        let can_moderate = self.can_moderate();
        if value.starts_with('/') && !value.contains(char::is_whitespace) {
            let picks: Vec<(Pick, String)> = commands::suggestions(value, can_moderate)
                .into_iter()
                .map(|c| {
                    let fill = if c.params.is_empty() {
                        format!("/{}", c.name)
                    } else {
                        format!("/{} ", c.name)
                    };
                    (Pick::Command(c), fill)
                })
                .collect();
            return (!picks.is_empty()).then_some(Suggest {
                picks,
                typing: None,
            });
        }
        if let Some(typing) = commands::typing(value, can_moderate) {
            let user = typing
                .current
                .is_some_and(|i| typing.command.params[i].kind == commands::Kind::User);
            let picks = if user {
                let partial = typing.partial.trim_start_matches('@');
                let head = &value[..value.len() - typing.partial.len()];
                self.chatters_like(partial)
                    .into_iter()
                    .map(|c| {
                        let fill = format!("{head}{} ", c.name);
                        (Pick::User(c), fill)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            return Some(Suggest {
                picks,
                typing: Some(typing),
            });
        }
        if value.starts_with('/') {
            return None;
        }
        let (start, prefix) = commands::mention_prefix(value)?;
        let picks: Vec<(Pick, String)> = self
            .chatters_like(&prefix)
            .into_iter()
            .map(|c| {
                let fill = format!("{}@{} ", &value[..start], c.name);
                (Pick::User(c), fill)
            })
            .collect();
        (!picks.is_empty()).then_some(Suggest {
            picks,
            typing: None,
        })
    }

    /// Up/Down in the box: through the menu's rows when it's open (whether it was).
    pub(super) fn suggest_move(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let value = self.input.read(cx).value().to_string();
        let Some(n) = self.suggest(&value).map(|s| s.picks.len()).filter(|n| *n > 0) else {
            return false;
        };
        let ix = self.suggest_ix.min(n - 1);
        self.suggest_ix = if down { (ix + 1) % n } else { (ix + n - 1) % n };
        self.suggest_scroll.scroll_to_item(self.suggest_ix);
        cx.notify();
        true
    }

    /// Tab (or Enter): takes the menu's row (whether it did); Enter on a complete command needing nothing more runs it.
    pub(super) fn suggest_take(
        &mut self,
        enter: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let value = self.input.read(cx).value().to_string();
        let Some(mut s) = self.suggest(&value).filter(|s| !s.picks.is_empty()) else {
            return false;
        };
        let ix = self.suggest_ix.min(s.picks.len() - 1);
        let (pick, fill) = s.picks.swap_remove(ix);
        if enter {
            if let Pick::Command(c) = pick {
                let whole = value.trim().eq_ignore_ascii_case(&format!("/{}", c.name));
                if whole && !c.params.iter().any(|p| p.required) {
                    return false;
                }
            }
        }
        self.put_input(fill, window, cx);
        true
    }

    /// Esc in the box: the menu closed for what's typed now (whether it was open).
    pub(super) fn suggest_close(&mut self, cx: &mut Context<Self>) -> bool {
        let value = self.input.read(cx).value().to_string();
        if self.suggest(&value).is_none() {
            return false;
        }
        self.suggest_closed = Some(value);
        cx.notify();
        true
    }

    /// `value` in the box now, the caret after it.
    fn put_input(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.set_value(value, window, cx);
            input.focus(window, cx);
        });
        self.suggest_ix = 0;
        cx.notify();
    }

    /// A message (or command) sent, for Up to bring back.
    pub(super) fn remember_sent(&mut self, text: &str) {
        self.sent_at = None;
        if self.sent.last().is_some_and(|t| t == text) {
            return;
        }
        self.sent.push(text.to_string());
        if self.sent.len() > SENT_KEPT {
            self.sent.remove(0);
        }
    }

    /// Up (`older`) or Down in an empty box steps through sent messages, then back to the draft. Whether it did.
    pub(super) fn sent_step(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let value = self.input.read(cx).value().to_string();
        let at = match self.sent_at {
            Some(at) => at,
            None if older && value.is_empty() && !self.sent.is_empty() => {
                self.sent_draft = value;
                self.sent.len()
            }
            None => return false,
        };
        let next = if older {
            if at == 0 {
                return true;
            }
            Some(at - 1)
        } else {
            (at + 1 < self.sent.len()).then_some(at + 1)
        };
        self.sent_at = next;
        let text = match next {
            Some(i) => self.sent[i].clone(),
            None => std::mem::take(&mut self.sent_draft),
        };
        self.put_input(text, window, cx);
        true
    }

    /// A command's arguments as chips: required filled, optional outlined; the one being typed lit, given ones with values.
    fn param_chips(
        command: &commands::Command,
        typing: Option<&commands::Typing>,
    ) -> Vec<gpui::Div> {
        command
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let active = typing.is_some_and(|t| t.current == Some(i));
                let given = typing
                    .filter(|t| !active && t.current.is_none_or(|c| i < c))
                    .and_then(|t| {
                        if p.rest {
                            (t.args.len() > i).then(|| t.args[i..].join(" "))
                        } else {
                            t.args.get(i).cloned()
                        }
                    });
                let chip = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .h(px(20.))
                    .px(px(7.))
                    .rounded(px(6.))
                    .text_xs()
                    .border_1();
                let chip = if active {
                    chip.bg(theme::accent_soft())
                        .border_color(theme::accent())
                        .text_color(theme::accent())
                } else if p.required {
                    chip.bg(theme::ink(0.08))
                        .border_color(theme::edge())
                        .text_color(theme::text())
                } else {
                    chip.border_color(theme::edge())
                        .text_color(theme::dim())
                };
                match given {
                    Some(v) => chip
                        .child(
                            div()
                                .text_color(theme::dim())
                                .child(SharedString::from(format!("{}:", p.label()))),
                        )
                        .child(
                            div()
                                .max_w(px(140.))
                                .truncate()
                                .text_color(theme::text())
                                .child(SharedString::from(v)),
                        ),
                    None => chip.child(p.label()),
                }
            })
            .collect()
    }

    /// The suggestions menu over the box: commands with their arguments, the current argument's hint, names to complete.
    fn suggestions(&self, value: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.suggest(value)?;
        // Over the lines: opaque dark glass (a blur here would be paid with every video frame).
        let mut list = div()
            .relative()
            .flex()
            .flex_col()
            .p(px(4.))
            .rounded(px(theme::R_MD))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(gpui::rgb(0x282828), 0.),
                gpui::linear_color_stop(gpui::rgb(0x1d1d1d), 1.),
            ))
            .border_1()
            .border_color(theme::edge_strong())
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.35),
                offset: gpui::point(px(0.), px(6.)),
                blur_radius: px(18.),
                spread_radius: px(0.),
            }])
            .child(theme::rim(theme::R_MD));
        let selected = self.suggest_ix.min(s.picks.len().saturating_sub(1));
        let caption = |text: SharedString| {
            div()
                .px(px(theme::S2))
                .pt(px(4.))
                .pb(px(2.))
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(theme::dim())
                .child(SharedString::from(text.to_uppercase()))
        };
        if let Some(t) = &s.typing {
            let c = t.command;
            let mut sig = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .font_family(theme::FONT_MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_sm()
                        .child(SharedString::from(format!("/{}", c.name))),
                );
            for chip in Self::param_chips(c, Some(t)) {
                sig = sig.child(chip);
            }
            let note: AnyElement = match t.current.map(|i| &c.params[i]) {
                Some(p) => div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .text_xs()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::accent())
                            .child(p.label()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(5.))
                            .rounded(px(4.))
                            .bg(theme::ink(0.06))
                            .text_size(px(10.5))
                            .text_color(theme::muted())
                            .child(if p.required {
                                tx!("chat_param_required", "required")
                            } else {
                                tx!("chat_param_optional", "optional")
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme::muted())
                            .child(p.help(c.name)),
                    )
                    .into_any_element(),
                None => div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_xs()
                    .text_color(theme::muted())
                    .child(kbd("Enter"))
                    .child(tx!("chat_cmd_ready", "to run it"))
                    .into_any_element(),
            };
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(theme::S2))
                    .py(px(6.))
                    .child(sig)
                    .child(note),
            );
            if !s.picks.is_empty() {
                list = list.child(div().mx(px(4.)).my(px(2.)).h(px(1.)).bg(theme::edge()));
            }
        } else if matches!(s.picks.first(), Some((Pick::Command(_), _))) {
            list = list.child(caption(tx!("chat_suggest_commands", "Commands")));
        }
        let mut rows = div()
            .id("chat-suggest-rows")
            .flex()
            .flex_col()
            .max_h(px(290.))
            .overflow_y_scroll()
            .track_scroll(&self.suggest_scroll);
        let any = !s.picks.is_empty();
        for (i, (pick, fill)) in s.picks.into_iter().enumerate() {
            let on = i == selected;
            let row = div()
                .id(("chat-suggest", i))
                .relative()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .px(px(theme::S2))
                .rounded(px(theme::R_SM))
                .cursor_pointer()
                .when(on, |d| d.bg(theme::selected()))
                .when(!on, |d| d.hover(|s| s.bg(theme::hover())))
                .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                    panel.put_input(fill.clone(), window, cx)
                }));
            let row = match pick {
                Pick::Command(c) => {
                    let mut head = div().flex().items_center().gap(px(5.)).child(
                        div()
                            .font_family(theme::FONT_MONO)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_sm()
                            .text_color(theme::text())
                            .child(SharedString::from(format!("/{}", c.name))),
                    );
                    for chip in Self::param_chips(c, None) {
                        head = head.child(chip);
                    }
                    row.py(px(6.))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(30.))
                                .rounded(px(8.))
                                .bg(if on { theme::accent_soft() } else { theme::ink(0.06) })
                                .border_1()
                                .border_color(theme::edge())
                                .child(
                                    ui::icon(
                                        if c.mod_only { "shield" } else { "square-terminal" },
                                        14.,
                                    )
                                    .text_color(if on { theme::accent() } else { theme::muted() }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .flex_1()
                                .min_w_0()
                                .child(head)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::dim())
                                        .truncate()
                                        .child(c.help()),
                                ),
                        )
                        .when(c.mod_only, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(5.))
                                    .bg(theme::ink(0.06))
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::dim())
                                    .child("MOD"),
                            )
                        })
                }
                Pick::User(c) => {
                    let mut row = row.py(px(5.)).text_sm();
                    for (kind, count) in c.badges.iter().take(3) {
                        if let Some(b) = self.badge(kind, *count, 16., cx) {
                            row = row.child(b);
                        }
                    }
                    row.child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::name_color(c.color.as_deref()))
                            .child(c.name.clone()),
                    )
                }
            };
            rows = rows.child(row);
        }
        list = list.child(rows);
        if any {
            let hint = |key: &'static str, text: SharedString| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(kbd(key))
                    .child(text)
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .mt(px(4.))
                    .px(px(theme::S2))
                    .pt(px(6.))
                    .pb(px(2.))
                    .border_t_1()
                    .border_color(theme::edge())
                    .text_size(px(10.5))
                    .text_color(theme::dim())
                    .child(hint("↑↓", tx!("chat_suggest_navigate", "navigate")))
                    .child(hint("Tab", tx!("chat_suggest_take", "complete")))
                    .child(hint("Esc", tx!("chat_suggest_close", "close"))),
            );
        }
        Some(widgets::pop_in("chat-suggest-pop", list))
    }

    /// Channel points and Kicks, under the message box.
    fn wallet(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let points: SharedString = self
            .points
            .map(format_number_grouped)
            .unwrap_or_else(|| "–".into())
            .into();
        let kicks: SharedString = self
            .kicks
            .map(format_number_grouped)
            .unwrap_or_else(|| "–".into())
            .into();
        let chip = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(26.))
                .px(px(10.))
                .rounded_full()
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .font_family(theme::FONT_MONO)
                .cursor_pointer()
                .hover(|s| {
                    s.bg(theme::glass_fill_hover())
                        .border_color(theme::edge_strong())
                })
        };
        let mut row = div().flex().items_center().gap(px(6.));
        row =
            row.child(
                chip("chat-points")
                    .child(ui::icon("points", 14.).text_color(theme::accent()))
                    .child(points)
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(tx!(
                            "chat_points_rewards",
                            "Channel points rewards"
                        ))
                        .build(window, cx)
                    })
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        panel.open_sheet(Sheet::Rewards, cx)
                    })),
            );
        if let Some((gain, _, seq)) = self.points_pop {
            row = row.child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::accent())
                    .child(SharedString::from(format!("+{gain}")))
                    .with_animation(
                        ("points-pop", seq as usize),
                        Animation::new(Duration::from_millis(500)),
                        |d, t| crate::ui::kit::nudge(d.opacity(t), 0., (1. - t) * 6.),
                    ),
            );
        }
        row.child(
            chip("chat-kicks")
                .child(ui::kicks(15.))
                .child(kicks)
                .tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new(tx!("chat_send_kicks", "Send Kicks"))
                        .build(window, cx)
                })
                .on_click(
                    cx.listener(|panel, _: &ClickEvent, _, cx| panel.open_sheet(Sheet::Gifts, cx)),
                ),
        )
    }

    /// Why the user may not be able to chat (beyond the mode line).
    fn standing_hint(&self) -> Option<SharedString> {
        let me = self.me.as_ref()?;
        if me.can_moderate() {
            return None;
        }
        if self.room.subscribers_mode == Some(true) && !me.is_subscribed() {
            return Some(tx!(
                "chat_hint_subs",
                "Only subscribers can chat right now."
            ));
        }
        if self.room.followers_mode == Some(true) && !me.is_following {
            return Some(tx!("chat_hint_follow", "Follow the channel to chat."));
        }
        if let Some(minutes) = self.follow_wait() {
            return Some(txf!(
                "chat_hint_follower_remaining",
                "%d min remaining to chat",
                minutes
            ));
        }
        if self.room.emotes_mode == Some(true) {
            return Some(tx!("chat_hint_emotes", "Only emotes can be sent."));
        }
        None
    }

    /// Minutes the user still has to have followed before followers-only mode lets them chat.
    pub(super) fn follow_wait(&self) -> Option<i64> {
        if self.room.followers_mode != Some(true) {
            return None;
        }
        let me = self.me.as_ref()?;
        let min = self.room.following_min_duration.unwrap_or(0);
        if me.can_moderate() || !me.is_following || min <= 0 {
            return None;
        }
        let since = me.following_since.as_deref().and_then(parse_iso_millis)?;
        let followed = (now_ms() - since).max(0) / 60_000;
        (followed < min).then(|| (min - followed).max(1))
    }

    /// Subscribers-only mode without a subscription: the box is off.
    pub(super) fn chat_locked(&self) -> bool {
        self.me.as_ref().is_some_and(|me| {
            !me.can_moderate() && self.room.subscribers_mode == Some(true) && !me.is_subscribed()
        })
    }

    /// Why a message can't go out under the chat's modes, checked before sending.
    pub(super) fn mode_block(&self) -> Option<SharedString> {
        let me = self.me.as_ref()?;
        if me.can_moderate() {
            return None;
        }
        if self.room.followers_mode == Some(true)
            && (!me.is_following || self.follow_wait().is_some())
        {
            return Some(tx!(
                "chat_error_followers_only",
                "Chat is for followers only."
            ));
        }
        if self.room.subscribers_mode == Some(true) && !me.is_subscribed() {
            return Some(tx!(
                "chat_error_subscribers_only",
                "Chat is for subscribers only."
            ));
        }
        None
    }

    pub(super) fn composer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !session::signed_in() {
            let root = self.root.clone();
            return div()
                .w_full()
                .p(px(theme::S3))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .h(px(38.))
                        .px(px(theme::S3))
                        .rounded_full()
                        .bg(theme::field())
                        .border_1()
                        .border_color(theme::edge())
                        .text_sm()
                        .text_color(theme::dim())
                        .child(ui::icon("lock", 14.).text_color(theme::dim()))
                        .child(tx!("chat_sign_in_hint", "Sign in to chat.")),
                )
                .child(
                    widgets::primary_button_icon(
                        "chat-sign-in",
                        Some("circle-user"),
                        tx!("chat_sign_in", "Sign in"),
                    )
                    .w_full()
                    .on_click(move |_, _, cx| go(&root, Route::Login, cx)),
                )
                .into_any_element();
        }
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(theme::S2));
        // Something over the reply card (it sits flush with the top edge when it is first).
        let mut above = false;
        if let Some(ban) = self.active_ban() {
            let text = if ban.permanent {
                tx!("chat_you_banned", "You are banned from this chat.")
            } else {
                let left = ban
                    .until_ms
                    .map(|t| kciktv_core::format::format_remaining(t - now_ms()))
                    .unwrap_or_default();
                txf!("chat_you_timed_out", "You are timed out (%s left).", left)
            };
            let mut banner = div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(text));
            if let Some(reason) = ban.reason {
                banner = banner.child(div().text_xs().text_color(theme::muted()).child(txf!(
                    "chat_ban_reason_value",
                    "Reason: %s",
                    reason
                )));
            }
            col = col.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::S2))
                    .relative()
                    .p(px(theme::S3))
                    .rounded(px(theme::R_MD))
                    .bg(super::tinted_fill(0xff5a5c))
                    .border_1()
                    .border_color(gpui::Rgba {
                        a: 0.35,
                        ..theme::danger()
                    })
                    .child(super::tint_rim(theme::R_MD, 0xff5a5c))
                    .text_sm()
                    .child(ui::icon("ban", 16.).text_color(theme::danger()))
                    .child(banner),
            );
            return col.child(self.wallet(cx)).into_any_element();
        }
        if let (Some(rules), false) = (self.rules.clone(), self.rules_agreed) {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S2))
                    .relative()
                    .p(px(theme::S3))
                    .rounded(px(theme::R_MD))
                    .bg(theme::glass_fill())
                    .border_1()
                    .border_color(theme::edge_strong())
                    .child(theme::rim(theme::R_MD))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .child(ui::icon("book-open", 16.).text_color(theme::accent()))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tx!("chat_rules", "Chat rules")),
                            ),
                    )
                    .child(
                        div()
                            .id("rules-gate")
                            .max_h(px(150.))
                            .overflow_y_scroll()
                            .text_xs()
                            .text_color(theme::muted())
                            .child({
                                let panel = cx.weak_entity();
                                super::links::linkified(
                                    "rules-gate-text",
                                    &rules,
                                    move |url, _, cx| {
                                        let _ =
                                            panel.update(cx, |panel, cx| panel.open_link(url, cx));
                                    },
                                )
                            }),
                    )
                    .child(
                        widgets::primary_button_icon(
                            "rules-agree",
                            Some("check"),
                            tx!("chat_agree", "I agree"),
                        )
                        .w_full()
                        .on_click(
                            cx.listener(|panel, _: &ClickEvent, _, cx| panel.agree_rules(cx)),
                        ),
                    ),
            );
            return col.into_any_element();
        }
        if let Some(hint) = self.standing_hint() {
            above = true;
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px_1()
                    .text_xs()
                    .text_color(theme::warning())
                    .child(ui::icon("triangle-alert", 12.).text_color(theme::warning()))
                    .child(hint),
            );
        }
        if let Some(e) = self.send_error.clone() {
            above = true;
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px_1()
                    .text_xs()
                    .text_color(theme::danger())
                    .child(ui::icon("circle-alert", 12.).text_color(theme::danger()))
                    .child(e),
            );
        }
        if let Some(banner) = self.celebration_banner(cx) {
            above = true;
            col = col.child(banner);
        }
        if let Some(bar) = self.celebration_context(cx) {
            above = true;
            col = col.child(bar);
        }
        let value = self.input.read(cx).value().to_string();
        if let Some(list) = self.suggestions(&value, cx) {
            above = true;
            col = col.child(list);
        }
        if let Some(r) = self.reply.clone() {
            // A band across the composer: who's answered, then their whole message (emotes and all, wrapped).
            let tokens = super::tokenize(&kciktv_core::chat::tokenize_content(&r.content), None);
            let size = self.view.size;
            let message = self.tokens_into(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(3.))
                    .w_full()
                    .min_w_0()
                    .text_size(px(size))
                    .line_height(px((size * 1.5).round()))
                    .text_color(theme::muted()),
                &tokens,
                ("reply-bar-link", 0),
                (size * 1.5).round(),
                false,
                cx,
            );
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .min_w_0()
                    // Edge to edge, square: joined to the chat above and the composer under it.
                    .mx(px(-theme::S2))
                    .when(!above, |d| d.mt(px(-theme::S2)))
                    .pl(px(theme::S3))
                    .pr(px(6.))
                    .pt(px(6.))
                    .pb(px(theme::S2))
                    .bg(theme::sheen(0.04))
                    .border_t_1()
                    .border_b_1()
                    .border_color(theme::edge())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_xs()
                            .text_color(theme::muted())
                            .child(
                                ui::icon("reply", 13.)
                                    .flex_none()
                                    .text_color(theme::accent()),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(txf!(
                                "replying_to",
                                "Replying to %s",
                                format!("@{}", r.sender_username)
                            )))
                            .child(
                                div()
                                    .id("reply-cancel")
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(22.))
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::hover()))
                                    .child(ui::icon("x", 14.).text_color(theme::muted()))
                                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                        panel.reply = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(message),
            );
        }
        if let Some(bar) = self.quick_bar(cx) {
            col = col.child(bar);
        }
        let slow = self.slow_wait();
        let send: AnyElement = if self.sending {
            div()
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .child(ui::spinner("chat-sending", 16.))
                .into_any_element()
        } else if let Some(wait) = slow {
            div()
                .h(px(32.))
                .px(px(theme::S2))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded_full()
                .bg(theme::ink(0.08))
                .text_xs()
                .font_family(theme::FONT_MONO)
                .text_color(theme::warning())
                .child(ui::icon("timer", 13.).text_color(theme::warning()))
                .child(SharedString::from(format!("{wait}s")))
                .into_any_element()
        } else {
            let ready = !value.trim().is_empty();
            div()
                .id("chat-send")
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .when(ready, |d| {
                    d.bg(theme::accent_fill())
                        .shadow(theme::accent_glow())
                        .hover(|s| s.bg(theme::accent_fill_hover()))
                })
                .when(!ready, |d| d.hover(|s| s.bg(theme::hover())))
                .child(ui::icon("send", 15.).text_color(if ready {
                    theme::on_accent()
                } else {
                    theme::dim()
                }))
                .tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new(tx!("chat_send", "Send"))
                        .build(window, cx)
                })
                .on_click(cx.listener(|panel, _: &ClickEvent, window, cx| panel.send(window, cx)))
                .into_any_element()
        };
        let count = value.chars().count();
        // The room's modes as small icons in the field, hidden while typing; hover lists them.
        let modes = if value.is_empty() {
            chat_modes(&self.room)
        } else {
            Vec::new()
        };
        let modes_badge =
            (!modes.is_empty()).then(|| {
                let icons: Vec<&'static str> = modes.iter().map(|(icon, _)| *icon).collect();
                div()
                    .id("chat-modes")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(3.))
                    .h(px(26.))
                    .px(px(7.))
                    .rounded_full()
                    .hover(|s| s.bg(theme::hover()))
                    .children(
                        icons
                            .into_iter()
                            .map(|icon| ui::icon(icon, 13.).text_color(theme::muted())),
                    )
                    .tooltip(move |window, cx| {
                        let lines = modes.clone();
                        gpui_component::tooltip::Tooltip::element(move |_, _| {
                            div().flex().flex_col().gap(px(4.)).py(px(4.)).children(
                                lines.iter().map(|(icon, label)| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_xs()
                                        .child(ui::icon(icon, 12.).text_color(theme::muted()))
                                        .child(label.clone())
                                }),
                            )
                        })
                        .build(window, cx)
                    })
            });
        col.child(
            // A sunken glass field, with the emote and send buttons in a small glass pill inside it.
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(2.))
                .h(px(44.))
                .pl(px(8.))
                .pr(px(4.))
                .rounded_full()
                .bg(theme::field())
                .border_1()
                .border_color(theme::edge_strong())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        // Before the box's own keys: the suggestions menu, then what was sent.
                        .capture_action(cx.listener(
                            |panel, _: &gpui_component::input::MoveUp, window, cx| {
                                if panel.suggest_move(false, cx)
                                    || panel.sent_step(true, window, cx)
                                {
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .capture_action(cx.listener(
                            |panel, _: &gpui_component::input::MoveDown, window, cx| {
                                if panel.suggest_move(true, cx)
                                    || panel.sent_step(false, window, cx)
                                {
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .capture_action(cx.listener(
                            |panel, _: &gpui_component::input::IndentInline, window, cx| {
                                if panel.suggest_take(false, window, cx) {
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .capture_action(cx.listener(
                            |panel, _: &gpui_component::input::Enter, window, cx| {
                                if panel.suggest_take(true, window, cx) {
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .capture_action(cx.listener(
                            |panel, _: &gpui_component::input::Escape, _, cx| {
                                if panel.suggest_close(cx) {
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        // Before the box's own Backspace: a whole emote name goes at once.
                        .capture_action(cx.listener(
                            |panel, _: &gpui_component::input::Backspace, window, cx| {
                                if panel.delete_emote_before_cursor(window, cx) {
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            },
                        ))
                        .child(
                            Input::new(&self.input)
                                .appearance(false)
                                .h(px(38.))
                                .disabled(self.chat_locked() && !self.celebrating),
                        ),
                )
                .children(modes_badge)
                .children(self.celebration_button(cx))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(2.))
                        .p(px(2.))
                        .rounded_full()
                        .bg(theme::glass_fill())
                        .border_1()
                        .border_color(theme::edge())
                        .child(self.emote_picker(cx))
                        .child(send),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(self.wallet(cx))
                .when(count > 400, |d| {
                    d.child(
                        div()
                            .px_1()
                            .text_xs()
                            .font_family(theme::FONT_MONO)
                            .text_color(if count > super::MAX_LEN {
                                theme::danger()
                            } else {
                                theme::dim()
                            })
                            .child(SharedString::from(format!("{count}/{}", super::MAX_LEN))),
                    )
                }),
        )
        .into_any_element()
    }

    pub(super) fn agree_rules(&mut self, cx: &mut Context<Self>) {
        if let (Some(slug), Some(rules)) = (self.slug(), self.rules.as_deref()) {
            state::agree_rules(&slug, rules);
        }
        self.rules_agreed = true;
        if self.sheet == Some(Sheet::Rules) {
            self.sheet = None;
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emote_names_become_tags() {
        let names: HashMap<String, i64> = [("KEKW".to_string(), 1), ("LUL".to_string(), 2)].into();
        assert_eq!(
            tag_emotes("hi KEKW KEKW there", &names),
            "hi [emote:1:KEKW][emote:1:KEKW] there"
        );
        assert_eq!(
            tag_emotes("KEKWW kekw [emote:9:X] LUL", &names),
            "KEKWW kekw [emote:9:X][emote:2:LUL]"
        );
        assert_eq!(tag_emotes("a  b", &names), "a  b");
        assert_eq!(tag_id("[emote:37226:KEKW]"), Some(37226));
        assert_eq!(byte_at_utf16("aé😀b", 4), "aé😀".len());
    }

    #[test]
    fn kick_error_codes_are_named() {
        assert!(send_error_text("BANNED_USER_ERROR").1);
        assert!(!send_error_text("SLOW_MODE_ERROR").1);
        assert!(send_error_text("weird").0.contains("weird"));
    }
}

/// The chat's emote clock as the picker uses it.
struct Clock<'a> {
    /// The clock's time; `None` with animated emotes turned off.
    ms: Option<u64>,
    /// Set when something drawn moves (the clock then ticks again).
    moving: &'a std::cell::Cell<bool>,
    scroll: gpui::ScrollHandle,
}

impl Clock<'_> {
    /// The emote at `url` (bytes `image`), at the clock's frame when `moves` (GPUI draws only a WebP's first frame).
    fn picture(
        &self,
        url: &str,
        image: std::sync::Arc<gpui::Image>,
        moves: bool,
        size: f32,
        panel: &gpui::Entity<ChatPanel>,
        cx: &mut gpui::App,
    ) -> Option<gpui::Img> {
        // Standing still (or while its frames decode): a small still of it, never the moving original (GPUI would
        // decode all of its frames at full size); the original only for a still picture not shrunk yet.
        let still = |cx: &mut gpui::App| images::still(url, size, cx).map(img);
        let Some(ms) = self.ms.filter(|_| moves) else {
            return still(cx);
        };
        let panel = panel.downgrade();
        match frames::get(url, &image, images::small_side(size), cx, move |cx| {
            drop(panel.update(cx, |_, cx| cx.notify()))
        }) {
            frames::Got::Ready(frames) => {
                if frames.moves() {
                    self.moving.set(true);
                }
                Some(img(frames.at(ms)))
            }
            frames::Got::Pending | frames::Got::Failed => still(cx),
        }
    }
}

/// The picker grid's cells: 42 px with a 2 px gap; its height in sight.
const CELL: f32 = 42.;
const CELL_GAP: f32 = 2.;
const GRID_H: f32 = 232.;
/// The Unicode emoji tab's grid: the emote grid's height less its search field and group tabs.
pub(super) const EMOJI_GRID_H: f32 = GRID_H - 74.;
/// The subscribers' section header's height (about).
const SECTION_H: f32 = 30.;

/// The emotes' tabs and grid (the dock's body); clicks reach the panel through `panel`.
fn emote_grid(
    panel: gpui::Entity<ChatPanel>,
    tabs: Vec<EmoteTab>,
    tab: usize,
    clock: Clock<'_>,
    emoji: gpui::Entity<crate::chat::emoji_picker::EmojiPicker>,
    cx: &mut gpui::App,
) -> AnyElement {
    if tabs.is_empty() {
        return div()
            .w(px(320.))
            .child(widgets::state(
                "smile",
                theme::muted(),
                tx!("chat_no_emotes", "No emotes yet"),
                None,
                None,
            ))
            .into_any_element();
    }
    // Icon tabs: the picked one lit on a soft fill, the rest dimmed; names in tooltips.
    let mut tab_row = div()
        .id("emote-tabs")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .pb(px(theme::S2))
        .mb(px(theme::S2))
        .border_b_1()
        .border_color(theme::edge())
        .overflow_x_scroll();
    let mut emotes = Vec::new();
    let mut unicode = false;
    for (i, t) in tabs.into_iter().enumerate() {
        let on = i == tab;
        if on {
            emotes = t.emotes;
            unicode = t.unicode;
        }
        let face: AnyElement = match &t.icon {
            TabIcon::Glyph(name) => ui::icon(name, 18.)
                .text_color(theme::text())
                .into_any_element(),
            TabIcon::Text(text) => crate::chat::emoji_picker::emoji_text(*text, 18.).into_any_element(),
            TabIcon::Avatar(url) => widgets::avatar(url, 24., cx).into_any_element(),
            TabIcon::Emote(url) => match images::get_small(url, 24., cx)
                .and_then(|image| clock.picture(url, image, true, 24., &panel, cx))
            {
                Some(picture) => picture
                    .size(px(24.))
                    .object_fit(gpui::ObjectFit::Contain)
                    .into_any_element(),
                None => ui::skeleton(("emote-tab-sk", i), px(22.), px(22.), 4.).into_any_element(),
            },
        };
        let name = t.name;
        let panel = panel.clone();
        tab_row = tab_row.child(
            div()
                .id(("emote-tab", i))
                .flex_none()
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .cursor_pointer()
                .when(on, |d| d.bg(theme::ink(0.10)))
                .when(!on, |d| {
                    d.opacity(0.5).hover(|s| s.opacity(0.85).bg(theme::hover()))
                })
                .child(face)
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(name.clone()).build(window, cx)
                })
                .on_click(move |_, _, cx| {
                    panel.update(cx, |p, cx| {
                        p.emote_tab = i;
                        cx.notify();
                    });
                }),
        );
    }
    if unicode {
        return widgets::pop_in(
            "emote-picker-pop",
            div().w_full().flex().flex_col().child(tab_row).child(emoji),
        )
        .into_any_element();
    }
    // Everyone's emotes, then the subscribers' in their own section.
    let mut grid = div().flex().flex_wrap().gap(px(2.));
    let (open, subs): (Vec<_>, Vec<_>) = emotes.into_iter().partition(|e| !e.sub_only);
    let mut header = false;
    let host = panel.clone();
    let scrolled = panel.clone();
    // Only the emotes in sight (and a row around) move: a picker of hundreds of animated emotes would
    // otherwise hold every frame of each. Where each cell is, from the grid's width.
    let width = f32::from(clock.scroll.bounds().size.width);
    let per_row = if width > CELL {
        (((width + CELL_GAP) / (CELL + CELL_GAP)).floor() as usize).max(1)
    } else {
        0
    };
    let top = -f32::from(clock.scroll.offset().y);
    let (mut y, mut col) = (0f32, 0usize);
    for (i, e) in open.into_iter().chain(subs).enumerate() {
        if e.sub_only && !header {
            if col > 0 {
                y += CELL + CELL_GAP;
                col = 0;
            }
            y += SECTION_H;
        }
        if per_row > 0 && col == per_row {
            y += CELL + CELL_GAP;
            col = 0;
        }
        col += 1;
        let in_sight = if per_row == 0 {
            i < 48
        } else {
            y + CELL >= top - CELL && y <= top + GRID_H + CELL
        };
        if e.sub_only && !header {
            header = true;
            grid = grid.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(4.))
                    .pt(px(if i == 0 { 0. } else { 8. }))
                    .pb(px(4.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::muted())
                    .child(ui::icon("star", 12.).text_color(theme::accent()))
                    .child(tx!("emote_section_subscribers_only", "Subscriber Only"))
                    .child(div().flex_1().h(px(1.)).bg(theme::edge())),
            );
        }
        let panel = panel.clone();
        let locked = e.locked;
        let tip: SharedString = if locked {
            format!(
                "{} · {}",
                e.name,
                tx!(
                    "emote_available_only_for_subscribers",
                    "This emote is only available for subscribers"
                )
            )
            .into()
        } else if e.sub_only {
            format!(
                "{} {}",
                e.name,
                tx!("emote_subscriber_only_suffix", " (Subscribers Only)").trim()
            )
            .into()
        } else {
            e.name.clone().into()
        };
        let name = e.name.clone();
        let (send_name, send_panel) = (e.name.clone(), panel.clone());
        let mut cell = div()
            .id(("emote", i))
            .group("emote-cell")
            .relative()
            .size(px(42.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .hover(|s| s.bg(theme::hover()))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
            .on_click(move |_, window, cx| {
                panel.update(cx, |p, cx| {
                    if locked {
                        p.flash(
                            tx!(
                                "emote_available_only_for_subscribers",
                                "This emote is only available for subscribers"
                            ),
                            true,
                        );
                        cx.notify();
                    } else {
                        p.insert_emote(&name, window, cx);
                    }
                });
            })
            // Right-click: straight to the chat (a locked one can't be sent).
            .on_mouse_down(gpui::MouseButton::Right, move |_, window, cx| {
                cx.stop_propagation();
                if !locked {
                    send_panel.update(cx, |p, cx| p.send_now(&send_name, window, cx));
                }
            });
        cell = if locked {
            cell.cursor_not_allowed()
        } else {
            cell.cursor_pointer()
        };
        let picture = images::get_small(&e.url, 38., cx)
            .and_then(|image| clock.picture(&e.url, image, in_sight, 38., &host, cx));
        cell = match picture {
            // Grows inside its fixed cell on hover: no layout shift.
            Some(picture) if locked => cell.child(picture.size(px(30.)).opacity(0.4)),
            Some(picture) => cell.child(
                picture
                    .size(px(30.))
                    .group_hover("emote-cell", |s| s.size(px(38.))),
            ),
            None => cell.child(ui::skeleton(("emote-sk", i), px(28.), px(28.), 4.)),
        };
        if locked {
            cell = cell.child(
                div()
                    .absolute()
                    .right(px(2.))
                    .bottom(px(2.))
                    .size(px(15.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(theme::ink(0.12))
                    .child(ui::icon("lock", 9.).text_color(theme::text())),
            );
        }
        grid = grid.child(cell);
    }
    widgets::pop_in(
        "emote-picker-pop",
        div().w_full().flex().flex_col().child(tab_row).child(
            div()
                .id("emote-grid")
                .h(px(GRID_H))
                .overflow_y_scroll()
                .track_scroll(&clock.scroll)
                // Scrolled: the emotes now in sight start moving.
                .on_scroll_wheel(move |_, _, cx| scrolled.update(cx, |_, cx| cx.notify()))
                .child(grid),
        ),
    )
    .into_any_element()
}
