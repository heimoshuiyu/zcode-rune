//! ZCode Zai Light / Zai Dark design tokens and Rune Kit theme construction.
//!
//! Colour values mirror `docs/design-spec.md` §1.4 (computed from ZCode's
//! `packages/ui/src/styles.css` at 82a618d4). The complete 458-token palette is
//! available through `ZCodeTokens::raw_color` / `raw_color_for`.

use std::collections::HashMap;
use std::sync::OnceLock;

use rune::{Color, Curve, Easing, Spring, TextStyle};
use rune_kit::{Kit, KitTheme, Radius, Type};

/// User-selectable Zai appearance. Rune's `KitEnv::dark` maps onto this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Zai Dark is ZCode's default appearance when no preference is stored.
    #[default]
    ZaiDark,
    ZaiLight,
}

impl ThemeMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeMode::ZaiDark => "zai-dark",
            ThemeMode::ZaiLight => "zai-light",
        }
    }

    /// CSS class applied to the root alongside `.dark` for dark mode.
    pub const fn css_class(self) -> &'static str {
        match self {
            ThemeMode::ZaiDark => "theme-zai-dark",
            ThemeMode::ZaiLight => "theme-zai-light",
        }
    }

    /// Whether the root also receives the `.dark` class.
    pub const fn is_dark(self) -> bool {
        matches!(self, ThemeMode::ZaiDark)
    }

    pub const fn toggle(self) -> ThemeMode {
        match self {
            ThemeMode::ZaiDark => ThemeMode::ZaiLight,
            ThemeMode::ZaiLight => ThemeMode::ZaiDark,
        }
    }

    /// Normalises a stored preference (`light`, `dark`, `zai-light`, `zai-dark`, `system`).
    /// Returns `None` for unknown strings so callers can fall back to `useTheme`'s default.
    pub fn from_pref(pref: &str, system_dark: bool) -> Option<ThemeMode> {
        match pref.trim().to_ascii_lowercase().as_str() {
            "zai-dark" | "dark" => Some(ThemeMode::ZaiDark),
            "zai-light" | "light" => Some(ThemeMode::ZaiLight),
            "system" => Some(if system_dark {
                ThemeMode::ZaiDark
            } else {
                ThemeMode::ZaiLight
            }),
            _ => None,
        }
    }

    /// `from_pref` with ZCode's default (Zai Dark) instead of failure.
    pub fn from_pref_or_default(pref: &str, system_dark: bool) -> ThemeMode {
        Self::from_pref(pref, system_dark).unwrap_or(ThemeMode::ZaiDark)
    }

    /// Resolve a preference to a concrete appearance.
    pub fn resolve(pref: &str, system_dark: bool) -> ThemeMode {
        Self::from_pref_or_default(pref, system_dark)
    }
}

const CACHE_JSON: &str = include_str!("../docs/theme-tokens-computed.json");

#[derive(serde::Deserialize, Default)]
struct ComputedFile {
    #[serde(default)]
    themes: HashMap<String, HashMap<String, ComputedToken>>,
}

#[derive(serde::Deserialize, Default)]
struct ComputedToken {
    #[serde(default)]
    rgba: [u8; 4],
}

fn computed_palettes() -> &'static HashMap<String, HashMap<String, Color>> {
    static CACHE: OnceLock<HashMap<String, HashMap<String, Color>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let parsed: ComputedFile = serde_json::from_str(CACHE_JSON).unwrap_or_default();
        parsed
            .themes
            .into_iter()
            .map(|(theme, tokens)| {
                let converted = tokens
                    .into_iter()
                    .map(|(name, tok)| {
                        let [r, g, b, a] = tok.rgba;
                        (name, Color::srgba_u8(r, g, b, a))
                    })
                    .collect();
                (theme, converted)
            })
            .collect()
    })
}

/// Look up any of the 458 computed `--color-*` tokens for a concrete theme.
/// Accepts either the CSS variable name (`--color-background`) or its stem (`background`).
pub fn raw_color_for(mode: ThemeMode, name: &str) -> Option<Color> {
    // ZCode 4.2.1 实际侧栏为 matte charcoal #2B2B2B；computed JSON 里的旧 sidebar 值不再使用。
    if mode == ThemeMode::ZaiDark && (name == "sidebar" || name == "--color-sidebar") {
        return Some(hexv("#2B2B2B"));
    }
    let key = if name.starts_with("--") {
        name.to_string()
    } else {
        format!("--color-{name}")
    };
    let themes = computed_palettes();
    let theme_key = match mode {
        ThemeMode::ZaiDark => "zai-dark",
        ThemeMode::ZaiLight => "zai-light",
    };
    themes
        .get(theme_key)
        .and_then(|theme| theme.get(&key).copied())
}

fn hexv(s: &str) -> Color {
    rune::hex(s).unwrap_or(Color::BLACK)
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::srgba_u8(r, g, b, a)
}

/// Exact ZCode visual tokens: colours, typography sizes/line-heights, radii and
/// layout/control dimensions for the Zai Dark or Zai Light appearance.
#[derive(Debug, Clone, Copy)]
pub struct ZCodeTokens {
    pub mode: ThemeMode,

    // ── semantic colours ────────────────────────────────────────────────────
    pub background: Color,
    pub background_alt: Color,
    pub background_win_alt: Color,
    pub sidebar: Color,
    pub header: Color,
    pub panel: Color,
    pub card: Color,
    pub card_selected: Color,
    pub card_border: Color,
    pub popover: Color,
    pub popover_foreground: Color,
    pub popover_header: Color,
    pub popover_border: Color,
    pub menu: Color,
    pub menu_hover: Color,
    pub input: Color,
    pub input_focused: Color,
    pub input_border: Color,
    pub input_border_hover: Color,
    pub input_border_focused: Color,
    pub surface: Color,
    pub surface_hover: Color,
    pub hover: Color,
    pub selected: Color,
    pub accent: Color,
    pub user_message_bubble: Color,
    pub tag: Color,
    pub foreground: Color,
    pub foreground_subtle: Color,
    pub foreground_subtlest: Color,
    pub foreground_inverse: Color,
    pub brand: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub secondary: Color,
    pub border: Color,
    pub border_hover: Color,
    pub border_focus: Color,
    pub success: Color,
    pub success_foreground: Color,
    pub success_surface: Color,
    pub success_surface_foreground: Color,
    pub warning: Color,
    pub warning_foreground: Color,
    pub warning_surface: Color,
    pub warning_surface_foreground: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub destructive_surface: Color,
    pub destructive_surface_foreground: Color,
    pub resize_handle: Color,
    pub icon_blue: Color,
    pub icon_purple: Color,
    pub interaction_ask_surface: Color,
    pub interaction_ask_foreground: Color,
    pub interaction_ask_fill: Color,
    pub interaction_confirmation_surface: Color,
    pub interaction_confirmation_foreground: Color,
    pub progress_surface: Color,
    pub progress_surface_foreground: Color,
    pub idle_task: Color,
    pub idle_task_surface: Color,
    pub diff_added: Color,
    pub diff_added_foreground: Color,
    pub diff_removed: Color,
    pub diff_removed_foreground: Color,
    pub git_modified: Color,
    pub git_added: Color,
    pub git_deleted: Color,
    pub git_renamed: Color,
    pub git_untracked: Color,
    pub git_ignored: Color,
    pub git_descendant: Color,
    pub git_none: Color,
    pub toast: Color,
    pub tooltip: Color,
    pub tooltip_foreground: Color,
    pub tooltip_tag: Color,
    pub tooltip_tag_foreground: Color,
    pub find_highlight: Color,
    pub find_highlight_active: Color,
    pub terminal_bg: Color,
    pub terminal_fg: Color,
    pub terminal_cursor: Color,
    pub terminal_cursor_accent: Color,
    pub terminal_selection: Color,
    pub terminal_selection_inactive: Color,
    pub terminal_black: Color,
    pub terminal_red: Color,
    pub terminal_green: Color,
    pub terminal_yellow: Color,
    pub terminal_blue: Color,
    pub terminal_magenta: Color,
    pub terminal_cyan: Color,
    pub terminal_white: Color,
    pub terminal_bright_black: Color,
    pub terminal_bright_red: Color,
    pub terminal_bright_green: Color,
    pub terminal_bright_yellow: Color,
    pub terminal_bright_blue: Color,
    pub terminal_bright_magenta: Color,
    pub terminal_bright_cyan: Color,
    pub terminal_bright_white: Color,
    pub markdown_inline_code: Color,
    pub tab: Color,
    pub tab_active: Color,
    pub tab_border: Color,
    pub workflow_rule: Color,
    pub workflow_trace: Color,
    pub workflow_trace_strong: Color,
    pub voice_input_surface: Color,
    pub voice_input_wave: Color,

    // ── typography ──────────────────────────────────────────────────────────
    pub ui_font_size: f32,
    pub font_size_min: f32,
    pub font_size_max: f32,
    pub text_xl: f32,
    pub text_lg: f32,
    pub text_base: f32,
    pub text_caption: f32,
    pub text_sm: f32,
    pub text_xs: f32,
    pub text_2xs: f32,
    pub text_settings_title: f32,
    pub text_settings_title_lg: f32,
    pub text_mobile_input_safe: f32,
    pub line_height_tight: f32,
    pub line_height_snug: f32,
    pub line_height_normal: f32,
    pub line_height_relaxed: f32,
    pub line_height_loose: f32,

    // ── radii ───────────────────────────────────────────────────────────────
    pub radius_xs: f32,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub radius_xl: f32,
    pub radius_2xl: f32,
    pub radius_3xl: f32,
    pub radius_full: f32,

    // ── layout & control dimensions ─────────────────────────────────────────
    pub header_height: f32,
    pub chrome_inset_macos: f32,
    pub chrome_inset_linux: f32,
    pub chrome_inset_win: f32,
    pub sidebar_min_width: f32,
    pub sidebar_max_fraction: f32,
    pub sidebar_collapsed_width_linux: f32,
    pub sidebar_collapsed_width_win: f32,
    pub content_max_width: f32,
    pub draft_max_width: f32,
    pub conversation_inset: f32,
    pub conversation_column_min_width: f32,
    pub user_bubble_max_width: f32,
    pub user_bubble_padding_x: f32,
    pub user_bubble_padding_y: f32,
    pub user_bubble_gap: f32,
    pub user_bubble_radius: f32,
    pub user_bubble_top_right_radius: f32,
    pub user_bubble_squircle_radius: f32,
    pub side_pane_min_width: f32,
    pub side_pane_open_fraction: f32,
    pub side_pane_default_conversation_fraction: f32,
    pub side_pane_tab_bar_height: f32,
    pub preview_header_height: f32,
    pub resize_handle_hot_width: f32,
    pub resize_handle_line_width: f32,
    pub composer_radius: f32,
    pub composer_padding: f32,
    pub composer_gap: f32,
    pub composer_min_height: f32,
    pub composer_max_height: f32,
    pub send_button_size: f32,
    pub send_icon_size: f32,
    pub button_height_xs: f32,
    pub button_height_sm: f32,
    pub button_height_default: f32,
    pub button_height_lg: f32,
    pub icon_size_default: f32,
    pub icon_size_sm: f32,
    pub icon_size_xs: f32,
    pub icon_size_lg: f32,
    pub icon_size_xl: f32,
    pub thinking_max_height: f32,
    pub thinking_padding_left: f32,
    pub row_gap: f32,
    pub tool_detail_padding_top: f32,
    pub permission_radius: f32,
    pub permission_padding: f32,
    pub permission_gap: f32,
    pub permission_wait_badge_height: f32,
    pub terminal_target_fraction: f32,
    pub terminal_min_height: f32,
    pub terminal_max_fraction: f32,
    pub dialog_radius: f32,
    pub spacing_unit: f32,
    pub spacing_tight: f32,
    pub spacing_compact: f32,
    pub spacing_normal: f32,
    pub spacing_loose: f32,
}

impl ZCodeTokens {
    pub fn for_mode(mode: ThemeMode) -> ZCodeTokens {
        match mode {
            ThemeMode::ZaiDark => zai_dark_tokens(),
            ThemeMode::ZaiLight => zai_light_tokens(),
        }
    }

    /// Alias for `for_mode`.
    pub fn zai(mode: ThemeMode) -> ZCodeTokens {
        Self::for_mode(mode)
    }

    pub fn zai_dark() -> ZCodeTokens {
        zai_dark_tokens()
    }

    pub fn zai_light() -> ZCodeTokens {
        zai_light_tokens()
    }

    pub fn raw_color(&self, name: &str) -> Option<Color> {
        raw_color_for(self.mode, name)
    }

    /// Design-spec typography styles built from the token scale.
    pub fn typography(&self) -> ZCodeType {
        let base = self.text_base;
        let lh = |px: f32, ratio: f32| px * ratio;
        let n = self.line_height_normal;
        ZCodeType {
            xl: TextStyle::new(self.text_xl, 600.0).lh(lh(self.text_xl, n)),
            lg: TextStyle::new(self.text_lg, 600.0).lh(lh(self.text_lg, n)),
            base: TextStyle::new(base, 400.0).lh(lh(base, n)),
            base_medium: TextStyle::new(base, 500.0).lh(lh(base, n)),
            caption: TextStyle::new(self.text_caption, 400.0).lh(lh(self.text_caption, n)),
            sm: TextStyle::new(self.text_sm, 400.0).lh(lh(self.text_sm, n)),
            sm_medium: TextStyle::new(self.text_sm, 500.0).lh(lh(self.text_sm, n)),
            xs: TextStyle::new(self.text_xs, 400.0).lh(lh(self.text_xs, n)),
            xs_medium: TextStyle::new(self.text_xs, 500.0).lh(lh(self.text_xs, n)),
            xs_2: TextStyle::new(self.text_2xs, 400.0).lh(lh(self.text_2xs, n)),
            settings_title: TextStyle::new(self.text_settings_title, 600.0).lh(32.0),
            settings_title_lg: TextStyle::new(self.text_settings_title_lg, 600.0).lh(36.0),
            mono: TextStyle::new(self.text_caption, 400.0).mono().lh(20.0),
            mono_sm: TextStyle::new(self.text_sm, 400.0).mono().lh(18.0),
            semibold: TextStyle::new(base, 600.0).lh(lh(base, n)),
            button: TextStyle::new(base, 500.0).lh(lh(base, self.line_height_relaxed)),
        }
    }
}

/// Design-spec typography styles built from the token scale.
#[derive(Debug, Clone, Copy)]
pub struct ZCodeType {
    pub xl: TextStyle,
    pub lg: TextStyle,
    pub base: TextStyle,
    pub base_medium: TextStyle,
    pub caption: TextStyle,
    pub sm: TextStyle,
    pub sm_medium: TextStyle,
    pub xs: TextStyle,
    pub xs_medium: TextStyle,
    pub xs_2: TextStyle,
    pub settings_title: TextStyle,
    pub settings_title_lg: TextStyle,
    pub mono: TextStyle,
    pub mono_sm: TextStyle,
    pub semibold: TextStyle,
    pub button: TextStyle,
}

pub fn tokens_for_mode(mode: ThemeMode) -> ZCodeTokens {
    ZCodeTokens::for_mode(mode)
}

fn zai_dark_tokens() -> ZCodeTokens {
    ZCodeTokens {
        mode: ThemeMode::ZaiDark,
        background: hexv("#161616"),
        background_alt: rgba(43, 43, 43, 153),
        background_win_alt: hexv("#2B2B2B"),
        // ZCode 4.2.1 实测侧栏为 matte charcoal #2B2B2B（与近黑主卡片区分）。
        sidebar: hexv("#2B2B2B"),
        header: hexv("#202020"),
        panel: hexv("#202020"),
        card: hexv("#2B2B2B"),
        card_selected: hexv("#2B2B2B"),
        card_border: rgba(255, 255, 255, 26),
        popover: hexv("#2B2B2B"),
        popover_foreground: hexv("#F5F5F5"),
        popover_header: hexv("#202020"),
        popover_border: rgba(255, 255, 255, 26),
        menu: hexv("#2B2B2B"),
        menu_hover: hexv("#363636"),
        input: hexv("#2B2B2B"),
        input_focused: hexv("#2B2B2B"),
        input_border: rgba(255, 255, 255, 26),
        input_border_hover: rgba(255, 255, 255, 38),
        input_border_focused: rgba(255, 255, 255, 38),
        surface: rgba(255, 255, 255, 13),
        surface_hover: rgba(255, 255, 255, 26),
        hover: rgba(255, 255, 255, 13),
        selected: rgba(255, 255, 255, 26),
        accent: hexv("#001D3D"),
        user_message_bubble: rgba(255, 255, 255, 20),
        tag: hexv("#363636"),
        foreground: hexv("#F5F5F5"),
        foreground_subtle: rgba(212, 212, 212, 153),
        foreground_subtlest: rgba(212, 212, 212, 77),
        foreground_inverse: hexv("#000000"),
        brand: hexv("#FFFFFF"),
        primary: hexv("#FFFFFF"),
        primary_foreground: hexv("#000000"),
        secondary: hexv("#363636"),
        border: rgba(255, 255, 255, 26),
        border_hover: rgba(255, 255, 255, 38),
        border_focus: rgba(255, 255, 255, 38),
        success: hexv("#46BF72"),
        success_foreground: hexv("#000000"),
        success_surface: rgba(70, 191, 114, 41),
        success_surface_foreground: hexv("#87D9A4"),
        warning: hexv("#FF8A30"),
        warning_foreground: hexv("#000000"),
        warning_surface: rgba(255, 138, 48, 41),
        warning_surface_foreground: hexv("#FFA159"),
        destructive: hexv("#FF5C5C"),
        destructive_foreground: hexv("#FFFFFF"),
        destructive_surface: rgba(255, 92, 92, 41),
        destructive_surface_foreground: hexv("#FF8585"),
        resize_handle: hexv("#00BCFF"),
        icon_blue: hexv("#80BEFF"),
        icon_purple: hexv("#A888F2"),
        interaction_ask_surface: hexv("#001D3D"),
        interaction_ask_foreground: hexv("#80BEFF"),
        interaction_ask_fill: rgba(70, 191, 114, 61),
        interaction_confirmation_surface: rgba(70, 191, 114, 41),
        interaction_confirmation_foreground: hexv("#87D9A4"),
        progress_surface: rgba(70, 130, 240, 41),
        progress_surface_foreground: hexv("#8EC5FF"),
        idle_task: hexv("#7B5CE5"),
        idle_task_surface: hexv("#160D38"),
        diff_added: hexv("#46BF72"),
        diff_added_foreground: hexv("#000000"),
        diff_removed: hexv("#FF5C5C"),
        diff_removed_foreground: hexv("#000000"),
        git_modified: hexv("#FF8A30"),
        git_added: hexv("#46BF72"),
        git_deleted: hexv("#FF5C5C"),
        git_renamed: hexv("#4099FF"),
        git_untracked: hexv("#46BF72"),
        git_ignored: rgba(212, 212, 212, 77),
        git_descendant: hexv("#FF8A30"),
        git_none: hexv("#F5F5F5"),
        toast: hexv("#2B2B2B"),
        tooltip: hexv("#2B2B2B"),
        tooltip_foreground: hexv("#F8F8F8"),
        tooltip_tag: hexv("#363636"),
        tooltip_tag_foreground: hexv("#ADADAD"),
        find_highlight: hexv("#542500"),
        find_highlight_active: hexv("#FF8A30"),
        terminal_bg: hexv("#161616"),
        terminal_fg: hexv("#F5F5F5"),
        terminal_cursor: hexv("#F8F8F8"),
        terminal_cursor_accent: hexv("#161616"),
        terminal_selection: rgba(64, 153, 255, 71),
        terminal_selection_inactive: rgba(255, 255, 255, 26),
        terminal_black: hexv("#363636"),
        terminal_red: hexv("#FF5C5C"),
        terminal_green: hexv("#46BF72"),
        terminal_yellow: hexv("#FF8A30"),
        terminal_blue: hexv("#4099FF"),
        terminal_magenta: hexv("#7B5CE5"),
        terminal_cyan: hexv("#42C8C8"),
        terminal_white: hexv("#ADADAD"),
        terminal_bright_black: hexv("#747474"),
        terminal_bright_red: hexv("#FF9999"),
        terminal_bright_green: hexv("#87D9A4"),
        terminal_bright_yellow: hexv("#FFB26B"),
        terminal_bright_blue: hexv("#80BEFF"),
        terminal_bright_magenta: hexv("#A888F2"),
        terminal_bright_cyan: hexv("#8EE5E5"),
        terminal_bright_white: hexv("#F8F8F8"),
        markdown_inline_code: hexv("#363636"),
        tab: hexv("#202020"),
        tab_active: hexv("#161616"),
        tab_border: rgba(255, 255, 255, 26),
        workflow_rule: rgba(255, 255, 255, 17),
        workflow_trace: rgba(255, 255, 255, 89),
        workflow_trace_strong: rgba(255, 255, 255, 153),
        voice_input_surface: hexv("#082F49"),
        voice_input_wave: hexv("#7DD3FC"),
        ui_font_size: 14.0,
        font_size_min: 12.0,
        font_size_max: 20.0,
        text_xl: 18.0,
        text_lg: 16.0,
        text_base: 14.0,
        text_caption: 13.0,
        text_sm: 12.0,
        text_xs: 10.0,
        text_2xs: 9.0,
        text_settings_title: 24.0,
        text_settings_title_lg: 30.0,
        text_mobile_input_safe: 16.0,
        line_height_tight: 1.25,
        line_height_snug: 1.375,
        line_height_normal: 1.5,
        line_height_relaxed: 1.625,
        line_height_loose: 2.0,
        radius_xs: 2.0,
        radius_sm: 4.0,
        radius_md: 6.0,
        radius_lg: 8.0,
        radius_xl: 12.0,
        radius_2xl: 16.0,
        radius_3xl: 24.0,
        radius_full: 9999.0,
        header_height: 48.0,
        chrome_inset_macos: 4.0,
        chrome_inset_linux: 4.0,
        chrome_inset_win: 6.0,
        sidebar_min_width: 264.0,
        sidebar_max_fraction: 0.5,
        sidebar_collapsed_width_linux: 4.0,
        sidebar_collapsed_width_win: 6.0,
        content_max_width: 1152.0,
        draft_max_width: 768.0,
        conversation_inset: 16.0,
        conversation_column_min_width: 360.0,
        user_bubble_max_width: 576.0,
        user_bubble_padding_x: 16.0,
        user_bubble_padding_y: 12.0,
        user_bubble_gap: 8.0,
        user_bubble_radius: 12.0,
        user_bubble_top_right_radius: 12.0,
        user_bubble_squircle_radius: 24.0,
        side_pane_min_width: 240.0,
        side_pane_open_fraction: 0.45,
        side_pane_default_conversation_fraction: 0.52,
        side_pane_tab_bar_height: 48.0,
        preview_header_height: 40.0,
        resize_handle_hot_width: 4.0,
        resize_handle_line_width: 2.0,
        composer_radius: 16.0,
        composer_padding: 12.0,
        composer_gap: 12.0,
        composer_min_height: 40.0,
        composer_max_height: 160.0,
        send_button_size: 28.0,
        send_icon_size: 16.0,
        button_height_xs: 20.0,
        button_height_sm: 24.0,
        button_height_default: 28.0,
        button_height_lg: 32.0,
        icon_size_default: 16.0,
        icon_size_sm: 14.0,
        icon_size_xs: 12.0,
        icon_size_lg: 20.0,
        icon_size_xl: 24.0,
        thinking_max_height: 240.0,
        thinking_padding_left: 14.0,
        row_gap: 20.0,
        tool_detail_padding_top: 8.0,
        permission_radius: 16.0,
        permission_padding: 12.0,
        permission_gap: 12.0,
        permission_wait_badge_height: 20.0,
        terminal_target_fraction: 0.3,
        terminal_min_height: 140.0,
        terminal_max_fraction: 0.5,
        dialog_radius: 16.0,
        spacing_unit: 4.0,
        spacing_tight: 8.0,
        spacing_compact: 12.0,
        spacing_normal: 16.0,
        spacing_loose: 24.0,
    }
}

fn zai_light_tokens() -> ZCodeTokens {
    ZCodeTokens {
        mode: ThemeMode::ZaiLight,
        background: hexv("#F8F8F8"),
        background_alt: rgba(248, 248, 248, 179),
        background_win_alt: hexv("#ECECEE"),
        sidebar: hexv("#F0F0F0"),
        header: hexv("#FFFFFF"),
        panel: hexv("#FFFFFF"),
        card: hexv("#FFFFFF"),
        card_selected: hexv("#FFFFFF"),
        card_border: rgba(13, 13, 13, 26),
        popover: hexv("#FFFFFF"),
        popover_foreground: hexv("#171717"),
        popover_header: hexv("#F8F8F8"),
        popover_border: rgba(13, 13, 13, 26),
        menu: hexv("#FFFFFF"),
        menu_hover: hexv("#F0F0F0"),
        input: hexv("#FFFFFF"),
        input_focused: hexv("#FFFFFF"),
        input_border: rgba(13, 13, 13, 26),
        input_border_hover: rgba(13, 13, 13, 38),
        input_border_focused: rgba(13, 13, 13, 38),
        surface: rgba(13, 13, 13, 8),
        surface_hover: rgba(13, 13, 13, 13),
        hover: rgba(13, 13, 13, 13),
        selected: rgba(13, 13, 13, 13),
        accent: hexv("#EBF4FF"),
        user_message_bubble: rgba(13, 13, 13, 13),
        tag: hexv("#E6E6E6"),
        foreground: hexv("#171717"),
        foreground_subtle: rgba(23, 23, 23, 179),
        foreground_subtlest: rgba(23, 23, 23, 102),
        foreground_inverse: hexv("#FFFFFF"),
        brand: hexv("#000000"),
        primary: hexv("#000000"),
        primary_foreground: hexv("#FFFFFF"),
        secondary: hexv("#E6E6E6"),
        border: rgba(13, 13, 13, 26),
        border_hover: rgba(13, 13, 13, 38),
        border_focus: rgba(13, 13, 13, 38),
        success: hexv("#1E8A3E"),
        success_foreground: hexv("#FFFFFF"),
        success_surface: hexv("#EAF7EE"),
        success_surface_foreground: hexv("#166B32"),
        warning: hexv("#E07B00"),
        warning_foreground: hexv("#FFFFFF"),
        warning_surface: rgba(224, 123, 0, 31),
        warning_surface_foreground: hexv("#914E00"),
        destructive: hexv("#E03131"),
        destructive_foreground: hexv("#FFFFFF"),
        destructive_surface: rgba(224, 49, 49, 26),
        destructive_surface_foreground: hexv("#B42020"),
        resize_handle: hexv("#00A6F4"),
        icon_blue: hexv("#0066DD"),
        icon_purple: hexv("#9E77ED"),
        interaction_ask_surface: hexv("#EBF4FF"),
        interaction_ask_foreground: hexv("#0066DD"),
        interaction_ask_fill: rgba(70, 191, 114, 51),
        interaction_confirmation_surface: hexv("#EAF7EE"),
        interaction_confirmation_foreground: hexv("#166B32"),
        progress_surface: hexv("#EFF6FF"),
        progress_surface_foreground: hexv("#1447E6"),
        idle_task: hexv("#9E77ED"),
        idle_task_surface: hexv("#F5F3FF"),
        diff_added: hexv("#1E8A3E"),
        diff_added_foreground: hexv("#FFFFFF"),
        diff_removed: hexv("#E03131"),
        diff_removed_foreground: hexv("#FFFFFF"),
        git_modified: hexv("#E07B00"),
        git_added: hexv("#1E8A3E"),
        git_deleted: hexv("#E03131"),
        git_renamed: hexv("#0B7FFF"),
        git_untracked: hexv("#1E8A3E"),
        git_ignored: rgba(23, 23, 23, 102),
        git_descendant: hexv("#E07B00"),
        git_none: hexv("#171717"),
        toast: hexv("#FFFFFF"),
        tooltip: hexv("#F0F0F0"),
        tooltip_foreground: hexv("#0D0D0D"),
        tooltip_tag: hexv("#E6E6E6"),
        tooltip_tag_foreground: hexv("#5C5C5C"),
        find_highlight: hexv("#FFF4EB"),
        find_highlight_active: hexv("#FFB26B"),
        terminal_bg: hexv("#F8F8F8"),
        terminal_fg: hexv("#171717"),
        terminal_cursor: hexv("#0D0D0D"),
        terminal_cursor_accent: hexv("#F8F8F8"),
        terminal_selection: rgba(11, 127, 255, 56),
        terminal_selection_inactive: rgba(13, 13, 13, 26),
        terminal_black: hexv("#5C5C5C"),
        terminal_red: hexv("#E03131"),
        terminal_green: hexv("#1E8A3E"),
        terminal_yellow: hexv("#E07B00"),
        terminal_blue: hexv("#0B7FFF"),
        terminal_magenta: hexv("#9E77ED"),
        terminal_cyan: hexv("#0AA7A7"),
        terminal_white: hexv("#ADADAD"),
        terminal_bright_black: hexv("#888888"),
        terminal_bright_red: hexv("#E03131"),
        terminal_bright_green: hexv("#1E8A3E"),
        terminal_bright_yellow: hexv("#E07B00"),
        terminal_bright_blue: hexv("#0066DD"),
        terminal_bright_magenta: hexv("#9E77ED"),
        terminal_bright_cyan: hexv("#0AA7A7"),
        terminal_bright_white: hexv("#0D0D0D"),
        markdown_inline_code: hexv("#E6E6E6"),
        tab: hexv("#F0F0F0"),
        tab_active: hexv("#FFFFFF"),
        tab_border: rgba(13, 13, 13, 26),
        workflow_rule: rgba(13, 13, 13, 14),
        workflow_trace: rgba(13, 13, 13, 77),
        workflow_trace_strong: rgba(13, 13, 13, 140),
        voice_input_surface: hexv("#E0F2FE"),
        voice_input_wave: hexv("#0284C7"),
        ..zai_dark_tokens()
    }
}

/// Build a Rune Kit populated with ZCode's Zai colour palette, type scale and radii.
pub fn build_kit(mode: ThemeMode) -> Kit {
    let t = ZCodeTokens::for_mode(mode);
    let dark = mode.is_dark();
    let mut k = Kit::neutral(dark);

    // Wave 18 motion: fast ease-out hover/press feedback, soft overlay/disclosure springs.
    k.motion = k.motion.hover_motion(
        Curve::tween(0.12, Easing::EASE_OUT),
        Curve::tween(0.10, Easing::EASE_OUT),
    );
    k.motion = k.motion.press_motion(
        Curve::tween(0.06, Easing::EASE_OUT),
        Curve::tween(0.12, Easing::EASE_OUT),
    );
    k.motion.overlay = Spring::new(0.20, 0.0);
    k.motion.disclosure = Spring::new(0.20, 0.0);
    k.popover_escape = true;

    k.c.page = t.background;
    k.c.bg_base = t.header;
    k.c.bg_deep = t.background;
    k.c.layer_01 = t.card;
    k.c.layer_02 = t.header;
    k.c.layer_03 = t.tag;
    k.c.layer_04 = t.menu_hover;
    k.c.bg_inverse = t.foreground_inverse;
    k.c.bg_contrast = t.brand;
    k.c.bg_button_neutral = t.secondary;
    k.c.bg_accent = t.accent;
    k.c.text_base = t.foreground;
    k.c.text_muted = t.foreground_subtle;
    k.c.text_faint = t.foreground_subtlest;
    k.c.text_inverse = t.foreground_inverse;
    k.c.text_contrast = t.primary_foreground;
    k.c.text_accent = t.interaction_ask_foreground;
    k.c.icon_base = t.foreground;
    k.c.icon_muted = t.foreground_subtle;
    k.c.icon_faint = t.foreground_subtlest;
    k.c.icon_inverse = t.foreground_inverse;
    k.c.icon_contrast = t.primary_foreground;
    k.c.icon_accent = t.interaction_ask_foreground;
    k.c.border_muted = t.border;
    k.c.border_base = t.border;
    k.c.border_strong = t.border_hover;
    k.c.border_focus = t.border_focus;
    k.c.hover = t.hover;
    k.c.pressed = t.selected;
    k.c.scrim = Color::BLACK.alpha(0.5);
    k.c.success.fg = t.success;
    k.c.success.bg = t.success_surface;
    k.c.success.border = t.success;
    k.c.success.icon = t.success;
    k.c.warning.fg = t.warning;
    k.c.warning.bg = t.warning_surface;
    k.c.warning.border = t.warning;
    k.c.warning.icon = t.warning;
    k.c.danger.fg = t.destructive;
    k.c.danger.bg = t.destructive_surface;
    k.c.danger.border = t.destructive;
    k.c.danger.icon = t.destructive;
    k.c.info.fg = t.interaction_ask_foreground;
    k.c.info.bg = t.interaction_ask_surface;
    k.c.info.border = t.interaction_ask_foreground;
    k.c.info.icon = t.interaction_ask_foreground;

    k.radius = Radius {
        xs: t.radius_xs,
        sm: t.radius_sm,
        md: t.radius_md,
        lg: t.radius_lg,
        xl: t.radius_xl,
    };

    let ui = TextStyle::new(t.text_base, 400.0).lh(20.0);
    let small = TextStyle::new(t.text_sm, 400.0).lh(16.0);
    let body_size = t.text_lg;
    let body_lh = body_size * t.line_height_normal;
    let ts = t.text_caption;
    let ts_lh = ts * t.line_height_normal;
    k.ty = Type {
        ui,
        ui_medium: TextStyle {
            weight: 500.0,
            ..ui
        },
        ui_compact: ui.lh(18.0),
        small,
        small_medium: TextStyle {
            weight: 500.0,
            ..small
        },
        body: TextStyle::new(body_size, 400.0).lh(body_lh),
        body_medium: TextStyle::new(body_size, 500.0).lh(body_lh),
        text_small: TextStyle::new(ts, 400.0).lh(ts_lh),
        text_small_medium: TextStyle::new(ts, 500.0).lh(ts_lh),
        text_xsmall: TextStyle::new(t.text_sm, 400.0).lh(16.0),
        text_xsmall_medium: TextStyle::new(t.text_sm, 500.0).lh(16.0),
        mono: TextStyle::new(ts, 400.0).mono().lh(20.0),
    };
    k
}

/// A `KitTheme` fixed to one concrete Zai appearance (ZCode's app-level theme setting).
pub fn build_kit_theme(mode: ThemeMode) -> KitTheme {
    KitTheme::fixed(build_kit(mode))
}

/// A `KitTheme` that follows Rune's `KitEnv::dark` (useful for previews/tests).
pub fn kit_theme_auto() -> KitTheme {
    KitTheme::new(|env| {
        build_kit(if env.dark {
            ThemeMode::ZaiDark
        } else {
            ThemeMode::ZaiLight
        })
    })
}

/// Alias for `kit_theme_auto`.
pub fn zcode_kit_theme() -> KitTheme {
    kit_theme_auto()
}

/// Build a Rune Kit for an explicit `KitEnv` dark flag.
pub fn zcode_kit(dark: bool) -> Kit {
    build_kit(if dark {
        ThemeMode::ZaiDark
    } else {
        ThemeMode::ZaiLight
    })
}

/// Convenience: the ZCode token table for a theme.
pub fn tokens(mode: ThemeMode) -> ZCodeTokens {
    tokens_for_mode(mode)
}

/// Parse a hex colour string (#rgb/#rrggbb/#rrggbbaa) using Rune's colour space.
pub fn hex_color(s: &str) -> Color {
    hexv(s)
}

/// Compose an 8-bit straight-alpha sRGB colour.
pub fn rgba_color(r: u8, g: u8, b: u8, a: u8) -> Color {
    rgba(r, g, b, a)
}
