//! Local caption translation shared by the desktop app and its llama.cpp helper, a separate process so a crash or
//! stuck GPU driver can't take the player down (and CUDA can fall back to CPU). Stdin: a [`Config`] JSON line,
//! then [`Request`] lines; stdout: one [`Reply`] line each.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub model: PathBuf,
    /// The model's family ([`LocalModel::family`]): how it is asked.
    pub family: String,
    pub gpu: bool,
    pub threads: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub text: String,
    /// The spoken language's code, when known.
    pub from: Option<String>,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    /// The model is loaded.
    Ready {
        gpu: bool,
    },
    Done {
        id: u64,
        text: String,
    },
    Failed {
        id: Option<u64>,
        message: String,
    },
}

/// A translation model the app can download (GGUF).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalModel {
    pub id: &'static str,
    pub name: &'static str,
    /// `hy` (Tencent Hy-MT) or `gemma` (Google TranslateGemma).
    pub family: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub size_mb: u32,
}

/// Translation models, fastest first: Hy-MT2 (Tencent, Apache-2.0, 33 langs), TranslateGemma (Gemma terms, 55 langs).
pub const MODELS: &[LocalModel] = &[
    LocalModel {
        id: "hy-mt2-1.8b",
        name: "Hy-MT2 1.8B",
        family: "hy",
        file: "Hy-MT2-1.8B-Q4_K_M.gguf",
        url: "https://huggingface.co/tencent/Hy-MT2-1.8B-GGUF/resolve/main/Hy-MT2-1.8B-Q4_K_M.gguf",
        size_mb: 1081,
    },
    LocalModel {
        id: "translategemma-4b",
        name: "TranslateGemma 4B",
        family: "gemma",
        file: "translategemma-4b-it-Q4_K_M.gguf",
        url: "https://huggingface.co/42ailab/TranslateGemma-4B-GGUF/resolve/main/translategemma-4b-it-Q4_K_M.gguf",
        size_mb: 2375,
    },
    LocalModel {
        id: "hy-mt2-7b",
        name: "Hy-MT2 7B",
        family: "hy",
        file: "Hy-MT2-7B-Q4_K_M.gguf",
        url: "https://huggingface.co/tencent/Hy-MT2-7B-GGUF/resolve/main/Hy-MT2-7B-Q4_K_M.gguf",
        size_mb: 4411,
    },
];

pub fn model(id: &str) -> Option<&'static LocalModel> {
    MODELS.iter().find(|m| m.id == id)
}

/// The language's English name (how the models are asked).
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

/// The user turn asking a model of `family` for the translation, in the wording it was trained on.
pub fn prompt(family: &str, text: &str, from: Option<&str>, to: &str) -> String {
    let target = english_name(to);
    match family {
        "gemma" => {
            let (source, code) = match from {
                Some(f) => (english_name(f), f),
                None => ("source language", "auto"),
            };
            format!(
                "You are a professional {source} ({code}) to {target} ({to}) translator. Your goal is to accurately \
                 convey the meaning and nuances of the original {source} text while adhering to {target} grammar, \
                 vocabulary, and cultural sensitivities. Produce only the {target} translation, without any \
                 additional explanations or commentary. Please translate the following {source} text into \
                 {target}:\n\n\n{text}"
            )
        }
        _ => format!("Translate the following segment into {target}, without additional explanation.\n\n{text}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_follow_the_models() {
        assert!(prompt("hy", "Merhaba", Some("tr"), "en").starts_with("Translate the following segment into English"));
        let gemma = prompt("gemma", "Merhaba", Some("tr"), "en");
        assert!(gemma.contains("Turkish (tr) to English (en)") && gemma.ends_with("English:\n\n\nMerhaba"));
    }

    #[test]
    fn replies_are_tagged() {
        let line = serde_json::to_string(&Reply::Done {
            id: 3,
            text: "Hi".into(),
        })
        .unwrap();
        assert_eq!(line, r#"{"type":"done","id":3,"text":"Hi"}"#);
    }
}
