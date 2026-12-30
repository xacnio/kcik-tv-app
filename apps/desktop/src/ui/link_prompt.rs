//! "Open an outside link?": links leaving the app ask first, like the mobile app. The page preview is fetched
//! only on request, since fetching tells the site you're coming. Chat links can also trust their site.

use crate::chat::chat_view::links;
use crate::system::i18n::{t, tf};
use crate::{ui::images, ui::theme, ui, ui::widgets};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClipboardItem, ElementId, FontWeight, ObjectFit, SharedString, div, img, px,
};
use gpui_component::Sizable;
use kciktv_core::link_preview::LinkPreview;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

static PENDING: Mutex<Option<String>> = Mutex::new(None);
/// Whether the prompt offers to trust the link's site (chat links: the chat's trusted domains).
static TRUSTABLE: AtomicBool = AtomicBool::new(false);
static TRUST: AtomicBool = AtomicBool::new(false);

fn pending() -> Option<String> {
    PENDING.lock().map(|p| p.clone()).unwrap_or_default()
}

fn set(url: Option<String>, cx: &mut App) {
    if let Ok(mut p) = PENDING.lock() {
        *p = url;
    }
    cx.refresh_windows();
}

/// Invisible or direction-changing characters that make an address read as another (`evil.com/moc.elgoog`).
fn is_hidden_format(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{FEFF}'
    )
}

/// `url` if it's http(s), else `None`, normalized the way a browser reads it (WHATWG): host lower case and IDN
/// as punycode, the rest percent-escaped, userinfo dropped. Links come from streamers, and `file:`, UNC,
/// `javascript:` or protocol handlers (`ms-msdt:`, `search-ms:`, ...) would run through the OS shell.
pub fn web_url(url: &str) -> Option<String> {
    let url = url.trim();
    // A backslash is a slash to browsers but not to naive parsers: never let the two disagree.
    if url
        .chars()
        .any(|c| c.is_control() || c == '\\' || is_hidden_format(c))
    {
        return None;
    }
    let url = match url.split_once(':') {
        Some((scheme, rest))
            if !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                && !rest.chars().next().is_some_and(|c| c.is_ascii_digit()) =>
        {
            let scheme = scheme.to_ascii_lowercase();
            if (scheme == "http" || scheme == "https") && rest.starts_with("//") {
                url.to_string()
            } else {
                return None;
            }
        }
        _ => format!("https://{url}"),
    };
    let mut parsed = url::Url::parse(&url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none_or(str::is_empty) {
        return None;
    }
    // `https://youtube.com@evil.com` reads as YouTube: no link here needs a sign-in in its address.
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    Some(parsed.into())
}

pub fn ask(url: &str, cx: &mut App) {
    let url = url.trim();
    if url.is_empty() {
        return;
    }
    let Some(url) = web_url(url) else {
        return;
    };
    TRUSTABLE.store(false, Ordering::Relaxed);
    set(Some(url), cx);
}

/// [`ask`] for a chat link: the prompt can also add its site to the chat's trusted domains.
pub fn ask_from_chat(url: &str, cx: &mut App) {
    ask(url, cx);
    TRUSTABLE.store(true, Ordering::Relaxed);
    TRUST.store(false, Ordering::Relaxed);
}

enum Preview {
    Loading,
    Ready(Arc<LinkPreview>),
    /// No page, or nothing to show.
    None,
}

static PREVIEWS: LazyLock<Mutex<HashMap<String, Preview>>> = LazyLock::new(Default::default);

/// Fetches `url`'s preview once, redrawing the windows when it's in.
pub fn load_preview(url: &str, cx: &mut App) {
    {
        let mut previews = PREVIEWS.lock().unwrap();
        if previews.contains_key(url) {
            return;
        }
        previews.insert(url.to_string(), Preview::Loading);
    }
    let owned = url.to_string();
    let fetch = crate::system::rt::spawn(async move { crate::system::rt::api().link_preview(&owned).await });
    let url = url.to_string();
    cx.spawn(async move |cx| {
        let preview = match fetch.await {
            Some(Ok(p)) if !p.is_empty() => Preview::Ready(Arc::new(p)),
            Some(Err(e)) => {
                log::info!("link preview of {url}: {e}");
                Preview::None
            }
            _ => Preview::None,
        };
        PREVIEWS.lock().unwrap().insert(url, preview);
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// `url`'s preview card: a "Preview" button until requested, then the page's picture, icon, title and description.
pub fn preview_card(id: &'static str, url: &str, cx: &mut App) -> AnyElement {
    let state = match PREVIEWS.lock().unwrap().get(url) {
        None => None,
        Some(Preview::Loading) => Some(None),
        Some(Preview::Ready(p)) => Some(Some(Some(p.clone()))),
        Some(Preview::None) => Some(Some(None)),
    };
    let frame = || {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(theme::S2))
            .rounded(px(theme::R_MD))
            .bg(theme::ink(0.05))
            .border_1()
            .border_color(theme::edge())
    };
    match state {
        None => {
            let url = url.to_string();
            div()
                .flex()
                .child(
                    widgets::ghost_button(
                        ElementId::from((id, 0usize)),
                        Some("eye"),
                        t("preview_label"),
                    )
                    .h(px(28.))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        load_preview(&url, cx);
                        cx.refresh_windows();
                    }),
                )
                .into_any_element()
        }
        Some(None) => frame()
            .child(ui::skeleton(
                ElementId::from((id, 1usize)),
                px(84.),
                px(84.),
                theme::R_SM,
            ))
            .child(ui::skeleton(
                ElementId::from((id, 2usize)),
                gpui::relative(0.7),
                px(14.),
                4.,
            ))
            .child(ui::skeleton(
                ElementId::from((id, 3usize)),
                gpui::relative(0.9),
                px(12.),
                4.,
            ))
            .into_any_element(),
        Some(Some(None)) => div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .text_color(theme::dim())
            .child(ui::icon("eye-off", 12.).text_color(theme::dim()))
            .child(t("link_preview_none"))
            .into_any_element(),
        Some(Some(Some(p))) => {
            // The thumbnail is clipped: a cover-fit image draws past its box otherwise.
            let site: SharedString = p
                .site_name
                .clone()
                .unwrap_or_else(|| links::host(url))
                .into();
            let mut head = div().flex().items_center().gap(px(6.)).min_w_0();
            // The page's pictures are a stranger's: public addresses only, never SVG.
            if let Some(icon) = p.favicon.as_deref().and_then(|u| images::get_untrusted(u, cx)) {
                head = head.child(
                    img(icon)
                        .size(px(14.))
                        .flex_none()
                        .rounded(px(3.))
                        .object_fit(ObjectFit::Contain),
                );
            }
            head = head.child(
                div()
                    .text_xs()
                    .text_color(theme::muted())
                    .truncate()
                    .child(site),
            );
            let mut text = div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .flex_1()
                .min_w_0()
                .child(head);
            if let Some(title) = &p.title {
                text = text.child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_clamp(2)
                        .child(SharedString::from(title.clone())),
                );
            }
            if let Some(desc) = &p.description {
                text = text.child(
                    div()
                        .text_xs()
                        .text_color(theme::muted())
                        .line_clamp(3)
                        .child(SharedString::from(desc.clone())),
                );
            }
            let mut card = frame().flex_row().items_start().gap(px(theme::S3));
            if let Some(image) = p.image.as_deref().and_then(|u| images::get_untrusted(u, cx)) {
                card = card.child(
                    div()
                        .flex_none()
                        .size(px(84.))
                        .rounded(px(theme::R_SM))
                        .overflow_hidden()
                        .bg(theme::ink(0.06))
                        .child(
                            img(image)
                                .size_full()
                                .rounded(px(theme::R_SM))
                                .object_fit(ObjectFit::Cover),
                        ),
                );
            }
            card = card.child(text);
            card.into_any_element()
        }
    }
}

pub fn dialog(cx: &mut App) -> Option<impl IntoElement + use<>> {
    let url = pending()?;
    let host = links::host(&url);
    let open = url.clone();
    let copy = url.clone();
    let preview = preview_card("link-prompt-preview", &url, cx);
    let trust_row = TRUSTABLE.load(Ordering::Relaxed).then(|| {
        div()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .px(px(theme::S3))
            .py(px(theme::S2))
            .rounded(px(theme::R_MD))
            .border_1()
            .border_color(theme::edge())
            .child(ui::icon("shield-check", 16.).text_color(theme::muted()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .child(tf("chat_link_trust", &[&host])),
            )
            .child(
                gpui_component::switch::Switch::new("link-prompt-trust")
                    .checked(TRUST.load(Ordering::Relaxed))
                    .small()
                    .on_click(|on, _, cx| {
                        TRUST.store(*on, Ordering::Relaxed);
                        cx.refresh_windows();
                    }),
            )
    });
    let card = theme::float_pane_r(theme::R_PANEL + 2.)
        .id("link-prompt-card")
        .w(px(440.))
        .max_w_full()
        .p(px(theme::S6))
        .flex()
        .flex_col()
        .gap(px(theme::S4))
        // Clicks inside stay inside.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .child(widgets::icon_tile("external-link", 36., theme::warning()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .child(t("chat_link_title")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme::muted())
                                .truncate()
                                .child(SharedString::from(host)),
                        ),
                ),
        )
        .child(
            div()
                .px(px(theme::S3))
                .py(px(theme::S2))
                .rounded(px(theme::R_MD))
                .bg(theme::ink(0.05))
                .text_xs()
                .text_color(theme::text())
                .line_clamp(3)
                .child(SharedString::from(url)),
        )
        .child(preview)
        .children(trust_row)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(theme::S2))
                .child(
                    widgets::ghost_button("link-prompt-cancel", None, t("chat_cancel"))
                        .on_click(|_, _, cx| set(None, cx)),
                )
                .child(
                    widgets::button_icon("link-prompt-copy", Some("copy"), t("copy_link"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            set(None, cx);
                        }),
                )
                .child(
                    widgets::primary_button_icon(
                        "link-prompt-open",
                        Some("external-link"),
                        t("chat_link_open"),
                    )
                    .on_click(move |_, _, cx| {
                        if TRUSTABLE.load(Ordering::Relaxed) && TRUST.load(Ordering::Relaxed) {
                            let host = links::host(&open);
                            crate::pages::settings::update(|s| {
                                if !s.chat.trusted_domains.contains(&host) {
                                    s.chat.trusted_domains.push(host);
                                }
                            });
                        }
                        cx.open_url(&open);
                        set(None, cx);
                    }),
                ),
        );
    Some(
        div()
            .id("link-prompt-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme::S6))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| set(None, cx))
            .child(theme::veil())
            .child(widgets::pop_in("link-prompt-pop", card)),
    )
}

#[cfg(test)]
mod tests {
    use super::web_url;

    #[test]
    fn only_web_links_open() {
        assert_eq!(
            web_url("https://kick.com/x").as_deref(),
            Some("https://kick.com/x")
        );
        assert_eq!(web_url("HTTP://a.com").as_deref(), Some("http://a.com/"));
        assert_eq!(
            web_url("www.a.com/b").as_deref(),
            Some("https://www.a.com/b")
        );
        assert_eq!(
            web_url("a.com:8080/x").as_deref(),
            Some("https://a.com:8080/x")
        );
        // Shown as it will open: punycode host, escaped path, no userinfo.
        assert_eq!(
            web_url("https://пример.рф/путь?q=ü#ä").as_deref(),
            Some("https://xn--e1afmkfd.xn--p1ai/%D0%BF%D1%83%D1%82%D1%8C?q=%C3%BC#%C3%A4")
        );
        assert_eq!(
            web_url("https://youtube.com:x@evil.com/").as_deref(),
            Some("https://evil.com/")
        );
        for bad in [
            "file:///C:/Windows/win.ini",
            "file://\\\\host\\share",
            "\\\\host\\share\\x",
            "javascript:alert(1)",
            "ms-msdt:/id PCWDiagnostic",
            "search-ms:query=x",
            "mailto:a@b.c",
            "https:evil.com",
            "https://",
            "https://a.com/\\..",
            "https://evil.com\\@youtube.com/",
            "https://a.com/\u{202E}moc.elgoog",
            "https://goo\u{200B}gle.com/",
            "https://a.com/\u{2066}x",
            "https://a.com/\u{FEFF}",
            "https://a.com/\u{200F}",
        ] {
            assert_eq!(web_url(bad), None, "{bad}");
        }
    }
}
