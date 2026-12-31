//! Headless playback probe; reads back the picture (on Windows the shared surface, from a second D3D11 device).
//! probe <source> [seconds] [--track N@T] [--seek S@T] [--pause T+D] [--picture-off T+D] [--delay MS] [--buffer MS]
//!       [--no-audio] [--speakers] [--check-output]
//! <source>: a file, an http(s) file read by ranges, or an .m3u8 recording. `--check-output` only opens the device;
//! `--speakers` plays to the default output instead of a silent one.

mod probe {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use kciktv_player::{AudioOutput, Event, Options, Player, State};
    #[cfg(windows)]
    use windows::core::Interface;
    #[cfg(windows)]
    use windows::Win32::Foundation::HANDLE;
    #[cfg(windows)]
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    #[cfg(windows)]
    use windows::Win32::Graphics::Direct3D11::*;
    #[cfg(windows)]
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    #[cfg(windows)]
    use windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex;

    fn at(value: &str, split: char) -> (f64, f64) {
        let (a, b) = value.split_once(split).expect("value@time");
        (a.parse().expect("number"), b.parse().expect("number"))
    }

    pub fn main() -> anyhow::Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        let has = |name: &str| args.iter().any(|a| a == name);
        let mut positional = args.iter().filter(|a| !a.starts_with("--"));
        let url = positional.next().expect("source").clone();
        let seconds: f64 = positional.find_map(|s| s.parse().ok()).unwrap_or(4.0);

        if has("--check-output") {
            for device in kciktv_player::audio_devices()? {
                let default = if device.default { " (default)" } else { "" };
                println!("device{default} {} ({})", device.name, device.id);
            }
            let (format, id) = kciktv_player::check_output(None)?;
            println!("output {id}: {} Hz, {} channels, mask {:#x}", format.rate, format.channels, format.mask);
        }

        let options = Options {
            audio: if has("--no-audio") {
                AudioOutput::Disabled
            } else if has("--speakers") {
                AudioOutput::Default
            } else {
                AudioOutput::Null
            },
            audio_delay_ms: flag("--delay").map_or(0, |d| d.parse().expect("ms")),
            min_buffer: Duration::from_millis(flag("--buffer").map_or(3000, |b| b.parse().expect("ms"))),
            ..Default::default()
        };
        let track = flag("--track").map(|v| at(&v, '@'));
        let seek = flag("--seek").map(|v| at(&v, '@'));
        let pause = flag("--pause").map(|v| at(&v, '+'));
        let picture_off = flag("--picture-off").map(|v| at(&v, '+'));
        let mut picture_done = (false, false);

        let player = if url.ends_with(".m3u8") {
            let stream = std::sync::Arc::new(kciktv_hls::RecordedStream::new(&url));
            Player::open_recorded(
                move |at| {
                    let (reader, duration) = stream.open_at(at).map_err(|e| std::io::Error::other(e.spelled()))?;
                    Ok((Box::new(reader) as Box<dyn std::io::Read + Send>, duration))
                },
                options,
            )
        } else if url.starts_with("http") {
            Player::open_file(kciktv_hls::HttpFile::new(&url), options)
        } else {
            Player::open_file(std::fs::File::open(&url)?, options)
        };
        let events = player.events().expect("events");
        let started = Instant::now();
        let mut playing_since: Option<(Instant, u64, Option<f64>)> = None;
        let (mut drift_sum, mut drift_max, mut drift_count) = (0.0f64, 0.0f64, 0u64);
        let mut last_frames = 0;
        let mut done = (false, false, false, false);
        let mut next_line = 1.0;
        while started.elapsed().as_secs_f64() < seconds {
            std::thread::sleep(Duration::from_millis(50));
            let now = started.elapsed().as_secs_f64();
            for event in events.try_iter() {
                match event {
                    Event::Opened(info) => {
                        println!("opened {} duration {:?} seekable {} lead {:?}", info.format, info.duration, info.seekable,
                            info.sound_lead(None));
                        if let Some(v) = &info.video {
                            println!("  video #{} {} {}x{} {:?} fps", v.index, v.codec, v.width, v.height, v.frame_rate);
                        }
                        for a in &info.audio {
                            println!("  audio #{} {} {} ch {} Hz lang {:?} title {:?}", a.index, a.codec, a.channels,
                                a.sample_rate, a.language, a.title);
                        }
                    }
                    event => println!("{now:6.2}s {event:?}"),
                }
            }
            let stats = player.stats();
            if player.state() == State::Playing {
                if stats.position.is_some() {
                    playing_since.get_or_insert((Instant::now(), stats.audio_frames, stats.position));
                }
                if stats.frames != last_frames {
                    drift_sum += stats.drift_ms.abs();
                    drift_max = drift_max.max(stats.drift_ms.abs());
                    drift_count += 1;
                }
            }
            last_frames = stats.frames;
            if let Some((index, _)) = track.filter(|(_, t)| !done.0 && now >= *t) {
                done.0 = true;
                println!("{now:6.2}s switch to audio #{index}: {}", player.set_audio_track(index as i32));
            }
            if let Some((target, _)) = seek.filter(|(_, t)| !done.1 && now >= *t) {
                done.1 = true;
                println!("{now:6.2}s seek to {target}: {} (position {:?})", player.seek(target), stats.position);
            }
            if let Some((time, length)) = pause {
                if !done.2 && now >= time {
                    done.2 = true;
                    println!("{now:6.2}s pause at {:?}", stats.position);
                    player.pause();
                }
                if done.2 && !done.3 && now >= time + length {
                    done.3 = true;
                    println!("{now:6.2}s resume at {:?}", player.stats().position);
                    player.resume();
                }
            }
            if let Some((time, length)) = picture_off {
                if !picture_done.0 && now >= time {
                    picture_done.0 = true;
                    println!("{now:6.2}s picture off at {:?}", stats.position);
                    player.set_picture(false);
                }
                if picture_done.0 && !picture_done.1 && now >= time + length {
                    picture_done.1 = true;
                    println!("{now:6.2}s picture on at {:?}", player.stats().position);
                    player.set_picture(true);
                }
            }
            if now >= next_line {
                next_line += 1.0;
                println!(
                    "{now:6.2}s {:?} pos {:.3} frames {} dropped {} audio {:.3}s drift {:+.1} ms buffers v {:.2}s a {:.2}s \
                     surface {}",
                    player.state(),
                    stats.position.unwrap_or(f64::NAN),
                    stats.frames,
                    stats.dropped,
                    stats.audio_frames as f64 / stats.audio_rate.max(1) as f64,
                    stats.drift_ms,
                    stats.video_buffered,
                    stats.audio_buffered,
                    player.surface().is_some(),
                );
            }
        }
        let stats = player.stats();
        let status = player.shared.status.lock().unwrap().clone();
        println!(
            "frames {} dropped {} in {seconds}s, hardware {}, state {:?}, status '{status}'",
            stats.frames,
            stats.dropped,
            stats.hardware,
            player.state()
        );
        if let Some((since, audio, position)) = playing_since {
            let wall = since.elapsed().as_secs_f64();
            let audio = (stats.audio_frames - audio) as f64 / stats.audio_rate.max(1) as f64;
            let moved = stats.position.zip(position).map(|(a, b)| a - b);
            println!("since playing: wall {wall:.3}s, audio played {audio:.3}s, position moved {moved:.3?}");
        }
        if drift_count > 0 {
            println!("video against clock: mean |drift| {:.2} ms, max {:.2} ms over {drift_count} samples",
                drift_sum / drift_count as f64, drift_max);
        }
        if player.shared.frames.load(Ordering::Relaxed) == 0 {
            return Ok(());
        }
        read_back(&player)
    }

    /// The picture in memory (kciktv-frames), read through the player's capture.
    #[cfg(not(windows))]
    fn read_back(player: &Player) -> anyhow::Result<()> {
        let Some(surface) = player.surface() else {
            anyhow::bail!("no surface");
        };
        println!("surface {}x{} id {}", surface.width, surface.height, surface.id);
        let pixels = kciktv_player::capture::frame(&surface)?;
        let pitch = surface.width as usize * 4;
        let row = |y: u32| &pixels[y as usize * pitch..][..pitch];
        let mut distinct = std::collections::HashSet::new();
        let mut lit = 0usize;
        for y in (0..surface.height).step_by(37) {
            for px in row(y).as_chunks::<4>().0.iter().step_by(41) {
                distinct.insert([px[0] >> 4, px[1] >> 4, px[2] >> 4]);
                if px[0] as u32 + px[1] as u32 + px[2] as u32 > 60 {
                    lit += 1;
                }
            }
        }
        let c = row(surface.height / 2);
        let mid = (surface.width / 2 * 4) as usize;
        println!("centre BGRA {:?}, sampled colours {}, lit samples {}", &c[mid..mid + 4], distinct.len(), lit);
        Ok(())
    }

    #[cfg(windows)]
    fn read_back(player: &Player) -> anyhow::Result<()> {
        let Some(surface) = player.surface() else {
            anyhow::bail!("no surface");
        };
        println!("surface {}x{} id {}", surface.width, surface.height, surface.id);

        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None,
                D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
        }
        let (device, context): (ID3D11Device, ID3D11DeviceContext) = (device.unwrap(), context.unwrap());
        let device1: ID3D11Device1 = device.cast()?;
        let shared: ID3D11Texture2D = unsafe { device1.OpenSharedResource1(HANDLE(surface.handle as _))? };
        let mutex: IDXGIKeyedMutex = shared.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { shared.GetDesc(&mut desc) };
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.SampleDesc = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
        let mut staging = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging))? };
        let staging = staging.unwrap();
        unsafe {
            mutex.AcquireSync(0, 1000)?;
            context.CopyResource(&staging, &shared);
            let _ = mutex.ReleaseSync(0);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let row = |y: u32| std::slice::from_raw_parts((mapped.pData as *const u8).add((y * mapped.RowPitch) as usize), (desc.Width * 4) as usize);
            let mut distinct = std::collections::HashSet::new();
            let mut lit = 0usize;
            for y in (0..desc.Height).step_by(37) {
                for px in row(y).as_chunks::<4>().0.iter().step_by(41) {
                    distinct.insert([px[0] >> 4, px[1] >> 4, px[2] >> 4]);
                    if px[0] as u32 + px[1] as u32 + px[2] as u32 > 60 {
                        lit += 1;
                    }
                }
            }
            let c = row(desc.Height / 2);
            let mid = (desc.Width / 2 * 4) as usize;
            println!("centre BGRA {:?}, sampled colours {}, lit samples {}", &c[mid..mid + 4], distinct.len(), lit);
            context.Unmap(&staging, 0);
        }
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    probe::main()
}
