//! KCIKTV core: Kick's API, chat and session logic, shared by the Android app (through
//! `kciktv-mobile`) and the desktop app.

pub mod api;
pub mod api_playback;
pub mod api_account;
pub mod api_clips;
pub mod api_chat;
pub mod api_discovery;
pub mod api_events;
pub mod api_profile;
pub mod api_gamification;
pub mod api_blerp;
pub mod chat;
pub mod crossban;
pub mod sidebar;
pub mod unban;
pub mod endpoints;
pub mod error;
pub mod format;
pub mod http;
pub mod link_preview;
pub mod models;
pub mod vod_progress;

pub use api::{KickApi, LivestreamsQuery};
pub use endpoints::Endpoint;
pub use error::{Error, KickError, Result};
pub use http::{ChallengeRelay, HttpClient, HttpReply, ProxySettings};

#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();
