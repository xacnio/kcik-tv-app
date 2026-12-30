//! Kick live playback input: Amazon IVS low-latency HLS read as one MPEG-TS byte stream from the live
//! edge (prefetch segments included), with fragmented MP4 segments remuxed to MPEG-TS. The stream is a
//! blocking [`std::io::Read`], meant to be read on a player thread.

pub mod abr;
pub mod clock;
mod dvr;
mod error;
pub mod fmp4_ts;
pub mod ivs_llhls;
pub mod kick;
pub mod live;
mod net;
mod platform;
pub mod recorded;
pub mod http_file;
pub mod vod;

pub use abr::{Abr, Rung, SegmentSample};
pub use dvr::{dvr_snapshot, DvrPlaylist};
pub use error::HlsError;
pub use ivs_llhls::{IvsLowLatencyHlsStream, IvsOptions, LogFn, QualitiesFn, QualityFn, RenditionsFn, SegmentReadFn, SegmentTiming};
pub use live::{open_live, open_live_routed, open_live_with, LiveCallbacks, ReconnectOptions, ReconnectingReader, StopHandle};
pub use kick::{get_channel, list_qualities, open_live_stream, open_live_stream_routed, open_live_stream_with, KickChannel, BROWSER_USER_AGENT};
pub use platform::PlatformKind;
pub use ivs_llhls::{frame_rates, proxy_set, set_proxy};
pub use vod::{pick_vod_variant, resolve_vod, VodVariant};
pub use http_file::HttpFile;
pub use recorded::{RecordedPlaylist, RecordedReader, RecordedSegment, RecordedStream};
