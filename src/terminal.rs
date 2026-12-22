//! Terminal tab state and minimal PTY control-sequence normalisation.
//!
//! When `has_ghostty_vt` is enabled (Linux x86_64 with cached libghostty-vt), PTY output also
//! feeds the embedded VT core adapted from OpenCode Desktop (`anomalyco/opencode`, MIT).
//!
//! `AnsiLog` handles SGR colour, carriage-return overwrite and erase-line;
//! this module adds screen-clear (`CSI 2J` / `CSI 3J`) and cursor-home
//! (`CSI H` / `CSI f`) filtering, plus tab lifecycle/history helpers.

use rune::TextEdit;
use rune_kit::AnsiLog;

use crate::protocol::TerminalCreateResult;

#[cfg(has_ghostty_vt)]
use std::cell::{Cell, RefCell};
#[cfg(has_ghostty_vt)]
use std::sync::Arc;

#[cfg(has_ghostty_vt)]
const SCROLLBACK_LINES: usize = 10_000;
#[cfg(has_ghostty_vt)]
const DEFAULT_CELL_W_PX: u32 = 8;
#[cfg(has_ghostty_vt)]
const CELL_H_PX: u32 = 18;

/// Fallback shell when the bridge returns an empty shell string.
fn fallback_shell() -> String {
    #[cfg(windows)]
    {
        if let Ok(comspec) = std::env::var("ComSpec") {
            let trimmed = comspec.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if let Ok(root) = std::env::var("SystemRoot") {
            let trimmed = root.trim();
            if !trimmed.is_empty() {
                let powershell = std::path::PathBuf::from(trimmed)
                    .join("System32")
                    .join("WindowsPowerShell")
                    .join("v1.0")
                    .join("powershell.exe");
                if powershell.is_file() {
                    return powershell.to_string_lossy().into_owned();
                }
            }
        }
        "cmd.exe".to_string()
    }
    #[cfg(not(windows))]
    {
        "sh".to_string()
    }
}

/// One terminal tab backed by a Node PTY through the bridge.
pub struct TerminalTab {
    pub id: String,
    pub title: String,
    pub shell: String,
    pub cwd: String,
    pub cols: u32,
    pub rows: u32,
    /// Parsed ANSI log for rendering (`AnsiLogView` / `LogView`).
    pub log: AnsiLog,
    pub exited_code: Option<i32>,
    /// Composer/input line for sending to the PTY.
    pub input: TextEdit,
    pub history: Vec<String>,
    /// Index into `history` while browsing previous commands (`None` = draft).
    pub history_idx: Option<usize>,
    /// Partial CSI sequence held across PTY chunks.
    pending_escape: String,
    /// Real VT100/xterm emulator backed by libghostty-vt (Linux x86_64 when the archive is cached).
    #[cfg(has_ghostty_vt)]
    vt: RefCell<Option<crate::vt::VtCore>>,
    /// Last app appearance pushed into the VT palette (`true` = dark).
    #[cfg(has_ghostty_vt)]
    last_dark: Cell<bool>,
    /// Device-pixel cell size last reported to libghostty-vt (`resize` size-report/mouse grid).
    #[cfg(has_ghostty_vt)]
    cell_px: (u32, u32),
    /// Fractional wheel-line accumulator for smooth trackpad scrolling.
    #[cfg(has_ghostty_vt)]
    scroll_accum: f32,
}

impl TerminalTab {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        shell: impl Into<String>,
        cwd: impl Into<String>,
        cols: u32,
        rows: u32,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            shell: shell.into(),
            cwd: cwd.into(),
            cols: cols.max(1),
            rows: rows.max(1),
            log: AnsiLog::new(),
            exited_code: None,
            input: TextEdit::new(""),
            history: Vec::new(),
            history_idx: None,
            pending_escape: String::new(),
            #[cfg(has_ghostty_vt)]
            vt: RefCell::new(
                crate::vt::VtCore::new(
                    cols.max(1) as u16,
                    rows.max(1) as u16,
                    SCROLLBACK_LINES,
                    crate::vt::TerminalTheme::opencode_dark(),
                )
                .ok(),
            ),
            #[cfg(has_ghostty_vt)]
            last_dark: Cell::new(true),
            #[cfg(has_ghostty_vt)]
            cell_px: (DEFAULT_CELL_W_PX, CELL_H_PX),
            #[cfg(has_ghostty_vt)]
            scroll_accum: 0.0,
        }
    }

    /// Feed raw PTY UTF-8 output. ANSI SGR/CR overwrite is parsed by `AnsiLog`;
    /// `CSI 2J`/`CSI 3J` clear the screen and `CSI H`/`CSI f` (cursor home) are
    /// normalised away. Partial escape sequences are buffered across chunks.
    pub fn push_output(&mut self, data: &str) {
        if data.is_empty() {
            return;
        }
        #[cfg(has_ghostty_vt)]
        if let Some(core) = self.vt.borrow_mut().as_mut() {
            core.feed(data.as_bytes());
        }
        let mut buf = std::mem::take(&mut self.pending_escape);
        buf.push_str(data);
        let mut out = String::new();
        let bytes = buf.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == 0x1b {
                if i + 1 >= bytes.len() {
                    break;
                }
                if bytes[i + 1] == b'[' {
                    let mut j = i + 2;
                    while j < bytes.len() && !(0x40..=0x7e).contains(&bytes[j]) {
                        j += 1;
                    }
                    if j >= bytes.len() {
                        break;
                    }
                    let params = &buf[i + 2..j];
                    match bytes[j] {
                        b'J' if params == "2" || params == "3" => {
                            if !out.is_empty() {
                                self.log.push(&out);
                                out.clear();
                            }
                            self.log.clear();
                        }
                        b'H' | b'f' => {
                            // Minimal screen model: cursor-home is a no-op; drop the sequence.
                        }
                        _ => out.push_str(&buf[i..=j]),
                    }
                    i = j + 1;
                } else {
                    out.push_str(&buf[i..i + 1]);
                    i += 1;
                }
            } else {
                let start = i;
                while i < bytes.len() && bytes[i] != 0x1b {
                    i += 1;
                }
                out.push_str(&buf[start..i]);
            }
        }
        if i < bytes.len() {
            self.pending_escape = buf[i..].to_string();
        }
        if !out.is_empty() {
            self.log.push(&out);
        }
    }

    pub fn mark_exited(&mut self, code: i32) {
        self.exited_code = Some(code);
    }

    pub fn resize(&mut self, cols: u32, rows: u32) {
        self.cols = cols.max(1);
        self.rows = rows.max(1);
        #[cfg(has_ghostty_vt)]
        if let Some(core) = self.vt.borrow_mut().as_mut() {
            core.resize(
                self.cols as u16,
                self.rows as u16,
                self.cell_px.0,
                self.cell_px.1,
            );
        }
    }

    /// Resize the grid with the measured device-pixel cell size. Returns true only when the
    /// character dimensions changed (so the PTY resize RPC is sent once per real resize).
    #[cfg(has_ghostty_vt)]
    pub fn resize_grid(&mut self, cols: u32, rows: u32, cell_w_px: u32, cell_h_px: u32) -> bool {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let cell_px = (cell_w_px.max(1), cell_h_px.max(1));
        let dims_changed = self.cols != cols || self.rows != rows;
        let metrics_changed = self.cell_px != cell_px;
        if dims_changed || metrics_changed {
            self.cols = cols;
            self.rows = rows;
            self.cell_px = cell_px;
            let (cols_u16, rows_u16) = (cols as u16, rows as u16);
            if let Some(core) = self.vt.borrow_mut().as_mut() {
                core.resize(cols_u16, rows_u16, cell_px.0, cell_px.1);
            }
        }
        dims_changed
    }

    pub fn clear(&mut self) {
        self.log.clear();
        self.pending_escape.clear();
        #[cfg(has_ghostty_vt)]
        if let Some(core) = self.vt.borrow_mut().as_mut() {
            core.feed(b"\x1bc");
            let _ = core.take_pty_writes();
        }
    }

    /// Plain text of the log without ANSI escapes.
    pub fn output_text(&self) -> String {
        self.log.plain_text()
    }

    /// Submit the current input line into history and clear the editor.
    pub fn submit_input(&mut self) -> Option<String> {
        let text = self.input.text.trim_end_matches(['\r', '\n']).to_string();
        if text.trim().is_empty() {
            return None;
        }
        if self.history.last().map(String::as_str) != Some(text.as_str()) {
            self.history.push(text.clone());
        }
        self.history_idx = None;
        self.input.clear();
        Some(text)
    }

    /// Replace the input editor with the previous history entry.
    pub fn history_previous(&mut self) -> Option<String> {
        if self.history.is_empty() {
            return None;
        }
        let index = match self.history_idx {
            Some(i) => i.saturating_sub(1),
            None => self.history.len() - 1,
        };
        self.history_idx = Some(index);
        let text = self.history[index].clone();
        self.input.replace_text(text.clone());
        Some(text)
    }

    /// Move to the next history entry (or restore an empty draft past the end).
    pub fn history_next(&mut self) -> Option<String> {
        let index = self.history_idx?;
        if index + 1 < self.history.len() {
            let next = index + 1;
            self.history_idx = Some(next);
            let text = self.history[next].clone();
            self.input.replace_text(text.clone());
            Some(text)
        } else {
            self.history_idx = None;
            self.input.clear();
            None
        }
    }

    // ── Ghostty VT accessors (Linux x86_64 with cached libghostty-vt.a) ──────
    /// Current rendered viewport snapshot from the embedded VT emulator.
    #[cfg(has_ghostty_vt)]
    pub fn terminal_snapshot(&self) -> Option<Arc<crate::vt::TerminalSnapshot>> {
        let mut vt = self.vt.borrow_mut();
        vt.as_mut().map(|core| core.snapshot())
    }

    /// Drain terminal-generated replies (DA/DSR/OSC responses) that must be written back to the PTY.
    #[cfg(has_ghostty_vt)]
    pub fn take_pending_writes(&mut self) -> Vec<u8> {
        let mut vt = self.vt.borrow_mut();
        vt.as_mut()
            .map(|core| core.take_pty_writes())
            .unwrap_or_default()
    }

    /// Push `theme` into the emulator palette and remember which appearance it was.
    #[cfg(has_ghostty_vt)]
    fn apply_terminal_theme(&self, theme: crate::vt::TerminalTheme) {
        self.last_dark.set(theme.dark);
        if let Some(core) = self.vt.borrow_mut().as_mut() {
            core.set_theme(theme);
        }
    }

    /// Update the emulator palette (kept for callers that want ZCode token colours).
    #[cfg(has_ghostty_vt)]
    pub fn set_terminal_theme(&mut self, theme: crate::vt::TerminalTheme) {
        self.apply_terminal_theme(theme);
    }

    /// Follow the app's dark/light appearance, rebuilding the Ghostty palette only on a flip.
    #[cfg(has_ghostty_vt)]
    pub fn sync_terminal_theme(&self, dark: bool) {
        if self.last_dark.get() == dark {
            return;
        }
        let theme = if dark {
            crate::vt::TerminalTheme::opencode_dark()
        } else {
            crate::vt::TerminalTheme::opencode_light()
        };
        self.apply_terminal_theme(theme);
    }

    /// Accumulate wheel delta (points) into whole terminal lines for the viewport.
    #[cfg(has_ghostty_vt)]
    pub fn wheel_scroll_lines(&mut self, dy: f32, step: f32, force_tick: bool) -> isize {
        if !dy.is_finite() || dy == 0.0 || !step.is_finite() || step <= 0.0 {
            return 0;
        }
        let accum = self.scroll_accum + dy;
        let mut lines = (accum / step).trunc() as isize;
        if lines == 0 && force_tick {
            lines = if dy > 0.0 { 1 } else { -1 };
            self.scroll_accum = 0.0;
        } else {
            self.scroll_accum = accum - lines as f32 * step;
        }
        lines
    }

    /// Scroll the viewport (scrollback history, or bottom/top/prompt jumps).
    #[cfg(has_ghostty_vt)]
    pub fn scroll_terminal(&mut self, op: crate::vt::ScrollOp) {
        if let Some(core) = self.vt.borrow_mut().as_mut() {
            core.scroll(op);
        }
    }

    /// Whether the active screen is the alternate screen (vim/htop/less).
    #[cfg(has_ghostty_vt)]
    pub fn is_alt_screen(&self) -> bool {
        self.terminal_snapshot().is_some_and(|snap| snap.alt_screen)
    }

    /// Encode a named key press (used for wheel-to-arrow alternate-screen scrolling).
    #[cfg(has_ghostty_vt)]
    pub fn encode_named_key(&mut self, key: crate::vt::GhosttyKey) -> Vec<u8> {
        let input = crate::vt::KeyInput::press(key);
        self.vt
            .borrow_mut()
            .as_mut()
            .map(|core| core.encode_key(&input))
            .unwrap_or_default()
    }

    /// Encode Rune key text with the terminal's bracketed-paste mode.
    #[cfg(has_ghostty_vt)]
    pub fn encode_paste_text(&mut self, text: &str) -> Vec<u8> {
        let mut vt = self.vt.borrow_mut();
        let Some(core) = vt.as_mut() else {
            return text.as_bytes().to_vec();
        };
        core.encode_paste(text)
    }

    /// Translate a Rune key event into the bytes a real terminal expects (arrows, Esc, Enter,
    /// Tab/Shift+Tab, Backspace, Delete, Home/End, PgUp/PgDn, Ctrl+A..Z, Alt+key, UTF-8) using
    /// Ghostty's key encoder (application cursor / Kitty keyboard / modifyOtherKeys aware).
    #[cfg(has_ghostty_vt)]
    pub fn encode_key_event(
        &mut self,
        ev: &rune::KeyEvent,
        platform: rune::KeyPlatform,
    ) -> Option<Vec<u8>> {
        let input = map_rune_key_event(ev, platform)?;
        let mut vt = self.vt.borrow_mut();
        let core = vt.as_mut()?;
        Some(core.encode_key(&input))
    }
}

#[cfg(has_ghostty_vt)]
fn map_rune_key_event(
    ev: &rune::KeyEvent,
    platform: rune::KeyPlatform,
) -> Option<crate::vt::KeyInput> {
    use crate::vt::{GhosttyKey as G, KeyAction, KeyInput};
    let m = ev.mods;
    let mac = matches!(platform, rune::KeyPlatform::Mac);
    let ctrl = m.ctrl || (!mac && m.cmd && !m.logo);
    let logo = m.logo || (mac && m.cmd && !m.ctrl);
    let (key, text, unshifted) = match &ev.key {
        rune::Key::Enter => (G::Enter, None, Some('\r' as u32)),
        rune::Key::Backspace => (G::Backspace, None, Some(0x7f)),
        rune::Key::Delete => (G::Delete, None, None),
        rune::Key::Tab => (G::Tab, None, Some('\t' as u32)),
        rune::Key::Escape => (G::Escape, None, Some(0x1b)),
        rune::Key::Up => (G::ArrowUp, None, None),
        rune::Key::Down => (G::ArrowDown, None, None),
        rune::Key::Left => (G::ArrowLeft, None, None),
        rune::Key::Right => (G::ArrowRight, None, None),
        rune::Key::Home => (G::Home, None, None),
        rune::Key::End => (G::End, None, None),
        rune::Key::PageUp => (G::PageUp, None, None),
        rune::Key::PageDown => (G::PageDown, None, None),
        rune::Key::Insert => (G::Insert, None, None),
        rune::Key::Function(n) if (1..=12).contains(n) => (F_KEYS[usize::from(*n) - 1], None, None),
        rune::Key::Pause => (G::Unidentified, None, None),
        rune::Key::Command(c) => {
            let (gk, base_cp) = char_to_ghostty_key(*c);
            (gk, None, Some(base_cp))
        }
        rune::Key::Text(s) if !s.is_empty() => {
            let mut chars = s.chars();
            let first = chars.next()?;
            if chars.next().is_none() {
                let folded = if ctrl {
                    match first {
                        '\0' => ' ',
                        '\u{01}'..='\u{1a}' => char::from(first as u8 + 0x60),
                        _ => first,
                    }
                } else {
                    first
                };
                let (gk, base_cp) = char_to_ghostty_key(folded);
                let txt = (!ctrl && !m.alt && !logo).then(|| s.clone());
                (gk, txt, Some(base_cp))
            } else {
                (G::Unidentified, Some(s.clone()), Some(first as u32))
            }
        }
        _ => return None,
    };
    Some(KeyInput {
        key,
        action: KeyAction::Press,
        shift: m.shift,
        ctrl,
        alt: m.alt,
        cmd: logo,
        text,
        unshifted_codepoint: unshifted,
    })
}

#[cfg(has_ghostty_vt)]
const F_KEYS: [crate::vt::GhosttyKey; 12] = [
    crate::vt::GhosttyKey::F1,
    crate::vt::GhosttyKey::F2,
    crate::vt::GhosttyKey::F3,
    crate::vt::GhosttyKey::F4,
    crate::vt::GhosttyKey::F5,
    crate::vt::GhosttyKey::F6,
    crate::vt::GhosttyKey::F7,
    crate::vt::GhosttyKey::F8,
    crate::vt::GhosttyKey::F9,
    crate::vt::GhosttyKey::F10,
    crate::vt::GhosttyKey::F11,
    crate::vt::GhosttyKey::F12,
];

#[cfg(has_ghostty_vt)]
const LETTERS: [crate::vt::GhosttyKey; 26] = [
    crate::vt::GhosttyKey::A,
    crate::vt::GhosttyKey::B,
    crate::vt::GhosttyKey::C,
    crate::vt::GhosttyKey::D,
    crate::vt::GhosttyKey::E,
    crate::vt::GhosttyKey::F,
    crate::vt::GhosttyKey::G,
    crate::vt::GhosttyKey::H,
    crate::vt::GhosttyKey::I,
    crate::vt::GhosttyKey::J,
    crate::vt::GhosttyKey::K,
    crate::vt::GhosttyKey::L,
    crate::vt::GhosttyKey::M,
    crate::vt::GhosttyKey::N,
    crate::vt::GhosttyKey::O,
    crate::vt::GhosttyKey::P,
    crate::vt::GhosttyKey::Q,
    crate::vt::GhosttyKey::R,
    crate::vt::GhosttyKey::S,
    crate::vt::GhosttyKey::T,
    crate::vt::GhosttyKey::U,
    crate::vt::GhosttyKey::V,
    crate::vt::GhosttyKey::W,
    crate::vt::GhosttyKey::X,
    crate::vt::GhosttyKey::Y,
    crate::vt::GhosttyKey::Z,
];

#[cfg(has_ghostty_vt)]
const DIGITS: [crate::vt::GhosttyKey; 10] = [
    crate::vt::GhosttyKey::Digit0,
    crate::vt::GhosttyKey::Digit1,
    crate::vt::GhosttyKey::Digit2,
    crate::vt::GhosttyKey::Digit3,
    crate::vt::GhosttyKey::Digit4,
    crate::vt::GhosttyKey::Digit5,
    crate::vt::GhosttyKey::Digit6,
    crate::vt::GhosttyKey::Digit7,
    crate::vt::GhosttyKey::Digit8,
    crate::vt::GhosttyKey::Digit9,
];

#[cfg(has_ghostty_vt)]
const SHIFTED_DIGITS: &str = ")!@#$%^&*(";

#[cfg(has_ghostty_vt)]
fn char_to_ghostty_key(ch: char) -> (crate::vt::GhosttyKey, u32) {
    use crate::vt::GhosttyKey as G;
    let lower = ch.to_ascii_lowercase();
    if lower.is_ascii_lowercase() {
        return (LETTERS[usize::from(lower as u8 - b'a')], lower as u32);
    }
    if let Some(d) = ch
        .to_digit(10)
        .or_else(|| SHIFTED_DIGITS.find(ch).map(|i| i as u32))
    {
        return (DIGITS[d as usize], '0' as u32 + d);
    }
    let (gk, base) = match ch {
        ' ' => (G::Space, ' '),
        '-' | '_' => (G::Minus, '-'),
        '=' | '+' => (G::Equal, '='),
        '[' | '{' => (G::BracketLeft, '['),
        ']' | '}' => (G::BracketRight, ']'),
        '\\' | '|' => (G::Backslash, '\\'),
        ';' | ':' => (G::Semicolon, ';'),
        '\'' | '"' => (G::Quote, '\''),
        ',' | '<' => (G::Comma, ','),
        '.' | '>' => (G::Period, '.'),
        '/' | '?' => (G::Slash, '/'),
        '`' | '~' => (G::Backquote, '`'),
        _ => return (G::Unidentified, ch as u32),
    };
    (gk, base as u32)
}

/// Collection of terminal tabs shown in the Side Pane Terminal tab.
#[derive(Default)]
pub struct TerminalState {
    pub tabs: Vec<TerminalTab>,
    pub active_id: Option<String>,
}

impl TerminalState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tab(&self, id: &str) -> Option<&TerminalTab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_mut(&mut self, id: &str) -> Option<&mut TerminalTab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub fn active(&self) -> Option<&TerminalTab> {
        self.active_id
            .as_deref()
            .and_then(|id| self.tab(id))
            .or_else(|| self.tabs.first())
    }

    pub fn active_mut(&mut self) -> Option<&mut TerminalTab> {
        if let Some(id) = self.active_id.clone() {
            if self.tabs.iter().any(|tab| tab.id == id) {
                return self.tab_mut(&id);
            }
        }
        self.tabs.first_mut()
    }

    pub fn select(&mut self, id: &str) -> bool {
        if self.tabs.iter().any(|tab| tab.id == id) {
            self.active_id = Some(id.to_string());
            true
        } else {
            false
        }
    }

    /// Create or update a tab from `terminal.create` result and make it active.
    pub fn upsert_created(&mut self, result: &TerminalCreateResult) {
        let title = result
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("Terminal {}", self.tabs.len() + 1));
        if let Some(tab) = self.tab_mut(&result.id) {
            tab.title = title;
            if !result.shell.is_empty() {
                tab.shell = result.shell.clone();
            }
            if !result.cwd.is_empty() {
                tab.cwd = result.cwd.clone();
            }
            tab.resize(result.cols, result.rows);
        } else {
            let mut tab = TerminalTab::new(
                result.id.clone(),
                title,
                if result.shell.is_empty() {
                    fallback_shell()
                } else {
                    result.shell.clone()
                },
                result.cwd.clone(),
                result.cols,
                result.rows,
            );
            if let Some(title) = &result.title {
                if !title.trim().is_empty() {
                    tab.title = title.clone();
                }
            }
            self.tabs.push(tab);
        }
        self.active_id = Some(result.id.clone());
    }

    /// Local helper creating a tab (also used by scenes/tests).
    pub fn create_local(
        &mut self,
        id: impl Into<String>,
        title: impl Into<String>,
        shell: impl Into<String>,
        cwd: impl Into<String>,
        cols: u32,
        rows: u32,
    ) -> String {
        let id = id.into();
        if self.tab(&id).is_none() {
            self.tabs
                .push(TerminalTab::new(id.clone(), title, shell, cwd, cols, rows));
        }
        self.active_id = Some(id.clone());
        id
    }

    /// Feed `terminal.data` output. Unknown tabs get a minimal placeholder tab
    /// so early PTY bytes are not lost.
    pub fn apply_data(&mut self, id: &str, data: &str) {
        if self.tab(id).is_none() {
            self.tabs.push(TerminalTab::new(
                id,
                format!("Terminal {}", self.tabs.len() + 1),
                fallback_shell(),
                "",
                80,
                24,
            ));
            if self.active_id.is_none() {
                self.active_id = Some(id.to_string());
            }
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.push_output(data);
        }
    }

    pub fn apply_exit(&mut self, id: &str, exit_code: i32) {
        if let Some(tab) = self.tab_mut(id) {
            tab.mark_exited(exit_code);
        }
    }

    pub fn resize(&mut self, id: &str, cols: u32, rows: u32) -> bool {
        if let Some(tab) = self.tab_mut(id) {
            tab.resize(cols, rows);
            true
        } else {
            false
        }
    }

    /// Resize a tab using the measured cell metrics; returns true when cols/rows changed.
    #[cfg(has_ghostty_vt)]
    pub fn resize_grid(
        &mut self,
        id: &str,
        cols: u32,
        rows: u32,
        cell_w_px: u32,
        cell_h_px: u32,
    ) -> bool {
        self.tab_mut(id)
            .is_some_and(|tab| tab.resize_grid(cols, rows, cell_w_px, cell_h_px))
    }

    /// Remove a tab and select the nearest remaining neighbour.
    pub fn remove(&mut self, id: &str) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return false;
        };
        self.tabs.remove(index);
        if self.active_id.as_deref() == Some(id) {
            let next = self
                .tabs
                .get(index)
                .or_else(|| self.tabs.get(index.saturating_sub(1)));
            self.active_id = next.map(|tab| tab.id.clone());
        }
        true
    }

    pub fn dispose(&mut self, id: &str) -> bool {
        self.remove(id)
    }

    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_normalizes_ansi_cr_and_clear_screen() {
        let mut tab = TerminalTab::new("t1", "Terminal", "/bin/bash", "/tmp", 80, 24);

        // SGR colour escapes are parsed (not shown in plain text); CR overwrites line.
        tab.push_output("\x1b[31mred\x1b[0m\nDownloading 10%\rDownloading 20%\r\n");
        assert_eq!(tab.output_text(), "red\nDownloading 20%\n");
        assert!(!tab.output_text().contains('\x1b'));

        // CSI 2J clears old screen content; CSI 1;1H (cursor home) is dropped.
        tab.push_output("old line\x1b[2J\x1b[1;1H\x1b[32mfresh\x1b[0m\n");
        assert_eq!(tab.output_text(), "fresh\n");

        // CSI split across PTY chunks is buffered and still clears correctly.
        tab.push_output("junk\x1b[2");
        tab.push_output("J\x1b[H\x1b[33mok\x1b[0m\n");
        assert_eq!(tab.output_text(), "ok\n");

        // Terminal state: create/data/exit/history round trip.
        let mut state = TerminalState::new();
        state.apply_data("t9", "hello");
        state.apply_exit("t9", 7);
        let tab = state.tab("t9").expect("auto tab");
        assert_eq!(tab.output_text(), "hello");
        assert_eq!(tab.exited_code, Some(7));

        let mut tab = TerminalTab::new("h", "Terminal", "sh", "/", 80, 24);
        tab.input.replace_text("echo one");
        assert_eq!(tab.submit_input().as_deref(), Some("echo one"));
        tab.input.replace_text("echo two");
        assert_eq!(tab.submit_input().as_deref(), Some("echo two"));
        assert_eq!(tab.history_previous().as_deref(), Some("echo two"));
        assert_eq!(tab.history_previous().as_deref(), Some("echo one"));
        assert_eq!(tab.history_next().as_deref(), Some("echo two"));
        assert_eq!(tab.history_next(), None);
    }
}
