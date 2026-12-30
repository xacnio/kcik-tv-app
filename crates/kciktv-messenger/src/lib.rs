//! End-to-end encrypted private messages between KCIKTV users over public Nostr relays, tied to Kick accounts.
//! [`proto`] has no I/O and builds for WebAssembly (the browser extension); `relay`, `store` and `messenger`
//! (feature `net`) are the relay pool, the encrypted local store and the running messenger.

pub mod proto;

#[cfg(feature = "net")]
pub mod relay;
#[cfg(feature = "net")]
pub mod store;
#[cfg(feature = "net")]
pub mod messenger;

#[cfg(feature = "net")]
pub use messenger::*;

pub use nostr;
