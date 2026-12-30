//! Where past broadcasts were left (resuming, "Continue watching"): the rules both apps keep that list by. Each
//! app stores the list itself (the desktop app in a file, Android in its preferences).

/// Entries kept, the latest first.
pub const KEEP: usize = 50;
/// Closer than this (seconds) to the start counts as not started.
pub const NOT_STARTED_SECS: f64 = 10.0;
/// Closer than this (seconds) to the end counts as watched to the end.
pub const FINISHED_SECS: f64 = 30.0;
/// How often a playing video's place is saved (seconds); pausing or leaving saves it at once.
pub const STORE_EVERY_SECS: u64 = 60;

/// Whether a video left `position` seconds into its `duration` (0: unknown) is watched to the end.
pub fn finished(position: f64, duration: f64) -> bool {
    duration > 0.0 && position >= duration - FINISHED_SECS
}

/// Whether `position` resumes and is listed under "Continue watching": started, not watched to the end.
pub fn resumable(position: f64, duration: f64) -> bool {
    position > NOT_STARTED_SECS && !finished(position, duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_and_unfinished_resume() {
        assert!(!resumable(5., 600.));
        assert!(resumable(60., 600.));
        assert!(!resumable(580., 600.));
        assert!(finished(580., 600.));
        // Unknown length: never finished.
        assert!(resumable(60., 0.));
        assert!(!finished(1e6, 0.));
    }
}
