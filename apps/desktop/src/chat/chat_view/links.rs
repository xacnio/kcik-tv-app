//! Links in chat: which words are links, and where they lead. Kick links (channels, videos,
//! clips, categories) open inside the app; other sites open in the browser, after a warning
//! unless their domain is in the trusted list.

use crate::root::Route;
use crate::player::vod::VodTarget;

/// Kick pages that aren't channels.
const RESERVED: &[&str] = &[
    "terms-of-service",
    "privacy-policy",
    "community-guidelines",
    "dmca-policy",
    "dashboard",
    "help",
    "support",
    "settings",
    "subscriptions",
    "messages",
    "drops",
    "kicks",
    "about",
];

/// The link in a chat word, with `https://` added if it had no scheme.
pub fn link_in(word: &str) -> Option<String> {
    let word = word
        .trim_start_matches(['(', '<', '"', '\''])
        .trim_end_matches([')', '>', '"', '\'', ',', '.', '!', '?', ':', ';']);
    let lower = word.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let rest = &word[word.find("://")? + 3..];
        return (rest.contains('.') && rest.len() > 3).then(|| word.to_string());
    }
    if lower.starts_with("www.") || lower.starts_with("kick.com/") {
        return (word.len() > 6).then(|| format!("https://{word}"));
    }
    None
}

/// Where the links are in `text` (byte ranges of the link part of each word), with the links.
pub fn link_spans(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        if !c.is_whitespace() {
            start.get_or_insert(i);
            continue;
        }
        let Some(s) = start.take() else { continue };
        let word = &text[s..i];
        if let Some(url) = link_in(word) {
            let lead = word.len() - word.trim_start_matches(['(', '<', '"', '\'']).len();
            let trail = word.len()
                - word
                    .trim_end_matches([')', '>', '"', '\'', ',', '.', '!', '?', ':', ';'])
                    .len();
            if s + lead < i - trail {
                out.push((s + lead..i - trail, url));
            }
        }
    }
    out
}

/// `text` with its links in the accent colour, underlined, and clickable (`open` gets the link).
pub fn linkified(
    id: impl Into<gpui::ElementId>,
    text: &str,
    open: impl Fn(&str, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::InteractiveText {
    let spans = link_spans(text);
    let color: gpui::Hsla = crate::ui::theme::accent().into();
    let style = gpui::HighlightStyle {
        color: Some(color),
        underline: Some(gpui::UnderlineStyle {
            thickness: gpui::px(1.),
            color: Some(color),
            wavy: false,
        }),
        ..Default::default()
    };
    let styled = gpui::StyledText::new(text.to_string())
        .with_highlights(spans.iter().map(|(r, _)| (r.clone(), style)));
    let urls: Vec<String> = spans.iter().map(|(_, u)| u.clone()).collect();
    gpui::InteractiveText::new(id, styled).on_click(
        spans.into_iter().map(|(r, _)| r).collect(),
        move |ix, window, cx| {
            if let Some(url) = urls.get(ix) {
                open(url, window, cx);
            }
        },
    )
}

/// The host of a link, lower case and without `www.`.
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    host.trim_start_matches("www.").to_ascii_lowercase()
}

fn is_kick(host: &str) -> bool {
    host == "kick.com" || host.ends_with(".kick.com")
}

/// Where a Kick link leads in the app, if it's one the app shows.
pub fn kick_route(url: &str) -> Option<Route> {
    let host = host(url);
    if !is_kick(&host) || (host != "kick.com" && host != "m.kick.com") {
        return None;
    }
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let after_host = rest.find('/').map(|i| &rest[i..]).unwrap_or("");
    let (path, query) = after_host.split_once('?').unwrap_or((after_host, ""));
    let path = path.split('#').next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let clip_param = query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "clip")
        .map(|(_, v)| v.to_string())
        .filter(|v| !v.is_empty());
    Some(match segments.as_slice() {
        [] => Route::Home,
        ["browse", ..] => Route::Browse,
        ["following", ..] => Route::Following,
        ["category" | "categories", slug, ..] => Route::Category {
            slug: slug.to_string(),
        },
        ["video", uuid, ..] => Route::Vod(VodTarget::Video {
            uuid: uuid.to_string(),
            channel_slug: String::new(),
        }),
        ["search"] => {
            let q = query
                .split('&')
                .filter_map(|kv| kv.split_once('='))
                .find(|(k, _)| *k == "query")
                .map(|(_, v)| v.replace('+', " "));
            Route::Search {
                query: q.unwrap_or_default(),
            }
        }
        [first, ..] if RESERVED.contains(&first.to_ascii_lowercase().as_str()) => return None,
        [slug, "videos", uuid, ..] => Route::Vod(VodTarget::Video {
            uuid: uuid.to_string(),
            channel_slug: slug.to_string(),
        }),
        [slug, "clips", id, ..] => Route::Vod(VodTarget::Clip {
            id: id.to_string(),
            channel_slug: slug.to_string(),
        }),
        [slug] if clip_param.is_some() => Route::Vod(VodTarget::Clip {
            id: clip_param.unwrap_or_default(),
            channel_slug: slug.to_string(),
        }),
        [slug, ..] => Route::Channel {
            slug: slug.to_string(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_routes_links() {
        assert_eq!(
            link_in("https://example.com/a,").as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(
            link_in("kick.com/xqc").as_deref(),
            Some("https://kick.com/xqc")
        );
        assert_eq!(link_in("hello"), None);
        assert_eq!(link_in("https://x"), None);
        assert_eq!(host("https://www.YouTube.com/watch?v=1"), "youtube.com");
        assert!(
            matches!(kick_route("https://kick.com/xqc"), Some(Route::Channel { slug }) if slug == "xqc")
        );
        assert!(matches!(
            kick_route("https://kick.com/xqc/videos/abc-123"),
            Some(Route::Vod(VodTarget::Video { uuid, channel_slug })) if uuid == "abc-123" && channel_slug == "xqc"
        ));
        assert!(matches!(
            kick_route("https://kick.com/xqc?clip=clip_01AB"),
            Some(Route::Vod(VodTarget::Clip { id, .. })) if id == "clip_01AB"
        ));
        assert!(matches!(
            kick_route("https://kick.com/xqc/clips/clip_9"),
            Some(Route::Vod(VodTarget::Clip { .. }))
        ));
        assert!(kick_route("https://kick.com/terms-of-service").is_none());
        assert!(kick_route("https://example.com/xqc").is_none());
        let rules = "1. Be nice (see https://kick.com/rules). 2. No spam: www.example.org";
        let spans = link_spans(rules);
        assert_eq!(spans.len(), 2);
        assert_eq!(&rules[spans[0].0.clone()], "https://kick.com/rules");
        assert_eq!(spans[1].1, "https://www.example.org");
    }
}
