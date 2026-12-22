//! Inert static HTML preview ported from OpenCode's zero-dependency parser
//! (`anomalyco/opencode`, MIT License; see `dom_lite.rs`, `entities.rs`,
//! `parse.rs`). Scripts, styles, iframes, embeds, forms and remote images are
//! stripped at parse time; only explicit `http://` / `https://` links are
//! clickable, and all rendering uses native Rune elements and `ZCodeTokens`.

mod dom_lite;
mod entities;
mod parse;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{
    Color, Cursor, El, Link, LinkPaint, ScrollSpec, Span, TextStyle, Tx, col, el, row, text,
};
use rune_kit::{Kit, ScrollBar};

use crate::i18n::Locale;
use crate::icons;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

/// Maximum input prefix parsed for the native HTML preview (2 MiB).
const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
/// Parsed documents retained per thread (keyed by path, length and hash).
const MAX_CACHED_DOCS: usize = 4;

type CacheKey = (String, usize, u64);

thread_local! {
    static PARSE_CACHE: RefCell<HashMap<CacheKey, Option<Rc<parse::ParsedDocument>>>> =
        RefCell::new(HashMap::new());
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

/// Recognize `.html` and `.htm` paths case-insensitively.
pub fn is_html_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn parse_cached(parse_input: &str, key: CacheKey) -> Option<Rc<parse::ParsedDocument>> {
    PARSE_CACHE.with(|cell| {
        let existing = cell.borrow().get(&key).cloned();
        if let Some(hit) = existing {
            return hit;
        }
        let parsed = parse::parse_document(parse_input).map(Rc::new);
        let mut cache = cell.borrow_mut();
        if cache.len() >= MAX_CACHED_DOCS {
            cache.clear();
        }
        cache.insert(key, parsed.clone());
        parsed
    })
}

fn html_toolbar(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let badge_label = loc(
        s,
        "静态 HTML（已禁用脚本）",
        "Static HTML (scripts disabled)",
    );
    let raw_label = loc(s, "查看源码", "View raw");
    let badge = row()
        .key("html-toolbar-badge")
        .h(20.0)
        .px(7.0)
        .gap(4.0)
        .items_center()
        .radius(5.0)
        .fill(t.surface)
        .min_w(0.0)
        .shrink()
        .child(icons::icon_el(&icons::INFO, 11.0, t.foreground_subtle))
        .child(
            text(badge_label)
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    let raw_button = row()
        .key("html-raw-toggle")
        .h(24.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .border(0.5, t.border)
        .hover(t.hover)
        .press(t.selected)
        .shrink_by(0.0)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(raw_label.clone())
        .cursor(Cursor::Pointer)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.html_raw_mode = true;
            tx.instant();
        })
        .child(icons::icon_el(&icons::FILE_CODE, 12.0, t.foreground_subtle))
        .child(
            text(raw_label)
                .font(ty.xs_medium)
                .color(t.foreground_subtle),
        );
    row()
        .key("html-toolbar")
        .w_full()
        .h(34.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .fill(t.header)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(icons::icon_el(&icons::FILE_CODE, 14.0, t.foreground_subtle))
        .child(badge)
        .child(row().key("html-toolbar-spacer").grow(1.0))
        .child(raw_button)
}

fn html_banner(key: &'static str, message: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(key)
        .w_full()
        .px(10.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .fill(t.warning_surface)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.warning))
        .child(
            text(message)
                .font(ty.xs)
                .color(t.warning_surface_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn html_fallback(
    key: &'static str,
    icon: &'static rune::Icon,
    title: String,
    detail: String,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .padding(24.0)
        .child(icons::icon_el(icon, 28.0, t.foreground_subtlest))
        .child(text(title).font(ty.base_medium).color(t.foreground_subtle))
        .child(text(detail).font(ty.sm).color(t.foreground_subtlest).wrap())
}

fn heading_font(level: u8, t: &ZCodeTokens) -> TextStyle {
    let (size, weight, line_ratio) = match level {
        1 => (t.text_xl, 700.0, 1.30),
        2 => (t.text_lg, 650.0, 1.35),
        3 => (t.text_base + 1.0, 650.0, 1.35),
        4 => (t.text_base, 600.0, 1.40),
        5 => (t.text_sm + 1.0, 600.0, 1.40),
        _ => (t.text_sm, 600.0, 1.40),
    };
    TextStyle::new(size, weight).lh(size * line_ratio)
}

fn build_inline_text(
    content: &str,
    marks: &[parse::Mark],
    font: TextStyle,
    base_color: Color,
    force_mono: bool,
    t: &ZCodeTokens,
) -> El {
    let mut spans: Vec<Span> = Vec::new();
    let mut strikes: Vec<(usize, usize, Option<Color>)> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    let len = content.len();
    for mark in marks {
        let start = mark.start.min(len);
        let end = mark.end.min(len);
        if start >= end || !content.is_char_boundary(start) || !content.is_char_boundary(end) {
            continue;
        }
        let style = mark.style;
        let mut span = Span::new(start, end);
        let mut styled = false;
        if style.bold() {
            span = span.weight(700.0);
            styled = true;
        }
        if style.italic() {
            span = span.italic();
            styled = true;
        }
        if style.mono() && !force_mono {
            span = span
                .mono()
                .bg(t.markdown_inline_code, 2.0)
                .color(t.foreground);
            styled = true;
        }
        if style.underline() {
            span = span.underline(base_color);
            styled = true;
        }
        if style.strike() {
            strikes.push((start, end, Some(base_color)));
        }
        if let Some(link) = mark.link.as_deref() {
            span = span
                .color(t.interaction_ask_foreground)
                .underline(t.interaction_ask_foreground);
            styled = true;
            links.push(
                Link::new(start..end, link.to_string())
                    .href(link.to_string())
                    .label(link.to_string())
                    .help(link.to_string())
                    .hover(LinkPaint::new().bg(t.hover)),
            );
        }
        if styled {
            spans.push(span);
        }
    }
    let mut element = text(content.to_owned())
        .font(font)
        .color(base_color)
        .wrap()
        .min_w(0.0);
    if !spans.is_empty() {
        element = element.spans(spans);
    }
    if !strikes.is_empty() {
        element = element.strikes(strikes);
    }
    for link in links {
        element = element.link(link);
    }
    if marks.iter().any(|mark| mark.link.is_some()) {
        element = element.on_link(|_s: &mut AppState, url, tx| {
            if parse::is_safe_link(url) {
                let _ = tx.open_url(url);
            }
        });
    }
    element
}

fn block_indent_px(indent: usize, quote_depth: u8) -> f32 {
    let list_px = (indent.min(parse::MAX_LIST_DEPTH) as f32) * 16.0;
    let quote_depth = u32::from(quote_depth).min(parse::MAX_QUOTE_DEPTH as u32) as f32;
    list_px + quote_depth * 12.0 + if quote_depth > 0.0 { 10.0 } else { 0.0 }
}

fn render_run(run: &parse::Run, key: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let left = block_indent_px(run.indent, run.quote_depth);
    let quoted = run.quote_depth > 0;
    let base_color = if run.pre {
        t.foreground
    } else if quoted || run.caption || run.heading == Some(6) {
        t.foreground_subtle
    } else {
        t.foreground
    };
    let (font, force_mono) = if run.pre {
        (ty.mono_sm, true)
    } else if let Some(level) = run.heading {
        (heading_font(level, t), false)
    } else if run.caption {
        (ty.sm, false)
    } else {
        (ty.base, false)
    };
    let text_el = build_inline_text(&run.text, &run.marks, font, base_color, force_mono, t);
    let mut block = col()
        .key(key)
        .w_full()
        .pl(left)
        .pt(if run.heading.is_some() { 6.0 } else { 0.0 });
    if quoted {
        block = block.border_sides([0.0, 0.0, 0.0, 2.0], t.border);
    }
    if run.pre {
        block = block.child(
            col()
                .w_full()
                .padding(12.0)
                .radius(t.radius_md)
                .fill(t.card)
                .border(0.5, t.border)
                .child(text_el),
        );
    } else {
        block = block.child(text_el);
    }
    block
}

fn render_rule(indent: usize, quote_depth: u8, key: String, t: &ZCodeTokens) -> El {
    let left = block_indent_px(indent, quote_depth);
    let mut line = col().key(key).w_full().pl(left).py(4.0);
    if quote_depth > 0 {
        line = line.border_sides([0.0, 0.0, 0.0, 2.0], t.border);
    }
    line.child(el().w_full().h(1.0).fill(t.border))
}

fn render_table(
    indent: usize,
    quote_depth: u8,
    rows: &[parse::TableRow],
    index: usize,
    doc_key: u64,
    t: &ZCodeTokens,
) -> El {
    let left = block_indent_px(indent, quote_depth);
    let col_count = rows
        .iter()
        .map(|r| r.cells.iter().map(|c| c.span.max(1)).sum::<usize>())
        .max()
        .unwrap_or(1)
        .max(1);
    let header_font = TextStyle::new(t.text_sm, 650.0).lh(t.text_sm * 1.4);
    let cell_font = TextStyle::new(t.text_sm, 400.0).lh(t.text_sm * 1.4);
    let mut grid = col().w_full().border(0.5, t.border);
    for (row_idx, table_row) in rows.iter().enumerate() {
        let mut row_el = row()
            .key(format!("html-tr-{doc_key:016x}-{index}-{row_idx}"))
            .w_full()
            .items_stretch()
            .fill(if table_row.header {
                t.card
            } else if row_idx % 2 == 0 {
                t.panel
            } else {
                t.background
            });
        if row_idx + 1 < rows.len() {
            row_el = row_el.border_sides([0.0, 0.0, 0.5, 0.0], t.border);
        }
        let mut used_cols = 0usize;
        for (cell_idx, cell) in table_row.cells.iter().enumerate() {
            let span = cell.span.max(1);
            let is_header = table_row.header || cell.header;
            let font = if is_header { header_font } else { cell_font };
            let cell_text = build_inline_text(
                &cell.text.text,
                &cell.text.marks,
                font,
                t.foreground,
                false,
                t,
            );
            let mut cell_el = col()
                .key(format!(
                    "html-td-{doc_key:016x}-{index}-{row_idx}-{cell_idx}"
                ))
                .grow(span as f32)
                .min_w(0.0)
                .px(8.0)
                .py(6.0);
            if used_cols + span < col_count {
                cell_el = cell_el.border_sides([0.0, 0.5, 0.0, 0.0], t.border);
            }
            row_el = row_el.child(cell_el.child(cell_text));
            used_cols += span;
        }
        if used_cols < col_count {
            let filler_span = col_count - used_cols;
            row_el = row_el.child(
                col()
                    .key(format!("html-td-fill-{doc_key:016x}-{index}-{row_idx}"))
                    .grow(filler_span as f32)
                    .min_w(0.0),
            );
        }
        grid = grid.child(row_el);
    }
    let mut table = col()
        .key(format!("html-block-{doc_key:016x}-{index}"))
        .w_full()
        .pl(left)
        .pt(4.0)
        .pb(4.0)
        .child(grid);
    if quote_depth > 0 {
        table = table.border_sides([0.0, 0.0, 0.0, 2.0], t.border);
    }
    table
}

fn render_item(item: &parse::Item, index: usize, doc_key: u64, t: &ZCodeTokens) -> El {
    match item {
        parse::Item::Run(run) => render_run(run, format!("html-block-{doc_key:016x}-{index}"), t),
        parse::Item::Rule {
            indent,
            quote_depth,
        } => render_rule(
            *indent,
            *quote_depth,
            format!("html-block-{doc_key:016x}-{index}"),
            t,
        ),
        parse::Item::Table {
            indent,
            quote_depth,
            rows,
        } => render_table(*indent, *quote_depth, rows, index, doc_key, t),
    }
}

/// Render an inert static HTML preview: compact toolbar with a scripts-disabled
/// badge and raw-source toggle, optional truncation notice, and a vertically
/// scrollable native document body.
pub fn view(s: &AppState, path: &str, content: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let truncated = content.len() > MAX_HTML_BYTES;
    let parse_input = if truncated {
        let mut end = MAX_HTML_BYTES;
        while end > 0 && !content.is_char_boundary(end) {
            end -= 1;
        }
        &content[..end]
    } else {
        content
    };
    let hash = hash_bytes(parse_input.as_bytes());
    let key: CacheKey = (path.to_string(), content.len(), hash);
    let parsed = parse_cached(parse_input, key);
    let doc_key = hash;

    let mut root = col()
        .key("html-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .child(html_toolbar(s, t));

    if truncated {
        root = root.child(html_banner(
            "html-truncation-banner",
            loc(
                s,
                "这个 HTML 文件超过 2 MiB，仅预览前 2 MiB；可查看源码浏览完整内容。",
                "This HTML file is larger than 2 MiB; previewing the first 2 MiB. View raw to inspect the full file.",
            ),
            t,
        ));
    }

    match parsed {
        None => root.child(html_fallback(
            "html-parse-fallback",
            &icons::TRIANGLE_ALERT,
            loc(s, "HTML 内容过于复杂", "HTML content is too complex"),
            loc(
                s,
                "解析超出嵌套或体积上限，可查看源码浏览完整内容。",
                "Parsing exceeded the nesting or size limits. View raw to inspect the full source.",
            ),
            t,
        )),
        Some(doc) if doc.items.is_empty() => root.child(html_fallback(
            "html-empty",
            &icons::FILE_CODE,
            loc(s, "空 HTML 页面", "Empty HTML page"),
            loc(
                s,
                "这个文件没有可显示的文本内容。",
                "This file has no renderable text content.",
            ),
            t,
        )),
        Some(doc) => {
            let mut body = col()
                .key("html-preview-content")
                .w_full()
                .padding(20.0)
                .gap(10.0);
            for (index, item) in doc.items.iter().enumerate() {
                body = body.child(render_item(item, index, doc_key, t));
            }
            root.child(
                col()
                    .key("html-preview-scroll")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec::default())
                    .child(body)
                    .scroll_bar(k),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_path_detection_is_case_insensitive() {
        assert!(is_html_path("index.html"));
        assert!(is_html_path("Page.HTM"));
        assert!(is_html_path("/tmp/site/HtMl/Index.Html"));
        assert!(!is_html_path("index.xhtml"));
        assert!(!is_html_path("index.html.txt"));
        assert!(!is_html_path("styles.css"));
        assert!(!is_html_path(""));
    }

    #[test]
    fn safe_links_only_allow_http_and_https() {
        assert!(parse::is_safe_link("https://example.com/docs"));
        assert!(parse::is_safe_link("HTTP://example.com"));
        assert!(parse::is_safe_link("HtTpS://example.com/path?q=1#top"));
        assert!(parse::is_safe_link("  https://example.com  "));
        assert!(!parse::is_safe_link("javascript:alert(1)"));
        assert!(!parse::is_safe_link("JavaScript:alert(1)"));
        assert!(!parse::is_safe_link(
            "data:text/html,<script>alert(1)</script>"
        ));
        assert!(!parse::is_safe_link("file:///etc/passwd"));
        assert!(!parse::is_safe_link("vbscript:msgbox(1)"));
        assert!(!parse::is_safe_link("/relative/path"));
        assert!(!parse::is_safe_link("java\nscript:alert(1)"));
        assert!(!parse::is_safe_link("httpsx://example.com"));
    }

    fn document_text(doc: &parse::ParsedDocument) -> String {
        let mut out = String::new();
        for item in &doc.items {
            match item {
                parse::Item::Run(run) => out.push_str(&run.text),
                parse::Item::Rule { .. } => {}
                parse::Item::Table { rows, .. } => {
                    for row in rows {
                        for cell in &row.cells {
                            out.push_str(&cell.text.text);
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn strips_scripts_styles_embeds_and_forms() {
        let html = r#"<html><head><title>Hidden title</title><style>body{color:red}</style><script>alert("head")</script></head>
            <body><h1>Hello</h1><script>evil()</script><style>.x{display:none}</style>
            <iframe src="https://example.com"></iframe><img src="https://example.com/a.png" alt="pic">
            <form><input value="x"><button>Submit</button></form>
            <p style="display:none">Secret</p>
            <p>World</p><a href="https://example.com">safe</a><a href="javascript:alert(1)">unsafe</a></body></html>"#;
        let doc = parse::parse_document(html).expect("parse document");
        let text = document_text(&doc);
        assert!(text.contains("Hello"), "missing heading: {text:?}");
        assert!(text.contains("World"), "missing paragraph: {text:?}");
        assert!(text.contains("safe"), "missing safe anchor text: {text:?}");
        assert!(
            text.contains("unsafe"),
            "missing unsafe anchor text: {text:?}"
        );
        for forbidden in [
            "Hidden title",
            "alert",
            "evil",
            "body{",
            "display:none",
            "Submit",
            "Secret",
            "pic",
        ] {
            assert!(
                !text.contains(forbidden),
                "unexpected {forbidden:?} in {text:?}"
            );
        }
        let mut links = Vec::new();
        for item in &doc.items {
            if let parse::Item::Run(run) = item {
                for mark in &run.marks {
                    if let Some(link) = mark.link.as_deref() {
                        links.push(link.to_string());
                    }
                }
            }
        }
        assert_eq!(links, vec!["https://example.com".to_string()]);
    }

    #[test]
    fn decodes_entities_and_preserves_unicode() {
        assert_eq!(
            entities::decode_entities("Tom &amp; Jerry &lt;3 中文"),
            "Tom & Jerry <3 中文"
        );
        assert_eq!(entities::decode_entities("&#x4e2d;&#25991;"), "中文");
        assert_eq!(
            entities::decode_entities("&quot;hi&quot; &nbsp;&mdash;"),
            "\"hi\" \u{00A0}\u{2014}"
        );
        let doc =
            parse::parse_document("<p>Tom &amp; Jerry &lt;3 中文</p>").expect("parse document");
        assert_eq!(document_text(&doc), "Tom & Jerry <3 中文");
    }

    #[test]
    fn renders_headings_lists_quotes_code_and_tables_as_items() {
        let html = r#"<h1>Title</h1><p><strong>Bold</strong> <em>Italic</em> <code>code()</code> <s>old</s> <a href="HTTPS://example.com">link</a></p>
            <ul><li>One</li><li>Two<ol start="3"><li>Nested</li></ol></li></ul>
            <blockquote><p>Quote</p></blockquote>
            <pre><code>fn main() {
    println!("hi");
}</code></pre><hr>
            <table><thead><tr><th>Name</th><th>Value</th></tr></thead><tbody><tr><td>A</td><td>1</td></tr></tbody></table>"#;
        let doc = parse::parse_document(html).expect("parse document");
        let text = document_text(&doc);
        assert!(text.contains("Title"));
        assert!(text.contains("• One"));
        assert!(text.contains("3. Nested"));
        assert!(text.contains("Quote"));
        assert!(text.contains("fn main() {\n    println!(\"hi\");\n}"));
        assert!(text.contains("Name"));
        assert!(
            doc.items
                .iter()
                .any(|item| matches!(item, parse::Item::Rule { .. }))
        );
        assert!(doc
            .items
            .iter()
            .any(|item| matches!(item, parse::Item::Table { rows, .. } if rows.len() == 2 && rows[0].header)));
    }
}
