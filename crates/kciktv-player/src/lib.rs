//! Playback on Windows: telecine demux and decode (video on the GPU, sound through Media Foundation), video on a
//! shared D3D11 surface, WASAPI audio and subtitles.

#[cfg(not(windows))]
compile_error!("kciktv-player plays through telecine (D3D11, Media Foundation): Windows only");

mod audio;
pub mod capture;
pub mod clip;
mod clock;
mod convert;
mod d3d;
mod demux;
mod demux_tele;
pub mod effects;
pub mod listen;
mod packet;
mod player;
mod pixels;
mod queue;
mod record;
mod stretch;
pub mod sink;
pub mod subtitle;
pub mod tap;
mod video;
#[path = "wasapi.rs"]
mod device;

pub use player::{
    AudioOutput, AudioTrack, Event, MediaInfo, Options, Player, Recorder, Shared, State, Stats, SurfaceInfo, VideoTrack,
};
pub use effects::{Denoise, Effects, Equalizer, EQ_BANDS, EQ_LIMIT_DB};
pub use player::{MAX_SPEED, MIN_SPEED};
pub use record::Recording;
pub use subtitle::{cue_at, Cue, Subtitle};
pub use listen::{Listener, LISTEN_RATE};
pub use device::{audio_devices, check_output, AudioDevice};

/// Legacy alias for [`Player`].
pub type VideoPlayer = Player;
