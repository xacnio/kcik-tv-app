//! A file at an HTTP address read as `Read + Seek` through range requests, for a demuxer that jumps around an MP4
//! (its moov at the end, a seek). Reading on from where the last read ended keeps one answer going; a short jump
//! forward skips through it; anything else asks again from the new place.

use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use crate::vod::HTTP;

/// A jump forward this short reads through instead of asking again.
const SKIP_THROUGH: u64 = 256 << 10;
const TRIES: u32 = 3;

pub struct HttpFile {
    url: String,
    length: Option<u64>,
    position: u64,
    /// The answer being read and where it is in the file.
    body: Option<(Box<dyn Read + Send + Sync>, u64)>,
}

impl HttpFile {
    /// Asks nothing yet: the first read does (on the reading thread).
    pub fn new(url: impl Into<String>) -> Self {
        Self { url: url.into(), length: None, position: 0, body: None }
    }

    /// The file's length, once an answer told it.
    pub fn len(&self) -> Option<u64> {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == Some(0)
    }

    fn request(&mut self, from: u64) -> io::Result<()> {
        self.body = None;
        let mut failed = None;
        for attempt in 0..TRIES {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(400 * attempt as u64));
            }
            match HTTP.get(&self.url).set("Range", &format!("bytes={from}-")).call() {
                Ok(response) => {
                    let partial = response.status() == 206;
                    // "bytes 0-99/1234"; a whole answer (200) is the file from its start.
                    let total = response
                        .header("Content-Range")
                        .and_then(|r| r.rsplit_once('/'))
                        .and_then(|(_, total)| total.trim().parse().ok())
                        .or_else(|| (!partial).then(|| response.header("Content-Length")?.parse().ok()).flatten());
                    if total.is_some() {
                        self.length = total;
                    }
                    let mut body = response.into_reader();
                    if !partial && from > 0 {
                        // No ranges: read up to the place asked for.
                        io::copy(&mut (&mut body).take(from), &mut io::sink())?;
                    }
                    self.body = Some((body, from));
                    return Ok(());
                }
                Err(ureq::Error::Status(416, _)) => {
                    // Past the end: nothing more to read.
                    self.body = Some((Box::new(io::empty()), from));
                    return Ok(());
                }
                Err(ureq::Error::Status(code, _)) if (400..500).contains(&code) => {
                    return Err(io::Error::other(format!("file: HTTP {code}")));
                }
                Err(e) => failed = Some(e.kind().to_string()),
            }
        }
        Err(io::Error::other(format!("file: {}", failed.unwrap_or_default())))
    }
}

impl Read for HttpFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() || self.length.is_some_and(|l| self.position >= l) {
            return Ok(0);
        }
        match &mut self.body {
            Some((_, at)) if *at == self.position => {}
            Some((body, at)) if self.position > *at && self.position - *at <= SKIP_THROUGH => {
                let gap = self.position - *at;
                let skipped = io::copy(&mut (&mut *body).take(gap), &mut io::sink())?;
                *at += skipped;
                if skipped < gap {
                    self.request(self.position)?;
                }
            }
            _ => self.request(self.position)?,
        }
        let (body, at) = self.body.as_mut().expect("an answer");
        let n = body.read(buffer)?;
        *at += n as u64;
        self.position += n as u64;
        Ok(n)
    }
}

impl Seek for HttpFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.position.checked_add_signed(by),
            SeekFrom::End(by) => {
                if self.length.is_none() {
                    self.request(self.position)?;
                }
                let length = self.length.ok_or_else(|| io::Error::other("the file's length is not known"))?;
                length.checked_add_signed(by)
            }
        };
        self.position = position.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
        Ok(self.position)
    }
}
