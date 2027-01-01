//! While the main window is minimized or in the tray, a grace period later the decoded pictures, emotes, kept
//! pages and hover previews are released and the heap handed back (in the tray the pages still held too);
//! hidden web windows close sooner ([`away`]). In the tray the live stream continues as sound only (the players stop decoding pictures of
//! their own once minimized).

use gpui::{AnyWindowHandle, App};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How often the window's state is checked.
const TICK: Duration = Duration::from_secs(1);
/// Minimized this long: release. Long enough that a quick minimize and restore stays instant.
const MINIMIZED_GRACE: Duration = Duration::from_secs(12);
/// In the tray this long: release (the window was put away on purpose).
const TRAY_GRACE: Duration = Duration::from_secs(2);
/// How often pages kept for a quick return are checked (see [`crate::root::Root::release_kept`]).
const KEPT_EVERY: Duration = Duration::from_secs(30);

static MAIN: OnceLock<AnyWindowHandle> = OnceLock::new();
static VISIBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MINIMIZED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the main window is minimized, as of the last second (X11 and macOS tell; Wayland can't).
pub fn minimized() -> bool {
    MINIMIZED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the main window is visible, as of the last second.
pub fn visible() -> bool {
    VISIBLE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Out of sight past the grace period: what only the visible window needs has been let go (any thread).
pub fn away() -> bool {
    AWAY.load(std::sync::atomic::Ordering::Relaxed)
}

/// The main window, set once it's open.
pub fn set_main(handle: AnyWindowHandle) {
    let _ = MAIN.set(handle);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    Visible,
    Minimized,
    Tray,
}

fn seen(cx: &mut App) -> Option<Seen> {
    if crate::system::tray::is_hidden() {
        return Some(Seen::Tray);
    }
    let handle = MAIN.get()?;
    handle
        .update(cx, |_, window, _| {
            let minimized = if cfg!(windows) {
                crate::player::popout::minimized(crate::player::media_controls::native_handle(window))
            } else {
                window.is_minimized()
            };
            MINIMIZED.store(minimized, std::sync::atomic::Ordering::Relaxed);
            if minimized {
                Seen::Minimized
            } else {
                Seen::Visible
            }
        })
        .ok()
}

/// Watches the main window for as long as the app runs.
pub fn start(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut state = Seen::Visible;
        let mut since = Instant::now();
        let mut released = false;
        let mut kept_at = Instant::now();
        loop {
            cx.background_executor().timer(TICK).await;
            let Ok(now) = cx.update(seen) else { return };
            let Some(now) = now else { continue };
            VISIBLE.store(now == Seen::Visible, std::sync::atomic::Ordering::Relaxed);
            if now != state {
                // Sound only in the tray, the picture back as soon as it leaves; the saved choice is untouched.
                if now == Seen::Tray || state == Seen::Tray {
                    let on = now == Seen::Tray;
                    let _ = cx.update(|cx| {
                        if let Some(watch) = crate::player::watch::current(cx) {
                            watch.update(cx, |w, cx| w.set_background_audio(on, cx));
                        }
                    });
                }
                state = now;
                since = Instant::now();
                released = false;
                AWAY.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            let grace = match state {
                Seen::Visible => None,
                Seen::Minimized => Some(MINIMIZED_GRACE),
                Seen::Tray => Some(TRAY_GRACE),
            };
            if !released && grace.is_some_and(|g| since.elapsed() >= g) {
                released = true;
                AWAY.store(true, std::sync::atomic::Ordering::Relaxed);
                let _ = cx.update(release);
            } else if released {
                // Paused after going out of sight (media keys, the tray menu).
                let _ = cx.update(|cx| {
                    if release_paused(cx) {
                        give_back_later(cx);
                    }
                });
            }
            if kept_at.elapsed() >= KEPT_EVERY {
                kept_at = Instant::now();
                let _ = cx.update(|cx| {
                    if let Some(root) = crate::root::current() {
                        root.update(cx, |r, _| r.release_kept(false));
                    }
                });
            }
        }
    })
    .detach();
}

/// Releases what only the visible window needs.
fn release(cx: &mut App) {
    if let Some(root) = crate::root::current() {
        root.update(cx, |r, _| r.release_kept(true));
    }
    release_paused(cx);
    // A hover preview whose mouse-leave never came (the window went away under it).
    crate::player::card_preview::close(cx);
    crate::player::side_peek::close(cx);
    crate::ui::backdrop::clear(cx);
    let pictures = crate::ui::images::release_decoded(cx);
    let emotes = crate::chat::chat_view::frames::release_all(cx);
    give_back_heap();
    trim_in_tray();
    give_back_later(cx);
    log::debug!("out of sight: {pictures} pictures and {emotes} animated emotes let go");
}

fn release_paused(cx: &mut App) -> bool {
    crate::player::watch::current(cx).is_some_and(|watch| watch.update(cx, |w, cx| w.release_paused(cx)))
}

/// Players stop off the UI thread: gives back what they held once they are gone.
fn give_back_later(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(3)).await;
        give_back_heap();
        trim_in_tray();
    })
    .detach();
}

/// In the tray: the process's pages go to the system's standby list, free for other programs (Task Manager's
/// figure drops with them). What is still used comes back at once, from memory unless the system ran short and
/// wrote it out meanwhile. Minimized windows keep theirs: a restore there is often seconds away.
fn trim_in_tray() {
    if !crate::system::tray::is_hidden() {
        return;
    }
    #[cfg(windows)]
    // SAFETY: the current process's pseudo handle; trimming only pages out, nothing is freed.
    unsafe {
        use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
        use windows::Win32::System::Threading::GetCurrentProcess;
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Hands the heap's free blocks back to the OS (no paging: only memory already freed).
pub(crate) fn give_back_heap() {
    #[cfg(windows)]
    // SAFETY: the process heap is always valid; compacting only coalesces and decommits free blocks.
    unsafe {
        use windows::Win32::System::Memory::{
            GetProcessHeap, HEAP_FLAGS, HeapCompact, HeapOptimizeResources, HeapSetInformation,
        };
        if let Ok(heap) = GetProcessHeap() {
            HeapCompact(heap, HEAP_FLAGS(0));
        }
        // HEAP_OPTIMIZE_RESOURCES_INFORMATION v1: decommits free pages in every heap, which
        // HeapCompact leaves resident.
        let info: [u32; 2] = [1, 0];
        let _ = HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some(info.as_ptr().cast()),
            std::mem::size_of_val(&info),
        );
    }
}
