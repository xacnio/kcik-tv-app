//! A web page's preview card (title, description, picture, icon) from its Open Graph / Twitter
//! meta tags, for the "Open an outside link?" prompt (mobile `DialogUtils` fetches the same).

use crate::KickApi;
use crate::error::{Error, Result};
use crate::http::Request;
use std::time::Duration;

/// What a page says about itself. Every field is optional: many pages have only a title.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkPreview {
    pub title: Option<String>,
    pub description: Option<String>,
    /// The page's large picture (absolute URL).
    pub image: Option<String>,
    /// The site's icon (absolute URL).
    pub favicon: Option<String>,
    pub site_name: Option<String>,
}

impl LinkPreview {
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.description.is_none() && self.image.is_none()
    }
}

/// The most of a page that is read (decoded): the meta tags are in its head.
const MAX_HTML: usize = 1024 * 1024;

impl KickApi {
    /// Fetches `url` like a link-preview bot (so sites answer with meta tags); HTML pages only. Public
    /// addresses only: the link comes from a stranger.
    pub async fn link_preview(&self, url: &str) -> Result<LinkPreview> {
        let request = Request::get(url)
            .public_only()
            .max_body_truncated(MAX_HTML)
            .header("User-Agent", "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)")
            .header("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.5")
            .header("Accept-Language", "en-US,en;q=0.8")
            .timeout(Duration::from_secs(10));
        let reply = self.http().send(request).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: String::new() });
        }
        if reply.header("content-type").is_some_and(|t| !t.to_ascii_lowercase().contains("html")) {
            return Err(Error::Other("not a page".into()));
        }
        let mut end = reply.body.len().min(MAX_HTML);
        while !reply.body.is_char_boundary(end) {
            end -= 1;
        }
        Ok(parse_preview(&reply.body[..end], url))
    }
}

/// A tag's attributes (names lower case, values with entities decoded).
fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = tag.as_bytes();
    let mut i = 0;
    // Past the tag's name.
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'/' {
            i += 1;
        }
        if start == i {
            i += 1;
            continue;
        }
        let name = tag[start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let value = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let s = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                let v = &tag[s..i.min(tag.len())];
                i += 1;
                v
            } else {
                let s = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                &tag[s..i]
            };
            out.push((name, decode_entities(value)));
        } else {
            out.push((name, String::new()));
        }
    }
    out
}

/// `&amp;`, `&quot;`, `&#39;`, `&#x27;`… as their characters.
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let Some(end) = after.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..end];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `path` made absolute against the page's address.
fn resolve(base: &str, path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() || path.starts_with("data:") {
        return None;
    }
    let base = url::Url::parse(base).ok()?;
    let url = base.join(path).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}

fn clean(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// Reads the preview out of a page's HTML; `base` is the page's address (for relative links).
pub fn parse_preview(html: &str, base: &str) -> LinkPreview {
    // Only ASCII is lowered so byte offsets match `html`.
    let lower = html.to_ascii_lowercase();
    let mut meta: Vec<(String, String)> = Vec::new();
    let mut icons: Vec<(String, String)> = Vec::new();
    let mut pos = 0;
    while let Some(at) = lower[pos..].find('<') {
        let start = pos + at;
        let Some(len) = lower[start..].find('>') else { break };
        let tag = &html[start + 1..start + len];
        let ltag = &lower[start + 1..start + len];
        pos = start + len + 1;
        if ltag.starts_with("/head") || ltag.starts_with("body") {
            break;
        }
        if ltag.starts_with("meta ") || ltag.starts_with("meta\t") || ltag.starts_with("meta\n") {
            let attrs = attributes(tag);
            let key = attrs.iter().find(|(n, _)| n == "property" || n == "name" || n == "itemprop").map(|(_, v)| v.to_ascii_lowercase());
            let content = attrs.iter().find(|(n, _)| n == "content").map(|(_, v)| v.clone());
            if let (Some(key), Some(content)) = (key, content) {
                meta.push((key, content));
            }
        } else if ltag.starts_with("link ") || ltag.starts_with("link\t") || ltag.starts_with("link\n") {
            let attrs = attributes(tag);
            let rel = attrs.iter().find(|(n, _)| n == "rel").map(|(_, v)| v.to_ascii_lowercase());
            let href = attrs.iter().find(|(n, _)| n == "href").map(|(_, v)| v.clone());
            if let (Some(rel), Some(href)) = (rel, href) {
                icons.push((rel, href));
            }
        }
    }
    let get = |keys: &[&str]| keys.iter().find_map(|k| meta.iter().find(|(n, v)| n == k && !v.trim().is_empty()).map(|(_, v)| v.clone()));
    let title = get(&["og:title", "twitter:title"]).or_else(|| {
        let at = lower.find("<title")?;
        let open = at + lower[at..].find('>')? + 1;
        let close = open + lower[open..].find("</title")?;
        Some(decode_entities(&html[open..close]))
    });
    let description = get(&["og:description", "twitter:description", "description"]);
    let image = get(&["og:image", "og:image:secure_url", "og:image:url", "twitter:image", "twitter:image:src"])
        .and_then(|i| resolve(base, &i))
        .or_else(|| icons.iter().find(|(r, _)| r == "image_src").and_then(|(_, h)| resolve(base, h)));
    let icon_rank = |rel: &str| match rel {
        "apple-touch-icon" => Some(0),
        "apple-touch-icon-precomposed" => Some(1),
        "icon" => Some(2),
        "shortcut icon" => Some(3),
        r if r.split_whitespace().any(|w| w == "icon") => Some(4),
        _ => None,
    };
    let favicon = icons
        .iter()
        .filter_map(|(rel, href)| icon_rank(rel).map(|r| (r, href)))
        .min_by_key(|(r, _)| *r)
        .and_then(|(_, h)| resolve(base, h))
        .or_else(|| resolve(base, "/favicon.ico"));
    LinkPreview {
        title: title.as_deref().and_then(clean),
        description: description.as_deref().and_then(clean),
        image,
        favicon,
        site_name: get(&["og:site_name"]).as_deref().and_then(clean),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_meta_tags() {
        let html = r#"<html><head><title>Fallback</title>
            <meta property="og:title" content="A &amp; B">
            <meta name='description' content="Some text">
            <META PROPERTY="og:image" CONTENT="/img/card.png" />
            <link rel="icon" href="favicon.png">
            <link rel="apple-touch-icon" href="https://cdn.example.com/touch.png">
            </head><body><meta property="og:title" content="ignored"></body></html>"#;
        let p = parse_preview(html, "https://example.com/a/page");
        assert_eq!(p.title.as_deref(), Some("A & B"));
        assert_eq!(p.description.as_deref(), Some("Some text"));
        assert_eq!(p.image.as_deref(), Some("https://example.com/img/card.png"));
        assert_eq!(p.favicon.as_deref(), Some("https://cdn.example.com/touch.png"));
    }

    #[test]
    fn falls_back_to_title_and_favicon() {
        let p = parse_preview("<head><title> Hello &#39;world&#x27; </title></head>", "https://x.org/y");
        assert_eq!(p.title.as_deref(), Some("Hello 'world'"));
        assert_eq!(p.favicon.as_deref(), Some("https://x.org/favicon.ico"));
        assert!(p.image.is_none());
        assert!(!p.is_empty());
    }
}
