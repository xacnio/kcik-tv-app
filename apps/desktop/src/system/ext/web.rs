//! Web extensions: folders in `<config dir>/KCIKTV/extensions/` with a `manifest.json` and a web page, opened in
//! a WebView2 popup from `http://kext.localhost/` with their own profile. They reach the app only via
//! `window.kciktv` (see `README.md`).

use super::{
    Attached, ButtonState, ChannelCtx, Extension, Icon, Kind, Manifest, Opener, Permission,
};
use gpui::{App, SharedString};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{LazyLock, Mutex};

/// The panel's default size (logical pixels).
const PANEL_W: u32 = 380;
const PANEL_H: u32 = 560;

/// `manifest.json` (unknown keys are ignored).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
struct RawManifest {
    id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    homepage: Option<String>,
    /// An svg/png in the folder, for the button.
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    panel: RawPanel,
    /// `identity` (the viewer's username), `network:<host>` (informational: the page reaches what it fetches).
    #[serde(default)]
    permissions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawPanel {
    #[serde(default = "default_entry")]
    entry: String,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
}

impl Default for RawPanel {
    fn default() -> Self {
        RawPanel {
            entry: default_entry(),
            width: None,
            height: None,
        }
    }
}

fn default_entry() -> String {
    "index.html".into()
}

/// Where web extensions are installed.
pub fn folder() -> Option<PathBuf> {
    Some(crate::system::secret::config_dir()?.join("extensions"))
}

/// Where a web extension's browser profile and storage live.
pub fn data_folder(id: &str) -> Option<PathBuf> {
    Some(
        crate::system::secret::config_dir()?
            .join("extensions-data")
            .join(id),
    )
}

/// An id is a folder name too: lowercase letters, digits, `-`, `_`, `.` (not leading).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

/// The folder file for a page request path (`None` outside the folder, or missing).
pub fn resolve(dir: &Path, request_path: &str) -> Option<PathBuf> {
    let path = request_path
        .split(['?', '#'])
        .next()?
        .trim_start_matches('/');
    let path = urlencoding::decode(path).ok()?;
    let mut out = dir.to_path_buf();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p if p.contains('\\') || p.contains(':') => return None,
            p => out.push(p),
        }
    }
    let out = out.canonicalize().ok()?;
    let root = dir.canonicalize().ok()?;
    (out.starts_with(&root) && out.is_file()).then_some(out)
}

/// The MIME type for a file the panel loads.
pub fn mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("mp3") => "audio/mpeg",
        Some("ogg") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// A web extension found in the folder.
pub struct WebExtension {
    manifest: Manifest,
    dir: PathBuf,
    entry: String,
    size: (u32, u32),
}

/// Reads the extensions folder: every subfolder with a valid `manifest.json`.
pub fn discover() -> Vec<WebExtension> {
    let Some(root) = folder() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found: Vec<WebExtension> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| match read(&e.path()) {
            Ok(ext) => Some(ext),
            Err(why) => {
                log::warn!("extension folder {}: {why}", e.path().display());
                None
            }
        })
        .collect();
    // Folder order, so the same one wins each time; an id taken (built in or by another folder) is skipped.
    found.sort_by(|a, b| a.dir.cmp(&b.dir));
    let mut taken: std::collections::HashSet<String> =
        [super::blerp::ID.to_string()].into_iter().collect();
    found.retain(|e| {
        let fresh = taken.insert(e.manifest.id.to_string());
        if !fresh {
            log::warn!(
                "extension folder {}: the id {} is taken",
                e.dir.display(),
                e.manifest.id
            );
        }
        fresh
    });
    found.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    found
}

fn read(dir: &Path) -> Result<WebExtension, String> {
    let text = std::fs::read_to_string(dir.join("manifest.json"))
        .map_err(|e| format!("no manifest.json ({e})"))?;
    let raw: RawManifest =
        serde_json::from_str(&text).map_err(|e| format!("manifest.json: {e}"))?;
    from_raw(raw, dir)
}

fn from_raw(raw: RawManifest, dir: &Path) -> Result<WebExtension, String> {
    if !valid_id(&raw.id) {
        return Err(format!(
            "\"{}\" is not a valid id (lowercase letters, digits, - _ .)",
            raw.id
        ));
    }
    if raw.name.trim().is_empty() {
        return Err("it has no name".into());
    }
    if resolve(dir, &raw.panel.entry).is_none() {
        return Err(format!("its page {} is missing", raw.panel.entry));
    }
    let mut permissions = Vec::new();
    for p in &raw.permissions {
        match p.as_str() {
            "identity" => permissions.push(Permission::Identity),
            p if p.starts_with("network:") => {
                permissions.push(Permission::Network(p["network:".len()..].to_string()))
            }
            other => log::warn!("extension {}: unknown permission {other}", raw.id),
        }
    }
    let icon = raw
        .icon
        .as_deref()
        .and_then(|i| resolve(dir, i))
        .map(Icon::File)
        .unwrap_or_else(|| Icon::App("puzzle".into()));
    let clamp = |v: Option<u32>, default: u32| v.unwrap_or(default).clamp(240, 900);
    Ok(WebExtension {
        manifest: Manifest {
            id: raw.id.into(),
            name: raw.name.into(),
            version: if raw.version.is_empty() {
                "0.0.0".into()
            } else {
                raw.version.into()
            },
            author: raw.author.into(),
            description: raw.description.into(),
            homepage: raw
                .homepage
                .filter(|h| h.starts_with("https://") || h.starts_with("http://"))
                .map(Into::into),
            icon,
            permissions,
            kind: Kind::Web,
        },
        dir: dir.to_path_buf(),
        entry: raw.panel.entry,
        size: (
            clamp(raw.panel.width, PANEL_W),
            clamp(raw.panel.height, PANEL_H),
        ),
    })
}

impl Extension for WebExtension {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn attach(&self, _: &ChannelCtx, _: &mut App) -> Option<Attached> {
        let id = self.manifest.id.clone();
        let name = self.manifest.name.clone();
        let identity = self.manifest.permissions.contains(&Permission::Identity);
        Some(Attached {
            id: id.clone(),
            button: Rc::new(move |_| {
                Some(ButtonState {
                    tip: name.clone(),
                    badge: badge(&id),
                    lit: false,
                })
            }),
            opener: Opener::Web(WebPanel {
                id: self.manifest.id.to_string(),
                dir: self.dir.clone(),
                entry: self.entry.clone(),
                size: self.size,
                identity,
            }),
        })
    }

    fn reset(&self) {
        // Its storage and profile hold nothing of the viewer's Kick account, so they stay.
    }
}

/// A web extension's panel, opened at its button.
pub struct WebPanel {
    id: String,
    dir: PathBuf,
    entry: String,
    size: (u32, u32),
    identity: bool,
}

impl WebPanel {
    pub fn open(&self, ctx: &ChannelCtx, anchor: Option<[i32; 4]>, near: Option<isize>) {
        let context = serde_json::json!({
            "channel": {
                "slug": ctx.slug.as_ref(),
                "id": ctx.shared.channel_id.get(),
            },
            "viewer": if self.identity {
                crate::account::session::user().map(|u| serde_json::Value::from(u.username)).unwrap_or_default()
            } else {
                serde_json::Value::Null
            },
            "language": crate::system::i18n::language(),
            "theme": "dark",
        });
        let id = self.id.clone();
        let result = crate::system::webview::open_ext(crate::system::webview::ExtOpen {
            id: self.id.clone(),
            dir: self.dir.clone(),
            entry: self.entry.clone(),
            data_dir: data_folder(&self.id),
            size: self.size,
            anchor,
            near,
            context: context.to_string(),
            events: Box::new(move |event| on_event(&id, event)),
        });
        if let Err(e) = result {
            log::warn!("extension {}: its panel could not open: {e}", self.id);
        }
    }
}

/// Badges the pages set (`kciktv.setBadge`), by extension.
static BADGES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

fn badge(id: &str) -> Option<SharedString> {
    BADGES
        .lock()
        .unwrap()
        .get(id)
        .map(|b| SharedString::from(b.clone()))
}

/// What a page asks of the app (on the browser thread: keep it quick).
fn on_event(id: &str, event: crate::system::webview::ExtEvent) {
    match event {
        crate::system::webview::ExtEvent::Badge(text) => {
            let mut badges = BADGES.lock().unwrap();
            match text.map(|t| t.chars().take(6).collect::<String>()) {
                Some(t) if !t.is_empty() => {
                    badges.insert(id.to_string(), t);
                }
                _ => {
                    badges.remove(id);
                }
            }
            super::store::bump_view();
        }
        crate::system::webview::ExtEvent::OpenUrl(url) => open_outside(url),
    }
}

/// A link to confirm with the viewer and open in the browser ([`take_links`]); callable from any thread (the
/// browser thread's windows send theirs here).
pub fn open_outside(url: String) {
    if url.starts_with("https://") || url.starts_with("http://") {
        LINKS.lock().unwrap().push(url);
        super::store::bump_view();
    }
}

/// Links pages asked to open, for the app to confirm with the viewer ([`take_links`]).
static LINKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn take_links() -> Vec<String> {
    std::mem::take(&mut *LINKS.lock().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert!(valid_id("hello-world_2.x"));
        assert!(!valid_id("Hello"));
        assert!(!valid_id(".hidden"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id(""));
    }

    #[test]
    fn manifest_reads() {
        let raw: RawManifest = serde_json::from_str(
            r#"{"id":"hello","name":"Hello","version":"1.0.0","permissions":["identity","network:api.example.com","x"],"panel":{"width":5000}}"#,
        )
        .unwrap();
        assert_eq!(raw.panel.entry, "index.html");
        assert_eq!(raw.panel.width, Some(5000));
        assert_eq!(raw.permissions.len(), 3);
    }

    #[test]
    fn paths_stay_inside() {
        let dir = std::env::temp_dir().join(format!("kciktv-ext-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("index.html"), "x").unwrap();
        std::fs::write(dir.join("sub").join("a.js"), "x").unwrap();
        assert!(resolve(&dir, "/index.html").is_some());
        assert!(resolve(&dir, "/sub/a.js?v=1").is_some());
        assert!(resolve(&dir, "/../secret").is_none());
        assert!(resolve(&dir, "/sub/../../x").is_none());
        assert!(resolve(&dir, "/missing.html").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
