//! Hang watch: a 20 ms UI heartbeat; once it's late past 120 ms (`KCIKTV_HANG_MS`) a watchdog samples the UI
//! thread's stack (suspend, copy, resume, unwind via dbghelp) and logs the stall to `<config>/KCIKTV/hangs.log`.
//! `KCIKTV_HANG_WATCH=0` turns it off.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, BackgroundExecutor};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext, IMAGE_RUNTIME_FUNCTION_ENTRY, IMAGEHLP_LINEW64,
    RtlLookupFunctionEntry, RtlVirtualUnwind, SYMBOL_INFOW, SYMOPT_DEFERRED_LOADS,
    SYMOPT_FAIL_CRITICAL_ERRORS, SYMOPT_LOAD_LINES, SYMOPT_NO_PROMPTS, SYMOPT_UNDNAME,
    SymAddrIncludeInlineTrace, SymFromInlineContextW, SymGetLineFromInlineContextW, SymGetOptions,
    SymGetSearchPathW, SymInitializeW, SymQueryInlineTrace, SymRefreshModuleList, SymSetOptions,
    SymSetSearchPathW, UNW_FLAG_NHANDLER,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW,
};
use windows::Win32::System::Threading::{
    CreateMutexA, GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId,
    GetCurrentThreadStackLimits, INFINITE, OpenThread, ReleaseMutex, ResumeThread,
    SetThreadPriority, SuspendThread, THREAD_GET_CONTEXT, THREAD_PRIORITY_ABOVE_NORMAL,
    THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME, WaitForSingleObject,
};
use windows::core::{PCSTR, PCWSTR};

const BEAT: Duration = Duration::from_millis(20);
/// How often the watchdog checks the heartbeat while all is well.
const TICK: Duration = Duration::from_millis(25);
/// Out of sight ([`crate::system::background::away`]) both rest: nobody sees a stall there.
const AWAY_BEAT: Duration = Duration::from_millis(500);
const AWAY_TICK: Duration = Duration::from_millis(500);
/// Back in sight, watching resumes after this (the heartbeat may still be in its long rest).
const RESUME_MS: u64 = 1_000;
const SAMPLE_EVERY: Duration = Duration::from_millis(15);
const DEFAULT_THRESHOLD_MS: u64 = 120;
/// A freeze is reported after 5 s while it lasts, then every 30 s.
const FIRST_REPORT_MS: u64 = 5_000;
const LATER_REPORT_MS: u64 = 30_000;
/// Stacks kept per report: past this the newest replace the oldest.
const MAX_SAMPLES: usize = 400;
const MAX_FRAMES: usize = 64;
/// Zeroed room past the copied stack, so an unwind that reads a little past its top reads zeros.
const SLACK_WORDS: usize = 2048;
/// One entry stays under 16 KB; the file is cut to its last 500 KB once it passes 1 MB.
const ENTRY_CAP: usize = 16 * 1024;
const LOG_MAX: u64 = 1 << 20;
const LOG_KEEP: u64 = 500 * 1024;

static EPOCH: OnceLock<Instant> = OnceLock::new();
/// When the UI thread last beat, in `now_ms`; 0 before the first beat.
static LAST_BEAT: AtomicU64 = AtomicU64::new(0);

/// Milliseconds since the first call, never 0 (0 means "no beat yet").
fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn beat() {
    LAST_BEAT.store(now_ms(), Ordering::Relaxed);
}

async fn heartbeat(executor: BackgroundExecutor) {
    loop {
        let away = crate::system::background::away();
        executor.timer(if away { AWAY_BEAT } else { BEAT }).await;
        beat();
    }
}

/// Starts the heartbeat on the calling (UI) thread and the watchdog that samples it.
pub fn start(cx: &mut App) {
    if std::env::var("KCIKTV_HANG_WATCH").is_ok_and(|v| v.trim() == "0") {
        log::info!("hang watch: off (KCIKTV_HANG_WATCH=0)");
        return;
    }
    let threshold = std::env::var("KCIKTV_HANG_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|ms| ms.clamp(40, 10_000))
        .unwrap_or(DEFAULT_THRESHOLD_MS);
    let Some(target) = Target::current() else {
        log::warn!("hang watch: the UI thread could not be opened");
        return;
    };
    let sampler = Sampler::new(target);
    beat();
    cx.spawn(async move |cx| heartbeat(cx.background_executor().clone()).await)
        .detach();
    let spawned = std::thread::Builder::new()
        .name("hang watch".into())
        .spawn(move || watch(sampler, threshold));
    match spawned {
        Ok(_) => log::info!("hang watch: on, UI stalls over {threshold} ms go to hangs.log"),
        Err(e) => log::warn!("hang watch: the watchdog thread did not start: {e}"),
    }
}

/// The watchdog: waits for a stall, samples it while it lasts, reports it when it ends.
fn watch(mut sampler: Sampler, threshold: u64) {
    // SAFETY: raises this thread's own priority, so it still samples while the CPU is busy.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
    let mut symbols = Symbols::new();
    let mut last_tick = now_ms();
    let mut quiet_until = 0;
    loop {
        let away = crate::system::background::away();
        std::thread::sleep(if away { AWAY_TICK } else { TICK });
        let now = now_ms();
        // The watchdog itself slept for seconds: the PC was asleep, not the UI.
        if now - last_tick > 2_000 {
            LAST_BEAT.store(now, Ordering::Relaxed);
        }
        last_tick = now;
        if away {
            quiet_until = now + RESUME_MS;
        }
        if now < quiet_until {
            LAST_BEAT.store(now, Ordering::Relaxed);
            continue;
        }
        let beat_at = LAST_BEAT.load(Ordering::Relaxed);
        if beat_at == 0 || now.saturating_sub(beat_at) < threshold {
            continue;
        }
        let mut samples: Vec<Vec<u64>> = Vec::with_capacity(MAX_SAMPLES);
        let mut taken = 0usize;
        let mut next_report = FIRST_REPORT_MS;
        loop {
            if let Some(stack) = sampler.sample() {
                if samples.len() < MAX_SAMPLES {
                    samples.push(stack);
                } else {
                    samples[taken % MAX_SAMPLES] = stack;
                }
                taken += 1;
            }
            std::thread::sleep(SAMPLE_EVERY);
            let now = now_ms();
            let latest = LAST_BEAT.load(Ordering::Relaxed);
            if latest != beat_at {
                // The gap between two beats, less the beat's own interval.
                let stalled = (latest - beat_at).saturating_sub(BEAT.as_millis() as u64);
                report(&mut symbols, &samples, taken, stalled, false, threshold);
                break;
            }
            if now - beat_at >= next_report {
                report(&mut symbols, &samples, taken, now - beat_at, true, threshold);
                samples.clear();
                taken = 0;
                next_report += LATER_REPORT_MS;
            }
        }
        last_tick = now_ms();
    }
}

/// Writes one stall to hangs.log and a line to the log.
fn report(
    symbols: &mut Symbols,
    samples: &[Vec<u64>],
    taken: usize,
    stalled_ms: u64,
    ongoing: bool,
    threshold: u64,
) {
    let header = format!(
        "==== {}  UI thread {} {stalled_ms} ms, {taken} samples  (v{}, threshold {threshold} ms)\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        if ongoing { "frozen for" } else { "stalled" },
        env!("CARGO_PKG_VERSION"),
    );
    let (body, culprit) = describe(symbols, samples);
    let mut entry = header + &body;
    if entry.len() > ENTRY_CAP {
        let mut cut = ENTRY_CAP;
        while !entry.is_char_boundary(cut) {
            cut -= 1;
        }
        entry.truncate(cut);
        entry.push_str("\n  …\n");
    }
    entry.push('\n');
    let path = append_log(&entry);
    let place = path.map_or_else(|| "hangs.log".to_string(), |p| p.display().to_string());
    log::warn!(
        "hang watch: UI thread {} {stalled_ms} ms ({taken} samples), mostly in {culprit}; see {place}",
        if ongoing { "frozen for" } else { "stalled" },
    );
}

/// Appends `entry` to hangs.log, first cutting the file to its last 500 KB once it passes 1 MB.
fn append_log(entry: &str) -> Option<PathBuf> {
    use std::io::Write;
    let path = crate::system::secret::config_dir()?.join("hangs.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX)
        && let Ok(old) = std::fs::read(&path)
    {
        let from = old.len().saturating_sub(LOG_KEEP as usize);
        // Start at a whole entry.
        let start = old[from..]
            .windows(5)
            .position(|w| w == b"\n====")
            .map_or(old.len(), |i| from + i + 1);
        let _ = std::fs::write(&path, &old[start..]);
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    file.write_all(entry.as_bytes()).ok()?;
    Some(path)
}

/// Names the samples' frames and summarizes them (our innermost frames, stack tops, hottest functions, one
/// whole stack); also returns the short culprit for the log line.
fn describe(symbols: &mut Symbols, samples: &[Vec<u64>]) -> (String, String) {
    if samples.is_empty() {
        return ("  (no samples)\n".into(), "?".into());
    }
    let stacks = symbols.resolve_all(samples);
    let total = stacks.len();
    let mut out = String::new();

    // Our code: the innermost frame of our own crates in each sample.
    let mut ours: HashMap<&str, (usize, &str)> = HashMap::new();
    for stack in &stacks {
        if let Some(frame) = stack.iter().find(|f| f.name.contains("kciktv")) {
            ours.entry(&frame.name).or_insert((0, &frame.place)).0 += 1;
        }
    }
    let mut ours: Vec<_> = ours.into_iter().collect();
    ours.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
    let _ = writeln!(out, "  our code (deepest kciktv frame of each sample):");
    if ours.is_empty() {
        let _ = writeln!(out, "    (none: the stall was outside our code)");
    }
    for (name, (count, place)) in ours.iter().take(8) {
        let line = format!("    {count:>4}/{total}  {name}  {place}");
        let _ = writeln!(out, "{}", line.trim_end());
    }

    // The tops of the stacks, four frames each.
    let mut tops: HashMap<String, usize> = HashMap::new();
    for stack in &stacks {
        let top: Vec<&str> = stack.iter().take(4).map(|f| f.name.as_str()).collect();
        *tops.entry(top.join("  <  ")).or_default() += 1;
    }
    let mut tops: Vec<_> = tops.into_iter().collect();
    tops.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let _ = writeln!(out, "  top of the stack:");
    for (top, count) in tops.iter().take(5) {
        let _ = writeln!(out, "    {count:>4}/{total}  {top}");
    }

    // The functions most samples pass through, deeper first among equals.
    let mut hot: HashMap<&str, (usize, usize)> = HashMap::new();
    for stack in &stacks {
        let mut seen: Vec<&str> = Vec::new();
        for (i, frame) in stack.iter().enumerate() {
            if seen.contains(&frame.name.as_str()) {
                continue;
            }
            seen.push(&frame.name);
            let entry = hot.entry(&frame.name).or_insert((0, 0));
            entry.0 += 1;
            entry.1 = entry.1.max(stack.len() - i);
        }
    }
    let mut hot: Vec<_> = hot.into_iter().collect();
    hot.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(b.1.1.cmp(&a.1.1)));
    let _ = writeln!(out, "  hot functions (samples that pass through them):");
    for (name, (count, _)) in hot.iter().take(12) {
        let _ = writeln!(out, "    {count:>4}/{total}  {name}");
    }

    // One whole stack: the first sample in our most common function.
    let culprit = ours
        .first()
        .map(|(name, _)| name.to_string())
        .or_else(|| stacks[0].first().map(|f| f.name.clone()))
        .unwrap_or_else(|| "?".into());
    let pick = stacks
        .iter()
        .position(|s| s.iter().any(|f| f.name == culprit))
        .unwrap_or(0);
    let _ = writeln!(out, "  sample {} of {total}:", pick + 1);
    for (i, frame) in stacks[pick].iter().take(40).enumerate() {
        let line = format!("    #{i:<2} {}  {}", frame.name, frame.place);
        let _ = writeln!(out, "{}", line.trim_end());
    }
    if stacks[pick].len() > 40 {
        let _ = writeln!(out, "    … {} more", stacks[pick].len() - 40);
    }
    (out, culprit)
}

/// A thread to sample: its handle and the bounds of its stack.
struct Target {
    thread: HANDLE,
    stack_lo: u64,
    stack_hi: u64,
}

// SAFETY: a thread handle may be used from any thread.
unsafe impl Send for Target {}

impl Target {
    /// The calling thread, to be sampled from another one.
    fn current() -> Option<Self> {
        // SAFETY: plain calls about the calling thread, into locals.
        unsafe {
            let thread = OpenThread(
                THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                false,
                GetCurrentThreadId(),
            )
            .ok()?;
            let (mut lo, mut hi) = (0usize, 0usize);
            GetCurrentThreadStackLimits(&mut lo, &mut hi);
            Some(Self {
                thread,
                stack_lo: lo as u64,
                stack_hi: hi as u64,
            })
        }
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed once.
        unsafe {
            let _ = CloseHandle(self.thread);
        }
    }
}

/// x64's CONTEXT must be 16-byte aligned for GetThreadContext.
#[repr(C, align(16))]
struct AlignedContext(CONTEXT);

/// Takes stacks of one thread. Everything is allocated up front: a suspended thread may hold the heap lock, so
/// allocating while it's suspended would deadlock.
struct Sampler {
    target: Target,
    context: Box<AlignedContext>,
    /// The thread's stack, copied from its stack pointer up, plus zeroed slack.
    stack: Vec<u64>,
}

impl Sampler {
    fn new(target: Target) -> Self {
        let words = (target.stack_hi.saturating_sub(target.stack_lo) / 8) as usize;
        Self {
            target,
            context: Box::new(AlignedContext(CONTEXT::default())),
            stack: vec![0; words + SLACK_WORDS],
        }
    }

    /// One stack of return addresses, innermost first.
    fn sample(&mut self) -> Option<Vec<u64>> {
        let words = self.stack.len() - SLACK_WORDS;
        let (lo, hi) = (self.target.stack_lo, self.target.stack_hi);
        let dest = self.stack.as_mut_ptr();
        let context = &mut self.context.0;
        context.ContextFlags = CONTEXT_FULL_AMD64;
        let mut copied = 0usize;
        // SAFETY: nothing allocates, locks or panics while suspended; only the committed stack is copied into a
        // buffer checked large enough, and the thread is resumed on every path.
        let got = unsafe {
            if SuspendThread(self.target.thread) == u32::MAX {
                return None;
            }
            // The windows crate's error here is a plain code: it does not allocate.
            let got = GetThreadContext(self.target.thread, context).is_ok();
            if got {
                let sp = context.Rsp;
                if sp >= lo && sp < hi && sp % 8 == 0 {
                    let n = ((hi - sp) / 8) as usize;
                    if n <= words {
                        std::ptr::copy_nonoverlapping(sp as *const u64, dest, n);
                        copied = n;
                    }
                }
            }
            ResumeThread(self.target.thread);
            got
        };
        if !got {
            return None;
        }
        let mut context = self.context.0;
        if copied == 0 {
            return Some(vec![context.Rip]);
        }
        // Point everything that pointed into the real stack at the copy instead.
        let sp = context.Rsp;
        let end = sp + copied as u64 * 8;
        let base = self.stack.as_ptr() as u64;
        let relocate = |v: u64| if v >= sp && v <= end { v - sp + base } else { v };
        for word in &mut self.stack[..copied] {
            *word = relocate(*word);
        }
        self.stack[copied..copied + SLACK_WORDS].fill(0);
        for reg in [
            &mut context.Rax,
            &mut context.Rcx,
            &mut context.Rdx,
            &mut context.Rbx,
            &mut context.Rsp,
            &mut context.Rbp,
            &mut context.Rsi,
            &mut context.Rdi,
            &mut context.R8,
            &mut context.R9,
            &mut context.R10,
            &mut context.R11,
            &mut context.R12,
            &mut context.R13,
            &mut context.R14,
            &mut context.R15,
        ] {
            *reg = relocate(*reg);
        }
        // SAFETY: the context now points into `self.stack`, which `unwind` stays within.
        Some(unsafe { unwind(context, base, base + copied as u64 * 8) })
    }
}

/// Walks a copied stack (`lo..hi`, zeroed slack after it) with the OS's own unwind data.
unsafe fn unwind(mut context: CONTEXT, lo: u64, hi: u64) -> Vec<u64> {
    let mut frames = Vec::with_capacity(MAX_FRAMES);
    while frames.len() < MAX_FRAMES {
        let pc = context.Rip;
        if pc == 0 {
            break;
        }
        frames.push(pc);
        let sp = context.Rsp;
        if sp < lo || sp + 8 > hi {
            break;
        }
        let mut image_base = 0u64;
        // SAFETY: lookups in the loaded modules' unwind tables.
        let entry = unsafe { RtlLookupFunctionEntry(pc, &mut image_base, None) };
        if entry.is_null() {
            // Only the innermost frame may be a leaf function (no unwind data, the return address on top); deeper
            // on, a missing entry means the walk went wrong.
            if frames.len() > 1 {
                break;
            }
            // SAFETY: `sp..sp + 8` is inside the copy, checked above.
            context.Rip = unsafe { *(sp as *const u64) };
            context.Rsp = sp + 8;
            continue;
        }
        // A frame-pointer register must point into the copy, or the unwind would read other memory.
        // SAFETY: `entry` and its unwind info are in a loaded module.
        if let Some(reg) = unsafe { frame_register(image_base, entry) }
            && !(lo..hi).contains(&register(&context, reg))
        {
            break;
        }
        let mut handler_data = std::ptr::null_mut();
        let mut establisher = 0u64;
        // SAFETY: the context points into the copy; the unwind reads only its frame there.
        unsafe {
            RtlVirtualUnwind(
                UNW_FLAG_NHANDLER,
                image_base,
                pc,
                entry,
                &mut context,
                &mut handler_data,
                &mut establisher,
                None,
            );
        }
        if context.Rsp <= sp || context.Rsp > hi {
            break;
        }
    }
    frames
}

/// The register a function keeps its frame in, from its unwind info (0 = none).
unsafe fn frame_register(image_base: u64, entry: *const IMAGE_RUNTIME_FUNCTION_ENTRY) -> Option<u8> {
    // SAFETY: the caller's `entry` is valid; its unwind info lies in the same image.
    unsafe {
        let mut info = (*entry).Anonymous.UnwindInfoAddress;
        // An odd address points at another function entry that holds the real one.
        if info & 1 != 0 {
            let chained = (image_base + u64::from(info & !1)) as *const IMAGE_RUNTIME_FUNCTION_ENTRY;
            info = (*chained).Anonymous.UnwindInfoAddress;
        }
        let reg = *((image_base + u64::from(info) + 3) as *const u8) & 0x0f;
        (reg != 0).then_some(reg)
    }
}

/// A general-purpose register by its x64 encoding.
fn register(context: &CONTEXT, reg: u8) -> u64 {
    match reg {
        0 => context.Rax,
        1 => context.Rcx,
        2 => context.Rdx,
        3 => context.Rbx,
        4 => context.Rsp,
        5 => context.Rbp,
        6 => context.Rsi,
        7 => context.Rdi,
        8 => context.R8,
        9 => context.R9,
        10 => context.R10,
        11 => context.R11,
        12 => context.R12,
        13 => context.R13,
        14 => context.R14,
        _ => context.R15,
    }
}

/// A named frame: `function` and `file:line` (empty when unknown).
struct Frame {
    name: String,
    place: String,
}

/// Names addresses through dbghelp, caching results.
struct Symbols {
    /// The mutex the standard library's backtraces hold around dbghelp (single-threaded).
    lock: Option<HANDLE>,
    exe_base: u64,
    frames: HashMap<u64, Vec<Frame>>,
    modules: HashMap<u64, String>,
}

static DBGHELP_READY: AtomicBool = AtomicBool::new(false);

impl Symbols {
    fn new() -> Self {
        // The same name backtrace-rs uses, so our calls and a panic's backtrace never overlap.
        // SAFETY: plain calls; the name is NUL-terminated.
        let lock = unsafe {
            let name = format!("Local\\RustBacktraceMutex{:08X}\0", GetCurrentProcessId());
            CreateMutexA(None, false, PCSTR(name.as_ptr())).ok()
        };
        // SAFETY: the exe's own module handle.
        let exe_base = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_or(0, |m| m.0 as u64);
        Self {
            lock,
            exe_base,
            frames: HashMap::new(),
            modules: HashMap::new(),
        }
    }

    /// Every sample's frames, inlined ones included, innermost first.
    fn resolve_all(&mut self, samples: &[Vec<u64>]) -> Vec<Vec<&Frame>> {
        let locked = self.lock.is_some_and(|lock| {
            // SAFETY: waits on our own mutex handle.
            let wait = unsafe { WaitForSingleObject(lock, INFINITE) };
            wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED
        });
        // SAFETY: dbghelp is only called with the lock held (or without one if the mutex couldn't be made, as
        // the standard library does too).
        unsafe {
            init_dbghelp();
            // Modules loaded since the last report.
            let _ = SymRefreshModuleList(GetCurrentProcess());
            for stack in samples {
                for (i, &pc) in stack.iter().enumerate() {
                    // A return address points past its call: name the call itself.
                    let pc = if i == 0 { pc } else { pc - 1 };
                    if !self.frames.contains_key(&pc) {
                        let frames = self.resolve(pc);
                        self.frames.insert(pc, frames);
                    }
                }
            }
        }
        if locked && let Some(lock) = self.lock {
            // SAFETY: released by the thread that took it.
            unsafe {
                let _ = ReleaseMutex(lock);
            }
        }
        samples
            .iter()
            .map(|stack| {
                stack
                    .iter()
                    .enumerate()
                    .flat_map(|(i, &pc)| {
                        let pc = if i == 0 { pc } else { pc - 1 };
                        self.frames[&pc].iter()
                    })
                    .collect()
            })
            .collect()
    }

    /// The function at `pc` and the ones inlined into it, innermost first.
    unsafe fn resolve(&mut self, pc: u64) -> Vec<Frame> {
        let (module, module_base) = self.module(pc);
        let prefix = if module_base == self.exe_base || module.is_empty() {
            String::new()
        } else {
            format!("{module}!")
        };
        // SAFETY: dbghelp calls under the caller's lock, into local buffers.
        unsafe {
            let process = GetCurrentProcess();
            let inlined = SymAddrIncludeInlineTrace(process, pc);
            let (mut first, mut index) = (0u32, 0u32);
            let inlined = if inlined > 0
                && SymQueryInlineTrace(process, pc, 0, pc, pc, &mut first, &mut index).is_ok()
            {
                inlined
            } else {
                first = 0;
                0
            };
            let mut frames = Vec::new();
            for context in first..=first + inlined {
                let Some(name) = symbol_name(process, pc, context) else {
                    continue;
                };
                let place = line(process, pc, context).unwrap_or_default();
                frames.push(Frame {
                    name: format!("{prefix}{}", clip(&name, 200)),
                    place,
                });
            }
            if frames.is_empty() {
                let name = if module.is_empty() {
                    format!("0x{pc:x}")
                } else {
                    format!("{module}+0x{:x}", pc - module_base)
                };
                frames.push(Frame {
                    name,
                    place: String::new(),
                });
            }
            frames
        }
    }

    /// The module holding `pc`: its file name without `.dll`, and its base.
    fn module(&mut self, pc: u64) -> (String, u64) {
        let mut handle = HMODULE::default();
        // SAFETY: looks the address up without taking a reference on the module.
        let found = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                PCWSTR(pc as *const u16),
                &mut handle,
            )
            .is_ok()
        };
        if !found {
            return (String::new(), 0);
        }
        let base = handle.0 as u64;
        let name = self.modules.entry(base).or_insert_with(|| {
            let mut buf = [0u16; 520];
            // SAFETY: fills our buffer.
            let len = unsafe { GetModuleFileNameW(Some(handle), &mut buf) } as usize;
            let path = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
            let file = path.rsplit(['\\', '/']).next().unwrap_or("").to_string();
            file.strip_suffix(".dll")
                .or_else(|| file.strip_suffix(".DLL"))
                .unwrap_or(&file)
                .to_string()
        });
        (name.clone(), base)
    }
}

/// Sets dbghelp up once: undecorated names, with lines, PDBs searched next to the exe.
unsafe fn init_dbghelp() {
    if DBGHELP_READY.swap(true, Ordering::Relaxed) {
        return;
    }
    let dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.to_path_buf()))
        .unwrap_or_default();
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    // SAFETY: dbghelp calls under the caller's lock, with NUL-terminated strings.
    unsafe {
        SymSetOptions(
            SymGetOptions()
                | SYMOPT_UNDNAME
                | SYMOPT_DEFERRED_LOADS
                | SYMOPT_LOAD_LINES
                | SYMOPT_FAIL_CRITICAL_ERRORS
                | SYMOPT_NO_PROMPTS,
        );
        let process = GetCurrentProcess();
        let dir_w = wide(dir.as_os_str());
        if SymInitializeW(process, PCWSTR(dir_w.as_ptr()), true).is_err() {
            // A panic's backtrace set dbghelp up first: add the exe's folder to its search path.
            let mut buf = vec![0u16; 4096];
            if SymGetSearchPathW(process, &mut buf).is_ok() {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let current = String::from_utf16_lossy(&buf[..len]);
                let dir = dir.to_string_lossy();
                if !current.to_lowercase().contains(&dir.to_lowercase()) {
                    let path = wide(format!("{current};{dir}").as_ref());
                    let _ = SymSetSearchPathW(process, PCWSTR(path.as_ptr()));
                }
            }
        }
    }
}

/// The function's name for `pc` in an inline context.
unsafe fn symbol_name(process: HANDLE, pc: u64, context: u32) -> Option<String> {
    const MAX_NAME: usize = 1024;
    #[repr(C)]
    struct Buffer {
        info: SYMBOL_INFOW,
        rest: [u16; MAX_NAME],
    }
    // SAFETY: zeroes are valid for both plain-data fields; dbghelp writes at most MaxNameLen characters into the
    // name, which the buffer holds.
    unsafe {
        let mut buffer: Box<Buffer> = Box::new(std::mem::zeroed());
        buffer.info.SizeOfStruct = std::mem::size_of::<SYMBOL_INFOW>() as u32;
        buffer.info.MaxNameLen = MAX_NAME as u32;
        SymFromInlineContextW(process, pc, context, None, &mut buffer.info).ok()?;
        let len = (buffer.info.NameLen as usize).min(MAX_NAME);
        let start = (&raw const *buffer as *const u8).add(std::mem::offset_of!(SYMBOL_INFOW, Name));
        let name = std::slice::from_raw_parts(start as *const u16, len);
        Some(String::from_utf16_lossy(name))
    }
}

/// `file:line` for `pc` in an inline context, the file cut to its last three parts.
unsafe fn line(process: HANDLE, pc: u64, context: u32) -> Option<String> {
    let mut line = IMAGEHLP_LINEW64 {
        SizeOfStruct: std::mem::size_of::<IMAGEHLP_LINEW64>() as u32,
        ..Default::default()
    };
    let mut displacement = 0u32;
    // SAFETY: dbghelp fills our struct; the file name it points to stays valid until the next call.
    unsafe {
        SymGetLineFromInlineContextW(process, pc, context, None, &mut displacement, &mut line).ok()?;
        if line.FileName.is_null() {
            return None;
        }
        let file = line.FileName.to_string().ok()?;
        let parts: Vec<&str> = file.split(['\\', '/']).collect();
        let short = parts[parts.len().saturating_sub(3)..].join("/");
        Some(format!("{short}:{}", line.LineNumber))
    }
}

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &s[..cut]),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A thread's busy work with a name to look for.
    #[inline(never)]
    fn spin_for_test(stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            std::hint::black_box(0u64);
        }
    }

    #[test]
    fn hang_sampler_names_a_busy_thread() {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let spinner = std::thread::spawn({
            let stop = stop.clone();
            move || {
                tx.send(Target::current()).unwrap();
                spin_for_test(&stop);
            }
        });
        let target = rx.recv().unwrap().expect("open the spinning thread");
        let mut sampler = Sampler::new(target);
        let mut samples = Vec::new();
        for _ in 0..20 {
            if let Some(stack) = sampler.sample() {
                samples.push(stack);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::Relaxed);
        spinner.join().unwrap();
        assert!(!samples.is_empty(), "no samples");

        let mut symbols = Symbols::new();
        let stacks = symbols.resolve_all(&samples);
        // The spinner is on every stack, and the walk goes past it to the closure that called it.
        for stack in &stacks {
            let names: Vec<&str> = stack.iter().map(|f| f.name.as_str()).collect();
            let at = names
                .iter()
                .position(|n| n.contains("spin_for_test"))
                .unwrap_or_else(|| panic!("spin_for_test missing from {names:#?}"));
            assert!(
                names[at + 1..].iter().any(|n| n.contains("hang_sampler_names_a_busy_thread")),
                "the walk stopped at the spinner: {names:#?}"
            );
        }
        let (body, culprit) = describe(&mut symbols, &samples);
        assert!(culprit.contains("spin_for_test"), "culprit {culprit}\n{body}");
        assert!(body.contains("hang_watch.rs:"), "no file:line\n{body}");
        println!("{body}");
    }
}
