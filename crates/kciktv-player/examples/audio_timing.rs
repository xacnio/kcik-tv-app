//! Times telecine's audio decoder on a file: making it, decoding, flushing, dropping.
use std::time::Instant;

// Off Windows the player names its telecine pin `telecine_unix` (see Cargo.toml).
#[cfg(not(windows))]
extern crate telecine_unix as telecine;

fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).expect("a file");
    let bytes = std::fs::read(path)?;
    for round in 0..4 {
        let t = Instant::now();
        let mut demuxer = telecine::Demuxer::new(std::io::Cursor::new(&bytes[..]))?;
        let track = demuxer.tracks().iter().find(|t| matches!(t.kind, telecine::TrackKind::Audio { .. })).cloned().unwrap();
        let demux_open = t.elapsed();
        let t = Instant::now();
        let mut decoder = telecine::AudioDecoder::for_track(&track, Some((48_000, 2)))?;
        let made = t.elapsed();
        let t = Instant::now();
        let mut samples = 0;
        while let Some(p) = demuxer.read()? {
            decoder.decode(&p.data, p.pts)?;
            while let Some(f) = decoder.receive() {
                samples += f.samples.len();
            }
        }
        let decoded = t.elapsed();
        let t = Instant::now();
        decoder.flush()?;
        while let Some(f) = decoder.receive() {
            samples += f.samples.len();
        }
        let flushed = t.elapsed();
        let t = Instant::now();
        drop(decoder);
        let dropped = t.elapsed();
        println!("round {round}: demux {demux_open:?}, make {made:?}, decode {decoded:?}, flush {flushed:?}, drop {dropped:?}, {samples} samples");
    }
    Ok(())
}
