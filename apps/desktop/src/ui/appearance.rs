//! The accent colour and what the window shows behind the pages, kept in `<config dir>/appearance.json`.

use serde::{Deserialize, Serialize};
use std::sync::{LazyLock, RwLock};

use crate::ui::theme;

/// What shows behind the pages when the page has no picture of its own (or pictures are off).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backdrop {
    /// Faint white light on the base tone.
    #[default]
    Aurora,
    /// The same clouds in the accent colour.
    Glow,
    Plain,
    /// A user-chosen picture, blurred and darkened as they chose.
    Image,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// `0xRRGGBB`.
    pub accent: u32,
    pub backdrop: Backdrop,
    /// The base tone under everything (`0xRRGGBB`, dark).
    pub base: u32,
    pub image: Option<String>,
    /// 0 (sharp) to 1 (very soft).
    pub image_blur: f32,
    /// 0 (as is) to 1 (nearly black).
    pub image_dim: f32,
    /// Stream, channel and category pages show their own picture behind them.
    pub page_pictures: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            accent: theme::KICK_GREEN,
            backdrop: Backdrop::Aurora,
            base: BASES[0].0,
            image: None,
            image_blur: 0.35,
            image_dim: 0.6,
            page_pictures: true,
        }
    }
}

/// (`0xRRGGBB`, i18n key of the name)
pub const ACCENTS: [(u32, &str); 12] = [
    (theme::KICK_GREEN, "accent_kick"),
    (0x2ee6a6, "accent_mint"),
    (0x22d3ee, "accent_cyan"),
    (0x3b82f6, "accent_blue"),
    (0x818cf8, "accent_indigo"),
    (0xa855f7, "accent_purple"),
    (0xec4899, "accent_pink"),
    (0xf43f5e, "accent_red"),
    (0xfb923c, "accent_orange"),
    (0xfacc15, "accent_yellow"),
    (0xd4d4d8, "accent_silver"),
    (0xffffff, "accent_white"),
];

/// All dark: the glass and the text are made for them.
pub const BASES: [(u32, &str); 6] = [
    (0x050505, "base_black"),
    (0x0e0f12, "base_graphite"),
    (0x060b18, "base_midnight"),
    (0x0f0716, "base_plum"),
    (0x04100a, "base_forest"),
    (0x140609, "base_wine"),
];

static CURRENT: LazyLock<RwLock<Appearance>> = LazyLock::new(Default::default);

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("appearance.json"))
}

pub fn get() -> Appearance {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Reads the saved appearance and sets the accent, before the first window.
pub fn load() {
    let loaded = path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| {
            serde_json::from_slice::<Appearance>(&bytes)
                .map_err(|e| log::warn!("appearance.json unreadable: {e}"))
                .ok()
        });
    if let Some(a) = loaded {
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = a.sanitized();
    }
    let a = get();
    theme::set_accent(a.accent);
    a.apply_base();
}

impl Appearance {
    /// The chrome (title bar, sidebar) follows the base tone and lets the user's picture through.
    fn apply_base(&self) {
        theme::set_base(
            self.base,
            self.backdrop == Backdrop::Image && self.image.is_some(),
        );
    }

    fn sanitized(mut self) -> Self {
        let d = Appearance::default();
        self.accent &= 0xffffff;
        self.base &= 0xffffff;
        // A base must stay dark: the text is white.
        if theme::luminance(self.base) > 0.03 {
            self.base = d.base;
        }
        for v in [&mut self.image_blur, &mut self.image_dim] {
            *v = if v.is_finite() { v.clamp(0., 1.) } else { 0.5 };
        }
        self
    }
}

/// Changes the appearance, saves it and shows it in every window.
pub fn update(change: impl FnOnce(&mut Appearance), cx: &mut gpui::App) {
    let snapshot = {
        let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
        change(&mut current);
        *current = current.clone().sanitized();
        current.clone()
    };
    if theme::accent_hex() != snapshot.accent {
        theme::set_accent(snapshot.accent);
        theme::apply_component_theme(cx);
    }
    snapshot.apply_base();
    crate::ui::backdrop::appearance_changed(cx);
    cx.refresh_windows();
    let Some(path) = path() else { return };
    let _ = std::thread::Builder::new()
        .name("appearance-save".into())
        .spawn(move || {
            let Ok(bytes) = serde_json::to_vec_pretty(&snapshot) else {
                return;
            };
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, bytes)
                .and_then(|_| std::fs::rename(&tmp, &path))
                .is_err()
            {
                log::warn!("could not save {}", path.display());
            }
        });
}

/// `#rrggbb`, `rrggbb` or `#rgb` → `0xRRGGBB`.
pub fn parse_hex(text: &str) -> Option<u32> {
    let s = text.trim().trim_start_matches('#');
    match s.len() {
        6 => u32::from_str_radix(s, 16).ok(),
        3 => {
            let v = u32::from_str_radix(s, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            Some((r * 17) << 16 | (g * 17) << 8 | b * 17)
        }
        _ => None,
    }
}

pub fn hex_text(color: u32) -> String {
    format!("#{color:06x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses() {
        assert_eq!(parse_hex("#53fc18"), Some(0x53fc18));
        assert_eq!(parse_hex(" ABC "), Some(0xaabbcc));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(hex_text(0x0a0b0c), "#0a0b0c");
    }

    #[test]
    fn bright_bases_are_refused() {
        let a = Appearance {
            base: 0xffffff,
            image_blur: f32::NAN,
            image_dim: 3.,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(a.base, BASES[0].0);
        assert_eq!(a.image_blur, 0.5);
        assert_eq!(a.image_dim, 1.);
    }
}
