//! What the engine has to say for later debugging: its own warnings, crashes, and how each request
//! to the AI went. The window writes it to the debug log. Never keys, addresses with parameters,
//! answers or typed text.

use std::{
    error::Error,
    io::{self, Write},
    sync::{Mutex, Once},
    time::Instant,
};

use tracing_subscriber::{
    EnvFilter, Layer, filter::filter_fn, fmt::MakeWriter, layer::SubscriberExt,
    util::SubscriberInitExt,
};

use crate::report::Reports;

static NOTES: Reports = Reports::new();
/// Shown to the person as well: the connection to the AI has trouble.
static NETWORK: Reports = Reports::new();
/// Since when the AI service has not answered.
static AWAY: Mutex<Option<Instant>> = Mutex::new(None);
/// How the line begins that says the trouble is over.
pub const BACK: &str = "The AI service answers again";

pub fn note(text: impl Into<String>) {
    NOTES.push(text.into());
}

pub async fn next() -> String {
    NOTES.next().await
}

/// What is left when a run is over. Trouble with the connection is not carried into the next run.
pub fn rest() -> Vec<String> {
    away().take();
    std::iter::from_fn(|| NOTES.take().or_else(|| NETWORK.take())).collect()
}

fn away() -> std::sync::MutexGuard<'static, Option<Instant>> {
    AWAY.lock().unwrap_or_else(|p| p.into_inner())
}

pub(crate) fn network(text: String) {
    away().get_or_insert_with(Instant::now);
    NETWORK.push(text);
}

/// The service answered. Said only when there was trouble before.
pub(crate) fn answered() {
    if let Some(since) = away().take() {
        NETWORK.push(format!("{BACK} after {} s.", since.elapsed().as_secs()));
    }
}

pub async fn next_network() -> String {
    NETWORK.next().await
}

/// Why a request failed, with everything the system said about it but the address.
pub(crate) fn failure(error: reqwest::Error) -> String {
    let error = error.without_url();
    let kind = if error.is_timeout() {
        "too slow"
    } else if error.is_connect() {
        "no connection"
    } else if error.is_body() || error.is_decode() {
        "answer cut off"
    } else {
        "connection lost"
    };
    let mut text = format!("{kind}: {error}");
    let mut source = error.source();
    while let Some(next) = source {
        text.push_str(&format!(" < {next}"));
        source = next.source();
    }
    text
}

#[derive(Clone, Copy)]
struct Lines;

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(bytes);
        if !text.trim().is_empty() {
            note(text.trim());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Lines {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        *self
    }
}

/// Keeps the engine's warnings and the place of a crash. For the program that hosts the engine.
pub fn keep_warnings() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let ours = filter_fn(|meta| meta.target().starts_with("desk"));
        let lines = tracing_subscriber::fmt::layer()
            .with_writer(Lines)
            .with_ansi(false)
            .without_time()
            .with_filter(ours);
        let _ = tracing_subscriber::registry()
            .with(EnvFilter::new("warn"))
            .with(lines)
            .try_init();
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            note(format!("CRASH {info}").replace('\n', " "));
            before(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_request_tells_why_but_not_where() {
        let error = reqwest::Client::new()
            .get("http://127.0.0.1:1/secret?key=private")
            .send()
            .await
            .unwrap_err();
        let text = failure(error);
        assert!(text.starts_with("no connection: "), "{text}");
        assert!(
            !text.contains("private") && !text.contains("secret"),
            "{text}"
        );
        assert!(text.contains(" < "), "the system's own reason: {text}");
    }
}
