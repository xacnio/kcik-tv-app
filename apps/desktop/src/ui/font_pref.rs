//! The app font: bundled Geist (default) or an installed common system font, saved in `font.json`.
//! Roots draw with [`family`]; gpui-component's widgets follow through its theme ([`apply`]).

use gpui::{App, SharedString};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{LazyLock, OnceLock, RwLock};

/// System fonts offered when installed (no monospace ones).
pub const SYSTEM_FONTS: &[&str] = &[
    "Segoe UI",
    "Inter",
    "Arial",
    "Verdana",
    "Tahoma",
    "Trebuchet MS",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// A system font's family; `None`: Geist.
    family: Option<String>,
}

static SAVED: LazyLock<RwLock<Saved>> = LazyLock::new(|| {
    RwLock::new(
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default(),
    )
});

fn path() -> Option<PathBuf> {
    Some(crate::system::secret::config_dir()?.join("font.json"))
}

fn save() {
    let Some(p) = path() else { return };
    let Ok(json) = serde_json::to_vec_pretty(&*SAVED.read().unwrap()) else {
        return;
    };
    if let Err(e) = crate::system::secret::write_private(&p, &json) {
        log::warn!("saving the font choice failed: {e}");
    }
}

/// The chosen system font, if any (`None`: Geist).
pub fn chosen() -> Option<String> {
    SAVED.read().unwrap().family.clone()
}

pub fn family() -> SharedString {
    match chosen() {
        Some(f) => f.into(),
        None => crate::ui::theme::FONT.into(),
    }
}

/// Picks `family` (`None`: Geist) and redraws everything in it.
pub fn set(family: Option<String>, cx: &mut App) {
    SAVED.write().unwrap().family = family;
    save();
    apply(cx);
    cx.refresh_windows();
}

/// Makes gpui-component's theme (widgets, popovers) follow the choice.
pub fn apply(cx: &mut App) {
    let family = family();
    if gpui_component::Theme::global(cx).font_family != family {
        gpui_component::Theme::global_mut(cx).font_family = family;
    }
}

/// The offered system fonts that are installed (looked up once).
pub fn installed(cx: &App) -> Vec<&'static str> {
    static FOUND: OnceLock<Vec<&'static str>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let names = cx.text_system().all_font_names();
            SYSTEM_FONTS
                .iter()
                .copied()
                .filter(|f| names.iter().any(|n| n.eq_ignore_ascii_case(f)))
                .collect()
        })
        .clone()
}
