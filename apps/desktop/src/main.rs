//! KCIKTV for the desktop: Kick's live streams in a GPUI window, played at low latency through
//! the same Rust core the Android app uses.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod chat;
mod pages;
mod player;
mod root;
mod system;
mod ui;

use gpui::{App, Application, TitlebarOptions, WindowOptions, prelude::*, px, size};

/// 1234 → "1,234"; 12345 → "12.3K", like Kick's counters.
pub fn format_count(n: i64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        n if n >= 10_000 => format!("{:.1}K", n as f64 / 1_000.0),
        n if n >= 1_000 => format!("{},{:03}", n / 1_000, n % 1_000),
        n => n.to_string(),
    }
}

/// A page from the hidden `--route` flag, e.g. `channel:<slug>` or `search:<query>`.
fn parse_route(arg: &str) -> Option<root::Route> {
    use root::Route;
    let (kind, value) = arg.split_once(':').unwrap_or((arg, ""));
    let value = value.to_string();
    Some(match (kind, value.is_empty()) {
        ("home", _) => Route::Home,
        ("browse", _) => Route::Browse,
        ("feed", _) => {
            pages::browse::OPEN_STREAM_FEED.store(true, std::sync::atomic::Ordering::Relaxed);
            Route::Browse
        }
        ("following", _) => Route::Following,
        ("settings", _) => Route::Settings,
        ("login", _) => Route::Login,
        ("drops", _) => Route::Drops,
        ("collectibles", _) => Route::Collectibles,
        ("rewards", _) => Route::Rewards,
        ("inventory", _) => Route::Inventory,
        ("events", _) => Route::Events,
        ("about", _) => Route::About,
        ("channel", false) => Route::Channel { slug: value },
        ("category", false) => Route::Category { slug: value },
        ("search", false) => Route::Search { query: value },
        ("watch", false) => Route::Watch { slug: value },
        // `vod:<uuid>@<channel>`, `clip:<id>[@<channel>]`.
        ("vod", false) | ("clip", false) => {
            let (id, channel) = value.split_once('@').unwrap_or((&value, ""));
            let (id, channel_slug) = (id.to_string(), channel.to_string());
            Route::Vod(if kind == "vod" {
                player::vod::VodTarget::Video {
                    uuid: id,
                    channel_slug,
                }
            } else {
                player::vod::VodTarget::Clip { id, channel_slug }
            })
        }
        _ => return None,
    })
}

/// Appends every panic to `<config>/KCIKTV/crash.log`, since release builds have no console.
fn install_crash_log() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let entry = format!(
            "==== {} v{} thread '{}'\n{info}\n{backtrace}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("?"),
        );
        if let Some(dir) = system::secret::config_dir() {
            let path = dir.join("crash.log");
        // Start over past 1 MB.
            let append = std::fs::metadata(&path)
                .map(|m| m.len() < 1 << 20)
                .unwrap_or(false);
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(append)
                .truncate(!append)
                .open(&path)
            {
                use std::io::Write;
                let _ = file.write_all(entry.as_bytes());
            }
        }
        log::error!("panic: {info}");
        previous(info);
    }));
}

fn main() {
    // Wayland can't hide a window, which the tray needs: with XWayland there, run through it.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
        // SAFETY: first thing in main, before any other thread starts or reads the environment.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    }
    install_crash_log();
    // PulseAudio's client logs every closed connection (each audio output closing) as an error; real output
    // failures come through the player's own "audio output" warning.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,kciktv=debug,pulseaudio::client::reactor=off"),
    )
    .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Another instance is running: hand it the arguments and exit.
    if system::launch::forward_or_listen(&args) {
        return;
    }
    // A channel name, kick.com URL or kciktv:// link; hidden: `--route <page>`.
    let start = system::launch::from_args(&args);
    // Notification clicks relaunch the app through this.
    system::protocol::register_notify();
    // Hidden: `--lang tr` overrides the UI language for this run (not saved).
    if let Some(lang) = std::env::args().skip_while(|a| a != "--lang").nth(1) {
        system::i18n::set_language(&lang);
    }
    // First: with the app lock on, nothing secret opens until the lock screen is passed.
    let vault = account::vault::start();
    // Settings and the proxy must be loaded before the first request.
    system::wireguard::load();
    pages::settings::load();
    ui::appearance::load();
    let layout = system::prefs::get();
    if let Some(width) = layout.chat_width {
        ui::theme::set_chat_w(width);
    }
    if let Some(width) = layout.sidebar_width {
        ui::theme::set_sidebar_open_w(width);
    }
    ui::theme::set_sidebar_collapsed(layout.sidebar_collapsed);
    ui::theme::set_sidebar_hidden(layout.sidebar_hidden);
    Application::new()
        .with_assets(system::assets::Assets)
        .run(move |cx: &mut App| {
            // Start first so stalls of the first window are caught too.
            #[cfg(all(windows, target_arch = "x86_64"))]
            system::hang_watch::start(cx);
            if let Err(e) = cx.text_system().add_fonts(ui::theme::fonts()) {
                log::warn!("fonts: {e:#}");
            }
            gpui_component::init(cx);
            ui::images::start_sweeper(cx);
            // Links in text views go through the same leave-the-app prompt.
            gpui_component::text::set_link_opener(|url, cx| crate::ui::link_prompt::ask(url, cx));
            ui::theme::apply_component_theme(cx);
            system::app_icon::install();
            let (bounds, display_id) = system::window_state::initial(cx);
            let options = WindowOptions {
                window_bounds: Some(bounds),
                display_id,
                titlebar: Some(TitlebarOptions {
                    title: Some("KCIKTV".into()),
                    appears_transparent: true,
                    traffic_light_position: cfg!(target_os = "macos")
                        .then(|| gpui::point(px(14.), px(18.))),
                }),
                window_decorations: cfg!(target_os = "linux")
                    .then_some(gpui::WindowDecorations::Client),
                window_min_size: Some(size(px(system::window_state::MIN_W), px(system::window_state::MIN_H))),
                app_id: system::app_icon::app_id(),
                ..Default::default()
            };
            let opened = cx.open_window(options, move |window, cx| {
                system::tray::install(window, cx);
                let gate = cx.new(|cx| account::lock::Gate::new(vault.clone(), start.clone(), window, cx));
                // See-through: the shell paints the backdrop itself so the Acrylic can show.
                cx.new(|cx| gpui_component::Root::new(gate, window, cx).see_through())
            });
            match opened {
                Ok(handle) => system::background::set_main(handle.into()),
                Err(e) => {
                    log::error!("the window could not be opened: {e}");
                    cx.quit();
                    return;
                }
            }
            // Releases what only the visible window needs while minimized or in the tray.
            system::background::start(cx);
            // The saved video decoder, before any player opens (reading the player settings sets it).
            let _ = player::player_prefs::get();
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            system::tray::start(cx);
            system::launch::start(cx);
            cx.activate(true);
        });
}

/// Background services that start once the app lock is passed.
pub(crate) fn start_services(cx: &mut App) {
    system::updater::start(cx);
    system::analytics::start(cx);
    system::golive::start(cx);
    chat::chats::start(cx);
    chat::secure::start(cx);
}
