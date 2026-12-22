//! CSV / TSV table preview: pure-Rust RFC-4180 parser, sticky virtualized grid,
//! row-index gutter, zebra striping, horizontal scroll, click-to-copy cells and a
//! raw-source toggle (`s.table_raw_mode`).

use std::borrow::Cow;
use std::rc::Rc;
use std::time::Duration;

use rune::{Color, Cursor, El, GrowthSpec, Tx, col, row, text};
use rune_kit::{Kit, ScrollBar};

use crate::i18n::Locale;
use crate::icons;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

const MAX_DISPLAY_ROWS: usize = 2000;
const MAX_DISPLAY_COLS: usize = 64;
const ROW_HEIGHT: f32 = 28.0;
const HEADER_HEIGHT: f32 = 30.0;
const GUTTER_WIDTH: f32 = 48.0;
const COLUMN_WIDTH: f32 = 140.0;

/// Parsed delimited table. `rows` includes the header row as index 0 (when present)
/// and is capped to the supplied limits; `total_rows` / `total_cols` describe the
/// full source so the UI can show accurate counts and a truncation banner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedTable {
    pub rows: Vec<Vec<String>>,
    /// Data rows in the source (excluding the header row), before capping.
    pub total_rows: usize,
    /// Columns in the source (maximum field count across records), before capping.
    pub total_cols: usize,
    pub truncated: bool,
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

/// Recognize `.csv` and `.tsv` paths case-insensitively.
pub fn is_delimited_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".csv") || lower.ends_with(".tsv")
}

fn delimiter_for(path: &str) -> u8 {
    if path.to_ascii_lowercase().ends_with(".tsv") {
        b'\t'
    } else {
        b','
    }
}

fn push_record(
    row: &mut Vec<String>,
    stored: &mut Vec<Vec<String>>,
    total_records: &mut usize,
    total_cols: &mut usize,
    max_rows: usize,
    max_cols: usize,
) {
    *total_records += 1;
    let width = row.len();
    if width > *total_cols {
        *total_cols = width;
    }
    if *total_records <= max_rows {
        let mut capped = Vec::with_capacity(width.min(max_cols));
        for cell in row.drain(..) {
            if capped.len() < max_cols {
                capped.push(cell);
            }
        }
        stored.push(capped);
    } else {
        row.clear();
    }
}

/// Pure-Rust RFC-4180 parser: quoted fields, `""` escapes, CRLF/LF/CR line endings,
/// embedded delimiters and newlines inside quotes, with row/column caps.
pub fn parse_delimited(
    content: &str,
    delimiter: u8,
    max_rows: usize,
    max_cols: usize,
) -> ParsedTable {
    let bytes = content.as_bytes();
    let mut stored: Vec<Vec<String>> = Vec::new();
    let mut total_records: usize = 0;
    let mut total_cols: usize = 0;
    let mut row: Vec<String> = Vec::new();
    let mut field: Vec<u8> = Vec::new();
    let mut in_quotes = false;
    let mut field_started = false;
    let mut record_started = false;
    let mut i = 0usize;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }
    while i < bytes.len() {
        let byte = bytes[i];
        if in_quotes {
            if byte == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    field.push(b'"');
                    i += 2;
                } else {
                    in_quotes = false;
                    i += 1;
                }
            } else {
                field.push(byte);
                i += 1;
            }
            continue;
        }
        if byte == b'"' && !field_started {
            in_quotes = true;
            field_started = true;
            record_started = true;
            i += 1;
        } else if byte == delimiter {
            row.push(String::from_utf8_lossy(&field).into_owned());
            field.clear();
            field_started = false;
            record_started = true;
            i += 1;
        } else if byte == b'\n' || byte == b'\r' {
            if byte == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            if record_started {
                row.push(String::from_utf8_lossy(&field).into_owned());
                field.clear();
                push_record(
                    &mut row,
                    &mut stored,
                    &mut total_records,
                    &mut total_cols,
                    max_rows,
                    max_cols,
                );
            } else {
                field.clear();
            }
            in_quotes = false;
            field_started = false;
            record_started = false;
        } else {
            // Delimiters, quotes and newlines are ASCII, so raw bytes copied here
            // preserve valid UTF-8 sequences from the source string.
            field.push(byte);
            field_started = true;
            record_started = true;
            i += 1;
        }
    }
    if in_quotes || field_started || record_started {
        row.push(String::from_utf8_lossy(&field).into_owned());
        push_record(
            &mut row,
            &mut stored,
            &mut total_records,
            &mut total_cols,
            max_rows,
            max_cols,
        );
    }
    let total_rows = total_records.saturating_sub(1);
    let truncated = total_records > stored.len() || total_cols > max_cols;
    ParsedTable {
        rows: stored,
        total_rows,
        total_cols,
        truncated,
    }
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn display_cell(value: &str) -> String {
    let normalized = value
        .replace("\r\n", " ↵ ")
        .replace(['\n', '\r', '\t'], " ");
    normalized.trim_end().to_string()
}

/// The table view is only built while `s.table_raw_mode` is false; preview.rs
/// renders the raw code view (and its header toggle back) once this button flips
/// the mode.
fn toolbar_toggle(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let label = loc(s, "查看源码", "View raw");
    row()
        .key("table-raw-toggle")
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
        .focusable(true)
        .role("button")
        .label(label.clone())
        .cursor(Cursor::Pointer)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.table_raw_mode = !s.table_raw_mode;
            tx.instant();
        })
        .child(icons::icon_el(&icons::FILE_CODE, 12.0, t.foreground_subtle))
        .child(text(label).font(ty.xs_medium).color(t.foreground_subtle))
}

fn truncation_banner(s: &AppState, table: &ParsedTable, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let message = if is_zh(s) {
        format!(
            "仅显示前 {} 行 × {} 列（共 {} 行 · {} 列）",
            MAX_DISPLAY_ROWS, MAX_DISPLAY_COLS, table.total_rows, table.total_cols
        )
    } else {
        format!(
            "Showing the first {} rows × {} cols ({} rows · {} cols total)",
            MAX_DISPLAY_ROWS, MAX_DISPLAY_COLS, table.total_rows, table.total_cols
        )
    };
    row()
        .key("table-truncation-banner")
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

fn build_data_row(
    s: &AppState,
    table: &ParsedTable,
    row_index: usize,
    display_cols: usize,
    total_width: f32,
    t: &ZCodeTokens,
    cell_prefix: &str,
) -> El {
    let ty = t.typography();
    let row_bg = if row_index % 2 == 1 {
        t.background
    } else {
        t.panel
    };
    let data = table.rows.get(row_index + 1);
    let mut cells = row()
        .key(format!("table-row-{row_index}"))
        .w(total_width)
        .h(ROW_HEIGHT)
        .shrink_by(0.0)
        .items_center()
        .fill(row_bg)
        .hover(t.hover)
        .child(
            row()
                .key(format!("table-gutter-{row_index}"))
                .w(GUTTER_WIDTH)
                .h(ROW_HEIGHT)
                .shrink_by(0.0)
                .items_center()
                .justify_end()
                .pr(8.0)
                .sticky_left(0.0)
                .fill(row_bg)
                .border_sides([0.0, 0.5, 0.0, 0.0], t.border)
                .child(
                    text(format!("{}", row_index + 1))
                        .font(ty.xs)
                        .color(t.foreground_subtlest),
                ),
        );
    for column in 0..display_cols {
        let raw = data
            .and_then(|cells| cells.get(column))
            .cloned()
            .unwrap_or_default();
        let display = display_cell(&raw);
        let shown = if display.is_empty() {
            "—".to_string()
        } else {
            display
        };
        let copy_key = format!("{cell_prefix}-r{row_index}-c{column}");
        let copied = s.is_copied(&copy_key);
        let text_color = if copied {
            t.success_surface_foreground
        } else if raw.is_empty() {
            t.foreground_subtlest
        } else {
            t.foreground
        };
        let value_for_copy = raw.clone();
        let key_for_copy = copy_key.clone();
        let cell = row()
            .key(format!("table-cell-{row_index}-{column}"))
            .w(COLUMN_WIDTH)
            .h(ROW_HEIGHT)
            .shrink_by(0.0)
            .px(8.0)
            .gap(4.0)
            .items_center()
            .border_sides([0.0, 0.5, 0.0, 0.0], t.border)
            .fill(if copied {
                t.success_surface
            } else {
                Color::TRANSPARENT
            })
            .hover(if copied { Color::TRANSPARENT } else { t.hover })
            .press(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(format!("{}: {}", loc(s, "复制单元格", "Copy cell"), shown))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.copy(value_for_copy.clone());
                s.mark_copied(key_for_copy.clone());
                tx.wake_after(Duration::from_secs(2));
            });
        let cell = if copied {
            cell.child(icons::icon_el(
                &icons::CHECK,
                12.0,
                t.success_surface_foreground,
            ))
        } else {
            cell
        };
        cells = cells.child(
            cell.child(
                text(shown)
                    .font(ty.sm)
                    .color(text_color)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            ),
        );
    }
    cells
}

fn empty_table(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .key("table-empty")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .padding(24.0)
        .child(icons::icon_el(&icons::TABLE, 28.0, t.foreground_subtlest))
        .child(
            text(loc(s, "空表格", "Empty table"))
                .font(ty.base_medium)
                .color(t.foreground_subtle),
        )
        .child(
            text(loc(
                s,
                "这个文件没有可显示的行与列",
                "This file has no rows or columns to show",
            ))
            .font(ty.sm)
            .color(t.foreground_subtlest)
            .wrap(),
        )
}

/// Build the CSV/TSV preview: compact info bar (`N 行 · M 列` + raw toggle),
/// optional truncation banner, sticky header, virtualized rows (2000 × 64 cap),
/// sticky row-index gutter, zebra striping and horizontal scrolling.
pub fn view(s: &AppState, path: &str, content: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let delimiter = delimiter_for(path);
    let table = Rc::new(parse_delimited(
        content,
        delimiter,
        MAX_DISPLAY_ROWS + 1,
        MAX_DISPLAY_COLS,
    ));
    let count_label = if is_zh(s) {
        format!("{} 行 · {} 列", table.total_rows, table.total_cols)
    } else {
        format!("{} rows · {} cols", table.total_rows, table.total_cols)
    };
    let kind_label = if delimiter == b'\t' { "TSV" } else { "CSV" };
    let toolbar = row()
        .key("table-toolbar")
        .w_full()
        .h(34.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .fill(t.header)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(icons::icon_el(&icons::TABLE, 14.0, t.foreground_subtle))
        .child(
            text(count_label)
                .key("table-count")
                .font(ty.sm_medium)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            row()
                .key("table-kind")
                .h(18.0)
                .px(6.0)
                .items_center()
                .radius(4.0)
                .fill(t.surface)
                .child(text(kind_label).font(ty.xs).color(t.foreground_subtle)),
        )
        .child(toolbar_toggle(s, t));

    let mut root = col()
        .key("table-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .child(toolbar);

    if table.truncated {
        root = root.child(truncation_banner(s, table.as_ref(), t));
    }

    if table.rows.is_empty() {
        return root.child(empty_table(s, t));
    }

    let display_cols = table.total_cols.min(MAX_DISPLAY_COLS).max(1);
    let total_width = GUTTER_WIDTH + display_cols as f32 * COLUMN_WIDTH;
    let data_rows = table.rows.len().saturating_sub(1);
    let table_hash = hash_bytes(path.as_bytes()) ^ hash_bytes(content.as_bytes()).rotate_left(17);
    let cell_prefix = format!("table-cell-{table_hash:016x}");
    let row_key_prefix = format!("table-row-{table_hash:016x}-");

    let header_row = {
        let mut header = row()
            .key("table-header-row")
            .w(total_width)
            .h(HEADER_HEIGHT)
            .shrink_by(0.0)
            .items_center()
            .fill(t.card)
            .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
            .sticky_top(0.0)
            .child(
                row()
                    .key("table-header-gutter")
                    .w(GUTTER_WIDTH)
                    .h(HEADER_HEIGHT)
                    .shrink_by(0.0)
                    .items_center()
                    .justify_end()
                    .pr(8.0)
                    .sticky_left(0.0)
                    .fill(t.card)
                    .border_sides([0.0, 0.5, 0.0, 0.0], t.border)
                    .child(text("#").font(ty.xs_medium).color(t.foreground_subtlest)),
            );
        let header_cells = table.rows.first();
        for column in 0..display_cols {
            let label = header_cells
                .and_then(|cells| cells.get(column))
                .map(|cell| display_cell(cell))
                .unwrap_or_default();
            header = header.child(
                row()
                    .key(format!("table-header-cell-{column}"))
                    .w(COLUMN_WIDTH)
                    .h(HEADER_HEIGHT)
                    .shrink_by(0.0)
                    .px(8.0)
                    .items_center()
                    .border_sides([0.0, 0.5, 0.0, 0.0], t.border)
                    .child(
                        text(label)
                            .font(ty.sm_medium)
                            .color(t.foreground_subtle)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    ),
            );
        }
        header
    };

    let rows_table = table.clone();
    let rows_tokens = *t;
    let rows = col()
        .key("table-rows")
        .w(total_width)
        .growth(GrowthSpec::default())
        .virtual_rows(
            data_rows,
            ROW_HEIGHT,
            move |_s: &AppState, index: usize| Cow::Owned(format!("{row_key_prefix}{index}")),
            move |s: &AppState, index: usize| {
                build_data_row(
                    s,
                    rows_table.as_ref(),
                    index,
                    display_cols,
                    total_width,
                    &rows_tokens,
                    &cell_prefix,
                )
            },
        );

    let mut content_col = col()
        .key("table-grid-content")
        .w(total_width)
        .shrink_by(0.0)
        .child(header_row);
    if data_rows == 0 {
        content_col = content_col.child(
            row()
                .key("table-no-rows")
                .w(total_width)
                .padding(16.0)
                .justify_center()
                .child(
                    text(loc(s, "没有数据行", "No data rows"))
                        .font(ty.sm)
                        .color(t.foreground_subtlest),
                ),
        );
    } else {
        content_col = content_col.child(rows);
    }

    root.child(
        col()
            .key("table-grid-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll_xy()
            .child(content_col)
            .scroll_bars_xy(k),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_commas_escaped_quotes_and_crlf() {
        let csv = "name,note\r\n\"Doe, Jane\",\"said \"\"hi\"\"\nnext\"\r\nplain,ok\r\n";
        let table = parse_delimited(csv, b',', 100, 100);
        assert_eq!(
            table.rows,
            vec![
                vec!["name".to_string(), "note".to_string()],
                vec!["Doe, Jane".to_string(), "said \"hi\"\nnext".to_string()],
                vec!["plain".to_string(), "ok".to_string()],
            ]
        );
        assert_eq!(table.total_rows, 2);
        assert_eq!(table.total_cols, 2);
        assert!(!table.truncated);
    }

    #[test]
    fn parses_tsv_and_applies_caps() {
        let tsv = "a\tb\tc\n1\t2\t3\n4\t5\t6\n";
        let table = parse_delimited(tsv, b'\t', 2, 2);
        assert_eq!(
            table.rows,
            vec![
                vec!["a".to_string(), "b".to_string()],
                vec!["1".to_string(), "2".to_string()],
            ]
        );
        assert_eq!(table.total_rows, 2);
        assert_eq!(table.total_cols, 3);
        assert!(table.truncated);
    }
}
