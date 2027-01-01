//! Playback: telecine demux and decode, then the picture and the sound on each system's own path.
//! Windows: video decoded on the GPU (or the CPU, see [`VideoDecoding`]) onto a shared D3D11 surface, sound through
//! Media Foundation and WASAPI.
//! Linux and macOS: video decoded by telecine (VA-API / VideoToolbox, else the CPU) into BGRA pictures in memory
//! (kciktv-frames) the UI's renderer uploads, sound through cpal (PulseAudio or ALSA, CoreAudio).

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
compile_error!("kciktv-player plays on Windows, Linux and macOS");

mod audio;
#[cfg_attr(not(windows), path = "capture_cpu.rs")]
pub mod capture;
pub mod clip;
mod clock;
#[cfg(windows)]
mod convert;
#[cfg(windows)]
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
#[cfg_attr(windows, path = "wasapi.rs")]
#[cfg_attr(not(windows), path = "cpal_out.rs")]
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

/// Which video decoder players opened from now on use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoDecoding {
    /// The GPU's, the CPU's for what the GPU turns down.
    #[default]
    Auto,
    /// The GPU's only.
    Hardware,
    /// The CPU's only.
    Software,
}

static VIDEO_DECODING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Sets the video decoder for players opened from now on.
pub fn set_video_decoding(decoding: VideoDecoding) {
    VIDEO_DECODING.store(decoding as u8, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn video_decoding() -> VideoDecoding {
    match VIDEO_DECODING.load(std::sync::atomic::Ordering::Relaxed) {
        1 => VideoDecoding::Hardware,
        2 => VideoDecoding::Software,
        _ => VideoDecoding::Auto,
    }
}

/// Legacy alias for [`Player`].
pub type VideoPlayer = Player;
