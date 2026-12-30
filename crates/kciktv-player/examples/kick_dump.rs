//! Saves a live Kick channel's MPEG-TS for a while (test material for captions and the player).
//!
//! kick_dump <slug> <seconds> <out.ts>

use std::io::{Read, Write};
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [slug, seconds, out] = args.as_slice() else {
        anyhow::bail!("kick_dump <slug> <seconds> <out.ts>");
    };
    let seconds: f64 = seconds.parse()?;
    let channel = kciktv_hls::get_channel(slug).map_err(|e| anyhow::anyhow!(e.spelled()))?;
    let Some(url) = channel.playback_url else { anyhow::bail!("{slug} is offline") };
    let mut stream = kciktv_hls::open_live_stream(&url, None, 360, None, None)?;
    let mut file = std::fs::File::create(out)?;
    let started = Instant::now();
    let mut buffer = vec![0u8; 64 * 1024];
    while started.elapsed() < Duration::from_secs_f64(seconds) {
        let n = stream.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n])?;
    }
    println!("saved {:.0}s of {slug}", started.elapsed().as_secs_f64());
    Ok(())
}
