//! `KCIKTV_PROFILE=1`: how often each view draws and how long it takes, logged every two seconds. When off, a
//! span costs one flag load.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("KCIKTV_PROFILE").is_some_and(|v| v != "0"));

thread_local! {
    static COUNTS: RefCell<(Option<Instant>, BTreeMap<&'static str, (u32, Duration)>)> = RefCell::new((None, BTreeMap::new()));
}

/// Counts `name` and the time until the span is dropped.
pub struct Span(Option<(&'static str, Instant)>);

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((name, at)) = self.0.take() {
            add(name, at.elapsed());
        }
    }
}

/// A span for `name` (a view's draw), counted when it ends.
pub fn span(name: &'static str) -> Span {
    Span(ON.then(|| (name, Instant::now())))
}

/// One more `name` (no time).
pub fn hit(name: &'static str) {
    if *ON {
        add(name, Duration::ZERO);
    }
}

fn add(name: &'static str, took: Duration) {
    COUNTS.with(|c| {
        let mut c = c.borrow_mut();
        let started = *c.0.get_or_insert_with(Instant::now);
        let e = c.1.entry(name).or_default();
        e.0 += 1;
        e.1 += took;
        if started.elapsed() >= Duration::from_secs(2) {
            let secs = started.elapsed().as_secs_f32();
            let line: Vec<String> = c
                .1
                .iter()
                .map(|(n, (count, t))| format!("{n} {:.1}/s {:.1}ms/s", *count as f32 / secs, t.as_secs_f32() * 1000. / secs))
                .collect();
            log::info!("profile: {}", line.join(" | "));
            c.1.clear();
            c.0 = Some(Instant::now());
        }
    });
}
