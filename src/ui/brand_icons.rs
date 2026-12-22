//! Official ZCode brand icons for providers, plugins and document skills.
//!
//! PNG assets are embedded at compile time and decoded lazily with Rune's
//! `raster_rgba_contain`; decoded `Pixels` handles are cached per UI thread so
//! repeated renders reuse the rasterized images.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{El, Pixels, SurfaceFit, el};

use crate::theme::ZCodeTokens;

thread_local! {
    static ICON_CACHE: RefCell<HashMap<&'static str, Option<Pixels>>> =
        RefCell::new(HashMap::new());
}

fn normalize_key(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for ch in key.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !ch.is_ascii() {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

fn has_any(key: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| key.contains(needle))
}

fn decode_icon(cache_key: &'static str, bytes: &'static [u8]) -> Option<Pixels> {
    ICON_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(hit) = cache.get(cache_key) {
            return hit.clone();
        }
        let limits = rune::image::ImageLimits::new()
            .with_max_alloc(4 * 1024 * 1024)
            .with_max_pixels(1024 * 1024);
        let decoded = rune::image::raster_rgba_contain(bytes, 128, 128, limits)
            .ok()
            .map(|(width, height, rgba)| Pixels::from_rgba(width, height, rgba));
        cache.insert(cache_key, decoded.clone());
        decoded
    })
}

fn provider_asset(key: &str, is_dark: bool) -> Option<(&'static str, &'static [u8])> {
    let k = normalize_key(key);
    if k.is_empty() {
        return None;
    }
    if k.contains("bigmodel") {
        return Some((
            "provider/logo-bigmodel",
            include_bytes!("../../assets/provider-icons/logo-bigmodel.png"),
        ));
    }
    if k.contains("zaisquare") {
        return Some((
            "provider/logo-zai-square",
            include_bytes!("../../assets/provider-icons/logo-zai-square.png"),
        ));
    }
    if k.contains("zai") {
        return Some((
            "provider/zai-app",
            include_bytes!("../../assets/provider-icons/model-provider-zai-app.png"),
        ));
    }
    if k.contains("openai") {
        return Some((
            "provider/openai",
            include_bytes!("../../assets/provider-icons/model-provider-openai.png"),
        ));
    }
    if k.contains("anthropic") {
        return Some((
            "provider/anthropic",
            include_bytes!("../../assets/provider-icons/model-provider-anthropic.png"),
        ));
    }
    if k.contains("deepseek") {
        return Some((
            "provider/deepseek",
            include_bytes!("../../assets/provider-icons/model-provider-deepseek.png"),
        ));
    }
    if has_any(&k, &["google", "gemini"]) {
        return Some((
            "provider/google",
            include_bytes!("../../assets/provider-icons/model-provider-google.png"),
        ));
    }
    if k.contains("minimax") {
        return Some((
            "provider/minimax",
            include_bytes!("../../assets/provider-icons/model-provider-minimax.png"),
        ));
    }
    if has_any(&k, &["moonshot", "kimi"]) {
        return Some((
            "provider/moonshot-kimi",
            include_bytes!("../../assets/provider-icons/model-provider-moonshot-kimi.png"),
        ));
    }
    if has_any(&k, &["alibaba", "dashscope", "qwen"]) {
        return Some((
            "provider/alibaba-cloud",
            include_bytes!("../../assets/provider-icons/model-provider-alibaba-cloud.png"),
        ));
    }
    if k.contains("siliconflow") {
        return Some((
            "provider/siliconflow",
            include_bytes!("../../assets/provider-icons/model-provider-siliconflow.png"),
        ));
    }
    if k.contains("stepfun") {
        return Some((
            "provider/stepfun",
            include_bytes!("../../assets/provider-icons/model-provider-stepfun.png"),
        ));
    }
    if has_any(&k, &["tencent", "hunyuan"]) {
        return Some((
            "provider/tencent-cloud",
            include_bytes!("../../assets/provider-icons/model-provider-tencent-cloud.png"),
        ));
    }
    if has_any(&k, &["volcengine", "doubao", "ark"]) {
        return Some((
            "provider/volcengine",
            include_bytes!("../../assets/provider-icons/model-provider-volcengine.png"),
        ));
    }
    if has_any(&k, &["xiaomi", "mimo"]) {
        return Some((
            "provider/xiaomi-mimo",
            include_bytes!("../../assets/provider-icons/model-provider-xiaomi-mimo.png"),
        ));
    }
    if has_any(&k, &["xai", "grok"]) {
        return Some((
            "provider/xai",
            include_bytes!("../../assets/provider-icons/model-provider-xai.png"),
        ));
    }
    if k.contains("opencode") {
        return if is_dark {
            Some((
                "provider/opencode-dark",
                include_bytes!("../../assets/provider-icons/model-provider-opencode-dark.png"),
            ))
        } else {
            Some((
                "provider/opencode-light",
                include_bytes!("../../assets/provider-icons/model-provider-opencode-light.png"),
            ))
        };
    }
    if k.contains("openrouter") {
        return if is_dark {
            Some((
                "provider/openrouter-dark",
                include_bytes!("../../assets/provider-icons/model-provider-openrouter-dark.png"),
            ))
        } else {
            Some((
                "provider/openrouter-light",
                include_bytes!("../../assets/provider-icons/model-provider-openrouter-light.png"),
            ))
        };
    }
    if k.contains("glm") {
        return Some((
            "provider/glm",
            include_bytes!("../../assets/cli-icons/icon-glm.png"),
        ));
    }
    None
}

fn plugin_asset(key: &str) -> Option<(&'static str, &'static [u8])> {
    let k = normalize_key(key);
    if k.is_empty() {
        return None;
    }
    if has_any(&k, &["imagesearch", "搜图"]) {
        return Some((
            "plugin/image-search",
            include_bytes!("../../assets/plugin-icons/image-search.png"),
        ));
    }
    if k.contains("plugincreator") || k == "creator" {
        return Some((
            "plugin/plugin-creator",
            include_bytes!("../../assets/plugin-icons/plugin-creator.png"),
        ));
    }
    if k.contains("visualize") {
        return Some((
            "plugin/visualize",
            include_bytes!("../../assets/plugin-icons/visualize.png"),
        ));
    }
    if k.contains("pdf") {
        return Some((
            "plugin/pdf",
            include_bytes!("../../assets/plugin-icons/pdf.png"),
        ));
    }
    if has_any(&k, &["spreadsheet", "excel", "xlsx", "xls"]) {
        return Some((
            "plugin/spreadsheets",
            include_bytes!("../../assets/plugin-icons/spreadsheets.png"),
        ));
    }
    if has_any(&k, &["presentation", "ppt"]) {
        return Some((
            "plugin/presentations",
            include_bytes!("../../assets/plugin-icons/presentations.png"),
        ));
    }
    // 避免把 "ZCode Docs" 等普通文档检索插件误匹配成 Word 图标。
    if has_any(&k, &["document", "word", "docx"]) || k == "doc" {
        return Some((
            "plugin/documents",
            include_bytes!("../../assets/plugin-icons/documents.png"),
        ));
    }
    if k.contains("design") {
        return Some((
            "plugin/design",
            include_bytes!("../../assets/plugin-icons/design.png"),
        ));
    }
    None
}

fn doc_skill_asset(key: &str) -> Option<(&'static str, &'static [u8])> {
    let k = normalize_key(key);
    if k.is_empty() {
        return None;
    }
    if k.contains("pdf") {
        return Some((
            "doc-skill/pdf",
            include_bytes!("../../assets/document-skill-icons/pdf@2x.png"),
        ));
    }
    if has_any(&k, &["spreadsheet", "excel", "xlsx", "xls"]) {
        return Some((
            "doc-skill/spreadsheets",
            include_bytes!("../../assets/document-skill-icons/spreadsheets@2x.png"),
        ));
    }
    if has_any(&k, &["document", "word", "docx"]) || k == "doc" {
        return Some((
            "doc-skill/documents",
            include_bytes!("../../assets/document-skill-icons/documents@2x.png"),
        ));
    }
    plugin_asset(key)
}

/// Decoded official provider logo for an ID, slug or display name.
pub fn provider_icon_pixels(key: &str, is_dark: bool) -> Option<Pixels> {
    let (cache_key, bytes) = provider_asset(key, is_dark)?;
    decode_icon(cache_key, bytes)
}

/// Decoded official plugin icon for a plugin ID, slug or name.
pub fn plugin_icon_pixels(key: &str) -> Option<Pixels> {
    let (cache_key, bytes) = plugin_asset(key)?;
    decode_icon(cache_key, bytes)
}

/// Decoded official document-skill icon for a skill ID, slug or name.
pub fn doc_skill_icon_pixels(key: &str) -> Option<Pixels> {
    let (cache_key, bytes) = doc_skill_asset(key)?;
    decode_icon(cache_key, bytes)
}

fn pixels_el(pixels: Pixels, size: f32) -> El {
    // 裁切官方方形 PNG 四角以对齐 ZCode 4.2.1 圆角图标外观。
    let r = (size * 0.22).clamp(4.0, 9.0);
    el().size(size, size)
        .shrink_by(0.0)
        .radius(r)
        .clip_rounded(r)
        .pixels_fit(&pixels, SurfaceFit::Fit)
        .a11y_hidden()
}

/// Provider logo element, or `None` when no bundled asset matches.
pub fn provider_icon_el(key: &str, size: f32, is_dark: bool, t: &ZCodeTokens) -> Option<El> {
    let _ = t;
    Some(pixels_el(provider_icon_pixels(key, is_dark)?, size))
}

/// Plugin icon element, or `None` when no bundled asset matches.
pub fn plugin_icon_el(key: &str, size: f32, t: &ZCodeTokens) -> Option<El> {
    let _ = t;
    Some(pixels_el(plugin_icon_pixels(key)?, size))
}
