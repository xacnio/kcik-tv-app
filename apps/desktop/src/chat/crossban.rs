//! The channels the user moderates, for cross-ban (`kciktv_core::crossban`): asked for when the sheet opens
//! (at most every few minutes), kept in memory.

use kciktv_core::crossban::ModChannel;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The list is asked for again when older than this.
const FRESH: Duration = Duration::from_secs(5 * 60);

struct State {
    /// The account the list is for.
    user_id: i64,
    channels: Vec<ModChannel>,
    at: Option<Instant>,
    loading: bool,
    error: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    user_id: 0,
    channels: Vec::new(),
    at: None,
    loading: false,
    error: None,
});

fn me() -> i64 {
    crate::account::session::user().map(|u| u.id).unwrap_or(0)
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    // Another account's list is not this one's.
    let id = me();
    if st.user_id != id {
        st.user_id = id;
        st.channels.clear();
        st.at = None;
        st.error = None;
    }
    f(&mut st)
}

/// The channels (the user's own first, then by name).
pub fn channels() -> Vec<ModChannel> {
    with(|st| st.channels.clone())
}

/// Kick's list is being asked for.
pub fn loading() -> bool {
    with(|st| st.loading)
}

/// Why the last ask failed.
pub fn error() -> Option<String> {
    with(|st| st.error.clone())
}

/// Asks when there is no list yet or it is a few minutes old.
pub fn ensure_fresh() {
    if with(|st| !st.loading && st.at.is_none_or(|t| t.elapsed() > FRESH)) {
        refresh();
    }
}

/// Asks Kick for the list again (in the background).
pub fn refresh() {
    if with(|st| std::mem::replace(&mut st.loading, true)) {
        return;
    }
    let own = crate::account::session::user().map(|u| u.slug).unwrap_or_default();
    crate::system::rt::handle().spawn(async move {
        let result = crate::system::rt::api().moderated_list(&own).await;
        with(|st| {
            st.loading = false;
            match result {
                Ok(found) => {
                    log::info!("cross-ban: Kick lists {} channels", found.len());
                    st.channels = found;
                    st.at = Some(Instant::now());
                    st.error = None;
                }
                Err(e) => {
                    log::warn!("cross-ban: Kick's list: {e}");
                    st.error = Some(e.to_string());
                }
            }
        });
    });
}
