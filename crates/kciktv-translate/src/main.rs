//! Translation helper: caption sentences in, translations out (see the library docs). One model, loaded once,
//! one sentence at a time, greedy decoding (the same sentence always reads the same).

use std::io::{self, BufRead, BufWriter, Write};
use std::num::NonZeroU32;

use kciktv_translate::{Config, Reply, Request, prompt};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;

/// Room for the prompt and the answer (a caption sentence is short).
const CONTEXT: u32 = 2048;

/// Makes CUDA waits sleep instead of spinning a CPU core; must run before any CUDA context exists.
#[cfg(feature = "cuda")]
fn gpu_waits_sleep() {
    unsafe extern "C" {
        fn cudaSetDeviceFlags(flags: u32) -> i32;
    }
    const BLOCKING_SYNC: u32 = 0x04;
    // SAFETY: a plain runtime call with no pointers; before any context it only records the flag.
    unsafe {
        cudaSetDeviceFlags(BLOCKING_SYNC);
    }
}

#[cfg(not(feature = "cuda"))]
fn gpu_waits_sleep() {}

fn main() {
    gpu_waits_sleep();
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    let mut out = BufWriter::new(io::stdout().lock());
    let mut send = |reply: &Reply| {
        if let Ok(line) = serde_json::to_string(reply) {
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    };
    let Some(Ok(first)) = lines.next() else { return };
    let cfg: Config = match serde_json::from_str(&first) {
        Ok(cfg) => cfg,
        Err(e) => {
            send(&Reply::Failed {
                id: None,
                message: format!("config: {e}"),
            });
            return;
        }
    };
    let mut backend = match LlamaBackend::init() {
        Ok(b) => b,
        Err(e) => {
            send(&Reply::Failed {
                id: None,
                message: format!("backend: {e}"),
            });
            return;
        }
    };
    if std::env::var_os("KCIKTV_TRANSLATE_DEBUG").is_none() {
        backend.void_logs();
    }
    let gpu = cfg.gpu && cfg!(feature = "cuda");
    let params = LlamaModelParams::default().with_n_gpu_layers(if gpu { 999 } else { 0 });
    let model = match LlamaModel::load_from_file(&backend, &cfg.model, &params) {
        Ok(m) => m,
        Err(e) => {
            send(&Reply::Failed {
                id: None,
                message: format!("model: {e}"),
            });
            return;
        }
    };
    let threads = cfg.threads.clamp(1, 16) as i32;
    let context = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(CONTEXT))
        .with_n_batch(512)
        .with_n_threads(threads)
        .with_n_threads_batch(threads);
    let mut ctx = match model.new_context(&backend, context) {
        Ok(c) => c,
        Err(e) => {
            send(&Reply::Failed {
                id: None,
                message: format!("context: {e}"),
            });
            return;
        }
    };
    send(&Reply::Ready { gpu });

    for line in lines {
        let Ok(line) = line else { break };
        let Ok(request) = serde_json::from_str::<Request>(&line) else {
            continue;
        };
        let began = std::time::Instant::now();
        let reply = match translate(&model, &mut ctx, &cfg.family, &request) {
            Ok(text) => Reply::Done { id: request.id, text },
            Err(message) => Reply::Failed {
                id: Some(request.id),
                message,
            },
        };
        if std::env::var_os("KCIKTV_TRANSLATE_DEBUG").is_some() {
            eprintln!("translate: {:.2}s", began.elapsed().as_secs_f64());
        }
        send(&reply);
    }
}

/// The prompt as the model's chat template wraps it.
fn chat(model: &LlamaModel, family: &str, user: String) -> String {
    let templated = model.chat_template(None).ok().and_then(|template| {
        let message = LlamaChatMessage::new("user".into(), user.clone()).ok()?;
        model.apply_chat_template(&template, &[message], true).ok()
    });
    match (templated, family) {
        (Some(text), _) => text,
        // Gemma's turns, should llama.cpp not know the template.
        (None, "gemma") => format!("<start_of_turn>user\n{user}<end_of_turn>\n<start_of_turn>model\n"),
        (None, _) => user,
    }
}

fn translate(
    model: &LlamaModel,
    ctx: &mut llama_cpp_2::context::LlamaContext<'_>,
    family: &str,
    request: &Request,
) -> Result<String, String> {
    let text = chat(
        model,
        family,
        prompt(family, &request.text, request.from.as_deref(), &request.to),
    );
    let vocab = model.vocab();
    let mut tokens = vocab.tokenize(text.as_bytes(), true, true);
    // A template that writes the BOS itself, and the tokenizer adding one more.
    if tokens.len() >= 2 && tokens[0] == vocab.bos() && tokens[1] == vocab.bos() {
        tokens.remove(0);
    }
    let room = CONTEXT as usize - 8;
    if tokens.len() >= room / 2 {
        return Err("sentence too long".into());
    }
    let most = (tokens.len() * 3 + 48).min(room - tokens.len());

    ctx.clear_kv_cache();
    let mut batch = LlamaBatch::new(tokens.len().max(1), 1);
    let last = tokens.len() - 1;
    for (i, &token) in tokens.iter().enumerate() {
        batch.add(token, i as i32, &[0], i == last).map_err(|e| e.to_string())?;
    }
    ctx.decode(&mut batch).map_err(|e| e.to_string())?;

    let mut sampler = LlamaSampler::greedy();
    let mut pos = tokens.len() as i32;
    let mut bytes: Vec<u8> = Vec::new();
    let mut one = LlamaBatch::new(1, 1);
    for _ in 0..most {
        // The last decoded token's logits (`sample` accepts the token too).
        let token: LlamaToken = sampler.sample(ctx, -1);
        if vocab.is_eog(token) {
            break;
        }
        bytes.extend(vocab.token_to_piece(token, false, None));
        one.clear();
        one.add(token, pos, &[0], true).map_err(|e| e.to_string())?;
        ctx.decode(&mut one).map_err(|e| e.to_string())?;
        pos += 1;
    }
    let out = String::from_utf8_lossy(&bytes).trim().to_owned();
    if out.is_empty() {
        return Err("no translation".into());
    }
    Ok(out)
}
