//! Clipboard sync with the remote desktop: text, images and files.
//!
//! Contents go through arboard (all OSes); the platform backend reports when
//! something new is copied and puts pasted files on the clipboard.
//!
//! Remote -> browser: text is polled every 500 ms (cheap). Images are
//! expensive to read (the owner converts to PNG and we decode it), so they are
//! read only when something new is copied (`Desktop::watch_clipboard`). When a
//! copy offers both text and an image (e.g. cells from a spreadsheet), text
//! wins. Files copied on the remote (a file list on the clipboard) are offered
//! to the browser for download; see `files.rs`.
//!
//! Browser -> remote: set the selection; arboard keeps serving it in the
//! background for as long as the `Clipboard` lives.
//!
//! The last thing copied on the remote is kept, so a browser that takes control
//! or reconnects just after can still get it (`ClipCmd::Resend`).

use anyhow::{bail, Result};
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::platform::Desktop;

/// Longest text sent either way.
pub const MAX_CLIP_BYTES: usize = 1 << 20;
/// Largest image (encoded PNG) sent either way. Bigger ones would hog the
/// connection for many seconds on a slow link.
pub const MAX_IMAGE_BYTES: usize = 10 << 20;
/// Largest image accepted, in pixels (8K x 8K).
const MAX_IMAGE_PIXELS: usize = 8192 * 8192;
/// A change event this soon after we wrote or sent the same content is about
/// that, not someone copying it again. Covers the slowest watcher (polls every
/// 250 ms) and programs that take the clipboard several times for one copy.
const ECHO: Duration = Duration::from_secs(1);

/// RGBA pixels, row-major, 4 bytes per pixel.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub enum ClipCmd {
    /// Text from the browser. The sender, if any, is signalled once the text
    /// is in the clipboard, so a paste keystroke that follows can't race
    /// ahead of it.
    Set(String, Option<Sender<()>>),
    /// An image from the browser; signalled like `Set`.
    SetImage(Image, Option<Sender<()>>),
    /// Files pasted from the browser (already on disk); signalled like `Set`.
    SetFiles(Vec<PathBuf>, Option<Sender<()>>),
    /// The CLIPBOARD owner changed (someone copied).
    Changed,
    /// Send the last remote copy again if it was made within this long.
    Resend(Duration),
}

/// New remote clipboard content.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipData {
    Text(String),
    /// PNG-encoded image.
    Png(Arc<Vec<u8>>),
    /// Files copied on the remote.
    Files(Vec<PathBuf>),
    /// Something too large to send was copied.
    TooLarge,
}

/// `on_change` is called with new remote clipboard content.
pub fn spawn(desktop: Arc<dyn Desktop>, on_change: impl Fn(ClipData) + Send + 'static) -> Sender<ClipCmd> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn({
            let desktop = desktop.clone();
            move || run(rx, &*desktop, on_change)
        })
        .expect("spawn clipboard thread");
    let watch_tx = tx.clone();
    std::thread::Builder::new()
        .name("clipboard-watch".into())
        .spawn(move || {
            let result = desktop.watch_clipboard(&mut || {
                let _ = watch_tx.send(ClipCmd::Changed);
            });
            if let Err(e) = result {
                tracing::warn!("clipboard change events unavailable (images and files won't sync to the browser): {e:#}");
            }
        })
        .expect("spawn clipboard watch thread");
    tx
}

fn run(rx: Receiver<ClipCmd>, desktop: &dyn Desktop, on_change: impl Fn(ClipData)) {
    let cb = match arboard::Clipboard::new() {
        Ok(cb) => cb,
        Err(e) => {
            tracing::warn!("clipboard unavailable: {e}");
            return;
        }
    };
    let mut sync = Sync::new(cb, |paths: &[PathBuf]| desktop.set_clipboard_files(paths), on_change);
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(cmd) => sync.handle(cmd),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                sync.check_text(false);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// The system clipboard (a trait so tests need no desktop).
trait Board {
    fn text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str) -> Result<()>;
    fn image(&mut self) -> Option<Image>;
    fn set_image(&mut self, img: Image) -> Result<()>;
    fn files(&mut self) -> Option<Vec<PathBuf>>;
}

impl Board for arboard::Clipboard {
    fn text(&mut self) -> Option<String> {
        self.get_text().ok()
    }
    fn set_text(&mut self, text: &str) -> Result<()> {
        Ok(arboard::Clipboard::set_text(self, text)?)
    }
    fn image(&mut self) -> Option<Image> {
        let img = self.get_image().ok()?;
        Some(Image { width: img.width, height: img.height, rgba: img.bytes.into_owned() })
    }
    fn set_image(&mut self, img: Image) -> Result<()> {
        let data = arboard::ImageData { width: img.width, height: img.height, bytes: Cow::Owned(img.rgba) };
        Ok(arboard::Clipboard::set_image(self, data)?)
    }
    fn files(&mut self) -> Option<Vec<PathBuf>> {
        self.get().file_list().ok()
    }
}

struct Sync<B, S, F> {
    cb: B,
    set_files: S,
    on_change: F,
    /// What the clipboard last held and when we wrote or sent it, so we don't
    /// echo our own writes back and polling doesn't resend unchanged content.
    /// It may hold something else by now: when the program that copied exits,
    /// its content usually goes with it. None = "not text" / "not an image".
    last_text: Option<String>,
    text_at: Option<Instant>,
    last_image: Option<u64>,
    image_at: Option<Instant>,
    last_files: Option<u64>,
    /// The last remote copy, unless something newer came from a browser.
    latest: Option<(ClipData, Instant)>,
}

fn recent(at: Option<Instant>) -> bool {
    at.is_some_and(|t| t.elapsed() < ECHO)
}

impl<B: Board, S: Fn(&[PathBuf]) -> Result<()>, F: Fn(ClipData)> Sync<B, S, F> {
    fn new(mut cb: B, set_files: S, on_change: F) -> Self {
        let last_text = cb.text();
        Self { cb, set_files, on_change, last_text, text_at: None, last_image: None, image_at: None, last_files: None, latest: None }
    }

    fn handle(&mut self, cmd: ClipCmd) {
        match cmd {
            ClipCmd::Set(text, done) => {
                if text.len() <= MAX_CLIP_BYTES {
                    self.put_text(text);
                }
                signal(done);
            }
            ClipCmd::SetImage(img, done) => {
                self.put_image(img);
                signal(done);
            }
            ClipCmd::SetFiles(paths, done) => {
                if let Err(e) = (self.set_files)(&paths) {
                    tracing::warn!("set clipboard files: {e:#}");
                }
                // Don't offer the browser's own files back to it.
                self.last_files = Some(hash_paths(&paths));
                self.last_text = None;
                self.latest = None;
                signal(done);
            }
            ClipCmd::Changed => {
                self.check_files();
                if !self.check_text(true) && !self.check_image() {
                    self.latest = None; // something we can't send
                }
            }
            ClipCmd::Resend(within) => {
                if let Some((data, _)) = self.latest.as_ref().filter(|(_, at)| at.elapsed() <= within) {
                    (self.on_change)(data.clone());
                }
            }
        }
    }

    /// Text from the browser. Left alone if the clipboard really holds it
    /// already (it may have formatting too, which writing plain text loses).
    fn put_text(&mut self, text: String) {
        if self.last_text.as_deref() == Some(text.as_str()) && self.cb.text().as_deref() == Some(text.as_str()) {
            return;
        }
        if let Err(e) = self.cb.set_text(&text) {
            tracing::warn!("set clipboard: {e:#}");
            return;
        }
        self.last_text = Some(text);
        self.text_at = Some(Instant::now());
        self.last_image = None;
        self.latest = None;
    }

    /// An image from the browser; see `put_text`.
    fn put_image(&mut self, img: Image) {
        let hash = hash_rgba(&img.rgba);
        if self.last_image == Some(hash) && self.cb.image().is_some_and(|now| hash_rgba(&now.rgba) == hash) {
            return;
        }
        if let Err(e) = self.cb.set_image(img) {
            tracing::warn!("set clipboard image: {e:#}");
            return;
        }
        self.last_image = Some(hash);
        self.image_at = Some(Instant::now());
        self.last_text = None;
        self.latest = None;
    }

    fn send(&mut self, data: ClipData) {
        self.latest = Some((data.clone(), Instant::now()));
        (self.on_change)(data);
    }

    /// Push new text; returns whether the clipboard currently holds text.
    /// `copied`: something was just copied, so the same text again counts too
    /// (the local clipboard may have moved on since).
    fn check_text(&mut self, copied: bool) -> bool {
        let text = match self.cb.text() {
            Some(text) if !text.is_empty() => text,
            _ => return false,
        };
        let same = self.last_text.as_deref() == Some(text.as_str());
        if !same || (copied && !recent(self.text_at)) {
            self.last_text = Some(text.clone());
            self.text_at = Some(Instant::now());
            if text.len() <= MAX_CLIP_BYTES {
                self.send(ClipData::Text(text));
            } else {
                tracing::info!("clipboard text too large to send ({} KB)", text.len() / 1024);
                self.send(ClipData::TooLarge);
            }
        }
        true
    }

    /// Push a newly copied image; returns whether the clipboard holds one.
    fn check_image(&mut self) -> bool {
        let echo = recent(self.image_at); // before reading it, which can take a while
        let Some(img) = self.cb.image() else { return false };
        let hash = hash_rgba(&img.rgba);
        if self.last_image == Some(hash) && echo {
            return true;
        }
        self.last_image = Some(hash);
        self.last_text = None; // so copying the earlier text again is sent again
        match encode_png(img.width, img.height, &img.rgba) {
            Ok(png) if png.len() <= MAX_IMAGE_BYTES => self.send(ClipData::Png(Arc::new(png))),
            Ok(png) => {
                tracing::info!("clipboard image too large to send ({} KB)", png.len() / 1024);
                self.send(ClipData::TooLarge);
            }
            Err(e) => tracing::warn!("encode clipboard image: {e:#}"),
        }
        self.image_at = Some(Instant::now());
        true
    }

    /// Offer newly copied files. File managers also put the paths on the
    /// clipboard as text, which still syncs as text.
    fn check_files(&mut self) {
        match self.cb.files() {
            Some(paths) if !paths.is_empty() => {
                let hash = hash_paths(&paths);
                if self.last_files != Some(hash) {
                    self.last_files = Some(hash);
                    (self.on_change)(ClipData::Files(paths));
                }
            }
            // Copying something else makes copying the same files again count.
            _ => self.last_files = None,
        }
    }
}

fn signal(done: Option<Sender<()>>) {
    if let Some(done) = done {
        let _ = done.send(());
    }
}

fn hash_paths(paths: &[PathBuf]) -> u64 {
    let mut h = DefaultHasher::new();
    paths.hash(&mut h);
    h.finish()
}

fn hash_rgba(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

pub fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width as u32, height as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Default); // smaller beats faster on slow links
    enc.write_header()?.write_image_data(rgba)?;
    Ok(out)
}

/// Decode a PNG (any color type / bit depth) to RGBA.
pub fn decode_png(bytes: &[u8]) -> Result<Image> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info()?;
    let (w, h) = (reader.info().width as usize, reader.info().height as usize);
    if w == 0 || h == 0 || w * h > MAX_IMAGE_PIXELS {
        bail!("image size {w}x{h} out of range");
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf)?;
    let px = &buf[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => bail!("unexpanded palette image"),
    };
    Ok(Image { width: w, height: h, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn png_roundtrip() {
        let (w, h) = (3, 2);
        let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 256) as u8).collect();
        let png = encode_png(w, h, &rgba).unwrap();
        let img = decode_png(&png).unwrap();
        assert_eq!((img.width, img.height), (w, h));
        assert_eq!(img.rgba, rgba);
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<Held>>);
    #[derive(Default)]
    struct Held {
        text: Option<String>,
        image: Option<Vec<u8>>, // one row of pixels
        writes: usize,
    }
    impl Fake {
        /// A program on the remote copies text (None: it exits, and its copy goes).
        fn hold(&self, text: Option<&str>) {
            let mut h = self.0.borrow_mut();
            (h.text, h.image) = (text.map(str::to_string), None);
        }
        fn text(&self) -> Option<String> {
            self.0.borrow().text.clone()
        }
    }
    impl Board for Fake {
        fn text(&mut self) -> Option<String> {
            Fake::text(self)
        }
        fn set_text(&mut self, text: &str) -> Result<()> {
            self.hold(Some(text));
            self.0.borrow_mut().writes += 1;
            Ok(())
        }
        fn image(&mut self) -> Option<Image> {
            self.0.borrow().image.clone().map(|rgba| Image { width: rgba.len() / 4, height: 1, rgba })
        }
        fn set_image(&mut self, img: Image) -> Result<()> {
            let mut h = self.0.borrow_mut();
            (h.text, h.image) = (None, Some(img.rgba));
            h.writes += 1;
            Ok(())
        }
        fn files(&mut self) -> Option<Vec<PathBuf>> {
            None
        }
    }

    type Sent = Rc<RefCell<Vec<ClipData>>>;
    fn sync() -> (Sync<Fake, impl Fn(&[PathBuf]) -> Result<()>, impl Fn(ClipData)>, Fake, Sent) {
        let (board, sent) = (Fake::default(), Sent::default());
        let out = sent.clone();
        (Sync::new(board.clone(), |_: &[PathBuf]| Ok(()), move |d| out.borrow_mut().push(d)), board, sent)
    }
    fn text(s: &str) -> ClipData {
        ClipData::Text(s.into())
    }
    /// Long enough ago that a change event isn't an echo.
    fn earlier() -> Option<Instant> {
        Instant::now().checked_sub(ECHO * 2)
    }

    #[test]
    fn pastes_again_what_the_remote_lost() {
        let (mut s, board, _) = sync();
        board.hold(Some("X"));
        s.handle(ClipCmd::Changed);
        s.handle(ClipCmd::Set("X".into(), None));
        assert_eq!(board.0.borrow().writes, 0, "already there, maybe with formatting");
        board.hold(None); // the program that copied it exits
        s.handle(ClipCmd::Set("X".into(), None));
        assert_eq!(board.text().as_deref(), Some("X"));

        let px = || Image { width: 1, height: 1, rgba: vec![1, 2, 3, 255] };
        s.handle(ClipCmd::SetImage(px(), None));
        board.hold(None);
        s.handle(ClipCmd::SetImage(px(), None));
        assert!(board.0.borrow().image.is_some());
    }

    #[test]
    fn same_text_copied_again_is_sent_again() {
        let (mut s, board, sent) = sync();
        board.hold(Some("X"));
        s.handle(ClipCmd::Changed);
        s.handle(ClipCmd::Changed); // the same copy, reported twice
        s.check_text(false);
        assert_eq!(sent.take(), vec![text("X")]);
        s.text_at = earlier();
        s.check_text(false); // polling isn't a copy
        assert!(sent.take().is_empty());
        s.handle(ClipCmd::Changed);
        assert_eq!(sent.take(), vec![text("X")]);
    }

    #[test]
    fn own_writes_are_not_echoed() {
        let (mut s, _, sent) = sync();
        s.handle(ClipCmd::Set("Y".into(), None));
        s.handle(ClipCmd::Changed);
        s.handle(ClipCmd::SetImage(Image { width: 1, height: 1, rgba: vec![9; 4] }, None));
        s.handle(ClipCmd::Changed);
        assert!(sent.take().is_empty());
    }

    #[test]
    fn resends_only_a_recent_remote_copy() {
        let (mut s, board, sent) = sync();
        let minute = Duration::from_secs(60);
        s.handle(ClipCmd::Resend(minute));
        assert!(sent.take().is_empty());
        board.hold(Some("X"));
        s.handle(ClipCmd::Changed);
        s.handle(ClipCmd::Resend(minute));
        assert_eq!(sent.take(), vec![text("X"), text("X")]);
        s.handle(ClipCmd::Resend(Duration::ZERO));
        assert!(sent.take().is_empty());
        // A browser's paste is newer than the remote copy.
        s.handle(ClipCmd::Set("Y".into(), None));
        s.handle(ClipCmd::Resend(minute));
        assert!(sent.take().is_empty());
    }

    #[test]
    fn too_large_text_is_reported_once() {
        let (mut s, board, sent) = sync();
        board.hold(Some(&"x".repeat(MAX_CLIP_BYTES + 1)));
        s.handle(ClipCmd::Changed);
        s.check_text(false);
        assert_eq!(sent.take(), vec![ClipData::TooLarge]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_png(b"not a png").is_err());
    }
}
