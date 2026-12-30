//! Extensions add a chat header button, its panel and background work to the watch page; all are off until
//! turned on in Settings. Native ones ([`blerp`]) are built-in GPUI modules; web ones ([`web`]) are user folders
//! sandboxed in a WebView2 popup. See `README.md` next to this file.

pub mod blerp;
mod store;
pub mod web;

use gpui::{AnyView, App, SharedString};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, RwLock};

/// What an extension may use beyond its own panel, shown in Settings before it's turned on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Permission {
    /// The viewer's Kick username (web extensions get it in `kciktv.context.viewer`).
    Identity,
    /// The viewer's Kick session, sent to the named service (native only: linking an account there).
    KickSession(&'static str),
    /// Talks to this service over the network.
    Network(String),
    /// Earns or spends that service's currency for the viewer (each spend asked for in its panel).
    Currency(&'static str),
}

/// Who made an extension and what it is, as Settings lists it.
#[derive(Clone, Debug)]
pub struct Manifest {
    /// Unique, lowercase (`a-z`, `0-9`, `-`, `_`, `.`).
    pub id: SharedString,
    pub name: SharedString,
    pub version: SharedString,
    pub author: SharedString,
    pub description: SharedString,
    pub homepage: Option<SharedString>,
    /// The button's icon: an app icon (native) or a file of the extension (web).
    pub icon: Icon,
    pub permissions: Vec<Permission>,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub enum Icon {
    /// One of the app's icons (`assets/icons/<name>.svg`).
    App(SharedString),
    /// An image file of a web extension.
    File(std::path::PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Native,
    Web,
}

/// The channel a watch page is on, as extensions see it; the page keeps the shared parts current.
#[derive(Clone)]
pub struct ChannelCtx {
    pub slug: SharedString,
    pub shared: Rc<ChannelShared>,
}

/// What changes while the page is open.
#[derive(Default)]
pub struct ChannelShared {
    /// The channel's numeric id (0 until the page knows it).
    pub channel_id: Cell<i64>,
    /// The stream is live and playing (not paused, not offline): time that counts as watching.
    pub watching: Cell<bool>,
}

/// How an extension's chat header button looks right now.
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonState {
    pub tip: SharedString,
    /// A short count under the icon (points, unread…).
    pub badge: Option<SharedString>,
    /// Lit: something waits for the viewer in the panel.
    pub lit: bool,
}

/// A chat header button, as the chat draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatButton {
    pub id: SharedString,
    pub icon: Icon,
    pub state: ButtonState,
}

impl PartialEq for Icon {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Icon::App(a), Icon::App(b)) => a == b,
            (Icon::File(a), Icon::File(b)) => a == b,
            _ => false,
        }
    }
}

/// What an extension opens from its button.
pub enum Opener {
    /// Its own GPUI view, shown under the button as a menu.
    View(AnyView),
    /// A web extension's page in a popup at the button.
    Web(web::WebPanel),
}

/// An extension joined to one channel's page; dropped with the page, stopping whatever it runs.
pub struct Attached {
    pub id: SharedString,
    /// `None`: no button on this channel (e.g. the streamer has no soundboard).
    pub button: Rc<dyn Fn(&App) -> Option<ButtonState>>,
    pub opener: Opener,
}

/// One row an extension adds under its entry in Settings › Extensions.
pub struct Setting {
    pub title: SharedString,
    pub description: Option<SharedString>,
    pub control: SettingControl,
}

pub enum SettingControl {
    /// A status pill.
    #[allow(dead_code)]
    Pill(&'static str, SharedString),
    /// A button: icon, label, action.
    Button(&'static str, SharedString, Rc<dyn Fn(&mut App)>),
}

/// An extension of either kind.
pub trait Extension: Send + Sync {
    fn manifest(&self) -> &Manifest;

    /// Joins a channel's watch page with its button and panel; `None`: nothing for this channel.
    fn attach(&self, ctx: &ChannelCtx, cx: &mut App) -> Option<Attached>;

    /// Rows of its own in Settings (a sign-in, a sign-out…).
    fn settings(&self) -> Vec<Setting> {
        Vec::new()
    }

    /// The app forgets the viewer (sign-out, vault reset): any session the extension keeps goes too.
    fn reset(&self) {}
}

/// The native extensions, in Settings' order.
fn native() -> Vec<Arc<dyn Extension>> {
    vec![Arc::new(blerp::Blerp::new())]
}

/// Every extension: the native ones, then the web ones found in the extensions folder.
static ALL: LazyLock<RwLock<Vec<Arc<dyn Extension>>>> = LazyLock::new(|| RwLock::new(load_all()));

fn load_all() -> Vec<Arc<dyn Extension>> {
    let mut all = native();
    for ext in web::discover() {
        if all.iter().any(|e| e.manifest().id == ext.manifest().id) {
            log::warn!(
                "extension {}: its id is taken by another one, skipped",
                ext.manifest().id
            );
            continue;
        }
        all.push(Arc::new(ext));
    }
    all
}

pub fn all() -> Vec<Arc<dyn Extension>> {
    ALL.read().unwrap().clone()
}

/// Rescans the extensions folder; open pages re-attach.
pub fn rescan() {
    *ALL.write().unwrap() = load_all();
    store::bump();
}

pub fn get(id: &str) -> Option<Arc<dyn Extension>> {
    all().into_iter().find(|e| e.manifest().id == id)
}

/// Changes when an extension's button may look different (redraw the pages showing them).
pub fn view_generation() -> u64 {
    store::view_generation()
}

pub fn enabled(id: &str) -> bool {
    store::enabled(id)
}

pub fn set_enabled(id: &str, on: bool) {
    store::set_enabled(id, on);
}

/// The app forgets the viewer: every extension forgets its sessions.
pub fn reset_all() {
    for ext in all() {
        ext.reset();
    }
}

/// A watch page's extensions, attached when it opens and again when one is toggled.
pub struct ChannelHost {
    ctx: ChannelCtx,
    attached: Vec<Attached>,
    generation: Option<u64>,
}

impl ChannelHost {
    pub fn new(slug: &str) -> Self {
        ChannelHost {
            ctx: ChannelCtx {
                slug: SharedString::from(slug.to_string()),
                shared: Rc::new(ChannelShared::default()),
            },
            attached: Vec::new(),
            generation: None,
        }
    }

    /// What the page keeps current (the channel id, whether it's being watched).
    pub fn shared(&self) -> &ChannelShared {
        &self.ctx.shared
    }

    /// Attaches the enabled extensions when that changed (call it as the page draws).
    pub fn sync(&mut self, cx: &mut App) {
        let generation = store::generation();
        if self.generation == Some(generation) {
            return;
        }
        self.generation = Some(generation);
        self.attached = all()
            .into_iter()
            .filter(|e| store::enabled(&e.manifest().id))
            .filter_map(|e| e.attach(&self.ctx, cx))
            .collect();
    }

    /// The chat header's buttons, in the extensions' order.
    pub fn buttons(&self, cx: &App) -> Vec<ChatButton> {
        self.attached
            .iter()
            .filter_map(|a| {
                let state = (a.button)(cx)?;
                let icon = get(&a.id)?.manifest().icon.clone();
                Some(ChatButton {
                    id: a.id.clone(),
                    icon,
                    state,
                })
            })
            .collect()
    }

    /// Extension `id`'s button was clicked at `anchor` (screen, physical px); returns a native panel's view to show
    /// under it (a web panel opens by itself).
    pub fn open(&self, id: &str, anchor: Option<[i32; 4]>, near: Option<isize>) -> Option<AnyView> {
        let attached = self.attached.iter().find(|a| a.id == id)?;
        match &attached.opener {
            Opener::View(view) => Some(view.clone()),
            Opener::Web(panel) => {
                panel.open(&self.ctx, anchor, near);
                None
            }
        }
    }
}
