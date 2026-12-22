//! Markdown extensions for ZCode Rune:
//! - GFM footnote preprocessing when the renderer does not enable footnote events
//!   (`[^id]` → Unicode superscript marker + bottom footnote section).
//! - `::code-comment{...}` directive extraction (ZCode assistant code-comment cards)
//!   returning typed comments plus the cleaned visible text.
//!
//! Both passes leave fenced code blocks and inline code untouched.

use std::collections::HashMap;

/// One extracted code-comment directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeComment {
    pub title: String,
    pub body: String,
    pub file: String,
    pub start_line: Option<u32>,
    pub end_line: Option<u32>,
    pub priority: Option<u8>,
    pub source_start: usize,
    pub source_end: usize,
    pub raw: String,
}

/// Result of `project_code_comments`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeCommentProjection {
    pub comments: Vec<CodeComment>,
    pub visible_text: String,
}

/// One footnote definition rendered at the bottom of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footnote {
    pub id: String,
    pub index: usize,
    /// Unicode superscript marker (e.g. `¹`, `¹²`).
    pub marker: String,
    pub content: String,
}

/// Result of `preprocess_footnotes`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FootnoteProjection {
    pub visible_text: String,
    pub footnotes: Vec<Footnote>,
}

/// Combined Markdown preprocessing result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownProjection {
    pub visible_text: String,
    pub code_comments: Vec<CodeComment>,
    pub footnotes: Vec<Footnote>,
}

fn is_fence_marker(line: &str) -> Option<(u8, usize)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut spaces = 0;
    while i < bytes.len() && bytes[i] == b' ' && spaces < 4 {
        i += 1;
        spaces += 1;
    }
    if spaces > 3 || i >= bytes.len() {
        return None;
    }
    let ch = bytes[i];
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let start = i;
    while i < bytes.len() && bytes[i] == ch {
        i += 1;
    }
    let count = i - start;
    if count >= 3 { Some((ch, count)) } else { None }
}

fn line_ranges(content: &str) -> Vec<(usize, usize, usize)> {
    // (line_start, line_end_without_newline, next_line_start)
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, b) in content.bytes().enumerate() {
        if b == b'\n' {
            let mut end = i;
            if end > start && content.as_bytes()[end - 1] == b'\r' {
                end -= 1;
            }
            out.push((start, end, i + 1));
            start = i + 1;
        }
    }
    if start <= content.len() {
        let mut end = content.len();
        if end > start && content.as_bytes()[end - 1] == b'\r' {
            end -= 1;
        }
        out.push((start, end, content.len()));
    }
    out
}

/// Ranges of fenced code blocks and inline code spans, sorted and merged.
pub fn markdown_code_ranges(content: &str) -> Vec<(usize, usize)> {
    let mut explicit: Vec<(usize, usize)> = Vec::new();
    let mut fence: Option<(u8, usize, usize)> = None;
    for (line_start, line_end, next) in line_ranges(content) {
        let line = &content[line_start..line_end];
        if let Some((ch, count)) = is_fence_marker(line) {
            match fence {
                None => fence = Some((ch, count, line_start)),
                Some((fch, fcount, start)) if fch == ch && count >= fcount => {
                    explicit.push((start, next));
                    fence = None;
                }
                _ => {}
            }
        }
    }
    if let Some((_, _, start)) = fence {
        explicit.push((start, content.len()));
    }
    let bytes = content.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'`' || explicit.iter().any(|&(s, e)| i >= s && i < e) {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i] == b'`' {
            i += 1;
        }
        let run = i - start;
        let mut j = i;
        let mut found = None;
        while j < bytes.len() {
            if bytes[j] == b'`' && !explicit.iter().any(|&(s, e)| j >= s && j < e) {
                let close_start = j;
                while j < bytes.len() && bytes[j] == b'`' {
                    j += 1;
                }
                if j - close_start == run {
                    found = Some(j);
                    break;
                }
            } else {
                j += 1;
            }
        }
        if let Some(end) = found {
            explicit.push((start, end));
            i = end;
        }
    }
    explicit.sort_by_key(|&(s, e)| (s, e));
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in explicit {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }
    merged
}

fn inside_ranges(pos: usize, ranges: &[(usize, usize)]) -> bool {
    ranges.iter().any(|&(s, e)| pos >= s && pos < e)
}

/// Unicode superscript digits for a positive integer.
pub fn superscript_digits(n: usize) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            other => other,
        })
        .collect()
}

fn normalize_footnote_label(label: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in label.trim().chars() {
        if ch.is_whitespace() {
            space = !out.is_empty();
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        }
    }
    out
}

fn parse_footnote_def_line(line: &str) -> Option<(String, String)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut spaces = 0;
    while i < bytes.len() && bytes[i] == b' ' && spaces < 4 {
        i += 1;
        spaces += 1;
    }
    if spaces > 3 || !line[i..].starts_with("[^") {
        return None;
    }
    let body = &line[i + 2..];
    let close = body.find("]:")?;
    let label = body[..close].trim();
    if label.is_empty() || label.contains(']') {
        return None;
    }
    let rest = body[close + 2..].trim_start();
    Some((label.to_string(), rest.to_string()))
}

/// Preprocess GFM footnotes: extract `[^id]: ...` definitions, replace
/// `[^id]` references with Unicode superscript markers, and append a bottom
/// footnote region. Fenced/inline code is preserved verbatim.
pub fn preprocess_footnotes(input: &str) -> FootnoteProjection {
    if !input.contains("[^") {
        return FootnoteProjection {
            visible_text: input.to_string(),
            footnotes: Vec::new(),
        };
    }
    let code_ranges = markdown_code_ranges(input);
    let lines = line_ranges(input);
    let mut defs_order: Vec<String> = Vec::new();
    let mut defs: HashMap<String, (String, String)> = HashMap::new(); // norm -> (original id, content)
    let mut kept = String::new();
    let mut index = 0usize;
    while index < lines.len() {
        let (line_start, line_end, next) = lines[index];
        let line = &input[line_start..line_end];
        if inside_ranges(line_start, &code_ranges) {
            kept.push_str(&input[line_start..next]);
            index += 1;
            continue;
        }
        if let Some((label, mut content)) = parse_footnote_def_line(line) {
            let norm = normalize_footnote_label(&label);
            index += 1;
            // Continuation lines: indented (2+ spaces or tab); blank line only when
            // followed by another indented continuation line.
            while index < lines.len() {
                let (cs, ce, cn) = lines[index];
                let candidate = &input[cs..ce];
                let indented = candidate.starts_with("  ") || candidate.starts_with('\t');
                if indented && !candidate.trim().is_empty() {
                    if !content.is_empty() {
                        content.push('\n');
                    }
                    content.push_str(candidate.trim());
                    index += 1;
                } else if candidate.trim().is_empty() && index + 1 < lines.len() && {
                    let (ns, ne, _) = lines[index + 1];
                    let next_line = &input[ns..ne];
                    (next_line.starts_with("  ") || next_line.starts_with('\t'))
                        && !next_line.trim().is_empty()
                } {
                    index += 1;
                } else {
                    let _ = cn;
                    break;
                }
            }
            if !defs.contains_key(&norm) {
                defs_order.push(norm.clone());
                defs.insert(norm, (label, content));
            }
            continue;
        }
        kept.push_str(&input[line_start..next]);
        index += 1;
    }

    let clean_ranges = markdown_code_ranges(&kept);
    let mut assigned: HashMap<String, usize> = HashMap::new();
    let mut ordered_norms: Vec<String> = Vec::new();
    let mut out = String::with_capacity(kept.len() + 32);
    let bytes = kept.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'['
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'^'
            && !inside_ranges(i, &clean_ranges)
        {
            if let Some(rel) = kept[i + 2..].find(']') {
                let label = &kept[i + 2..i + 2 + rel];
                let norm = normalize_footnote_label(label);
                if !norm.is_empty() && defs.contains_key(&norm) {
                    let next_index = match assigned.get(&norm) {
                        Some(idx) => *idx,
                        None => {
                            let idx = assigned.len() + 1;
                            assigned.insert(norm.clone(), idx);
                            ordered_norms.push(norm.clone());
                            idx
                        }
                    };
                    out.push_str(&superscript_digits(next_index));
                    i = i + 2 + rel + 1;
                    continue;
                }
            }
        }
        let start = i;
        i += 1;
        while i < bytes.len() && !kept.is_char_boundary(i) {
            i += 1;
        }
        out.push_str(&kept[start..i]);
    }

    let mut footnotes = Vec::new();
    for norm in &ordered_norms {
        if let Some((id, content)) = defs.get(norm) {
            let index = assigned[norm];
            footnotes.push(Footnote {
                id: id.clone(),
                index,
                marker: superscript_digits(index),
                content: content.clone(),
            });
        }
    }
    for norm in &defs_order {
        if !assigned.contains_key(norm) {
            if let Some((id, content)) = defs.get(norm) {
                let index = footnotes.len() + 1;
                footnotes.push(Footnote {
                    id: id.clone(),
                    index,
                    marker: superscript_digits(index),
                    content: content.clone(),
                });
            }
        }
    }

    let mut visible_text = out.trim_end().to_string();
    if !footnotes.is_empty() {
        if !visible_text.is_empty() {
            visible_text.push_str("\n\n");
        }
        visible_text.push_str("---\n\n");
        for footnote in &footnotes {
            visible_text.push_str(&footnote.marker);
            visible_text.push(' ');
            let mut first = true;
            for line in footnote.content.split('\n') {
                if !first {
                    visible_text.push_str("\n  ");
                }
                visible_text.push_str(line);
                first = false;
            }
            visible_text.push('\n');
        }
        visible_text = visible_text.trim_end().to_string();
    }
    FootnoteProjection {
        visible_text,
        footnotes,
    }
}

fn is_param_name_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_param_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'
}

fn quote_close(ch: char) -> Option<char> {
    match ch {
        '"' => Some('"'),
        '\'' => Some('\''),
        '“' => Some('”'),
        '‘' => Some('’'),
        _ => None,
    }
}

fn find_directive_closing_brace(content: &str, open_byte: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (offset, ch) in content[open_byte + 1..].char_indices() {
        let byte = open_byte + 1 + offset;
        if let Some(close) = quote {
            if close != quote_open(close) && ch == '\n' {
                return None;
            }
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == close {
                quote = None;
            }
            continue;
        }
        if let Some(close) = quote_close(ch) {
            quote = Some(close);
        } else if ch == '}' {
            return Some(byte);
        }
    }
    None
}

fn quote_open(close: char) -> char {
    match close {
        '”' => '“',
        '’' => '‘',
        other => other,
    }
}

fn parse_directive_params(source: &str) -> Option<HashMap<String, String>> {
    let chars: Vec<char> = source.chars().collect();
    let mut index = 0usize;
    let mut params = HashMap::new();
    let n = chars.len();
    while index < n {
        while index < n && (chars[index].is_whitespace() || chars[index] == ',') {
            index += 1;
        }
        if index >= n {
            return Some(params);
        }
        if !is_param_name_start(chars[index]) {
            return None;
        }
        let name_start = index;
        index += 1;
        while index < n && is_param_name_char(chars[index]) {
            index += 1;
        }
        let name: String = chars[name_start..index].iter().collect();
        while index < n && chars[index].is_whitespace() {
            index += 1;
        }
        if index >= n || chars[index] != '=' {
            return None;
        }
        index += 1;
        while index < n && chars[index].is_whitespace() {
            index += 1;
        }
        if index >= n {
            return None;
        }
        let value = if let Some(close) = quote_close(chars[index]) {
            let open = chars[index];
            index += 1;
            let mut value = String::new();
            let mut closed = false;
            while index < n {
                let ch = chars[index];
                if close != open && ch == '\n' {
                    return None;
                }
                if ch == close {
                    index += 1;
                    closed = true;
                    break;
                }
                if ch == '\\' && index + 1 < n {
                    let escaped = chars[index + 1];
                    if escaped == open || escaped == close || escaped == '\\' {
                        value.push(escaped);
                    } else {
                        value.push('\\');
                        value.push(escaped);
                    }
                    index += 2;
                    continue;
                }
                value.push(ch);
                index += 1;
            }
            if !closed {
                return None;
            }
            value
        } else {
            let start = index;
            while index < n && !chars[index].is_whitespace() && chars[index] != ',' {
                index += 1;
            }
            if index == start {
                return None;
            }
            chars[start..index].iter().collect()
        };
        if index < n && !chars[index].is_whitespace() && chars[index] != ',' {
            return None;
        }
        params.insert(name, value);
    }
    Some(params)
}

fn parse_positive_u32(value: &str) -> Option<u32> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parsed = value.parse::<u32>().ok()?;
    if parsed > 0 { Some(parsed) } else { None }
}

fn parse_priority(value: &str) -> Option<u8> {
    if value.len() == 1 && matches!(value.as_bytes()[0], b'0'..=b'3') {
        Some(value.as_bytes()[0] - b'0')
    } else {
        None
    }
}

fn code_comment_from_params(
    params: &HashMap<String, String>,
    start: usize,
    end: usize,
    content: &str,
) -> Option<CodeComment> {
    let title = params.get("title")?.trim().to_string();
    let body = params.get("body")?.trim().to_string();
    let file = params.get("file")?.trim().to_string();
    if title.is_empty() || body.is_empty() || file.is_empty() {
        return None;
    }
    let start_line = params
        .get("start")
        .and_then(|v| parse_positive_u32(v.trim()));
    let parsed_end = params.get("end").and_then(|v| parse_positive_u32(v.trim()));
    let (start_line, end_line) = match start_line {
        Some(start) if parsed_end.is_none() || parsed_end.is_some_and(|e| e >= start) => {
            (Some(start), Some(parsed_end.unwrap_or(start)))
        }
        _ => (None, None),
    };
    let priority = params
        .get("priority")
        .and_then(|v| parse_priority(v.trim()));
    Some(CodeComment {
        title,
        body,
        file,
        start_line,
        end_line,
        priority,
        source_start: start,
        source_end: end,
        raw: content[start..end].to_string(),
    })
}

/// Extract valid `::code-comment{...}` directives outside Markdown code and
/// return both typed comments and the text with directives removed.
pub fn project_code_comments(content: &str) -> CodeCommentProjection {
    if !content.contains("code-comment") {
        return CodeCommentProjection {
            comments: Vec::new(),
            visible_text: content.to_string(),
        };
    }
    let protected = markdown_code_ranges(content);
    let mut comments: Vec<CodeComment> = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b':' {
            i += 1;
            continue;
        }
        if inside_ranges(i, &protected) {
            i += 1;
            continue;
        }
        let start = i;
        let mut colons = 0usize;
        while i < bytes.len() && bytes[i] == b':' {
            colons += 1;
            i += 1;
        }
        if colons != 2 && colons != 3 {
            continue;
        }
        if !content[i..].starts_with("code-comment") {
            continue;
        }
        let mut j = i + "code-comment".len();
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'{' {
            continue;
        }
        let Some(close) = find_directive_closing_brace(content, j) else {
            continue;
        };
        let end = close + 1;
        if inside_ranges(start, &protected) || inside_ranges(end - 1, &protected) {
            i = end;
            continue;
        }
        if let Some(params) = parse_directive_params(&content[j + 1..close]) {
            if let Some(comment) = code_comment_from_params(&params, start, end, content) {
                comments.push(comment);
            }
        }
        i = end;
    }

    // Replace valid directive spans: remove the whole line when the directive is the
    // line's only content; otherwise collapse the span to a single space.
    let mut visible = content.to_string();
    let mut ordered: Vec<&CodeComment> = comments.iter().collect();
    ordered.sort_by_key(|c| std::cmp::Reverse(c.source_start));
    for comment in ordered {
        let start = comment.source_start;
        let end = comment.source_end;
        let line_start = content[..start].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let next_newline = content[end..].find('\n').map(|p| end + p);
        let line_end = next_newline.unwrap_or(content.len());
        let prefix = &content[line_start..start];
        let suffix = &content[end..line_end];
        if prefix.trim().is_empty() && suffix.trim().is_empty() {
            let remove_end = next_newline.map(|p| p + 1).unwrap_or(line_end);
            if remove_end <= visible.len() {
                visible.replace_range(line_start..remove_end, "");
            }
        } else if end <= visible.len() {
            visible.replace_range(start..end, " ");
        }
    }
    CodeCommentProjection {
        comments,
        visible_text: visible,
    }
}

pub fn extract_code_comments(content: &str) -> Vec<CodeComment> {
    project_code_comments(content).comments
}

pub fn strip_code_comments(content: &str) -> String {
    project_code_comments(content).visible_text
}

/// Run both code-comment projection and footnote preprocessing.
pub fn preprocess_markdown(markdown: &str) -> MarkdownProjection {
    let comments = project_code_comments(markdown);
    let footnotes = preprocess_footnotes(&comments.visible_text);
    MarkdownProjection {
        visible_text: footnotes.visible_text,
        code_comments: comments.comments,
        footnotes: footnotes.footnotes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footnotes_and_code_comments_preserve_code_and_clean_text() {
        let source = r#"Intro[^note] and `::code-comment{title="Literal" body="no" file="/x"}`.

```ts
const x = "[^note] ::code-comment{title=\"Code\" body=\"no\" file=\"/y\"}";
```

::code-comment{title="Fix bug" body="Handle \"quotes\" and C:\\tmp\\a" file="/repo/src/lib.rs" start="12" end="14" priority="1"}

More[^note] and [^missing].

::code-comment{title="Incomplete"}

[^note]: Footnote **one** with _markup_.
"#;

        let projection = preprocess_markdown(source);
        assert_eq!(
            projection.code_comments.len(),
            1,
            "only the top-level valid directive extracts"
        );
        let comment = &projection.code_comments[0];
        assert_eq!(comment.title, "Fix bug");
        assert_eq!(comment.body, "Handle \"quotes\" and C:\\tmp\\a");
        assert_eq!(comment.file, "/repo/src/lib.rs");
        assert_eq!((comment.start_line, comment.end_line), (Some(12), Some(14)));
        assert_eq!(comment.priority, Some(1));
        assert!(comment.raw.starts_with("::code-comment{"));

        // Code block and inline code keep the literal directive / footnote syntax.
        assert!(
            projection
                .visible_text
                .contains("`::code-comment{title=\"Literal\" body=\"no\" file=\"/x\"}`")
        );
        assert!(projection.visible_text.contains(
            "const x = \"[^note] ::code-comment{title=\\\"Code\\\" body=\\\"no\\\" file=\\\"/y\\\"}\";"
        ));
        // Valid top-level directive is stripped; incomplete one stays untouched.
        assert!(!projection.visible_text.contains("Fix bug"));
        assert!(
            projection
                .visible_text
                .contains(r#"::code-comment{title="Incomplete"}"#)
        );

        // Footnotes: marker superscript + bottom footnote section; undefined stays literal.
        assert_eq!(projection.footnotes.len(), 1);
        assert_eq!(projection.footnotes[0].id, "note");
        assert_eq!(projection.footnotes[0].marker, "¹");
        assert!(projection.visible_text.contains("Intro¹ and"));
        assert!(projection.visible_text.contains("More¹ and [^missing]."));
        assert!(
            projection
                .visible_text
                .contains("---\n\n¹ Footnote **one** with _markup_.")
        );
        assert!(!projection.visible_text.contains("[^note]:"));
    }
}
