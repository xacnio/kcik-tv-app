//! Moderation, user card and sheet state beyond the panel's own fields (confirm, history paging, custom
//! lengths, filters, reward queue, predictions). Reset with the channel.

use super::Load;
use super::confirm::PendingConfirm;
use gpui::Entity;
use gpui_component::input::InputState;
use kciktv_core::api_chat::Prediction;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct Extras {
    pub(crate) confirm: Option<PendingConfirm>,
    pub(super) history: HistoryPaging,
    /// The user card's moderation row open: 0 none, 1 ban, 2 timeout.
    pub(super) card_mod: u8,
    /// The custom length editor open under the slow mode or followers-only chips, its unit and field.
    pub(super) custom: Option<CustomMode>,
    pub(super) custom_unit: usize,
    pub(super) custom_input: Option<Entity<InputState>>,
    /// The minimum account age to chat: (on, seconds), from web.kick.com's chat settings (None: not read yet).
    pub(super) account_age: Option<(bool, i64)>,
    /// Blocked words, AI moderation, viewer count, raids and goals.
    pub(super) tools: super::channel_tools::ToolsState,
    /// Mod log categories switched off (all are on at first).
    pub(super) modlog_off: HashSet<&'static str>,
    /// Activity categories switched off; unfollows are off until switched on.
    pub(super) activity_off: HashSet<&'static str>,
    pub(super) activity_unfollows: bool,
    pub(super) queue: QueueState,
    pub(super) recent_predictions: Load<Vec<Prediction>>,
    /// The channel's latest prediction, for the channel points sheet.
    pub(super) latest_prediction: Load<Option<Prediction>>,
}

/// The user card's messages fetched from Kick page by page (older pages behind `cursor`).
#[derive(Default)]
pub(super) struct HistoryPaging {
    pub(super) user_id: Option<i64>,
    pub(super) cursor: Option<String>,
    pub(super) busy: bool,
    /// The list came from Kick (else: what was seen in this session).
    pub(super) api: bool,
    /// Line numbers for the history's lines (element ids).
    pub(super) seq: u64,
    /// The ids of the lines held (older pages may overlap the newer ones).
    pub(super) ids: std::collections::HashSet<String>,
    /// Scrolled up from the newest line (else the list stays on it while older pages come in).
    pub(super) scrolled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CustomMode {
    Slow,
    Follow,
    AccountAge,
}

/// The reward queue: its reward filter, its pages (each page's token) and the pending counts per reward.
#[derive(Default)]
pub(super) struct QueueState {
    pub(super) filter: Option<String>,
    pub(super) tokens: Vec<Option<String>>,
    pub(super) page: usize,
    pub(super) next: Option<String>,
    pub(super) page_size: usize,
    pub(super) counts: HashMap<String, i64>,
    /// All pending redemptions; none until the counts are in.
    pub(super) total: Option<i64>,
    /// Bumped per page load, so a late page is dropped.
    pub(super) ticket: u64,
}

impl QueueState {
    /// Back to the first page.
    pub(super) fn reset_pages(&mut self) {
        self.tokens.clear();
        self.page = 0;
        self.next = None;
        self.page_size = 0;
    }
}
