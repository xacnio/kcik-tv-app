//! External subtitle cues (WebVTT), each emitted when the clock reaches it.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use crate::player::{Event, Session};

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Subtitle {
    Text(String),
}

/// External subtitle cue, in seconds from the input start.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Index of the latest started, not yet ended cue at `position` seconds.
pub fn cue_at(cues: &[Cue], position: f64) -> Option<usize> {
    let started = cues.partition_point(|c| c.start <= position);
    (0..started).rev().find(|&i| position < cues[i].end)
}

/// Parses WebVTT cues, stripping markup and entities; non-cue blocks are skipped.
pub fn parse_webvtt(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| l.trim().is_empty());
        let Some(first) = lines.next() else { continue };
        let timing = if first.contains("-->") { first } else { lines.next().unwrap_or("") };
        let Some((from, rest)) = timing.split_once("-->") else { continue };
        let to = rest.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (vtt_time(from.trim()), vtt_time(to)) else { continue };
        let words: Vec<String> =
            lines.map(|l| strip_markup(l).trim().to_owned()).filter(|l| !l.is_empty()).collect();
        if words.is_empty() || end <= start {
            continue;
        }
        cues.push(Cue { start, end, text: words.join("\n") });
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    cues
}

/// "hh:mm:ss.ttt" or "mm:ss.ttt" in seconds.
fn vtt_time(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.split(':').collect();
    let (hours, minutes, seconds) = match parts.as_slice() {
        [h, m, s] => (h.parse::<f64>().ok()?, m.parse::<f64>().ok()?, s.replace(',', ".").parse::<f64>().ok()?),
        [m, s] => (0.0, m.parse::<f64>().ok()?, s.replace(',', ".").parse::<f64>().ok()?),
        _ => return None,
    };
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

fn strip_markup(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_tag = false;
    for ch in line.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            _ => out.push(ch),
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&lrm;", "")
        .replace("&rlm;", "")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Emits the due cue until the session ends.
pub(crate) fn run(session: &Session) {
    let inner = session.inner;
    let mut shown: Option<usize> = None;
    let mut external_serial = u64::MAX;
    let mut external: Option<Arc<Vec<Cue>>> = None;

    while !session.quit() {
        let now_serial = inner.external_serial.load(Ordering::SeqCst);
        if now_serial != external_serial {
            external_serial = now_serial;
            external = inner.external.lock().unwrap().clone();
            // New cues: the one at the same index may read differently now.
            shown = None;
            if external.is_none() {
                inner.emit(Event::Subtitle(None));
            }
        }
        std::thread::sleep(Duration::from_millis(if external.is_some() { 20 } else { 100 }));
        let (Some(cues), Some(now)) = (&external, inner.clock.get()) else { continue };
        let position = now - session.info.start.unwrap_or(0.0);
        let due = cue_at(cues, position);
        if due != shown {
            shown = due;
            inner.emit(Event::Subtitle(due.map(|i| Arc::new(Subtitle::Text(cues[i].text.clone())))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webvtt_cues() {
        let vtt = "WEBVTT\nKind: captions\n\nNOTE a note\n\n1\n00:00:01.000 --> 00:00:02.500 align:start\n<c.colorE5E5E5>Hello</c> &amp; <00:00:01.500><c>bye</c>\n\n00:01.000 --> 00:03.000\nsecond\nline\n\n00:00:05.000 --> 00:00:04.000\nbackwards\n";
        let cues = parse_webvtt(vtt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0], Cue { start: 1.0, end: 2.5, text: "Hello & bye".into() });
        assert_eq!(cues[1].text, "second\nline");
        assert_eq!(cue_at(&cues, 0.5), None);
        assert_eq!(cue_at(&cues, 2.0), Some(1));
        assert_eq!(cue_at(&cues, 2.7), Some(1));
        assert_eq!(cue_at(&cues, 3.0), None);
    }
}
