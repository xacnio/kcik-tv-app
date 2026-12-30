use std::fmt;

/// The IVS-backed service a stream comes from; only changes texts and the tolerated playlist quirks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlatformKind {
    Kick,
    Twitch,
}

impl fmt::Display for PlatformKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Kick => "Kick",
            Self::Twitch => "Twitch",
        })
    }
}
