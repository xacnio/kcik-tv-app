# kciktv-player

Windows playback through telecine: its demuxer (MPEG-TS, MP4 / fragmented MP4, Matroska / WebM, MP3 / ADTS), its
GPU video decoder (H.264, HEVC, VP9 on D3D11, frames drawn to a shared D3D11 BGRA texture without leaving the GPU)
and its Media Foundation audio decoder (AAC, MP3), with WASAPI output. No FFmpeg: nothing to install or ship
beside the exe.

## Live check

```sh
cargo run -p kciktv-player --example kick_play -- [slug] [seconds] [--max-height N] [--mute]
```

Plays a Kick channel (the most watched live one without a slug) through `kciktv-hls` and prints state,
events and stats (resolution, frames, buffer, segment lateness).
