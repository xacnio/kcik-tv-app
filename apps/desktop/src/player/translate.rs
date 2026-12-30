//! Caption translation: finished caption sentences go through one queue to the chosen engine (local model,
//! OpenAI-compatible server, DeepL, Google). Results are kept by text; the queue keeps only the newest few,
//! since a live stream outruns a slow engine.

use crate::player::player_prefs::{self, TranslateEngine};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Duration;

/// Translations kept (by text and target language).
const KEEP: usize = 3000;
/// Sentences waiting at most; older ones are dropped.
const WAITING: usize = 12;
/// Sentences sent together to the services that take several (DeepL, Google).
const BATCH: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    text: String,
    to: String,
}

struct Job {
    key: Key,
    /// The spoken language, when known.
    from: Option<String>,
}

#[derive(Default)]
struct State {
    done: HashMap<Key, String>,
    order: VecDeque<Key>,
    queued: HashSet<Key>,
    queue: VecDeque<Job>,
    working: bool,
    /// The last failure, for Settings (never holds a key).
    error: Option<String>,
    /// Bumped with every translation that arrives.
    serial: u64,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The languages captions can be translated into (those every engine knows well).
pub const TARGETS: &[&str] = &[
    "tr", "en", "de", "fr", "es", "it", "pt", "nl", "pl", "ru", "uk", "ar", "fa", "he", "hi", "ja",
    "ko", "zh", "id", "vi", "th", "sv", "cs", "el", "ro", "hu",
];

pub fn target() -> String {
    let to = player_prefs::get().translate_to;
    if to.is_empty() {
        crate::system::i18n::language().to_owned()
    } else {
        to
    }
}

/// `text` translated into `to`, when it has been.
pub fn get(text: &str, to: &str) -> Option<String> {
    let key = Key {
        text: text.to_owned(),
        to: to.to_owned(),
    };
    state().done.get(&key).cloned()
}

/// Asks for `text` in `to` (spoken in `from`, when known), unless it is done or waiting.
pub fn request(text: &str, from: Option<&str>, to: &str) {
    let key = Key {
        text: text.to_owned(),
        to: to.to_owned(),
    };
    let mut st = state();
    if st.done.contains_key(&key) || st.queued.contains(&key) {
        return;
    }
    st.queued.insert(key.clone());
    st.queue.push_back(Job {
        key,
        from: from.map(str::to_owned),
    });
    while st.queue.len() > WAITING {
        if let Some(old) = st.queue.pop_front() {
            st.queued.remove(&old.key);
        }
    }
    if !st.working {
        st.working = true;
        let _ = std::thread::Builder::new()
            .name("translate".into())
            .spawn(work);
    }
}

/// Changes when translations arrive (the captions are made again).
pub fn serial() -> u64 {
    state().serial
}

pub fn last_error() -> Option<String> {
    state().error.clone()
}

/// Forgets failures and what is waiting (the settings changed).
pub fn reset() {
    let mut st = state();
    st.error = None;
    st.queue.clear();
    st.queued.clear();
}

fn work() {
    loop {
        let jobs: Vec<Job> = {
            let mut st = state();
            let Some(first) = st.queue.pop_front() else {
                st.working = false;
                return;
            };
            let engine = player_prefs::get().translate_engine;
            let mut jobs = vec![first];
            if matches!(engine, TranslateEngine::Deepl | TranslateEngine::Google) {
                while jobs.len() < BATCH
                    && st
                        .queue
                        .front()
                        .is_some_and(|j| j.key.to == jobs[0].key.to && j.from == jobs[0].from)
                {
                    jobs.extend(st.queue.pop_front());
                }
            }
            jobs
        };
        let texts: Vec<&str> = jobs.iter().map(|j| j.key.text.as_str()).collect();
        let result = translate(&texts, jobs[0].from.as_deref(), &jobs[0].key.to);
        let mut st = state();
        for job in &jobs {
            st.queued.remove(&job.key);
        }
        match result {
            Ok(out) => {
                st.error = None;
                for (job, text) in jobs.into_iter().zip(out) {
                    let text = text.trim().to_owned();
                    if text.is_empty() {
                        continue;
                    }
                    st.order.push_back(job.key.clone());
                    st.done.insert(job.key, text);
                }
                while st.order.len() > KEEP {
                    if let Some(old) = st.order.pop_front() {
                        st.done.remove(&old);
                    }
                }
                st.serial += 1;
            }
            Err(e) => {
                let message = format!("{e:#}");
                if st.error.as_deref() != Some(&message) {
                    log::warn!("translate: {message}");
                }
                st.error = Some(message);
                // Everything waiting would fail the same way: a moment before the next try.
                drop(st);
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

/// `texts` (all in `from`) translated into `to` by the chosen engine, in order.
fn translate(texts: &[&str], from: Option<&str>, to: &str) -> anyhow::Result<Vec<String>> {
    let prefs = player_prefs::get();
    match prefs.translate_engine {
        TranslateEngine::Local => texts
            .iter()
            .map(|t| crate::player::translate_local::translate(t, from, to))
            .collect(),
        TranslateEngine::Openai => {
            let url = prefs.translate_api_url.trim().trim_end_matches('/');
            anyhow::ensure!(!url.is_empty(), "no server address");
            let model = prefs.translate_api_model.trim();
            anyhow::ensure!(!model.is_empty(), "no model name");
            let key = key(TranslateEngine::Openai);
            texts
                .iter()
                .map(|t| openai(url, model, key.as_deref(), t, from, to))
                .collect()
        }
        TranslateEngine::Deepl => {
            let key = key(TranslateEngine::Deepl).ok_or_else(|| anyhow::anyhow!("no API key"))?;
            deepl(&key, texts, from, to)
        }
        // Without a key: the free address Chrome's translate extension uses.
        TranslateEngine::Google => match key(TranslateEngine::Google) {
            Some(key) => google(&key, texts, from, to),
            None => google_free(texts, from, to),
        },
    }
}

/// The engine's API key, opened from the vault (`None` when there is none, or the vault is locked).
fn key(engine: TranslateEngine) -> Option<String> {
    let sealed = player_prefs::get().translate_keys.get(engine.id())?.clone();
    crate::account::vault::open_str(&crate::account::vault::purpose::translate_key(engine.id()), &sealed)
        .filter(|k| !k.trim().is_empty())
}

pub fn has_key(engine: TranslateEngine) -> bool {
    player_prefs::get().translate_keys.contains_key(engine.id())
}

/// Seals and keeps `plain` as the engine's key (empty removes it). False when the vault is locked.
pub fn set_key(engine: TranslateEngine, plain: &str) -> bool {
    let plain = plain.trim();
    if plain.is_empty() {
        player_prefs::update(|p| {
            p.translate_keys.remove(engine.id());
        });
        reset();
        return true;
    }
    let Some(sealed) =
        crate::account::vault::seal_str(&crate::account::vault::purpose::translate_key(engine.id()), plain)
    else {
        return false;
    };
    player_prefs::update(|p| {
        p.translate_keys.insert(engine.id().to_owned(), sealed);
    });
    reset();
    true
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent("kciktv")
        .build()
}

/// Sends `body` as JSON and reads the JSON answer.
fn post(
    request: ureq::Request,
    body: &serde_json::Value,
    service: &str,
) -> anyhow::Result<serde_json::Value> {
    let reply = request
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .map_err(|e| failed(service, e))?;
    Ok(serde_json::from_reader(reply.into_reader())?)
}

/// A failed call, without the request (its URL or headers could hold a key).
fn failed(service: &str, e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, reply) => {
            let body = reply.into_string().unwrap_or_default();
            let detail: String = body.chars().take(160).collect();
            anyhow::anyhow!("{service}: HTTP {code} {}", detail.trim())
        }
        ureq::Error::Transport(t) => anyhow::anyhow!("{service}: {}", t.kind()),
    }
}

/// The language's English name, for a model's prompt.
pub fn english_name(code: &str) -> &str {
    match code {
        "en" => "English",
        "tr" => "Turkish",
        "es" => "Spanish",
        "pt" => "Portuguese",
        "de" => "German",
        "fr" => "French",
        "it" => "Italian",
        "ru" => "Russian",
        "ar" => "Arabic",
        "pl" => "Polish",
        "nl" => "Dutch",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" => "Chinese",
        "uk" => "Ukrainian",
        "sv" => "Swedish",
        "fi" => "Finnish",
        "cs" => "Czech",
        "ro" => "Romanian",
        "el" => "Greek",
        "hu" => "Hungarian",
        "id" => "Indonesian",
        "vi" => "Vietnamese",
        "th" => "Thai",
        "hi" => "Hindi",
        "fa" => "Persian",
        "he" => "Hebrew",
        other => other,
    }
}

/// The instruction a language model translates by.
pub fn instruction(from: Option<&str>, to: &str) -> String {
    let from = from.map_or_else(
        || "the speaker's language".to_owned(),
        |f| english_name(f).to_owned(),
    );
    format!(
        "You translate live-stream captions from {from} into {}. The text is casual speech heard by speech \
         recognition, so it may have small errors. Reply with the translation only: no notes, no quotes, no \
         explanations. Keep names, slang and tone.",
        english_name(to)
    )
}

fn openai(
    url: &str,
    model: &str,
    key: Option<&str>,
    text: &str,
    from: Option<&str>,
    to: &str,
) -> anyhow::Result<String> {
    let body = serde_json::json!({
        "model": model,
        "temperature": 0,
        "messages": [
            { "role": "system", "content": instruction(from, to) },
            { "role": "user", "content": text },
        ],
    });
    let mut request = agent().post(&format!("{url}/chat/completions"));
    if let Some(key) = key {
        request = request.set("Authorization", &format!("Bearer {key}"));
    }
    let reply = post(request, &body, "server")?;
    let text = reply["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("server: no answer"))?;
    Ok(strip_thinking(text))
}

/// A reasoning model's answer without its `<think>…</think>` part.
fn strip_thinking(text: &str) -> String {
    match (text.find("<think>"), text.find("</think>")) {
        (Some(a), Some(b)) if b > a => format!("{}{}", &text[..a], &text[b + "</think>".len()..])
            .trim()
            .to_owned(),
        _ => text.trim().to_owned(),
    }
}

/// DeepL's target codes: English and Portuguese need a variant, Chinese a script.
fn deepl_target(to: &str) -> String {
    match to {
        "en" => "EN-US".into(),
        "pt" => "PT-BR".into(),
        "zh" => "ZH-HANS".into(),
        other => other.to_uppercase(),
    }
}

fn deepl(key: &str, texts: &[&str], from: Option<&str>, to: &str) -> anyhow::Result<Vec<String>> {
    // Free plan keys end in ":fx" and have their own address.
    let host = if key.ends_with(":fx") {
        "https://api-free.deepl.com"
    } else {
        "https://api.deepl.com"
    };
    let mut body = serde_json::json!({ "text": texts, "target_lang": deepl_target(to) });
    if let Some(from) = from {
        body["source_lang"] = from.to_uppercase().into();
    }
    let request = agent()
        .post(&format!("{host}/v2/translate"))
        .set("Authorization", &format!("DeepL-Auth-Key {key}"));
    let reply = post(request, &body, "DeepL")?;
    let out: Vec<String> = reply["translations"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| t["text"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default();
    anyhow::ensure!(out.len() == texts.len(), "DeepL: unexpected answer");
    Ok(out)
}

fn google(key: &str, texts: &[&str], from: Option<&str>, to: &str) -> anyhow::Result<Vec<String>> {
    let mut body = serde_json::json!({ "q": texts, "target": to, "format": "text" });
    if let Some(from) = from {
        body["source"] = from.into();
    }
    let request = agent()
        .post("https://translation.googleapis.com/language/translate/v2")
        // In a header, not the address: addresses end up in logs.
        .set("X-goog-api-key", key);
    let reply = post(request, &body, "Google")?;
    let out: Vec<String> = reply["data"]["translations"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| t["translatedText"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default();
    anyhow::ensure!(out.len() == texts.len(), "Google: unexpected answer");
    Ok(out)
}

/// Google without a key (Chrome's dictionary extension's endpoint): unofficial and rate-limited, so calls are spaced.
fn google_free(texts: &[&str], from: Option<&str>, to: &str) -> anyhow::Result<Vec<String>> {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    const GAP: Duration = Duration::from_millis(800);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = *last {
            std::thread::sleep(GAP.saturating_sub(at.elapsed()));
        }
        *last = Some(std::time::Instant::now());
    }
    let mut request = agent()
        .get("https://clients5.google.com/translate_a/t")
        .query("client", "dict-chrome-ex")
        .query("sl", from.map_or("auto", google_code))
        .query("tl", google_code(to));
    for text in texts {
        request = request.query("q", text);
    }
    let reply = request.call().map_err(|e| match e {
        ureq::Error::Status(429, _) => {
            anyhow::anyhow!("Google: too many requests, try again later")
        }
        e => failed("Google", e),
    })?;
    let reply: serde_json::Value = serde_json::from_reader(reply.into_reader())
        .map_err(|_| anyhow::anyhow!("Google: unexpected answer"))?;
    // One string per text; with the language detected, [text, language].
    let out: Vec<String> = reply
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| match t {
                    serde_json::Value::Array(pair) => pair.first().and_then(|t| t.as_str()),
                    t => t.as_str(),
                })
                .map(|t| t.unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default();
    anyhow::ensure!(out.len() == texts.len(), "Google: unexpected answer");
    Ok(out)
}

/// Google's code for a language where it differs.
fn google_code(code: &str) -> &str {
    match code {
        "zh" => "zh-CN",
        code => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_is_left_out() {
        assert_eq!(strip_thinking("<think>hmm</think>\nMerhaba."), "Merhaba.");
        assert_eq!(strip_thinking(" Hello "), "Hello");
    }

    #[test]
    fn deepl_codes() {
        assert_eq!(deepl_target("en"), "EN-US");
        assert_eq!(deepl_target("tr"), "TR");
    }
}
