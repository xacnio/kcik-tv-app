//! Recording an MPEG-TS input by writing its bytes through as they come (no remux, and the file survives a crash).
//! Starts at a PAT (the key frame follows); ends when stopped or when the player opens another source.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

enum State {
    /// Requested, with the path minus extension; starts at the next key frame.
    Wanted(PathBuf),
    /// The input's own bytes.
    Through(std::io::BufWriter<std::fs::File>),
    Done,
}

struct Shared {
    state: Mutex<State>,
    path: Mutex<Option<PathBuf>>,
    failed: Mutex<Option<String>>,
}

/// Handle to an active recording; clones share the same recording.
#[derive(Clone)]
pub struct Recording(Arc<Shared>);

impl Recording {
    pub(crate) fn wanted(base: &Path) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State::Wanted(base.to_owned())),
            path: Mutex::new(None),
            failed: Mutex::new(None),
        }))
    }

    /// Output file once opened; the extension matches the container.
    pub fn path(&self) -> Option<PathBuf> {
        self.0.path.lock().unwrap().clone()
    }

    /// True while waiting for the start or writing.
    pub fn is_recording(&self) -> bool {
        !matches!(*self.0.state.lock().unwrap(), State::Done)
    }

    /// Error message if writing failed.
    pub fn failed(&self) -> Option<String> {
        self.0.failed.lock().unwrap().clone()
    }

    /// Closes the file and returns its path, if one was written.
    pub fn stop(&self) -> Option<PathBuf> {
        let state = std::mem::replace(&mut *self.0.state.lock().unwrap(), State::Done);
        match state {
            State::Through(mut file) => {
                if let Err(e) = file.flush() {
                    *self.0.failed.lock().unwrap() = Some(format!("{e}"));
                }
            }
            _ => {}
        }
        self.path()
    }

    /// Feeds bytes of an MPEG-TS input, `offset` bytes into it.
    pub(crate) fn bytes(&self, data: &[u8], offset: u64) {
        let mut state = self.0.state.lock().unwrap();
        let written = match &mut *state {
            State::Wanted(base) => {
                if !is_ts(data, offset) {
                    *self.0.failed.lock().unwrap() = Some("only MPEG-TS streams can be recorded".into());
                    *state = State::Done;
                    return;
                }
                let Some(at) = pat_at(data, offset) else { return };
                let path = base.with_extension("ts");
                let opened = path
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|_| std::fs::File::create(&path))
                    .map(|file| std::io::BufWriter::with_capacity(1 << 20, file));
                match opened {
                    Ok(mut file) => {
                        *self.0.path.lock().unwrap() = Some(path);
                        let written = file.write_all(&data[at..]);
                        *state = State::Through(file);
                        written
                    }
                    Err(e) => Err(e),
                }
            }
            State::Through(file) => file.write_all(data),
            State::Done => return,
        };
        if let Err(e) = written {
            *self.0.failed.lock().unwrap() = Some(format!("{e}"));
            *state = State::Done;
        }
    }
}

/// Whether `data` (`offset` bytes into the stream) has MPEG-TS sync bytes on the 188-byte grid.
fn is_ts(data: &[u8], offset: u64) -> bool {
    const PACKET: u64 = 188;
    let first = ((PACKET - offset % PACKET) % PACKET) as usize;
    let mut grid = (first..data.len()).step_by(PACKET as usize).peekable();
    grid.peek().is_none() || grid.take(8).all(|i| data[i] == 0x47)
}

/// Where the first TS packet carrying the start of a PAT is in `data` (`offset` bytes into the stream).
fn pat_at(data: &[u8], offset: u64) -> Option<usize> {
    const PACKET: u64 = 188;
    let first = ((PACKET - offset % PACKET) % PACKET) as usize;
    (first..data.len().saturating_sub(3)).step_by(PACKET as usize).find(|&i| {
        let pid = (((data[i + 1] & 0x1f) as u16) << 8) | data[i + 2] as u16;
        data[i] == 0x47 && data[i + 1] & 0x40 != 0 && pid == 0
    })
}

#[cfg(test)]
mod tests {
    use super::{is_ts, pat_at};

    #[test]
    fn a_recording_starts_at_a_pat_on_the_packet_grid() {
        let mut data = vec![0u8; 188 * 3];
        for i in 0..3 {
            data[i * 188] = 0x47;
            data[i * 188 + 1] = 0x01; // PID 0x100
        }
        data[2 * 188 + 1] = 0x40; // PID 0, payload start
        data[2 * 188 + 2] = 0;
        assert_eq!(pat_at(&data, 0), Some(376));
        // The same bytes 100 into the stream: the grid starts at 88, so nothing lines up.
        assert_eq!(pat_at(&data, 100), None);
        assert_eq!(pat_at(&data[188..], 188), Some(188));
        assert!(is_ts(&data, 0) && !is_ts(&data, 100) && !is_ts(b"\0\0\0\x18ftypisom", 0));
    }
}
