//! Embedded Ghostty-VT terminal core adapted from OpenCode Desktop's MIT-licensed
//! `crates/terminal` (anomalyco/opencode, revision 4d0503ab; libghostty-vt v1.4.0, commit
//! `83fb95624b0439ee660c2679b43b38c8b63769cd`). Only the self-contained emulator/FFI/snapshot
//! modules are kept here: no OpenCode HTTP/WebSocket client, TLS, or PTY transport is required.
//!
//! ZCode feeds raw PTY bytes from its own node-pty bridge into [`VtCore::feed`], encodes Rune key
//! events through [`VtCore::encode_key`], and renders the resulting [`TerminalSnapshot`] with
//! Rune's `grid`/`GridRow` primitives. The original copyright/license notices apply:
//! - OpenCode: MIT, Copyright (c) 2025 opencode (Anomaly / OpenCode contributors).
//! - Ghostty / `libghostty-vt`: MIT, Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors.
//!
//! See `THIRD-PARTY-NOTICES.md` for the full license texts.

// Vendored MIT-licensed Ghostty-VT emulator slice from OpenCode Desktop (anomalyco/opencode);
// unused upstream helper APIs are retained for parity with the source crate.
#![allow(dead_code)]

#[cfg(has_ghostty_vt)]
pub(crate) mod compress;
#[cfg(has_ghostty_vt)]
pub mod core;
#[cfg(has_ghostty_vt)]
pub mod draw;
#[cfg(has_ghostty_vt)]
pub mod ffi;
#[cfg(has_ghostty_vt)]
mod ffi_fns;
#[cfg(has_ghostty_vt)]
mod find;
#[cfg(has_ghostty_vt)]
pub(crate) mod ghostty;
#[cfg(has_ghostty_vt)]
mod grapheme;
#[cfg(has_ghostty_vt)]
mod input;
#[cfg(has_ghostty_vt)]
mod marks;
#[cfg(has_ghostty_vt)]
mod render_extract;
#[cfg(has_ghostty_vt)]
mod selection;
#[cfg(has_ghostty_vt)]
pub mod theme;
#[cfg(has_ghostty_vt)]
pub mod types;

#[cfg(has_ghostty_vt)]
pub use core::VtCore;
#[cfg(has_ghostty_vt)]
pub use draw::{draw_cell_art, draw_special_underline};
#[cfg(has_ghostty_vt)]
pub use ffi::GhosttyKey;
#[cfg(has_ghostty_vt)]
pub use grapheme::Grapheme;
#[cfg(has_ghostty_vt)]
pub use theme::{Rgb, TerminalTheme};
#[cfg(has_ghostty_vt)]
pub use types::*;
