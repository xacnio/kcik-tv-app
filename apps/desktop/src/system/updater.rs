//! Updates from GitHub releases (Android's `UpdateRepository`), checked at start and every 6 hours unless off.
//! Each system takes its own file: the Windows setup, the Linux .deb, .rpm or .tar.gz, the macOS .dmg. The
//! download is checked against its size and SHA-256. On Windows "Download & install" runs the setup silently;
//! it closes this app, installs and opens it again. Elsewhere the package is saved to Downloads and shown.
//! Nothing installs without being asked.

use crate::system::i18n::{t, tf};
use crate::root::{Root, Route, go};
use crate::{system::rt, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, App, Corner, Div, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    WeakEntity, Window, div, prelude::*, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::popover::Popover;
use kciktv_core::Endpoint;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

pub const OWNER: &str = "xacnio";
pub const REPO: &str = "kcik-tv-app";
pub const REPO_URL: &str = "https://github.com/xacnio/kcik-tv-app";
pub const RELEASES_URL: &str = "https://github.com/xacnio/kcik-tv-app/releases";
/// The desktop releases, served with the site (scripts/update_manifests.py). GitHub's release list is the
/// fallback when the site can't be reached.
pub const MANIFEST_URL: &str = "https://kcik-tv.xacnio.dev/updates/desktop.json";
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Release {
    pub tag_name: String,
    pub name: Option<String>,
    pub body: Option<String>,
    pub html_url: String,
    pub prerelease: bool,
    pub draft: bool,
    pub published_at: Option<String>,
    pub assets: Vec<Asset>,
}

/// updates/desktop.json: the desktop releases in the shape of GitHub's release list.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Manifest {
    releases: Vec<Release>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
    /// `sha256:<hex>`, on releases GitHub computed it for.
    pub digest: Option<String>,
}

/// The tag prefix of desktop releases. Android (`v…`) and the extension (`extension-v…`) release under their own.
pub const TAG_PREFIX: &str = "desktop-";

impl Release {
    /// A desktop release (`desktop-v0.2.0`), not an Android or extension one.
    pub fn is_desktop(&self) -> bool {
        let tag = self.tag_name.trim();
        tag.get(..TAG_PREFIX.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(TAG_PREFIX))
    }

    /// `desktop-v0.2.0-beta` → `0.2.0-beta`; `v2.4.6-beta-4d98436` → `2.4.6-beta-4d98436`.
    pub fn version(&self) -> &str {
        let tag = self.tag_name.trim();
        let tag = if self.is_desktop() { &tag[TAG_PREFIX.len()..] } else { tag };
        tag.trim_start_matches(['v', 'V'])
    }

    /// This system's desktop build, if this release has one (see [`package_suffixes`]).
    pub fn desktop_asset(&self) -> Option<&Asset> {
        package_suffixes().iter().find_map(|suffix| {
            self.assets.iter().find(|a| {
                a.name.starts_with("KCIKTV_") && a.name.to_ascii_lowercase().ends_with(suffix)
            })
        })
    }
}

/// The ends of this system's release files (`KCIKTV_<version>_<end>`), in order of preference.
fn package_suffixes() -> &'static [&'static str] {
    if cfg!(all(windows, target_arch = "aarch64")) {
        &["_windows_arm64_setup.exe"]
    } else if cfg!(windows) {
        &["_windows_x64_setup.exe"]
    } else if cfg!(target_os = "macos") {
        &["_macos_universal.dmg"]
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        linux_suffixes(["_linux_arm64.deb", "_linux_aarch64.rpm", "_linux_aarch64.tar.gz"])
    } else if cfg!(target_os = "linux") {
        linux_suffixes(["_linux_amd64.deb", "_linux_x86_64.rpm", "_linux_x86_64.tar.gz"])
    } else {
        &[]
    }
}

/// Linux: the package this distribution installs (.deb on Debian and Ubuntu, .rpm on Fedora, openSUSE and
/// their kin), else the archive.
fn linux_suffixes(files: [&'static str; 3]) -> &'static [&'static str] {
    static PICKED: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    PICKED.get_or_init(|| {
        let [deb, rpm, archive] = files;
        let has = |path: &str| std::path::Path::new(path).exists();
        if has("/usr/bin/dpkg") {
            vec![deb, archive]
        } else if has("/usr/bin/rpm") {
            vec![rpm, archive]
        } else {
            vec![archive]
        }
    })
}

/// `2.4.6-beta-4d98436` → ((2, 4, 6), has a pre-release part). A build hash after it is ignored.
fn parse_version(v: &str) -> ((u64, u64, u64), bool) {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, rest) = v.split_once(['-', '+']).unwrap_or((v, ""));
    let mut nums = core
        .split('.')
        .map(|p| p.trim().parse::<u64>().unwrap_or(0));
    let triple = (
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
    );
    let pre = rest.split(['-', '+']).next().is_some_and(|p| {
        p.chars().any(|c| c.is_ascii_alphabetic()) && !p.chars().all(|c| c.is_ascii_hexdigit())
    });
    (triple, pre)
}

/// Whether `candidate` is newer than `current` (a release beats a pre-release of the same number).
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (a, a_pre) = parse_version(candidate);
    let (b, b_pre) = parse_version(current);
    a > b || (a == b && b_pre && !a_pre)
}

fn same_version(a: &str, b: &str) -> bool {
    parse_version(a) == parse_version(b)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    last_seen_version: Option<String>,
    /// Checks at start and every 6 hours (`None`: on).
    auto_check: Option<bool>,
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
    Some(crate::system::secret::config_dir()?.join("updates.json"))
}

fn save() {
    let Some(p) = path() else { return };
    let Ok(json) = serde_json::to_vec_pretty(&*SAVED.read().unwrap()) else {
        return;
    };
    if let Err(e) = crate::system::secret::write_private(&p, &json) {
        log::warn!("saving the update choices failed: {e}");
    }
}

/// Whether updates are checked automatically (at start and every 6 hours).
pub fn auto_check() -> bool {
    SAVED.read().unwrap().auto_check.unwrap_or(true)
}

pub fn set_auto_check(on: bool, cx: &mut App) {
    SAVED.write().unwrap().auto_check = Some(on);
    save();
    if on && STATE.read().unwrap().checked_at.is_none() {
        check(cx);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Download {
    Idle,
    Running {
        done: u64,
        total: Option<u64>,
    },
    /// Unpacking the update before the app restarts into it.
    Installing,
    Done(PathBuf),
    Failed(String),
}

struct State {
    checking: bool,
    checked_at: Option<Instant>,
    error: Option<String>,
    /// The newest release on the channel, with or without a desktop build.
    newest: Option<Release>,
    /// A newer release with a desktop build.
    update: Option<Release>,
    /// This version's release, for "What's new".
    current: Option<Release>,
    download: Download,
    dismissed: bool,
    whats_new: bool,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
    RwLock::new(State {
        checking: false,
        checked_at: None,
        error: None,
        newest: None,
        update: None,
        current: None,
        download: Download::Idle,
        dismissed: false,
        whats_new: false,
    })
});

/// What the About page shows.
pub struct Status {
    pub checking: bool,
    pub error: Option<String>,
    pub newest: Option<Release>,
    pub update: Option<Release>,
    pub checked: bool,
    pub download: Download,
}

pub fn status() -> Status {
    let s = STATE.read().unwrap();
    Status {
        checking: s.checking,
        error: s.error.clone(),
        newest: s.newest.clone(),
        update: s.update.clone(),
        checked: s.checked_at.is_some(),
        download: s.download.clone(),
    }
}

/// Checks now and every 6 hours (once), while the automatic check is on.
pub fn start(cx: &mut App) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            if cx
                .update(|cx| {
                    if auto_check() {
                        check(cx)
                    }
                })
                .is_err()
            {
                return;
            }
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

/// Fetches the release list now.
pub fn check(cx: &mut App) {
    {
        let mut s = STATE.write().unwrap();
        if s.checking {
            return;
        }
        s.checking = true;
        s.error = None;
    }
    cx.refresh_windows();
    let fetch = rt::spawn(async move {
        let manifest = rt::http()
            .send(kciktv_core::http::Request::get(MANIFEST_URL).header("Accept", "application/json"))
            .await
            .and_then(|reply| reply.into_json::<Manifest>());
        match manifest {
            Ok(m) => Ok(m.releases),
            Err(_) => {
                log::info!("the update manifest is not reachable, asking GitHub");
                let req = Endpoint::GetReleases {
                    owner: OWNER.into(),
                    repo: REPO.into(),
                }
                .request()
                .header("Accept", "application/vnd.github+json")
                .query("per_page", 30);
                rt::http().send(req).await?.into_json::<Vec<Release>>()
            }
        }
    });
    cx.spawn(async move |cx| {
        let result = fetch.await;
        {
            let mut s = STATE.write().unwrap();
            s.checking = false;
            s.checked_at = Some(Instant::now());
            match result {
                Some(Ok(mut releases)) => {
                    // Only desktop releases: the Android and extension ones have tags of their own.
                    releases.retain(|r| !r.draft && r.is_desktop());
                    releases.sort_by(|a, b| b.published_at.cmp(&a.published_at));
                    // One update channel: every release is for everyone.
                    let current = current_version();
                    s.newest = releases.first().cloned();
                    s.update = releases
                        .iter()
                        .find(|r| r.desktop_asset().is_some() && is_newer(r.version(), current))
                        .map(|r| (*r).clone());
                    s.current = releases
                        .iter()
                        .find(|r| same_version(r.version(), current))
                        .cloned();
                    if let Some(u) = &s.update {
                        log::info!("an update is available: {}", u.tag_name);
                    }
                }
                Some(Err(e)) => {
                    log::warn!("checking for updates failed: {e}");
                    s.error = Some(e.to_string());
                }
                None => {}
            }
            note_version(&mut s);
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// After an update, offers this version's notes once; on a first run, just remembers the version.
fn note_version(s: &mut State) {
    let current = current_version().to_string();
    let last = SAVED.read().unwrap().last_seen_version.clone();
    match last {
        Some(v) if v == current => {}
        Some(_)
            if s.current
                .as_ref()
                .is_some_and(|r| r.body.as_deref().is_some_and(|b| !notes_text(b).is_empty())) =>
        {
            s.whats_new = true
        }
        _ => {
            SAVED.write().unwrap().last_seen_version = Some(current);
            save();
        }
    }
}

fn mark_seen() {
    STATE.write().unwrap().whats_new = false;
    SAVED.write().unwrap().last_seen_version = Some(current_version().to_string());
    save();
}

/// Saves the update's file in the Downloads folder, then shows it in the file manager.
pub fn download(cx: &mut App) {
    fetch_update(false, cx);
}

/// Downloads the setup and runs it, which restarts into the update; where that can't work, shows the file like
/// [`download`].
pub fn install(cx: &mut App) {
    fetch_update(can_install(), cx);
}

/// Whether "Download & install" can work here: Windows, where the setup updates the installed app.
pub fn can_install() -> bool {
    cfg!(windows)
}

fn fetch_update(install: bool, cx: &mut App) {
    let Some(asset) = STATE
        .read()
        .unwrap()
        .update
        .as_ref()
        .and_then(|r| r.desktop_asset().cloned())
    else {
        return;
    };
    {
        let mut s = STATE.write().unwrap();
        if matches!(s.download, Download::Running { .. } | Download::Installing) {
            return;
        }
        s.download = Download::Running {
            done: 0,
            total: (asset.size > 0).then_some(asset.size),
        };
    }
    cx.refresh_windows();
    let dir = if install {
        let dir = std::env::temp_dir().join("KCIKTV-update");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    } else {
        dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(std::env::temp_dir)
    };
    let target = dir.join(safe_name(&asset.name));
    let work = rt::spawn(fetch_to(asset.clone(), target));
    cx.spawn(async move |cx| {
        let finished = std::sync::Arc::new(AtomicBool::new(false));
        let ticker = {
            let finished = finished.clone();
            cx.spawn(async move |cx| {
                while !finished.load(Ordering::Acquire) {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    let _ = cx.update(|cx| cx.refresh_windows());
                }
            })
        };
        let mut result = work.await;
        finished.store(true, Ordering::Release);
        drop(ticker);
        if install {
            if let Some(Ok(setup)) = &result {
                STATE.write().unwrap().download = Download::Installing;
                let _ = cx.update(|cx| cx.refresh_windows());
                match run_setup(setup) {
                    Ok(()) => {
                        log::info!("installing the update; restarting");
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                    Err(e) => {
                        log::warn!("installing the update failed: {e}");
                        result = Some(Err(e));
                    }
                }
            }
        }
        let done = {
            let mut s = STATE.write().unwrap();
            s.download = match result {
                Some(Ok(path)) => Download::Done(path),
                Some(Err(e)) => {
                    log::warn!("downloading the update failed: {e}");
                    Download::Failed(e)
                }
                None => Download::Failed("cancelled".into()),
            };
            match &s.download {
                Download::Done(p) => Some(p.clone()),
                _ => None,
            }
        };
        let _ = cx.update(|cx| {
            if let Some(path) = done {
                cx.reveal_path(&path);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn safe_name(name: &str) -> String {
    let n: String = name
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    if n.trim().is_empty() {
        "KCIKTV_update".into()
    } else {
        n
    }
}

/// Streams the asset into `target` via a `.part` file with progress, checking size and SHA-256 against GitHub's.
async fn fetch_to(asset: Asset, target: PathBuf) -> Result<PathBuf, String> {
    use sha2::Digest;
    let url = asset.browser_download_url.clone();
    let client = reqwest::Client::builder()
        .user_agent(kciktv_core::http::USER_AGENT)
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let mut reply = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !reply.status().is_success() {
        return Err(format!("HTTP {}", reply.status().as_u16()));
    }
    let total = reply.content_length();
    let mut part = target.clone().into_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut done = 0u64;
    let mut hash = sha2::Sha256::new();
    while let Some(chunk) = reply.chunk().await.map_err(|e| e.to_string())? {
        std::io::Write::write_all(&mut file, &chunk).map_err(|e| e.to_string())?;
        hash.update(&chunk);
        done += chunk.len() as u64;
        STATE.write().unwrap().download = Download::Running { done, total };
    }
    drop(file);
    let fail = |why: String| {
        let _ = std::fs::remove_file(&part);
        Err(why)
    };
    if asset.size > 0 && done != asset.size {
        return fail(format!("size mismatch: {done} of {} bytes", asset.size));
    }
    if let Some(expected) = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
    {
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !got.eq_ignore_ascii_case(expected.trim()) {
            return fail("checksum mismatch".into());
        }
    }
    let _ = std::fs::remove_file(&target);
    std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Runs the downloaded setup silently: it closes this app (Restart Manager), installs over it and opens it again
/// (`/RELAUNCH`, see apps/desktop/installer/kciktv.iss). It keeps the earlier install's place: for all users
/// (Program Files, asks for administrator rights) or for this user only.
#[cfg(windows)]
fn run_setup(setup: &std::path::Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let for_everyone = [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramFiles(x86)")]
        .into_iter()
        .flatten()
        .any(|dir| exe.starts_with(dir));
    std::process::Command::new(setup)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"])
        .arg(if for_everyone { "/ALLUSERS" } else { "/CURRENTUSER" })
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("the setup did not start: {e}"))
}

#[cfg(not(windows))]
fn run_setup(_setup: &std::path::Path) -> Result<(), String> {
    Err("not supported on this system".into())
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.)
}

/// A release's notes as the app shows them: its "What's new", without the title line (the app names the
/// version itself), the first-start help and the commit list.
pub fn notes_text(body: &str) -> String {
    let body = body.replace("\r\n", "\n");
    let mut end = body.len();
    for cut in ["\n### First start", "\n<details>", "\n<!-- downloads -->"] {
        if let Some(i) = body.find(cut) {
            end = end.min(i);
        }
    }
    let text = body[..end].trim();
    let text = match text.split_once('\n') {
        Some((first, rest)) if first.starts_with("## ") => rest.trim(),
        None if text.starts_with("## ") => "",
        _ => text,
    };
    text.to_string()
}

/// [`notes_text`] drawn as Markdown.
pub fn notes_view(id: &str, body: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    gpui_component::text::TextView::markdown(
        SharedString::from(id.to_string()),
        notes_text(body),
        window,
        cx,
    )
    .text_sm()
    .text_color(theme::muted())
    .w_full()
    .min_w_0()
    .style(gpui_component::text::TextViewStyle::default().paragraph_gap(gpui::rems(0.5)))
    .into_any_element()
}

static SHORT: AtomicBool = AtomicBool::new(false);

/// The top bar is short of room: the update banner names only the version.
pub fn set_short(short: bool) {
    SHORT.store(short, Ordering::Relaxed);
}

/// About what [`banner`] takes of the top bar (0 with none), `short` or not, `text_w` measuring a label as the
/// top bar does.
pub fn banner_width(short: bool, text_w: impl Fn(&str) -> f32) -> f32 {
    let s = STATE.read().unwrap();
    if s.whats_new {
        return match &s.current {
            Some(_) => text_w(&tf("whats_new_in", &[&current_version()])) + 16. + 6. + 24.,
            None => 0.,
        };
    }
    let Some(update) = s.update.as_ref().filter(|_| !s.dismissed) else {
        return 0.;
    };
    let Some(asset) = update.desktop_asset() else {
        return 0.;
    };
    let label = if short {
        update.version().to_string()
    } else {
        tf("update_available", &[&update.version()]).to_string()
    };
    let action = format!("{} · {}", t("update_install"), mb(asset.size));
    // Paddings, the rocket, the button's icon and padding, notes and close, the gaps.
    text_w(&label) + text_w(&action) + 162.
}

/// The update banner (or "What's new" after an update), or nothing.
pub fn banner(root: WeakEntity<Root>, _cx: &mut App) -> Option<AnyElement> {
    let s = STATE.read().unwrap();
    if s.whats_new {
        let release = s.current.clone()?;
        drop(s);
        let trigger = Button::new("whats-new").ghost().child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_sm()
                .text_color(theme::accent())
                .font_weight(FontWeight::SEMIBOLD)
                .child(ui::icon("sparkles", 16.).text_color(theme::accent()))
                .child(tf("whats_new_in", &[&current_version()])),
        );
        return Some(
            Popover::new("whats-new-popover")
                .appearance(false)
                .anchor(Corner::TopRight)
                .trigger(trigger)
                .on_open_change(|open, _, _| {
                    if !*open {
                        mark_seen();
                    }
                })
                .content(move |_, window, cx| {
                    let popover = cx.entity();
                    let url = release.html_url.clone();
                    widgets::pop_in(
                        "whats-new-anim",
                        theme::menu_pane()
                            .relative()
                            .child(theme::rim(theme::R_FLOAT))
                            .p(px(theme::S4))
                            .flex()
                            .flex_col()
                            .gap(px(theme::S3))
                            .w(px(460.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(theme::S3))
                                    .child(crate::pages::settings::glow_tile("sparkles", 38.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_lg()
                                                    .font_weight(FontWeight::BOLD)
                                                    .truncate()
                                                    .child(release.name.clone().unwrap_or_else(
                                                        || release.tag_name.clone(),
                                                    )),
                                            )
                                            .child(
                                                div().text_xs().text_color(theme::dim()).child(tf(
                                                    "whats_new_in",
                                                    &[&current_version()],
                                                )),
                                            ),
                                    ),
                            )
                            .child(widgets::divider())
                            .child(
                                div()
                                    .id("whats-new-body")
                                    .max_h(px(360.))
                                    .overflow_y_scroll()
                                    .text_sm()
                                    .text_color(theme::muted())
                                    .child(notes_view(
                                        "whats-new-notes",
                                        release.body.as_deref().unwrap_or_default(),
                                        window,
                                        cx,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap(px(theme::S2))
                                    .child(
                                        widgets::button_icon(
                                            "whats-new-open",
                                            Some("external-link"),
                                            t("open_on_github"),
                                        )
                                        .on_click(move |_, _, cx| cx.open_url(&url)),
                                    )
                                    .child(
                                        widgets::primary_button_icon(
                                            "whats-new-ok",
                                            Some("check"),
                                            t("got_it"),
                                        )
                                        .on_click(
                                            move |_, window, cx| {
                                                mark_seen();
                                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                                                cx.refresh_windows();
                                            },
                                        ),
                                    ),
                            ),
                    )
                })
                .into_any_element(),
        );
    }
    let update = s.update.clone().filter(|_| !s.dismissed)?;
    let progress = s.download.clone();
    drop(s);
    let asset = update.desktop_asset()?.clone();
    let mut bar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::S2))
        .h(px(36.))
        .pl(px(12.))
        .pr(px(4.))
        .rounded_full()
        .bg(theme::selected_fill())
        .border_1()
        .border_color(theme::alpha(theme::accent_hex(), 0.35))
        .shadow(vec![gpui::BoxShadow {
            color: theme::alpha(0x000000, 0.3),
            offset: gpui::point(px(0.), px(2.)),
            blur_radius: px(14.),
            spread_radius: px(-2.),
        }])
        .text_sm()
        .child(ui::icon("rocket", 16.).text_color(theme::accent()))
        .child(
            div()
                .text_color(theme::accent())
                .font_weight(FontWeight::SEMIBOLD)
                .child(if SHORT.load(Ordering::Relaxed) {
                    SharedString::from(update.version().to_string())
                } else {
                    tf("update_available", &[&update.version()])
                }),
        );
    let small = |b: gpui::Stateful<Div>| b.h(px(28.)).px(px(10.)).rounded_full();
    bar = match progress {
        Download::Idle if can_install() => bar.child(
            small(widgets::primary_button_icon(
                "update-install",
                Some("download"),
                format!("{} · {}", t("update_install"), mb(asset.size)),
            ))
            .on_click(|_, _, cx| install(cx)),
        ),
        Download::Idle => bar.child(
            small(widgets::primary_button_icon(
                "update-download",
                Some("download"),
                format!("{} · {}", t("download"), mb(asset.size)),
            ))
            .on_click(|_, _, cx| download(cx)),
        ),
        Download::Installing => bar.child(ui::spinner("update-spin", 14.)).child(
            div()
                .text_xs()
                .text_color(theme::muted())
                .child(t("update_installing")),
        ),
        Download::Running { done, total } => {
            let fraction = total.filter(|t| *t > 0).map(|t| done as f32 / t as f32);
            bar.child(ui::spinner("update-spin", 14.)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .w(px(110.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(match fraction {
                                Some(f) => {
                                    tf("downloading_percent", &[&((f * 100.) as i64)]).to_string()
                                }
                                None => format!("{} {}", t("downloading"), mb(done)),
                            }),
                    )
                    .child(crate::account::rewards::accent_bar(fraction.unwrap_or(0.), 4.)),
            )
        }
        Download::Done(path) => bar.child(
            small(widgets::primary_button_icon(
                "update-show",
                Some("folder-open"),
                t("show_in_folder"),
            ))
            .on_click(move |_, _, cx| cx.reveal_path(&path)),
        ),
        Download::Failed(e) => bar
            .child(
                div()
                    .id("update-failed")
                    .child(ui::icon("circle-alert", 16.).text_color(theme::danger()))
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(SharedString::from(format!(
                            "{}: {e}",
                            t("download_failed")
                        )))
                        .build(window, cx)
                    }),
            )
            .child(
                small(widgets::button_icon(
                    "update-retry",
                    Some("refresh-cw"),
                    t("retry"),
                ))
                .on_click(|_, _, cx| {
                    STATE.write().unwrap().download = Download::Idle;
                    if can_install() {
                        install(cx)
                    } else {
                        download(cx)
                    }
                }),
            ),
    };
    let notes = root.clone();
    Some(
        bar.child(
            small(widgets::icon_button(
                "update-notes",
                "info",
                t("update_notes"),
            ))
            .w(px(28.))
            .px_0()
            .on_click(move |_, _, cx| go(&notes, Route::About, cx)),
        )
        .child(
            small(widgets::icon_button("update-dismiss", "x", t("close")))
                .w(px(28.))
                .px_0()
                .on_click(|_, _, cx| {
                    STATE.write().unwrap().dismissed = true;
                    cx.refresh_windows();
                }),
        )
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_keep_only_whats_new() {
        let body = "## KCIKTV Desktop 1.0.1\r\n\r\n### What's new\r\n- **Lighter**\r\n\r\n### First start\r\n- setup\r\n\r\n<details>\r\n- fix(x): y\r\n</details>";
        assert_eq!(notes_text(body), "### What's new\n- **Lighter**");
        assert_eq!(notes_text("## KCIKTV Desktop 1.0.1"), "");
        assert_eq!(notes_text("- just a line"), "- just a line");
    }

    #[test]
    fn versions() {
        assert!(is_newer("2.4.6-beta-4d98436", "0.1.0"));
        assert!(is_newer("v2.4.6", "2.4.6-beta"));
        assert!(!is_newer("2.4.6-beta-4d98436", "2.4.6"));
        assert!(!is_newer("2.4.5", "2.4.6-beta"));
        assert!(!is_newer("2.4.6-beta-4d98436", "2.4.6-beta-1234567"));
        assert!(same_version("v2.4.6-beta-abc1234", "2.4.6-beta"));
        let with = |names: &[&str]| Release {
            assets: names
                .iter()
                .map(|n| Asset {
                    name: (*n).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let r = with(&[
            "KCIKTV-2.4.6.apk",
            "KCIKTV_2.4.6_windows_x64_setup.exe",
            "KCIKTV_2.4.6_windows_arm64_setup.exe",
            "KCIKTV_2.4.6_macos_universal.dmg",
            "KCIKTV_2.4.6_linux_amd64.deb",
            "KCIKTV_2.4.6_linux_x86_64.rpm",
            "KCIKTV_2.4.6_linux_x86_64.tar.gz",
        ]);
        // Each system takes its own file.
        let got = r.desktop_asset().unwrap().name.clone();
        assert!(got.ends_with(package_suffixes()[0]), "{got}");
        if cfg!(all(windows, target_arch = "x86_64")) {
            assert_eq!(got, "KCIKTV_2.4.6_windows_x64_setup.exe");
        }
        // The old portable zip is no update for an installed app.
        assert!(with(&["KCIKTV_2.4.6_windows_x64.zip"]).desktop_asset().is_none());
        assert_eq!(safe_name("a/b:c.exe"), "abc.exe");
        let tagged = |tag: &str| Release {
            tag_name: tag.into(),
            ..Default::default()
        };
        assert!(tagged("desktop-v0.2.0").is_desktop());
        assert!(tagged("Desktop-v0.2.0-beta").is_desktop());
        assert_eq!(tagged("desktop-v0.2.0-beta").version(), "0.2.0-beta");
        assert!(!tagged("v2.4.6-beta-4d98436").is_desktop());
        assert!(!tagged("extension-v0.2.0").is_desktop());
        let m: Manifest = serde_json::from_str(
            r#"{"schema":1,"app":"desktop","releases":[{"tag_name":"desktop-v0.2.0","body":"","assets":[
                {"name":"KCIKTV_0.2.0_windows_x64_setup.exe","browser_download_url":"https://x/y.exe","size":1,"digest":null},
                {"name":"KCIKTV_0.2.0_macos_universal.dmg","browser_download_url":"https://x/y.dmg","size":1,"digest":null},
                {"name":"KCIKTV_0.2.0_linux_x86_64.tar.gz","browser_download_url":"https://x/y.tgz","size":1,"digest":null}]}]}"#,
        )
        .unwrap();
        assert_eq!(m.releases[0].version(), "0.2.0");
        assert!(m.releases[0].desktop_asset().is_some());
    }
}
