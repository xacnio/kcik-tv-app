//! A demuxed packet as the player's queues carry it. Times are telecine's: 100 ns units.

/// Ticks per second.
pub const TICKS: f64 = 10_000_000.0;
pub const NO_TIME: i64 = i64::MIN;

/// Seconds of `ticks`, if it is a time.
pub fn seconds(ticks: i64) -> Option<f64> {
    (ticks != NO_TIME).then_some(ticks as f64 / TICKS)
}

#[derive(Clone, Debug)]
pub struct Packet {
    pub data: Vec<u8>,
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
    pub key: bool,
    /// The stream it belongs to (the player's index).
    pub index: i32,
}

impl Packet {
    pub fn size(&self) -> usize {
        self.data.len()
    }
}
