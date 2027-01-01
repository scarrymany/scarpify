use std::error::Error as StdError;

use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Http(reqwest::Error),
    #[error("YouTube Music: {0}")]
    Youtube(#[from] rustypipe::error::Error),
    #[error("invalid response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("library: {0}")]
    Library(#[from] rusqlite::Error),
    #[error("audio output: {0}")]
    Output(String),
    #[error("cannot decode stream: {0}")]
    Decode(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("unsupported link")]
    UnsupportedLink,
    #[error("too many requests, try again later")]
    Throttled,
    /// Another track was started before this one finished loading.
    #[error("cancelled")]
    Cancelled,
}

/// Request URLs carry signatures and client ids that only clutter user-facing messages.
impl From<reqwest::Error> for Error {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(err.without_url())
    }
}

/// Tauri commands return errors to the UI as plain messages.
///
/// reqwest's own text is only "error sending request". The cause (DNS, certificate,
/// connection reset) lives on `source()` and has to be appended or the phone cannot
/// tell a resolver failure from a TLS failure.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.public_message())
    }
}

impl Error {
    pub fn public_message(&self) -> String {
        match self {
            Self::Http(err) => explain_http(err),
            other => other.to_string(),
        }
    }
}

fn explain_http(err: &reqwest::Error) -> String {
    let mut message = format!("network error: {err}");
    let mut source = StdError::source(err);
    let mut seen = 0;
    while let Some(next) = source {
        if seen == 4 {
            break;
        }
        let text = next.to_string();
        if !text.is_empty() && !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        source = StdError::source(next);
        seen += 1;
    }
    message
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_connection_keeps_its_cause() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let message = runtime.block_on(async {
            let client = reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(2))
                .build()
                .unwrap();
            let err = client.get("http://127.0.0.1:1/").send().await.unwrap_err();
            Error::from(err).public_message()
        });
        assert!(message.starts_with("network error: error sending request"));
        assert!(message.len() > "network error: error sending request".len(), "{message}");
    }
}
