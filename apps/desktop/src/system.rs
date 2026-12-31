//! App and OS plumbing: files, settings on disk, the language, the tray, launching, updates and
//! the services that run in the background.

pub(crate) mod analytics;
pub(crate) mod app_icon;
pub(crate) mod assets;
pub(crate) mod background;
pub(crate) mod discord;
pub(crate) mod ext;
pub(crate) mod gaming;
pub(crate) mod golive;
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) mod hang_watch;
pub(crate) mod i18n;
pub(crate) mod launch;
pub(crate) mod platform;
pub(crate) mod prefs;
pub(crate) mod presence;
pub(crate) mod profile;
pub(crate) mod protocol;
pub(crate) mod rt;
#[cfg(test)]
mod rtl_tests;
pub(crate) mod secret;
pub(crate) mod storage;
pub(crate) mod tray;
pub(crate) mod updater;
pub(crate) mod window_state;
pub(crate) mod wireguard;
pub(crate) mod kasada;
pub(crate) mod webview;
