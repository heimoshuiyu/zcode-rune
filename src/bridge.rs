//! Node Local Host bridge client (NDJSON over stdin/stdout).
//!
//! Spawns `node bridge/index.mjs --demo|--live`, reads stdout on a background
//! thread, buffers stderr in a bounded ring, wakes Rune through `rune::Waker`,
//! and provides typed request helpers for every method in docs/bridge-protocol.md.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rune::Waker;
use serde::Serialize;
use serde_json::Value;

use crate::protocol::*;

const STDERR_RING_CAPACITY: usize = 240;

/// How another thread wakes the Rune UI after pushing bridge output.
type WakerSlot = Arc<Mutex<Option<Waker>>>;

fn wake(slot: &WakerSlot) {
    let waker = slot.lock().ok().and_then(|guard| guard.clone());
    if let Some(waker) = waker {
        waker();
    }
}

fn env_first(keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn parse_mode(value: &str) -> Option<BridgeMode> {
    match value.trim().to_ascii_lowercase().as_str() {
        "demo" | "1" | "on" => Some(BridgeMode::Demo),
        "live" | "2" => Some(BridgeMode::Live),
        "no-bridge" | "nobridge" | "off" | "none" | "disabled" | "0" => Some(BridgeMode::NoBridge),
        _ => None,
    }
}

/// Bridge mode selected for this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMode {
    /// Offline deterministic demo backend (zero @zcode/* dependencies).
    Demo,
    /// Real ZCode local services through the Node bridge.
    Live,
    /// No bridge process; the UI runs with static/empty state (snapshots/tests).
    NoBridge,
}

impl Default for BridgeMode {
    fn default() -> Self {
        // Standalone builds with the embedded runtime default to --live; source
        // checkouts without the feature keep the offline-safe --demo default.
        #[cfg(feature = "embedded-runtime")]
        {
            BridgeMode::Live
        }
        #[cfg(not(feature = "embedded-runtime"))]
        {
            BridgeMode::Demo
        }
    }
}

impl BridgeMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            BridgeMode::Demo => "demo",
            BridgeMode::Live => "live",
            BridgeMode::NoBridge => "no-bridge",
        }
    }

    pub fn from_str_lossy(value: &str) -> BridgeMode {
        parse_mode(value).unwrap_or_else(BridgeMode::default)
    }

    pub const fn is_active(self) -> bool {
        !matches!(self, BridgeMode::NoBridge)
    }
}

/// Bridge launch configuration. Construct with `BridgeConfig::from_env_args()`
/// (CLI flags + `ZCODE_RUNE_*` env) or the `demo()` / `live()` / `no_bridge()`
/// builders.
#[derive(Debug, Clone, Default)]
pub struct BridgeConfig {
    pub mode: BridgeMode,
    /// ZCode checkout root (live mode resolves @zcode/* packages from here).
    pub zcode_root: Option<PathBuf>,
    /// Explicit bridge entry (`bridge/index.mjs` by default).
    pub bridge_entry: Option<PathBuf>,
    /// Explicit Node executable override (`--node` / `ZCODE_RUNE_NODE`).
    /// Empty means resolve bundled Node 24 beside the executable, then PATH, then OS fallbacks.
    pub node_bin: String,
    /// Demo streaming chunks per second (1..=2000, bridge default 50).
    pub demo_rate: Option<f64>,
    /// Demo chunk size in Unicode code points (bridge default 160).
    pub demo_chunk_chars: Option<u32>,
    /// Optional demo auto-approval delay in ms for unattended benchmarks.
    pub demo_auto_approve_ms: Option<u64>,
    /// Isolated HOME + ZCODE_DATA_BASE_DIR for live runs (never leave unset in tests).
    pub live_data_dir: Option<PathBuf>,
    /// Session to select/subscribe when sessions arrive.
    pub initial_session: Option<String>,
    /// Theme preference: `system`, `light`/`zai-light`, `dark`/`zai-dark`.
    pub initial_theme: Option<String>,
    /// Locale tag: `zh-CN` or `en-US`.
    pub initial_locale: Option<String>,
}

impl BridgeConfig {
    pub fn new(mode: BridgeMode) -> Self {
        Self {
            mode,
            ..Default::default()
        }
    }

    pub fn demo() -> Self {
        Self::new(BridgeMode::Demo)
    }

    pub fn live() -> Self {
        Self::new(BridgeMode::Live)
    }

    pub fn no_bridge() -> Self {
        Self::new(BridgeMode::NoBridge)
    }

    pub fn with_mode(mut self, mode: BridgeMode) -> Self {
        self.mode = mode;
        self
    }
    pub fn with_zcode_root(mut self, path: impl Into<PathBuf>) -> Self {
        self.zcode_root = Some(path.into());
        self
    }
    pub fn with_bridge_entry(mut self, path: impl Into<PathBuf>) -> Self {
        self.bridge_entry = Some(path.into());
        self
    }
    pub fn with_node_bin(mut self, bin: impl Into<String>) -> Self {
        self.node_bin = bin.into();
        self
    }
    pub fn with_demo_rate(mut self, rate: f64) -> Self {
        self.demo_rate = Some(rate.clamp(1.0, 2000.0));
        self
    }
    pub fn with_demo_chunk_chars(mut self, chars: u32) -> Self {
        self.demo_chunk_chars = Some(chars.max(1));
        self
    }
    pub fn with_demo_auto_approve_ms(mut self, ms: u64) -> Self {
        self.demo_auto_approve_ms = Some(ms);
        self
    }
    pub fn with_live_data_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.live_data_dir = Some(dir.into());
        self
    }
    pub fn with_initial_session(mut self, session_id: impl Into<String>) -> Self {
        self.initial_session = Some(session_id.into());
        self
    }
    pub fn with_initial_theme(mut self, theme: impl Into<String>) -> Self {
        self.initial_theme = Some(theme.into());
        self
    }
    pub fn with_initial_locale(mut self, locale: impl Into<String>) -> Self {
        self.initial_locale = Some(locale.into());
        self
    }

    /// Parse `ZCODE_RUNE_*` environment variables, then overlay CLI flags from
    /// `std::env::args()`. Unknown flags (including Rune's own `--snap`,
    /// `--tree`, `--size`, ...) are left untouched for Rune's tooling parser.
    pub fn from_env_args() -> Self {
        let mut cfg = Self::from_env();
        let args: Vec<String> = std::env::args().skip(1).collect();
        cfg.apply_args(&args);
        cfg
    }

    /// Environment-only configuration (`ZCODE_RUNE_*`).
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        cfg.node_bin = env_first(&["ZCODE_RUNE_NODE"]).unwrap_or_default();
        if let Some(mode) =
            env_first(&["ZCODE_RUNE_BRIDGE", "ZCODE_RUNE_BRIDGE_MODE"]).and_then(|v| parse_mode(&v))
        {
            cfg.mode = mode;
        }
        if let Some(root) = env_first(&["ZCODE_RUNE_ZCODE_ROOT", "ZCODE_ROOT"]) {
            cfg.zcode_root = Some(PathBuf::from(root));
        }
        if let Some(entry) = env_first(&["ZCODE_RUNE_BRIDGE_ENTRY"]) {
            cfg.bridge_entry = Some(PathBuf::from(entry));
        }
        if let Some(rate) = env_first(&["ZCODE_RUNE_DEMO_RATE"]).and_then(|v| v.parse::<f64>().ok())
        {
            if rate.is_finite() {
                cfg.demo_rate = Some(rate.clamp(1.0, 2000.0));
            }
        }
        if let Some(chars) =
            env_first(&["ZCODE_RUNE_DEMO_CHUNK_CHARS"]).and_then(|v| v.parse::<u32>().ok())
        {
            cfg.demo_chunk_chars = Some(chars.max(1));
        }
        if let Some(ms) =
            env_first(&["ZCODE_RUNE_DEMO_AUTO_APPROVE_MS"]).and_then(|v| v.parse::<u64>().ok())
        {
            cfg.demo_auto_approve_ms = Some(ms);
        }
        if let Some(dir) = env_first(&["ZCODE_RUNE_LIVE_DATA_DIR", "ZCODE_RUNE_BRIDGE_DATA_DIR"]) {
            cfg.live_data_dir = Some(PathBuf::from(dir));
        }
        cfg.initial_session = env_first(&["ZCODE_RUNE_INITIAL_SESSION", "ZCODE_RUNE_SESSION"]);
        cfg.initial_theme = env_first(&["ZCODE_RUNE_INITIAL_THEME", "ZCODE_RUNE_THEME"]);
        cfg.initial_locale = env_first(&["ZCODE_RUNE_INITIAL_LOCALE", "ZCODE_RUNE_LOCALE"]);
        cfg
    }

    /// Overlay explicit args (as if from `argv[1..]`); useful for tests.
    pub fn apply_args(&mut self, args: &[String]) {
        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            let (flag, inline) = match arg.split_once('=') {
                Some((k, v)) if k.starts_with("--") => (k, Some(v.to_string())),
                _ => (arg, None),
            };
            match flag {
                "--demo" => self.mode = BridgeMode::Demo,
                "--live" => self.mode = BridgeMode::Live,
                "--no-bridge" | "--offline" => self.mode = BridgeMode::NoBridge,
                "--bridge" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        if let Some(mode) = parse_mode(&v) {
                            self.mode = mode;
                        }
                    }
                }
                "--demo-rate" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        if let Ok(rate) = v.parse::<f64>() {
                            if rate.is_finite() {
                                self.demo_rate = Some(rate.clamp(1.0, 2000.0));
                            }
                        }
                    }
                }
                "--demo-chunk-chars" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        if let Ok(chars) = v.parse::<u32>() {
                            self.demo_chunk_chars = Some(chars.max(1));
                        }
                    }
                }
                "--demo-auto-approve-ms" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        if let Ok(ms) = v.parse::<u64>() {
                            self.demo_auto_approve_ms = Some(ms);
                        }
                    }
                }
                "--zcode-root" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        self.zcode_root = Some(PathBuf::from(v));
                    }
                }
                "--bridge-entry" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        self.bridge_entry = Some(PathBuf::from(v));
                    }
                }
                "--node" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        self.node_bin = v;
                    }
                }
                "--live-data-dir" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        self.live_data_dir = Some(PathBuf::from(v));
                    }
                }
                "--zcode-session" | "--initial-session" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        self.initial_session = non_empty(v);
                    }
                }
                "--zcode-theme" | "--initial-theme" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        self.initial_theme = non_empty(v);
                    }
                }
                "--zcode-locale" | "--initial-locale" => {
                    if let Some(v) = take_arg(args, &mut i, inline) {
                        self.initial_locale = non_empty(v);
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// Default bridge entry: env override, then `<repo>/bridge/index.mjs`.
    pub fn resolved_entry(&self) -> PathBuf {
        if let Some(entry) = &self.bridge_entry {
            return entry.clone();
        }
        if let Ok(entry) = std::env::var("ZCODE_RUNE_BRIDGE_ENTRY") {
            if !entry.trim().is_empty() {
                return PathBuf::from(entry);
            }
        }
        #[cfg(feature = "embedded-runtime")]
        if self.zcode_root.is_none() {
            if let Ok(root) = extract_embedded_runtime() {
                let entry = root.join("bridge.cjs");
                if entry.is_file() {
                    return entry;
                }
            }
        }
        default_bridge_entry()
    }

    pub fn effective_zcode_root(&self) -> PathBuf {
        self.zcode_root.clone().unwrap_or_else(default_zcode_root)
    }
}

fn node_executable_name() -> &'static str {
    if cfg!(windows) { "node.exe" } else { "node" }
}

fn find_node_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Node 24 candidates bundled beside/inside the executable (package layout contract).
fn bundled_node_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    let node_name = node_executable_name();
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(unused_mut))]
    let mut candidates = vec![
        exe_dir.join(node_name),
        exe_dir.join("runtime").join(node_name),
    ];
    #[cfg(target_os = "macos")]
    {
        let resources = exe_dir.join("..").join("Resources");
        candidates.push(resources.join("node"));
        candidates.push(resources.join("runtime").join("node"));
    }
    #[cfg(target_os = "linux")]
    {
        let parent = exe_dir.join("..");
        candidates.push(parent.join("lib").join("zcode-rune").join("node"));
        candidates.push(parent.join("share").join("zcode-rune").join("node"));
    }
    candidates
}

/// Resolve Node in release contract order:
/// 1. explicit `--node` / `ZCODE_RUNE_NODE` (stored in `config.node_bin`),
/// 2. bundled beside/inside package, 3. `node` on PATH,
/// 4. common OS install paths, 5. bare `"node"` fallback (spawn error includes a hint).
fn resolve_node_bin(config: &BridgeConfig) -> PathBuf {
    let explicit = config.node_bin.trim();
    if !explicit.is_empty() {
        return PathBuf::from(explicit);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            for candidate in bundled_node_candidates(exe_dir) {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    if let Some(found) = find_node_in_path(node_executable_name()) {
        return found;
    }
    #[cfg(target_os = "macos")]
    {
        for path in ["/opt/homebrew/bin/node", "/usr/local/bin/node"] {
            let candidate = PathBuf::from(path);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(program_files) = std::env::var("ProgramFiles") {
            let trimmed = program_files.trim();
            if !trimmed.is_empty() {
                let candidate = PathBuf::from(trimmed).join("nodejs").join("node.exe");
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let trimmed = local_app_data.trim();
            if !trimmed.is_empty() {
                let candidate = PathBuf::from(trimmed)
                    .join("Programs")
                    .join("nodejs")
                    .join("node.exe");
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("node")
}

fn take_arg(args: &[String], i: &mut usize, inline: Option<String>) -> Option<String> {
    inline.or_else(|| {
        if *i + 1 < args.len() {
            *i += 1;
            Some(args[*i].clone())
        } else {
            None
        }
    })
}

fn non_empty(v: String) -> Option<String> {
    let trimmed = v.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn zcrpack_invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message.into())
}

fn validate_zcrpack_path(path: &str) -> io::Result<()> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains('\0')
        || path == ".ready"
    {
        return Err(zcrpack_invalid(format!(
            "invalid runtime pack path: {path:?}"
        )));
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(zcrpack_invalid(format!(
                "invalid runtime pack path: {path:?}"
            )));
        }
    }
    Ok(())
}

/// Unpack a `ZCRPACK1` archive (docs/runtime-pack.md) into `base/<tag>/`.
///
/// The archive is fully validated before touching the filesystem (magic,
/// bounds, UTF-8 paths, no absolute paths / `..` / backslashes). Files are
/// written to a `<tag>.tmp.<pid>` staging directory, Unix modes are restored
/// with `mode & 0o7777`, a `.ready` marker is written last, and the staging
/// directory is atomically renamed into place. When `<tag>/.ready` already
/// exists the unpack is skipped and the existing directory is returned.
pub fn unpack_zcrpack1_into(raw: &[u8], base: &Path, tag: &str) -> io::Result<PathBuf> {
    if tag.is_empty() || tag == "." || tag == ".." || tag.contains('/') || tag.contains('\\') {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("invalid runtime pack tag: {tag:?}"),
        ));
    }
    if raw.len() < 12 || &raw[..8] != b"ZCRPACK1" {
        return Err(zcrpack_invalid("invalid ZCRPACK1 magic"));
    }
    let target = base.join(tag);
    if target.join(".ready").is_file() {
        return Ok(target);
    }
    let count = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
    let mut entries: Vec<(String, u32, std::ops::Range<usize>)> = Vec::new();
    entries
        .try_reserve(count.min(4096))
        .map_err(|_| zcrpack_invalid("ZCRPACK1 entry count too large"))?;
    let mut pos = 12usize;
    for _ in 0..count {
        if raw.len().saturating_sub(pos) < 4 {
            return Err(zcrpack_invalid("truncated ZCRPACK1 entry path length"));
        }
        let path_len =
            u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
        pos += 4;
        let header_end = pos
            .checked_add(path_len)
            .and_then(|value| value.checked_add(12))
            .ok_or_else(|| zcrpack_invalid("ZCRPACK1 entry header overflow"))?;
        if header_end > raw.len() {
            return Err(zcrpack_invalid("truncated ZCRPACK1 entry header"));
        }
        let path = std::str::from_utf8(&raw[pos..pos + path_len])
            .map_err(|_| zcrpack_invalid("ZCRPACK1 path is not valid UTF-8"))?
            .to_string();
        validate_zcrpack_path(&path)?;
        pos += path_len;
        let mode = u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]);
        pos += 4;
        let data_len_u64 = u64::from_le_bytes([
            raw[pos],
            raw[pos + 1],
            raw[pos + 2],
            raw[pos + 3],
            raw[pos + 4],
            raw[pos + 5],
            raw[pos + 6],
            raw[pos + 7],
        ]);
        pos += 8;
        let data_len = usize::try_from(data_len_u64)
            .map_err(|_| zcrpack_invalid("ZCRPACK1 entry data length overflow"))?;
        let data_end = pos
            .checked_add(data_len)
            .ok_or_else(|| zcrpack_invalid("ZCRPACK1 entry data length overflow"))?;
        if data_end > raw.len() {
            return Err(zcrpack_invalid("truncated ZCRPACK1 entry data"));
        }
        entries.push((path, mode, pos..data_end));
        pos = data_end;
    }
    if pos != raw.len() {
        return Err(zcrpack_invalid("trailing bytes after ZCRPACK1 entries"));
    }

    fs::create_dir_all(base)?;
    let stage = base.join(format!("{tag}.tmp.{}", std::process::id()));
    if stage.is_dir() {
        let _ = fs::remove_dir_all(&stage);
    } else if stage.exists() {
        let _ = fs::remove_file(&stage);
    }
    let build = (|| -> io::Result<()> {
        fs::create_dir_all(&stage)?;
        for (path, mode, range) in &entries {
            let dest = stage.join(path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&dest, &raw[range.clone()])?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                // 安全修复：只保留普通文件或可执行文件权限，剥离 setuid/setgid/sticky 位，避免提权与特殊位继承。
                let safe_mode = if (mode & 0o111) != 0 { 0o755 } else { 0o644 };
                fs::set_permissions(&dest, fs::Permissions::from_mode(safe_mode))?;
            }
            #[cfg(not(unix))]
            {
                let _ = mode;
            }
        }
        fs::write(stage.join(".ready"), b"ready\n")?;
        Ok(())
    })();
    if let Err(err) = build {
        let _ = fs::remove_dir_all(&stage);
        return Err(err);
    }
    match fs::rename(&stage, &target) {
        Ok(()) => Ok(target),
        Err(first) => {
            if target.join(".ready").is_file() {
                let _ = fs::remove_dir_all(&stage);
                return Ok(target);
            }
            let cleanup = if target.is_dir() {
                fs::remove_dir_all(&target)
            } else if target.exists() {
                fs::remove_file(&target)
            } else {
                Ok(())
            };
            match cleanup.and_then(|_| fs::rename(&stage, &target)) {
                Ok(()) => Ok(target),
                Err(second) => {
                    let _ = fs::remove_dir_all(&stage);
                    if target.join(".ready").is_file() {
                        Ok(target)
                    } else {
                        Err(io::Error::new(
                            second.kind(),
                            format!(
                                "failed to atomically install runtime pack into {}: {first}; retry: {second}",
                                target.display()
                            ),
                        ))
                    }
                }
            }
        }
    }
}

#[cfg(feature = "embedded-runtime")]
const EMBEDDED_RUNTIME_PACK: &[u8] = include_bytes!(env!("ZCODE_RUNE_RUNTIME_PACK_ABS"));

#[cfg(feature = "embedded-runtime")]
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(feature = "embedded-runtime")]
fn runtime_pack_version(raw: &[u8]) -> Option<String> {
    if raw.len() < 12 || &raw[..8] != b"ZCRPACK1" {
        return None;
    }
    let count = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
    let mut pos = 12usize;
    for _ in 0..count {
        if raw.len().saturating_sub(pos) < 4 {
            return None;
        }
        let path_len =
            u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
        pos += 4;
        let path_end = pos.checked_add(path_len)?;
        let header_end = path_end.checked_add(12)?;
        if header_end > raw.len() {
            return None;
        }
        let path = std::str::from_utf8(&raw[pos..path_end]).ok()?;
        pos = path_end;
        let _mode = u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]);
        pos += 4;
        let data_len = usize::try_from(u64::from_le_bytes([
            raw[pos],
            raw[pos + 1],
            raw[pos + 2],
            raw[pos + 3],
            raw[pos + 4],
            raw[pos + 5],
            raw[pos + 6],
            raw[pos + 7],
        ]))
        .ok()?;
        pos += 8;
        let data_end = pos.checked_add(data_len)?;
        if data_end > raw.len() {
            return None;
        }
        if path == "package.json" {
            if let Ok(value) = serde_json::from_slice::<Value>(&raw[pos..data_end]) {
                if let Some(version) = value.get("version").and_then(Value::as_str) {
                    let trimmed = version.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
        pos = data_end;
    }
    None
}

/// 查找已完整解包且内容哈希匹配的 `runtime-<version>-<hash>/` 目录。
/// 只接受普通目录（不跟随符号链接），要求 `.ready` 与 `bridge.cjs` 同时存在；
/// 多个匹配时按目录名取最大者，保证结果确定。
#[cfg_attr(not(any(test, feature = "embedded-runtime")), allow(dead_code))]
fn find_cached_runtime_dir(base: &Path, hash: u64) -> Option<PathBuf> {
    let suffix = format!("-{hash:016x}");
    let mut best: Option<(String, PathBuf)> = None;
    for entry in fs::read_dir(base).ok()?.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name_text) = name.to_str() else {
            continue;
        };
        if !name_text.starts_with("runtime-") || !name_text.ends_with(&suffix) {
            continue;
        }
        let path = entry.path();
        if !path.join(".ready").is_file() || !path.join("bridge.cjs").is_file() {
            continue;
        }
        if best
            .as_ref()
            .map_or(true, |(best_name, _)| name_text > best_name.as_str())
        {
            best = Some((name_text.to_string(), path));
        }
    }
    best.map(|(_, path)| path)
}

#[cfg(feature = "embedded-runtime")]
fn extract_embedded_runtime() -> io::Result<PathBuf> {
    static CACHE: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
    let result = CACHE.get_or_init(|| {
        let hash = fnv1a64(EMBEDDED_RUNTIME_PACK);
        let base = embedded_bridge_cache_base();
        // 优化：缓存目录名带内容哈希，命中已解包目录时直接复用，跳过每次启动约 66ms
        // 的整包 zstd 解压（包内容变化时哈希改变，不会误用旧目录）。
        if let Some(cached) = find_cached_runtime_dir(&base, hash) {
            return Ok(cached);
        }
        // 安全修复：显式限制解压输出上限为 256 MiB，避免损坏/恶意压缩包造成解压炸弹耗尽内存。
        let decompressed = rune_zstd::decompress_limit(EMBEDDED_RUNTIME_PACK, 256 * 1024 * 1024)
            .map_err(|err| format!("failed to decompress embedded runtime pack: {err}"))?;
        let version = runtime_pack_version(&decompressed)
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let tag = format!("runtime-{version}-{hash:016x}");
        unpack_zcrpack1_into(&decompressed, &base, &tag).map_err(|err| {
            format!(
                "failed to unpack embedded runtime pack into {}: {err}",
                base.join(&tag).display()
            )
        })
    });
    match result {
        Ok(path) => Ok(path.clone()),
        Err(message) => Err(io::Error::other(message.clone())),
    }
}
/// Embedded Node bridge sources (~155 KiB) so a standalone copied binary works
/// without the source checkout present (e.g. installed in `~/.local/bin`).
const EMBEDDED_BRIDGE_FILES: &[(&str, &str)] = &[
    ("package.json", include_str!("../bridge/package.json")),
    ("index.mjs", include_str!("../bridge/index.mjs")),
    ("src/ndjson.mjs", include_str!("../bridge/src/ndjson.mjs")),
    ("src/demo.mjs", include_str!("../bridge/src/demo.mjs")),
    ("src/m3-demo.mjs", include_str!("../bridge/src/m3-demo.mjs")),
    ("src/live.mjs", include_str!("../bridge/src/live.mjs")),
    ("src/m3-live.mjs", include_str!("../bridge/src/m3-live.mjs")),
];

fn embedded_bridge_tag() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (rel, content) in EMBEDDED_BRIDGE_FILES {
        for &b in rel
            .as_bytes()
            .iter()
            .chain(&[0u8])
            .chain(content.as_bytes())
            .chain(&[0xffu8])
        {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("bridge-{}-{hash:016x}", env!("CARGO_PKG_VERSION"))
}

fn embedded_bridge_cache_base() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("zcode-rune");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(".cache").join("zcode-rune");
        }
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let trimmed = local_app_data.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("zcode-rune");
        }
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let trimmed = user_profile.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(".cache").join("zcode-rune");
        }
    }
    // 安全修复：HOME/XDG_CACHE_HOME/LOCALAPPDATA/USERPROFILE 都缺失时不再使用可预测的共享 /tmp/zcode-rune，
    // 改为按进程 PID 隔离的私有目录并以 0700 创建，避免其他本地用户预置缓存文件。
    let base = std::env::temp_dir().join(format!("zcode-rune-{}", std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let _ = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&base);
        let _ = std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    {
        let _ = std::fs::create_dir_all(&base);
    }
    base
}

/// Atomically materialize embedded bridge files under `base/<tag>/` if absent.
fn materialize_embedded_bridge_into(base: &Path) -> io::Result<PathBuf> {
    let tag = embedded_bridge_tag();
    let target = base.join(&tag);
    let entry = target.join("index.mjs");
    if entry.is_file()
        && target.join("src").join("live.mjs").is_file()
        && target.join("src").join("m3-live.mjs").is_file()
        && target.join("src").join("m3-demo.mjs").is_file()
    {
        return Ok(entry);
    }
    fs::create_dir_all(base)?;
    let stage = base.join(format!("{tag}.tmp.{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage);
    for (rel, content) in EMBEDDED_BRIDGE_FILES {
        let dest = stage.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&dest, content.as_bytes())?;
    }
    match fs::rename(&stage, &target) {
        Ok(()) => Ok(entry),
        Err(err) => {
            let _ = fs::remove_dir_all(&stage);
            if entry.is_file()
                && target.join("src").join("live.mjs").is_file()
                && target.join("src").join("m3-live.mjs").is_file()
                && target.join("src").join("m3-demo.mjs").is_file()
            {
                Ok(entry)
            } else {
                Err(err)
            }
        }
    }
}

/// Default ZCode checkout: env `ZCODE_ROOT`/`ZCODE_RUNE_ZCODE_ROOT`, sibling
/// `../ZCode`, then `$HOME/ZCode` or `%USERPROFILE%\ZCode`.
pub fn default_zcode_root() -> PathBuf {
    if let Ok(root) =
        std::env::var("ZCODE_ROOT").or_else(|_| std::env::var("ZCODE_RUNE_ZCODE_ROOT"))
    {
        if !root.trim().is_empty() {
            return PathBuf::from(root);
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(parent) = manifest.parent() {
        let sibling = parent.join("ZCode");
        if sibling.exists() {
            return sibling;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("ZCode");
        }
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let trimmed = user_profile.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("ZCode");
        }
    }
    PathBuf::from("ZCode")
}

/// Default bridge entrypoint: source checkout `bridge/index.mjs`, executable
/// sibling/share `bridge/index.mjs`, or lazily extracted embedded bridge.
pub fn default_bridge_entry() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let index = manifest.join("bridge").join("index.mjs");
    if index.is_file() {
        return index;
    }
    let src_main = manifest.join("bridge").join("src").join("main.mjs");
    if src_main.is_file() {
        return src_main;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("bridge").join("index.mjs");
            if sibling.is_file() {
                return sibling;
            }
            if let Some(prefix) = dir.parent() {
                let share = prefix
                    .join("share")
                    .join("zcode-rune")
                    .join("bridge")
                    .join("index.mjs");
                if share.is_file() {
                    return share;
                }
            }
        }
    }
    let base = embedded_bridge_cache_base();
    if let Ok(extracted) = materialize_embedded_bridge_into(&base) {
        return extracted;
    }
    index
}

/// One item produced by the bridge reader threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeOutput {
    /// One stdout line (NDJSON frame, without trailing newline).
    Line(String),
    /// One stderr line (also kept in the bounded stderr ring).
    Stderr(String),
    /// stdout closed (bridge exited or crashed).
    Closed,
}

/// Handle to a spawned bridge process. Create with `spawn`, attach a Rune
/// waker with `set_waker`, then drain stdout lines on the UI thread.
pub struct BridgeClient {
    config: BridgeConfig,
    mode: BridgeMode,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    tx: Sender<BridgeOutput>,
    rx: Receiver<BridgeOutput>,
    stderr: Arc<Mutex<VecDeque<String>>>,
    waker: WakerSlot,
    threads: Vec<JoinHandle<()>>,
    next_id: u64,
    pending: HashMap<u64, String>,
    exited: Option<i32>,
    closed: bool,
    started_at: Instant,
}

impl BridgeClient {
    /// Spawn the Node bridge described by `config`. `BridgeMode::NoBridge`
    /// returns an inert client without spawning anything.
    pub fn spawn(config: BridgeConfig) -> io::Result<Self> {
        let mode = config.mode;
        let (tx, rx) = mpsc::channel::<BridgeOutput>();
        let stderr: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let waker: WakerSlot = Arc::new(Mutex::new(None));

        if mode == BridgeMode::NoBridge {
            return Ok(Self {
                mode,
                child: None,
                stdin: None,
                tx,
                rx,
                stderr,
                waker,
                threads: Vec::new(),
                next_id: 1,
                pending: HashMap::new(),
                exited: None,
                closed: true,
                started_at: Instant::now(),
                config,
            });
        }

        #[cfg(feature = "embedded-runtime")]
        let embedded_runtime_root = if config.bridge_entry.is_none() && config.zcode_root.is_none()
        {
            Some(extract_embedded_runtime()?)
        } else {
            None
        };
        #[cfg(not(feature = "embedded-runtime"))]
        let embedded_runtime_root: Option<PathBuf> = None;
        let entry = match &embedded_runtime_root {
            Some(root) => root.join("bridge.cjs"),
            None => config.resolved_entry(),
        };
        if !entry.exists() {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                format!("bridge entry not found: {}", entry.display()),
            ));
        }
        let node_bin = resolve_node_bin(&config);
        let node_bin_label = node_bin.to_string_lossy().into_owned();
        let mut cmd = Command::new(node_bin.as_path());
        cmd.arg(&entry);
        // Prepend the resolved Node directory so `#!/usr/bin/env node` children reuse bundled Node 24.
        if let Some(parent) = node_bin.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            let current_path = std::env::var_os("PATH").unwrap_or_default();
            let mut dirs = vec![parent.to_path_buf()];
            dirs.extend(std::env::split_paths(&current_path));
            if let Ok(joined) = std::env::join_paths(dirs) {
                cmd.env("PATH", joined);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        // 优化：为 Node 启用字节码编译缓存，降低每次启动编译 bridge.cjs / zcode.cjs
        // 大包的耗时；用户显式设置了缓存目录或禁用缓存时保持原样。
        if std::env::var_os("NODE_COMPILE_CACHE").is_none()
            && std::env::var_os("NODE_DISABLE_COMPILE_CACHE").is_none()
        {
            let compile_cache_dir = embedded_bridge_cache_base().join("node-compile-cache");
            if fs::create_dir_all(&compile_cache_dir).is_ok() {
                cmd.env("NODE_COMPILE_CACHE", &compile_cache_dir);
            }
        }
        match mode {
            BridgeMode::Demo => {
                cmd.arg("--demo");
            }
            BridgeMode::Live => {
                cmd.arg("--live");
                if embedded_runtime_root.is_none() {
                    cmd.arg("--zcode-root").arg(config.effective_zcode_root());
                }
            }
            BridgeMode::NoBridge => {}
        }
        if let Some(runtime_root) = &embedded_runtime_root {
            cmd.arg("--zcode-root").arg(runtime_root);
            cmd.arg("--zcode-cli").arg(runtime_root.join("zcode.cjs"));
            cmd.arg("--provider-config").arg(
                runtime_root
                    .join("config")
                    .join("provider")
                    .join("zcode-builtin.json"),
            );
            #[cfg(windows)]
            {
                // Windows 下 ZCodeAgentProcessManager 依赖 zcode-runtime-host.exe（Job Object 宿主）
                // 拉起 zcode.cjs；指向已解包的 runtime-pack 路径（同时支持用户显式环境变量覆盖）。
                if std::env::var_os("ZCODE_SERVER_RUNTIME_ROOT").is_none() {
                    cmd.env("ZCODE_SERVER_RUNTIME_ROOT", runtime_root);
                }
                if std::env::var_os("ZCODE_RUNTIME_HOST_PATH").is_none() {
                    let helper = runtime_root
                        .join("tools")
                        .join("runtime-host")
                        .join("zcode-runtime-host.exe");
                    if helper.is_file() {
                        cmd.env("ZCODE_RUNTIME_HOST_PATH", helper);
                    }
                }
            }
        }
        if let Some(rate) = config.demo_rate {
            cmd.arg("--demo-rate").arg(format!("{rate}"));
        }
        if let Some(chars) = config.demo_chunk_chars {
            cmd.arg("--demo-chunk-chars").arg(chars.to_string());
        }
        if let Some(ms) = config.demo_auto_approve_ms {
            cmd.arg("--demo-auto-approve-ms").arg(ms.to_string());
        }

        let cwd = if let Some(runtime_root) = &embedded_runtime_root {
            runtime_root.clone()
        } else {
            match mode {
                BridgeMode::Live => config.effective_zcode_root(),
                _ => entry
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(embedded_bridge_cache_base),
            }
        };
        if cwd.exists() {
            cmd.current_dir(&cwd);
        }
        cmd.env("ZCODE_RUNE_BRIDGE_MODE", mode.as_str());
        if let Some(runtime_root) = &embedded_runtime_root {
            let node_modules = runtime_root.join("node_modules");
            let node_path = match std::env::var_os("NODE_PATH").filter(|value| !value.is_empty()) {
                Some(existing) => {
                    let mut paths = vec![node_modules.clone()];
                    paths.extend(std::env::split_paths(&existing));
                    std::env::join_paths(paths)
                        .unwrap_or_else(|_| node_modules.clone().into_os_string())
                }
                None => node_modules.clone().into_os_string(),
            };
            cmd.env("NODE_PATH", node_path);
        }
        if let Some(root) = &config.zcode_root {
            cmd.env("ZCODE_ROOT", root)
                .env("ZCODE_RUNE_ZCODE_ROOT", root);
        }
        if mode == BridgeMode::Live {
            let root = embedded_runtime_root
                .clone()
                .unwrap_or_else(|| config.effective_zcode_root());
            cmd.env("ZCODE_ROOT", &root)
                .env("ZCODE_RUNE_ZCODE_ROOT", &root);
            if let Some(dir) = &config.live_data_dir {
                cmd.env("HOME", dir);
                cmd.env("ZCODE_DATA_BASE_DIR", dir);
            }
        }
        if let Some(v) = &config.initial_session {
            cmd.env("ZCODE_RUNE_INITIAL_SESSION", v);
        }
        if let Some(v) = &config.initial_theme {
            cmd.env("ZCODE_RUNE_INITIAL_THEME", v);
        }
        if let Some(v) = &config.initial_locale {
            cmd.env("ZCODE_RUNE_INITIAL_LOCALE", v);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|err| {
            io::Error::new(
                err.kind(),
                format!(
                    "failed to spawn {node_bin_label} {}: {err}; Node.js 24+ is required (pass --node <path> or set ZCODE_RUNE_NODE, or bundle Node 24 beside the executable)",
                    entry.display()
                ),
            )
        })?;
        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("bridge stdout pipe unavailable"))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("bridge stderr pipe unavailable"))?;

        let mut threads = Vec::new();
        {
            let tx = tx.clone();
            let waker = Arc::clone(&waker);
            let handle = thread::Builder::new()
                .name("zcode-bridge-stdout".into())
                .spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines() {
                        match line {
                            Ok(line) => {
                                if line.trim().is_empty() {
                                    continue;
                                }
                                let sent = tx.send(BridgeOutput::Line(line)).is_ok();
                                wake(&waker);
                                if !sent {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let _ = tx.send(BridgeOutput::Closed);
                    wake(&waker);
                })
                .map_err(|err| {
                    io::Error::new(err.kind(), format!("failed to start stdout reader: {err}"))
                })?;
            threads.push(handle);
        }
        {
            let tx_err = tx.clone();
            let waker_err = Arc::clone(&waker);
            let stderr_buf = Arc::clone(&stderr);
            let handle = thread::Builder::new()
                .name("zcode-bridge-stderr".into())
                .spawn(move || {
                    let reader = BufReader::new(stderr_pipe);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Ok(mut guard) = stderr_buf.lock() {
                            if guard.len() >= STDERR_RING_CAPACITY {
                                guard.pop_front();
                            }
                            guard.push_back(line.clone());
                        }
                        let sent = tx_err.send(BridgeOutput::Stderr(line)).is_ok();
                        wake(&waker_err);
                        if !sent {
                            break;
                        }
                    }
                })
                .map_err(|err| {
                    io::Error::new(err.kind(), format!("failed to start stderr reader: {err}"))
                })?;
            threads.push(handle);
        }

        Ok(Self {
            config,
            mode,
            child: Some(child),
            stdin,
            tx,
            rx,
            stderr,
            waker,
            threads,
            next_id: 1,
            pending: HashMap::new(),
            exited: None,
            closed: false,
            started_at: Instant::now(),
        })
    }

    pub fn config(&self) -> &BridgeConfig {
        &self.config
    }

    pub fn mode(&self) -> BridgeMode {
        self.mode
    }

    /// Alias for checking whether a live child process is attached.
    pub fn is_active(&self) -> bool {
        self.mode.is_active() && self.child.is_some()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.id())
    }

    pub fn uptime(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// Attach (or replace) the Rune waker invoked after every stdout/stderr line.
    pub fn set_waker(&mut self, waker: Waker) {
        if let Ok(mut slot) = self.waker.lock() {
            *slot = Some(waker.clone());
        }
        waker();
    }

    pub fn clear_waker(&mut self) {
        if let Ok(mut slot) = self.waker.lock() {
            *slot = None;
        }
    }

    /// Drain all queued stdout/stderr outputs without blocking.
    pub fn drain_output(&mut self) -> Vec<BridgeOutput> {
        let mut out = Vec::new();
        while let Ok(item) = self.rx.try_recv() {
            out.push(item);
        }
        self.poll_exit_into_exited();
        out
    }

    /// Blocking receive with timeout; primarily useful for tests.
    pub fn recv_timeout(&mut self, timeout: Duration) -> Option<BridgeOutput> {
        let item = self.rx.recv_timeout(timeout).ok();
        self.poll_exit_into_exited();
        item
    }

    fn poll_exit_into_exited(&mut self) {
        if self.exited.is_some() {
            return;
        }
        if let Some(child) = self.child.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                self.exited = Some(status.code().unwrap_or(-1));
            }
        }
    }

    /// Process exit code if the bridge has exited.
    pub fn try_exit_code(&mut self) -> Option<i32> {
        self.poll_exit_into_exited();
        self.exited
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exited
    }

    /// Bounded stderr ring contents (oldest first).
    pub fn stderr_lines(&self) -> Vec<String> {
        self.stderr
            .lock()
            .map(|guard| guard.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Last `max` stderr lines (oldest first).
    pub fn stderr_tail(&self, max: usize) -> Vec<String> {
        match self.stderr.lock() {
            Ok(guard) => {
                let skip = guard.len().saturating_sub(max);
                guard.iter().skip(skip).cloned().collect()
            }
            Err(_) => Vec::new(),
        }
    }

    pub fn stderr_text(&self) -> String {
        self.stderr_lines().join("\n")
    }

    pub fn clear_stderr(&self) {
        if let Ok(mut guard) = self.stderr.lock() {
            guard.clear();
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn pending_methods(&self) -> &HashMap<u64, String> {
        &self.pending
    }

    /// Consume and return the method recorded for a response id.
    pub fn take_pending_method(&mut self, id: u64) -> Option<String> {
        self.pending.remove(&id)
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Send a raw request with an arbitrary JSON params value.
    pub fn request_raw(&mut self, method: &str, params: Option<Value>) -> io::Result<u64> {
        if self.mode == BridgeMode::NoBridge {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "bridge is disabled (no-bridge mode)",
            ));
        }
        if self.closed {
            return Err(io::Error::new(
                ErrorKind::BrokenPipe,
                "bridge stdin is closed",
            ));
        }
        let id = self.alloc_id();
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::new(ErrorKind::BrokenPipe, "bridge stdin unavailable"))?;
        let request = ClientRequest {
            id,
            method: method.to_string(),
            params,
        };
        let line = serde_json::to_string(&request)
            .map_err(|err| io::Error::new(ErrorKind::InvalidInput, err))?;
        let write_result = stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .and_then(|_| stdin.flush());
        if let Err(err) = write_result {
            self.closed = true;
            return Err(err);
        }
        self.pending.insert(id, method.to_string());
        Ok(id)
    }

    /// Send a typed request; `params: None` omits the field.
    pub fn request_typed<P: Serialize>(
        &mut self,
        method: &str,
        params: Option<&P>,
    ) -> io::Result<u64> {
        let value = match params {
            Some(p) => Some(
                serde_json::to_value(p)
                    .map_err(|err| io::Error::new(ErrorKind::InvalidInput, err))?,
            ),
            None => None,
        };
        self.request_raw(method, value)
    }

    /// Send a request with no params field at all.
    pub fn request_no_params(&mut self, method: &str) -> io::Result<u64> {
        self.request_raw(method, None)
    }

    // ── Typed request methods (one per bridge protocol method) ──────────────

    pub fn hello(&mut self, params: &HelloParams) -> io::Result<u64> {
        self.request_typed("hello", Some(params))
    }

    pub fn ping(&mut self, params: &PingParams) -> io::Result<u64> {
        self.request_typed("ping", Some(params))
    }

    pub fn projects_list(&mut self, params: &ProjectsListParams) -> io::Result<u64> {
        self.request_typed("projects.list", Some(params))
    }

    pub fn projects_open(&mut self, params: &ProjectsOpenParams) -> io::Result<u64> {
        self.request_typed("projects.open", Some(params))
    }

    pub fn projects_remove(&mut self, params: &ProjectsRemoveParams) -> io::Result<u64> {
        self.request_typed("projects.remove", Some(params))
    }

    pub fn sessions_list(&mut self, params: &SessionsListParams) -> io::Result<u64> {
        self.request_typed("sessions.list", Some(params))
    }

    pub fn sessions_create(&mut self, params: &SessionsCreateParams) -> io::Result<u64> {
        self.request_typed("sessions.create", Some(params))
    }

    pub fn sessions_rename(&mut self, params: &SessionsRenameParams) -> io::Result<u64> {
        self.request_typed("sessions.rename", Some(params))
    }

    pub fn sessions_delete(&mut self, params: &SessionsDeleteParams) -> io::Result<u64> {
        self.request_typed("sessions.delete", Some(params))
    }

    pub fn session_subscribe(&mut self, params: &SessionSubscribeParams) -> io::Result<u64> {
        self.request_typed("session.subscribe", Some(params))
    }

    pub fn session_unsubscribe(&mut self, params: &SessionUnsubscribeParams) -> io::Result<u64> {
        self.request_typed("session.unsubscribe", Some(params))
    }

    pub fn session_send(&mut self, params: &SessionSendParams) -> io::Result<u64> {
        self.request_typed("session.send", Some(params))
    }

    pub fn session_cancel(&mut self, params: &SessionCancelParams) -> io::Result<u64> {
        self.request_typed("session.cancel", Some(params))
    }

    pub fn session_reply_permission(
        &mut self,
        params: &SessionReplyPermissionParams,
    ) -> io::Result<u64> {
        self.request_typed("session.replyPermission", Some(params))
    }

    pub fn models_list(&mut self, params: &ModelsListParams) -> io::Result<u64> {
        self.request_typed("models.list", Some(params))
    }

    pub fn models_select(&mut self, params: &ModelsSelectParams) -> io::Result<u64> {
        self.request_typed("models.select", Some(params))
    }

    pub fn files_list(&mut self, params: &FilesListParams) -> io::Result<u64> {
        self.request_typed("files.list", Some(params))
    }

    pub fn files_read(&mut self, params: &FilesReadParams) -> io::Result<u64> {
        self.request_typed("files.read", Some(params))
    }

    pub fn git_status(&mut self, params: &GitStatusParams) -> io::Result<u64> {
        self.request_typed("git.status", Some(params))
    }

    pub fn git_diff(&mut self, params: &GitDiffParams) -> io::Result<u64> {
        self.request_typed("git.diff", Some(params))
    }

    pub fn demo_configure(&mut self, params: &DemoConfigureParams) -> io::Result<u64> {
        self.request_typed("demo.configure", Some(params))
    }

    pub fn demo_replay(&mut self, params: &DemoReplayParams) -> io::Result<u64> {
        self.request_typed("demo.replay", Some(params))
    }

    pub fn demo_state(&mut self, params: &DemoStateParams) -> io::Result<u64> {
        self.request_typed("demo.state", Some(params))
    }

    // ── Phase 2/3 typed request methods ─────────────────────────────────────

    pub fn terminal_create(&mut self, params: &TerminalCreateParams) -> io::Result<u64> {
        self.request_typed("terminal.create", Some(params))
    }

    pub fn terminal_write(&mut self, params: &TerminalWriteParams) -> io::Result<u64> {
        self.request_typed("terminal.write", Some(params))
    }

    pub fn terminal_resize(&mut self, params: &TerminalResizeParams) -> io::Result<u64> {
        self.request_typed("terminal.resize", Some(params))
    }

    pub fn terminal_dispose(&mut self, params: &TerminalDisposeParams) -> io::Result<u64> {
        self.request_typed("terminal.dispose", Some(params))
    }

    pub fn git_branches(&mut self, params: &GitBranchesParams) -> io::Result<u64> {
        self.request_typed("git.branches", Some(params))
    }

    pub fn git_switch_branch(&mut self, params: &GitSwitchBranchParams) -> io::Result<u64> {
        self.request_typed("git.switchBranch", Some(params))
    }

    pub fn git_stage(&mut self, params: &GitStageParams) -> io::Result<u64> {
        self.request_typed("git.stage", Some(params))
    }

    pub fn git_unstage(&mut self, params: &GitUnstageParams) -> io::Result<u64> {
        self.request_typed("git.unstage", Some(params))
    }

    pub fn git_discard(&mut self, params: &GitDiscardParams) -> io::Result<u64> {
        self.request_typed("git.discard", Some(params))
    }

    pub fn git_commit(&mut self, params: &GitCommitParams) -> io::Result<u64> {
        self.request_typed("git.commit", Some(params))
    }

    pub fn workflow_list_runs(&mut self, params: &WorkflowListRunsParams) -> io::Result<u64> {
        self.request_typed("workflow.listRuns", Some(params))
    }

    pub fn workflow_get_run(&mut self, params: &WorkflowGetRunParams) -> io::Result<u64> {
        self.request_typed("workflow.getRun", Some(params))
    }

    pub fn browser_ext_status(&mut self, params: &BrowserExtStatusParams) -> io::Result<u64> {
        self.request_typed("browserExt.status", Some(params))
    }

    pub fn browser_ext_start(&mut self, params: &BrowserExtStartParams) -> io::Result<u64> {
        self.request_typed("browserExt.start", Some(params))
    }

    pub fn browser_ext_stop(&mut self, params: &BrowserExtStopParams) -> io::Result<u64> {
        self.request_typed("browserExt.stop", Some(params))
    }

    pub fn browser_ext_tabs(&mut self, params: &BrowserExtTabsParams) -> io::Result<u64> {
        self.request_typed("browserExt.tabs", Some(params))
    }

    pub fn auth_status(&mut self, params: &AuthStatusParams) -> io::Result<u64> {
        self.request_typed("auth.status", Some(params))
    }

    pub fn auth_start_oauth(&mut self, params: &AuthStartOAuthParams) -> io::Result<u64> {
        self.request_typed("auth.startOAuth", Some(params))
    }

    pub fn auth_handle_callback(&mut self, params: &AuthHandleCallbackParams) -> io::Result<u64> {
        self.request_typed("auth.handleCallback", Some(params))
    }

    /// Gracefully close stdin, wait briefly for the bridge to exit, then kill.
    pub fn close(&mut self) {
        if self.mode == BridgeMode::NoBridge {
            self.closed = true;
            return;
        }
        // Drop stdin first: the Node bridge treats stdin EOF as shutdown.
        self.stdin.take();
        if let Some(child) = self.child.as_mut() {
            let deadline = Instant::now() + Duration::from_millis(1500);
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        self.exited = Some(status.code().unwrap_or(-1));
                        break;
                    }
                    Ok(None) => {
                        if Instant::now() >= deadline {
                            break;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
            if self.exited.is_none() {
                let _ = child.kill();
                if let Ok(status) = child.wait() {
                    self.exited = Some(status.code().unwrap_or(-1));
                }
            }
        }
        self.child = None;
        self.closed = true;
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        let _ = &self.tx;
    }
}

impl Drop for BridgeClient {
    fn drop(&mut self) {
        self.close();
    }
}

/// Convenience: spawn a demo bridge with default settings.
pub fn spawn_demo(config: BridgeConfig) -> io::Result<BridgeClient> {
    BridgeClient::spawn(BridgeConfig {
        mode: BridgeMode::Demo,
        ..config
    })
}

/// Convenience: spawn a live bridge with default settings.
pub fn spawn_live(config: BridgeConfig) -> io::Result<BridgeClient> {
    BridgeClient::spawn(BridgeConfig {
        mode: BridgeMode::Live,
        ..config
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materialize_embedded_bridge_into_is_atomic_and_idempotent() {
        let base =
            std::env::temp_dir().join(format!("zcode-rune-bridge-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let first = materialize_embedded_bridge_into(&base).expect("extract embedded bridge");
        assert!(first.is_file());
        for (rel, expected) in EMBEDDED_BRIDGE_FILES {
            let got =
                fs::read_to_string(first.parent().unwrap().join(rel)).expect("read extracted");
            assert_eq!(got, *expected, "mismatch for {rel}");
        }
        let second = materialize_embedded_bridge_into(&base).expect("idempotent second call");
        assert_eq!(first, second);
        let _ = fs::remove_dir_all(&base);
    }

    fn zcrpack(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"ZCRPACK1");
        raw.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for (path, mode, data) in entries {
            raw.extend_from_slice(&(path.len() as u32).to_le_bytes());
            raw.extend_from_slice(path.as_bytes());
            raw.extend_from_slice(&mode.to_le_bytes());
            raw.extend_from_slice(&(data.len() as u64).to_le_bytes());
            raw.extend_from_slice(data);
        }
        raw
    }

    #[test]
    fn unpack_zcrpack1_writes_files_modes_and_is_idempotent() {
        let base =
            std::env::temp_dir().join(format!("zcode-rune-zcrpack-test-{}-a", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let raw = zcrpack(&[
            (
                "bridge.cjs",
                0o755,
                b"#!/usr/bin/env node\nconsole.log('ok');\n",
            ),
            (
                "config/provider/zcode-builtin.json",
                0o644,
                b"{\"version\":\"4.2.0\"}\n",
            ),
            ("script.sh", 0o6755, b"#!/bin/sh\n"),
            ("package.json", 0o644, b"{\"version\":\"4.2.0\"}\n"),
        ]);
        let root = unpack_zcrpack1_into(&raw, &base, "runtime-4.2.0-test").expect("unpack");
        assert_eq!(root, base.join("runtime-4.2.0-test"));
        assert_eq!(
            fs::read(root.join("bridge.cjs")).unwrap(),
            b"#!/usr/bin/env node\nconsole.log('ok');\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("config/provider/zcode-builtin.json")).unwrap(),
            "{\"version\":\"4.2.0\"}\n"
        );
        assert!(root.join(".ready").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(root.join("bridge.cjs"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(mode, 0o755);
            // 安全位（setuid/setgid）必须被剥离，仅保留可执行位映射到 0o755。
            assert_eq!(
                fs::metadata(root.join("script.sh"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o7777,
                0o755
            );
            assert_eq!(
                fs::metadata(root.join("package.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o7777,
                0o644
            );
        }
        // `.ready` hit skips rewriting existing files (idempotent).
        fs::write(root.join("bridge.cjs"), b"sentinel").unwrap();
        let root2 = unpack_zcrpack1_into(&raw, &base, "runtime-4.2.0-test").expect("second unpack");
        assert_eq!(root2, root);
        assert_eq!(fs::read(root.join("bridge.cjs")).unwrap(), b"sentinel");
        assert!(
            !base
                .join(format!("runtime-4.2.0-test.tmp.{}", std::process::id()))
                .exists()
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn unpack_zcrpack1_rejects_traversal_and_invalid_paths() {
        let container =
            std::env::temp_dir().join(format!("zcode-rune-zcrpack-test-{}-b", std::process::id()));
        let _ = fs::remove_dir_all(&container);
        let base = container.join("cache");

        let evil = zcrpack(&[("../evil", 0o644, b"boom")]);
        let err = unpack_zcrpack1_into(&evil, &base, "tag").expect_err("reject parent traversal");
        assert_eq!(err.kind(), ErrorKind::InvalidData);
        assert!(!base.join("tag").exists());
        assert!(!container.join("evil").exists());

        let absolute = zcrpack(&[("/abs/path", 0o644, b"boom")]);
        let err = unpack_zcrpack1_into(&absolute, &base, "tag").expect_err("reject absolute path");
        assert_eq!(err.kind(), ErrorKind::InvalidData);

        let backslash = zcrpack(&[("a\\b", 0o644, b"boom")]);
        let err = unpack_zcrpack1_into(&backslash, &base, "tag").expect_err("reject backslash");
        assert_eq!(err.kind(), ErrorKind::InvalidData);

        let bad_magic = zcrpack(&[("ok.txt", 0o644, b"ok")]);
        let mut bad_magic = bad_magic;
        bad_magic[..8].copy_from_slice(b"NOTAPACK");
        let err = unpack_zcrpack1_into(&bad_magic, &base, "tag").expect_err("reject magic");
        assert_eq!(err.kind(), ErrorKind::InvalidData);
        assert!(!base.join("tag").exists());

        let _ = fs::remove_dir_all(&container);
    }

    #[test]
    fn find_cached_runtime_dir_requires_ready_bridge_matching_hash_and_picks_deterministic() {
        let base = std::env::temp_dir().join(format!(
            "zcode-rune-runtime-cache-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let make = |name: &str, ready: bool, bridge: bool| {
            let dir = base.join(name);
            fs::create_dir_all(&dir).unwrap();
            if ready {
                fs::write(dir.join(".ready"), b"ready\n").unwrap();
            }
            if bridge {
                fs::write(dir.join("bridge.cjs"), b"console.log(1);\n").unwrap();
            }
            dir
        };
        let hash = 0x0123_4567_89ab_cdefu64;
        let _old = make(&format!("runtime-4.1.0-{hash:016x}"), true, true);
        let new = make(&format!("runtime-4.2.0-{hash:016x}"), true, true);
        make(&format!("runtime-4.3.0-{hash:016x}"), false, true);
        make(&format!("runtime-4.4.0-{hash:016x}"), true, false);
        make(
            &format!("runtime-4.5.0-{:016x}", hash.wrapping_add(1)),
            true,
            true,
        );
        make("bridge-4.2.0-0123456789abcdef", true, true);
        fs::write(
            base.join(format!("runtime-4.6.0-{hash:016x}")),
            b"not a dir",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let target = make("symlink-target-dir", true, true);
            let _ = symlink(&target, base.join(format!("runtime-9.9.9-{hash:016x}")));
        }
        let found = find_cached_runtime_dir(&base, hash).expect("find cached runtime");
        assert_eq!(
            found, new,
            "按目录名 max 选择并忽略不完整/不匹配/符号链接项"
        );
        assert_eq!(find_cached_runtime_dir(&base, hash.wrapping_add(2)), None);
        assert_eq!(find_cached_runtime_dir(&base.join("missing"), hash), None);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolve_node_bin_prefers_explicit_override_and_bundled_candidate_order() {
        let explicit = BridgeConfig::default().with_node_bin("/custom/node24");
        assert_eq!(resolve_node_bin(&explicit), PathBuf::from("/custom/node24"));
        let dir = Path::new("/opt/zcode-rune/bin");
        let candidates = bundled_node_candidates(dir);
        let node_name = node_executable_name();
        assert_eq!(candidates[0], dir.join(node_name));
        assert_eq!(candidates[1], dir.join("runtime").join(node_name));
        #[cfg(target_os = "macos")]
        {
            assert!(candidates.contains(&dir.join("..").join("Resources").join("node")));
            assert!(
                candidates.contains(
                    &dir.join("..")
                        .join("Resources")
                        .join("runtime")
                        .join("node")
                )
            );
        }
        #[cfg(target_os = "linux")]
        {
            assert!(
                candidates.contains(&dir.join("..").join("lib").join("zcode-rune").join("node"))
            );
            assert!(
                candidates.contains(&dir.join("..").join("share").join("zcode-rune").join("node"))
            );
        }
    }
}
