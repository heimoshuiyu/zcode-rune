// Vendored and adapted from anomalyco/opencode
// (`packages/desktop/features/files/src/html/parse.rs` and `style.rs`), MIT License.
// Copyright (c) 2025 opencode.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

//! Bounded, linear-time HTML DOM walker for the inert static preview.
//!
//! This adaptation of OpenCode's `parse.rs` emits a small, Rune-independent
//! document model (`Item` / `Run` / `Mark`) that `mod.rs` renders with
//! `ZCodeTokens` and Rune elements. Scripts, styles, embeds, forms and remote
//! images are skipped; only `http://` and `https://` links are retained.

#![allow(dead_code)]

use std::rc::Rc;

use super::dom_lite::{ElementRef, Html};

const MAX_DEPTH: usize = 96;
const MAX_VISITED: usize = 32_768;
const MAX_ITEMS: usize = 4096;
const MAX_OUTPUT_BYTES: usize = 512 * 1024;
const MAX_TABLE_ROWS: usize = 512;
const MAX_TABLE_COLS: usize = 32;
pub(super) const MAX_LIST_DEPTH: usize = 8;
pub(super) const MAX_QUOTE_DEPTH: usize = 6;

/// Safe, inert inline emphasis flags extracted from tags and inline styles.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct InlineStyle(u8);

impl InlineStyle {
    const BOLD: u8 = 1 << 0;
    const ITALIC: u8 = 1 << 1;
    const MONO: u8 = 1 << 2;
    const UNDERLINE: u8 = 1 << 3;
    const STRIKE: u8 = 1 << 4;
    const HIDDEN: u8 = 1 << 5;
    const PRE: u8 = 1 << 6;
    const VISUAL_MASK: u8 = Self::BOLD | Self::ITALIC | Self::MONO | Self::UNDERLINE | Self::STRIKE;

    #[inline]
    const fn has(self, bit: u8) -> bool {
        (self.0 & bit) != 0
    }

    #[inline]
    fn set(&mut self, bit: u8, on: bool) {
        if on {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }

    #[inline]
    pub(super) const fn bold(self) -> bool {
        self.has(Self::BOLD)
    }

    #[inline]
    pub(super) const fn italic(self) -> bool {
        self.has(Self::ITALIC)
    }

    #[inline]
    pub(super) const fn mono(self) -> bool {
        self.has(Self::MONO)
    }

    #[inline]
    pub(super) const fn underline(self) -> bool {
        self.has(Self::UNDERLINE)
    }

    #[inline]
    pub(super) const fn strike(self) -> bool {
        self.has(Self::STRIKE)
    }

    #[inline]
    const fn hidden(self) -> bool {
        self.has(Self::HIDDEN)
    }

    #[inline]
    const fn pre(self) -> bool {
        self.has(Self::PRE)
    }

    #[inline]
    const fn has_visual_mark(self) -> bool {
        (self.0 & Self::VISUAL_MASK) != 0
    }

    #[inline]
    fn set_bold(&mut self, on: bool) {
        self.set(Self::BOLD, on);
    }

    #[inline]
    fn set_italic(&mut self, on: bool) {
        self.set(Self::ITALIC, on);
    }

    #[inline]
    fn set_mono(&mut self, on: bool) {
        self.set(Self::MONO, on);
    }

    #[inline]
    fn set_underline(&mut self, on: bool) {
        self.set(Self::UNDERLINE, on);
    }

    #[inline]
    fn set_strike(&mut self, on: bool) {
        self.set(Self::STRIKE, on);
    }

    #[inline]
    fn set_pre(&mut self, on: bool) {
        self.set(Self::PRE, on);
    }

    #[inline]
    fn set_hidden(&mut self, on: bool) {
        self.set(Self::HIDDEN, on);
    }
}

#[derive(Clone, Default)]
struct Inline {
    style: InlineStyle,
    link: Option<Rc<str>>,
}

impl Inline {
    fn hidden(&self) -> bool {
        self.style.hidden()
    }

    fn pre(&self) -> bool {
        self.style.pre()
    }

    fn has_visual_mark(&self) -> bool {
        self.style.has_visual_mark() || self.link.is_some()
    }
}

/// A styled UTF-8 byte range inside a `Run` or table cell text.
#[derive(Clone)]
pub(super) struct Mark {
    pub start: usize,
    pub end: usize,
    pub style: InlineStyle,
    pub link: Option<Rc<str>>,
}

#[derive(Default)]
pub(super) struct ParsedText {
    pub text: String,
    pub marks: Vec<Mark>,
}

pub(super) struct Run {
    pub text: String,
    pub marks: Vec<Mark>,
    pub heading: Option<u8>,
    pub pre: bool,
    pub caption: bool,
    pub quote_depth: u8,
    pub indent: usize,
}

pub(super) struct TableCell {
    pub text: ParsedText,
    pub span: usize,
    pub header: bool,
}

pub(super) struct TableRow {
    pub header: bool,
    pub cells: Vec<TableCell>,
}

pub(super) enum Item {
    Run(Run),
    Rule {
        indent: usize,
        quote_depth: u8,
    },
    Table {
        indent: usize,
        quote_depth: u8,
        rows: Vec<TableRow>,
    },
}

pub(super) struct ParsedDocument {
    pub items: Vec<Item>,
}

#[derive(Clone, Copy)]
enum ListKind {
    Unordered,
    Ordered { next: usize },
}

#[derive(Default)]
struct TextBuf {
    text: String,
    marks: Vec<Mark>,
    space: bool,
    pending_prefix: Option<String>,
    pre_leading_nl: bool,
}

impl TextBuf {
    fn push_str(&mut self, s: &str, budget: &mut usize) -> Option<()> {
        *budget = budget.saturating_add(s.len());
        if *budget > MAX_OUTPUT_BYTES {
            return None;
        }
        self.text.push_str(s);
        Some(())
    }

    fn push_char(&mut self, c: char, budget: &mut usize) -> Option<()> {
        *budget = budget.saturating_add(c.len_utf8());
        if *budget > MAX_OUTPUT_BYTES {
            return None;
        }
        self.text.push(c);
        Some(())
    }

    fn emit_prefix(&mut self, budget: &mut usize) -> Option<()> {
        if let Some(prefix) = self.pending_prefix.take() {
            self.push_str(&prefix, budget)?;
        }
        Some(())
    }

    fn push_mark(&mut self, start: usize, i: &Inline) {
        let end = self.text.len();
        if start < end && i.has_visual_mark() {
            self.marks.push(Mark {
                start,
                end,
                style: i.style,
                link: i.link.clone(),
            });
        }
    }

    fn trim_trailing_newlines(&mut self) {
        while self.text.ends_with('\n') {
            self.text.pop();
        }
        let len = self.text.len();
        self.marks.retain_mut(|m| {
            m.end = m.end.min(len);
            m.start < m.end
        });
    }

    fn newline(&mut self, budget: &mut usize) -> Option<()> {
        self.space = false;
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.push_char('\n', budget)?;
        }
        Some(())
    }

    fn words(&mut self, value: &str, i: &Inline, budget: &mut usize) -> Option<()> {
        if i.hidden() || value.is_empty() {
            return Some(());
        }
        if i.pre() {
            let mut slice = value;
            if self.pre_leading_nl {
                self.pre_leading_nl = false;
                if let Some(rest) = slice.strip_prefix("\r\n") {
                    slice = rest;
                } else if let Some(rest) = slice.strip_prefix('\n') {
                    slice = rest;
                }
            }
            if slice.is_empty() {
                return Some(());
            }
            self.emit_prefix(budget)?;
            let start = self.text.len();
            let mut chars = slice.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\r' {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    self.push_char('\n', budget)?;
                } else {
                    self.push_char(c, budget)?;
                }
            }
            self.push_mark(start, i);
            return Some(());
        }
        let mut iter = value.chars().peekable();
        while iter.peek().is_some_and(|c| is_html_space(*c)) {
            self.space = true;
            iter.next();
        }
        if iter.peek().is_none() {
            return Some(());
        }
        self.emit_prefix(budget)?;
        if self.space && !self.text.is_empty() && !self.text.ends_with('\n') {
            self.push_char(' ', budget)?;
        }
        self.space = false;
        let start = self.text.len();
        for c in iter {
            if is_html_space(c) {
                self.space = true;
                continue;
            }
            if self.space && !self.text.is_empty() && !self.text.ends_with('\n') {
                self.push_char(' ', budget)?;
            }
            self.space = false;
            self.push_char(c, budget)?;
        }
        self.push_mark(start, i);
        Some(())
    }
}

struct Flow {
    items: Vec<Item>,
    buf: TextBuf,
    heading: Option<u8>,
    pre: bool,
    caption: bool,
    visited: usize,
    output_bytes: usize,
    list_stack: Vec<ListKind>,
    quote_depth: u8,
    extra_indent: usize,
}

pub(super) fn parse_document(source: &str) -> Option<ParsedDocument> {
    let dom = Html::parse_document(source);
    let body = find_body(dom.root_element());
    let mut flow = Flow {
        items: Vec::new(),
        buf: TextBuf::default(),
        heading: None,
        pre: false,
        caption: false,
        visited: 0,
        output_bytes: 0,
        list_stack: Vec::new(),
        quote_depth: 0,
        extra_indent: 0,
    };
    flow.visit(body, Inline::default(), 0)?;
    flow.flush()?;
    Some(ParsedDocument { items: flow.items })
}

/// Only explicit `http://` and `https://` links are clickable; everything else
/// (including `javascript:`, `data:`, `file:`, `vbscript:` and relative URLs)
/// is rendered as plain, non-clickable text.
pub(super) fn is_safe_link(href: &str) -> bool {
    let href = href.trim();
    href.get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
        || href
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

fn safe_href(raw: &str) -> Option<Rc<str>> {
    let href = raw.trim();
    is_safe_link(href).then(|| Rc::from(href))
}

fn find_body<'a>(root: ElementRef<'a>) -> ElementRef<'a> {
    if root.value().name().eq_ignore_ascii_case("body") {
        return root;
    }
    for child in root.children() {
        if let Some(el) = ElementRef::wrap(child) {
            if el.value().name().eq_ignore_ascii_case("body") {
                return el;
            }
            for grand in el.children() {
                if let Some(gel) = ElementRef::wrap(grand)
                    && gel.value().name().eq_ignore_ascii_case("body")
                {
                    return gel;
                }
            }
        }
    }
    root
}

fn next_list_marker(stack: &mut [ListKind], li_value: Option<&str>) -> String {
    match stack.last_mut() {
        Some(ListKind::Ordered { next }) => {
            let n = li_value
                .and_then(|s| s.trim().parse::<i64>().ok())
                .map(|n| n.clamp(1, 9999) as usize)
                .unwrap_or(*next);
            *next = n.saturating_add(1);
            format!("{n}. ")
        }
        Some(ListKind::Unordered) | None => match stack.len() {
            0 | 1 => "• ".to_owned(),
            2 => "◦ ".to_owned(),
            _ => "▪ ".to_owned(),
        },
    }
}

fn heading_level(tag: &str) -> Option<u8> {
    match tag {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "html"
            | "body"
            | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "nav"
            | "aside"
            | "address"
            | "figure"
            | "figcaption"
            | "hgroup"
            | "search"
            | "details"
            | "dialog"
            | "center"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "caption"
            | "p"
            | "pre"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
            | "ul"
            | "ol"
            | "menu"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "summary"
    )
}

impl Flow {
    fn current_indent(&self) -> usize {
        self.list_stack.len().min(MAX_LIST_DEPTH) + self.extra_indent
    }

    fn flush(&mut self) -> Option<()> {
        if self.pre {
            self.buf.trim_trailing_newlines();
        }
        if !self.buf.text.is_empty() {
            if self.items.len() >= MAX_ITEMS {
                return None;
            }
            let run = Run {
                text: std::mem::take(&mut self.buf.text),
                marks: std::mem::take(&mut self.buf.marks),
                heading: self.heading,
                pre: self.pre,
                caption: self.caption,
                quote_depth: self.quote_depth,
                indent: self.current_indent(),
            };
            self.items.push(Item::Run(run));
        }
        self.buf.marks.clear();
        self.buf.space = false;
        Some(())
    }

    fn visit(&mut self, e: ElementRef<'_>, mut i: Inline, depth: usize) -> Option<()> {
        self.visited += 1;
        if depth > MAX_DEPTH || self.visited > MAX_VISITED || self.items.len() > MAX_ITEMS {
            return None;
        }
        let v = e.value();
        let tag = v.name();
        if v.attr("hidden").is_some() || is_skipped_tag(tag) {
            return Some(());
        }
        let hints = parse_inline_style(v.attr("style"));
        if hints.display_none {
            return Some(());
        }
        i.style = apply_style_inline(i.style, &hints);

        if tag == "hr" {
            if !i.hidden() {
                self.flush()?;
                self.items.push(Item::Rule {
                    indent: self.current_indent(),
                    quote_depth: self.quote_depth,
                });
            }
            return Some(());
        }
        if tag == "table" {
            self.flush()?;
            self.collect_table(e, i, depth)?;
            return Some(());
        }

        let block = hints.display_block || is_block_tag(tag);
        let is_list = matches!(tag, "ul" | "ol" | "menu");
        let is_quote = tag == "blockquote";

        let prev = (
            self.heading,
            self.pre,
            self.caption,
            self.buf.pre_leading_nl,
        );
        let prev_prefix = (tag == "li")
            .then(|| self.buf.pending_prefix.take())
            .flatten();
        if block {
            self.flush()?;
        }
        let pushed_list = is_list && self.list_stack.len() < MAX_LIST_DEPTH;
        if pushed_list {
            let kind = if tag == "ol" {
                let start = v
                    .attr("start")
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .map(|n| n.clamp(1, 9999) as usize)
                    .unwrap_or(1);
                ListKind::Ordered { next: start }
            } else {
                ListKind::Unordered
            };
            self.list_stack.push(kind);
        }
        if tag == "li" {
            self.buf.pending_prefix = Some(next_list_marker(&mut self.list_stack, v.attr("value")));
        }
        let pushed_quote = is_quote && usize::from(self.quote_depth) < MAX_QUOTE_DEPTH;
        if pushed_quote {
            self.quote_depth += 1;
        }
        let indent_delta = if tag == "dd" { 1usize } else { 0usize };
        self.extra_indent += indent_delta;

        i.style = apply_inline_tag(i.style, tag);
        if tag == "a" {
            i.link = v.attr("href").and_then(safe_href);
        }
        match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.heading = heading_level(tag);
            }
            "pre" => {
                i.style.set_pre(true);
                self.pre = true;
                self.buf.pre_leading_nl = true;
            }
            "figcaption" => self.caption = true,
            "br" if !i.hidden() => {
                self.buf.space = false;
                self.buf.pre_leading_nl = false;
                self.buf.emit_prefix(&mut self.output_bytes)?;
                self.buf.push_char('\n', &mut self.output_bytes)?;
            }
            _ => {}
        }

        for child in e.children() {
            if let Some(el) = ElementRef::wrap(child) {
                self.visit(el, i.clone(), depth + 1)?;
            } else if let Some(t) = child.value().as_text() {
                self.buf.words(t, &i, &mut self.output_bytes)?;
            }
        }

        if block {
            self.flush()?;
            (
                self.heading,
                self.pre,
                self.caption,
                self.buf.pre_leading_nl,
            ) = prev;
        }
        if pushed_list {
            self.list_stack.pop();
        }
        if tag == "li" {
            self.buf.pending_prefix = prev_prefix;
        }
        if pushed_quote {
            self.quote_depth -= 1;
        }
        self.extra_indent -= indent_delta;
        Some(())
    }

    fn collect_table(&mut self, table: ElementRef<'_>, i: Inline, depth: usize) -> Option<()> {
        let mut rows: Vec<TableRow> = Vec::new();

        for child in table.children() {
            let Some(el) = ElementRef::wrap(child) else {
                continue;
            };
            self.visited += 1;
            if self.visited > MAX_VISITED {
                return None;
            }
            let v = el.value();
            let tag = v.name();
            if v.attr("hidden").is_some() || is_skipped_tag(tag) {
                continue;
            }
            let hints = parse_inline_style(v.attr("style"));
            if hints.display_none {
                continue;
            }
            let mut ci = i.clone();
            ci.style = apply_style_inline(ci.style, &hints);
            match tag {
                "caption" => {
                    let prev_caption = self.caption;
                    self.caption = true;
                    for c in el.children() {
                        if let Some(cel) = ElementRef::wrap(c) {
                            self.visit(cel, ci.clone(), depth + 1)?;
                        } else if let Some(t) = c.value().as_text() {
                            self.buf.words(t, &ci, &mut self.output_bytes)?;
                        }
                    }
                    self.flush()?;
                    self.caption = prev_caption;
                }
                "thead" | "tbody" | "tfoot" => {
                    let in_thead = tag == "thead";
                    for row_node in el.children() {
                        let Some(row_el) = ElementRef::wrap(row_node) else {
                            continue;
                        };
                        if row_el.value().name() == "tr" {
                            if rows.len() >= MAX_TABLE_ROWS {
                                return None;
                            }
                            self.collect_table_row(
                                row_el,
                                ci.clone(),
                                in_thead,
                                depth + 2,
                                &mut rows,
                            )?;
                        }
                    }
                }
                "tr" => {
                    if rows.len() >= MAX_TABLE_ROWS {
                        return None;
                    }
                    self.collect_table_row(el, ci, false, depth + 1, &mut rows)?;
                }
                _ => {}
            }
        }

        if !rows
            .iter()
            .any(|r| r.cells.iter().any(|c| !c.text.text.is_empty()))
        {
            return Some(());
        }
        self.items.push(Item::Table {
            indent: self.current_indent(),
            quote_depth: self.quote_depth,
            rows,
        });
        Some(())
    }

    fn collect_table_row(
        &mut self,
        row_el: ElementRef<'_>,
        i: Inline,
        in_thead: bool,
        depth: usize,
        rows: &mut Vec<TableRow>,
    ) -> Option<()> {
        self.visited += 1;
        if depth > MAX_DEPTH || self.visited > MAX_VISITED {
            return None;
        }
        let rv = row_el.value();
        if rv.attr("hidden").is_some() {
            return Some(());
        }
        let rhints = parse_inline_style(rv.attr("style"));
        if rhints.display_none {
            return Some(());
        }
        let mut row_inline = i;
        row_inline.style = apply_style_inline(row_inline.style, &rhints);

        let mut cells = Vec::new();
        let mut col_idx = 0usize;
        let mut all_th = true;
        for cell_node in row_el.children() {
            let Some(cell_el) = ElementRef::wrap(cell_node) else {
                continue;
            };
            let cv = cell_el.value();
            let ctag = cv.name();
            if ctag != "td" && ctag != "th" {
                continue;
            }
            self.visited += 1;
            if self.visited > MAX_VISITED || col_idx >= MAX_TABLE_COLS {
                return None;
            }
            if cv.attr("hidden").is_some() {
                continue;
            }
            let chints = parse_inline_style(cv.attr("style"));
            if chints.display_none {
                continue;
            }
            let span = cv
                .attr("colspan")
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, MAX_TABLE_COLS - col_idx);
            let is_th = ctag == "th";
            all_th &= is_th;

            let mut ci = row_inline.clone();
            ci.style = apply_style_inline(ci.style, &chints);
            if is_th {
                ci.style.set_bold(true);
            }
            let mut buf = TextBuf::default();
            let mut lists = Vec::new();
            self.collect_cell(cell_el, &ci, depth + 1, &mut buf, &mut lists)?;
            buf.trim_trailing_newlines();
            let text = ParsedText {
                text: buf.text,
                marks: buf.marks,
            };
            cells.push(TableCell {
                text,
                span,
                header: is_th || in_thead,
            });
            col_idx += span;
        }
        if !cells.is_empty() {
            rows.push(TableRow {
                header: in_thead || all_th,
                cells,
            });
        }
        Some(())
    }

    fn collect_cell(
        &mut self,
        parent: ElementRef<'_>,
        i: &Inline,
        depth: usize,
        buf: &mut TextBuf,
        lists: &mut Vec<ListKind>,
    ) -> Option<()> {
        if depth > MAX_DEPTH || self.visited > MAX_VISITED {
            return None;
        }
        for child in parent.children() {
            if let Some(el) = ElementRef::wrap(child) {
                self.visited += 1;
                if self.visited > MAX_VISITED {
                    return None;
                }
                let v = el.value();
                let tag = v.name();
                if v.attr("hidden").is_some() || is_skipped_tag(tag) {
                    continue;
                }
                let hints = parse_inline_style(v.attr("style"));
                if hints.display_none {
                    continue;
                }
                let mut ci = i.clone();
                ci.style = apply_inline_tag(apply_style_inline(ci.style, &hints), tag);
                if tag == "a" {
                    ci.link = v.attr("href").and_then(safe_href);
                }
                if heading_level(tag).is_some() {
                    ci.style.set_bold(true);
                } else if tag == "pre" {
                    ci.style.set_mono(true);
                }
                let is_block = hints.display_block || is_block_tag(tag);
                if is_block {
                    buf.newline(&mut self.output_bytes)?;
                }
                let pushed_list =
                    matches!(tag, "ul" | "ol" | "menu") && lists.len() < MAX_LIST_DEPTH;
                if pushed_list {
                    lists.push(if tag == "ol" {
                        ListKind::Ordered { next: 1 }
                    } else {
                        ListKind::Unordered
                    });
                }
                let prev_prefix = (tag == "li").then(|| buf.pending_prefix.take()).flatten();
                if tag == "li" {
                    buf.pending_prefix = Some(next_list_marker(lists, v.attr("value")));
                }
                if tag == "br" && !ci.hidden() {
                    buf.newline(&mut self.output_bytes)?;
                }
                self.collect_cell(el, &ci, depth + 1, buf, lists)?;
                if is_block {
                    buf.newline(&mut self.output_bytes)?;
                } else if matches!(tag, "td" | "th") {
                    buf.space = true;
                }
                if pushed_list {
                    lists.pop();
                }
                if tag == "li" {
                    buf.pending_prefix = prev_prefix;
                }
            } else if let Some(t) = child.value().as_text() {
                buf.words(t, i, &mut self.output_bytes)?;
            }
        }
        Some(())
    }
}

// ── Safe inline style hints and tag helpers (adapted from OpenCode `style.rs`) ──

#[derive(Default)]
struct StyleHints {
    display_none: bool,
    display_block: bool,
    visibility: Option<bool>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
}

fn is_html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{000c}')
}

fn is_skipped_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "template"
            | "noscript"
            | "head"
            | "title"
            | "meta"
            | "link"
            | "base"
            | "svg"
            | "math"
            | "canvas"
            | "iframe"
            | "frame"
            | "frameset"
            | "noframes"
            | "object"
            | "embed"
            | "applet"
            | "audio"
            | "video"
            | "picture"
            | "source"
            | "track"
            | "param"
            | "map"
            | "area"
            | "img"
            | "form"
            | "input"
            | "button"
            | "select"
            | "option"
            | "optgroup"
            | "textarea"
            | "datalist"
            | "fieldset"
            | "legend"
            | "colgroup"
            | "col"
    )
}

fn strip_important(val: &str) -> &str {
    let trimmed = val.trim();
    if let Some(idx) = trimmed.rfind('!') {
        let tail = trimmed[idx + 1..].trim();
        if tail.eq_ignore_ascii_case("important") {
            return trimmed[..idx].trim_end();
        }
    }
    trimmed
}

fn matches_any_ci(val: &str, candidates: &[&str]) -> bool {
    candidates.iter().any(|c| val.eq_ignore_ascii_case(c))
}

fn parse_inline_style(attr: Option<&str>) -> StyleHints {
    let mut hints = StyleHints::default();
    let Some(raw) = attr else {
        return hints;
    };
    for decl in raw.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = strip_important(v);
        if key.eq_ignore_ascii_case("display") {
            if val.eq_ignore_ascii_case("none") {
                hints.display_none = true;
                return hints;
            }
            if matches_any_ci(val, &["block", "flex", "grid", "list-item", "table"]) {
                hints.display_block = true;
            }
        } else if key.eq_ignore_ascii_case("visibility") {
            if matches_any_ci(val, &["hidden", "collapse"]) {
                hints.visibility = Some(false);
            } else if val.eq_ignore_ascii_case("visible") {
                hints.visibility = Some(true);
            }
        } else if key.eq_ignore_ascii_case("font-weight") {
            if matches_any_ci(val, &["bold", "bolder"]) {
                hints.bold = Some(true);
            } else if matches_any_ci(val, &["normal", "lighter"]) {
                hints.bold = Some(false);
            } else if let Ok(n) = val.parse::<u16>() {
                if (600..=1000).contains(&n) {
                    hints.bold = Some(true);
                } else if (1..600).contains(&n) {
                    hints.bold = Some(false);
                }
            }
        } else if key.eq_ignore_ascii_case("font-style") {
            if matches_any_ci(val, &["italic", "oblique"]) {
                hints.italic = Some(true);
            } else if val.eq_ignore_ascii_case("normal") {
                hints.italic = Some(false);
            }
        } else if key.eq_ignore_ascii_case("text-decoration")
            || key.eq_ignore_ascii_case("text-decoration-line")
        {
            if val.eq_ignore_ascii_case("none") {
                hints.underline = Some(false);
                hints.strike = Some(false);
            } else {
                let mut underline = false;
                let mut strike = false;
                for token in val.split_ascii_whitespace() {
                    if token.eq_ignore_ascii_case("underline") {
                        underline = true;
                    } else if token.eq_ignore_ascii_case("line-through") {
                        strike = true;
                    }
                }
                if underline {
                    hints.underline = Some(true);
                }
                if strike {
                    hints.strike = Some(true);
                }
            }
        }
    }
    hints
}

fn apply_style_inline(mut style: InlineStyle, hints: &StyleHints) -> InlineStyle {
    if let Some(visible) = hints.visibility {
        style.set_hidden(!visible);
    }
    if let Some(bold) = hints.bold {
        style.set_bold(bold);
    }
    if let Some(italic) = hints.italic {
        style.set_italic(italic);
    }
    if let Some(underline) = hints.underline {
        style.set_underline(underline);
    }
    if let Some(strike) = hints.strike {
        style.set_strike(strike);
    }
    style
}

fn apply_inline_tag(mut style: InlineStyle, tag: &str) -> InlineStyle {
    match tag {
        "strong" | "b" | "dt" | "summary" | "th" => style.set_bold(true),
        "em" | "i" | "cite" | "var" | "dfn" | "address" => style.set_italic(true),
        "code" | "samp" | "kbd" | "tt" => style.set_mono(true),
        "s" | "strike" | "del" => style.set_strike(true),
        "u" | "ins" => style.set_underline(true),
        _ => {}
    }
    style
}
