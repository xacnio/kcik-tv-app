use std::fmt;

/// A failure worth telling the user about: a fixed English message, and a detail kept as is.
#[derive(Debug)]
pub struct HlsError {
    pub message: String,
    pub detail: String,
    pub source: Option<anyhow::Error>,
}

impl HlsError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), detail: String::new(), source: None }
    }

    pub fn with_detail(message: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { message: message.into(), detail: detail.into(), source: None }
    }

    pub fn caused_by(mut self, source: impl Into<anyhow::Error>) -> Self {
        self.source = Some(source.into());
        self
    }

    pub fn spelled(&self) -> String {
        if self.detail.is_empty() { self.message.clone() } else { format!("{}: {}", self.message, self.detail) }
    }
}

impl fmt::Display for HlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.spelled())
    }
}

impl std::error::Error for HlsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_ref().map(|e| e.as_ref() as &(dyn std::error::Error + 'static))
    }
}
