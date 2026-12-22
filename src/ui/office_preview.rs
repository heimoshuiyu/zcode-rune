//! Native Office preview (.docx / .pptx / .xlsx) backed by a local
//! `zcode-office-engine` / `opencode-office-engine` stdio sidecar.
//!
//! Purely local: the sidecar is discovered from `ZCODE_OFFICE_ENGINE_BIN`, the
//! executable directory (plus macOS `../Resources` / Windows `%LOCALAPPDATA%`), or
//! `~/.local/bin` — never downloaded and never resolved through `PATH`. The
//! protocol is the binary-framed `office-protocol` v1 stream:
//! `[json_len: u32 LE][bin_len: u32 LE][json UTF-8][bin]`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use rune::{Align, Color, Cursor, El, Icon, Pixels, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Kit, Loader};
use serde_json::{Value, json};

use crate::bridge::BridgeMode;
use crate::i18n::Locale;
use crate::icons;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

const PROTOCOL_VERSION: u32 = 1;
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;
const MAX_BIN_BYTES: usize = 64 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OPEN_DOCS: usize = 2;
const MAX_PIXELS_CACHE: usize = 4;
const ZOOM_STEPS: [u16; 5] = [75, 100, 125, 150, 200];
const DEFAULT_ZOOM_IDX: usize = 1;
// 适配右侧预览面板实际宽度（约 560–620 px），避免 960 px 被 SurfaceFit::Contain 过度缩小导致表格字号偏小。
const DEFAULT_VIEW_W: f64 = 580.0;
const DEFAULT_VIEW_H: f64 = 660.0;
const PAN_STEP: f64 = 120.0;
const MAX_RENDER_EDGE: f64 = 2400.0;
const MAX_RENDER_PIXELS: f64 = 8_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OfficeKind {
    Document,
    Spreadsheet,
    Presentation,
}

impl OfficeKind {
    fn from_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".docx") {
            Some(OfficeKind::Document)
        } else if lower.ends_with(".xlsx") {
            Some(OfficeKind::Spreadsheet)
        } else if lower.ends_with(".pptx") {
            Some(OfficeKind::Presentation)
        } else {
            None
        }
    }

    fn protocol_kind(self) -> &'static str {
        match self {
            OfficeKind::Document => "document",
            OfficeKind::Spreadsheet => "spreadsheet",
            OfficeKind::Presentation => "presentation",
        }
    }
}

/// Recognize modern OOXML Office files (`.docx`, `.xlsx`, `.pptx`), case-insensitively.
pub fn is_office_path(path: &str) -> bool {
    OfficeKind::from_path(path).is_some()
}

fn kind_label(kind: OfficeKind) -> &'static str {
    match kind {
        OfficeKind::Document => "DOCX",
        OfficeKind::Spreadsheet => "XLSX",
        OfficeKind::Presentation => "PPTX",
    }
}

fn kind_glyph(kind: OfficeKind) -> &'static Icon {
    match kind {
        OfficeKind::Spreadsheet => &icons::TABLE,
        OfficeKind::Document | OfficeKind::Presentation => &icons::FILE_TEXT,
    }
}

// ── Frame codec ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
struct Frame {
    json: String,
    bin: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FrameError {
    JsonTooLarge(usize),
    BinTooLarge(usize),
    Truncated,
    InvalidUtf8,
    Io(String),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::JsonTooLarge(len) => {
                write!(f, "office frame JSON payload too large ({len} bytes)")
            }
            FrameError::BinTooLarge(len) => {
                write!(f, "office frame binary payload too large ({len} bytes)")
            }
            FrameError::Truncated => write!(f, "truncated office frame"),
            FrameError::InvalidUtf8 => write!(f, "office frame JSON is not valid UTF-8"),
            FrameError::Io(message) => write!(f, "office frame read error: {message}"),
        }
    }
}

fn validate_lengths(json_len: usize, bin_len: usize) -> Result<(), FrameError> {
    if json_len > MAX_JSON_BYTES {
        return Err(FrameError::JsonTooLarge(json_len));
    }
    if bin_len > MAX_BIN_BYTES {
        return Err(FrameError::BinTooLarge(bin_len));
    }
    Ok(())
}

fn parse_header(header: &[u8; 8]) -> Result<(usize, usize), FrameError> {
    let json_len = u32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize;
    let bin_len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    validate_lengths(json_len, bin_len)?;
    Ok((json_len, bin_len))
}

fn encode_frame(json: &str, bin: &[u8]) -> Result<Vec<u8>, FrameError> {
    let json_bytes = json.as_bytes();
    validate_lengths(json_bytes.len(), bin.len())?;
    let mut out = Vec::with_capacity(8 + json_bytes.len() + bin.len());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(json_bytes);
    out.extend_from_slice(bin);
    Ok(out)
}

fn map_read_error(err: io::Error) -> FrameError {
    if err.kind() == io::ErrorKind::UnexpectedEof {
        FrameError::Truncated
    } else {
        FrameError::Io(err.to_string())
    }
}

fn read_frame(reader: &mut impl Read) -> Result<Option<Frame>, FrameError> {
    let mut header = [0u8; 8];
    let mut filled = 0usize;
    while filled < header.len() {
        match reader.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => return Err(FrameError::Truncated),
            Ok(read) => filled += read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(FrameError::Io(err.to_string())),
        }
    }
    let (json_len, bin_len) = parse_header(&header)?;
    let mut json_bytes = vec![0u8; json_len];
    if json_len > 0 {
        reader.read_exact(&mut json_bytes).map_err(map_read_error)?;
    }
    let json = String::from_utf8(json_bytes).map_err(|_| FrameError::InvalidUtf8)?;
    let mut bin = vec![0u8; bin_len];
    if bin_len > 0 {
        reader.read_exact(&mut bin).map_err(map_read_error)?;
    }
    Ok(Some(Frame { json, bin }))
}

#[cfg(test)]
fn decode_frame(bytes: &[u8]) -> Result<Frame, FrameError> {
    if bytes.len() < 8 {
        return Err(FrameError::Truncated);
    }
    let mut header = [0u8; 8];
    header.copy_from_slice(&bytes[..8]);
    let (json_len, bin_len) = parse_header(&header)?;
    let expected = 8usize
        .checked_add(json_len)
        .and_then(|len| len.checked_add(bin_len))
        .ok_or(FrameError::Truncated)?;
    if bytes.len() != expected {
        return Err(FrameError::Truncated);
    }
    let json = std::str::from_utf8(&bytes[8..8 + json_len])
        .map_err(|_| FrameError::InvalidUtf8)?
        .to_string();
    let bin = bytes[8 + json_len..].to_vec();
    Ok(Frame { json, bin })
}

// ── Local sidecar locator ───────────────────────────────────────────────────

fn locate_office_engine() -> Result<PathBuf, String> {
    if let Some(raw) = std::env::var_os("ZCODE_OFFICE_ENGINE_BIN") {
        if !raw.is_empty() {
            let path = PathBuf::from(&raw);
            if path.is_file() {
                return Ok(path);
            }
            return Err(format!(
                "ZCODE_OFFICE_ENGINE_BIN points to a missing path: {}",
                path.display()
            ));
        }
    }
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["zcode-office-engine.exe", "opencode-office-engine.exe"]
    } else {
        &["zcode-office-engine", "opencode-office-engine"]
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.to_path_buf());
            #[cfg(target_os = "macos")]
            {
                dirs.push(dir.join("..").join("Resources"));
            }
            #[cfg(target_os = "linux")]
            {
                dirs.push(dir.join("..").join("lib").join("zcode-rune"));
                dirs.push(dir.join("..").join("share").join("zcode-rune"));
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let trimmed = local_app_data.trim();
            if !trimmed.is_empty() {
                let base = PathBuf::from(trimmed);
                dirs.push(base.join("zcode-rune"));
                dirs.push(base.join("ZCode Rune"));
                dirs.push(base.join("Programs").join("zcode-rune"));
                dirs.push(base.join("Programs").join("ZCode Rune"));
            }
        }
    }
    for home in [std::env::var_os("HOME"), std::env::var_os("USERPROFILE")] {
        if let Some(home) = home {
            if !home.is_empty() {
                dirs.push(PathBuf::from(home).join(".local").join("bin"));
            }
        }
    }
    for dir in &dirs {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(
        "zcode-office-engine / opencode-office-engine was not found locally (checked ZCODE_OFFICE_ENGINE_BIN, executable directory, macOS Resources, LOCALAPPDATA and ~/.local/bin)"
            .to_string(),
    )
}

// ── Shared state between UI and worker ──────────────────────────────────────

#[derive(Clone, Debug)]
struct PageInfo {
    width: f32,
    height: f32,
    hidden: bool,
}

#[derive(Clone, Debug)]
struct DocInfo {
    pages: Vec<PageInfo>,
    sheets: Vec<String>,
    wants_cjk: bool,
}

#[derive(Clone)]
enum DocStatus {
    Loading,
    Ready(DocInfo),
    Failed(String),
}

struct SharedDoc {
    id: u64,
    path: String,
    status: DocStatus,
    last_used: u64,
}

#[derive(Clone)]
struct CachedPixels {
    key: String,
    pixels: Pixels,
}

enum RenderState {
    Ready(Pixels),
    Pending,
    Failed(String),
    Missing,
}

struct OfficeShared {
    docs: Vec<SharedDoc>,
    next_doc_id: u64,
    seq: u64,
    pixels: Vec<CachedPixels>,
    pending: HashSet<String>,
    render_errors: HashMap<String, String>,
}

impl Default for OfficeShared {
    fn default() -> Self {
        Self {
            docs: Vec::new(),
            next_doc_id: 0,
            seq: 0,
            pixels: Vec::new(),
            pending: HashSet::new(),
            render_errors: HashMap::new(),
        }
    }
}

fn lock_shared(shared: &Arc<Mutex<OfficeShared>>) -> MutexGuard<'_, OfficeShared> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl OfficeShared {
    fn ensure_doc(&mut self, path: &str) -> (u64, DocStatus, bool) {
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        if let Some(index) = self.docs.iter().position(|doc| doc.path == path) {
            self.docs[index].last_used = seq;
            let id = self.docs[index].id;
            let status = self.docs[index].status.clone();
            return (id, status, false);
        }
        self.next_doc_id = self.next_doc_id.wrapping_add(1).max(1);
        let id = self.next_doc_id;
        self.docs.push(SharedDoc {
            id,
            path: path.to_string(),
            status: DocStatus::Loading,
            last_used: seq,
        });
        (id, DocStatus::Loading, true)
    }

    fn touch_doc(&mut self, doc_id: u64) {
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        if let Some(doc) = self.docs.iter_mut().find(|doc| doc.id == doc_id) {
            doc.last_used = seq;
        }
    }

    fn cached_pixels(&mut self, key: &str) -> Option<Pixels> {
        let index = self.pixels.iter().position(|cached| cached.key == key)?;
        let cached = self.pixels.remove(index);
        let pixels = cached.pixels.clone();
        self.pixels.insert(0, cached);
        Some(pixels)
    }

    fn render_state(&mut self, key: &str) -> RenderState {
        if let Some(pixels) = self.cached_pixels(key) {
            return RenderState::Ready(pixels);
        }
        if let Some(message) = self.render_errors.get(key) {
            return RenderState::Failed(message.clone());
        }
        if self.pending.contains(key) {
            return RenderState::Pending;
        }
        self.pending.insert(key.to_string());
        RenderState::Missing
    }

    fn store_pixels(&mut self, doc_id: u64, key: String, pixels: Pixels) {
        self.pending.remove(&key);
        self.render_errors.remove(&key);
        if !self.docs.iter().any(|doc| doc.id == doc_id) {
            return;
        }
        if let Some(index) = self.pixels.iter().position(|cached| cached.key == key) {
            self.pixels.remove(index);
        }
        self.pixels.insert(0, CachedPixels { key, pixels });
        while self.pixels.len() > MAX_PIXELS_CACHE {
            self.pixels.pop();
        }
        self.touch_doc(doc_id);
    }

    fn fail_render(&mut self, doc_id: u64, key: String, message: String) {
        self.pending.remove(&key);
        if self.docs.iter().any(|doc| doc.id == doc_id) {
            self.render_errors.insert(key, message);
        }
    }

    fn remove_doc(&mut self, doc_id: u64) {
        self.docs.retain(|doc| doc.id != doc_id);
        let prefix = format!("{doc_id}|");
        self.pixels
            .retain(|cached| !cached.key.starts_with(&prefix));
        self.pending.retain(|key| !key.starts_with(&prefix));
        self.render_errors
            .retain(|key, _| !key.starts_with(&prefix));
    }
}

enum Job {
    Open {
        doc_id: u64,
        path: String,
        kind: OfficeKind,
    },
    RenderPage {
        doc_id: u64,
        path: String,
        kind: OfficeKind,
        page: usize,
        pixel_width: u32,
        pixel_height: u32,
        key: String,
    },
    RenderFrame {
        doc_id: u64,
        path: String,
        kind: OfficeKind,
        sheet_idx: usize,
        viewport: [f64; 4],
        ratio: f64,
        pixel_width: u32,
        pixel_height: u32,
        key: String,
    },
}

impl Job {
    fn doc_id(&self) -> u64 {
        match self {
            Job::Open { doc_id, .. }
            | Job::RenderPage { doc_id, .. }
            | Job::RenderFrame { doc_id, .. } => *doc_id,
        }
    }
}

struct OfficeRuntime {
    tx: Mutex<Sender<Job>>,
    shared: Arc<Mutex<OfficeShared>>,
}

static RUNTIME: OnceLock<OfficeRuntime> = OnceLock::new();
static APP_WAKER: OnceLock<rune::Waker> = OnceLock::new();
static DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Store the app waker; worker threads call it whenever shared preview state changes.
pub fn set_app_waker(waker: rune::Waker) {
    let _ = APP_WAKER.set(waker);
}

/// Returns true once after the background Office worker publishes new metadata or pixels,
/// so `poll()` triggers an immediate redraw even when the app is otherwise at rest.
pub fn take_dirty() -> bool {
    DIRTY.swap(false, std::sync::atomic::Ordering::AcqRel)
}

fn fire_waker() {
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
    if let Some(waker) = APP_WAKER.get() {
        waker();
    }
}

fn ensure_runtime(bin: PathBuf) -> &'static OfficeRuntime {
    RUNTIME.get_or_init(|| {
        let shared = Arc::new(Mutex::new(OfficeShared::default()));
        let (tx, rx) = mpsc::channel::<Job>();
        let worker_shared = shared.clone();
        let _ = thread::Builder::new()
            .name("office-engine-worker".to_string())
            .spawn(move || worker_main(rx, worker_shared, bin));
        OfficeRuntime {
            tx: Mutex::new(tx),
            shared,
        }
    })
}

fn send_job(runtime: &OfficeRuntime, job: Job) -> Result<(), String> {
    let sender = runtime
        .tx
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    sender.send(job).map_err(|err| err.to_string())
}

fn reset_docs_for_path(shared: &Arc<Mutex<OfficeShared>>, path: &str) {
    let mut shared = lock_shared(shared);
    let ids: Vec<u64> = shared
        .docs
        .iter()
        .filter(|doc| doc.path == path)
        .map(|doc| doc.id)
        .collect();
    for id in ids {
        shared.remove_doc(id);
    }
}

// ── Engine process + worker thread ──────────────────────────────────────────

enum ReaderMsg {
    Frame(Frame),
    Eof,
    Error(String),
}

enum OpError {
    Comm(String),
    Timeout(String),
    Failed(String),
}

struct EngineProcess {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<ReaderMsg>,
}

impl EngineProcess {
    fn spawn(bin: &Path) -> Result<Self, String> {
        let mut cmd = Command::new(bin);
        cmd.arg("--stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .map_err(|err| format!("failed to start {}: {err}", bin.display()))?;
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("office engine stdin was not piped".to_string());
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("office engine stdout was not piped".to_string());
        };
        let (tx, rx) = mpsc::channel::<ReaderMsg>();
        let reader = thread::Builder::new()
            .name("office-engine-reader".to_string())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    match read_frame(&mut reader) {
                        Ok(Some(frame)) => {
                            if tx.send(ReaderMsg::Frame(frame)).is_err() {
                                break;
                            }
                        }
                        Ok(None) => {
                            let _ = tx.send(ReaderMsg::Eof);
                            break;
                        }
                        Err(err) => {
                            let _ = tx.send(ReaderMsg::Error(err.to_string()));
                            break;
                        }
                    }
                }
            });
        if let Err(err) = reader {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("failed to start office engine reader: {err}"));
        }
        let mut process = EngineProcess { child, stdin, rx };
        match process.await_hello() {
            Ok(()) => Ok(process),
            Err(err) => {
                process.terminate();
                Err(err)
            }
        }
    }

    fn await_hello(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + HELLO_TIMEOUT;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Office engine handshake timed out (10s)".to_string());
        }
        match self.rx.recv_timeout(remaining) {
            Ok(ReaderMsg::Frame(frame)) => {
                let value: Value = serde_json::from_str(&frame.json)
                    .map_err(|err| format!("invalid office engine hello: {err}"))?;
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                if kind != "hello" {
                    return Err(format!(
                        "unexpected office engine frame before hello: {kind}"
                    ));
                }
                let protocol = value.get("protocol").and_then(Value::as_u64).unwrap_or(0);
                if protocol != u64::from(PROTOCOL_VERSION) {
                    return Err(format!(
                        "office engine protocol mismatch: expected {PROTOCOL_VERSION}, got {protocol}"
                    ));
                }
                Ok(())
            }
            Ok(ReaderMsg::Eof) => Err("Office engine exited during handshake (EOF)".to_string()),
            Ok(ReaderMsg::Error(err)) => {
                Err(format!("office engine read error during handshake: {err}"))
            }
            Err(RecvTimeoutError::Timeout) => {
                Err("Office engine handshake timed out (10s)".to_string())
            }
            Err(RecvTimeoutError::Disconnected) => {
                Err("Office engine reader stopped during handshake".to_string())
            }
        }
    }

    fn terminate(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn send_frame(&mut self, json: &str, bin: &[u8]) -> Result<(), OpError> {
        let bytes = encode_frame(json, bin).map_err(|err| OpError::Failed(err.to_string()))?;
        self.stdin
            .write_all(&bytes)
            .map_err(|err| OpError::Comm(format!("office engine write failed: {err}")))?;
        self.stdin
            .flush()
            .map_err(|err| OpError::Comm(format!("office engine flush failed: {err}")))?;
        Ok(())
    }

    fn recv_matching(
        &mut self,
        deadline: Instant,
        mut accept: impl FnMut(&Value) -> bool,
    ) -> Result<(Value, Frame), OpError> {
        loop {
            let Some(remaining) = deadline
                .checked_duration_since(Instant::now())
                .filter(|remaining| !remaining.is_zero())
            else {
                return Err(OpError::Timeout(
                    "Office engine request timed out (30s)".to_string(),
                ));
            };
            match self.rx.recv_timeout(remaining) {
                Ok(ReaderMsg::Frame(frame)) => {
                    let Ok(value) = serde_json::from_str::<Value>(&frame.json) else {
                        continue;
                    };
                    if accept(&value) {
                        return Ok((value, frame));
                    }
                }
                Ok(ReaderMsg::Eof) => {
                    return Err(OpError::Comm(
                        "office engine exited unexpectedly (EOF)".to_string(),
                    ));
                }
                Ok(ReaderMsg::Error(err)) => {
                    return Err(OpError::Comm(format!("office engine read error: {err}")));
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(OpError::Timeout(
                        "Office engine request timed out (30s)".to_string(),
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(OpError::Comm("office engine reader stopped".to_string()));
                }
            }
        }
    }
}

impl Drop for EngineProcess {
    fn drop(&mut self) {
        self.terminate();
    }
}

struct Worker {
    shared: Arc<Mutex<OfficeShared>>,
    bin: PathBuf,
    engine: Option<EngineProcess>,
    open_docs: HashSet<u64>,
    next_ticket: u64,
}

impl Worker {
    fn ensure_engine(&mut self) -> Result<(), OpError> {
        if self.engine.is_none() {
            let process = EngineProcess::spawn(&self.bin).map_err(OpError::Failed)?;
            self.open_docs.clear();
            self.engine = Some(process);
        }
        Ok(())
    }

    fn send_frame(&mut self, json: &str, bin: &[u8]) -> Result<(), OpError> {
        let engine = self
            .engine
            .as_mut()
            .ok_or_else(|| OpError::Comm("office engine is not running".to_string()))?;
        engine.send_frame(json, bin)
    }

    fn recv_matching(
        &mut self,
        accept: impl FnMut(&Value) -> bool,
    ) -> Result<(Value, Frame), OpError> {
        let engine = self
            .engine
            .as_mut()
            .ok_or_else(|| OpError::Comm("office engine is not running".to_string()))?;
        engine.recv_matching(Instant::now() + REQUEST_TIMEOUT, accept)
    }

    fn alloc_ticket(&mut self) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket = self.next_ticket.wrapping_add(1).max(1);
        ticket
    }

    fn open_in_engine(
        &mut self,
        doc_id: u64,
        path: &str,
        kind: OfficeKind,
    ) -> Result<DocInfo, OpError> {
        let metadata = std::fs::metadata(path).map_err(|err| {
            OpError::Failed(format!("failed to read Office file metadata: {err}"))
        })?;
        if !metadata.is_file() {
            return Err(OpError::Failed(
                "Office file is not a regular file".to_string(),
            ));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(OpError::Failed(format!(
                "Office file exceeds the 64 MiB limit ({} bytes)",
                metadata.len()
            )));
        }
        let bytes = std::fs::read(path)
            .map_err(|err| OpError::Failed(format!("failed to read Office file: {err}")))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(OpError::Failed(
                "Office file exceeds the 64 MiB limit".to_string(),
            ));
        }
        self.ensure_engine()?;
        let request = json!({
            "type": "open",
            "doc_id": doc_id,
            "kind": kind.protocol_kind(),
            "cjk_dir": Value::Null,
            "now_serial": Value::Null,
        });
        self.send_frame(&request.to_string(), &bytes)?;
        let (value, _frame) = self.recv_matching(|value| {
            let kind = value.get("type").and_then(Value::as_str);
            value.get("doc_id").and_then(Value::as_u64) == Some(doc_id)
                && (kind == Some("opened") || kind == Some("failed"))
        })?;
        if value.get("type").and_then(Value::as_str) == Some("opened") {
            let info = parse_opened(&value).ok_or_else(|| {
                OpError::Failed("invalid opened response from Office engine".to_string())
            })?;
            self.open_docs.insert(doc_id);
            Ok(info)
        } else {
            Err(OpError::Failed(error_text(&value)))
        }
    }

    fn ensure_doc_open(
        &mut self,
        doc_id: u64,
        path: &str,
        kind: OfficeKind,
    ) -> Result<(), OpError> {
        if self.open_docs.contains(&doc_id) {
            return Ok(());
        }
        let info = self.open_in_engine(doc_id, path, kind)?;
        {
            let mut shared = lock_shared(&self.shared);
            if let Some(doc) = shared.docs.iter_mut().find(|doc| doc.id == doc_id) {
                doc.status = DocStatus::Ready(info);
            }
        }
        fire_waker();
        Ok(())
    }

    fn render_page(
        &mut self,
        doc_id: u64,
        path: &str,
        kind: OfficeKind,
        page: usize,
        pixel_width: u32,
        pixel_height: u32,
    ) -> Result<Pixels, OpError> {
        self.ensure_doc_open(doc_id, path, kind)?;
        let ticket = self.alloc_ticket();
        let request = json!({
            "type": "render_page",
            "doc_id": doc_id,
            "page": page,
            "pixel_width": pixel_width,
            "pixel_height": pixel_height,
            "ticket": ticket,
        });
        self.send_frame(&request.to_string(), &[])?;
        let (value, frame) = self.recv_matching(|value| {
            let kind = value.get("type").and_then(Value::as_str);
            value.get("doc_id").and_then(Value::as_u64) == Some(doc_id)
                && value.get("ticket").and_then(Value::as_u64) == Some(ticket)
                && (kind == Some("page") || kind == Some("page_failed"))
        })?;
        if value.get("type").and_then(Value::as_str) == Some("page") {
            pixels_from_response(&value, frame.bin)
        } else {
            Err(OpError::Failed(error_text(&value)))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_frame(
        &mut self,
        doc_id: u64,
        path: &str,
        kind: OfficeKind,
        sheet_idx: usize,
        viewport: [f64; 4],
        ratio: f64,
        pixel_width: u32,
        pixel_height: u32,
    ) -> Result<Pixels, OpError> {
        self.ensure_doc_open(doc_id, path, kind)?;
        let layout = json!({
            "type": "layout",
            "doc_id": doc_id,
            "sheet": sheet_idx,
        });
        self.send_frame(&layout.to_string(), &[])?;
        let ticket = self.alloc_ticket();
        let request = json!({
            "type": "render_frame",
            "doc_id": doc_id,
            "sheet": sheet_idx,
            "viewport": [viewport[0], viewport[1], viewport[2], viewport[3]],
            "ratio": ratio,
            "pixel_width": pixel_width,
            "pixel_height": pixel_height,
            "ticket": ticket,
        });
        self.send_frame(&request.to_string(), &[])?;
        let (value, frame) = self.recv_matching(|value| {
            let kind = value.get("type").and_then(Value::as_str);
            value.get("doc_id").and_then(Value::as_u64) == Some(doc_id)
                && value.get("ticket").and_then(Value::as_u64) == Some(ticket)
                && (kind == Some("frame") || kind == Some("frame_failed"))
        })?;
        if value.get("type").and_then(Value::as_str) == Some("frame") {
            pixels_from_response(&value, frame.bin)
        } else {
            Err(OpError::Failed(error_text(&value)))
        }
    }

    fn evict_for_open(&mut self, new_doc_id: u64) {
        let mut to_close: Vec<u64> = Vec::new();
        {
            let mut shared = lock_shared(&self.shared);
            shared.touch_doc(new_doc_id);
            while shared.docs.len() > MAX_OPEN_DOCS {
                let Some(oldest) = shared
                    .docs
                    .iter()
                    .filter(|doc| doc.id != new_doc_id)
                    .min_by_key(|doc| doc.last_used)
                    .map(|doc| doc.id)
                else {
                    break;
                };
                shared.remove_doc(oldest);
                to_close.push(oldest);
            }
        }
        for doc_id in to_close {
            if self.open_docs.remove(&doc_id) {
                if let Some(engine) = self.engine.as_mut() {
                    let request = json!({"type": "close", "doc_id": doc_id});
                    let _ = engine.send_frame(&request.to_string(), &[]);
                }
            }
        }
    }

    fn drop_other_docs(&mut self, keep_doc_id: u64) {
        let mut shared = lock_shared(&self.shared);
        let others: Vec<u64> = shared
            .docs
            .iter()
            .map(|doc| doc.id)
            .filter(|id| *id != keep_doc_id)
            .collect();
        for id in others {
            shared.remove_doc(id);
        }
    }

    fn publish_doc_ready(&self, doc_id: u64, info: DocInfo) {
        {
            let mut shared = lock_shared(&self.shared);
            if let Some(doc) = shared.docs.iter_mut().find(|doc| doc.id == doc_id) {
                doc.status = DocStatus::Ready(info);
            }
        }
        fire_waker();
    }

    fn publish_pixels(&self, doc_id: u64, key: &str, pixels: Pixels) {
        {
            let mut shared = lock_shared(&self.shared);
            shared.store_pixels(doc_id, key.to_string(), pixels);
        }
        fire_waker();
    }

    fn publish_job_failure(&self, job: &Job, message: String) {
        {
            let mut shared = lock_shared(&self.shared);
            match job {
                Job::Open { doc_id, .. } => {
                    if let Some(doc) = shared.docs.iter_mut().find(|doc| doc.id == *doc_id) {
                        doc.status = DocStatus::Failed(message);
                    }
                }
                Job::RenderPage { doc_id, key, .. } | Job::RenderFrame { doc_id, key, .. } => {
                    shared.fail_render(*doc_id, key.clone(), message);
                }
            }
        }
        fire_waker();
    }

    fn execute_job(&mut self, job: &Job) -> Result<(), OpError> {
        match job {
            Job::Open { doc_id, path, kind } => {
                let info = self.open_in_engine(*doc_id, path, *kind)?;
                self.publish_doc_ready(*doc_id, info);
                Ok(())
            }
            Job::RenderPage {
                doc_id,
                path,
                kind,
                page,
                pixel_width,
                pixel_height,
                key,
            } => {
                let pixels =
                    self.render_page(*doc_id, path, *kind, *page, *pixel_width, *pixel_height)?;
                self.publish_pixels(*doc_id, key, pixels);
                Ok(())
            }
            Job::RenderFrame {
                doc_id,
                path,
                kind,
                sheet_idx,
                viewport,
                ratio,
                pixel_width,
                pixel_height,
                key,
            } => {
                let pixels = self.render_frame(
                    *doc_id,
                    path,
                    *kind,
                    *sheet_idx,
                    *viewport,
                    *ratio,
                    *pixel_width,
                    *pixel_height,
                )?;
                self.publish_pixels(*doc_id, key, pixels);
                Ok(())
            }
        }
    }

    fn handle_job(&mut self, job: Job) {
        if matches!(&job, Job::Open { .. }) {
            self.evict_for_open(job.doc_id());
        }
        let mut retried = false;
        loop {
            match self.execute_job(&job) {
                Ok(()) => return,
                Err(OpError::Failed(message)) => {
                    self.publish_job_failure(&job, message);
                    return;
                }
                Err(OpError::Timeout(message)) => {
                    self.engine = None;
                    self.open_docs.clear();
                    self.publish_job_failure(&job, message);
                    return;
                }
                Err(OpError::Comm(message)) => {
                    if retried {
                        self.engine = None;
                        self.open_docs.clear();
                        self.publish_job_failure(&job, message);
                        return;
                    }
                    retried = true;
                    self.engine = None;
                    self.open_docs.clear();
                    self.drop_other_docs(job.doc_id());
                    match EngineProcess::spawn(&self.bin) {
                        Ok(process) => {
                            self.engine = Some(process);
                        }
                        Err(err) => {
                            self.publish_job_failure(
                                &job,
                                format!("{message}; office engine restart failed: {err}"),
                            );
                            return;
                        }
                    }
                }
            }
        }
    }
}

fn worker_main(rx: Receiver<Job>, shared: Arc<Mutex<OfficeShared>>, bin: PathBuf) {
    let mut worker = Worker {
        shared,
        bin,
        engine: None,
        open_docs: HashSet::new(),
        next_ticket: 1,
    };
    while let Ok(job) = rx.recv() {
        worker.handle_job(job);
    }
}

fn parse_opened(value: &Value) -> Option<DocInfo> {
    let opened = value.get("opened")?;
    let mut pages = Vec::new();
    if let Some(list) = opened.get("pages").and_then(Value::as_array) {
        for item in list {
            let width = item
                .get("width")
                .and_then(Value::as_f64)
                .filter(|width| width.is_finite() && *width > 0.0)
                .unwrap_or(816.0) as f32;
            let height = item
                .get("height")
                .and_then(Value::as_f64)
                .filter(|height| height.is_finite() && *height > 0.0)
                .unwrap_or(1056.0) as f32;
            let hidden = item.get("hidden").and_then(Value::as_bool).unwrap_or(false);
            pages.push(PageInfo {
                width,
                height,
                hidden,
            });
        }
    }
    let sheets = opened
        .get("sheets")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|sheet| sheet.to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let wants_cjk = opened
        .get("wants_cjk")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(DocInfo {
        pages,
        sheets,
        wants_cjk,
    })
}

fn error_text(value: &Value) -> String {
    match value.get("error") {
        Some(Value::String(message)) if !message.trim().is_empty() => message.clone(),
        Some(Value::String(_)) | Some(Value::Null) | None => {
            "Office engine request failed".to_string()
        }
        Some(other) => other.to_string(),
    }
}

fn pixels_from_response(value: &Value, bin: Vec<u8>) -> Result<Pixels, OpError> {
    let width = value
        .get("pixel_width")
        .and_then(Value::as_u64)
        .and_then(|width| u32::try_from(width).ok())
        .filter(|width| *width > 0)
        .ok_or_else(|| {
            OpError::Failed("Office engine response is missing pixel_width".to_string())
        })?;
    let height = value
        .get("pixel_height")
        .and_then(Value::as_u64)
        .and_then(|height| u32::try_from(height).ok())
        .filter(|height| *height > 0)
        .ok_or_else(|| {
            OpError::Failed("Office engine response is missing pixel_height".to_string())
        })?;
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| OpError::Failed("Office frame dimensions overflow".to_string()))?;
    if bin.len() != expected {
        return Err(OpError::Failed(format!(
            "Office engine returned {} bytes for a {}x{} RGBA8 frame",
            bin.len(),
            width,
            height
        )));
    }
    Ok(Pixels::from_rgba(width, height, bin))
}

// ── UI state (thread-local per path) ────────────────────────────────────────

#[derive(Clone)]
struct ViewState {
    path: String,
    page: usize,
    sheet: usize,
    zoom_idx: usize,
    vx: f64,
    vy: f64,
}

impl ViewState {
    fn new(path: &str) -> Self {
        Self {
            path: path.to_string(),
            page: 0,
            sheet: 0,
            zoom_idx: DEFAULT_ZOOM_IDX,
            vx: 0.0,
            vy: 0.0,
        }
    }
}

#[derive(Default)]
struct UiState {
    views: Vec<ViewState>,
}

thread_local! {
    static UI_STATE: RefCell<UiState> = RefCell::new(UiState::default());
}

fn view_state_for(path: &str) -> ViewState {
    UI_STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(existing) = state.views.iter().find(|view| view.path == path) {
            return existing.clone();
        }
        let fresh = ViewState::new(path);
        if state.views.len() >= 16 {
            state.views.remove(0);
        }
        state.views.push(fresh.clone());
        fresh
    })
}

fn mutate_view_state(path: &str, update: impl FnOnce(&mut ViewState)) {
    UI_STATE.with(|state| {
        let mut state = state.borrow_mut();
        let index = match state.views.iter().position(|view| view.path == path) {
            Some(index) => index,
            None => {
                let fresh = ViewState::new(path);
                state.views.push(fresh);
                state.views.len() - 1
            }
        };
        update(&mut state.views[index]);
    });
}

fn is_zh(s: &AppState) -> bool {
    matches!(s.locale, Locale::ZhCn)
}

fn loc(s: &AppState, zh: &str, en: &str) -> String {
    if is_zh(s) {
        zh.to_string()
    } else {
        en.to_string()
    }
}

fn is_demo(s: &AppState) -> bool {
    s.connection.mode == Some(BridgeMode::Demo)
        || s.connection
            .info
            .as_ref()
            .is_some_and(|info| info.is_demo())
}

fn basename(path: &str) -> &str {
    path.rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(path)
}

fn display_name(path: &str) -> String {
    let name = basename(path).trim();
    if name.is_empty() {
        path.trim().to_string()
    } else {
        name.to_string()
    }
}

fn clamp_pixel_size(width: f64, height: f64) -> (u32, u32) {
    let mut width = width.max(1.0);
    let mut height = height.max(1.0);
    if !width.is_finite() {
        width = 1.0;
    }
    if !height.is_finite() {
        height = 1.0;
    }
    let edge = (MAX_RENDER_EDGE / width)
        .min(MAX_RENDER_EDGE / height)
        .min(1.0);
    let area = (MAX_RENDER_PIXELS / (width * height)).sqrt().min(1.0);
    let scale = edge.min(area).max(0.0001);
    let width = (width * scale).round().clamp(1.0, MAX_RENDER_EDGE) as u32;
    let height = (height * scale).round().clamp(1.0, MAX_RENDER_EDGE) as u32;
    (width, height)
}

fn page_pixel_size(page: &PageInfo, zoom_pct: u16) -> (u32, u32) {
    let ratio = f64::from(zoom_pct) / 100.0;
    clamp_pixel_size(
        f64::from(page.width) * ratio,
        f64::from(page.height) * ratio,
    )
}

fn frame_pixel_size(viewport: [f64; 4], ratio: f64) -> (u32, u32) {
    clamp_pixel_size(viewport[2] * ratio, viewport[3] * ratio)
}

// ── UI widgets/helpers ──────────────────────────────────────────────────────

fn icon_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: String,
    enabled: bool,
    t: &ZCodeTokens,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key: String = key.into();
    let mut button = el()
        .key(key)
        .size(26.0, 26.0)
        .center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .border(0.5, t.border)
        .hover(if enabled { t.hover } else { Color::TRANSPARENT })
        .press(if enabled {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .focusable(enabled)
        .role("button")
        .label(label)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
        .child(icons::icon_el(
            glyph,
            13.0,
            if enabled {
                t.foreground_subtle
            } else {
                t.foreground_subtlest
            },
        ));
    if !enabled {
        button = button.opacity(0.45);
    }
    button
}

fn action_button(
    key: impl Into<String>,
    label: String,
    glyph: &'static Icon,
    t: &ZCodeTokens,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let key: String = key.into();
    row()
        .key(key)
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(t.secondary)
        .hover(t.hover)
        .press(t.selected)
        .focusable(true)
        .role("button")
        .label(label.clone())
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
        .child(icons::icon_el(glyph, 14.0, t.foreground))
        .child(text(label).font(ty.button).color(t.foreground))
}

fn pill(label: String, warn: bool, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .h(18.0)
        .px(6.0)
        .items_center()
        .radius(4.0)
        .fill(if warn { t.warning_surface } else { t.surface })
        .child(text(label).font(ty.xs).color(if warn {
            t.warning_surface_foreground
        } else {
            t.foreground_subtle
        }))
}

fn external_open_button(s: &AppState, path: &str, t: &ZCodeTokens, key: &str) -> El {
    let label = loc(s, "用系统应用打开", "Open externally");
    let target = path.to_string();
    action_button(
        key,
        label,
        &icons::EXTERNAL_LINK,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_path(Path::new(target.as_str()));
        },
    )
}

fn cjk_badge(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key("office-cjk-badge")
        .h(20.0)
        .px(6.0)
        .gap(4.0)
        .items_center()
        .radius(4.0)
        .fill(Color::TRANSPARENT)
        .border(0.5, t.border)
        .child(icons::icon_el(
            &icons::LANGUAGES,
            11.0,
            t.foreground_subtlest,
        ))
        .child(
            // BetterOffice 在文档含中文时恒返回 wants_cjk=true（即使系统字体已正常渲染），改为中性提示。
            text(loc(s, "含 CJK", "CJK"))
                .font(ty.xs)
                .color(t.foreground_subtlest),
        )
}

fn stage_loading(k: &Kit, t: &ZCodeTokens, message: String) -> El {
    let ty = t.typography();
    col()
        .key("office-stage")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.background)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(
            row()
                .key("office-loading")
                .items_center()
                .gap(8.0)
                .child(
                    Loader::new()
                        .size(18.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(text(message).font(ty.sm).color(t.foreground_subtle)),
        )
}

fn loading_card(path: &str, t: &ZCodeTokens, k: &Kit, message: String) -> El {
    let ty = t.typography();
    let name = display_name(path);
    col()
        .key("office-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(
            col()
                .key("office-loading-card")
                .w_full()
                .max_w(400.0)
                .items_center()
                .gap(10.0)
                .padding(20.0)
                .radius(16.0)
                .fill(t.surface)
                .border(0.5, t.border)
                .child(
                    Loader::new()
                        .size(20.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(text(message).font(ty.base_medium).color(t.foreground))
                .child(
                    text(name)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .truncate()
                        .max_w(340.0),
                )
                .child(
                    text(path.to_string())
                        .font(ty.xs)
                        .color(t.foreground_subtlest)
                        .wrap_anywhere()
                        .max_w(340.0),
                ),
        )
}

struct CardContent {
    key: &'static str,
    glyph: &'static Icon,
    tint: Color,
    title: String,
    filename: String,
    detail: String,
    pills: Vec<El>,
    buttons: Vec<El>,
    path: String,
}

fn card_box(content: CardContent, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .key(content.key.to_string())
        .w_full()
        .max_w(450.0)
        .items_center()
        .gap(8.0)
        .padding(20.0)
        .radius(16.0)
        .fill(t.surface)
        .border(0.5, t.border)
        .shadow(1.0, 4.0, Color::BLACK.alpha(0.08))
        .child(icons::icon_el(content.glyph, 30.0, content.tint))
        .child(
            text(content.title)
                .font(ty.lg)
                .color(t.foreground)
                .wrap()
                .align(Align::Center)
                .max_w(400.0),
        )
        .child(
            text(content.filename)
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .truncate()
                .max_w(380.0),
        )
        .child(
            text(content.detail)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap()
                .align(Align::Center)
                .max_w(400.0),
        )
        .child(
            row()
                .key("office-card-pills")
                .items_center()
                .gap(6.0)
                .children(content.pills),
        )
        .child(
            row()
                .key("office-card-actions")
                .items_center()
                .gap(8.0)
                .children(content.buttons),
        )
        .child(
            text(content.path)
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .wrap_anywhere()
                .max_w(400.0),
        )
}

fn info_card(content: CardContent, t: &ZCodeTokens) -> El {
    col()
        .key("office-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(card_box(content, t))
}

fn static_preview_card(s: &AppState, path: &str, kind: OfficeKind, t: &ZCodeTokens) -> El {
    let name = display_name(path);
    let pills = vec![
        pill(kind_label(kind).to_string(), false, t),
        pill(loc(s, "静态预览", "Static preview"), false, t),
    ];
    info_card(
        CardContent {
            key: "office-static-card",
            glyph: kind_glyph(kind),
            tint: t.foreground_subtle,
            title: loc(s, "Office 文档预览", "Office document preview"),
            filename: name,
            detail: loc(
                s,
                "静态预览，不启动 Office 引擎",
                "Static preview; the Office engine is not started",
            ),
            pills,
            buttons: vec![external_open_button(s, path, t, "office-open-external")],
            path: path.to_string(),
        },
        t,
    )
}

fn missing_card(s: &AppState, path: &str, kind: OfficeKind, t: &ZCodeTokens) -> El {
    let name = display_name(path);
    info_card(
        CardContent {
            key: "office-missing-card",
            glyph: &icons::TRIANGLE_ALERT,
            tint: t.warning,
            title: loc(s, "Office 文件不可用", "Office file unavailable"),
            filename: name,
            detail: loc(
                s,
                "文件不存在或无法从磁盘读取",
                "File is missing or unreadable on disk",
            ),
            pills: vec![
                pill(kind_label(kind).to_string(), false, t),
                pill(loc(s, "文件缺失", "Missing"), true, t),
            ],
            buttons: vec![external_open_button(s, path, t, "office-open-external")],
            path: path.to_string(),
        },
        t,
    )
}

fn too_large_card(s: &AppState, path: &str, kind: OfficeKind, t: &ZCodeTokens) -> El {
    let name = display_name(path);
    info_card(
        CardContent {
            key: "office-too-large-card",
            glyph: &icons::TRIANGLE_ALERT,
            tint: t.destructive,
            title: loc(s, "Office 文件过大", "Office file is too large"),
            filename: name,
            detail: loc(
                s,
                "文件超过 64 MiB 上限，无法在应用内预览",
                "File exceeds the 64 MiB limit and cannot be previewed in the app",
            ),
            pills: vec![
                pill(kind_label(kind).to_string(), false, t),
                pill(loc(s, "超过 64 MiB", "Over 64 MiB"), true, t),
            ],
            buttons: vec![external_open_button(s, path, t, "office-open-external")],
            path: path.to_string(),
        },
        t,
    )
}

fn unavailable_card(
    s: &AppState,
    path: &str,
    kind: OfficeKind,
    message: &str,
    t: &ZCodeTokens,
) -> El {
    let name = display_name(path);
    info_card(
        CardContent {
            key: "office-unavailable-card",
            glyph: &icons::TRIANGLE_ALERT,
            tint: t.warning,
            title: loc(
                s,
                "Office 预览引擎未安装",
                "Office preview engine not installed",
            ),
            filename: name,
            detail: message.to_string(),
            pills: vec![
                pill(kind_label(kind).to_string(), false, t),
                pill(loc(s, "引擎不可用", "Engine unavailable"), true, t),
            ],
            buttons: vec![external_open_button(s, path, t, "office-open-external")],
            path: path.to_string(),
        },
        t,
    )
}

fn doc_error_card(
    s: &AppState,
    runtime: &OfficeRuntime,
    path: &str,
    kind: OfficeKind,
    message: &str,
    t: &ZCodeTokens,
) -> El {
    let name = display_name(path);
    let shared = runtime.shared.clone();
    let retry_path = path.to_string();
    let retry_label = loc(s, "重试", "Retry");
    let retry = action_button(
        "office-retry",
        retry_label,
        &icons::REFRESH_CW,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            reset_docs_for_path(&shared, &retry_path);
            tx.instant();
        },
    );
    let external = external_open_button(s, path, t, "office-open-external");
    info_card(
        CardContent {
            key: "office-error-card",
            glyph: &icons::TRIANGLE_ALERT,
            tint: t.destructive,
            title: loc(
                s,
                "无法预览此 Office 文档",
                "Unable to preview this Office document",
            ),
            filename: name,
            detail: message.to_string(),
            pills: vec![
                pill(kind_label(kind).to_string(), false, t),
                pill(loc(s, "错误", "Error"), true, t),
            ],
            buttons: vec![retry, external],
            path: path.to_string(),
        },
        t,
    )
}

fn stage_render_error(
    s: &AppState,
    runtime: &OfficeRuntime,
    path: &str,
    kind: OfficeKind,
    key: &str,
    message: &str,
    t: &ZCodeTokens,
) -> El {
    let name = display_name(path);
    let shared = runtime.shared.clone();
    let retry_key = key.to_string();
    let retry_label = loc(s, "重试", "Retry");
    let retry = action_button(
        "office-render-retry",
        retry_label,
        &icons::REFRESH_CW,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            {
                let mut state = lock_shared(&shared);
                state.pending.remove(&retry_key);
                state.render_errors.remove(&retry_key);
            }
            tx.instant();
        },
    );
    let external = external_open_button(s, path, t, "office-open-external");
    let content = CardContent {
        key: "office-render-error-card",
        glyph: &icons::TRIANGLE_ALERT,
        tint: t.destructive,
        title: loc(s, "渲染失败", "Render failed"),
        filename: name,
        detail: message.to_string(),
        pills: vec![
            pill(kind_label(kind).to_string(), false, t),
            pill(loc(s, "渲染错误", "Render error"), true, t),
        ],
        buttons: vec![retry, external],
        path: path.to_string(),
    };
    col()
        .key("office-stage")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.background)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(card_box(content, t))
}

fn render_stage(
    s: &AppState,
    runtime: &OfficeRuntime,
    path: &str,
    kind: OfficeKind,
    key: &str,
    render: RenderState,
    loading_label: String,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    match render {
        RenderState::Ready(pixels) => col()
            .key("office-stage")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(t.background)
            .items_center()
            .justify_center()
            .padding(12.0)
            .child(
                el().key("office-render-image")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .pixels_fit(&pixels, SurfaceFit::Fit),
            ),
        RenderState::Pending | RenderState::Missing => stage_loading(k, t, loading_label),
        RenderState::Failed(message) => {
            stage_render_error(s, runtime, path, kind, key, &message, t)
        }
    }
}

fn request_render(runtime: &OfficeRuntime, key: &str, job: Job) -> RenderState {
    let state = {
        let mut shared = lock_shared(&runtime.shared);
        shared.render_state(key)
    };
    if !matches!(state, RenderState::Missing) {
        return state;
    }
    match send_job(runtime, job) {
        Ok(()) => RenderState::Pending,
        Err(err) => {
            let message = format!("office preview worker unavailable: {err}");
            {
                let mut shared = lock_shared(&runtime.shared);
                shared.pending.remove(key);
                shared
                    .render_errors
                    .insert(key.to_string(), message.clone());
            }
            RenderState::Failed(message)
        }
    }
}

fn zoom_controls(s: &AppState, path: &str, zoom_idx: usize, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let zoom_idx = zoom_idx.min(ZOOM_STEPS.len() - 1);
    let zoom_pct = ZOOM_STEPS[zoom_idx];
    let out_path = path.to_string();
    let in_path = path.to_string();
    row()
        .key("office-zoom-controls")
        .items_center()
        .gap(2.0)
        .child(icon_button(
            "office-zoom-out",
            &icons::MINUS,
            loc(s, "缩小", "Zoom out"),
            zoom_idx > 0,
            t,
            move |_s: &mut AppState, tx: &mut Tx| {
                mutate_view_state(&out_path, |view| {
                    view.zoom_idx = view.zoom_idx.saturating_sub(1);
                });
                tx.instant();
            },
        ))
        .child(
            row()
                .key("office-zoom-label")
                .h(26.0)
                .px(6.0)
                .items_center()
                .justify_center()
                .child(
                    text(format!("{zoom_pct}%"))
                        .font(ty.mono_sm)
                        .color(t.foreground_subtle),
                ),
        )
        .child(icon_button(
            "office-zoom-in",
            &icons::PLUS,
            loc(s, "放大", "Zoom in"),
            zoom_idx + 1 < ZOOM_STEPS.len(),
            t,
            move |_s: &mut AppState, tx: &mut Tx| {
                mutate_view_state(&in_path, |view| {
                    view.zoom_idx = (view.zoom_idx + 1).min(ZOOM_STEPS.len() - 1);
                });
                tx.instant();
            },
        ))
}

fn sheet_tab(
    s: &AppState,
    path: &str,
    index: usize,
    name: &str,
    selected: bool,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let label = name.to_string();
    let a11y = format!("{}: {name}", loc(s, "切换工作表", "Switch sheet"));
    let path_owned = path.to_string();
    row()
        .key(format!("office-sheet-tab-{index}"))
        .h(24.0)
        .px(8.0)
        .items_center()
        .radius(6.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(if selected {
            Color::TRANSPARENT
        } else {
            t.hover
        })
        .press(t.selected)
        .focusable(true)
        .role("button")
        .label(a11y)
        .cursor(Cursor::Pointer)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            mutate_view_state(&path_owned, |view| {
                view.sheet = index;
                view.vx = 0.0;
                view.vy = 0.0;
            });
            tx.instant();
        })
        .child(
            text(label)
                .font(ty.xs_medium)
                .color(if selected {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .truncate()
                .max_w(140.0),
        )
}

#[derive(Clone, Copy)]
enum PanAction {
    Delta(f64, f64),
    Reset,
}

fn pan_button(
    path: &str,
    key: &'static str,
    glyph: &'static Icon,
    label: &str,
    enabled: bool,
    action: PanAction,
    t: &ZCodeTokens,
) -> El {
    let label = label.to_string();
    let path_owned = path.to_string();
    icon_button(
        key,
        glyph,
        label,
        enabled,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            mutate_view_state(&path_owned, |view| {
                match action {
                    PanAction::Delta(dx, dy) => {
                        view.vx = (view.vx + dx).max(0.0);
                        view.vy = (view.vy + dy).max(0.0);
                    }
                    PanAction::Reset => {
                        view.vx = 0.0;
                        view.vy = 0.0;
                    }
                }
                if !view.vx.is_finite() {
                    view.vx = 0.0;
                }
                if !view.vy.is_finite() {
                    view.vy = 0.0;
                }
            });
            tx.instant();
        },
    )
}

fn ready_document_view(
    s: &AppState,
    runtime: &OfficeRuntime,
    doc_id: u64,
    path: &str,
    kind: OfficeKind,
    info: &DocInfo,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let visible: Vec<usize> = info
        .pages
        .iter()
        .enumerate()
        .filter(|(_, page)| !page.hidden)
        .map(|(index, _)| index)
        .collect();
    let visible = if visible.is_empty() {
        (0..info.pages.len()).collect::<Vec<_>>()
    } else {
        visible
    };
    if visible.is_empty() {
        let shared = runtime.shared.clone();
        let retry_path = path.to_string();
        let retry_label = loc(s, "重试", "Retry");
        let retry = action_button(
            "office-retry",
            retry_label,
            &icons::REFRESH_CW,
            t,
            move |_s: &mut AppState, tx: &mut Tx| {
                reset_docs_for_path(&shared, &retry_path);
                tx.instant();
            },
        );
        let external = external_open_button(s, path, t, "office-open-external");
        return info_card(
            CardContent {
                key: "office-error-card",
                glyph: &icons::TRIANGLE_ALERT,
                tint: t.destructive,
                title: loc(
                    s,
                    "文档没有可渲染的页面",
                    "This document has no renderable pages",
                ),
                filename: display_name(path),
                detail: loc(
                    s,
                    "Office 引擎返回了空的页面列表",
                    "The Office engine returned an empty page list",
                ),
                pills: vec![
                    pill(kind_label(kind).to_string(), false, t),
                    pill(loc(s, "错误", "Error"), true, t),
                ],
                buttons: vec![retry, external],
                path: path.to_string(),
            },
            t,
        );
    }
    let view_state = view_state_for(path);
    let page_total = visible.len();
    let page_pos = view_state.page.min(page_total - 1);
    let actual_page = visible[page_pos];
    let page_info = &info.pages[actual_page];
    let zoom_idx = view_state.zoom_idx.min(ZOOM_STEPS.len() - 1);
    let zoom_pct = ZOOM_STEPS[zoom_idx];
    let (pixel_width, pixel_height) = page_pixel_size(page_info, zoom_pct);
    let key = format!("{doc_id}|page|{actual_page}|{zoom_pct}|{pixel_width}x{pixel_height}");
    let job = Job::RenderPage {
        doc_id,
        path: path.to_string(),
        kind,
        page: actual_page,
        pixel_width,
        pixel_height,
        key: key.clone(),
    };
    let render = request_render(runtime, &key, job);

    let prev_path = path.to_string();
    let next_path = path.to_string();
    let page_nav = row()
        .key("office-page-nav")
        .items_center()
        .gap(4.0)
        .child(icon_button(
            "office-prev",
            &icons::ARROW_LEFT,
            loc(s, "上一页", "Previous page"),
            page_pos > 0,
            t,
            move |_s: &mut AppState, tx: &mut Tx| {
                let target = page_pos.saturating_sub(1);
                mutate_view_state(&prev_path, |view| {
                    view.page = target;
                });
                tx.instant();
            },
        ))
        .child(
            row()
                .key("office-page-label")
                .h(26.0)
                .px(6.0)
                .items_center()
                .justify_center()
                .child(
                    text(format!("{} / {}", page_pos + 1, page_total))
                        .font(ty.mono_sm)
                        .color(t.foreground),
                ),
        )
        .child(icon_button(
            "office-next",
            &icons::ARROW_RIGHT,
            loc(s, "下一页", "Next page"),
            page_pos + 1 < page_total,
            t,
            move |_s: &mut AppState, tx: &mut Tx| {
                let target = (page_pos + 1).min(page_total - 1);
                mutate_view_state(&next_path, |view| {
                    view.page = target;
                });
                tx.instant();
            },
        ));

    let badges = if info.wants_cjk {
        vec![cjk_badge(s, t)]
    } else {
        Vec::new()
    };
    let toolbar = row()
        .key("office-toolbar")
        .w_full()
        .h(38.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .fill(t.header)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(page_nav)
        .child(row().key("office-toolbar-spacer").grow(1.0))
        .child(
            row()
                .key("office-toolbar-badges")
                .items_center()
                .gap(4.0)
                .children(badges),
        )
        .child(zoom_controls(s, path, zoom_idx, t));

    let loading_label = loc(s, "正在渲染页面…", "Rendering page…");
    let stage = render_stage(s, runtime, path, kind, &key, render, loading_label, t, k);
    col()
        .key("office-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .child(toolbar)
        .child(stage)
}

fn ready_spreadsheet_view(
    s: &AppState,
    runtime: &OfficeRuntime,
    doc_id: u64,
    path: &str,
    kind: OfficeKind,
    info: &DocInfo,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let sheets = if info.sheets.is_empty() {
        vec!["Sheet1".to_string()]
    } else {
        info.sheets.clone()
    };
    let view_state = view_state_for(path);
    let sheet_idx = view_state.sheet.min(sheets.len() - 1);
    let zoom_idx = view_state.zoom_idx.min(ZOOM_STEPS.len() - 1);
    let zoom_pct = ZOOM_STEPS[zoom_idx];
    let ratio = f64::from(zoom_pct) / 100.0;
    let vx = if view_state.vx.is_finite() {
        view_state.vx.max(0.0)
    } else {
        0.0
    };
    let vy = if view_state.vy.is_finite() {
        view_state.vy.max(0.0)
    } else {
        0.0
    };
    let viewport = [vx, vy, DEFAULT_VIEW_W, DEFAULT_VIEW_H];
    let (pixel_width, pixel_height) = frame_pixel_size(viewport, ratio);
    let key = format!(
        "{doc_id}|frame|{sheet_idx}|{vx:.1},{vy:.1},{:.1},{:.1}|{ratio:.2}|{pixel_width}x{pixel_height}",
        viewport[2], viewport[3]
    );
    let job = Job::RenderFrame {
        doc_id,
        path: path.to_string(),
        kind,
        sheet_idx,
        viewport,
        ratio,
        pixel_width,
        pixel_height,
        key: key.clone(),
    };
    let render = request_render(runtime, &key, job);

    let mut tabs_row = row()
        .key("office-sheet-tabs")
        .items_center()
        .gap(2.0)
        .grow(1.0)
        .min_w(0.0)
        .clip_x();
    for (index, name) in sheets.iter().enumerate() {
        tabs_row = tabs_row.child(sheet_tab(s, path, index, name, index == sheet_idx, t));
    }
    let badges = if info.wants_cjk {
        vec![cjk_badge(s, t)]
    } else {
        Vec::new()
    };
    let toolbar = row()
        .key("office-toolbar")
        .w_full()
        .h(38.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .fill(t.header)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(tabs_row)
        .child(
            row()
                .key("office-toolbar-badges")
                .items_center()
                .gap(4.0)
                .children(badges),
        )
        .child(zoom_controls(s, path, zoom_idx, t));

    let pan_bar = row()
        .key("office-pan-bar")
        .w_full()
        .h(30.0)
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .px(10.0)
        .fill(t.panel)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(pan_button(
            path,
            "office-pan-left",
            &icons::ARROW_LEFT,
            &loc(s, "向左平移", "Pan left"),
            vx > 0.0,
            PanAction::Delta(-PAN_STEP, 0.0),
            t,
        ))
        .child(pan_button(
            path,
            "office-pan-right",
            &icons::ARROW_RIGHT,
            &loc(s, "向右平移", "Pan right"),
            true,
            PanAction::Delta(PAN_STEP, 0.0),
            t,
        ))
        .child(pan_button(
            path,
            "office-pan-up",
            &icons::ARROW_UP,
            &loc(s, "向上平移", "Pan up"),
            vy > 0.0,
            PanAction::Delta(0.0, -PAN_STEP),
            t,
        ))
        .child(pan_button(
            path,
            "office-pan-down",
            &icons::ARROW_DOWN,
            &loc(s, "向下平移", "Pan down"),
            true,
            PanAction::Delta(0.0, PAN_STEP),
            t,
        ))
        .child(pan_button(
            path,
            "office-pan-reset",
            &icons::ROTATE_CCW,
            &loc(s, "重置视口", "Reset viewport"),
            vx > 0.0 || vy > 0.0,
            PanAction::Reset,
            t,
        ))
        .child(
            row()
                .key("office-pan-readout")
                .h(26.0)
                .px(6.0)
                .items_center()
                .child(
                    text(format!("x {vx:.0} · y {vy:.0}"))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                ),
        )
        .child(row().key("office-pan-spacer").grow(1.0))
        .child(
            text(loc(s, "视口平移", "Viewport pan"))
                .font(ty.xs)
                .color(t.foreground_subtlest),
        );

    let loading_label = loc(s, "正在渲染表格…", "Rendering sheet…");
    let stage = render_stage(s, runtime, path, kind, &key, render, loading_label, t, k);
    col()
        .key("office-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .child(toolbar)
        .child(pan_bar)
        .child(stage)
}

// ── Public view entry ───────────────────────────────────────────────────────

/// Build the native Office preview for `path` (.docx / .pptx / .xlsx).
pub fn view(s: &AppState, path: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let Some(kind) = OfficeKind::from_path(path) else {
        return info_card(
            CardContent {
                key: "office-error-card",
                glyph: &icons::TRIANGLE_ALERT,
                tint: t.warning,
                title: loc(s, "不支持的 Office 格式", "Unsupported Office format"),
                filename: display_name(path),
                detail: loc(
                    s,
                    "仅支持 .docx、.xlsx 与 .pptx 文件",
                    "Only .docx, .xlsx and .pptx files are supported",
                ),
                pills: vec![
                    pill("OOXML".to_string(), false, t),
                    pill(loc(s, "格式不支持", "Unsupported"), true, t),
                ],
                buttons: vec![external_open_button(s, path, t, "office-open-external")],
                path: path.to_string(),
            },
            t,
        );
    };
    let exists = !path.trim().is_empty() && Path::new(path).is_file();
    if s.scene_mode || is_demo(s) {
        return static_preview_card(s, path, kind, t);
    }
    if !exists {
        return missing_card(s, path, kind, t);
    }
    if let Ok(metadata) = std::fs::metadata(path) {
        if metadata.len() > MAX_FILE_BYTES {
            return too_large_card(s, path, kind, t);
        }
    }
    let bin = match locate_office_engine() {
        Ok(bin) => bin,
        Err(message) => return unavailable_card(s, path, kind, &message, t),
    };
    let runtime = ensure_runtime(bin);
    let (doc_id, mut status, needs_open) = {
        let mut shared = lock_shared(&runtime.shared);
        shared.ensure_doc(path)
    };
    if needs_open {
        if let Err(err) = send_job(
            runtime,
            Job::Open {
                doc_id,
                path: path.to_string(),
                kind,
            },
        ) {
            let message = format!("office preview worker unavailable: {err}");
            {
                let mut shared = lock_shared(&runtime.shared);
                if let Some(doc) = shared.docs.iter_mut().find(|doc| doc.id == doc_id) {
                    doc.status = DocStatus::Failed(message.clone());
                }
            }
            status = DocStatus::Failed(message);
        }
    }
    match status {
        DocStatus::Loading => {
            let message = loc(s, "正在打开 Office 文档…", "Opening Office document…");
            loading_card(path, t, k, message)
        }
        DocStatus::Failed(message) => doc_error_card(s, runtime, path, kind, &message, t),
        DocStatus::Ready(info) => match kind {
            OfficeKind::Spreadsheet => {
                ready_spreadsheet_view(s, runtime, doc_id, path, kind, &info, t, k)
            }
            OfficeKind::Document | OfficeKind::Presentation => {
                ready_document_view(s, runtime, doc_id, path, kind, &info, t, k)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn office_path_detection_is_case_insensitive_and_rejects_legacy() {
        assert!(is_office_path("report.docx"));
        assert!(is_office_path("/tmp/sheet.XLSX"));
        assert!(is_office_path("deck.Pptx"));
        assert!(!is_office_path("legacy.doc"));
        assert!(!is_office_path("old.xls"));
        assert!(!is_office_path("slides.ppt"));
        assert!(!is_office_path("document.pdf"));
        assert!(!is_office_path("docx"));
    }

    #[test]
    fn frame_roundtrip_and_oversize_rejection() {
        let json = r#"{"type":"hello","protocol":1}"#;
        let bin = vec![0_u8, 1, 2, 255, 128];
        let encoded = encode_frame(json, &bin).expect("encode frame");
        let decoded = decode_frame(&encoded).expect("decode frame");
        assert_eq!(decoded.json, json);
        assert_eq!(decoded.bin, bin);

        let mut cursor = Cursor::new(encoded.clone());
        let streamed = read_frame(&mut cursor)
            .expect("read frame")
            .expect("frame present");
        assert_eq!(streamed.json, json);
        assert_eq!(streamed.bin, bin);
        assert!(read_frame(&mut cursor).expect("clean EOF").is_none());

        assert!(matches!(
            validate_lengths(MAX_JSON_BYTES + 1, 0),
            Err(FrameError::JsonTooLarge(_))
        ));
        assert!(matches!(
            validate_lengths(0, MAX_BIN_BYTES + 1),
            Err(FrameError::BinTooLarge(_))
        ));
        let mut json_header = [0u8; 8];
        json_header[0..4].copy_from_slice(&((MAX_JSON_BYTES as u32) + 1).to_le_bytes());
        assert!(matches!(
            decode_frame(&json_header),
            Err(FrameError::JsonTooLarge(_))
        ));
        let mut bin_header = [0u8; 8];
        bin_header[4..8].copy_from_slice(&((MAX_BIN_BYTES as u32) + 1).to_le_bytes());
        assert!(matches!(
            decode_frame(&bin_header),
            Err(FrameError::BinTooLarge(_))
        ));
        let huge_json = "x".repeat(MAX_JSON_BYTES + 1);
        assert!(matches!(
            encode_frame(&huge_json, &[]),
            Err(FrameError::JsonTooLarge(_))
        ));
        assert!(matches!(
            decode_frame(&encoded[..encoded.len() - 1]),
            Err(FrameError::Truncated)
        ));
    }
}
