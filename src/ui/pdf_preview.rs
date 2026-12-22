//! Native PDF preview backed by the pure-Rust `hayro` rasterizer.
//!
//! A single lazy background worker owns up to two parsed PDFs (never crossing thread
//! boundaries) and renders pages on demand. The UI thread reads a shared cache of
//! metadata and up to six rendered `Pixels` LRU entries, with a stored app `Waker`
//! driving completion updates without polling. Pages render on an opaque white
//! background, are clamped to safe pixel budgets, and are shown on a scrollable paper
//! stage with page/zoom controls.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock, mpsc};
use std::thread;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use rune::{Color, Cursor, El, Icon, Pixels, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Kit, ScrollBar};

use crate::bridge::BridgeMode;
use crate::i18n::Locale;
use crate::icons;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

const MAX_PDF_BYTES: u64 = 64 * 1024 * 1024;
const MAX_OPEN_DOCS: usize = 2;
const MAX_CACHE_PAGES: usize = 6;
const MAX_RENDER_WIDTH: f32 = 2400.0;
const MAX_RENDER_HEIGHT: f32 = 3400.0;
const MAX_RENDER_PIXELS: f32 = 8_000_000.0;
const ZOOM_STEPS: [u16; 5] = [75, 100, 125, 150, 200];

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
        "PDF".to_string()
    } else {
        name.to_string()
    }
}

/// Recognize PDF paths (`.pdf`, case-insensitive).
pub fn is_pdf_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".pdf")
}

fn zoom_index(zoom_pct: u16) -> usize {
    ZOOM_STEPS
        .iter()
        .position(|step| *step == zoom_pct)
        .unwrap_or(1)
}

/// Convert premultiplied RGBA8 output from hayro into the straight-alpha RGBA8 bytes
/// expected by `rune::Pixels`. Pixels with alpha 255 are already straight; transparent
/// pixels are zeroed to avoid division by zero.
fn unpremultiply_rgba(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = pixel[3];
        if alpha == 255 {
            continue;
        }
        if alpha == 0 {
            pixel[0] = 0;
            pixel[1] = 0;
            pixel[2] = 0;
            continue;
        }
        let a = u32::from(alpha);
        for channel in &mut pixel[..3] {
            let value = u32::from(*channel);
            *channel = ((value * 255 + a / 2) / a).min(255) as u8;
        }
    }
}

/// Clamp a page's render scale so the raster target stays within the safe pixel budget:
/// width <= 2400, height <= 3400, and width * height <= 8,000,000.
fn clamp_render_scale(base_width: f32, base_height: f32, zoom: f32) -> f32 {
    let bw = if base_width.is_finite() && base_width > 0.0 {
        base_width
    } else {
        612.0
    };
    let bh = if base_height.is_finite() && base_height > 0.0 {
        base_height
    } else {
        792.0
    };
    let desired = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let mut scale = desired
        .min(MAX_RENDER_WIDTH / bw)
        .min(MAX_RENDER_HEIGHT / bh);
    let pixels = bw * bh * scale * scale;
    if pixels > MAX_RENDER_PIXELS && pixels.is_finite() {
        scale *= (MAX_RENDER_PIXELS / pixels).sqrt();
    }
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug)]
struct PdfUiState {
    page_idx: usize,
    zoom_pct: u16,
}

impl Default for PdfUiState {
    fn default() -> Self {
        Self {
            page_idx: 0,
            zoom_pct: 100,
        }
    }
}

thread_local! {
    static PDF_UI_STATE: RefCell<HashMap<String, PdfUiState>> = RefCell::new(HashMap::new());
}

fn load_ui_state(path: &str) -> PdfUiState {
    PDF_UI_STATE.with(|cell| cell.borrow().get(path).copied().unwrap_or_default())
}

fn store_ui_state(path: &str, state: PdfUiState) {
    PDF_UI_STATE.with(|cell| {
        let mut map = cell.borrow_mut();
        if map.len() >= 32 && !map.contains_key(path) {
            if let Some(oldest) = map.keys().next().cloned() {
                map.remove(&oldest);
            }
        }
        map.insert(path.to_string(), state);
    });
}

fn update_ui_state(path: &str, update: impl FnOnce(&mut PdfUiState)) {
    PDF_UI_STATE.with(|cell| {
        let mut map = cell.borrow_mut();
        if map.len() >= 32 && !map.contains_key(path) {
            if let Some(oldest) = map.keys().next().cloned() {
                map.remove(&oldest);
            }
        }
        let state = map.entry(path.to_string()).or_default();
        update(state);
    });
}

/// App-wide wake callback fired when the PDF worker stores metadata or a rendered page.
static APP_WAKER: OnceLock<rune::Waker> = OnceLock::new();
static DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Install the app waker used by the background PDF worker.
pub fn set_app_waker(waker: rune::Waker) {
    let _ = APP_WAKER.set(waker);
}

/// Returns true once after the background PDF worker publishes new metadata or pixels,
/// so `poll()` triggers an immediate redraw even when the app is otherwise at rest.
pub fn take_dirty() -> bool {
    DIRTY.swap(false, std::sync::atomic::Ordering::AcqRel)
}

fn wake_app() {
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
    if let Some(waker) = APP_WAKER.get() {
        let callback = &**waker;
        callback();
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct PageKey {
    path: String,
    page_idx: usize,
    zoom_pct: u16,
}

#[derive(Clone)]
enum DocState {
    Loading,
    Ready {
        page_count: usize,
        dims: Vec<(f32, f32)>,
    },
    Error(String),
}

#[derive(Default)]
struct SharedCache {
    docs: HashMap<String, DocState>,
    /// Most-recently-used rendered pages first, capped at `MAX_CACHE_PAGES`.
    pages: Vec<(PageKey, Pixels)>,
    /// Pages currently queued/rendering so repeated views never enqueue duplicate jobs.
    pending: HashSet<PageKey>,
}

impl SharedCache {
    fn store_page(&mut self, key: PageKey, pixels: Pixels) {
        self.pages.retain(|(existing, _)| *existing != key);
        self.pages.insert(0, (key, pixels));
        if self.pages.len() > MAX_CACHE_PAGES {
            self.pages.truncate(MAX_CACHE_PAGES);
        }
    }
}

#[derive(Clone)]
enum PdfJob {
    Open {
        path: String,
    },
    Render {
        path: String,
        page_idx: usize,
        zoom_pct: u16,
    },
}

struct CachedDoc {
    path: String,
    pdf: Pdf,
    page_dims: Vec<(f32, f32)>,
}

static SHARED_CACHE: OnceLock<Mutex<SharedCache>> = OnceLock::new();
static PDF_WORKER: OnceLock<mpsc::Sender<PdfJob>> = OnceLock::new();

fn shared_cache() -> &'static Mutex<SharedCache> {
    SHARED_CACHE.get_or_init(|| Mutex::new(SharedCache::default()))
}

fn cache_lock() -> std::sync::MutexGuard<'static, SharedCache> {
    shared_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn fail_doc(path: &str, message: String) {
    {
        let mut cache = cache_lock();
        cache.pending.retain(|key| key.path != path);
        cache
            .docs
            .insert(path.to_string(), DocState::Error(message));
    }
    wake_app();
}

fn worker_sender() -> &'static mpsc::Sender<PdfJob> {
    PDF_WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<PdfJob>();
        let _ = thread::Builder::new()
            .name("zcode-pdf-worker".to_string())
            .spawn(move || worker_loop(receiver));
        sender
    })
}

fn dispatch(job: PdfJob) {
    let failed = job.clone();
    if worker_sender().send(job).is_err() {
        let path = match failed {
            PdfJob::Open { path } | PdfJob::Render { path, .. } => path,
        };
        fail_doc(
            &path,
            "PDF 后台线程不可用 / PDF worker unavailable".to_string(),
        );
    }
}

fn sanitize_dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

fn load_pdf_document(path: &str) -> Result<(Pdf, Vec<(f32, f32)>), String> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| format!("无法读取 PDF 文件 / Unable to read PDF file: {err}"))?;
    if !metadata.is_file() {
        return Err("PDF 路径不是文件 / PDF path is not a file".to_string());
    }
    if metadata.len() > MAX_PDF_BYTES {
        return Err(format!(
            "PDF 文件超过 64 MiB 上限 / PDF exceeds the 64 MiB size limit ({} bytes)",
            metadata.len()
        ));
    }
    let bytes = std::fs::read(path)
        .map_err(|err| format!("无法读取 PDF 文件 / Unable to read PDF file: {err}"))?;
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err("PDF 文件超过 64 MiB 上限 / PDF exceeds the 64 MiB size limit".to_string());
    }
    let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Pdf::new(bytes)))
        .map_err(|_| "PDF 解析异常 / PDF parser failed".to_string())?;
    let pdf = parsed.map_err(|err| format!("PDF 解析失败 / Failed to parse PDF: {err}"))?;
    let pages = pdf.pages();
    if pages.is_empty() {
        return Err("PDF 没有可显示的页面 / PDF has no pages".to_string());
    }
    let page_dims = pages
        .iter()
        .map(|page| {
            let (width, height) = page.render_dimensions();
            (
                sanitize_dimension(width, 612.0),
                sanitize_dimension(height, 792.0),
            )
        })
        .collect();
    Ok((pdf, page_dims))
}

fn worker_loop(receiver: mpsc::Receiver<PdfJob>) {
    let mut docs: Vec<CachedDoc> = Vec::new();
    while let Ok(job) = receiver.recv() {
        match job {
            PdfJob::Open { path } => handle_open(&mut docs, &path),
            PdfJob::Render {
                path,
                page_idx,
                zoom_pct,
            } => handle_render(&mut docs, &path, page_idx, zoom_pct),
        }
    }
}

fn handle_open(docs: &mut Vec<CachedDoc>, path: &str) {
    if let Some(index) = docs.iter().position(|doc| doc.path == path) {
        if index != 0 {
            let doc = docs.remove(index);
            docs.insert(0, doc);
        }
        let page_dims = docs[0].page_dims.clone();
        let page_count = page_dims.len();
        {
            let mut cache = cache_lock();
            cache.docs.insert(
                path.to_string(),
                DocState::Ready {
                    page_count,
                    dims: page_dims,
                },
            );
        }
        wake_app();
        return;
    }
    match load_pdf_document(path) {
        Ok((pdf, page_dims)) => {
            let page_count = page_dims.len();
            docs.insert(
                0,
                CachedDoc {
                    path: path.to_string(),
                    pdf,
                    page_dims: page_dims.clone(),
                },
            );
            docs.truncate(MAX_OPEN_DOCS);
            {
                let mut cache = cache_lock();
                cache.docs.insert(
                    path.to_string(),
                    DocState::Ready {
                        page_count,
                        dims: page_dims,
                    },
                );
            }
            wake_app();
        }
        Err(message) => fail_doc(path, message),
    }
}

fn handle_render(docs: &mut Vec<CachedDoc>, path: &str, page_idx: usize, zoom_pct: u16) {
    let key = PageKey {
        path: path.to_string(),
        page_idx,
        zoom_pct,
    };
    let doc_index = if let Some(index) = docs.iter().position(|doc| doc.path == path) {
        if index != 0 {
            let doc = docs.remove(index);
            docs.insert(0, doc);
        }
        0
    } else {
        match load_pdf_document(path) {
            Ok((pdf, page_dims)) => {
                let page_count = page_dims.len();
                docs.insert(
                    0,
                    CachedDoc {
                        path: path.to_string(),
                        pdf,
                        page_dims: page_dims.clone(),
                    },
                );
                docs.truncate(MAX_OPEN_DOCS);
                {
                    let mut cache = cache_lock();
                    cache.docs.insert(
                        path.to_string(),
                        DocState::Ready {
                            page_count,
                            dims: page_dims,
                        },
                    );
                }
                0
            }
            Err(message) => {
                fail_doc(path, message);
                return;
            }
        }
    };
    let doc = &docs[doc_index];
    let Some(&(base_w, base_h)) = doc.page_dims.get(page_idx) else {
        fail_doc(
            path,
            format!("页面索引超出范围 / Page index out of range: {page_idx}"),
        );
        return;
    };
    let scale = clamp_render_scale(base_w, base_h, f32::from(zoom_pct) / 100.0);
    let rendered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> Result<(u32, u32, Vec<u8>), String> {
            let pages = doc.pdf.pages();
            let page = &pages[page_idx];
            // `RenderCache` borrows the page/document lifetime, so create it for this
            // render on the worker thread rather than storing a self-referential cache.
            let render_cache = RenderCache::new();
            let pixmap = hayro::render(
                page,
                &render_cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let width = u32::from(pixmap.width());
            let height = u32::from(pixmap.height());
            if width == 0 || height == 0 {
                return Err("PDF 页面为空 / PDF page rendered empty".to_string());
            }
            if u64::from(width) * u64::from(height) > MAX_RENDER_PIXELS as u64 {
                return Err(format!(
                    "PDF 页面超过渲染像素上限 / PDF page exceeds {} render pixels",
                    MAX_RENDER_PIXELS as u64
                ));
            }
            let mut rgba = pixmap.data_as_u8_slice().to_vec();
            unpremultiply_rgba(&mut rgba);
            Ok((width, height, rgba))
        },
    ));
    let (width, height, rgba) = match rendered {
        Ok(Ok(value)) => value,
        Ok(Err(message)) => {
            fail_doc(path, message);
            return;
        }
        Err(_) => {
            fail_doc(path, "PDF 渲染异常 / PDF rendering failed".to_string());
            return;
        }
    };
    let pixels = Pixels::from_rgba(width, height, rgba);
    {
        let mut cache = cache_lock();
        cache.pending.remove(&key);
        cache.store_page(key, pixels);
    }
    wake_app();
}

fn tool_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: String,
    enabled: bool,
    t: &ZCodeTokens,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut button = row()
        .key(key.into())
        .w(24.0)
        .h(24.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.selected)
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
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
        });
    if !enabled {
        button = button.opacity(0.4);
    }
    button.child(icons::icon_el(glyph, 14.0, t.foreground_subtle))
}

fn pdf_toolbar(
    s: &AppState,
    path: &str,
    page_count: Option<usize>,
    page_idx: usize,
    zoom_pct: u16,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let prev_label = loc(s, "上一页", "Previous page");
    let next_label = loc(s, "下一页", "Next page");
    let zoom_out_label = loc(s, "缩小", "Zoom out");
    let zoom_in_label = loc(s, "放大", "Zoom in");
    let prev_enabled = page_idx > 0;
    let next_enabled = page_count.is_some_and(|count| page_idx + 1 < count);
    let z_idx = zoom_index(zoom_pct);
    let zoom_out_enabled = z_idx > 0;
    let zoom_in_enabled = z_idx + 1 < ZOOM_STEPS.len();
    let prev_zoom = ZOOM_STEPS[z_idx.saturating_sub(1)];
    let next_zoom = ZOOM_STEPS[(z_idx + 1).min(ZOOM_STEPS.len() - 1)];
    let page_label = match page_count {
        Some(count) => format!("{} / {}", page_idx + 1, count.max(1)),
        None => "– / –".to_string(),
    };

    let prev_path = path.to_string();
    let prev = tool_button(
        "pdf-prev",
        &icons::CHEVRON_LEFT,
        prev_label,
        prev_enabled,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            update_ui_state(&prev_path, |state| {
                state.page_idx = state.page_idx.saturating_sub(1);
            });
            tx.instant();
        },
    );
    let next_path = path.to_string();
    let next_limit = page_count.unwrap_or(1);
    let next = tool_button(
        "pdf-next",
        &icons::CHEVRON_RIGHT,
        next_label,
        next_enabled,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            update_ui_state(&next_path, |state| {
                if state.page_idx + 1 < next_limit {
                    state.page_idx += 1;
                }
            });
            tx.instant();
        },
    );
    let zoom_out_path = path.to_string();
    let zoom_out = tool_button(
        "pdf-zoom-out",
        &icons::MINUS,
        zoom_out_label,
        zoom_out_enabled,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            update_ui_state(&zoom_out_path, |state| {
                state.zoom_pct = prev_zoom;
            });
            tx.instant();
        },
    );
    let zoom_in_path = path.to_string();
    let zoom_in = tool_button(
        "pdf-zoom-in",
        &icons::PLUS,
        zoom_in_label,
        zoom_in_enabled,
        t,
        move |_s: &mut AppState, tx: &mut Tx| {
            update_ui_state(&zoom_in_path, |state| {
                state.zoom_pct = next_zoom;
            });
            tx.instant();
        },
    );

    row()
        .key("pdf-toolbar")
        .w_full()
        .h(34.0)
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .px(10.0)
        .fill(t.header)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(icons::icon_el(&icons::FILE_TEXT, 14.0, t.foreground_subtle).key("pdf-toolbar-icon"))
        .child(prev)
        .child(
            text(page_label)
                .key("pdf-page-label")
                .font(ty.sm_medium)
                .color(t.foreground)
                .shrink_by(0.0),
        )
        .child(next)
        .child(el().key("pdf-toolbar-spacer").grow(1.0).min_w(0.0))
        .child(zoom_out)
        .child(
            text(format!("{zoom_pct}%"))
                .key("pdf-zoom-label")
                .font(ty.sm_medium)
                .color(t.foreground)
                .shrink_by(0.0),
        )
        .child(zoom_in)
}

fn stage_loading(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    col()
        .key("pdf-loader")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .child(
            rune_kit::Loader::new()
                .size(24.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k)
                .key("pdf-loader-spinner"),
        )
        .child(
            text(loc(s, "正在渲染 PDF 页面…", "Rendering PDF page…"))
                .key("pdf-loader-label")
                .font(ty.sm)
                .color(t.foreground_subtle),
        )
}

fn page_stage(
    pixels: &Pixels,
    base_dims: (f32, f32),
    zoom_pct: u16,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let (pixel_w, pixel_h) = pixels.size();
    let (width, height) = if pixel_w > 0 && pixel_h > 0 {
        (pixel_w as f32, pixel_h as f32)
    } else {
        let zoom = f32::from(zoom_pct) / 100.0;
        ((base_dims.0 * zoom).max(1.0), (base_dims.1 * zoom).max(1.0))
    };
    let page = el()
        .key("pdf-page")
        .w(width)
        .h(height)
        .shrink_by(0.0)
        .fill(Color::WHITE)
        .shadow(2.0, 12.0, Color::BLACK.alpha(0.16))
        .pixels_fit(pixels, SurfaceFit::Fit);
    let content = col()
        .key("pdf-stage-content")
        .min_w_frac(1.0)
        .min_h(0.0)
        .items_center()
        .padding(24.0)
        .child(page);
    col()
        .key("pdf-stage-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.background_alt)
        .scroll_xy()
        .child(content)
        .scroll_bars_xy(k)
}

fn open_external_button(key: &'static str, path: &str, label: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let target = path.to_string();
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
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .cursor(Cursor::Pointer)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_path(Path::new(target.as_str()));
        })
        .child(icons::icon_el(&icons::EXTERNAL_LINK, 14.0, t.foreground))
        .child(text(label).font(ty.button).color(t.foreground))
}

fn static_card(s: &AppState, path: &str, missing: bool, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let name = display_name(path);
    let (glyph, title, subtitle) = if missing {
        (
            &icons::TRIANGLE_ALERT,
            loc(s, "无法预览 PDF", "PDF unavailable"),
            loc(
                s,
                "文件不存在或无法从磁盘读取",
                "File is missing or unreadable on disk",
            ),
        )
    } else {
        (
            &icons::FILE_TEXT,
            loc(s, "PDF 文档", "PDF document"),
            loc(
                s,
                "静态预览，不启动 PDF 渲染",
                "Static preview; PDF rendering is not started",
            ),
        )
    };
    let mut card = col()
        .key("pdf-static-card")
        .w_full()
        .max_w(430.0)
        .items_center()
        .gap(8.0)
        .padding(20.0)
        .radius(16.0)
        .fill(t.card)
        .border(0.5, t.border)
        .child(
            icons::icon_el(
                glyph,
                32.0,
                if missing {
                    t.destructive
                } else {
                    t.foreground_subtle
                },
            )
            .key("pdf-static-icon"),
        )
        .child(
            text(title)
                .key("pdf-static-title")
                .font(ty.lg)
                .color(t.foreground),
        );
    if !name.is_empty() {
        card = card.child(
            text(name)
                .key("pdf-static-name")
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .truncate()
                .max_w(360.0),
        );
    }
    card = card.child(
        text(subtitle)
            .key("pdf-static-subtitle")
            .font(ty.sm)
            .color(t.foreground_subtle)
            .wrap(),
    );
    if !path.trim().is_empty() {
        card = card.child(
            text(path.to_string())
                .key("pdf-static-path")
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .wrap_anywhere()
                .max_w(380.0),
        );
    }
    col()
        .key("pdf-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(card)
}

fn error_card(s: &AppState, path: &str, message: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let name = display_name(path);
    let card = col()
        .key("pdf-error-card")
        .w_full()
        .max_w(430.0)
        .items_center()
        .gap(8.0)
        .padding(20.0)
        .radius(16.0)
        .fill(t.card)
        .border(0.5, t.border)
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 28.0, t.destructive).key("pdf-error-icon"))
        .child(
            text(loc(s, "无法渲染 PDF", "Unable to render PDF"))
                .key("pdf-error-title")
                .font(ty.lg)
                .color(t.foreground),
        )
        .child(
            text(name)
                .key("pdf-error-name")
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .truncate()
                .max_w(360.0),
        )
        .child(
            text(message.to_string())
                .key("pdf-error-message")
                .font(ty.xs)
                .color(t.destructive)
                .wrap_anywhere()
                .max_w(380.0),
        )
        .child(open_external_button(
            "pdf-open-external",
            path,
            loc(s, "用系统应用打开", "Open externally"),
            t,
        ))
        .child(
            text(path.to_string())
                .key("pdf-error-path")
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .wrap_anywhere()
                .max_w(380.0),
        );
    col()
        .key("pdf-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(card)
}

/// Build the native PDF preview for `path`.
pub fn view(s: &AppState, path: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let exists = !path.trim().is_empty() && Path::new(path).is_file();
    if s.scene_mode || is_demo(s) || !exists {
        let missing = !exists && !s.scene_mode && !is_demo(s);
        return static_card(s, path, missing, t);
    }

    let mut ui = load_ui_state(path);
    if !ZOOM_STEPS.contains(&ui.zoom_pct) {
        ui.zoom_pct = 100;
        store_ui_state(path, ui);
    }

    let (doc_state, need_open) = {
        let mut cache = cache_lock();
        let need_open = !cache.docs.contains_key(path);
        if need_open {
            cache.docs.insert(path.to_string(), DocState::Loading);
        }
        let state = cache.docs.get(path).cloned().unwrap_or(DocState::Loading);
        (state, need_open)
    };
    if need_open {
        dispatch(PdfJob::Open {
            path: path.to_string(),
        });
    }

    let mut page_count = None;
    let body = match &doc_state {
        DocState::Loading => stage_loading(s, t, k),
        DocState::Error(message) => return error_card(s, path, message, t),
        DocState::Ready {
            page_count: count,
            dims,
        } => {
            page_count = Some(*count);
            let max_idx = count.saturating_sub(1);
            if ui.page_idx > max_idx {
                ui.page_idx = max_idx;
                store_ui_state(path, ui);
            }
            let base_dims = dims.get(ui.page_idx).copied().unwrap_or((612.0, 792.0));
            let key = PageKey {
                path: path.to_string(),
                page_idx: ui.page_idx,
                zoom_pct: ui.zoom_pct,
            };
            let (cached, need_render) = {
                let mut cache = cache_lock();
                let mut cached = None;
                if let Some(index) = cache
                    .pages
                    .iter()
                    .position(|(entry_key, _)| *entry_key == key)
                {
                    let entry = cache.pages.remove(index);
                    cached = Some(entry.1.clone());
                    cache.pages.insert(0, entry);
                }
                let mut need_render = false;
                if cached.is_none() && cache.pending.insert(key.clone()) {
                    need_render = true;
                }
                (cached, need_render)
            };
            if need_render {
                dispatch(PdfJob::Render {
                    path: path.to_string(),
                    page_idx: ui.page_idx,
                    zoom_pct: ui.zoom_pct,
                });
            }
            if let Some(pixels) = cached {
                page_stage(&pixels, base_dims, ui.zoom_pct, t, k)
            } else {
                stage_loading(s, t, k)
            }
        }
    };

    let toolbar = pdf_toolbar(s, path, page_count, ui.page_idx, ui.zoom_pct, t);
    col()
        .key("pdf-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .child(toolbar)
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_pdf_paths_case_insensitively() {
        assert!(is_pdf_path("report.pdf"));
        assert!(is_pdf_path("/tmp/REPORT.PDF"));
        assert!(is_pdf_path("mixed.PdF"));
        assert!(!is_pdf_path("report.pdf.txt"));
        assert!(!is_pdf_path("pdf"));
        assert!(!is_pdf_path("report.txt"));
    }

    #[test]
    fn unpremultiplies_semi_transparent_pixels() {
        let mut rgba = vec![
            128, 64, 32, 128, // 50% alpha premultiplied
            10, 20, 30, 255, // opaque unchanged
            5, 6, 7, 0, // transparent zeroed
        ];
        unpremultiply_rgba(&mut rgba);
        assert_eq!(&rgba[0..4], &[255, 128, 64, 128]);
        assert_eq!(&rgba[4..8], &[10, 20, 30, 255]);
        assert_eq!(&rgba[8..12], &[0, 0, 0, 0]);
    }

    #[test]
    fn clamps_render_scale_to_safe_pixels() {
        let normal = clamp_render_scale(612.0, 792.0, 1.0);
        assert!((normal - 1.0).abs() < 1e-6);

        let tall = clamp_render_scale(800.0, 4000.0, 1.0);
        assert!((tall - 0.85).abs() < 1e-4);
        assert!(800.0 * tall <= MAX_RENDER_WIDTH + 0.01);
        assert!(4000.0 * tall <= MAX_RENDER_HEIGHT + 0.01);

        let capped = clamp_render_scale(2400.0, 3400.0, 2.0);
        assert!(capped < 1.0);
        let width = 2400.0 * capped;
        let height = 3400.0 * capped;
        assert!(width <= MAX_RENDER_WIDTH + 0.01);
        assert!(height <= MAX_RENDER_HEIGHT + 0.01);
        assert!(width * height <= MAX_RENDER_PIXELS + 1.0);

        let fallback = clamp_render_scale(0.0, f32::NAN, 0.0);
        assert!(fallback.is_finite() && fallback > 0.0);
    }
}
