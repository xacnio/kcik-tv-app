//! Turns fragmented MP4 (init segment, then moof+mdat fragments) with H.264 and AAC into MPEG-TS.
//! A fragment is written once its mdat is complete; an init change keeps PIDs and counters continuous.

use std::collections::HashMap;

use anyhow::{anyhow, bail, Result};

const PMT_PID: u16 = 0x1000;
const VIDEO_PID: u16 = 0x100;
const AUDIO_PID: u16 = 0x101;
const PACKET: usize = 188;

#[derive(Clone, Debug, PartialEq)]
enum Codec {
    H264 { length_size: usize, parameter_sets: Vec<Vec<u8>> },
    Aac { object_type: u8, frequency_index: u8, channels: u8 },
}

#[derive(Clone, Debug)]
struct Track {
    timescale: u32,
    codec: Codec,
    default_duration: u32,
    default_size: u32,
    default_flags: u32,
}

struct Sample {
    video: bool,
    dts: i64,
    pts: i64,
    data: Vec<u8>,
}

#[derive(Default)]
pub struct Fmp4ToTs {
    tracks: HashMap<u32, Track>,
    buffer: Vec<u8>,
    /// From the start of the last moof, kept until its mdat has come.
    fragment: Option<Vec<u8>>,
    counters: HashMap<u16, u8>,
    out: Vec<u8>,
}

impl Fmp4ToTs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads an init segment (ftyp+moov); the tracks it lists replace the ones before.
    pub fn set_init(&mut self, init: &[u8]) -> Result<()> {
        let mut found = false;
        for (kind, body) in boxes(init) {
            if &kind == b"moov" {
                self.tracks = parse_moov(body)?;
                found = true;
            }
        }
        if !found {
            bail!("the init segment has no moov");
        }
        if !self.tracks.values().any(|t| matches!(t.codec, Codec::H264 { .. } | Codec::Aac { .. })) {
            bail!("the init segment has no H.264 or AAC track");
        }
        Ok(())
    }

    /// Drops what is left of an unfinished fragment, as at the end of a segment.
    pub fn end_segment(&mut self) {
        self.buffer.clear();
        self.fragment = None;
    }

    /// Takes bytes of the media segments; the transport stream they complete is in `take_output`.
    pub fn push(&mut self, data: &[u8]) -> Result<()> {
        self.buffer.extend_from_slice(data);
        let mut used = 0;
        loop {
            let rest = &self.buffer[used..];
            let Some((kind, total)) = box_header(rest) else { break };
            let Some(total) = total else { break };
            if rest.len() < total {
                break;
            }
            let whole = rest[..total].to_vec();
            used += total;
            match &kind {
                b"moof" => self.fragment = Some(whole),
                b"mdat" => {
                    if let Some(mut fragment) = self.fragment.take() {
                        let moof_len = fragment.len();
                        fragment.extend_from_slice(&whole);
                        self.write_fragment(&fragment, moof_len)?;
                    }
                }
                b"moov" => self.tracks = parse_moov(payload(&whole))?,
                _ => {
                    // Boxes between a moof and its mdat still count for the data offsets.
                    if let Some(fragment) = &mut self.fragment {
                        fragment.extend_from_slice(&whole);
                    }
                }
            }
        }
        self.buffer.drain(..used);
        Ok(())
    }

    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    fn write_fragment(&mut self, fragment: &[u8], moof_len: usize) -> Result<()> {
        let mut samples = Vec::new();
        let mut next_base = 0usize;
        for (kind, body) in boxes(&fragment[header_len(fragment).min(moof_len)..moof_len]) {
            if &kind == b"traf" {
                next_base = self.read_traf(body, fragment, next_base, &mut samples)?;
            }
        }
        samples.sort_by_key(|s| (s.dts, !s.video));
        for sample in samples {
            self.write_sample(sample);
        }
        Ok(())
    }

    /// The samples of one track fragment; returns where the next one's data starts by default.
    fn read_traf(&self, traf: &[u8], fragment: &[u8], previous_end: usize, samples: &mut Vec<Sample>) -> Result<usize> {
        let mut track_id = 0;
        let mut base = previous_end;
        let mut defaults = (None, None, None);
        let mut decode_time: i64 = 0;
        let mut runs = Vec::new();
        for (kind, body) in boxes(traf) {
            match &kind {
                b"tfhd" => {
                    let flags = full_flags(body);
                    let mut at = 4;
                    track_id = read_u32(body, at)?;
                    at += 4;
                    if flags & 0x01 != 0 {
                        at += 8; // an absolute file offset means nothing in a stream; the moof is used
                        base = 0;
                    }
                    if flags & 0x02 != 0 {
                        at += 4;
                    }
                    if flags & 0x08 != 0 {
                        defaults.0 = Some(read_u32(body, at)?);
                        at += 4;
                    }
                    if flags & 0x10 != 0 {
                        defaults.1 = Some(read_u32(body, at)?);
                        at += 4;
                    }
                    if flags & 0x20 != 0 {
                        defaults.2 = Some(read_u32(body, at)?);
                    }
                    if flags & 0x02_0000 != 0 {
                        base = 0;
                    }
                }
                b"tfdt" => {
                    decode_time =
                        if body.first() == Some(&1) { read_u64(body, 4)? as i64 } else { read_u32(body, 4)? as i64 };
                }
                b"trun" => runs.push(body),
                _ => {}
            }
        }
        let Some(track) = self.tracks.get(&track_id) else { return Ok(previous_end) };
        let duration_default = defaults.0.unwrap_or(track.default_duration);
        let size_default = defaults.1.unwrap_or(track.default_size);
        let _flags_default = defaults.2.unwrap_or(track.default_flags);

        let mut position = base;
        for run in runs {
            let version = run[0];
            let flags = full_flags(run);
            let count = read_u32(run, 4)? as usize;
            let mut at = 8;
            if flags & 0x01 != 0 {
                position = (base as i64 + read_u32(run, at)? as i32 as i64).max(0) as usize;
                at += 4;
            }
            if flags & 0x04 != 0 {
                at += 4;
            }
            for _ in 0..count {
                let mut duration = duration_default;
                let mut size = size_default;
                let mut offset: i64 = 0;
                if flags & 0x100 != 0 {
                    duration = read_u32(run, at)?;
                    at += 4;
                }
                if flags & 0x200 != 0 {
                    size = read_u32(run, at)?;
                    at += 4;
                }
                if flags & 0x400 != 0 {
                    at += 4;
                }
                if flags & 0x800 != 0 {
                    let raw = read_u32(run, at)?;
                    offset = if version == 0 { raw as i64 } else { raw as i32 as i64 };
                    at += 4;
                }
                let end = position + size as usize;
                let data = fragment.get(position..end).ok_or_else(|| anyhow!("a sample lies outside its mdat"))?;
                position = end;
                let dts = to_90k(decode_time, track.timescale);
                let pts = to_90k(decode_time + offset, track.timescale);
                decode_time += duration as i64;
                match &track.codec {
                    Codec::H264 { length_size, parameter_sets } => {
                        samples.push(Sample { video: true, dts, pts, data: annex_b(data, *length_size, parameter_sets) });
                    }
                    Codec::Aac { object_type, frequency_index, channels } => {
                        let mut frame = adts_header(*object_type, *frequency_index, *channels, data.len());
                        frame.extend_from_slice(data);
                        samples.push(Sample { video: false, dts, pts, data: frame });
                    }
                }
            }
        }
        Ok(position)
    }

    fn has_video(&self) -> bool {
        self.tracks.values().any(|t| matches!(t.codec, Codec::H264 { .. }))
    }

    fn has_audio(&self) -> bool {
        self.tracks.values().any(|t| matches!(t.codec, Codec::Aac { .. }))
    }

    fn write_sample(&mut self, sample: Sample) {
        let key = sample.video && has_idr(&sample.data);
        if key || self.counters.is_empty() {
            self.write_tables();
        }
        let pcr = if sample.video || !self.has_video() { Some(sample.dts) } else { None };
        let pid = if sample.video { VIDEO_PID } else { AUDIO_PID };
        let stream_id = if sample.video { 0xE0 } else { 0xC0 };
        let pes = pes(stream_id, sample.pts, sample.dts, &sample.data, sample.video);
        self.write_payload(pid, &pes, pcr, key);
    }

    fn write_tables(&mut self) {
        let mut pat = vec![0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01];
        pat.extend_from_slice(&[0xE0 | (PMT_PID >> 8) as u8, PMT_PID as u8]);
        let pat = section(0x00, &pat);
        self.write_section(0, &pat);

        let pcr_pid = if self.has_video() { VIDEO_PID } else { AUDIO_PID };
        let mut pmt = vec![0x00, 0x01, 0xC1, 0x00, 0x00];
        pmt.extend_from_slice(&[0xE0 | (pcr_pid >> 8) as u8, pcr_pid as u8, 0xF0, 0x00]);
        if self.has_video() {
            pmt.extend_from_slice(&[0x1B, 0xE0 | (VIDEO_PID >> 8) as u8, VIDEO_PID as u8, 0xF0, 0x00]);
        }
        if self.has_audio() {
            pmt.extend_from_slice(&[0x0F, 0xE0 | (AUDIO_PID >> 8) as u8, AUDIO_PID as u8, 0xF0, 0x00]);
        }
        let pmt = section(0x02, &pmt);
        self.write_section(PMT_PID, &pmt);
    }

    fn write_section(&mut self, pid: u16, section: &[u8]) {
        let mut packet = [0xFFu8; PACKET];
        let counter = self.next_counter(pid);
        packet[..4].copy_from_slice(&[0x47, 0x40 | (pid >> 8) as u8, pid as u8, 0x10 | counter]);
        packet[4] = 0; // pointer field
        packet[5..5 + section.len()].copy_from_slice(section);
        self.out.extend_from_slice(&packet);
    }

    fn next_counter(&mut self, pid: u16) -> u8 {
        let counter = self.counters.entry(pid).or_insert(0x0F);
        *counter = (*counter + 1) & 0x0F;
        *counter
    }

    fn write_payload(&mut self, pid: u16, mut data: &[u8], pcr: Option<i64>, key: bool) {
        let mut first = true;
        while !data.is_empty() {
            let mut adaptation = Vec::new();
            if first && (pcr.is_some() || key) {
                let mut flags = 0u8;
                if key {
                    flags |= 0x40;
                }
                adaptation.push(flags);
                if let Some(pcr) = pcr {
                    adaptation[0] |= 0x10;
                    let base = (pcr as u64) & 0x1_FFFF_FFFF;
                    adaptation.extend_from_slice(&[
                        (base >> 25) as u8,
                        (base >> 17) as u8,
                        (base >> 9) as u8,
                        (base >> 1) as u8,
                        ((base & 1) << 7) as u8 | 0x7E,
                        0x00,
                    ]);
                }
            }
            // Header 4, then an adaptation field (its length byte plus its body) when there is one.
            let field = if adaptation.is_empty() { 0 } else { 1 + adaptation.len() };
            let room = PACKET - 4 - field;
            if data.len() < room {
                // Stuffing fills the last packet through the adaptation field.
                let stuffing = room - data.len();
                if adaptation.is_empty() {
                    if stuffing == 1 {
                        adaptation = Vec::new();
                    } else {
                        adaptation.push(0x00);
                        adaptation.extend(std::iter::repeat_n(0xFF, stuffing - 2));
                    }
                } else {
                    adaptation.extend(std::iter::repeat_n(0xFF, stuffing));
                }
                let take = data.len();
                self.packet(pid, first, &adaptation, stuffing == 1 && field == 0, &data[..take]);
                data = &[];
            } else {
                self.packet(pid, first, &adaptation, false, &data[..room]);
                data = &data[room..];
            }
            first = false;
        }
    }

    /// One packet; `empty_field` writes an adaptation field of length 0 (one byte of stuffing).
    fn packet(&mut self, pid: u16, start: bool, adaptation: &[u8], empty_field: bool, payload: &[u8]) {
        let counter = self.next_counter(pid);
        let has_field = empty_field || !adaptation.is_empty();
        let control = if has_field { 0x30 } else { 0x10 };
        let mut packet = Vec::with_capacity(PACKET);
        packet.extend_from_slice(&[0x47, if start { 0x40 } else { 0 } | (pid >> 8) as u8, pid as u8, control | counter]);
        if has_field {
            packet.push(adaptation.len() as u8);
            packet.extend_from_slice(adaptation);
        }
        packet.extend_from_slice(payload);
        debug_assert_eq!(packet.len(), PACKET);
        self.out.extend_from_slice(&packet);
    }
}

fn to_90k(time: i64, timescale: u32) -> i64 {
    if timescale == 0 {
        return 0;
    }
    ((time as i128 * 90_000) / timescale as i128) as i64
}

fn pes(stream_id: u8, pts: i64, dts: i64, data: &[u8], video: bool) -> Vec<u8> {
    let both = pts != dts;
    let header_len = if both { 10 } else { 5 };
    let length = 3 + header_len + data.len();
    let length = if video || length > 0xFFFF { 0 } else { length };
    let mut out = vec![0, 0, 1, stream_id, (length >> 8) as u8, length as u8, 0x80];
    out.push(if both { 0xC0 } else { 0x80 });
    out.push(header_len as u8);
    out.extend_from_slice(&timestamp(if both { 0x30 } else { 0x20 }, pts));
    if both {
        out.extend_from_slice(&timestamp(0x10, dts));
    }
    out.extend_from_slice(data);
    out
}

fn timestamp(prefix: u8, value: i64) -> [u8; 5] {
    let v = (value as u64) & 0x1_FFFF_FFFF;
    [
        prefix | (((v >> 30) as u8 & 0x07) << 1) | 1,
        (v >> 22) as u8,
        (((v >> 15) as u8) << 1) | 1,
        (v >> 7) as u8,
        ((v as u8) << 1) | 1,
    ]
}

fn section(table_id: u8, body: &[u8]) -> Vec<u8> {
    let length = body.len() + 4;
    let mut out = vec![table_id, 0xB0 | (length >> 8) as u8, length as u8];
    out.extend_from_slice(body);
    let crc = crc32(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= (*byte as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04C1_1DB7 } else { crc << 1 };
        }
    }
    crc
}

/// Length-prefixed NAL units as Annex B: an AUD first, then parameter sets before a key frame lacking them.
fn annex_b(data: &[u8], length_size: usize, parameter_sets: &[Vec<u8>]) -> Vec<u8> {
    let mut units = Vec::new();
    let mut at = 0;
    while at + length_size <= data.len() {
        let length = data[at..at + length_size].iter().fold(0usize, |n, b| (n << 8) | *b as usize);
        at += length_size;
        let end = (at + length).min(data.len());
        if end > at {
            units.push(&data[at..end]);
        }
        at = end;
    }
    let kind = |unit: &[u8]| unit.first().map_or(0, |b| b & 0x1F);
    let idr = units.iter().any(|u| kind(u) == 5);
    let own_sets = units.iter().any(|u| kind(u) == 7);
    let mut out = vec![0, 0, 0, 1, 0x09, 0xF0];
    if idr && !own_sets {
        for set in parameter_sets {
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(set);
        }
    }
    for unit in units {
        if kind(unit) == 9 {
            continue;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
    }
    out
}

fn has_idr(annex_b: &[u8]) -> bool {
    let mut zeros = 0;
    for (i, byte) in annex_b.iter().enumerate() {
        if *byte == 1 && zeros >= 2 {
            if annex_b.get(i + 1).is_some_and(|b| b & 0x1F == 5) {
                return true;
            }
        }
        zeros = if *byte == 0 { zeros + 1 } else { 0 };
    }
    false
}

fn adts_header(object_type: u8, frequency_index: u8, channels: u8, payload: usize) -> Vec<u8> {
    let length = payload + 7;
    let profile = object_type.saturating_sub(1).min(3);
    vec![
        0xFF,
        0xF1,
        (profile << 6) | ((frequency_index & 0x0F) << 2) | ((channels >> 2) & 0x01),
        ((channels & 0x03) << 6) | ((length >> 11) & 0x03) as u8,
        (length >> 3) as u8,
        (((length & 0x07) << 5) as u8) | 0x1F,
        0xFC,
    ]
}

/// Type and total size of the box at the start, if its header is there; size None runs to the end.
fn box_header(data: &[u8]) -> Option<([u8; 4], Option<usize>)> {
    if data.len() < 8 {
        return None;
    }
    let size = u32::from_be_bytes(data[0..4].try_into().ok()?) as usize;
    let kind: [u8; 4] = data[4..8].try_into().ok()?;
    match size {
        0 => Some((kind, None)),
        1 => {
            if data.len() < 16 {
                return None;
            }
            let large = u64::from_be_bytes(data[8..16].try_into().ok()?) as usize;
            Some((kind, Some(large.max(16))))
        }
        size => Some((kind, Some(size.max(8)))),
    }
}

fn header_len(data: &[u8]) -> usize {
    if data.len() >= 4 && u32::from_be_bytes([data[0], data[1], data[2], data[3]]) == 1 { 16 } else { 8 }
}

fn payload(whole: &[u8]) -> &[u8] {
    &whole[header_len(whole).min(whole.len())..]
}

/// The child boxes laid out in `data`, as (type, body).
fn boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some((kind, size)) = box_header(&data[at..]) {
        let size = size.unwrap_or(data.len() - at);
        let end = at + size;
        if end > data.len() {
            break;
        }
        found.push((kind, payload(&data[at..end])));
        at = end;
    }
    found
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).into_iter().find(|(k, _)| k == kind).map(|(_, body)| body)
}

fn full_flags(body: &[u8]) -> u32 {
    if body.len() < 4 {
        return 0;
    }
    u32::from_be_bytes([0, body[1], body[2], body[3]])
}

fn read_u32(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| anyhow!("a box ends early"))
}

fn read_u64(data: &[u8], at: usize) -> Result<u64> {
    data.get(at..at + 8).map(|b| u64::from_be_bytes(b.try_into().unwrap())).ok_or_else(|| anyhow!("a box ends early"))
}

fn parse_moov(moov: &[u8]) -> Result<HashMap<u32, Track>> {
    let mut tracks = HashMap::new();
    let mut defaults: HashMap<u32, (u32, u32, u32)> = HashMap::new();
    if let Some(mvex) = child(moov, b"mvex") {
        for (kind, body) in boxes(mvex) {
            if &kind == b"trex" {
                let id = read_u32(body, 4)?;
                defaults.insert(id, (read_u32(body, 12)?, read_u32(body, 16)?, read_u32(body, 20)?));
            }
        }
    }
    for (kind, trak) in boxes(moov) {
        if &kind != b"trak" {
            continue;
        }
        let Some(tkhd) = child(trak, b"tkhd") else { continue };
        let id = read_u32(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 })?;
        let Some(mdia) = child(trak, b"mdia") else { continue };
        let Some(mdhd) = child(mdia, b"mdhd") else { continue };
        let timescale = read_u32(mdhd, if mdhd.first() == Some(&1) { 20 } else { 12 })?;
        let Some(stsd) = child(mdia, b"minf").and_then(|m| child(m, b"stbl")).and_then(|s| child(s, b"stsd")) else {
            continue;
        };
        let Some((entry_kind, entry)) = boxes(stsd.get(8..).unwrap_or_default()).into_iter().next() else { continue };
        let codec = match &entry_kind {
            b"avc1" | b"avc3" => entry.get(78..).and_then(|rest| child(rest, b"avcC")).and_then(parse_avcc),
            b"mp4a" => entry.get(28..).and_then(|rest| child(rest, b"esds")).and_then(parse_esds),
            _ => None,
        };
        let Some(codec) = codec else { continue };
        let (default_duration, default_size, default_flags) = defaults.get(&id).copied().unwrap_or_default();
        tracks.insert(id, Track { timescale, codec, default_duration, default_size, default_flags });
    }
    Ok(tracks)
}

fn parse_avcc(avcc: &[u8]) -> Option<Codec> {
    let length_size = (*avcc.get(4)? as usize & 0x03) + 1;
    let mut sets = Vec::new();
    let mut at = 5;
    let sps_count = *avcc.get(at)? as usize & 0x1F;
    at += 1;
    for _ in 0..sps_count {
        let length = u16::from_be_bytes([*avcc.get(at)?, *avcc.get(at + 1)?]) as usize;
        sets.push(avcc.get(at + 2..at + 2 + length)?.to_vec());
        at += 2 + length;
    }
    let pps_count = *avcc.get(at)? as usize;
    at += 1;
    for _ in 0..pps_count {
        let length = u16::from_be_bytes([*avcc.get(at)?, *avcc.get(at + 1)?]) as usize;
        sets.push(avcc.get(at + 2..at + 2 + length)?.to_vec());
        at += 2 + length;
    }
    Some(Codec::H264 { length_size, parameter_sets: sets })
}

/// The AudioSpecificConfig inside an esds box.
fn parse_esds(esds: &[u8]) -> Option<Codec> {
    let mut at = 4;
    let descriptor = |at: &mut usize| -> Option<(u8, usize)> {
        let tag = *esds.get(*at)?;
        *at += 1;
        let mut length = 0usize;
        for _ in 0..4 {
            let byte = *esds.get(*at)?;
            *at += 1;
            length = (length << 7) | (byte & 0x7F) as usize;
            if byte & 0x80 == 0 {
                break;
            }
        }
        Some((tag, length))
    };
    let (tag, _) = descriptor(&mut at)?;
    if tag != 0x03 {
        return None;
    }
    at += 2;
    let flags = *esds.get(at)?;
    at += 1;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + *esds.get(at)? as usize;
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let (tag, _) = descriptor(&mut at)?;
    if tag != 0x04 {
        return None;
    }
    at += 13;
    let (tag, length) = descriptor(&mut at)?;
    if tag != 0x05 || length < 2 {
        return None;
    }
    let config = esds.get(at..at + length)?;
    let object_type = config[0] >> 3;
    let mut frequency_index = ((config[0] & 0x07) << 1) | (config[1] >> 7);
    let channels = if frequency_index == 0x0F {
        // An explicit rate: 24 bits, then the channels; mapped to the nearest index.
        let rate = (((config[1] & 0x7F) as u32) << 17)
            | ((*config.get(2)? as u32) << 9)
            | ((*config.get(3)? as u32) << 1)
            | (*config.get(4)? as u32 >> 7);
        frequency_index = rate_index(rate);
        (config.get(4)? >> 3) & 0x0F
    } else {
        (config[1] >> 3) & 0x0F
    };
    Some(Codec::Aac { object_type, frequency_index, channels })
}

fn rate_index(rate: u32) -> u8 {
    const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
    RATES.iter().position(|r| *r == rate).unwrap_or(3) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn full(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut inner = vec![version, (flags >> 16) as u8, (flags >> 8) as u8, flags as u8];
        inner.extend_from_slice(body);
        mp4_box(kind, &inner)
    }

    const SPS: [u8; 4] = [0x67, 0x4D, 0x40, 0x1F];
    const PPS: [u8; 2] = [0x68, 0xEE];

    fn trak(id: u32, timescale: u32, entry: Vec<u8>) -> Vec<u8> {
        let mut tkhd = vec![0u8; 8];
        tkhd.extend_from_slice(&id.to_be_bytes());
        tkhd.extend_from_slice(&[0u8; 68]);
        let mut mdhd = vec![0u8; 8];
        mdhd.extend_from_slice(&timescale.to_be_bytes());
        mdhd.extend_from_slice(&[0u8; 8]);
        let mut stsd_body = 1u32.to_be_bytes().to_vec();
        stsd_body.extend_from_slice(&entry);
        let stbl = mp4_box(b"stbl", &full(b"stsd", 0, 0, &stsd_body));
        let minf = mp4_box(b"minf", &stbl);
        let mut mdia = full(b"mdhd", 0, 0, &mdhd);
        mdia.extend_from_slice(&minf);
        let mut body = full(b"tkhd", 0, 0, &tkhd);
        body.extend_from_slice(&mp4_box(b"mdia", &mdia));
        mp4_box(b"trak", &body)
    }

    fn init() -> Vec<u8> {
        let mut avcc = vec![1, 0x4D, 0x40, 0x1F, 0xFF, 0xE1];
        avcc.extend_from_slice(&(SPS.len() as u16).to_be_bytes());
        avcc.extend_from_slice(&SPS);
        avcc.push(1);
        avcc.extend_from_slice(&(PPS.len() as u16).to_be_bytes());
        avcc.extend_from_slice(&PPS);
        let mut avc1 = vec![0u8; 78];
        avc1.extend_from_slice(&mp4_box(b"avcC", &avcc));
        // esds: ES descriptor, decoder config, AAC LC 48 kHz stereo.
        let esds_body = [
            0x03, 0x19, 0x00, 0x01, 0x00, 0x04, 0x11, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x05, 0x02, 0x11,
            0x90, 0x06, 0x01, 0x02,
        ];
        let mut mp4a = vec![0u8; 28];
        mp4a.extend_from_slice(&full(b"esds", 0, 0, &esds_body));
        let mut moov = trak(1, 90_000, mp4_box(b"avc1", &avc1));
        moov.extend_from_slice(&trak(2, 48_000, mp4_box(b"mp4a", &mp4a)));
        let mut out = mp4_box(b"ftyp", b"iso6");
        out.extend_from_slice(&mp4_box(b"moov", &moov));
        out
    }

    /// A fragment with one IDR video sample and one audio frame, data offsets from the moof.
    fn fragment(time: u64) -> Vec<u8> {
        let video: Vec<u8> = [&[0, 0, 0, 3][..], &[0x65, 0x88, 0x80]].concat();
        let audio = vec![0x21, 0x10, 0x05];
        let traf = |id: u32, offset: i32, size: usize, duration: u32, time: u64| {
            let tfhd = id.to_be_bytes().to_vec();
            let mut trun = 1u32.to_be_bytes().to_vec();
            trun.extend_from_slice(&offset.to_be_bytes());
            trun.extend_from_slice(&duration.to_be_bytes());
            trun.extend_from_slice(&(size as u32).to_be_bytes());
            let mut body = full(b"tfhd", 0, 0x02_0000, &tfhd);
            body.extend_from_slice(&full(b"tfdt", 1, 0, &time.to_be_bytes()));
            body.extend_from_slice(&full(b"trun", 0, 0x301, &trun));
            mp4_box(b"traf", &body)
        };
        // Sizes are fixed, so the offsets can be worked out from a first layout.
        let build = |video_offset: i32, audio_offset: i32| {
            let mut moof = full(b"mfhd", 0, 0, &1u32.to_be_bytes());
            moof.extend_from_slice(&traf(1, video_offset, video.len(), 3000, time));
            moof.extend_from_slice(&traf(2, audio_offset, audio.len(), 1024, time * 48_000 / 90_000));
            mp4_box(b"moof", &moof)
        };
        let moof_len = build(0, 0).len() as i32;
        let moof = build(moof_len + 8, moof_len + 8 + video.len() as i32);
        let mut out = moof;
        out.extend_from_slice(&mp4_box(b"mdat", &[video.clone(), audio.clone()].concat()));
        out
    }

    #[test]
    fn remuxes_a_fragment() {
        let mut remux = Fmp4ToTs::new();
        remux.set_init(&init()).unwrap();
        let mut stream = mp4_box(b"emsg", &[0u8; 12]);
        stream.extend_from_slice(&fragment(900_000));
        // Arriving a few bytes at a time changes nothing.
        for chunk in stream.chunks(7) {
            remux.push(chunk).unwrap();
        }
        let out = remux.take_output();
        assert!(!out.is_empty() && out.len() % PACKET == 0);
        assert!(out.chunks(PACKET).all(|p| p[0] == 0x47));
        let pids: Vec<u16> = out.chunks(PACKET).map(|p| u16::from_be_bytes([p[1] & 0x1F, p[2]])).collect();
        assert_eq!(pids, vec![0, PMT_PID, VIDEO_PID, AUDIO_PID]);

        let video = &out[2 * PACKET..3 * PACKET];
        assert_eq!(video[3] & 0x30, 0x30, "the key frame carries an adaptation field");
        assert_eq!(video[5] & 0x50, 0x50, "random access and PCR");
        let body = &video[4 + 1 + video[4] as usize..];
        assert_eq!(&body[..4], &[0, 0, 1, 0xE0]);
        let es = &body[9 + body[8] as usize..];
        let expected: Vec<u8> = [&[0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1][..], &SPS, &[0, 0, 0, 1], &PPS, &[0, 0, 0, 1, 0x65, 0x88, 0x80]]
            .concat();
        assert_eq!(es, &expected[..]);
        // 900 000 at 90 kHz is ten seconds: PTS 900 000.
        let pts = &body[9..14];
        let value = (((pts[0] >> 1) & 0x07) as u64) << 30
            | (pts[1] as u64) << 22
            | ((pts[2] >> 1) as u64) << 15
            | (pts[3] as u64) << 7
            | (pts[4] >> 1) as u64;
        assert_eq!(value, 900_000);

        let audio = &out[3 * PACKET..];
        let body = &audio[4 + 1 + audio[4] as usize..];
        assert_eq!(&body[..4], &[0, 0, 1, 0xC0]);
        let es = &body[9 + body[8] as usize..];
        assert_eq!(&es[..2], &[0xFF, 0xF1]);
        assert_eq!(es.len(), 10);
        assert_eq!((es[2] >> 2) & 0x0F, 3, "48 kHz");
    }

    #[test]
    fn counters_run_on() {
        let mut remux = Fmp4ToTs::new();
        remux.set_init(&init()).unwrap();
        remux.push(&fragment(0)).unwrap();
        remux.push(&fragment(3000)).unwrap();
        let out = remux.take_output();
        let video: Vec<u8> = out
            .chunks(PACKET)
            .filter(|p| u16::from_be_bytes([p[1] & 0x1F, p[2]]) == VIDEO_PID)
            .map(|p| p[3] & 0x0F)
            .collect();
        assert_eq!(video, vec![0, 1]);
    }

    #[test]
    fn audio_config() {
        assert_eq!(
            parse_esds(&[0, 0, 0, 0, 0x03, 0x19, 0, 1, 0, 0x04, 0x11, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x05, 0x02, 0x12, 0x10]),
            Some(Codec::Aac { object_type: 2, frequency_index: 4, channels: 2 })
        );
        assert_eq!(adts_header(2, 4, 2, 100)[..3], [0xFF, 0xF1, 0x50]);
    }

    #[test]
    fn crc_matches_a_known_table() {
        // The PAT of a single programme on PMT 0x1000, as muxers write it.
        let pat = section(0x00, &[0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xF0, 0x00]);
        assert_eq!(&pat[pat.len() - 4..], &[0x2A, 0xB1, 0x04, 0xB2]);
    }
}
