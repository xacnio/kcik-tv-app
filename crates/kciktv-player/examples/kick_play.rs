//! Live check: plays a Kick channel (the most watched one without a slug) through kciktv-hls and the player.
//! kick_play [slug] [seconds] [--max-height N] [--mute] [--listen] [--sound-only T+D] [--decoder auto|hw|sw]
//! `--listen` hears the audio as captions do (16 kHz mono) and prints how much arrived. `--sound-only` goes to sound
//! only at T s for D s without stopping (the smallest rendition, its picture not decoded), as the app does.
//! `--mute` plays to no device at all.

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kciktv_hls::{SegmentTiming, BROWSER_USER_AGENT};
use kciktv_player::{AudioOutput, Event, Options, Player};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let mut positional = args.iter().filter(|a| !a.starts_with("--")).filter(|a| {
        // Skip values of flags.
        !args
            .windows(2)
            .any(|w| (w[0] == "--max-height" || w[0] == "--sound-only" || w[0] == "--decoder") && &w[1] == *a)
    });
    let slug = positional.next().cloned();
    let seconds: f64 = positional.find_map(|s| s.parse().ok()).unwrap_or(15.0);
    let maximum_height: i32 = flag("--max-height").and_then(|h| h.parse().ok()).unwrap_or(0);
    let muted = args.iter().any(|a| a == "--mute");
    kciktv_player::set_video_decoding(match flag("--decoder").as_deref() {
        Some("hw") => kciktv_player::VideoDecoding::Hardware,
        Some("sw") => kciktv_player::VideoDecoding::Software,
        _ => kciktv_player::VideoDecoding::Auto,
    });
    let listen = args.iter().any(|a| a == "--listen");
    let sound_only: Option<(f64, f64)> = flag("--sound-only").and_then(|v| {
        let (at, length) = v.split_once('+')?;
        Some((at.parse().ok()?, length.parse().ok()?))
    });

    let slug = match slug {
        Some(slug) => slug,
        None => top_live_slug()?,
    };
    let channel = kciktv_hls::get_channel(&slug).map_err(|e| anyhow::anyhow!(e.spelled()))?;
    println!("channel {} ({}) - {} / {:?}", channel.name, channel.slug, channel.category, channel.title);
    let Some(playback_url) = channel.playback_url else {
        anyhow::bail!("{} is offline", channel.slug);
    };
    match kciktv_hls::list_qualities(&playback_url) {
        Ok(heights) => println!("qualities {heights:?}"),
        Err(e) => println!("qualities failed: {}", e.spelled()),
    }

    let started = Instant::now();
    let stamp = move || started.elapsed().as_secs_f64();
    let log: kciktv_hls::LogFn = Box::new(move |line: &str| println!("{:6.2}  {line}", stamp()));
    let changed: kciktv_hls::QualityFn = Box::new(move |height| println!("{:6.2}  quality now {height}p", stamp()));
    let found: kciktv_hls::QualitiesFn = Box::new(move |heights: &[i32]| println!("{:6.2}  ladder {heights:?}", stamp()));
    let abr = Arc::new(Mutex::new(kciktv_hls::Abr::new(maximum_height)));
    let mut stream = kciktv_hls::open_live_stream_with(
        &playback_url,
        Some(log),
        maximum_height,
        Some(changed),
        Some(found),
        Some(abr.clone()),
    )?;

    // How late each segment's last byte came against the playlist's program date-time: the network part of
    // the latency (glass-to-glass adds the encoder and the player's buffer).
    let last_timing: Arc<Mutex<Option<SegmentTiming>>> = Arc::default();
    let into = last_timing.clone();
    stream.set_segment_read(Box::new(move |timing: &SegmentTiming| {
        *into.lock().unwrap() = Some(timing.clone());
    }));

    let options = Options {
        audio: if muted { AudioOutput::Null } else { AudioOutput::Default },
        muted,
        min_buffer: Duration::from_millis(1_500),
        ..Default::default()
    };
    let mut player = Player::open_reader(Box::new(stream) as Box<dyn Read + Send>, options);
    let events = player.events().expect("events");
    let heard = Arc::new(Heard::default());
    if listen {
        player.set_listener(Some(heard.clone()));
    }

    let mut next_stats = 1.0;
    let mut first_picture = None;
    let mut sound_only_done = (false, false);
    while stamp() < seconds {
        if let Some((at, length)) = sound_only {
            if !sound_only_done.0 && stamp() >= at {
                sound_only_done.0 = true;
                println!("{:6.2}  sound only", stamp());
                abr.lock().unwrap().set_maximum(1);
                player.set_picture(false);
            }
            if sound_only_done.0 && !sound_only_done.1 && stamp() >= at + length {
                sound_only_done.1 = true;
                println!("{:6.2}  picture again", stamp());
                abr.lock().unwrap().set_maximum(maximum_height);
                player.set_picture(true);
            }
        }
        while let Ok(event) = events.recv_timeout(Duration::from_millis(50)) {
            match event {
                Event::Opened(info) => {
                    let video = info.video.as_ref().map(|v| {
                        format!("{} {}x{} @ {:.2} fps", v.codec, v.width, v.height, v.frame_rate.unwrap_or(0.0))
                    });
                    let audio: Vec<String> =
                        info.audio.iter().map(|a| format!("{} {} Hz {} ch", a.codec, a.sample_rate, a.channels)).collect();
                    println!("{:6.2}  opened {} video {:?} audio {:?}", stamp(), info.format, video, audio);
                }
                Event::FirstPicture => {
                    first_picture = Some(stamp());
                    println!("{:6.2}  first picture", stamp());
                }
                Event::State(state) => println!("{:6.2}  state {state:?}", stamp()),
                Event::Subtitle(_) => {}
                other => println!("{:6.2}  event {other:?}", stamp()),
            }
        }
        if stamp() >= next_stats {
            next_stats += 1.0;
            let stats = player.stats();
            let surface = player.surface().map(|s| format!("{}x{}", s.width, s.height)).unwrap_or_else(|| "-".into());
            let late = last_timing.lock().unwrap().as_ref().map(|t| t.last_byte_late);
            let latency = late.map(|late| late + stats.video_buffered);
            if listen {
                let (samples, resets, last) = *heard.0.lock().unwrap();
                println!("{:6.2}  heard {:.1}s, {resets} resets, last at {last:.2}s", stamp(), samples as f64 / 16_000.0);
            }
            println!(
                "{:6.2}  stats state {:?} surface {surface} frames {} dropped {} hw {} buffered v {:.2}s a {:.2}s \
                 drift {:.1} ms kbps v {} a {} segment late {} est. latency {} heard {:.2}s",
                stamp(),
                player.state(),
                stats.frames,
                stats.dropped,
                stats.hardware,
                stats.video_buffered,
                stats.audio_buffered,
                stats.drift_ms,
                stats.video_kbps,
                stats.audio_kbps,
                late.map_or("-".into(), |l| format!("{l:.2}s")),
                latency.map_or("-".into(), |l| format!("{l:.2}s")),
                stats.audio_frames as f64 / stats.audio_rate.max(1) as f64,
            );
        }
    }
    let stats = player.stats();
    let fps = first_picture.map(|at| stats.frames as f64 / (stamp() - at).max(0.001));
    println!(
        "summary: frames {} dropped {} (~{:.1} fps since the first picture at {:?} s)",
        stats.frames,
        stats.dropped,
        fps.unwrap_or(0.0),
        first_picture.map(|t| (t * 100.0).round() / 100.0)
    );
    let stopping = Instant::now();
    player.stop();
    println!("stopped in {:.2}s", stopping.elapsed().as_secs_f64());
    Ok(())
}

/// Counts what a captions listener hears: samples, resets, the start of the last piece.
#[derive(Default)]
struct Heard(Mutex<(u64, u64, f64)>);

impl kciktv_player::Listener for Heard {
    fn heard(&self, start: f64, samples: &[f32]) {
        let mut h = self.0.lock().unwrap();
        h.0 += samples.len() as u64;
        h.2 = start;
    }

    fn reset(&self) {
        self.0.lock().unwrap().1 += 1;
    }
}

/// The slug of the most watched live channel.
fn top_live_slug() -> anyhow::Result<String> {
    let response = ureq::get("https://web.kick.com/api/v1/livestreams?limit=1&sort=viewer_count_desc")
        .set("User-Agent", BROWSER_USER_AGENT)
        .set("Accept", "application/json")
        .set("Accept-Encoding", "gzip")
        .call()?;
    let root: serde_json::Value = serde_json::from_reader(response.into_reader())?;
    let first = &root["data"]["livestreams"][0];
    let slug = first["channel"]["slug"].as_str().ok_or_else(|| anyhow::anyhow!("no live stream listed: {root}"))?;
    println!("top live: {slug} ({} viewers)", first["viewer_count"]);
    Ok(slug.to_owned())
}
