//! Hang check: a live channel plays (silently) while short sounds are opened and dropped over and over, as the
//! Blerp panel does on the UI thread. Prints how long each drop took; a long one freezes the window.
//! blerp_stress <file.mp3> [rounds] [slug]

use std::time::{Duration, Instant};

use kciktv_player::{AudioOutput, Options, Player};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sound = std::fs::read(args.first().ok_or_else(|| anyhow::anyhow!("an mp3"))?)?;
    let rounds: usize = args.get(1).and_then(|r| r.parse().ok()).unwrap_or(25);
    let live = match args.get(2) {
        Some(slug) => {
            let channel = kciktv_hls::get_channel(slug).map_err(|e| anyhow::anyhow!(e.spelled()))?;
            let url = channel.playback_url.ok_or_else(|| anyhow::anyhow!("offline"))?;
            let stream = kciktv_hls::open_live_stream(&url, None, 720, None, None)?;
            let options = Options { audio: AudioOutput::Null, ..Default::default() };
            Some(Player::open_reader(Box::new(stream), options))
        }
        None => None,
    };
    std::thread::sleep(Duration::from_secs(3));
    let mut worst = Duration::ZERO;
    for round in 0..rounds {
        let options = Options {
            audio: AudioOutput::Null,
            video: false,
            min_buffer: Duration::from_millis(200),
            ..Default::default()
        };
        let opened = Instant::now();
        let player = Player::open_reader(Box::new(std::io::Cursor::new(sound.clone())), options);
        let open_took = opened.elapsed();
        // Sometimes mid-sound, sometimes right away, sometimes after it ended.
        let wait = [0u64, 50, 300, 900, 3500][round % 5];
        std::thread::sleep(Duration::from_millis(wait));
        let state = player.state();
        let dropping = Instant::now();
        drop(player);
        let took = dropping.elapsed();
        worst = worst.max(took);
        println!("round {round:2}: waited {wait:4} ms, state {state:?}, open {open_took:?}, drop {took:?}");
    }
    println!("worst drop {worst:?}");
    if let Some(live) = &live {
        println!("live state {:?}", live.state());
    }
    Ok(())
}
