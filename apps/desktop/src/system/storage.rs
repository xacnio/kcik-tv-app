//! Downloaded models in `<config dir>/models`, listed and deleted for Settings › Storage. A model in use is
//! released first (its helper holds the file open), then deleted on a thread.

use crate::{player::captions, player::translate_local};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Whisper.
    Speech,
    /// The voice activity detector Whisper reads with.
    Voice,
    /// A streaming model (instant words).
    Instant,
    Translation,
    /// An unfinished download.
    Partial,
    Other,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub bytes: u64,
}

static BUSY: AtomicBool = AtomicBool::new(false);
/// Bumped when a deletion ends, so the list is reread.
static SERIAL: AtomicU64 = AtomicU64::new(0);
/// The last listing and when; the folder is read every few seconds at most.
static LISTED: LazyLock<Mutex<Option<(Instant, u64, Vec<Item>)>>> =
    LazyLock::new(|| Mutex::new(None));

/// Deleting: captions and translation wait (they would reopen the files).
pub fn busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

/// The downloaded models, largest first.
pub fn items() -> Vec<Item> {
    let serial = SERIAL.load(Ordering::SeqCst);
    let mut listed = LISTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, seen, items)) = listed.as_ref()
        && *seen == serial
        && at.elapsed() < Duration::from_secs(3)
    {
        return items.clone();
    }
    let items = scan();
    *listed = Some((Instant::now(), serial, items.clone()));
    items
}

pub fn folder() -> Option<PathBuf> {
    captions::models_dir()
}

fn scan() -> Vec<Item> {
    let Some(dir) = captions::models_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items: Vec<Item> = entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            let file = entry.file_name().to_string_lossy().into_owned();
            let (name, kind) = describe(&file, path.is_dir());
            Item {
                bytes: size(&path),
                path,
                name,
                kind,
            }
        })
        .collect();
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    items
}

/// A models folder entry's display name and kind.
fn describe(file: &str, dir: bool) -> (String, Kind) {
    if file.ends_with(".part") {
        return (file.trim_end_matches(".part").to_owned(), Kind::Partial);
    }
    if dir {
        if let Some(m) = kciktv_captions::STREAMING.iter().find(|m| m.dir == file) {
            return (m.name.to_owned(), Kind::Instant);
        }
        // A folder with a model's half-downloaded files.
        return (file.to_owned(), Kind::Other);
    }
    if file == kciktv_captions::VAD_MODEL.file {
        return ("Silero VAD".into(), Kind::Voice);
    }
    if let Some(m) = kciktv_captions::MODELS.iter().find(|m| m.file == file) {
        let name = match m.id {
            "base" => "Whisper Base",
            "small" => "Whisper Small",
            _ => "Whisper Large v3 Turbo",
        };
        return (name.into(), Kind::Speech);
    }
    if let Some(m) = kciktv_translate::MODELS.iter().find(|m| m.file == file) {
        return (m.name.to_owned(), Kind::Translation);
    }
    (file.to_owned(), Kind::Other)
}

fn size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|e| size(&e.path())).sum())
        .unwrap_or(0)
}

/// Deletes these model paths on a thread: the helpers stop first, then the files go.
pub fn remove(paths: Vec<PathBuf>) {
    let Some(dir) = captions::models_dir() else {
        return;
    };
    let paths: Vec<PathBuf> = paths.into_iter().filter(|p| p.starts_with(&dir)).collect();
    if paths.is_empty() || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("storage".into())
        .spawn(move || {
            let stopped = captions::release() | translate_local::release();
            if stopped {
                // A helper exits within 1.5 s (it frees the GPU first).
                std::thread::sleep(Duration::from_millis(1800));
            }
            for path in &paths {
                for attempt in 0..4 {
                    let gone = if path.is_dir() {
                        std::fs::remove_dir_all(path)
                    } else {
                        std::fs::remove_file(path)
                    };
                    match gone {
                        Ok(()) => break,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                        Err(e) if attempt == 3 => {
                            log::warn!("storage: couldn't delete {}: {e}", path.display());
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(500)),
                    }
                }
            }
            log::info!("storage: deleted {} item(s)", paths.len());
            SERIAL.fetch_add(1, Ordering::SeqCst);
            crate::player::models::changed();
            BUSY.store(false, Ordering::SeqCst);
        });
}

/// "1.2 GB", "73 MB".
pub fn human(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{:.0} KB", (bytes as f64 / 1024.0).max(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_what_it_knows() {
        assert_eq!(
            describe("ggml-base.bin", false),
            ("Whisper Base".into(), Kind::Speech)
        );
        assert_eq!(
            describe("x.gguf.part", false),
            ("x.gguf".into(), Kind::Partial)
        );
        assert_eq!(describe("seda-v0.2-c16", true).1, Kind::Instant);
        assert_eq!(
            describe("Hy-MT2-1.8B-Q4_K_M.gguf", false).1,
            Kind::Translation
        );
        assert_eq!(describe("notes.txt", false).1, Kind::Other);
        assert_eq!(human(73 * 1024 * 1024), "73 MB");
        assert_eq!(human(2489909312), "2.3 GB");
    }
}
