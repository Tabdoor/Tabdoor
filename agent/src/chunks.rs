//! Clipboard content in pieces. A data channel message may hold 64 KB unless
//! the two sides agree on more (RFC 8841), and webrtcbin's offer says nothing
//! about it: larger ones are refused by the sender, here and in the browser.
//!
//! Text that fits goes as it is, `{"t":"clip","text"}`. Longer text goes as
//! UTF-8 in `{"t":"cliptext","id","n","of","d"}` messages (`d`: base64), like
//! images (`clipimg`), to a side that said it takes them: the agent with
//! `"cliptext":true` in its `caps`, the browser by answering with its own.

use base64::Engine;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

/// Largest message sent in one piece, in bytes.
const MAX_MESSAGE: usize = 64 * 1024;
/// Raw bytes per chunk.
const CHUNK: usize = 12 * 1024;

/// The messages that carry `text` to a browser. `chunked`: it takes chunks;
/// one that doesn't is told that long text is too large.
pub fn text_messages(text: &str, chunked: bool) -> Vec<String> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let plain = json!({ "t": "clip", "text": text }).to_string();
    if plain.len() <= MAX_MESSAGE {
        return vec![plain];
    }
    if !chunked {
        tracing::info!("the browser's page is too old for long clipboard text ({} KB)", text.len() / 1024);
        return vec![json!({ "t": "clip-big" }).to_string()];
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let of = text.len().div_ceil(CHUNK);
    let encode = |chunk| base64::engine::general_purpose::STANDARD.encode(chunk);
    let message = |(n, chunk)| json!({ "t": "cliptext", "id": id, "n": n, "of": of, "d": encode(chunk) }).to_string();
    text.as_bytes().chunks(CHUNK).enumerate().map(message).collect()
}

/// Puts chunks from the browser back together.
pub struct Assembly {
    max: usize,
    id: Option<u64>,
    next: u64,
    bytes: Vec<u8>,
}

impl Assembly {
    /// For content of at most `max` bytes.
    pub fn new(max: usize) -> Self {
        Self { max, id: None, next: 0, bytes: Vec::new() }
    }

    /// Add a chunk; returns the whole content after the last one.
    pub fn add(&mut self, v: &Value) -> Option<Vec<u8>> {
        let (id, n, of) = (v.get("id")?.as_u64()?, v.get("n")?.as_u64()?, v.get("of")?.as_u64()?);
        if n == 0 {
            *self = Self { id: Some(id), ..Self::new(self.max) };
        }
        if self.id != Some(id) || n != self.next {
            *self = Self::new(self.max); // out of sequence: drop it
            return None;
        }
        let chunk = base64::engine::general_purpose::STANDARD.decode(v.get("d")?.as_str()?).ok()?;
        if self.bytes.len() + chunk.len() > self.max {
            *self = Self::new(self.max);
            return None;
        }
        self.bytes.extend_from_slice(&chunk);
        self.next += 1;
        (self.next == of).then(|| std::mem::take(&mut self.bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: usize = 1 << 20;

    fn kinds(messages: &[String]) -> Vec<String> {
        let mut kinds: Vec<_> = messages.iter().map(|m| serde_json::from_str::<Value>(m).unwrap()["t"].as_str().unwrap().to_string()).collect();
        kinds.dedup();
        kinds
    }

    fn assemble(max: usize, messages: &[String]) -> Option<Vec<u8>> {
        let mut a = Assembly::new(max);
        messages.iter().filter_map(|m| a.add(&serde_json::from_str(m).unwrap())).last()
    }

    /// `size` bytes of text whose characters straddle the chunks' edges.
    fn mixed(size: usize) -> String {
        let mut s = "中文 \"é\" 😀\n".repeat(size / 20);
        s.truncate(s.floor_char_boundary(size));
        let rest = size - s.len();
        s + &"x".repeat(rest)
    }

    #[test]
    fn long_text_survives_chunks() {
        for text in [mixed(MB), "a".repeat(MB), mixed(100_000)] {
            let sent = text_messages(&text, true);
            assert_eq!(kinds(&sent), ["cliptext"]);
            assert!(sent.iter().all(|m| m.len() <= MAX_MESSAGE));
            assert!(assemble(MB, &sent) == Some(text.into_bytes()));
        }
    }

    #[test]
    fn short_text_stays_one_message() {
        let around = r#"{"t":"clip","text":""}"#.len();
        for chunked in [true, false] {
            assert_eq!(text_messages("hi", chunked), [r#"{"t":"clip","text":"hi"}"#]);
            assert_eq!(kinds(&text_messages(&"a".repeat(MAX_MESSAGE - around), chunked)), ["clip"]);
        }
        // What counts is the message, where a line break takes two bytes.
        assert_eq!(kinds(&text_messages(&"\n".repeat(40_000), true)), ["cliptext"]);
    }

    #[test]
    fn an_old_page_hears_that_it_is_too_large() {
        assert_eq!(text_messages(&"a".repeat(MAX_MESSAGE), false), [r#"{"t":"clip-big"}"#]);
    }

    #[test]
    fn broken_or_oversized_sequences_are_dropped() {
        let text = "a".repeat(100_000);
        let sent = text_messages(&text, true);
        assert_eq!(assemble(text.len() - 1, &sent), None);
        let mut gap = sent.clone();
        gap.remove(3);
        assert_eq!(assemble(MB, &gap), None);
        // A new one starts over after an unfinished one.
        let again = [&sent[..3], &text_messages(&text, true)[..]].concat();
        assert!(assemble(MB, &again) == Some(text.into_bytes()));
    }
}
