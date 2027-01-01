//! The built-in translation engine: a local model run by the `kciktv-translate` helper (llama.cpp; the CUDA
//! build first, CPU as the fallback). The model is only downloaded from Settings; the helper stops when idle.

use crate::player::captions::{self, Status};
use crate::player::player_prefs;
use kciktv_translate::{self as proto, Config, Reply, Request};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Unused this long, the helper stops.
const IDLE: Duration = Duration::from_secs(120);
/// Loading a model (from a cold disk, onto the GPU).
const LOADING: Duration = Duration::from_secs(90);
/// One sentence.
const ANSWER: Duration = Duration::from_secs(30);

/// What Settings reads (never held while the helper works).
#[derive(Default)]
struct State {
    /// The CUDA helper failed this run: the CPU one is used.
    no_gpu: bool,
    status: Option<Status>,
}

struct Helper {
    key: (PathBuf, bool),
    child: Child,
    stdin: ChildStdin,
    replies: Receiver<Reply>,
    ready: bool,
    gpu: bool,
    next: u64,
    used: Instant,
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));
/// The running helper: used by the translation thread (held while it waits for an answer).
static HELPER: Mutex<Option<Helper>> = Mutex::new(None);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn helper() -> MutexGuard<'static, Option<Helper>> {
    HELPER.lock().unwrap_or_else(|e| e.into_inner())
}

/// The chosen model; by default TranslateGemma 4B with a GPU, else Hy-MT2 1.8B (fast enough on the CPU).
pub fn chosen() -> &'static proto::LocalModel {
    proto::model(&player_prefs::get().translate_model).unwrap_or_else(|| {
        let id = if captions::gpu_available() {
            "translategemma-4b"
        } else {
            "hy-mt2-1.8b"
        };
        proto::model(id).unwrap_or(&proto::MODELS[0])
    })
}

/// What the engine is doing, for Settings: loading, running (GPU or not), failed, no model; `None` when idle.
pub fn status() -> Option<Status> {
    state().status.clone()
}

/// The chosen model is downloaded.
pub fn ready() -> bool {
    crate::player::models::Pack::Translation(chosen()).installed()
}

/// Settings changed (or a model arrived): failures are forgotten, the next sentence tries again.
pub fn retry() {
    let mut st = state();
    if matches!(st.status, Some(Status::Failed(_) | Status::NoModel)) {
        st.status = None;
    }
}

/// Stops the helper (Settings › Storage deletes the file it holds open); whether one ran.
pub fn release() -> bool {
    let running = helper().take().is_some();
    state().status = None;
    running
}

/// A game started: an idle GPU helper stops now (never waited on); a busy one moves to the CPU next sentence.
pub fn leave_gpu() {
    let Ok(mut slot) = HELPER.try_lock() else {
        return;
    };
    if slot.as_ref().is_some_and(|h| h.gpu) {
        *slot = None;
        drop(slot);
        state().status = None;
        log::info!("translate: local helper left the GPU (a game runs)");
    }
}

/// `text` in `to`; blocks until the helper answers (the translation queue's thread).
pub fn translate(text: &str, from: Option<&str>, to: &str) -> anyhow::Result<String> {
    anyhow::ensure!(!crate::system::storage::busy(), "models are being deleted");
    let model = chosen();
    let dir = captions::models_dir().ok_or_else(|| anyhow::anyhow!("no models folder"))?;
    let path = dir.join(model.file);
    if !path.is_file() {
        // Downloaded only when asked (Settings › Captions).
        state().status = Some(Status::NoModel);
        anyhow::bail!("the translation model isn't downloaded");
    }
    // While a game runs the model stays off the GPU (the game needs its memory).
    let gpu = player_prefs::get().caption_gpu
        && !crate::system::gaming::light()
        && !state().no_gpu
        && helper_exe(true).is_some();
    let key = (path.clone(), gpu);
    let mut slot = helper();
    if slot.as_ref().map(|h| &h.key) != Some(&key) {
        *slot = None;
        *slot = Some(spawn(&path, model.family, gpu)?);
        state().status = Some(Status::Starting);
        watch_idle();
    }
    let h = slot.as_mut().expect("helper running");
    h.used = Instant::now();
    if !h.ready {
        match h.replies.recv_timeout(LOADING) {
            Ok(Reply::Ready { gpu }) => {
                h.ready = true;
                state().status = Some(Status::Ready { gpu });
                log::info!(
                    "translate: local model ready ({})",
                    if gpu { "GPU" } else { "CPU" }
                );
            }
            Ok(Reply::Failed { message, .. }) => return Err(gave_up(&mut slot, message)),
            Ok(Reply::Done { .. }) => {}
            Err(_) => return Err(gave_up(&mut slot, "did not start".into())),
        }
    }
    let h = slot.as_mut().expect("helper running");
    let id = h.next;
    h.next += 1;
    let request = Request {
        id,
        text: text.to_owned(),
        from: from.map(str::to_owned),
        to: to.to_owned(),
    };
    let line = serde_json::to_string(&request)?;
    if writeln!(h.stdin, "{line}")
        .and_then(|_| h.stdin.flush())
        .is_err()
    {
        return Err(gave_up(&mut slot, "stopped".into()));
    }
    let until = Instant::now() + ANSWER;
    loop {
        let h = slot.as_mut().expect("helper running");
        let left = until.saturating_duration_since(Instant::now());
        match h.replies.recv_timeout(left) {
            Ok(Reply::Done { id: got, text }) if got == id => {
                h.used = Instant::now();
                return Ok(text);
            }
            Ok(Reply::Failed {
                id: Some(got),
                message,
            }) if got == id => anyhow::bail!("{message}"),
            Ok(_) => continue,
            Err(RecvTimeoutError::Timeout) => anyhow::bail!("no answer in time"),
            Err(RecvTimeoutError::Disconnected) => {
                return Err(gave_up(&mut slot, "stopped".into()));
            }
        }
    }
}

/// The helper failed: a GPU one gives way to the CPU one (next sentence), anything else is reported.
fn gave_up(slot: &mut Option<Helper>, message: String) -> anyhow::Error {
    let gpu = slot.as_ref().is_some_and(|h| h.gpu);
    *slot = None;
    let mut st = state();
    if gpu {
        log::warn!("translate: the GPU helper failed ({message}); using the CPU");
        st.no_gpu = true;
        st.status = Some(Status::Starting);
    } else {
        log::warn!("translate: local helper failed: {message}");
        st.status = Some(Status::Failed(message.clone()));
    }
    anyhow::anyhow!("local model: {message}")
}

fn helper_exe(gpu: bool) -> Option<PathBuf> {
    captions::helper_exe_named(if gpu {
        "kciktv-translate-cuda"
    } else {
        "kciktv-translate"
    })
}

fn spawn(model: &Path, family: &str, gpu: bool) -> anyhow::Result<Helper> {
    let exe = helper_exe(gpu).ok_or_else(|| anyhow::anyhow!("the translation helper (kciktv-translate) is missing"))?;
    let mut command = Command::new(exe);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut child = command.spawn()?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("no stdout"))?;
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
    let config = Config {
        model: model.to_path_buf(),
        family: family.to_owned(),
        gpu,
        threads: if gpu {
            2
        } else if crate::system::gaming::light() {
            4
        } else {
            (cores / 2).clamp(2, 8)
        },
    };
    writeln!(stdin, "{}", serde_json::to_string(&config)?)?;
    stdin.flush()?;
    let (tx, replies) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("translate out".into())
        .spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(reply) = serde_json::from_str::<Reply>(&line)
                    && tx.send(reply).is_err()
                {
                    break;
                }
            }
        });
    log::info!(
        "translate: local helper started ({})",
        if gpu { "GPU" } else { "CPU" }
    );
    Ok(Helper {
        key: (model.to_path_buf(), gpu),
        child,
        stdin,
        replies,
        ready: false,
        gpu,
        next: 0,
        used: Instant::now(),
    })
}

/// Stops the helper once unused for a while (its model holds memory, on the GPU too).
fn watch_idle() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("translate idle".into())
        .spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(10));
                let mut h = helper();
                if h.as_ref().is_some_and(|h| h.used.elapsed() > IDLE) {
                    log::info!("translate: idle, local helper stopped");
                    *h = None;
                    state().status = None;
                }
            }
        });
}
