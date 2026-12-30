//! Caption and translation models, downloaded only on request (Settings → Captions) into `<config dir>/models`.
//! Each downloads on a thread through `.part` files renamed when whole; a download can be cancelled.

use crate::player::captions;
use std::collections::HashMap;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

/// What a model is, as Settings shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    Speech(&'static kciktv_captions::Model),
    Instant(&'static kciktv_captions::Streaming),
    Translation(&'static kciktv_translate::LocalModel),
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Missing,
    /// Percent.
    Downloading(u64),
    Failed(String),
    Installed,
}

struct Job {
    done: AtomicU64,
    total: AtomicU64,
    finished: AtomicBool,
    cancel: AtomicBool,
    error: Mutex<Option<String>>,
}

static JOBS: LazyLock<Mutex<HashMap<String, Arc<Job>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// What `installed` found: when, for which generation, and the answer.
static SEEN: LazyLock<Mutex<HashMap<String, (std::time::Instant, u64, bool)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
/// Bumped when a download ends or files are deleted: `installed` looks again.
static GENERATION: AtomicU64 = AtomicU64::new(0);
const FRESH: std::time::Duration = std::time::Duration::from_secs(5);

/// Model files came or went.
pub fn changed() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

impl Pack {
    pub fn key(self) -> String {
        match self {
            Pack::Speech(m) => format!("speech:{}", m.id),
            Pack::Instant(m) => format!("instant:{}", m.id),
            Pack::Translation(m) => format!("translate:{}", m.id),
        }
    }

    /// Its files: (URL, where it goes, estimated bytes). A speech model brings the voice detector along.
    fn files(self, dir: &Path) -> Vec<(&'static str, PathBuf, u64)> {
        let mb = |n: u32| u64::from(n) << 20;
        match self {
            Pack::Speech(m) => {
                let vad = &kciktv_captions::VAD_MODEL;
                vec![
                    (vad.url, dir.join(vad.file), mb(vad.size_mb)),
                    (m.url, dir.join(m.file), mb(m.size_mb)),
                ]
            }
            Pack::Instant(m) => {
                let share = mb(m.size_mb) / m.files.len() as u64;
                m.files
                    .iter()
                    .map(|&(file, url)| (url, dir.join(m.dir).join(file), share))
                    .collect()
            }
            Pack::Translation(m) => vec![(m.url, dir.join(m.file), mb(m.size_mb))],
        }
    }

    /// What deleting it removes (the voice detector stays: every speech model uses it).
    fn own_paths(self, dir: &Path) -> Vec<PathBuf> {
        match self {
            Pack::Speech(m) => vec![dir.join(m.file)],
            Pack::Instant(m) => vec![dir.join(m.dir)],
            Pack::Translation(m) => vec![dir.join(m.file)],
        }
    }

    /// Whether all its files are there; the disk is rechecked only after a download or delete, or every few seconds.
    pub fn installed(self) -> bool {
        let key = self.key();
        let generation = GENERATION.load(Ordering::SeqCst);
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&(at, g, there)) = seen.get(&key)
            && g == generation
            && at.elapsed() < FRESH
        {
            return there;
        }
        let there = captions::models_dir()
            .is_some_and(|dir| self.files(&dir).iter().all(|f| f.1.is_file()));
        seen.insert(key, (std::time::Instant::now(), generation, there));
        there
    }

    pub fn state(self) -> State {
        if let Some(job) = JOBS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.key())
        {
            if !job.finished.load(Ordering::SeqCst) {
                let total = job.total.load(Ordering::Relaxed).max(1);
                return State::Downloading(
                    (job.done.load(Ordering::Relaxed) * 100 / total).min(100),
                );
            }
            if let Some(e) = job.error.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                return State::Failed(e);
            }
        }
        if self.installed() {
            State::Installed
        } else {
            State::Missing
        }
    }

    /// Downloads what is missing of it, on a thread.
    pub fn download(self) {
        let Some(dir) = captions::models_dir() else {
            return;
        };
        let missing: Vec<_> = self
            .files(&dir)
            .into_iter()
            .filter(|f| !f.1.is_file())
            .collect();
        if missing.is_empty() {
            return;
        }
        let key = self.key();
        let job = {
            let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
            if jobs
                .get(&key)
                .is_some_and(|j| !j.finished.load(Ordering::SeqCst))
            {
                return;
            }
            let job = Arc::new(Job {
                done: AtomicU64::new(0),
                total: AtomicU64::new(missing.iter().map(|m| m.2).sum()),
                finished: AtomicBool::new(false),
                cancel: AtomicBool::new(false),
                error: Mutex::new(None),
            });
            jobs.insert(key.clone(), job.clone());
            job
        };
        let _ = std::thread::Builder::new()
            .name("model download".into())
            .spawn(move || {
                for (url, path, estimate) in missing {
                    match fetch(url, &path, &job, estimate) {
                        Ok(()) => {}
                        Err(_) if job.cancel.load(Ordering::SeqCst) => break,
                        Err(e) => {
                            log::warn!("models: {key} download failed: {e:#}");
                            *job.error.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(e.to_string());
                            break;
                        }
                    }
                }
                if job.cancel.load(Ordering::SeqCst) {
                    // Cancelled: forgotten, as if never started.
                    JOBS.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                } else {
                    log::info!("models: {key} downloaded");
                }
                job.finished.store(true, Ordering::SeqCst);
                changed();
                // Captions waiting for a model look again.
                captions::retry();
                crate::player::translate_local::retry();
            });
    }

    pub fn cancel(self) {
        if let Some(job) = JOBS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.key())
        {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Deletes it (its helper stops first; Settings › Storage does the work).
    pub fn remove(self) {
        self.cancel();
        JOBS.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key());
        if let Some(dir) = captions::models_dir() {
            crate::system::storage::remove(self.own_paths(&dir));
        }
    }
}

/// A download runs (Settings redraws while one does).
pub fn downloading() -> bool {
    JOBS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .any(|j| !j.finished.load(Ordering::SeqCst))
}

/// Some speech model is there: captions can run.
pub fn speech_ready() -> bool {
    kciktv_captions::MODELS
        .iter()
        .any(|m| Pack::Speech(m).installed())
}

/// Captions were turned on: without a speech model, Settings › Captions opens (its downloads).
pub fn ask_for_speech(cx: &mut gpui::App) {
    if !speech_ready() {
        crate::pages::settings::open_captions(cx);
    }
}

/// Translation was turned on: without its model (the built-in engine's), Settings › Captions opens.
pub fn ask_for_translation(cx: &mut gpui::App) {
    let local =
        crate::player::player_prefs::get().translate_engine == crate::player::player_prefs::TranslateEngine::Local;
    if !speech_ready() || (local && !crate::player::translate_local::ready()) {
        crate::pages::settings::open_captions(cx);
    }
}

/// Downloads one file into `path` (through a `.part` file, renamed when whole); stops when cancelled.
fn fetch(url: &str, path: &Path, job: &Job, estimate: u64) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let reply = ureq::get(url).set("User-Agent", "kciktv").call()?;
    let length = reply
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok());
    if let Some(length) = length {
        // The real size instead of the estimate.
        job.total.fetch_add(length, Ordering::Relaxed);
        job.total.fetch_sub(
            estimate.min(job.total.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let partial = path.with_file_name(format!("{name}.part"));
    let mut file = BufWriter::with_capacity(1 << 20, std::fs::File::create(&partial)?);
    let mut reader = reply.into_reader();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut got = 0u64;
    loop {
        if job.cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = std::fs::remove_file(&partial);
            anyhow::bail!("cancelled");
        }
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        got += read as u64;
        job.done.fetch_add(read as u64, Ordering::Relaxed);
    }
    file.flush()?;
    drop(file);
    if length.is_some_and(|l| l != got) || got < 512 {
        let _ = std::fs::remove_file(&partial);
        anyhow::bail!("{name} arrived incomplete");
    }
    std::fs::rename(&partial, path)?;
    Ok(())
}
