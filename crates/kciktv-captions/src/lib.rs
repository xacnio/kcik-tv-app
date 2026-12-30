//! Live captions shared by the desktop app and its whisper.cpp helper, a separate process so a crash or stuck GPU
//! driver can't take the player down (and CUDA can fall back to CPU). Stdin frames are
//! `[kind: u8][len: u32 LE][payload]`; stdout replies are one JSON [`Reply`] per line.

use std::io::{self, Read, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Sample rate of the mono audio the helper takes.
pub const RATE: u32 = 16_000;

/// Frame kinds on the helper's stdin.
pub mod kind {
    /// JSON [`super::Config`]. The first frame; the helper loads its models on it.
    pub const CONFIGURE: u8 = 1;
    /// [`super::audio_payload`]: media time of the first sample, then mono 16 kHz samples.
    pub const AUDIO: u8 = 2;
    /// Forget buffered audio (a seek or a new stream).
    pub const RESET: u8 = 3;
    pub const QUIT: u8 = 4;
    /// JSON language code, or "auto".
    pub const LANGUAGE: u8 = 5;
    /// JSON language code Kick lists for the stream, or null: where detection starts from.
    pub const HINT: u8 = 6;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub model: PathBuf,
    /// Silero VAD model. Without it the helper cuts the audio into fixed windows.
    pub vad: Option<PathBuf>,
    /// Spoken language code ("en", "tr", …) or "auto".
    pub language: String,
    pub gpu: bool,
    pub threads: u32,
    /// A streaming model that writes words as they are said in one language, before Whisper has read them.
    #[serde(default)]
    pub instant: Option<Instant>,
    /// The streaming model alone, in `language` (while a game runs): no Whisper, nothing on the GPU.
    #[serde(default)]
    pub alone: bool,
}

/// A downloaded streaming model ([`STREAMING`]): its folder and files, and the languages it is used for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instant {
    pub dir: PathBuf,
    pub encoder: String,
    pub decoder: String,
    pub joiner: String,
    pub tokens: String,
    pub languages: Vec<String>,
    /// The model knows several languages and is told which one it hears.
    pub multilingual: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    /// Models are loaded.
    Ready {
        gpu: bool,
        system: String,
    },
    /// Words in `from..to` (media s), replacing earlier ones; resent with `done` false while speech goes on.
    Words {
        from: f64,
        to: f64,
        words: Vec<Word>,
        done: bool,
        /// Streaming-model first guesses (lower case, unpunctuated): they fill in only where Whisper hasn't read.
        #[serde(default)]
        instant: bool,
    },
    /// The detected spoken language.
    Language {
        code: String,
    },
    /// The helper fell behind by `behind` seconds and skipped audio to catch up.
    Busy {
        behind: f64,
    },
    Error {
        message: String,
    },
}

/// One heard word (with its punctuation), in media seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

pub fn write_frame(out: &mut impl Write, kind: u8, payload: &[u8]) -> io::Result<()> {
    let len = u32::try_from(payload.len()).map_err(|_| io::Error::other("frame too large"))?;
    out.write_all(&[kind])?;
    out.write_all(&len.to_le_bytes())?;
    out.write_all(payload)
}

/// The next frame, or `None` at the end of the stream.
pub fn read_frame(input: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    match input.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > 64 << 20 {
        return Err(io::Error::other("frame too large"));
    }
    let mut payload = vec![0; len];
    input.read_exact(&mut payload)?;
    Ok(Some((head[0], payload)))
}

pub fn audio_payload(start: f64, samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + samples.len() * 4);
    out.extend_from_slice(&start.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub fn parse_audio(payload: &[u8]) -> Option<(f64, Vec<f32>)> {
    let (head, rest) = payload.split_at_checked(8)?;
    let start = f64::from_le_bytes(head.try_into().ok()?);
    if rest.len() % 4 != 0 || !start.is_finite() {
        return None;
    }
    let samples = rest
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    Some((start, samples))
}

/// A model the app can download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub id: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    /// Download size in megabytes, for the settings page.
    pub size_mb: u32,
}

/// Speech models, fastest first.
pub const MODELS: &[Model] = &[
    Model {
        id: "base",
        file: "ggml-base.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        size_mb: 148,
    },
    Model {
        id: "small",
        file: "ggml-small.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        size_mb: 488,
    },
    Model {
        // Full precision: measured on Turkish streams, the 5-bit file misheard more words for a third of the size.
        id: "turbo",
        file: "ggml-large-v3-turbo.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin",
        size_mb: 1549,
    },
];

pub const VAD_MODEL: Model = Model {
    id: "silero",
    file: "ggml-silero-v5.1.2.bin",
    url: "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin",
    size_mb: 1,
};

/// A streaming (transducer) model: sherpa-onnx files, downloaded into a folder of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Streaming {
    pub id: &'static str,
    /// Shown in Settings.
    pub name: &'static str,
    /// The languages it is used for (the first model listing one wins).
    pub languages: &'static [&'static str],
    pub multilingual: bool,
    pub dir: &'static str,
    /// Encoder, decoder, joiner and tokens: file name and URL.
    pub files: [(&'static str, &'static str); 4],
    pub size_mb: u32,
}

impl Streaming {
    /// What the helper is given once the files are in `dir`.
    pub fn instant(&self, dir: PathBuf) -> Instant {
        Instant {
            dir,
            encoder: self.files[0].0.into(),
            decoder: self.files[1].0.into(),
            joiner: self.files[2].0.into(),
            tokens: self.files[3].0.into(),
            languages: self.languages.iter().map(|&l| l.to_owned()).collect(),
            multilingual: self.multilingual,
        }
    }
}

/// Streaming models: seda (CC BY-SA 4.0) for Turkish, where it beat Nemotron; Nemotron 3.5 (OpenMDW-1.1) for the rest.
pub const STREAMING: &[Streaming] = &[
    Streaming {
        id: "seda",
        name: "seda",
        languages: &["tr"],
        multilingual: false,
        dir: "seda-v0.2-c16",
        files: [
            (
                "encoder.int8.onnx",
                concat!(
                    "https://huggingface.co/atasoglu/seda-v0.2/resolve/main",
                    "/c16/encoder.int8.onnx"
                ),
            ),
            (
                "decoder.onnx",
                concat!(
                    "https://huggingface.co/atasoglu/seda-v0.2/resolve/main",
                    "/c16/decoder.onnx"
                ),
            ),
            (
                "joiner.int8.onnx",
                concat!(
                    "https://huggingface.co/atasoglu/seda-v0.2/resolve/main",
                    "/c16/joiner.int8.onnx"
                ),
            ),
            (
                "tokens.txt",
                concat!("https://huggingface.co/atasoglu/seda-v0.2/resolve/main", "/tokens.txt"),
            ),
        ],
        size_mb: 73,
    },
    Streaming {
        id: "nemotron",
        name: "Nemotron 3.5",
        languages: &[
            "en", "es", "fr", "it", "pt", "nl", "de", "ru", "ar", "hi", "ja", "ko", "vi", "uk",
        ],
        multilingual: true,
        dir: "nemotron-3.5-streaming-560ms",
        files: [
            (
                "encoder.int8.onnx",
                concat!(
                    "https://huggingface.co/csukuangfj2/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11/resolve/main",
                    "/encoder.int8.onnx"
                ),
            ),
            (
                "decoder.int8.onnx",
                concat!(
                    "https://huggingface.co/csukuangfj2/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11/resolve/main",
                    "/decoder.int8.onnx"
                ),
            ),
            (
                "joiner.int8.onnx",
                concat!(
                    "https://huggingface.co/csukuangfj2/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11/resolve/main",
                    "/joiner.int8.onnx"
                ),
            ),
            (
                "tokens.txt",
                concat!(
                    "https://huggingface.co/csukuangfj2/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11/resolve/main",
                    "/tokens.txt"
                ),
            ),
        ],
        size_mb: 650,
    },
];

pub fn streaming(language: &str) -> Option<&'static Streaming> {
    STREAMING.iter().find(|m| m.languages.contains(&language))
}

pub fn model(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}

/// Spoken languages offered in settings (Whisper knows ~100; these cover Kick's audience).
pub const LANGUAGES: &[&str] = &[
    "en", "tr", "es", "pt", "de", "fr", "it", "ru", "ar", "pl", "nl", "ja", "ko", "zh", "uk", "sv", "fi", "cs", "ro",
    "el", "hu", "id", "vi", "th", "hi", "fa", "he",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, kind::AUDIO, &audio_payload(12.5, &[0.25, -1.0])).unwrap();
        write_frame(&mut buf, kind::RESET, &[]).unwrap();
        let mut input = buf.as_slice();
        let (k, payload) = read_frame(&mut input).unwrap().unwrap();
        assert_eq!(k, kind::AUDIO);
        assert_eq!(parse_audio(&payload), Some((12.5, vec![0.25, -1.0])));
        assert_eq!(read_frame(&mut input).unwrap(), Some((kind::RESET, vec![])));
        assert_eq!(read_frame(&mut input).unwrap(), None);
    }

    #[test]
    fn replies_are_tagged() {
        let line = serde_json::to_string(&Reply::Language { code: "tr".into() }).unwrap();
        assert_eq!(line, r#"{"type":"language","code":"tr"}"#);
    }
}
