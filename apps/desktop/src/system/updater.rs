//! Updates from GitHub releases (Android's `UpdateRepository`), checked at start and every 6 hours unless off.
//! "Download & install" verifies size and SHA-256, unpacks with `tar.exe` and hands over to a script that waits
//! for this process to exit, copies the files over and restarts. Nothing installs without being asked.

use crate::system::i18n::{t, tf};
use crate::root::{Root, Route, go};
use crate::{system::rt, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, App, Corner, Div, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    WeakEntity, div, prelude::*, px,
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
/// The desktop releases, served with the site (scripts/release/update_manifests.py). GitHub's release list is the
/// fallback when the site can't be reached.
pub const MANIFEST_URL: &str = "https://xacnio.github.io/kcik-tv-app/updates/desktop.json";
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

    /// The Windows desktop build (`KCIKTV_…x64….zip`), if this release has one.
    pub fn desktop_asset(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".zip") && a.name.contains("KCIKTV_") && n.contains("x64")
        })
    }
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
    /// `stable` or `beta`; `None`: beta for pre-release or 0.x builds, else stable.
    channel: Option<String>,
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

/// `true` for the beta channel (pre-releases too).
pub fn beta_channel() -> bool {
    match SAVED.read().unwrap().channel.as_deref() {
        Some(c) => c == "beta",
        None => {
            let v = current_version();
            parse_version(v).1 || v.starts_with("0.") || v.contains("beta")
        }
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

pub fn set_beta_channel(beta: bool, cx: &mut App) {
    SAVED.write().unwrap().channel = Some(if beta { "beta" } else { "stable" }.into());
    save();
    check(cx);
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
                    let beta = beta_channel();
                    let on_channel: Vec<&Release> =
                        releases.iter().filter(|r| beta || !r.prerelease).collect();
                    let current = current_version();
                    s.newest = on_channel.first().map(|r| (*r).clone());
                    s.update = on_channel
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
                .is_some_and(|r| r.body.as_deref().is_some_and(|b| !b.trim().is_empty())) =>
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

/// Saves the update's zip in the Downloads folder, then shows it in Explorer.
pub fn download(cx: &mut App) {
    fetch_update(false, cx);
}

/// Downloads, unpacks and restarts into the update; where that can't work, shows the zip like [`download`].
pub fn install(cx: &mut App) {
    fetch_update(can_install(), cx);
}

/// Whether "Download & install" can work here: Windows, and the app's folder is writable.
pub fn can_install() -> bool {
    static WRITABLE: LazyLock<bool> = LazyLock::new(|| {
        if !cfg!(windows) {
            return false;
        }
        let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.to_path_buf()))
        else {
            return false;
        };
        let probe = dir.join(format!(".kciktv-write-test-{}", std::process::id()));
        let ok = std::fs::write(&probe, b"").is_ok();
        let _ = std::fs::remove_file(&probe);
        ok
    });
    *WRITABLE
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
            if let Some(Ok(zip)) = &result {
                STATE.write().unwrap().download = Download::Installing;
                let _ = cx.update(|cx| cx.refresh_windows());
                let zip = zip.clone();
                let prepared = cx
                    .background_executor()
                    .spawn(async move { prepare_install(&zip) })
                    .await;
                match prepared.and_then(|script| launch(&script)) {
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
        "KCIKTV_update.zip".into()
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
    let part = target.with_extension("zip.part");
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

/// Unpacks `zip` next to it and writes the script that swaps the files in; returns the script.
#[cfg(windows)]
fn prepare_install(zip: &std::path::Path) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let work = zip.parent().ok_or("no folder")?.to_path_buf();
    let unpacked = work.join("unpacked");
    let _ = std::fs::remove_dir_all(&unpacked);
    std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
    let tar = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join("tar.exe"))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("tar.exe"));
    let status = std::process::Command::new(tar)
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(&unpacked)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("tar: {e}"))?;
    if !status.success() {
        return Err(format!("unpacking failed ({status})"));
    }
    // `KCIKTV\kciktv.exe` in the release zip; the zip's root or any one folder will do too.
    let has_exe = |dir: &std::path::Path| dir.join("kciktv.exe").is_file();
    let source = if has_exe(&unpacked) {
        unpacked.clone()
    } else {
        std::fs::read_dir(&unpacked)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.is_dir() && has_exe(p))
            .ok_or("the update has no kciktv.exe")?
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = exe.parent().ok_or("no app folder")?.to_path_buf();
    let quote = |p: &std::path::Path| {
        let s = p.display().to_string();
        if s.contains(['%', '"', '\r', '\n']) {
            Err(format!("unusable path: {s}"))
        } else {
            Ok(s)
        }
    };
    let (source, target, work_s) = (quote(&source)?, quote(&target)?, quote(&work)?);
    let pid = std::process::id();
    let script = [
        "@echo off".to_string(),
        "setlocal".into(),
        "set /a tries=0".into(),
        ":wait".into(),
        format!("tasklist /FI \"PID eq {pid}\" /NH 2>NUL | find \" {pid} \" >NUL"),
        "if errorlevel 1 goto copy".into(),
        "set /a tries+=1".into(),
        "if %tries% GEQ 120 goto copy".into(),
        "ping -n 2 127.0.0.1 >NUL".into(),
        "goto wait".into(),
        ":copy".into(),
        "ping -n 2 127.0.0.1 >NUL".into(),
        format!("robocopy \"{source}\" \"{target}\" /E /R:10 /W:1 /NFL /NDL /NJH /NJS /NP >NUL"),
        format!("start \"\" \"{target}\\kciktv.exe\""),
        format!("rmdir /S /Q \"{work_s}\\unpacked\""),
        format!("del /Q \"{}\"", quote(zip)?),
        "(goto) 2>NUL & del \"%~f0\"".into(),
    ]
    .join("\r\n")
        + "\r\n";
    let path = work.join("install-update.cmd");
    std::fs::write(&path, script).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(not(windows))]
fn prepare_install(_zip: &std::path::Path) -> Result<PathBuf, String> {
    Err("not supported on this system".into())
}

/// Starts the install script hidden; it outlives this process.
#[cfg(windows)]
fn launch(script: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(script)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn launch(_script: &std::path::Path) -> Result<(), String> {
    Err("not supported on this system".into())
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.)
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
                .content(move |_, _, cx| {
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
                                    .child(release.body.clone().unwrap_or_default()),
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
                .child(tf("update_available", &[&update.version()])),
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
    fn versions() {
        assert!(is_newer("2.4.6-beta-4d98436", "0.1.0"));
        assert!(is_newer("v2.4.6", "2.4.6-beta"));
        assert!(!is_newer("2.4.6-beta-4d98436", "2.4.6"));
        assert!(!is_newer("2.4.5", "2.4.6-beta"));
        assert!(!is_newer("2.4.6-beta-4d98436", "2.4.6-beta-1234567"));
        assert!(same_version("v2.4.6-beta-abc1234", "2.4.6-beta"));
        let r = Release {
            assets: vec![
                Asset {
                    name: "KCIKTV-2.4.6.apk".into(),
                    ..Default::default()
                },
                Asset {
                    name: "KCIKTV_2.4.6_windows_x64.zip".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            r.desktop_asset().unwrap().name,
            "KCIKTV_2.4.6_windows_x64.zip"
        );
        assert_eq!(safe_name("a/b:c.zip"), "abc.zip");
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
                {"name":"KCIKTV_0.2.0_windows_x64.zip","browser_download_url":"https://x/y.zip","size":1,"digest":null}]}]}"#,
        )
        .unwrap();
        assert_eq!(m.releases[0].version(), "0.2.0");
        assert!(m.releases[0].desktop_asset().is_some());
    }
}
