//! First-run WelcomeScreen auth gate (ZCode 4.2.1 parity).
//!
//! Full-window atmospheric backdrop with a centered rounded-16 card: Z logo,
//! browser OAuth (waiting / cancel / copy link), inline API key provider form
//! with a write-only secure input, region toggle and terms/privacy/copyright
//! footer. Shown by `ui::root_view` only when `AppState::should_show_welcome_gate`
//! returns true (never demo/scene/authenticated).

use std::time::Duration;

use rune::{Align, Color, Cursor, Cx, El, Icon, Key, KeyEvent, TextStyle, Tx, col, el, row, text};
use rune_kit::{Kit, Loader, TextInput};
use serde_json::{Value, json};

use crate::i18n::Locale;
use crate::icons;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

const TERMS_URL: &str = "https://zcode.z.ai/terms";
const PRIVACY_URL: &str = "https://zcode.z.ai/privacy";
const OAUTH_PENDING_KEY: &str = "welcomeOauthPending";
const OAUTH_URL_KEY: &str = "welcomeOauthUrl";
const PROVIDER_MENU_KEY: &str = "welcomeProviderMenuOpen";
const COPY_LINK_KEY: &str = "welcome-oauth-copy";

const Z_LOGO_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 436 360" fill="none"><path d="M416.94 21L165.546 340H19L55.5693 293.581L138.137 190.103L138.141 190.098L233.312 68.0605L233.313 68.0615L270.394 21H416.94ZM282.514 293.771H390.497L354.052 339.998H207.856L220.612 323.807C235.554 304.84 258.368 293.771 282.514 293.771ZM227.134 21L220.756 29.0889C201.752 53.1885 172.752 67.252 142.061 67.252H43.9502L80.3965 21H227.134Z" stroke="currentColor" stroke-width="14" stroke-linejoin="round" fill="none"/></svg>"#;
static Z_LOGO: Icon = Icon::svg("welcome-zcode-logo", Z_LOGO_SVG);

fn loc(s: &AppState, zh: &str, en: &str) -> String {
    if matches!(s.locale, Locale::EnUs) {
        en.to_string()
    } else {
        zh.to_string()
    }
}

fn hx(value: &str) -> Color {
    rune::hex(value).unwrap_or(Color::BLACK)
}

fn solid_button(
    key: &str,
    label: String,
    width: Option<f32>,
    height: f32,
    enabled: bool,
    loading: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    k: &Kit,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut button = row()
        .key(key.to_string())
        .h(height)
        .radius(8.0)
        .fill(t.primary)
        .items_center()
        .justify_center()
        .gap(8.0);
    button = match width {
        Some(w) => button.w(w),
        None => button.w_full(),
    };
    if enabled {
        button = button
            .hover_fill(t.primary.alpha(0.9))
            .press_fill(t.primary.alpha(0.82))
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(label.clone())
            .transition(rune::Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx));
    } else {
        button = button.disabled(true).opacity(0.5);
    }
    if loading {
        button = button.child(
            Loader::new()
                .size(16.0)
                .color(t.primary_foreground)
                .period(1.0)
                .essential(true)
                .build(k),
        );
    }
    button.child(text(label).font(ty.base_medium).color(t.primary_foreground))
}

fn outline_button(
    key: &str,
    label: String,
    width: Option<f32>,
    height: f32,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut button = row()
        .key(key.to_string())
        .h(height)
        .radius(8.0)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .items_center()
        .justify_center()
        .gap(8.0);
    button = match width {
        Some(w) => button.w(w),
        None => button.w_full(),
    };
    if enabled {
        button = button
            .hover_fill(t.hover)
            .hover_border(t.border_hover)
            .press_fill(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(label.clone())
            .transition(rune::Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx));
    } else {
        button = button.disabled(true).opacity(0.5);
    }
    button.child(text(label).font(ty.base_medium).color(t.foreground))
}

fn chrome_icon_button(
    key: &str,
    icon: &'static Icon,
    label: String,
    destructive: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let glyph = rune::icon(icon, 16.0)
        .color(t.foreground)
        .group_color(if destructive {
            t.destructive_foreground
        } else {
            t.foreground
        })
        .a11y_hidden();
    el().key(key.to_string())
        .size(28.0, 28.0)
        .radius(6.0)
        .center()
        .focusable(true)
        .role("button")
        .label(label.clone())
        .help(label)
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 1.0, t.border_focus)
        .hover_group_pointer()
        .hover_fill(if destructive { t.destructive } else { t.hover })
        .press_fill(if destructive {
            t.destructive
        } else {
            t.selected
        })
        .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
        .child(glyph)
}

fn window_controls(cx: &Cx<AppState>, s: &AppState, t: &ZCodeTokens) -> El {
    let close_label = s.tr("common.close");
    let maximize_label = if cx.is_maximized() {
        loc(s, "还原", "Restore")
    } else {
        loc(s, "最大化", "Maximize")
    };
    row()
        .key("welcome-window-controls")
        .items_center()
        .gap(2.0)
        .shrink_by(0.0)
        .child(chrome_icon_button(
            "welcome-window-minimize",
            &icons::MINUS,
            loc(s, "最小化", "Minimize"),
            false,
            |_s, tx| {
                tx.animated();
                tx.minimize();
            },
            t,
        ))
        .child(chrome_icon_button(
            "welcome-window-maximize",
            if cx.is_maximized() {
                &icons::WINDOW_RESTORE
            } else {
                &icons::WINDOW_MAXIMIZE
            },
            maximize_label,
            false,
            |_s, tx| {
                tx.animated();
                tx.toggle_maximized();
            },
            t,
        ))
        .child(chrome_icon_button(
            "welcome-window-close",
            &icons::X,
            close_label,
            true,
            |_s, tx| tx.close_window(),
            t,
        ))
}

fn backdrop(cx: &Cx<AppState>, t: &ZCodeTokens) -> El {
    let window_w = cx.window_width().max(320.0);
    let window_h = cx.window_height().max(320.0);
    let (stops, primary, secondary) = if t.mode.is_dark() {
        (
            vec![
                (0.0_f32, hx("#161616")),
                (0.42_f32, hx("#202020")),
                (1.0_f32, hx("#001D3D")),
            ],
            (hx("#4099FF").alpha(0.22), 672.0_f32, -0.12_f32, 0.18_f32),
            (hx("#80BEFF").alpha(0.16), 576.0_f32, 1.18_f32, 1.14_f32),
        )
    } else {
        (
            vec![
                (0.0_f32, hx("#FFFFFF")),
                (0.42_f32, hx("#F8F8F8")),
                (1.0_f32, hx("#EBF4FF")),
            ],
            (hx("#80BEFF").alpha(0.45), 672.0_f32, -0.12_f32, 0.18_f32),
            (hx("#EBF4FF").alpha(0.80), 576.0_f32, 1.18_f32, 1.14_f32),
        )
    };
    let primary_left = window_w * primary.2;
    let primary_top = window_h * primary.3;
    let secondary_size = secondary.1;
    let secondary_left = window_w * secondary.2 - secondary_size * 0.5;
    let secondary_top = window_h * secondary.3 - secondary_size * 0.5;
    el().key("welcome-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .w_full()
        .h_full()
        .fill(stops[0].1)
        .linear_gradient(std::f32::consts::PI, stops)
        .child(
            el().key("welcome-backdrop-glow-primary")
                .pin(Some(primary_left), Some(primary_top), None, None)
                .size(primary.1, primary.1)
                .radius(primary.1 * 0.5)
                .fill(Color::TRANSPARENT)
                .radial_gradient(
                    [0.5, 0.5],
                    primary.1 * 0.5,
                    [(0.0_f32, primary.0), (1.0_f32, Color::TRANSPARENT)],
                )
                .inert()
                .a11y_hidden(),
        )
        .child(
            el().key("welcome-backdrop-glow-secondary")
                .pin(Some(secondary_left), Some(secondary_top), None, None)
                .size(secondary_size, secondary_size)
                .radius(secondary_size * 0.5)
                .fill(Color::TRANSPARENT)
                .radial_gradient(
                    [0.5, 0.5],
                    secondary_size * 0.5,
                    [(0.0_f32, secondary.0), (1.0_f32, Color::TRANSPARENT)],
                )
                .inert()
                .a11y_hidden(),
        )
        .inert()
        .a11y_hidden()
}

fn logo_el() -> El {
    row()
        .key("welcome-logo")
        .size(48.0, 48.0)
        .shrink_by(0.0)
        .center()
        .radius(12.0)
        .fill(hx("#000000"))
        .gradient(hx("#000000"), hx("#151718"))
        .border(1.0, Color::WHITE.alpha(0.1))
        .shadow(8.0, 20.0, Color::BLACK.alpha(0.35))
        .child(icons::icon_el(&Z_LOGO, 28.0, Color::WHITE))
}

fn oauth_waiting_view(s: &AppState, oauth_url: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let waiting = row()
        .key("welcome-oauth-waiting")
        .w_full()
        .h(44.0)
        .radius(8.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .items_center()
        .justify_center()
        .gap(8.0)
        .child(
            Loader::new()
                .size(16.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k),
        )
        .child(
            text(loc(
                s,
                "等待浏览器完成认证...",
                "Waiting for browser authentication...",
            ))
            .font(ty.base)
            .color(t.foreground_subtle),
        );
    let cancel = outline_button(
        "welcome-oauth-cancel",
        loc(s, "取消", "Cancel"),
        None,
        40.0,
        true,
        |s, tx| {
            s.m3.data
                .insert(OAUTH_PENDING_KEY.to_string(), json!(false));
            s.auth_pending = None;
            tx.instant();
        },
        t,
    )
    .mt(10.0);
    let copied = s.is_copied(COPY_LINK_KEY);
    let copy_control = if oauth_url.is_empty() {
        row().key("welcome-oauth-copy-placeholder").h(28.0)
    } else {
        let url = oauth_url.to_string();
        row()
            .key("welcome-oauth-copy-row")
            .h(28.0)
            .items_center()
            .justify_center()
            .gap(4.0)
            .child(
                text(loc(s, "浏览器没打开？", "Browser didn't open?"))
                    .font(ty.sm)
                    .color(t.foreground_subtle),
            )
            .child(
                row()
                    .key("welcome-oauth-copy")
                    .h(24.0)
                    .px(4.0)
                    .radius(4.0)
                    .items_center()
                    .justify_center()
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(2.0, 1.0, t.border_focus)
                    .role("button")
                    .label(loc(s, "复制登录链接", "Copy login link"))
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        tx.copy(url.clone());
                        s.mark_copied(COPY_LINK_KEY);
                        tx.wake_after(Duration::from_secs(2));
                        tx.instant();
                    })
                    .child(
                        text(if copied {
                            loc(s, "已复制", "Copied")
                        } else {
                            loc(s, "复制登录链接", "Copy login link")
                        })
                        .font(ty.sm_medium)
                        .color(if copied { t.success } else { t.brand }),
                    ),
            )
    };
    col()
        .key("welcome-oauth-waiting-stack")
        .w_full()
        .child(waiting)
        .child(cancel)
        .child(copy_control.mt(16.0))
}

fn provider_option_row(
    key: &str,
    value: &'static str,
    label: &'static str,
    selected: bool,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut item = row()
        .key(key.to_string())
        .w_full()
        .h(34.0)
        .px(8.0)
        .radius(6.0)
        .items_center()
        .gap(8.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .fill(Color::TRANSPARENT)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.welcome_api_provider = value.to_string();
            s.m3.data
                .insert(PROVIDER_MENU_KEY.to_string(), json!(false));
            tx.instant();
        })
        .child(
            row()
                .size(20.0, 20.0)
                .radius(6.0)
                .center()
                .fill(t.surface)
                .child(
                    text(if value == "zai" { "Z" } else { "B" }.to_string())
                        .font(ty.xs_medium)
                        .color(t.foreground_subtle),
                ),
        )
        .child(
            text(label.to_string())
                .font(ty.base)
                .color(t.foreground)
                .grow(1.0),
        )
        .child(
            icons::icon_el(&icons::CHECK, 14.0, t.foreground).opacity(if selected {
                1.0
            } else {
                0.0
            }),
        );
    if selected {
        item = item.fill(t.surface);
    }
    item
}

fn submit_api_key(s: &mut AppState, tx: &mut Tx) {
    let key = s.welcome_api_key.text.trim().to_string();
    if key.is_empty() || s.m3_is_loading("providers.saveCustom") {
        return;
    }
    let zai = s.welcome_api_provider == "zai";
    let label = if zai {
        "Z.ai Coding Plan"
    } else {
        "BigModel Coding Plan"
    };
    let base_url = if zai {
        "https://api.z.ai/api/anthropic"
    } else {
        "https://open.bigmodel.cn/api/anthropic"
    };
    s.m3.data
        .insert(PROVIDER_MENU_KEY.to_string(), json!(false));
    s.m3_rpc(
        "providers.saveCustom",
        json!({
            "label": label,
            "baseUrl": base_url,
            "apiFormat": "anthropic-messages",
            "apiKey": key,
            "enabled": true,
            "models": ["glm-4.7"],
        }),
    );
    tx.instant();
}

fn api_key_form(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let zai = s.welcome_api_provider == "zai";
    let provider_label = if zai { "Z.ai" } else { "BigModel" };
    let menu_open =
        s.m3.data
            .get(PROVIDER_MENU_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let saving = s.m3_is_loading("providers.saveCustom");
    let key_empty = s.welcome_api_key.text.trim().is_empty();

    let trigger = row()
        .key("welcome-api-provider-select")
        .w_full()
        .h(40.0)
        .px(12.0)
        .radius(8.0)
        .fill(t.input)
        .border(1.0, t.input_border)
        .items_center()
        .justify_between()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(loc(s, "API key 提供方", "API key provider"))
        .hover_border(t.input_border_hover)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let open =
                s.m3.data
                    .get(PROVIDER_MENU_KEY)
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            s.m3.data
                .insert(PROVIDER_MENU_KEY.to_string(), json!(!open));
            tx.instant();
        })
        .child(
            row()
                .items_center()
                .gap(8.0)
                .child(
                    row()
                        .size(20.0, 20.0)
                        .radius(6.0)
                        .center()
                        .fill(t.surface)
                        .child(
                            text(if zai { "Z" } else { "B" }.to_string())
                                .font(ty.xs_medium)
                                .color(t.foreground_subtle),
                        ),
                )
                .child(
                    text(provider_label.to_string())
                        .font(ty.base)
                        .color(t.foreground),
                ),
        )
        .child(icons::icon_el(&icons::CHEVRON_DOWN, 16.0, t.foreground_subtle).a11y_hidden());

    let mut selector = col()
        .key("welcome-api-provider")
        .w_full()
        .gap(6.0)
        .child(trigger);
    if menu_open {
        selector = selector.child(
            col()
                .key("welcome-api-provider-menu")
                .w_full()
                .padding(4.0)
                .gap(2.0)
                .radius(8.0)
                .fill(t.popover)
                .border(1.0, t.popover_border)
                .shadow(6.0, 16.0, Color::BLACK.alpha(0.25))
                .child(provider_option_row(
                    "welcome-api-provider-bigmodel",
                    "bigmodel",
                    "BigModel",
                    !zai,
                    t,
                ))
                .child(provider_option_row(
                    "welcome-api-provider-zai",
                    "zai",
                    "Z.ai",
                    zai,
                    t,
                )),
        );
    }

    let placeholder = loc(s, "输入 API key", "Enter API key");
    let input = TextInput::new(&s.welcome_api_key)
        .plain()
        .secure()
        .disabled(saving)
        .width(None)
        .height(40.0)
        .placeholder(placeholder.clone())
        .label(placeholder)
        .text_style(ty.base)
        .on_edit(|s: &mut AppState| &mut s.welcome_api_key)
        .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Enter && !s.welcome_api_key.text.trim().is_empty() {
                submit_api_key(s, tx);
                return true;
            }
            false
        })
        .build(k)
        .key("welcome-api-key-input");

    let mut stack = col()
        .key("welcome-api-key-form")
        .w_full()
        .gap(0.0)
        .child(
            text("API Key".to_string())
                .font(ty.base_medium)
                .color(t.foreground)
                .w_full(),
        )
        .child(selector.mt(8.0))
        .child(input.mt(8.0));

    if let Some(err) = s.m3_error("providers").filter(|_| !saving) {
        let message = format!(
            "{}{}",
            loc(s, "保存 API key 失败：", "Failed to save API key: "),
            err
        );
        stack = stack.child(
            row()
                .key("welcome-api-key-error")
                .w_full()
                .mt(10.0)
                .padding(10.0)
                .radius(8.0)
                .gap(8.0)
                .items_start()
                .fill(t.destructive_surface)
                .border(1.0, t.destructive.alpha(0.35))
                .child(icons::icon_el(&icons::INFO, 14.0, t.destructive).shrink_by(0.0))
                .child(
                    text(message)
                        .font(ty.sm)
                        .color(t.destructive_surface_foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }

    let enabled = !key_empty && !saving;
    let continue_btn = solid_button(
        "welcome-api-key-continue",
        loc(s, "继续", "Continue"),
        Some(200.0),
        40.0,
        enabled,
        saving,
        |s, tx| submit_api_key(s, tx),
        k,
        t,
    );
    let cancel_btn = outline_button(
        "welcome-api-key-cancel",
        loc(s, "取消", "Cancel"),
        Some(200.0),
        40.0,
        !saving,
        |s, tx| {
            s.welcome_api_key_mode = false;
            s.welcome_api_key.clear();
            s.m3.data
                .insert(PROVIDER_MENU_KEY.to_string(), json!(false));
            tx.instant();
        },
        t,
    );
    let skip_label = loc(s, "暂时跳过", "Skip for now");
    let skip_btn = row()
        .key("welcome-api-key-skip")
        .h(28.0)
        .px(8.0)
        .radius(6.0)
        .items_center()
        .justify_center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(skip_label.clone())
        .hover_fill(t.hover)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.skip_welcome_gate();
            tx.instant();
        })
        .child(text(skip_label).font(ty.base).color(t.foreground_subtle));
    stack.child(
        col()
            .key("welcome-api-key-actions")
            .w_full()
            .items_center()
            .gap(8.0)
            .mt(16.0)
            .child(continue_btn)
            .child(cancel_btn)
            .child(skip_btn.mt(2.0)),
    )
}

fn providers_idle_view(
    s: &AppState,
    region: &str,
    on_oauth: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let browser_label = loc(s, "浏览器授权登录", "Sign in with browser");
    let browser_btn = solid_button(
        "welcome-oauth-login",
        browser_label,
        None,
        44.0,
        true,
        false,
        on_oauth,
        k,
        t,
    );
    let api_btn = outline_button(
        "welcome-use-api-key",
        loc(s, "使用 API key", "Use API key"),
        None,
        40.0,
        true,
        |s, tx| {
            s.welcome_api_key_mode = true;
            s.m3.data
                .insert(PROVIDER_MENU_KEY.to_string(), json!(false));
            tx.instant();
        },
        t,
    )
    .mt(10.0);
    let region_label = if region == "global" {
        loc(s, "切换至国内", "Switch to Domestic")
    } else {
        "Switch to Global".to_string()
    };
    let region_btn = row()
        .key("welcome-region-switch")
        .h(28.0)
        .px(8.0)
        .radius(6.0)
        .items_center()
        .justify_center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(region_label.clone())
        .hover_fill(t.hover)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let next = if s.welcome_region == "global" {
                "cn"
            } else {
                "global"
            };
            s.welcome_region = next.to_string();
            tx.instant();
        })
        .child(text(region_label).font(ty.sm).color(t.foreground_subtle));
    col()
        .key("welcome-providers-panel")
        .w_full()
        .items_center()
        .child(browser_btn)
        .child(api_btn)
        .child(
            row()
                .key("welcome-region-row")
                .mt(16.0)
                .h(28.0)
                .items_center()
                .child(region_btn),
        )
}

fn footer_link(key: &str, label: String, url: &'static str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let accessible = label.clone();
    row()
        .key(key.to_string())
        .h(18.0)
        .px(2.0)
        .radius(3.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.foreground_subtle.alpha(0.55))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(accessible)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_url(url);
            tx.instant();
        })
        .child(text(label).font(ty.xs).color(t.foreground_subtle))
}

fn footer(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let terms_row = row()
        .key("welcome-terms-row")
        .w_full()
        .items_center()
        .justify_center()
        .flex_wrap()
        .gap(4.0)
        .child(
            text(loc(s, "登录即表示同意", "By signing in, you agree to our"))
                .font(ty.xs)
                .color(t.foreground_subtle),
        )
        .child(footer_link(
            "welcome-terms-link",
            loc(s, "用户协议", "Terms of Service"),
            TERMS_URL,
            t,
        ))
        .child(
            text(loc(s, "和", "and"))
                .font(ty.xs)
                .color(t.foreground_subtle),
        )
        .child(footer_link(
            "welcome-privacy-link",
            loc(s, "隐私政策", "Privacy Policy"),
            PRIVACY_URL,
            t,
        ));
    let copyright = loc(
        s,
        "非官方开源客户端（基于 Rune），与智谱 / Z.AI 无关联",
        "Unofficial open-source client built with Rune · Not affiliated with Z.AI",
    );
    col()
        .key("welcome-footer")
        .w_full()
        .items_center()
        .gap(8.0)
        .child(terms_row)
        .child(
            text(copyright)
                .font(ty.xs)
                .color(t.foreground_subtle)
                .align(Align::Center),
        )
}

/// First-run auth gate view. Mounted full-window inside `rune_kit::root`.
pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let region = if s.welcome_region == "global" {
        "global"
    } else {
        "cn"
    };
    let oauth_pending = !s.welcome_api_key_mode
        && s.m3
            .data
            .get(OAUTH_PENDING_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let oauth_url =
        s.m3.data
            .get(OAUTH_URL_KEY)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

    let header = col()
        .key("welcome-header")
        .w_full()
        .items_center()
        .gap(16.0)
        .child(logo_el())
        .child(
            col()
                .key("welcome-heading")
                .w_full()
                .items_center()
                .gap(4.0)
                .child(
                    text(loc(s, "欢迎来到 ZCode", "Welcome to ZCode"))
                        .font(ty.xl)
                        .color(t.foreground)
                        .w_full()
                        .align(Align::Center)
                        .wrap(),
                )
                .child(
                    text(loc(
                        s,
                        "登录 Z.AI，开始使用 ZCode",
                        "Log in to Z.AI to start using ZCode",
                    ))
                    .font(TextStyle::new(t.text_base, 400.0).lh(t.text_base * 1.625))
                    .color(t.foreground_subtle)
                    .w_full()
                    .align(Align::Center)
                    .wrap(),
                ),
        );

    let mut panel = col()
        .key("welcome-card-panel")
        .w_full()
        .min_h(144.0)
        .items_center();
    if oauth_pending {
        panel = panel.child(oauth_waiting_view(s, &oauth_url, t, k));
    } else if s.welcome_api_key_mode {
        panel = panel.child(api_key_form(s, t, k));
    } else {
        let provider = if region == "global" { "zai" } else { "zai_cn" };
        panel = panel.child(providers_idle_view(
            s,
            region,
            move |s: &mut AppState, tx: &mut Tx| {
                s.welcome_api_key_mode = false;
                s.m3
                    .data
                    .insert(PROVIDER_MENU_KEY.to_string(), json!(false));
                s.m3
                    .data
                    .insert(OAUTH_PENDING_KEY.to_string(), json!(true));
                let url = format!(
                    "https://zcode.z.ai/app/oauth/login?redirect=zcode%3A%2F%2Foauth%2Fcallback&provider={}",
                    if provider == "zai" { "zai" } else { "zai_cn" }
                );
                s.m3.data.insert(OAUTH_URL_KEY.to_string(), json!(url));
                let _ = s.request_auth_start_oauth(Some(provider));
                tx.instant();
            },
            t,
            k,
        ));
    }

    let card = col()
        .key("welcome-card")
        .w(384.0)
        .max_w_frac(0.94)
        .shrink_by(0.0)
        .gap(28.0)
        .padding(40.0)
        .radius(16.0)
        .fill(t.background)
        .shadow(8.0, 24.0, Color::BLACK.alpha(0.26))
        .child(header)
        .child(panel);

    let mut drag_bar = row()
        .key("welcome-drag-strip")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .w_full()
        .h(48.0)
        .px(8.0)
        .items_center()
        .justify_end()
        .window_drag();
    if !cfg!(target_os = "macos") {
        drag_bar = drag_bar.child(window_controls(cx, s, t));
    }

    let main = col()
        .key("welcome-main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(56.0)
        .pb(24.0)
        .items_center()
        .child(
            col()
                .key("welcome-center")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .items_center()
                .justify_center()
                .py(8.0)
                .child(card),
        )
        .child(footer(s, t));

    el().key("welcome-screen")
        .w_full()
        .h_full()
        .fill(t.background)
        .clip_soft(0.0)
        .child(backdrop(cx, t))
        .child(main)
        .child(drag_bar)
}
