//! The filter bar over stream lists: the sort as a segmented control, languages (and the category on
//! Browse) as dropdowns.

use crate::{ui::theme, ui};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Corner, Div, ElementId, FontWeight, SharedString, Stateful, Window, div, px,
};
use gpui_component::Selectable;
use gpui_component::popover::Popover;
use std::rc::Rc;

/// A language's own name ("Türkçe"), or its code in capitals when unknown.
pub fn language_name(code: &str) -> SharedString {
    let name = match code {
        "en" => "English",
        "es" => "Español",
        "pt" => "Português",
        "de" => "Deutsch",
        "fr" => "Français",
        "tr" => "Türkçe",
        "ar" => "العربية",
        "ru" => "Русский",
        "it" => "Italiano",
        "pl" => "Polski",
        "nl" => "Nederlands",
        "ja" => "日本語",
        "ko" => "한국어",
        "zh" => "中文",
        "hi" => "हिन्दी",
        "id" => "Bahasa Indonesia",
        "sv" => "Svenska",
        "uk" => "Українська",
        "ro" => "Română",
        "cs" => "Čeština",
        "el" => "Ελληνικά",
        "hu" => "Magyar",
        "fi" => "Suomi",
        "da" => "Dansk",
        "no" => "Norsk",
        "th" => "ไทย",
        "vi" => "Tiếng Việt",
        "fa" => "فارسی",
        "he" => "עברית",
        _ => return SharedString::from(code.to_uppercase()),
    };
    SharedString::from(name)
}

/// The offered content languages (Kick's common ones), in picker order.
pub fn content_languages() -> Vec<String> {
    crate::pages::settings::LANGUAGES
        .iter()
        .map(|(code, _)| code.to_string())
        .collect()
}

/// The global content languages (empty: all); pages follow them unless told otherwise.
pub fn global_languages() -> Vec<String> {
    crate::pages::settings::get().languages
}

/// Makes `languages` the global choice and redraws; pages that follow it reload.
pub fn set_global_languages(languages: Vec<String>, cx: &mut App) {
    crate::pages::settings::update(|s| s.languages = languages);
    cx.refresh_windows();
}

/// The language for what takes only one (drop streams): the first chosen; with all, the app's own when it is
/// a content language, else English.
pub fn primary_language() -> String {
    primary_of(&global_languages(), crate::system::i18n::language())
}

fn primary_of(chosen: &[String], app_language: &str) -> String {
    match chosen.first() {
        Some(first) => first.clone(),
        None if content_languages().iter().any(|c| c == app_language) => app_language.to_string(),
        None => "en".to_string(),
    }
}

/// `chosen` with `code` moved to the front, making it primary.
pub fn with_primary(mut chosen: Vec<String>, code: &str) -> Vec<String> {
    if let Some(at) = chosen.iter().position(|c| c == code) {
        let code = chosen.remove(at);
        chosen.insert(0, code);
    }
    chosen
}

pub fn primary_tag() -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(1.))
        .rounded_full()
        .bg(theme::selected())
        .text_color(theme::accent())
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(crate::system::i18n::t("lang_primary"))
}

/// "All languages", one language's name, or "Türkçe +2".
pub fn languages_summary(languages: &[String]) -> SharedString {
    match languages {
        [] => crate::system::i18n::t("all_languages"),
        [one] => language_name(one),
        [first, rest @ ..] => {
            SharedString::from(format!("{} +{}", language_name(first), rest.len()))
        }
    }
}

/// Every content language plus any chosen one not among them.
fn language_items(chosen: &[String]) -> Vec<(String, SharedString)> {
    let mut codes = content_languages();
    for code in chosen {
        if !codes.contains(code) {
            codes.push(code.clone());
        }
    }
    codes
        .into_iter()
        .map(|c| {
            let name = language_name(&c);
            (c, name)
        })
        .collect()
}

/// A page's language dropdown; `own` is `None` when following the global choice, which `on_change` also reports.
pub fn language_picker(
    id: &'static str,
    own: Option<Vec<String>>,
    on_change: impl Fn(Option<Vec<String>>, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let global = global_languages();
    let shown = own.clone().unwrap_or_else(|| global.clone());
    let follow = Follow {
        label: SharedString::from(format!(
            "{} · {}",
            crate::system::i18n::t("lang_follow_global"),
            languages_summary(&global)
        )),
        active: own.is_none(),
    };
    picker_with(
        id,
        "languages",
        crate::system::i18n::t("all_languages"),
        language_items(&shown),
        shown,
        true,
        Some(follow),
        move |pick, window, cx| on_change(pick, window, cx),
    )
}

/// The "use the global choice" entry of a picker.
struct Follow {
    label: SharedString,
    active: bool,
}

/// The sort on the left, dropdowns and the layout toggle on the right, wrapping when narrow.
pub fn bar() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(theme::S3))
        .mb(px(theme::S4))
}

/// A segmented control: a sunken track with the current choice raised.
pub fn segments(
    prefix: &'static str,
    labels: &[SharedString],
    icons: &[&'static str],
    current: usize,
    on_pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let mut track = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded_full()
        .bg(theme::field())
        .border_1()
        .border_color(theme::edge());
    for (i, label) in labels.iter().enumerate() {
        let active = i == current;
        let pick = on_pick.clone();
        let mut segment = div()
            .id((prefix, i))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(30.))
            .px(px(14.))
            .rounded_full()
            .text_sm()
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .cursor_pointer()
            .on_click(move |_, window, cx| pick(i, window, cx));
        segment = if active {
            segment
                .bg(theme::glass_fill_hover())
                .border_1()
                .border_color(theme::edge_strong())
                .text_color(theme::text())
        } else {
            segment
                .text_color(theme::muted())
                .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
        };
        if let Some(icon) = icons.get(i) {
            segment = segment.child(ui::icon(icon, 14.).text_color(if active {
                theme::accent()
            } else {
                theme::muted()
            }));
        }
        track = track.child(segment.child(label.clone()));
    }
    track
}

/// The button that opens a picker: icon, current choice, chevron.
#[derive(IntoElement)]
struct Trigger {
    id: ElementId,
    icon: &'static str,
    label: SharedString,
    /// Something other than "all" is chosen.
    narrowed: bool,
    open: bool,
}

impl Selectable for Trigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Trigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let lit = self.narrowed || self.open;
        let base: Stateful<Div> = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(36.))
            .pl(px(12.))
            .pr(px(10.))
            .rounded_full()
            .border_1()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer();
        let base = if self.open {
            base.bg(theme::glass_fill_hover())
                .border_color(theme::edge_strong())
        } else {
            base.bg(theme::field())
                .border_color(theme::edge())
                .hover(|s| {
                    s.bg(theme::glass_fill_hover())
                        .border_color(theme::edge_strong())
                })
        };
        base.child(ui::icon(self.icon, 15.).text_color(if lit {
            theme::accent()
        } else {
            theme::muted()
        }))
        .child(
            div()
                .max_w(px(220.))
                .truncate()
                .text_color(if self.narrowed {
                    theme::text()
                } else {
                    theme::muted()
                })
                .child(self.label),
        )
        .child(ui::icon("chevron-down", 14.).text_color(theme::muted()))
    }
}

/// A dropdown of `items` (key, label); `selected` empty means "all". With `multi`, picks toggle and the menu
/// stays open.
#[allow(clippy::too_many_arguments)]
pub fn picker(
    id: &'static str,
    icon: &'static str,
    all_label: SharedString,
    items: Vec<(String, SharedString)>,
    selected: Vec<String>,
    multi: bool,
    on_change: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
) -> AnyElement {
    picker_with(
        id,
        icon,
        all_label,
        items,
        selected,
        multi,
        None,
        move |pick, window, cx| on_change(pick.unwrap_or_default(), window, cx),
    )
}

/// [`picker`], optionally with a first "use the global choice" entry that reports `None`.
#[allow(clippy::too_many_arguments)]
fn picker_with(
    id: &'static str,
    icon: &'static str,
    all_label: SharedString,
    items: Vec<(String, SharedString)>,
    selected: Vec<String>,
    multi: bool,
    follow: Option<Follow>,
    on_change: impl Fn(Option<Vec<String>>, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let following = follow.as_ref().is_some_and(|f| f.active);
    let names: Vec<SharedString> = items
        .iter()
        .filter(|(k, _)| selected.contains(k))
        .map(|(_, l)| l.clone())
        .collect();
    let label = match names.as_slice() {
        [] => all_label.clone(),
        [one] => one.clone(),
        [first, rest @ ..] => SharedString::from(format!("{first} +{}", rest.len())),
    };
    let trigger = Trigger {
        id: ElementId::from((id, 0usize)),
        icon,
        label,
        narrowed: !selected.is_empty(),
        open: false,
    };
    let follow = follow.map(|f| f.label);
    let on_change = Rc::new(on_change);
    Popover::new(id)
        .appearance(false)
        .anchor(Corner::TopRight)
        .trigger(trigger)
        .content(move |_, _, cx| {
            let popover = cx.entity();
            let mut list = div()
                .id((id, 1usize))
                .flex()
                .flex_col()
                .gap(px(2.))
                .max_h(px(420.))
                .overflow_y_scroll();
            let row = |key: usize, text: SharedString, ticked: bool| {
                div()
                    .id((id, key + 10))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(theme::R_MD))
                    .text_sm()
                    .cursor_pointer()
                    .text_color(if ticked {
                        theme::text()
                    } else {
                        theme::muted()
                    })
                    .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .child(div().size(px(16.)).flex_none().when(ticked, |d| {
                        d.child(ui::icon("check", 16.).text_color(theme::accent()))
                    }))
            };
            if let Some(label) = follow.clone() {
                let change = on_change.clone();
                let popover = popover.clone();
                list = list.child(row(1000, label, following).on_click(move |_, window, cx| {
                    change(None, window, cx);
                    popover.update(cx, |p, cx| p.dismiss(window, cx));
                }));
            }
            {
                let change = on_change.clone();
                let popover = popover.clone();
                list = list.child(
                    row(0, all_label.clone(), !following && selected.is_empty()).on_click(
                        move |_, window, cx| {
                            change(Some(Vec::new()), window, cx);
                            popover.update(cx, |p, cx| p.dismiss(window, cx));
                        },
                    ),
                );
            }
            list = list.child(div().h(px(1.)).mx(px(6.)).my(px(3.)).bg(theme::edge()));
            for (i, (key, text)) in items.iter().enumerate() {
                let ticked = !following && selected.contains(key);
                let change = on_change.clone();
                let popover = popover.clone();
                let key = key.clone();
                let selected = selected.clone();
                list = list.child(row(i + 1, text.clone(), ticked).on_click(
                    move |_, window, cx| {
                        let next = if multi {
                            let mut next = selected.clone();
                            if let Some(at) = next.iter().position(|k| *k == key) {
                                next.remove(at);
                            } else {
                                next.push(key.clone());
                            }
                            next
                        } else {
                            vec![key.clone()]
                        };
                        change(Some(next), window, cx);
                        if !multi {
                            popover.update(cx, |p, cx| p.dismiss(window, cx));
                        }
                    },
                ));
            }
            crate::ui::widgets::pop_in(
                (id, 2usize),
                theme::menu_pane()
                    .relative()
                    .child(theme::rim(theme::R_FLOAT))
                    .w(px(264.))
                    .p(px(6.))
                    .child(list),
            )
        })
        .into_any_element()
}

/// A dropdown choosing one of `items`; a pick closes it.
pub fn choice_menu<T: Copy + PartialEq + 'static>(
    id: &'static str,
    icon: &'static str,
    current: T,
    items: Vec<(T, SharedString)>,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let label = items
        .iter()
        .find(|(v, _)| *v == current)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    let trigger = Trigger {
        id: ElementId::from((id, 0usize)),
        icon,
        label,
        narrowed: true,
        open: false,
    };
    let on_pick = Rc::new(on_pick);
    Popover::new(id)
        .appearance(false)
        .anchor(Corner::TopLeft)
        .trigger(trigger)
        .content(move |_, _, cx| {
            let popover = cx.entity();
            let mut list = div()
                .id((id, 1usize))
                .flex()
                .flex_col()
                .gap(px(2.))
                .max_h(px(420.))
                .overflow_y_scroll();
            for (i, (value, text)) in items.iter().enumerate() {
                let (value, ticked) = (*value, *value == current);
                let pick = on_pick.clone();
                let popover = popover.clone();
                list = list.child(
                    div()
                        .id((id, i + 10))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(32.))
                        .px(px(10.))
                        .rounded(px(theme::R_MD))
                        .text_sm()
                        .cursor_pointer()
                        .text_color(if ticked {
                            theme::text()
                        } else {
                            theme::muted()
                        })
                        .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                        .child(div().flex_1().min_w_0().truncate().child(text.clone()))
                        .child(div().size(px(16.)).flex_none().when(ticked, |d| {
                            d.child(ui::icon("check", 16.).text_color(theme::accent()))
                        }))
                        .on_click(move |_, window, cx| {
                            pick(value, window, cx);
                            popover.update(cx, |p, cx| p.dismiss(window, cx));
                        }),
                );
            }
            crate::ui::widgets::pop_in(
                (id, 2usize),
                theme::menu_pane()
                    .relative()
                    .child(theme::rim(theme::R_FLOAT))
                    .w(px(230.))
                    .mt(px(4.))
                    .p(px(6.))
                    .child(list),
            )
        })
        .into_any_element()
}

/// The top bar's language button, lit while its menu is open.
#[derive(IntoElement)]
struct IconTrigger {
    open: bool,
}

impl Selectable for IconTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for IconTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id("language-menu-button")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(34.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(self.open, |d| d.bg(theme::selected()))
            .hover(|s| s.bg(theme::hover()))
            .active(|s| s.bg(theme::pressed()))
            .tooltip(|window, cx| {
                gpui_component::tooltip::Tooltip::new(crate::system::i18n::t("language_menu"))
                    .build(window, cx)
            })
            .child(ui::icon("languages", 18.).text_color(if self.open {
                theme::accent()
            } else {
                theme::muted()
            }))
    }
}

/// The top bar's language menu: the app's language and the global content languages pages follow.
pub fn language_menu() -> AnyElement {
    Popover::new("language-menu")
        .appearance(false)
        .anchor(Corner::TopRight)
        .trigger(IconTrigger { open: false })
        .content(|_, _, _| {
            let row = |id: ElementId, text: AnyElement, ticked: bool| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(px(theme::R_MD))
                    .text_sm()
                    .cursor_pointer()
                    .text_color(if ticked {
                        theme::text()
                    } else {
                        theme::muted()
                    })
                    .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                    .child(text)
                    .child(div().size(px(16.)).flex_none().when(ticked, |d| {
                        d.child(ui::icon("check", 16.).text_color(theme::accent()))
                    }))
            };
            let label = |text: SharedString| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(text)
                    .into_any_element()
            };
            let heading = |icon: &'static str, text: SharedString| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(4.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::dim())
                    .child(ui::icon(icon, 13.).text_color(theme::dim()))
                    .child(text)
            };
            let saved = crate::system::i18n::saved_choice();
            let mut app = div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(heading("monitor", crate::system::i18n::t("settings_ui_language")));
            app = app.child(
                row(
                    ElementId::from(("ui-lang", 0usize)),
                    label(crate::system::i18n::t("settings_language_system")),
                    saved.is_none(),
                )
                .on_click(|_, _, cx| crate::system::i18n::switch("system", cx)),
            );
            for (i, (code, name)) in crate::system::i18n::LANGUAGES.iter().enumerate() {
                let ticked = saved.as_deref() == Some(*code);
                app = app.child(
                    row(
                        ElementId::from(("ui-lang", i + 1)),
                        label(SharedString::from(*name)),
                        ticked,
                    )
                    .on_click(move |_, _, cx| crate::system::i18n::switch(code, cx)),
                );
            }
            // Any number of content languages; the first chosen is primary (a star makes another one primary).
            let chosen = global_languages();
            let mut content = div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(heading("radio", crate::system::i18n::t("content_language")));
            content = content.child(
                row(
                    ElementId::from(("content-lang", 0usize)),
                    label(crate::system::i18n::t("all_languages")),
                    chosen.is_empty(),
                )
                .on_click(|_, _, cx| set_global_languages(Vec::new(), cx)),
            );
            for (i, code) in content_languages().into_iter().enumerate() {
                let at = chosen.iter().position(|c| *c == code);
                let mut name = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_1()
                    .min_w_0()
                    .child(div().min_w_0().truncate().child(language_name(&code)));
                match at {
                    Some(0) if chosen.len() > 1 => name = name.child(primary_tag()),
                    Some(_) => {
                        let chosen = chosen.clone();
                        let code = code.clone();
                        name = name.child(
                            div()
                                .id(("content-lang-star", i))
                                .flex_none()
                                .p(px(3.))
                                .rounded(px(theme::R_SM))
                                .text_color(theme::dim())
                                .hover(|s| s.bg(theme::hover()).text_color(theme::accent()))
                                .child(ui::icon("star", 13.))
                                .tooltip(|window, cx| {
                                    gpui_component::tooltip::Tooltip::new(crate::system::i18n::t(
                                        "lang_make_primary",
                                    ))
                                    .build(window, cx)
                                })
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    set_global_languages(with_primary(chosen.clone(), &code), cx)
                                }),
                        );
                    }
                    None => {}
                }
                let chosen = chosen.clone();
                content = content.child(
                    row(
                        ElementId::from(("content-lang", i + 1)),
                        name.into_any_element(),
                        at.is_some(),
                    )
                    .on_click(move |_, _, cx| {
                        let mut next = chosen.clone();
                        if let Some(at) = next.iter().position(|c| *c == code) {
                            next.remove(at);
                        } else {
                            next.push(code.clone());
                        }
                        set_global_languages(next, cx)
                    }),
                );
            }
            let primary = primary_language();
            content = content.child(
                div()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(4.))
                    .text_xs()
                    .line_height(gpui::relative(1.4))
                    .text_color(theme::dim())
                    .child(crate::system::i18n::tf(
                        "lang_primary_hint",
                        &[&language_name(&primary)],
                    )),
            );
            crate::ui::widgets::pop_in(
                "language-menu-pop",
                theme::menu_pane()
                    .relative()
                    .child(theme::rim(theme::R_FLOAT))
                    .w(px(460.))
                    .p(px(6.))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(div().flex_1().min_w_0().child(app))
                            .child(div().w(px(1.)).my(px(6.)).bg(theme::edge()))
                            .child(
                                div()
                                    .id("content-lang-list")
                                    .flex_1()
                                    .min_w_0()
                                    .max_h(px(460.))
                                    .overflow_y_scroll()
                                    .child(content),
                            ),
                    ),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|c| c.to_string()).collect()
    }

    #[test]
    fn primary_is_the_first_chosen_else_the_app_language() {
        assert_eq!(primary_of(&codes(&["tr", "en"]), "de"), "tr");
        assert_eq!(primary_of(&[], "de"), "de");
        assert_eq!(primary_of(&[], "xx"), "en");
    }

    #[test]
    fn with_primary_moves_to_the_front_and_keeps_the_rest_in_order() {
        assert_eq!(
            with_primary(codes(&["en", "tr", "de"]), "de"),
            codes(&["de", "en", "tr"])
        );
        assert_eq!(
            with_primary(codes(&["en", "tr"]), "fr"),
            codes(&["en", "tr"])
        );
    }
}
