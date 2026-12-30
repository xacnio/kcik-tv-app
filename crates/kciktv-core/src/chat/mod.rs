//! Kick's realtime layer: the chat connection (Centrifugo on realtime.*.platform.kick.com) and
//! the viewer presence socket (websockets.kick.com).

pub mod channels;
mod client;
pub mod events;
pub mod protocol;
mod socket;
pub mod userfeed;
pub mod viewer;

pub use client::{ChatClient, ChatListener, MAX_RECONNECT_ATTEMPTS, reconnect_delay_ms};
pub use events::{ChatEvent, ContentPart, EmoteTag, emote_tags, tokenize_content};
pub use protocol::Publication;
pub use viewer::{ViewerClient, ViewerListener};
