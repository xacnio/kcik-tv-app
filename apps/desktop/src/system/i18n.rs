//! The UI language (en, ar, de, es, fr, tr): Android's `strings.xml` compiled in, overridden by
//! `i18n/desktop.<lang>.json`; missing keys fall back to English, then the key. Look strings up with [`t`] /
//! [`tf`] while rendering so a change shows next frame. GPUI has no RTL layout, so Arabic only changes text.

use gpui::{App, SharedString};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, RwLock};

/// The languages with their own names, for the Settings picker.
pub const LANGUAGES: [(&str, &str); 6] = [
    ("en", "English"),
    ("ar", "العربية"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("fr", "Français"),
    ("tr", "Türkçe"),
];

const ANDROID: [(&str, &str); 6] = [
    (
        "en",
        include_str!("../../../../android/app/src/main/res/shared/values/strings.xml"),
    ),
    (
        "ar",
        include_str!("../../../../android/app/src/main/res/shared/values-ar/strings.xml"),
    ),
    (
        "de",
        include_str!("../../../../android/app/src/main/res/shared/values-de/strings.xml"),
    ),
    (
        "es",
        include_str!("../../../../android/app/src/main/res/shared/values-es/strings.xml"),
    ),
    (
        "fr",
        include_str!("../../../../android/app/src/main/res/shared/values-fr/strings.xml"),
    ),
    (
        "tr",
        include_str!("../../../../android/app/src/main/res/shared/values-tr/strings.xml"),
    ),
];

const DESKTOP: [(&str, &str); 6] = [
    ("en", include_str!("../../i18n/desktop.en.json")),
    ("ar", include_str!("../../i18n/desktop.ar.json")),
    ("de", include_str!("../../i18n/desktop.de.json")),
    ("es", include_str!("../../i18n/desktop.es.json")),
    ("fr", include_str!("../../i18n/desktop.fr.json")),
    ("tr", include_str!("../../i18n/desktop.tr.json")),
];

type Table = HashMap<String, SharedString>;

static TABLES: LazyLock<HashMap<&'static str, Table>> = LazyLock::new(|| {
    let mut tables = HashMap::new();
    for ((lang, xml), (_, json)) in ANDROID.iter().zip(DESKTOP.iter()) {
        let mut table = Table::new();
        parse_android(xml, &mut table);
        match serde_json::from_str::<HashMap<String, String>>(json) {
            Ok(map) => {
                for (key, value) in map {
                    if !key.starts_with('_') && !value.is_empty() {
                        table.insert(key, value.into());
                    }
                }
            }
            Err(e) => log::error!("desktop.{lang}.json: {e}"),
        }
        tables.insert(*lang, table);
    }
    tables
});

/// The language in use; `None` until first asked (then the saved choice or the system's).
static LANGUAGE: RwLock<Option<&'static str>> = RwLock::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// One of [`LANGUAGES`] for `code` (`tr`, `tr-TR`, `de_AT`, …), if supported.
fn supported(code: &str) -> Option<&'static str> {
    let base = code
        .split(['-', '_', '.'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    LANGUAGES.iter().map(|l| l.0).find(|l| *l == base)
}

/// The system's language if supported, else English.
pub fn system_language() -> &'static str {
    sys_locale::get_locale()
        .as_deref()
        .and_then(supported)
        .unwrap_or("en")
}

/// The UI language (`en`, `ar`, `de`, `es`, `fr`, `tr`).
pub fn language() -> &'static str {
    if let Some(lang) = *LANGUAGE.read().unwrap() {
        return lang;
    }
    let lang = crate::system::prefs::get()
        .ui_language
        .as_deref()
        .and_then(supported)
        .unwrap_or_else(system_language);
    *LANGUAGE.write().unwrap() = Some(lang);
    lang
}

/// Uses `code` for this run without saving (empty or unknown: the system language); windows redraw next frame.
pub fn set_language(code: &str) {
    let lang = supported(code).unwrap_or_else(system_language);
    *LANGUAGE.write().unwrap() = Some(lang);
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// For Settings: uses `code` (`""` or `"system"` = follow the system), saves it and redraws every window.
pub fn switch(code: &str, cx: &mut App) {
    let saved = supported(code).map(str::to_string);
    crate::system::prefs::update(|p| p.ui_language = saved);
    set_language(code);
    cx.refresh_windows();
}

/// The saved choice for Settings to show; `None` when following the system.
pub fn saved_choice() -> Option<String> {
    crate::system::prefs::get()
        .ui_language
        .filter(|c| supported(c).is_some())
}

/// Bumped on every language change, for text an entity keeps (an input's placeholder, a window title).
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The text for `key` in the UI language (English, then the key, when missing).
pub fn t(key: &str) -> SharedString {
    let tables = &*TABLES;
    tables
        .get(language())
        .and_then(|t| t.get(key))
        .or_else(|| tables.get("en").and_then(|t| t.get(key)))
        .cloned()
        .unwrap_or_else(|| {
            log::debug!("i18n: no text for {key:?}");
            SharedString::from(key.to_string())
        })
}

/// [`t`] with its placeholders filled from `args`: `tf("viewer_count_label", &[&count])`.
pub fn tf(key: &str, args: &[&dyn std::fmt::Display]) -> SharedString {
    fill(&t(key), args).into()
}

/// Android's `%s`, `%d`, `%1$s`, `%.1f`, `%%` filled from `args`.
fn fill(pattern: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut next = 0;
    let mut rest = pattern;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(r) = rest.strip_prefix('%') {
            out.push('%');
            rest = r;
            continue;
        }
        // [index$][flags/width][.precision]conversion
        let bytes = rest.as_bytes();
        let mut i = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let (index, mut j) = if i > 0 && bytes.get(i) == Some(&b'$') {
            (
                rest[..i].parse::<usize>().ok().map(|n| n.saturating_sub(1)),
                i + 1,
            )
        } else {
            (None, 0)
        };
        let spec_start = j;
        while j < bytes.len() && matches!(bytes[j], b'0'..=b'9' | b'.' | b'-' | b'+' | b' ' | b',')
        {
            j += 1;
        }
        let conversion = bytes.get(j).copied();
        if !matches!(conversion, Some(b's' | b'd' | b'f' | b'x' | b'X' | b'c')) {
            // Not a placeholder: keep the `%` as is.
            out.push('%');
            continue;
        }
        let index = index.unwrap_or_else(|| {
            next += 1;
            next - 1
        });
        let precision = rest[spec_start..j]
            .split_once('.')
            .and_then(|(_, p)| p.parse::<usize>().ok());
        match (args.get(index), conversion, precision) {
            (Some(arg), Some(b'f'), Some(p)) => {
                let text = arg.to_string();
                match text.parse::<f64>() {
                    Ok(v) => out.push_str(&format!("{v:.p$}")),
                    Err(_) => out.push_str(&text),
                }
            }
            (Some(arg), _, _) => out.push_str(&arg.to_string()),
            (None, _, _) => {
                out.push('%');
                out.push_str(&rest[..=j]);
            }
        }
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    out
}

/// Every `<string name="…">…</string>` of an Android resource file into `out`.
fn parse_android(xml: &str, out: &mut Table) {
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        if rest.starts_with("<!--") {
            match rest.find("-->") {
                Some(end) => rest = &rest[end + 3..],
                None => break,
            }
            continue;
        }
        let is_string = rest
            .strip_prefix("<string")
            .and_then(|r| r.chars().next())
            .is_some_and(|c| c.is_whitespace());
        if !is_string {
            rest = &rest[1..];
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[..gt];
        let name = attribute(tag, "name").map(str::to_string);
        if tag.ends_with('/') {
            rest = &rest[gt + 1..];
            continue;
        }
        let body = &rest[gt + 1..];
        let Some(end) = body.find("</string>") else {
            break;
        };
        if let Some(name) = name {
            let text = android_text(&body[..end]);
            if !text.is_empty() {
                out.insert(name, text.into());
            }
        }
        rest = &body[end + "</string>".len()..];
    }
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().last();
        let after = rest[at + name.len()..].trim_start();
        if before.is_some_and(char::is_whitespace) {
            if let Some(value) = after.strip_prefix('=').map(str::trim_start) {
                let quote = value.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let value = &value[1..];
                    return value.find(quote).map(|end| &value[..end]);
                }
            }
        }
        rest = &rest[at + name.len()..];
    }
    None
}

/// A string resource's text as Android shows it: entities decoded, whitespace collapsed outside quotes, escapes
/// applied and `<b>`-style tags dropped.
fn android_text(raw: &str) -> String {
    let decoded = decode_entities(raw);
    let mut out = String::with_capacity(decoded.len());
    // Whitespace around the text is formatting (inside quotes it's kept).
    let mut chars = decoded.trim().chars().peekable();
    let mut quoted = false;
    let mut space = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                space = false;
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                        if let Some(ch) =
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            out.push(ch);
                        }
                    }
                    Some(other) => out.push(other),
                    None => {}
                }
            }
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !space {
                    out.push(' ');
                    space = true;
                }
            }
            c => {
                space = false;
                out.push(c);
            }
        }
    }
    let mut text = out;
    for tag in ["<b>", "</b>", "<i>", "</i>", "<u>", "</u>"] {
        text = text.replace(tag, "");
    }
    text
}

fn decode_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.bytes().take(12).position(|b| b == b';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            // A decoded quote is text, not Android's quoting.
            Some('"') => out.push_str("\\\""),
            Some('\'') => out.push_str("\\'"),
            Some('\\') => out.push_str("\\\\"),
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Seconds as a short localized span: "3d 4h", "5h 12m" or "8m" (at least a minute).
pub fn duration_short(secs: i64) -> SharedString {
    let s = secs.max(0);
    let (d, h, m) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
    if d > 0 && h == 0 {
        tf("duration_d", &[&d])
    } else if d > 0 {
        tf("duration_dh", &[&d, &h])
    } else if h > 0 && m == 0 {
        tf("duration_h", &[&h])
    } else if h > 0 {
        tf("duration_hm", &[&h, &m])
    } else {
        tf("duration_m", &[&m.max(1)])
    }
}

/// Minutes as "1h 35m", "2h" or "40m" (watch time), localized.
pub fn minutes_short(minutes: i64) -> SharedString {
    let m = minutes.max(0);
    match (m / 60, m % 60) {
        (0, m) => tf("duration_m", &[&m]),
        (h, 0) => tf("duration_h", &[&h]),
        (h, m) => tf("duration_hm", &[&h, &m]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_placeholders() {
        assert_eq!(fill("%s Viewers", &[&"1.2K"]), "1.2K Viewers");
        assert_eq!(
            fill("%1$d%% towards Level %2$d", &[&40, &3]),
            "40% towards Level 3"
        );
        assert_eq!(fill("%2$s then %1$s", &[&"a", &"b"]), "b then a");
        assert_eq!(fill("%.1f K followers", &[&12.345]), "12.3 K followers");
        assert_eq!(fill("100% sure", &[]), "100% sure");
    }

    #[test]
    fn reads_android_text() {
        assert_eq!(
            android_text(r"You\'ve got &quot;it&quot;"),
            "You've got \"it\""
        );
        assert_eq!(
            android_text("Mode by &lt;b&gt;%1$s&lt;/b&gt;"),
            "Mode by %1$s"
        );
        assert_eq!(android_text("a\\nb   c"), "a\nb c");
        assert_eq!(android_text("Rock &amp; roll"), "Rock & roll");
        assert_eq!(android_text("\" keep  spaces \""), " keep  spaces ");
    }

    #[test]
    fn every_language_loads_and_desktop_keys_match() {
        let en_desktop: HashMap<String, String> = serde_json::from_str(DESKTOP[0].1).unwrap();
        for (lang, json) in DESKTOP {
            let table = &TABLES[lang];
            assert!(table.len() > 500, "{lang}: {} strings", table.len());
            assert_eq!(
                table.get("copy_link").map(|s| s.is_empty()),
                Some(false),
                "{lang}"
            );
            let map: HashMap<String, String> = serde_json::from_str(json).unwrap();
            for key in en_desktop.keys().filter(|k| !k.starts_with('_')) {
                assert!(map.contains_key(key), "desktop.{lang}.json lacks {key}");
            }
        }
    }
}
