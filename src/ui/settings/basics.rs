//! Basics settings sections (General, Appearance, Browser,
//! Computer Use, Remote Devices, Shortcuts, Workspace File Search).

use super::*;
use crate::icons;
use crate::m3_state::*;
use crate::state::*;
use crate::theme::ZCodeTokens;
use rune::{
    Color, Cursor, El, FileDialogOptions, FileDialogResult, Key, KeyEvent, ScrollFade, ScrollSpec,
    TextStyle, Tx, col, row, text,
};
use rune_kit::{Kit, TextArea, TextInput};
use serde_json::{Value, json};

pub fn view(section: SettingsSection, s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    match section {
        SettingsSection::General => general_view(s, t, k),
        SettingsSection::Appearance => appearance_view(s, t, k),
        SettingsSection::ModelProvider => super::model_provider::view(s, t, k),
        SettingsSection::Browser => browser_view(s, t, k),
        SettingsSection::ComputerUse => computer_use_view(s, t, k),
        SettingsSection::RemoteDevices => remote_devices_view(s, t, k),
        SettingsSection::Shortcuts => shortcuts_view(s, t, k),
        SettingsSection::WorkspaceFileSearch => workspace_file_search_view(s, t, k),
        _ => col().key("settings-basics-empty").w_full(),
    }
}

// ── Local helpers ───────────────────────────────────────────────────────────

fn first_data<'a>(s: &'a AppState, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| s.m3_get(key))
}

fn loading_any(s: &AppState, keys: &[&str]) -> bool {
    keys.iter().any(|key| s.m3_is_loading(key))
}

fn error_any(s: &AppState, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| s.m3_error(key).map(str::to_owned))
}

fn val_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn val_bool(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn patch_official(s: &mut AppState, tx: &mut Tx, patch: Value) {
    tx.instant();
    if let (Some(existing), Some(updates)) =
        (s.official_settings.as_object_mut(), patch.as_object())
    {
        for (key, value) in updates {
            existing.insert(key.clone(), value.clone());
        }
    }
    s.patch_shared_settings(patch);
}

fn local_bool(s: &AppState, key: &str, default: bool) -> bool {
    s.m3_get(key)
        .and_then(Value::as_bool)
        .or_else(|| s.official_settings.get(key).and_then(Value::as_bool))
        .unwrap_or(default)
}

fn set_local_pref(s: &mut AppState, tx: &mut Tx, key: &str, value: Value) {
    tx.instant();
    s.m3.data.insert(key.to_string(), value);
}

fn status_tone(status: &str) -> BadgeTone {
    let lower = status.trim().to_ascii_lowercase();
    if lower.is_empty() {
        BadgeTone::Neutral
    } else if lower.contains("connect")
        || lower.contains("online")
        || lower.contains("ready")
        || lower.contains("running")
        || lower.contains("active")
        || lower.contains("grant")
        || lower.contains("ok")
        || lower == "true"
    {
        BadgeTone::Success
    } else if lower.contains("error")
        || lower.contains("fail")
        || lower.contains("denied")
        || lower.contains("offline")
        || lower.contains("disconnect")
        || lower == "false"
    {
        BadgeTone::Danger
    } else if lower.contains("pending")
        || lower.contains("wait")
        || lower.contains("stale")
        || lower.contains("warn")
        || lower.contains("unknown")
    {
        BadgeTone::Warning
    } else {
        BadgeTone::Neutral
    }
}

fn input_frame(child: El, t: &ZCodeTokens) -> El {
    row()
        .w_full()
        .h(36.0)
        .items_center()
        .px(10.0)
        .radius(8.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(child)
}

fn kv_line(label: &str, value: &str, mono: bool, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .w_full()
        .items_start()
        .gap(12.0)
        .child(
            text(label.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w(112.0),
        )
        .child(
            text(value.to_string())
                .font(if mono { ty.mono_sm } else { ty.sm })
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap_anywhere(),
        )
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KiB", bytes / 1024)
    }
}

// ── General ─────────────────────────────────────────────────────────────────

fn normalize_no_proxy(raw: &str) -> String {
    raw.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

fn general_terminal_font_dirty(s: &AppState) -> bool {
    s.m3.terminal_font.text.trim() != s.official_str("terminalFontFamily")
}

fn general_proxy_url_dirty(s: &AppState) -> bool {
    s.m3.proxy_url.text.trim() != s.official_str("httpProxy")
}

fn general_no_proxy_dirty(s: &AppState) -> bool {
    normalize_no_proxy(&s.m3.proxy_no_proxy.text) != s.official_str("httpProxyNoProxy")
}

fn general_ca_cert_dirty(s: &AppState) -> bool {
    s.m3.proxy_ca_cert.text.trim() != s.official_str("httpProxyCaCertPath")
}

fn refresh_general_dirty(s: &mut AppState) {
    let dirty = general_terminal_font_dirty(s)
        || general_proxy_url_dirty(s)
        || general_no_proxy_dirty(s)
        || general_ca_cert_dirty(s);
    s.m3.general_dirty = dirty;
    if !dirty {
        s.m3.general_synced = true;
    }
}

fn save_terminal_font(s: &mut AppState, tx: &mut Tx) {
    if !general_terminal_font_dirty(s) {
        return;
    }
    let value = s.m3.terminal_font.text.trim().to_string();
    patch_official(s, tx, json!({ "terminalFontFamily": value }));
    refresh_general_dirty(s);
}

fn save_http_proxy(s: &mut AppState, tx: &mut Tx) {
    if !general_proxy_url_dirty(s) {
        return;
    }
    let value = s.m3.proxy_url.text.trim().to_string();
    patch_official(s, tx, json!({ "httpProxy": value }));
    refresh_general_dirty(s);
}

fn save_no_proxy(s: &mut AppState, tx: &mut Tx) {
    if !general_no_proxy_dirty(s) {
        return;
    }
    let value = normalize_no_proxy(&s.m3.proxy_no_proxy.text);
    patch_official(s, tx, json!({ "httpProxyNoProxy": value }));
    refresh_general_dirty(s);
}

fn save_ca_cert(s: &mut AppState, tx: &mut Tx) {
    if !general_ca_cert_dirty(s) {
        return;
    }
    let value = s.m3.proxy_ca_cert.text.trim().to_string();
    patch_official(s, tx, json!({ "httpProxyCaCertPath": value }));
    refresh_general_dirty(s);
}

fn normalize_locale_choice(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("system") {
        return Some("system");
    }
    let language = trimmed.split(['-', '_']).next().unwrap_or("");
    if language.eq_ignore_ascii_case("en") {
        return Some("en-US");
    }
    if language.eq_ignore_ascii_case("zh") {
        return Some("zh-CN");
    }
    None
}

fn general_locale_preference(s: &AppState) -> String {
    // 通过 --zcode-locale 启动时，下拉显示必须跟随 CLI 覆盖值，不能被持久化的系统/其他偏好盖住。
    if let Some(cli) = s.locale_cli_override.as_deref() {
        if let Some(value) = normalize_locale_choice(cli) {
            return value.to_string();
        }
    }
    if s.locale_preference_is_system() {
        return "system".to_string();
    }
    if let Some(preference) = s
        .official_settings
        .get("localePreference")
        .and_then(Value::as_str)
    {
        let trimmed = preference.trim();
        if trimmed.eq_ignore_ascii_case("zh-CN") {
            return "zh-CN".to_string();
        }
        if trimmed.eq_ignore_ascii_case("en-US") {
            return "en-US".to_string();
        }
    }
    if let Some(preference) = s.m3.data.get("localePreference").and_then(Value::as_str) {
        let trimmed = preference.trim();
        if trimmed.eq_ignore_ascii_case("zh-CN") {
            return "zh-CN".to_string();
        }
        if trimmed.eq_ignore_ascii_case("en-US") {
            return "en-US".to_string();
        }
    }
    s.locale.tag().to_string()
}

fn general_apply_locale(s: &mut AppState, tx: &mut Tx, value: &'static str) {
    let preference = match value {
        "en-US" => "en-US",
        "zh-CN" => "zh-CN",
        _ => "system",
    };
    s.set_locale_preference(preference);
    let tag = s.locale.tag();
    if let Some(object) = s.official_settings.as_object_mut() {
        object.insert("locale".to_string(), json!(tag));
        object.insert("localePreference".to_string(), json!(preference));
    }
    let _ = s.save_settings();
    tx.instant();
}

fn general_interface_mode(s: &AppState) -> String {
    if s.interface_mode().eq_ignore_ascii_case("office") {
        "office".to_string()
    } else {
        "coding".to_string()
    }
}

fn general_apply_interface_mode(s: &mut AppState, tx: &mut Tx, value: &'static str) {
    let normalized = if value.eq_ignore_ascii_case("office") {
        "office"
    } else {
        "coding"
    };
    s.m3.data
        .insert("interfaceMode".to_string(), json!(normalized));
    if let Some(object) = s.official_settings.as_object_mut() {
        object.insert("interfaceMode".to_string(), json!(normalized));
    }
    s.patch_shared_settings(json!({ "interfaceMode": normalized }));
    tx.instant();
}

fn general_data_base_dir(s: &AppState) -> String {
    let official = s.official_str("dataBaseDir").trim();
    if !official.is_empty() {
        return official.to_string();
    }
    first_data(s, &["system", "system.info"])
        .map(|value| val_str(value, "dataBaseDir").trim().to_string())
        .unwrap_or_default()
}

fn general_default_home_dir(s: &AppState) -> Option<String> {
    first_data(s, &["system", "system.info"])
        .map(|value| val_str(value, "homedir").trim().to_string())
        .filter(|value| !value.is_empty())
}

fn action_button(
    key: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let (fill, fg, hover, press) = if !enabled {
        (
            t.surface,
            t.foreground_subtle,
            Color::TRANSPARENT,
            Color::TRANSPARENT,
        )
    } else if primary {
        (t.brand, t.primary_foreground, t.brand, t.selected)
    } else {
        (Color::TRANSPARENT, t.foreground, t.hover, t.selected)
    };
    row()
        .key(key.to_string())
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .justify_center()
        .shrink_by(0.0)
        .radius(8.0)
        .fill(fill)
        .border(
            if primary && enabled { 0.0 } else { 1.0 },
            if primary && enabled {
                Color::TRANSPARENT
            } else {
                t.border
            },
        )
        .hover(hover)
        .press(press)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .opacity(if enabled { 1.0 } else { 0.45 })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
        .child(text(label.to_string()).font(ty.sm_medium).color(fg))
}

fn field_row_with_detail(
    key: &str,
    title: &str,
    desc: &str,
    control: El,
    detail: El,
    t: &ZCodeTokens,
) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(10.0)
        .child(setting_row(title, desc, control, t))
        .child(detail)
}

fn general_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mono = TextStyle::new(t.text_base, 400.0)
        .mono()
        .lh(t.text_base * 1.4);

    let language_card = card(t).child(setting_row(
        &loc(s, "界面语言", "Language"),
        &loc(
            s,
            "选择应用 UI 的显示语言。",
            "Choose the display language used by the application UI.",
        ),
        appearance_dropdown(s, t, AppearanceSelect::GeneralLocale, 260.0),
        t,
    ));

    let office_mode = general_interface_mode(s) == "office";
    let proactive = office_mode && s.official_bool("proactiveSuggestionsEnabled", false);
    let proactive_toggle = toggle_btn(
        "settings-toggle-proactive-suggestions",
        proactive,
        move |s: &mut AppState, tx: &mut Tx| {
            if general_interface_mode(s) == "office" {
                patch_official(s, tx, json!({ "proactiveSuggestionsEnabled": !proactive }));
            }
        },
        t,
    );
    let proactive_toggle = if office_mode {
        proactive_toggle
    } else {
        proactive_toggle.opacity(0.45)
    };
    let interface_card = card(t)
        .child(setting_row(
            &loc(s, "界面模式", "Interface mode"),
            &loc(
                s,
                "办公模式侧重操作摘要与结果；编程模式显示命令、输出和代码变更详情。",
                "Office mode focuses on summaries and results. Coding mode shows commands, output, and code changes.",
            ),
            appearance_dropdown(s, t, AppearanceSelect::GeneralInterfaceMode, 260.0),
            t,
        ))
        .child(setting_row(
            &loc(s, "主动任务推荐", "Proactive task suggestions"),
            &loc(
                s,
                "仅在办公模式下支持。",
                "Available only in Office mode.",
            ),
            proactive_toggle,
            t,
        ));

    let inherit = s.official_bool("terminalInheritSystemProfile", true);
    let terminal_font_dirty = general_terminal_font_dirty(s);
    let terminal_font_input = input_frame(
        TextInput::new(&s.m3.terminal_font)
            .plain()
            .width(None)
            .placeholder(loc(
                s,
                "留空自动继承，例如 MesloLGS NF, monospace",
                "Leave blank to inherit, e.g. MesloLGS NF, monospace",
            ))
            .text_style(mono)
            .on_edit(|s: &mut AppState| &mut s.m3.terminal_font)
            .on_change(|s: &mut AppState, _tx: &mut Tx| {
                s.m3.general_dirty = true;
            })
            .on_submit(|s: &mut AppState, tx: &mut Tx| save_terminal_font(s, tx))
            .build(k)
            .key("settings-terminal-font-input"),
        t,
    );
    let terminal_font_save = action_button(
        "settings-terminal-font-save",
        &loc(s, "保存", "Save"),
        true,
        terminal_font_dirty,
        save_terminal_font,
        t,
    );
    let terminal_card = card(t)
        .child(setting_row(
            &loc(s, "继承系统终端 Profile", "Inherit system terminal profile"),
            &loc(
                s,
                "启动内置终端时尽量继承登录 shell 环境、代理、Kube 变量和本机终端字体。",
                "When launching the built-in terminal, inherit login shell environment, proxy, Kubernetes variables, and local terminal font when possible.",
            ),
            toggle_btn(
                "settings-terminal-inherit-profile",
                inherit,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(
                        s,
                        tx,
                        json!({ "terminalInheritSystemProfile": !inherit }),
                    );
                },
                t,
            ),
            t,
        ))
        .child(field_row_with_detail(
            "settings-terminal-font-row",
            &loc(s, "终端字体", "Terminal font"),
            &loc(
                s,
                "留空时自动探测系统终端配置；填写后作为 ZCode 终端的字体覆盖。",
                "Leave blank to auto-detect system terminal settings; set a value to override the ZCode terminal font.",
            ),
            terminal_font_save,
            terminal_font_input,
            t,
        ));

    let proxy_url_dirty = general_proxy_url_dirty(s);
    let proxy_url_input = input_frame(
        TextInput::new(&s.m3.proxy_url)
            .plain()
            .width(None)
            .placeholder(loc(
                s,
                "留空则内置浏览器跟随系统代理，例如 http://127.0.0.1:7890",
                "Blank means the embedded browser follows the system proxy, e.g. http://127.0.0.1:7890",
            ))
            .text_style(mono)
            .on_edit(|s: &mut AppState| &mut s.m3.proxy_url)
            .on_change(|s: &mut AppState, _tx: &mut Tx| {
                s.m3.general_dirty = true;
            })
            .on_submit(|s: &mut AppState, tx: &mut Tx| save_http_proxy(s, tx))
            .build(k)
            .key("settings-proxy-url-input"),
        t,
    );
    let proxy_url_save = action_button(
        "settings-proxy-save",
        &loc(s, "保存", "Save"),
        true,
        proxy_url_dirty,
        save_http_proxy,
        t,
    );
    let no_proxy_dirty = general_no_proxy_dirty(s);
    let proxy_no_proxy_input = input_frame(
        TextInput::new(&s.m3.proxy_no_proxy)
            .plain()
            .width(None)
            .placeholder(loc(
                s,
                "例如 localhost,127.0.0.1,::1,.example.com,*.corp.com",
                "e.g. localhost,127.0.0.1,::1,.example.com,*.corp.com",
            ))
            .text_style(mono)
            .on_edit(|s: &mut AppState| &mut s.m3.proxy_no_proxy)
            .on_change(|s: &mut AppState, _tx: &mut Tx| {
                s.m3.general_dirty = true;
            })
            .on_submit(|s: &mut AppState, tx: &mut Tx| save_no_proxy(s, tx))
            .build(k)
            .key("settings-proxy-no-proxy-input"),
        t,
    );
    let no_proxy_save = action_button(
        "settings-proxy-no-proxy-save",
        &loc(s, "保存", "Save"),
        true,
        no_proxy_dirty,
        save_no_proxy,
        t,
    );
    let ca_cert_dirty = general_ca_cert_dirty(s);
    let proxy_ca_input = input_frame(
        TextInput::new(&s.m3.proxy_ca_cert)
            .plain()
            .width(None)
            .placeholder(loc(
                s,
                "例如 /Users/name/certs/root-ca.pem",
                "e.g. /Users/name/certs/root-ca.pem",
            ))
            .text_style(mono)
            .on_edit(|s: &mut AppState| &mut s.m3.proxy_ca_cert)
            .on_change(|s: &mut AppState, _tx: &mut Tx| {
                s.m3.general_dirty = true;
            })
            .on_submit(|s: &mut AppState, tx: &mut Tx| save_ca_cert(s, tx))
            .build(k)
            .key("settings-proxy-ca-input"),
        t,
    );
    let ca_save = action_button(
        "settings-proxy-ca-save",
        &loc(s, "保存", "Save"),
        true,
        ca_cert_dirty,
        save_ca_cert,
        t,
    );
    let proxy_card = card(t)
        .child(field_row_with_detail(
            "settings-proxy-url-row",
            &loc(s, "HTTP 代理", "HTTP Proxy"),
            &loc(
                s,
                "模型、MCP、命令工具、扩展与应用渲染层的出口流量将经此代理，不读取系统环境变量。留空时这些流量直连，内置浏览器则跟随系统代理设置。修改后需重启应用生效；扩展也可在命令中心执行「重新加载扩展」立即生效。",
                "Route model, MCP, command-tool, extension, and app renderer egress traffic through this proxy; system environment variables are not read. Leave blank and that traffic connects directly, while the embedded browser follows your system proxy settings. Restart the app to take effect; for extensions you can also run \"Reload extensions\" from the command center.",
            ),
            proxy_url_save,
            proxy_url_input,
            t,
        ))
        .child(field_row_with_detail(
            "settings-proxy-no-proxy-row",
            &loc(s, "不使用代理的地址", "No proxy"),
            &loc(
                s,
                "匹配这些主机的请求将直连，不经过 HTTP 代理。多个规则用英文逗号分隔。修改后需重启应用生效。",
                "Requests matching these hosts connect directly instead of using the HTTP proxy. Separate rules with commas. Restart the app to take effect.",
            ),
            no_proxy_save,
            proxy_no_proxy_input,
            t,
        ))
        .child(field_row_with_detail(
            "settings-proxy-ca-row",
            &loc(s, "自定义证书", "Custom certificate"),
            &loc(
                s,
                "可选。填写 PEM 根证书路径后，会作为 NODE_EXTRA_CA_CERTS 注入模型、MCP、命令工具与扩展，并用于渲染层证书校验。修改后需重启应用生效。",
                "Optional. Set a PEM root certificate path to inject it as NODE_EXTRA_CA_CERTS for models, MCP, command tools, and extensions, and to trust it in renderer certificate verification. Restart the app to take effect.",
            ),
            ca_save,
            proxy_ca_input,
            t,
        ));

    let notification_enabled = s.settings.notification_enabled;
    let notification_sound = s.settings.notification_sound_enabled;
    let notification_card = card(t).key("settings-notification-card")
        .child(setting_row(
            &loc(s, "任务通知", "Task notifications"),
            &loc(
                s,
                "任务完成、失败或需要确认时发送桌面通知。",
                "Send desktop notifications when a task completes, fails, or needs approval.",
            ),
            toggle_btn(
                "settings-toggle-notification",
                notification_enabled,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.settings.notification_enabled = !notification_enabled;
                    let _ = s.save_settings();
                    tx.instant();
                },
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "通知声音", "Notification sound"),
            &loc(
                s,
                "通知开启后，可单独关闭任务通知提示音。",
                "When notifications are enabled, you can mute the task notification sound separately.",
            ),
            {
                let sound_toggle = toggle_btn(
                    "settings-toggle-notification-sound",
                    notification_sound,
                    move |s: &mut AppState, tx: &mut Tx| {
                        if s.settings.notification_enabled {
                            s.settings.notification_sound_enabled = !notification_sound;
                            let _ = s.save_settings();
                        }
                        tx.instant();
                    },
                    t,
                );
                if notification_enabled {
                    sound_toggle
                } else {
                    sound_toggle.opacity(0.45)
                }
            },
            t,
        ));

    let hardware_acceleration = s.official_bool("desktopChromiumHardwareAccelerationEnabled", true);
    let hardware_card = card(t)
        .key("settings-hardware-acceleration-card")
        .child(setting_row(
            &loc(s, "Chrome 硬件加速", "Chrome hardware acceleration"),
            &loc(
                s,
                "关闭后可规避部分显卡或驱动导致的白屏、闪退、渲染异常。修改后需重启应用生效。",
                "Turn this off to work around blank windows, crashes, or rendering issues caused by some GPUs or drivers. Restart the app to take effect.",
            ),
            toggle_btn(
                "settings-toggle-hardware-acceleration",
                hardware_acceleration,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(
                        s,
                        tx,
                        json!({ "desktopChromiumHardwareAccelerationEnabled": !hardware_acceleration }),
                    );
                },
                t,
            ),
            t,
        ));

    let receive_preview_updates = s.official_bool("receivePreviewUpdates", false);
    let auto_install_updates = s.official_bool("autoDownloadAndInstallUpdates", false);
    let updates_card = card(t)
        .key("settings-app-updates-card")
        .child(setting_row(
            &loc(
                s,
                "接受提前收到预览版更新",
                "Receive preview updates early",
            ),
            &loc(
                s,
                "开启后将最快、提前体验新功能和改进版本，关闭后将随着版本发布节奏获得版本推送更新。",
                "When enabled, you will get the earliest access to new features and improvements. When disabled, you will receive update pushes according to the regular release schedule.",
            ),
            toggle_btn(
                "settings-toggle-receive-preview-updates",
                receive_preview_updates,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(
                        s,
                        tx,
                        json!({ "receivePreviewUpdates": !receive_preview_updates }),
                    );
                },
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "自动下载并安装更新", "Automatically download and install updates"),
            &loc(
                s,
                "开启后检测到更新会自动开始下载；下载完成后，如有任务正在运行，重启更新前仍会要求确认。",
                "When enabled, updates start downloading as soon as they are found. Restart still requires confirmation when tasks are running.",
            ),
            toggle_btn(
                "settings-toggle-auto-update",
                auto_install_updates,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(
                        s,
                        tx,
                        json!({ "autoDownloadAndInstallUpdates": !auto_install_updates }),
                    );
                },
                t,
            ),
            t,
        ));

    let close_to_tray = s.official_bool("closeToTrayOnWindows", true);
    let keep_awake = s.official_bool("keepAwakeWhileRunning", false);
    let mobile_push = s.official_bool("mobilePushEnabled", true);
    let behavior_card = card(t)
        .child(setting_row(
            &loc(s, "关闭窗口时隐藏到托盘", "Hide to tray when closing window"),
            &loc(
                s,
                "点击关闭按钮或关闭窗口快捷键时隐藏窗口，托盘中的退出仍会完全退出应用。Windows 默认开启；Linux 上取决于桌面环境是否提供系统托盘。",
                "The close button and close-window shortcut hide the window, while Quit from the tray still exits the app. On by default on Windows; on Linux it depends on whether the desktop environment provides a system tray.",
            ),
            toggle_btn(
                "settings-toggle-close-to-tray",
                close_to_tray,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(s, tx, json!({ "closeToTrayOnWindows": !close_to_tray }));
                },
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "保持电脑运行", "Keep computer running"),
            &loc(
                s,
                "打开后阻止系统因空闲进入休眠（仍可手动睡眠/合盖休眠）。桌面端全局生效。",
                "Prevent the system from sleeping due to idle. You can still sleep manually or by closing the lid. Desktop only.",
            ),
            toggle_btn(
                "settings-toggle-keep-awake",
                keep_awake,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(s, tx, json!({ "keepAwakeWhileRunning": !keep_awake }));
                },
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "手机推送通知", "Mobile push notifications"),
            &loc(
                s,
                "任务完成、失败或需要确认时，会推送到已登录此账户的手机端 App。",
                "When a task completes, fails, or needs your confirmation, a notification is sent to the mobile app signed in to this account.",
            ),
            toggle_btn(
                "settings-toggle-mobile-push",
                mobile_push,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(s, tx, json!({ "mobilePushEnabled": !mobile_push }));
                },
                t,
            ),
            t,
        ));

    let effective_data_dir = general_data_base_dir(s);
    let data_dir_draft =
        s.m3.data
            .get("dataBaseDirDraft")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned);
    let data_dir_home = general_default_home_dir(s);
    let normalized_draft = data_dir_draft.as_ref().map(|value| {
        if data_dir_home.as_deref() == Some(value.as_str()) {
            String::new()
        } else {
            value.clone()
        }
    });
    let data_dir_dirty = normalized_draft
        .as_ref()
        .is_some_and(|value| *value != effective_data_dir);
    let data_dir_placeholder = loc(s, "默认：用户主目录", "Default: user home directory");
    let shown_data_dir = data_dir_draft
        .clone()
        .unwrap_or_else(|| effective_data_dir.clone());
    let data_dir_path_box = row()
        .key("settings-data-base-dir-input")
        .w_full()
        .h(36.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .radius(8.0)
        .fill(t.input)
        .border(1.0, t.input_border)
        .role("textbox")
        .label(loc(s, "数据存储路径", "Data storage path"))
        .child(icons::icon_el(
            &icons::FOLDER_OPEN,
            14.0,
            t.foreground_subtle,
        ))
        .child(
            text(if shown_data_dir.is_empty() {
                data_dir_placeholder.clone()
            } else {
                shown_data_dir.clone()
            })
            .font(ty.mono_sm)
            .color(if shown_data_dir.is_empty() {
                t.foreground_subtle
            } else {
                t.foreground
            })
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0),
        );
    let browse_data_dir = action_button(
        "settings-data-base-dir-browse",
        &loc(s, "选择文件夹", "Choose folder"),
        false,
        true,
        move |s: &mut AppState, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: loc(s, "选择数据存储目录", "Choose data storage folder"),
                ..Default::default()
            };
            tx.open_folder(
                options,
                |s: &mut AppState, result: FileDialogResult, tx: &mut Tx| {
                    if let Ok(Some(path)) = result {
                        let path = path.to_string_lossy().to_string();
                        s.m3.data
                            .insert("dataBaseDirDraft".to_string(), json!(path));
                        s.m3.data
                            .insert("dataBaseDirSavedHint".to_string(), json!(false));
                        tx.instant();
                    }
                },
            );
        },
        t,
    );
    let save_data_dir = action_button(
        "settings-data-base-dir-save",
        &loc(s, "保存", "Save"),
        true,
        data_dir_dirty,
        move |s: &mut AppState, tx: &mut Tx| {
            let value =
                s.m3.data
                    .get("dataBaseDirDraft")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
            if value.is_empty() || value == general_data_base_dir(s) {
                return;
            }
            let normalized = if general_default_home_dir(s).as_deref() == Some(value.as_str()) {
                String::new()
            } else {
                value
            };
            patch_official(s, tx, json!({ "dataBaseDir": normalized }));
            s.m3.data.remove("dataBaseDirDraft");
            s.m3.data
                .insert("dataBaseDirSavedHint".to_string(), json!(true));
            tx.instant();
        },
        t,
    );
    let mut data_dir_control = col()
        .w(340.0)
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .child(data_dir_path_box)
        .child(
            row()
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .child(browse_data_dir)
                .child(save_data_dir),
        );
    if s.m3
        .data
        .get("dataBaseDirSavedHint")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        data_dir_control = data_dir_control.child(
            text(loc(
                s,
                "数据已保存，重启应用后生效。",
                "Data saved. Please restart the app to take effect.",
            ))
            .key("settings-data-base-dir-status")
            .font(ty.xs)
            .color(t.warning)
            .wrap(),
        );
    }
    let data_dir_card = card(t)
        .key("settings-data-storage-card")
        .child(setting_row(
            &loc(s, "数据存储路径", "Data storage path"),
            &loc(
                s,
                "应用数据的根目录（默认为用户主目录），修改后会将现有数据复制到新位置。路径后缀 .zcode/v2 不可更改。",
                "Root directory for app data (defaults to user home directory). Existing data will be copied to the new location. The .zcode/v2 suffix cannot be changed.",
            ),
            data_dir_control,
            t,
        ));

    let onboarding_card = card(t)
        .key("settings-onboarding-card")
        .child(setting_row(
            &loc(s, "引导", "Onboard"),
            &loc(
                s,
                "重新选择职业、界面模式和使用偏好。数据迁移可在迁移设置中操作。",
                "Choose your role, interface mode, and preferences again. Use Migration settings to import data.",
            ),
            action_button(
                "settings-onboarding-open",
                &loc(s, "打开引导", "Open onboarding"),
                false,
                true,
                |s: &mut AppState, tx: &mut Tx| {
                    s.push_ui_notice(loc(
                        s,
                        "引导页在当前版本中暂不可用。",
                        "Onboarding is not available in this build.",
                    ));
                    tx.instant();
                },
                t,
            ),
            t,
        ));

    col()
        .key("settings-general")
        .w_full()
        .gap(16.0)
        .child(section_header(&loc(s, "常规", "General"), "", t))
        .child(language_card)
        .child(interface_card)
        .child(terminal_card)
        .child(proxy_card)
        .child(notification_card)
        .child(hardware_card)
        .child(updates_card)
        .child(behavior_card)
        .child(data_dir_card)
        .child(onboarding_card)
}

// ── Appearance ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
enum AppearanceSelect {
    InterfaceTheme,
    GeneralLocale,
    GeneralInterfaceMode,
    CodeLightTheme,
    CodeDarkTheme,
}

#[derive(Clone, Copy)]
struct AppearanceOption {
    value: &'static str,
    slug: &'static str,
    label_zh: &'static str,
    label_en: &'static str,
}

const INTERFACE_THEME_OPTIONS: &[AppearanceOption] = &[
    AppearanceOption {
        value: "system",
        slug: "system",
        label_zh: "系统",
        label_en: "System",
    },
    AppearanceOption {
        value: "dark",
        slug: "dark",
        label_zh: "深色",
        label_en: "Dark",
    },
    AppearanceOption {
        value: "light",
        slug: "light",
        label_zh: "浅色",
        label_en: "Light",
    },
];

const GENERAL_LOCALE_OPTIONS: &[AppearanceOption] = &[
    AppearanceOption {
        value: "system",
        slug: "system",
        label_zh: "系统默认",
        label_en: "System default",
    },
    AppearanceOption {
        value: "zh-CN",
        slug: "zh-CN",
        label_zh: "中文简体",
        label_en: "中文简体",
    },
    AppearanceOption {
        value: "en-US",
        slug: "en-US",
        label_zh: "English",
        label_en: "English",
    },
];

const GENERAL_INTERFACE_MODE_OPTIONS: &[AppearanceOption] = &[
    AppearanceOption {
        value: "coding",
        slug: "coding",
        label_zh: "编程模式",
        label_en: "Coding mode",
    },
    AppearanceOption {
        value: "office",
        slug: "office",
        label_zh: "办公模式",
        label_en: "Office mode",
    },
];

const CODE_THEME_OPTIONS: &[AppearanceOption] = &[
    AppearanceOption {
        value: "GitHub Light",
        slug: "github-light",
        label_zh: "GitHub Light",
        label_en: "GitHub Light",
    },
    AppearanceOption {
        value: "GitHub Dark",
        slug: "github-dark",
        label_zh: "GitHub Dark",
        label_en: "GitHub Dark",
    },
    AppearanceOption {
        value: "Vitesse Light",
        slug: "vitesse-light",
        label_zh: "Vitesse Light",
        label_en: "Vitesse Light",
    },
    AppearanceOption {
        value: "Vitesse Dark",
        slug: "vitesse-dark",
        label_zh: "Vitesse Dark",
        label_en: "Vitesse Dark",
    },
    AppearanceOption {
        value: "Minimal Light",
        slug: "min-light",
        label_zh: "Minimal Light",
        label_en: "Minimal Light",
    },
    AppearanceOption {
        value: "Minimal Dark",
        slug: "min-dark",
        label_zh: "Minimal Dark",
        label_en: "Minimal Dark",
    },
    AppearanceOption {
        value: "GitHub HC Light",
        slug: "github-light-high-contrast",
        label_zh: "GitHub HC Light",
        label_en: "GitHub HC Light",
    },
    AppearanceOption {
        value: "GitHub HC Dark",
        slug: "github-dark-high-contrast",
        label_zh: "GitHub HC Dark",
        label_en: "GitHub HC Dark",
    },
    AppearanceOption {
        value: "Catppuccin Latte",
        slug: "catppuccin-latte",
        label_zh: "Catppuccin Latte",
        label_en: "Catppuccin Latte",
    },
    AppearanceOption {
        value: "Catppuccin Mocha",
        slug: "catppuccin-mocha",
        label_zh: "Catppuccin Mocha",
        label_en: "Catppuccin Mocha",
    },
];

fn appearance_select_row_label(s: &AppState, kind: AppearanceSelect) -> String {
    match kind {
        AppearanceSelect::InterfaceTheme => loc(s, "界面主题", "App theme"),
        AppearanceSelect::GeneralLocale => loc(s, "界面语言", "Language"),
        AppearanceSelect::GeneralInterfaceMode => loc(s, "界面模式", "Interface mode"),
        AppearanceSelect::CodeLightTheme => loc(s, "浅色代码主题", "Light code theme"),
        AppearanceSelect::CodeDarkTheme => loc(s, "深色代码主题", "Dark code theme"),
    }
}

fn appearance_select_open_key(kind: AppearanceSelect) -> &'static str {
    match kind {
        AppearanceSelect::InterfaceTheme => "appearanceThemeMenuOpen",
        AppearanceSelect::GeneralLocale => "generalLocaleMenuOpen",
        AppearanceSelect::GeneralInterfaceMode => "generalInterfaceModeMenuOpen",
        AppearanceSelect::CodeLightTheme => "appearanceCodeLightMenuOpen",
        AppearanceSelect::CodeDarkTheme => "appearanceCodeDarkMenuOpen",
    }
}

fn appearance_select_trigger_key(kind: AppearanceSelect) -> &'static str {
    match kind {
        AppearanceSelect::InterfaceTheme => "settings-theme-select-trigger",
        AppearanceSelect::GeneralLocale => "settings-locale-select-trigger",
        AppearanceSelect::GeneralInterfaceMode => "settings-interface-mode-select-trigger",
        AppearanceSelect::CodeLightTheme => "settings-light-theme-select-trigger",
        AppearanceSelect::CodeDarkTheme => "settings-dark-theme-select-trigger",
    }
}

fn appearance_select_options(kind: AppearanceSelect) -> &'static [AppearanceOption] {
    match kind {
        AppearanceSelect::InterfaceTheme => INTERFACE_THEME_OPTIONS,
        AppearanceSelect::GeneralLocale => GENERAL_LOCALE_OPTIONS,
        AppearanceSelect::GeneralInterfaceMode => GENERAL_INTERFACE_MODE_OPTIONS,
        AppearanceSelect::CodeLightTheme | AppearanceSelect::CodeDarkTheme => CODE_THEME_OPTIONS,
    }
}

fn appearance_select_value(s: &AppState, kind: AppearanceSelect) -> String {
    match kind {
        AppearanceSelect::InterfaceTheme => s.settings.theme_pref.as_str().to_string(),
        AppearanceSelect::GeneralLocale => general_locale_preference(s),
        AppearanceSelect::GeneralInterfaceMode => general_interface_mode(s),
        AppearanceSelect::CodeLightTheme => {
            let value = s.settings.code_theme_light.trim();
            if value.is_empty() {
                "GitHub Light".to_string()
            } else {
                value.to_string()
            }
        }
        AppearanceSelect::CodeDarkTheme => {
            let value = s.settings.code_theme_dark.trim();
            if value.is_empty() {
                "GitHub Dark".to_string()
            } else {
                value.to_string()
            }
        }
    }
}

fn appearance_select_label(s: &AppState, kind: AppearanceSelect, value: &str) -> String {
    appearance_select_options(kind)
        .iter()
        .find(|option| option.value == value)
        .map(|option| loc(s, option.label_zh, option.label_en))
        .unwrap_or_else(|| value.to_string())
}

fn appearance_theme_icon(s: &AppState, value: &str) -> Option<&'static rune::Icon> {
    match value {
        "dark" => Some(&icons::MOON),
        "light" => Some(&icons::SUN),
        // 跟随系统时用当前生效的明暗主题显示一致的图标。
        "system" => Some(if s.theme_mode.is_dark() {
            &icons::MOON
        } else {
            &icons::SUN
        }),
        _ => None,
    }
}

fn apply_appearance_select(
    s: &mut AppState,
    tx: &mut Tx,
    kind: AppearanceSelect,
    value: &'static str,
) {
    match kind {
        AppearanceSelect::InterfaceTheme => {
            let pref = match value {
                "light" => ThemePref::Light,
                "dark" => ThemePref::Dark,
                _ => ThemePref::System,
            };
            s.set_theme_pref(pref);
            let _ = s.save_settings();
        }
        AppearanceSelect::GeneralLocale => {
            general_apply_locale(s, tx, value);
        }
        AppearanceSelect::GeneralInterfaceMode => {
            general_apply_interface_mode(s, tx, value);
        }
        AppearanceSelect::CodeLightTheme => {
            s.settings.code_theme_light = value.to_string();
            let _ = s.save_settings();
        }
        AppearanceSelect::CodeDarkTheme => {
            s.settings.code_theme_dark = value.to_string();
            let _ = s.save_settings();
        }
    }
    s.m3.data
        .insert(appearance_select_open_key(kind).to_string(), json!(false));
    tx.instant();
}

fn appearance_dropdown(s: &AppState, t: &ZCodeTokens, kind: AppearanceSelect, width: f32) -> El {
    let ty = t.typography();
    let trigger_key = appearance_select_trigger_key(kind);
    let open_key = appearance_select_open_key(kind);
    let current_value = appearance_select_value(s, kind);
    let current_label = appearance_select_label(s, kind, &current_value);
    let row_label = appearance_select_row_label(s, kind);
    let open =
        s.m3.data
            .get(open_key)
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let mut trigger = row()
        .key(trigger_key)
        .h(34.0)
        .w(width)
        .items_center()
        .justify_between()
        .px(10.0)
        .gap(8.0)
        .radius(8.0)
        .fill(t.input)
        .border(1.0, if open { t.border_focus } else { t.input_border })
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(format!("{}: {}", row_label, current_label))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let was_open =
                s.m3.data
                    .get(open_key)
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            s.m3.data.insert(open_key.to_string(), json!(!was_open));
            tx.instant();
        });
    if matches!(kind, AppearanceSelect::InterfaceTheme) {
        if let Some(icon) = appearance_theme_icon(s, &current_value) {
            trigger = trigger.child(
                icons::icon_el(icon, 14.0, t.foreground_subtle).key("settings-theme-trigger-icon"),
            );
        }
    }
    trigger = trigger
        .child(
            text(current_label.clone())
                .font(ty.sm)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(icons::icon_el(
            if open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            14.0,
            t.foreground_subtle,
        ));
    let mut control = col().items_start().gap(4.0).child(trigger);
    if open {
        let mut menu = col()
            .key(format!("{}-menu", trigger_key))
            .w(width)
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        for option in appearance_select_options(kind).iter().copied() {
            let option_key = match kind {
                AppearanceSelect::InterfaceTheme => match option.value {
                    "light" => "settings-theme-light".to_string(),
                    "dark" => "settings-theme-dark".to_string(),
                    _ => "settings-theme-system".to_string(),
                },
                AppearanceSelect::GeneralLocale => match option.value {
                    "zh-CN" => "settings-locale-zh-CN".to_string(),
                    "en-US" => "settings-locale-en-US".to_string(),
                    _ => "settings-locale-system".to_string(),
                },
                AppearanceSelect::GeneralInterfaceMode => match option.value {
                    "office" => "settings-interface-mode-office".to_string(),
                    _ => "settings-interface-mode-coding".to_string(),
                },
                AppearanceSelect::CodeLightTheme => {
                    format!("settings-code-light-theme-{}", option.slug)
                }
                AppearanceSelect::CodeDarkTheme => {
                    format!("settings-code-dark-theme-{}", option.slug)
                }
            };
            let label = loc(s, option.label_zh, option.label_en);
            let selected = option.value == current_value;
            let value = option.value;
            let option_icon = if matches!(kind, AppearanceSelect::InterfaceTheme) {
                appearance_theme_icon(s, option.value)
            } else {
                None
            };
            let mut option_content = row().gap(6.0).items_center().grow(1.0).shrink().min_w(0.0);
            if let Some(icon) = option_icon {
                option_content = option_content.child(
                    icons::icon_el(icon, 14.0, t.foreground_subtle)
                        .key(format!("{option_key}-icon")),
                );
            }
            option_content =
                option_content.child(text(label.clone()).font(ty.sm).color(t.foreground));
            let mut option_row = row()
                .key(option_key)
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .justify_between()
                .radius(6.0)
                .fill(if selected {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(t.hover)
                .press(t.selected)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(label.clone())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    apply_appearance_select(s, tx, kind, value);
                })
                .child(option_content);
            if selected {
                option_row = option_row.child(
                    icons::icon_el(&icons::CHECK, 12.0, t.foreground)
                        .key("appearance-option-check"),
                );
            }
            menu = menu.child(option_row);
        }
        control = control.child(menu);
    }
    control
}

fn appearance_block_heading(title: String, desc: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .w_full()
        .gap(4.0)
        .child(text(title).font(ty.lg).color(t.foreground))
        .child(
            text(desc)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .shrink()
                .wrap(),
        )
}

fn ui_font_size_control(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let can_dec = s.settings.ui_font_size_px > UI_FONT_SIZE_MIN;
    let can_inc = s.settings.ui_font_size_px < UI_FONT_SIZE_MAX;
    let dec = icon_btn(
        "settings-font-dec",
        &icons::MINUS,
        &loc(s, "减小字号", "Decrease font size"),
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            if s.settings.ui_font_size_px > UI_FONT_SIZE_MIN {
                s.adjust_ui_font_size(-1.0);
                let _ = s.save_settings();
            }
        },
        t,
    );
    let dec = if can_dec { dec } else { dec.opacity(0.35) };
    let inc = icon_btn(
        "settings-font-inc",
        &icons::PLUS,
        &loc(s, "增大字号", "Increase font size"),
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            if s.settings.ui_font_size_px < UI_FONT_SIZE_MAX {
                s.adjust_ui_font_size(1.0);
                let _ = s.save_settings();
            }
        },
        t,
    );
    let inc = if can_inc { inc } else { inc.opacity(0.35) };
    let value_box = row()
        .key("settings-font-size-box")
        .h(32.0)
        .w(96.0)
        .items_center()
        .justify_end()
        .px(10.0)
        .radius(8.0)
        .fill(t.input)
        .border(1.0, t.input_border)
        .child(
            text(format!("{:.0} px", s.settings.ui_font_size_px))
                .key("settings-font-size-value")
                .font(ty.base_medium)
                .color(t.foreground),
        );
    row()
        .items_center()
        .gap(4.0)
        .child(dec)
        .child(value_box)
        .child(inc)
}

fn preview_color(hex: &str, fallback: Color) -> Color {
    rune::color::hex(hex).unwrap_or(fallback)
}

fn code_preview_card(
    s: &AppState,
    t: &ZCodeTokens,
    dark: bool,
    active: bool,
    theme_name: String,
    show_line_numbers: bool,
    wrap_lines: bool,
    font_px: f32,
) -> El {
    let ty = t.typography();
    let mode = if dark { "dark" } else { "light" };
    let title = if dark {
        loc(s, "深色预览", "Dark preview")
    } else {
        loc(s, "浅色预览", "Light preview")
    };
    let badge_label = if active {
        loc(s, "当前生效", "Active")
    } else if dark {
        loc(s, "深色", "Dark")
    } else {
        loc(s, "浅色", "Light")
    };
    let card_bg = if dark {
        preview_color("#161616", t.card)
    } else {
        preview_color("#f8f8f8", t.card)
    };
    let card_border = if dark {
        preview_color("#30363d", t.border)
    } else {
        preview_color("#d0d7de", t.border)
    };
    let header_fg = if dark {
        preview_color("#e6edf3", t.foreground)
    } else {
        preview_color("#1f2328", t.foreground)
    };
    let header_muted = if dark {
        preview_color("#9aa4b2", t.foreground_subtle)
    } else {
        preview_color("#57606a", t.foreground_subtle)
    };
    let badge_fill = if active {
        if dark {
            preview_color("#30363d", t.selected)
        } else {
            preview_color("#d0d7de", t.selected)
        }
    } else if dark {
        preview_color("#21262d", t.surface)
    } else {
        preview_color("#eaeef2", t.surface)
    };
    let code_bg = card_bg;
    let code_fg = if dark {
        preview_color("#ffffff", t.foreground)
    } else {
        preview_color("#0d0d0d", t.foreground)
    };
    let muted = if dark {
        preview_color("#8a8a8a", t.foreground_subtle)
    } else {
        preview_color("#6e6e6e", t.foreground_subtle)
    };
    let accent = preview_color("#339CFF", t.interaction_ask_foreground);
    let code_font = TextStyle::new(font_px.max(10.0), 400.0)
        .mono()
        .lh(font_px.max(10.0) * 1.55);
    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], card_border)
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(text(title).font(ty.base_medium).color(header_fg))
                .child(
                    text(theme_name)
                        .font(ty.xs)
                        .color(header_muted)
                        .truncate()
                        .min_w(0.0),
                ),
        )
        .child(
            row()
                .h(22.0)
                .px(8.0)
                .items_center()
                .justify_center()
                .radius(6.0)
                .fill(badge_fill)
                .shrink_by(0.0)
                .child(text(badge_label).font(ty.xs_medium).color(header_fg)),
        );
    let lines = [
        "const themePreview: ThemeConfig = {",
        "  surface: \"sidebar\",",
        "  accent: \"#339CFF\",",
        "  contrast: 45,",
        "};",
    ];
    let mut code_col = col()
        .key(format!("settings-preview-{}-code", mode))
        .w_full()
        .padding(10.0)
        .gap(3.0)
        .radius(8.0)
        .fill(code_bg)
        .border(1.0, card_border);
    for (index, line) in lines.iter().enumerate() {
        let mut line_row = row()
            .key(format!("settings-preview-{}-line-{}", mode, index))
            .w_full()
            .items_start()
            .gap(8.0);
        if show_line_numbers {
            line_row = line_row.child(
                text(format!("{}", index + 1))
                    .key(format!("settings-preview-{}-num-{}", mode, index))
                    .font(code_font)
                    .color(muted)
                    .w(16.0)
                    .shrink_by(0.0),
            );
        }
        let mut code_el = text((*line).to_string())
            .key(format!("settings-preview-{}-text-{}", mode, index))
            .font(code_font)
            .color(if line.contains("#339CFF") {
                accent
            } else {
                code_fg
            });
        if wrap_lines {
            code_el = code_el.wrap().grow(1.0).min_w(0.0);
        } else {
            code_el = code_el.truncate().grow(1.0).min_w(0.0);
        }
        line_row = line_row.child(code_el);
        code_col = code_col.child(line_row);
    }
    col()
        .key(format!("settings-preview-{}", mode))
        .grow(1.0)
        .min_w(240.0)
        .radius(12.0)
        .fill(card_bg)
        .border(1.0, card_border)
        .child(header)
        .child(col().w_full().padding(8.0).child(code_col))
}

fn appearance_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();

    let mut interface_card = card(t)
        .child(setting_row(
            &loc(s, "界面主题", "App theme"),
            &loc(
                s,
                "选择浅色、深色或跟随系统主题。",
                "Choose light, dark, or follow the system theme.",
            ),
            appearance_dropdown(s, t, AppearanceSelect::InterfaceTheme, 260.0),
            t,
        ))
        .child(setting_row(
            &loc(s, "界面字号", "UI font size"),
            &loc(
                s,
                "调整应用界面的文字大小，图标和布局尺寸不受影响。",
                "Adjust interface text without changing icons or layout dimensions.",
            ),
            ui_font_size_control(s, t),
            t,
        ));
    if cfg!(target_os = "macos") {
        let font_smoothing = s.settings.font_smoothing;
        interface_card = interface_card.child(setting_row(
            &loc(s, "字体平滑", "Font smoothing"),
            &loc(
                s,
                "开启后使用灰度平滑，文字可能显得更细。效果因显示器而异。",
                "Use grayscale smoothing. Text may look thinner; results vary by display.",
            ),
            toggle_btn(
                "settings-toggle-font-smoothing",
                font_smoothing,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.settings.font_smoothing = !font_smoothing;
                    let _ = s.save_settings();
                    tx.instant();
                },
                t,
            ),
            t,
        ));
    }

    let show_line_numbers = s.settings.code_line_numbers;
    let wrap_long_lines = s.settings.code_wrap;
    let code_font_size = s.settings.code_font_size.round().clamp(10.0, 20.0);
    let code_can_dec = code_font_size > 10.0;
    let code_can_inc = code_font_size < 20.0;
    let code_dec = icon_btn(
        "settings-code-font-dec",
        &icons::MINUS,
        &loc(s, "减小代码字号", "Decrease code font size"),
        move |s: &mut AppState, _tx: &mut Tx| {
            let current = s.settings.code_font_size.round();
            let next = (current - 1.0).clamp(10.0, 20.0);
            s.settings.code_font_size = next;
            let _ = s.save_settings();
        },
        t,
    );
    let code_dec = if code_can_dec {
        code_dec
    } else {
        code_dec.opacity(0.35)
    };
    let code_inc = icon_btn(
        "settings-code-font-inc",
        &icons::PLUS,
        &loc(s, "增大代码字号", "Increase code font size"),
        move |s: &mut AppState, _tx: &mut Tx| {
            let current = s.settings.code_font_size.round();
            let next = (current + 1.0).clamp(10.0, 20.0);
            s.settings.code_font_size = next;
            let _ = s.save_settings();
        },
        t,
    );
    let code_inc = if code_can_inc {
        code_inc
    } else {
        code_inc.opacity(0.35)
    };
    let code_size_box = row()
        .key("settings-code-font-size-box")
        .h(32.0)
        .w(96.0)
        .items_center()
        .justify_end()
        .px(10.0)
        .radius(8.0)
        .fill(t.input)
        .border(1.0, t.input_border)
        .child(
            text(format!("{:.0} px", code_font_size))
                .key("settings-code-font-size-value")
                .font(ty.base_medium)
                .color(t.foreground),
        );
    let code_size_control = row()
        .items_center()
        .gap(4.0)
        .child(code_dec)
        .child(code_size_box)
        .child(code_inc);
    let code_card = card(t)
        .child(setting_row(
            &loc(s, "浅色代码主题", "Light code theme"),
            &loc(
                s,
                "浅色界面下代码内容使用的高亮主题。",
                "Highlighting theme used for code content in the light interface.",
            ),
            appearance_dropdown(s, t, AppearanceSelect::CodeLightTheme, 260.0),
            t,
        ))
        .child(setting_row(
            &loc(s, "深色代码主题", "Dark code theme"),
            &loc(
                s,
                "深色界面下代码内容使用的高亮主题。",
                "Highlighting theme used for code content in the dark interface.",
            ),
            appearance_dropdown(s, t, AppearanceSelect::CodeDarkTheme, 260.0),
            t,
        ))
        .child(setting_row(
            &loc(s, "显示行号", "Show line numbers"),
            &loc(
                s,
                "在代码内容和差异视图中显示行号。",
                "Display line numbers in code and diff views.",
            ),
            toggle_btn(
                "settings-toggle-code-line-numbers",
                show_line_numbers,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.settings.code_line_numbers = !show_line_numbers;
                    let _ = s.save_settings();
                    tx.instant();
                },
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "长行自动换行", "Wrap long lines"),
            &loc(
                s,
                "代码内容过长时自动换行。",
                "Wrap long code lines automatically.",
            ),
            toggle_btn(
                "settings-toggle-code-wrap",
                wrap_long_lines,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.settings.code_wrap = !wrap_long_lines;
                    let _ = s.save_settings();
                    tx.instant();
                },
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "代码字号", "Code font size"),
            &loc(
                s,
                "调整代码块、文件预览和差异视图的默认字号。",
                "Adjust the default font size for code blocks, file previews, and diff views.",
            ),
            code_size_control,
            t,
        ));

    let dark_active = match s.settings.theme_pref {
        ThemePref::Dark => true,
        ThemePref::Light => false,
        ThemePref::System => s.settings.system_dark,
    };
    let light_theme = appearance_select_value(s, AppearanceSelect::CodeLightTheme);
    let dark_theme = appearance_select_value(s, AppearanceSelect::CodeDarkTheme);
    let light_theme_name =
        appearance_select_label(s, AppearanceSelect::CodeLightTheme, &light_theme);
    let dark_theme_name = appearance_select_label(s, AppearanceSelect::CodeDarkTheme, &dark_theme);
    let preview_cards = row()
        .key("settings-code-preview-cards")
        .w_full()
        .items_start()
        .gap(16.0)
        .flex_wrap()
        .child(code_preview_card(
            s,
            t,
            false,
            !dark_active,
            light_theme_name,
            show_line_numbers,
            wrap_long_lines,
            code_font_size,
        ))
        .child(code_preview_card(
            s,
            t,
            true,
            dark_active,
            dark_theme_name,
            show_line_numbers,
            wrap_long_lines,
            code_font_size,
        ));

    let mut root = col()
        .key("settings-appearance")
        .w_full()
        .gap(20.0)
        .child(section_header(&loc(s, "外观", "Appearance"), "", t))
        .child(
            col()
                .key("settings-appearance-interface")
                .w_full()
                .gap(10.0)
                .child(appearance_block_heading(
                    loc(s, "界面设置", "Interface Setting"),
                    loc(
                        s,
                        "设置应用主题和界面文字大小。",
                        "Choose the app theme and interface text size.",
                    ),
                    t,
                ))
                .child(interface_card),
        )
        .child(
            col()
                .key("settings-appearance-code")
                .w_full()
                .gap(10.0)
                .child(appearance_block_heading(
                    loc(s, "代码设置", "Code settings"),
                    loc(
                        s,
                        "设置代码内容的主题、字号和显示方式，不受界面字号影响。",
                        "Choose code themes, font size, and display options independently from the interface font size.",
                    ),
                    t,
                ))
                .child(code_card),
        )
        .child(
            col()
                .key("settings-appearance-preview")
                .w_full()
                .gap(10.0)
                .child(appearance_block_heading(
                    loc(s, "代码预览", "Code preview"),
                    loc(
                        s,
                        "同时预览浅色与深色代码主题，当前界面使用的主题会标记为“当前生效”。",
                        "Preview the light and dark code themes together. The theme used by the current interface is marked as active.",
                    ),
                    t,
                ))
                .child(preview_cards),
        );
    let developer_mode = s.settings.developer_mode;
    let mut developer_card = card(t)
        .key("settings-developer-mode-card")
        .child(setting_row(
            &loc(s, "开发者模式", "Developer mode"),
            &loc(
                s,
                "显示诊断与调试相关界面",
                "Show diagnostic and debugging surfaces",
            ),
            toggle_btn(
                "settings-toggle-developer-mode",
                developer_mode,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    let _ = s.toggle_developer_mode();
                    let _ = s.save_settings();
                },
                t,
            ),
            t,
        ));
    if developer_mode {
        let reduced_motion = s.settings.reduced_motion;
        let reduced_transparency = s.settings.reduced_transparency;
        let increased_contrast = s.settings.increased_contrast;
        let show_timestamps = s.settings.show_timestamps;
        developer_card = developer_card
            .child(setting_row(
                &loc(s, "减少动态效果", "Reduce motion"),
                &loc(s, "关闭界面过渡动画", "Disable interface transitions"),
                toggle_btn(
                    "settings-toggle-reduced-motion",
                    reduced_motion,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        let _ = s.toggle_reduced_motion();
                        let _ = s.save_settings();
                    },
                    t,
                ),
                t,
            ))
            .child(setting_row(
                &loc(s, "减少透明效果", "Reduce transparency"),
                &loc(
                    s,
                    "使用更不透明的界面表面",
                    "Use more opaque interface surfaces",
                ),
                toggle_btn(
                    "settings-toggle-reduced-transparency",
                    reduced_transparency,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        s.settings.reduced_transparency = !reduced_transparency;
                        let _ = s.save_settings();
                    },
                    t,
                ),
                t,
            ))
            .child(setting_row(
                &loc(s, "增强对比度", "Increase contrast"),
                &loc(
                    s,
                    "提高边框与文字的对比度",
                    "Increase contrast of borders and text",
                ),
                toggle_btn(
                    "settings-toggle-increased-contrast",
                    increased_contrast,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        s.settings.increased_contrast = !increased_contrast;
                        let _ = s.save_settings();
                    },
                    t,
                ),
                t,
            ))
            .child(setting_row(
                &loc(s, "显示时间戳", "Show timestamps"),
                &loc(
                    s,
                    "在消息与事件旁显示时间",
                    "Show timestamps beside messages and events",
                ),
                toggle_btn(
                    "settings-toggle-show-timestamps",
                    show_timestamps,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        s.settings.show_timestamps = !show_timestamps;
                        let _ = s.save_settings();
                    },
                    t,
                ),
                t,
            ));

        // Demo replay card (developer mode only).
        let current_rate = s
            .demo_config
            .as_ref()
            .map(|cfg| cfg.rate)
            .filter(|rate| *rate >= 1.0)
            .unwrap_or_else(|| s.demo_rate.max(1.0));
        let mut rate_control = row().gap(6.0).items_center();
        for rate in [10.0_f64, 25.0, 50.0, 100.0, 200.0] {
            let selected = (current_rate - rate).abs() < 0.5;
            rate_control = rate_control.child(pill_btn(
                &format!("settings-demo-rate-{:.0}", rate),
                &format!("{:.0}/s", rate),
                selected,
                selected,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.demo_rate = rate;
                    if let Some(cfg) = s.demo_config.as_mut() {
                        cfg.rate = rate;
                    }
                    s.m3_rpc("demo.configure", json!({ "rate": rate }));
                },
                t,
            ));
        }
        let replay_session = s.active_session_id.clone();
        let has_session = replay_session.is_some();
        let mut replay = pill_btn(
            "settings-demo-replay",
            &loc(s, "重放", "Replay"),
            false,
            false,
            true,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                if let Some(session_id) = &replay_session {
                    let _ = s.request_demo_replay(session_id, true);
                    let _ = s.request_demo_state(None);
                }
            },
            t,
        );
        if !has_session {
            replay = replay.opacity(0.45);
        }
        let demo_info = if let Some(result) = &s.demo_last_replay {
            Some(format!(
                "{} · {} chunks · {} lines · {:.1}s",
                if result.started {
                    loc(s, "已开始", "started")
                } else {
                    loc(s, "未开始", "not started")
                },
                result.total_chunks,
                result.total_lines,
                result.estimated_duration_ms as f64 / 1000.0
            ))
        } else if let Some(cfg) = &s.demo_config {
            Some(format!(
                "rate {:.0}/s · chunk {} · {}",
                cfg.rate,
                cfg.chunk_chars,
                if cfg.paused {
                    loc(s, "已暂停", "paused")
                } else {
                    loc(s, "运行中", "running")
                }
            ))
        } else {
            Some(format!(
                "rate {:.0}/s · chunk {}",
                current_rate, s.demo_chunk_chars
            ))
        };
        let mut demo_card = card(t)
            .key("settings-demo")
            .child(text("Demo").font(ty.base_medium).color(t.foreground))
            .child(setting_row(
                &loc(s, "回放速率", "Replay rate"),
                &loc(
                    s,
                    "演示会话的事件回放速度",
                    "Event replay speed for demo sessions",
                ),
                rate_control,
                t,
            ))
            .child(setting_row(
                &loc(s, "重放当前会话", "Replay current session"),
                &loc(s, "重新播放当前演示会话", "Replay the current demo session"),
                replay,
                t,
            ));
        if let Some(line) = demo_info {
            demo_card = demo_card.child(text(line).font(ty.xs).color(t.foreground_subtle).wrap());
        }
        if !has_session {
            demo_card = demo_card.child(
                text(loc(s, "选择一个会话后可重放", "Select a session to replay"))
                    .font(ty.xs)
                    .color(t.foreground_subtle),
            );
        }

        // Bridge diagnostics card (developer mode only).
        let (status_label, status_tone) = match s.connection.status {
            BridgeStatus::Ready => (loc(s, "已连接", "Connected"), BadgeTone::Success),
            BridgeStatus::Failed => (loc(s, "连接失败", "Failed"), BadgeTone::Danger),
            BridgeStatus::Exited => (loc(s, "已退出", "Exited"), BadgeTone::Warning),
            BridgeStatus::Disconnected => (loc(s, "未连接", "Offline"), BadgeTone::Neutral),
        };
        let mode_text = s
            .connection
            .mode
            .as_ref()
            .map(|mode| format!("{:?}", mode).to_ascii_lowercase())
            .unwrap_or_else(|| "no-bridge".to_string());
        let pid_text = s
            .connection
            .info
            .as_ref()
            .map(|info| info.pid.to_string())
            .or_else(|| {
                s.bridge
                    .as_ref()
                    .and_then(|bridge| bridge.pid())
                    .map(|pid| pid.to_string())
            })
            .unwrap_or_else(|| "-".to_string());
        let rss_text = format_bytes(s.perf_stats.rss_bytes);
        let meta_text = match &s.connection.info {
            Some(info) => format!(
                "bridge {} · zcode {} · protocol v{}",
                info.bridge_version, info.zcode_version, info.protocol_version
            ),
            None => loc(s, "桥接信息尚未就绪", "Bridge info not available yet"),
        };
        let stats_text = format!(
            "req {} · ok {} · err {} · events {}",
            s.connection.requests_sent,
            s.connection.responses_ok,
            s.connection.responses_err,
            s.connection.events_received
        );
        let mut diagnostics = card(t)
            .key("settings-connection")
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(loc(s, "桥接诊断", "Bridge diagnostics"))
                            .font(ty.base_medium)
                            .color(t.foreground)
                            .grow(1.0),
                    )
                    .child(badge(&status_label, status_tone, t)),
            )
            .child(kv_line("PID", &pid_text, true, t))
            .child(kv_line("RSS", &rss_text, true, t))
            .child(kv_line(&loc(s, "模式", "Mode"), &mode_text, true, t))
            .child(kv_line(&loc(s, "桥接信息", "Bridge"), &meta_text, false, t))
            .child(kv_line(&loc(s, "统计", "Stats"), &stats_text, true, t));
        let mut errors = Vec::new();
        if let Some(err) = s
            .connection
            .last_error
            .as_ref()
            .filter(|err| !err.message.trim().is_empty() || !err.code.trim().is_empty())
        {
            errors.push(if err.code.trim().is_empty() {
                err.message.clone()
            } else {
                format!("{}: {}", err.code, err.message)
            });
        }
        if let Some(err) = &s.last_error {
            let line = if err.code.trim().is_empty() {
                err.message.clone()
            } else {
                format!("{}: {}", err.code, err.message)
            };
            if !line.trim().is_empty() {
                errors.push(line);
            }
        }
        if let Some(err) = &s.connection.fatal_error {
            let line = if err.code.trim().is_empty() {
                err.message.clone()
            } else {
                format!("{}: {}", err.code, err.message)
            };
            if !line.trim().is_empty() {
                errors.push(line);
            }
        }
        for line in errors {
            diagnostics =
                diagnostics.child(text(line).font(ty.sm).color(t.destructive).wrap_anywhere());
        }
        let stderr_tail = &s.connection.stderr_tail;
        let mut stderr_lines = col().w_full().gap(2.0);
        if stderr_tail.is_empty() {
            stderr_lines = stderr_lines.child(
                text(loc(s, "无 stderr 输出", "No stderr output"))
                    .font(ty.xs)
                    .color(t.foreground_subtle),
            );
        } else {
            let start = stderr_tail.len().saturating_sub(12);
            for (offset, line) in stderr_tail[start..].iter().enumerate() {
                stderr_lines = stderr_lines.child(
                    text(line.clone())
                        .key(format!("settings-stderr-line-{}", start + offset))
                        .font(ty.mono_sm)
                        .color(t.foreground_subtle)
                        .truncate()
                        .w_full(),
                );
            }
        }
        let stderr_box = col()
            .key("settings-stderr-box")
            .w_full()
            .max_h(112.0)
            .min_h(36.0)
            .padding(8.0)
            .fill(t.background)
            .border(0.5, t.border)
            .radius(8.0)
            .scroll(ScrollSpec::default())
            .child(stderr_lines)
            .scroll_bar(k);
        diagnostics = diagnostics.child(
            text(loc(s, "诊断日志（stderr 尾）", "Diagnostics (stderr tail)"))
                .font(ty.sm_medium)
                .color(t.foreground_subtle),
        );
        diagnostics = diagnostics.child(stderr_box);
        root = root
            .child(developer_card)
            .child(demo_card)
            .child(diagnostics);
    } else {
        root = root.child(developer_card);
    }
    root
}

// ── Browser ─────────────────────────────────────────────────────────────────

fn browser_view(s: &AppState, t: &ZCodeTokens, _k: &Kit) -> El {
    let ty = t.typography();
    let current_browser = {
        let raw = s
            .official_str("browserUseDefaultBrowser")
            .trim()
            .to_string();
        if raw.is_empty() {
            "iab".to_string()
        } else {
            raw
        }
    };
    let browser_choices = [
        ("iab", loc(s, "内置", "Built-in")),
        ("chrome", "Chrome".to_string()),
        ("edge", "Edge".to_string()),
    ];
    let mut browser_control = row().gap(6.0).items_center();
    for (value, label) in browser_choices {
        let selected = current_browser == value;
        browser_control = browser_control.child(pill_btn(
            &format!("settings-browser-default-{}", value),
            &label,
            selected,
            selected,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                patch_official(s, tx, json!({ "browserUseDefaultBrowser": value }));
            },
            t,
        ));
    }
    let insecure = s.official_bool("embeddedBrowserAllowInsecureCertificates", false);
    let prefs_card = card(t)
        .child(
            text(loc(s, "浏览器偏好", "Browser preferences"))
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(setting_row(
            &loc(s, "默认浏览器", "Default browser"),
            &loc(
                s,
                "Browser Use 打开网页时使用的浏览器",
                "Browser used by Browser Use when opening pages",
            ),
            browser_control,
            t,
        ))
        .child(setting_row(
            &loc(s, "忽略 HTTPS 证书错误", "Ignore HTTPS certificate errors"),
            &loc(
                s,
                "仅对内置浏览器生效，忽略无效证书",
                "Applies to the built-in browser only; ignores invalid certificates",
            ),
            toggle_btn(
                "settings-browser-insecure-certs",
                insecure,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(
                        s,
                        tx,
                        json!({ "embeddedBrowserAllowInsecureCertificates": !insecure }),
                    );
                },
                t,
            ),
            t,
        ));

    let status = &s.browser_ext;
    let (status_label, status_tone) = if status.running && status.connected {
        (
            loc(s, "运行中 · 扩展已连接", "Running · extension connected"),
            BadgeTone::Success,
        )
    } else if status.running {
        (
            loc(
                s,
                "运行中 · 等待扩展连接",
                "Running · waiting for extension",
            ),
            BadgeTone::Warning,
        )
    } else {
        (loc(s, "未运行", "Stopped"), BadgeTone::Neutral)
    };
    let port_label = status
        .port
        .map(|port| {
            format!(
                "{}:{}",
                status
                    .host
                    .as_deref()
                    .filter(|host| !host.trim().is_empty())
                    .unwrap_or("127.0.0.1"),
                port
            )
        })
        .unwrap_or_else(|| "-".to_string());
    let extension_dir = status
        .extension_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(ToOwned::to_owned);
    let version_label = status
        .extension_version
        .clone()
        .filter(|version| !version.trim().is_empty())
        .unwrap_or_else(|| "-".to_string());
    let open_dir_path = extension_dir.clone();
    let mut buttons = row()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(pill_btn(
            "settings-browser-start",
            &loc(s, "启动", "Start"),
            false,
            true,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                let _ = s.request_browser_ext_start();
            },
            t,
        ))
        .child(pill_btn(
            "settings-browser-stop",
            &loc(s, "停止", "Stop"),
            false,
            false,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                let _ = s.request_browser_ext_stop();
            },
            t,
        ))
        .child(pill_btn(
            "settings-browser-refresh",
            &loc(s, "刷新", "Refresh"),
            false,
            false,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                let _ = s.request_browser_ext_status();
                let _ = s.request_browser_ext_tabs();
                let _ = s.request_browser_ext_describe();
            },
            t,
        ));
    let mut open_dir_btn = pill_btn(
        "settings-browser-open-dir",
        &loc(s, "打开扩展目录", "Open extension folder"),
        false,
        false,
        false,
        move |_s: &mut AppState, tx: &mut Tx| {
            if let Some(path) = &open_dir_path {
                let _ = tx.open_path(std::path::Path::new(path));
            }
        },
        t,
    );
    if extension_dir.is_none() {
        open_dir_btn = open_dir_btn.opacity(0.45);
    }
    buttons = buttons.child(open_dir_btn);

    let mut bridge_card = card(t)
        .key("settings-browser")
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(loc(s, "Chrome 扩展桥", "Chrome extension bridge"))
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .grow(1.0),
                )
                .child(badge(&status_label, status_tone, t)),
        )
        .child(kv_line(&loc(s, "端口", "Port"), &port_label, true, t))
        .child(kv_line(
            &loc(s, "扩展版本", "Extension"),
            &version_label,
            true,
            t,
        ))
        .child(kv_line(
            &loc(s, "扩展目录", "Extension folder"),
            extension_dir.as_deref().unwrap_or(&loc(
                s,
                "启动后显示（随运行时解压）",
                "Shown after start (extracted with the runtime)",
            )),
            true,
            t,
        ))
        .child(buttons);
    if let Some(err) = status.error.as_ref().filter(|err| !err.trim().is_empty()) {
        bridge_card = bridge_card.child(
            text(err.clone())
                .font(ty.sm)
                .color(t.destructive)
                .wrap_anywhere(),
        );
    }
    let tab_count = status.tabs.len();
    bridge_card = bridge_card.child(
        text(format!(
            "{} · {}",
            loc(s, "已连接标签页", "Connected tabs"),
            tab_count
        ))
        .font(ty.sm_medium)
        .color(t.foreground_subtle),
    );
    if status.tabs.is_empty() {
        bridge_card = bridge_card.child(
            text(loc(s, "暂无已连接标签页", "No connected tabs yet"))
                .font(ty.sm)
                .color(t.foreground_subtle),
        );
    } else {
        let mut tabs_col = col().key("settings-browser-tabs").w_full().gap(4.0);
        for tab in status.tabs.iter().take(8) {
            let mut line = row().w_full().items_center().gap(6.0).child(
                text(tab.title.clone())
                    .font(ty.sm_medium)
                    .color(t.foreground)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
            if tab.active {
                line = line.child(badge(&loc(s, "当前", "Active"), BadgeTone::Accent, t));
            }
            if tab.attached.unwrap_or(false) {
                line = line.child(badge(&loc(s, "已附加", "Attached"), BadgeTone::Neutral, t));
            }
            tabs_col = tabs_col.child(
                col()
                    .key(format!("settings-browser-tab-{}", tab.id))
                    .w_full()
                    .gap(1.0)
                    .padding(8.0)
                    .radius(8.0)
                    .fill(t.background)
                    .border(0.5, t.border)
                    .child(line)
                    .child(
                        text(tab.url.clone())
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .truncate()
                            .w_full(),
                    ),
            );
        }
        if tab_count > 8 {
            tabs_col = tabs_col.child(
                text(format!("+{}", tab_count - 8))
                    .font(ty.xs)
                    .color(t.foreground_subtle),
            );
        }
        bridge_card = bridge_card.child(tabs_col);
    }
    bridge_card = bridge_card.child(
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(format!(
                    "{} · {}",
                    loc(s, "浏览器后端", "Browser backends"),
                    s.browser_connected_count
                ))
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .grow(1.0),
            )
            .child(badge(
                &if s.browser_connected_count > 0 {
                    loc(s, "已连接", "Connected")
                } else {
                    loc(s, "未连接", "Offline")
                },
                if s.browser_connected_count > 0 {
                    BadgeTone::Success
                } else {
                    BadgeTone::Neutral
                },
                t,
            )),
    );
    if s.browser_backends.is_empty() {
        bridge_card = bridge_card.child(
            text(loc(
                s,
                "暂无浏览器后端描述符",
                "No browser backend descriptors yet",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
    } else {
        let mut backends_col = col().key("settings-browser-backends").w_full().gap(4.0);
        for desc in &s.browser_backends {
            let name = desc
                .name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| desc.id.clone());
            let mut line = row().w_full().items_center().gap(6.0).child(
                text(name)
                    .font(ty.sm_medium)
                    .color(t.foreground)
                    .grow(1.0)
                    .truncate(),
            );
            if let Some(kind) = desc
                .backend_type
                .as_deref()
                .filter(|kind| !kind.trim().is_empty())
            {
                line = line.child(badge(kind, BadgeTone::Accent, t));
            }
            if let Some(generation) = desc.generation {
                line = line.child(
                    text(format!("gen {}", generation))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                );
            }
            backends_col = backends_col.child(
                col()
                    .key(format!("settings-browser-backend-{}", desc.id))
                    .w_full()
                    .gap(1.0)
                    .padding(8.0)
                    .radius(8.0)
                    .fill(t.background)
                    .border(0.5, t.border)
                    .child(line)
                    .child(
                        text(desc.id.clone())
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .truncate()
                            .w_full(),
                    ),
            );
        }
        bridge_card = bridge_card.child(backends_col);
    }

    col()
        .key("settings-browser-section")
        .w_full()
        .gap(16.0)
        .child(section_header(
            &loc(s, "浏览器控制", "Browser"),
            &loc(
                s,
                "默认浏览器、HTTPS 证书设置与 Chrome 扩展桥接",
                "Default browser, HTTPS certificate settings, and Chrome extension bridge",
            ),
            t,
        ))
        .child(prefs_card)
        .child(bridge_card)
}

// ── Computer Use ────────────────────────────────────────────────────────────

fn computer_use_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let cua_data = first_data(s, &["cua", "cua.status"]);
    let cua = cua_data
        .filter(|value| value.get("available").is_some() || value.get("supported").is_some());
    let restart_result = first_data(s, &["cuaRestart", "cua.restartHelper"]);
    let cua_loading = loading_any(s, &["cua.status", "cua"]);
    let cua_error = error_any(s, &["cua.status", "cua"]);
    let mut status_card = card(t).key("settings-computer-use-status").child(
        row()
            .key("settings-cua-status-header")
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(loc(s, "电脑操作状态", "Computer Use status"))
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .grow(1.0),
            )
            .child(icon_btn(
                "settings-cua-refresh",
                &icons::REFRESH_CW,
                &loc(s, "重新检测", "Refresh"),
                |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.m3_rpc("cua.status", json!({}));
                },
                t,
            )),
    );
    if let Some(err) = cua_error.clone() {
        status_card = status_card.child(error_box(&err, t).key("settings-cua-status-error"));
    }
    if let Some(value) = cua {
        let available = val_bool(value, "available", false);
        if !available {
            status_card = status_card.child(
                text(loc(
                    s,
                    "当前环境不支持或未提供电脑操作服务。",
                    "Computer Use is unavailable in this environment.",
                ))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap()
                .key("settings-cua-unavailable"),
            );
            let raw_error = val_str(value, "error");
            if !raw_error.trim().is_empty() {
                status_card = status_card.child(
                    text(raw_error.to_string())
                        .font(ty.sm)
                        .color(t.destructive)
                        .wrap_anywhere()
                        .key("settings-cua-raw-error"),
                );
            }
        } else {
            let supported = val_bool(value, "supported", true);
            let accessibility = val_str(value, "accessibility").to_string();
            let screen_recording = val_str(value, "screenRecording").to_string();
            let error = val_str(value, "error").to_string();
            let availability_label = if supported {
                loc(s, "可用", "Available")
            } else {
                loc(s, "不支持", "Unsupported")
            };
            let accessibility_label = if accessibility.trim().is_empty() {
                loc(s, "未知", "Unknown")
            } else {
                accessibility.clone()
            };
            let screen_recording_label = if screen_recording.trim().is_empty() {
                loc(s, "未知", "Unknown")
            } else {
                screen_recording.clone()
            };
            status_card = status_card
                .child(
                    kv_line(
                        &loc(s, "可用性", "Availability"),
                        &availability_label,
                        false,
                        t,
                    )
                    .key("settings-cua-availability"),
                )
                .child(
                    kv_line(
                        &loc(s, "辅助功能权限", "Accessibility permission"),
                        &accessibility_label,
                        false,
                        t,
                    )
                    .key("settings-cua-accessibility"),
                )
                .child(
                    kv_line(
                        &loc(s, "屏幕录制权限", "Screen recording permission"),
                        &screen_recording_label,
                        false,
                        t,
                    )
                    .key("settings-cua-screen-recording"),
                );
            if !error.trim().is_empty() {
                status_card = status_card.child(
                    text(error)
                        .font(ty.sm)
                        .color(t.destructive)
                        .wrap_anywhere()
                        .key("settings-cua-error"),
                );
            }
        }
    } else if cua_loading {
        status_card = status_card.child(
            loading_box(
                &loc(s, "正在检测电脑操作状态…", "Checking Computer Use status…"),
                t,
                k,
            )
            .key("settings-cua-loading"),
        );
    } else {
        status_card = status_card.child(
            text(loc(
                s,
                "尚未检测电脑操作状态",
                "Computer Use status has not been checked yet",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle)
            .key("settings-cua-not-checked"),
        );
    }
    let restart_loading = loading_any(s, &["cua.restartHelper", "cuaRestart"]);
    let mut restart_row = row()
        .key("settings-cua-restart-row")
        .w_full()
        .items_center()
        .gap(8.0);
    restart_row = restart_row.child(pill_btn(
        "settings-cua-restart-helper",
        &loc(s, "重启辅助程序", "Restart helper"),
        false,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.m3_rpc("cua.restartHelper", json!({}));
        },
        t,
    ));
    if restart_loading {
        restart_row = restart_row.child(
            text(loc(s, "正在重启…", "Restarting…"))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .key("settings-cua-restart-status"),
        );
    } else if let Some(result) = restart_result {
        let ok = val_bool(result, "ok", false);
        let message = val_str(result, "message");
        let label = if message.trim().is_empty() {
            if ok {
                loc(s, "辅助程序已重启", "Helper restarted")
            } else {
                loc(s, "重启辅助程序失败", "Failed to restart helper")
            }
        } else {
            message.to_string()
        };
        restart_row = restart_row.child(
            text(label)
                .font(ty.sm)
                .color(if ok { t.success } else { t.destructive })
                .wrap()
                .key("settings-cua-restart-status"),
        );
    }
    status_card = status_card.child(restart_row);
    if let Some(err) = error_any(s, &["cua.restartHelper", "cuaRestart"]) {
        status_card = status_card.child(
            text(err)
                .font(ty.sm)
                .color(t.destructive)
                .wrap_anywhere()
                .key("settings-cua-restart-error"),
        );
    }

    let hidden = s.official_bool("computerUseComposerEntryHidden", true);
    let hide_card = card(t)
        .key("settings-computer-use-entry")
        .child(setting_row(
            &loc(
                s,
                "隐藏输入框电脑操作入口",
                "Hide composer Computer Use entry",
            ),
            &loc(
                s,
                "在消息输入框中隐藏电脑操作快捷入口",
                "Hide the Computer Use shortcut entry in the message composer",
            ),
            toggle_btn(
                "settings-toggle-cua-composer-entry-hidden",
                hidden,
                move |s: &mut AppState, tx: &mut Tx| {
                    patch_official(s, tx, json!({ "computerUseComposerEntryHidden": !hidden }));
                },
                t,
            ),
            t,
        ));

    col()
        .key("settings-computer-use")
        .w_full()
        .gap(16.0)
        .child(section_header(
            &loc(s, "电脑控制", "Computer Use"),
            &loc(
                s,
                "系统权限状态、辅助程序重启与输入框入口设置",
                "System permission status, helper restart, and composer entry settings",
            ),
            t,
        ))
        .child(status_card)
        .child(hide_card)
}

// ── Remote Devices ──────────────────────────────────────────────────────────

fn remote_devices_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let snapshot = first_data(s, &["remoteDevices", "remoteDevices.snapshot"]);
    let loading = loading_any(s, &["remoteDevices.snapshot", "remoteDevices"]);
    let error = error_any(s, &["remoteDevices.snapshot", "remoteDevices"]);
    let mut data_card = card(t).key("settings-remote-devices-data").child(
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(loc(s, "远程设备", "Remote devices"))
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .grow(1.0),
            )
            .child(icon_btn(
                "settings-remote-devices-refresh",
                &icons::REFRESH_CW,
                &loc(s, "刷新", "Refresh"),
                |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.m3_rpc("remoteDevices.snapshot", json!({}));
                },
                t,
            )),
    );
    if let Some(err) = error.clone() {
        data_card = data_card.child(error_box(&err, t));
    }
    if let Some(value) = snapshot {
        let available = val_bool(value, "available", false);
        if !available {
            data_card = data_card.child(host_only_box(s, "远程设备", "Remote devices", t));
        } else {
            let servers = value
                .get("servers")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if servers.is_empty() {
                data_card = data_card.child(empty_box(
                    &loc(s, "暂无远程设备", "No remote devices"),
                    &loc(
                        s,
                        "添加或连接远程设备后会显示在这里。",
                        "Connected remote devices will appear here.",
                    ),
                    t,
                ));
            } else {
                for (index, server) in servers.iter().enumerate() {
                    let id = val_str(server, "id");
                    let name = {
                        let name = val_str(server, "name");
                        if name.trim().is_empty() {
                            if id.trim().is_empty() {
                                format!("Device {}", index + 1)
                            } else {
                                id.to_string()
                            }
                        } else {
                            name.to_string()
                        }
                    };
                    let status = val_str(server, "status").to_string();
                    let host = val_str(server, "host").to_string();
                    let profiles = server
                        .get("profiles")
                        .and_then(Value::as_array)
                        .map(|list| {
                            list.iter()
                                .filter_map(|profile| {
                                    profile
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .or_else(|| profile.as_str())
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    let mut entry = row().w_full().items_center().gap(8.0).child(
                        text(name)
                            .font(ty.base_medium)
                            .color(t.foreground)
                            .grow(1.0)
                            .truncate(),
                    );
                    if !status.trim().is_empty() {
                        entry = entry.child(badge(&status, status_tone(&status), t));
                    }
                    let mut detail_lines = col().w_full().gap(2.0).child(entry);
                    if !host.trim().is_empty() {
                        detail_lines = detail_lines.child(
                            text(format!("{} · {}", loc(s, "主机", "Host"), host))
                                .font(ty.xs)
                                .color(t.foreground_subtle)
                                .wrap_anywhere(),
                        );
                    }
                    if !profiles.trim().is_empty() {
                        detail_lines = detail_lines.child(
                            text(format!("{}: {}", loc(s, "配置", "Profiles"), profiles))
                                .font(ty.xs)
                                .color(t.foreground_subtle)
                                .wrap_anywhere(),
                        );
                    }
                    data_card = data_card.child(
                        col()
                            .key(format!("settings-remote-device-{}", id))
                            .w_full()
                            .gap(2.0)
                            .padding(10.0)
                            .radius(10.0)
                            .fill(t.background)
                            .border(0.5, t.border)
                            .child(detail_lines),
                    );
                }
            }
        }
    } else if loading {
        data_card = data_card.child(loading_box(
            &loc(s, "正在检测远程设备…", "Checking remote devices…"),
            t,
            k,
        ));
    } else {
        data_card = data_card.child(
            text(loc(
                s,
                "尚未获取远程设备状态，点击刷新重试。",
                "Remote device status is not loaded yet; refresh to retry.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
    }

    let hide_names = local_bool(s, "hideProjectDeviceNames", false);
    let hide_card = card(t)
        .key("settings-remote-devices-prefs")
        .child(setting_row(
            &loc(s, "隐藏项目行设备名", "Hide device names in project rows"),
            &loc(
                s,
                "在项目列表中隐藏远程设备名称",
                "Hide remote device names in project rows",
            ),
            toggle_btn(
                "settings-toggle-hide-project-device-names",
                hide_names,
                move |s: &mut AppState, tx: &mut Tx| {
                    set_local_pref(s, tx, "hideProjectDeviceNames", json!(!hide_names));
                },
                t,
            ),
            t,
        ));

    col()
        .key("settings-remote-devices")
        .w_full()
        .gap(16.0)
        .child(section_header(
            &loc(s, "远程设备", "Remote Devices"),
            &loc(
                s,
                "查看连接到本机的远程设备与项目显示偏好",
                "Inspect remote devices connected to this host and project display preferences",
            ),
            t,
        ))
        .child(data_card)
        .child(hide_card)
}

// ── Shortcuts ───────────────────────────────────────────────────────────────

fn shortcut_overrides(s: &AppState) -> Value {
    match s.official_settings.get("shortcutBindings") {
        Some(value) if value.is_object() => value.clone(),
        _ => json!({}),
    }
}

fn shortcut_has_overrides(s: &AppState) -> bool {
    shortcut_overrides(s)
        .as_object()
        .is_some_and(|object| !object.is_empty())
}

fn shortcut_rebind_label(s: &AppState, command_label: &str) -> String {
    if is_zh(s) {
        format!("重新录制「{command_label}」快捷键")
    } else {
        format!("Rebind shortcut for \"{command_label}\"")
    }
}

fn shortcut_clear_label(s: &AppState, command_label: &str) -> String {
    if is_zh(s) {
        format!("清除「{command_label}」快捷键")
    } else {
        format!("Clear shortcut for \"{command_label}\"")
    }
}

fn shortcut_restore_label(s: &AppState, command_label: &str) -> String {
    if is_zh(s) {
        format!("恢复「{command_label}」的默认快捷键")
    } else {
        format!("Restore default shortcut for \"{command_label}\"")
    }
}

fn shortcut_occupied_message(s: &AppState, owner_id: &str) -> String {
    let owner_name = crate::shortcuts::find_command(owner_id)
        .map(|command| loc(s, command.label_zh, command.label_en))
        .unwrap_or_else(|| owner_id.to_string());
    if is_zh(s) {
        format!("已被「{owner_name}」占用")
    } else {
        format!("Already used by \"{owner_name}\"")
    }
}

fn shortcut_persist(s: &mut AppState, tx: &mut Tx, next: Value) {
    if s.m3.shortcut_saving {
        return;
    }
    tx.instant();
    s.m3.shortcut_recording = None;
    s.m3.shortcut_save_failed = false;
    s.m3.data
        .insert("shortcutResetConfirm".to_string(), json!(false));
    s.m3.data.remove("shortcutNotice");
    if let Some(object) = s.official_settings.as_object_mut() {
        object.insert("shortcutBindings".to_string(), next.clone());
    } else {
        s.official_settings = json!({ "shortcutBindings": next.clone() });
    }
    s.m3.shortcut_saving = true;
    let error_before = s
        .last_error
        .as_ref()
        .map(|error| format!("{}:{}", error.code, error.message));
    s.patch_shared_settings(json!({ "shortcutBindings": next }));
    let error_after = s
        .last_error
        .as_ref()
        .map(|error| format!("{}:{}", error.code, error.message));
    let sync_failed = s
        .last_error
        .as_ref()
        .is_some_and(|error| error.code == "settings.update_failed")
        && error_after != error_before;
    if sync_failed {
        s.m3.shortcut_saving = false;
        s.m3.shortcut_save_failed = true;
    } else if s.scene_mode || matches!(s.connection.status, BridgeStatus::Disconnected) {
        s.m3.shortcut_saving = false;
    }
}

fn shortcut_begin_recording(
    s: &mut AppState,
    tx: &mut Tx,
    command_id: &'static str,
    binding_index: Option<usize>,
) {
    if s.m3.shortcut_saving {
        return;
    }
    s.m3.shortcut_key_search_armed = false;
    s.m3.data
        .insert("shortcutResetConfirm".to_string(), json!(false));
    s.m3.shortcut_recording = Some(ShortcutRecording {
        command_id: command_id.to_string(),
        binding_index,
        preview: None,
        error: None,
        conflict_binding: None,
        conflict_owner: None,
    });
    tx.instant();
    tx.focus_when_shown("settings-shortcut-recorder", false);
}

fn shortcut_cancel_recording(s: &mut AppState, tx: &mut Tx) {
    s.m3.shortcut_recording = None;
    tx.instant();
}

fn shortcut_unassign_bindings(s: &mut AppState, tx: &mut Tx, command_id: &str) {
    if s.m3.shortcut_saving {
        return;
    }
    let overrides = shortcut_overrides(s);
    let next = crate::shortcuts::build_overrides_after_unassign(&overrides, command_id);
    shortcut_persist(s, tx, next);
}

fn shortcut_restore_default(s: &mut AppState, tx: &mut Tx, command_id: &str) {
    if s.m3.shortcut_saving {
        return;
    }
    let overrides = shortcut_overrides(s);
    match crate::shortcuts::build_overrides_after_clear(&overrides, command_id) {
        Ok(next) => shortcut_persist(s, tx, next),
        Err(owner_id) => {
            let message = shortcut_occupied_message(s, owner_id);
            s.m3.data
                .insert("shortcutNotice".to_string(), json!(message));
            tx.instant();
        }
    }
}

fn shortcut_steal_binding(
    s: &mut AppState,
    tx: &mut Tx,
    command_id: String,
    binding_index: Option<usize>,
    binding: String,
) {
    if s.m3.shortcut_saving {
        return;
    }
    let overrides = shortcut_overrides(s);
    let next = crate::shortcuts::build_overrides_after_steal(
        &overrides,
        &command_id,
        binding_index,
        &binding,
    );
    shortcut_persist(s, tx, next);
}

fn shortcut_recording_on_binding(s: &mut AppState, tx: &mut Tx, binding: String) {
    let Some(recording) = s.m3.shortcut_recording.clone() else {
        return;
    };
    let mac = crate::shortcuts::is_mac();
    let overrides = shortcut_overrides(s);
    let preview = crate::shortcuts::format_binding_label(&binding, mac);
    let effective = crate::shortcuts::resolve_effective_bindings(&overrides);
    let own = effective
        .get(recording.command_id.as_str())
        .cloned()
        .unwrap_or_default();
    let duplicate = own.iter().enumerate().any(|(index, existing)| {
        Some(index) != recording.binding_index
            && crate::shortcuts::is_same_binding(existing, &binding)
    });
    if duplicate {
        let mut updated = recording;
        updated.preview = Some(preview);
        updated.error = Some(loc(
            s,
            "该组合已绑定到此命令",
            "Already bound to this command",
        ));
        updated.conflict_binding = None;
        updated.conflict_owner = None;
        s.m3.shortcut_recording = Some(updated);
        tx.instant();
        return;
    }
    match crate::shortcuts::check_conflict(&recording.command_id, &binding, &overrides, mac) {
        crate::shortcuts::ConflictResult::None | crate::shortcuts::ConflictResult::Duplicate => {
            let next = crate::shortcuts::build_overrides_after_replace(
                &overrides,
                &recording.command_id,
                recording.binding_index,
                &binding,
            );
            shortcut_persist(s, tx, next);
        }
        crate::shortcuts::ConflictResult::Reserved => {
            let mut updated = recording;
            updated.preview = Some(preview);
            updated.error = Some(loc(
                s,
                "该组合为系统保留键位",
                "This combination is reserved by the system",
            ));
            updated.conflict_binding = None;
            updated.conflict_owner = None;
            s.m3.shortcut_recording = Some(updated);
            tx.instant();
        }
        crate::shortcuts::ConflictResult::Occupied { owner_id } => {
            let message = shortcut_occupied_message(s, owner_id);
            let mut updated = recording;
            updated.preview = Some(preview);
            updated.error = Some(message);
            updated.conflict_binding = Some(binding);
            updated.conflict_owner = Some(owner_id.to_string());
            s.m3.shortcut_recording = Some(updated);
            tx.instant();
        }
    }
}

fn shortcut_recording_handle_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(recording) = s.m3.shortcut_recording.clone() else {
        return false;
    };
    if ev.key == Key::Escape {
        shortcut_cancel_recording(s, tx);
        return true;
    }
    if ev.key == Key::Backspace {
        let command_id = recording.command_id.clone();
        let overrides = shortcut_overrides(s);
        match crate::shortcuts::build_overrides_after_clear(&overrides, &command_id) {
            Ok(next) => shortcut_persist(s, tx, next),
            Err(owner_id) => {
                let message = shortcut_occupied_message(s, owner_id);
                s.m3.shortcut_recording = None;
                s.m3.data
                    .insert("shortcutNotice".to_string(), json!(message));
                tx.instant();
            }
        }
        return true;
    }
    let mac = crate::shortcuts::is_mac();
    match crate::shortcuts::record_shortcut_from_key_event(ev, mac) {
        crate::shortcuts::RecordOutcome::Pending => {
            let mut updated = recording;
            updated.preview = None;
            updated.error = None;
            updated.conflict_binding = None;
            updated.conflict_owner = None;
            s.m3.shortcut_recording = Some(updated);
            tx.instant();
        }
        crate::shortcuts::RecordOutcome::Invalid(error) => {
            let message = match error {
                crate::shortcuts::RecordError::NoModifier => loc(
                    s,
                    "至少需要一个修饰键（Ctrl / Cmd / Alt）",
                    "At least one modifier key is required (Ctrl / Cmd / Alt)",
                ),
                crate::shortcuts::RecordError::UnsupportedKey => {
                    loc(s, "不支持的按键", "Unsupported key")
                }
            };
            let mut updated = recording;
            updated.preview = None;
            updated.error = Some(message);
            updated.conflict_binding = None;
            updated.conflict_owner = None;
            s.m3.shortcut_recording = Some(updated);
            tx.instant();
        }
        crate::shortcuts::RecordOutcome::Binding(binding) => {
            shortcut_recording_on_binding(s, tx, binding);
        }
    }
    true
}

fn shortcut_key_search_handle_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.m3.shortcut_key_search_armed {
        if s.m3.shortcut_key_search_binding.is_some() && ev.key == Key::Escape {
            s.m3.shortcut_key_search_binding = None;
            tx.instant();
            return true;
        }
        return false;
    }
    if ev.key == Key::Escape {
        s.m3.shortcut_key_search_armed = false;
        tx.instant();
        return true;
    }
    if ev.key == Key::Backspace {
        s.m3.shortcut_key_search_binding = None;
        tx.instant();
        return true;
    }
    let mac = crate::shortcuts::is_mac();
    if let crate::shortcuts::RecordOutcome::Binding(binding) =
        crate::shortcuts::record_shortcut_from_key_event(ev, mac)
    {
        s.m3.shortcut_key_search_binding = Some(binding);
        s.m3.shortcut_key_search_armed = false;
        tx.instant();
    }
    true
}

fn shortcut_kbd_chip(key: String, label: String, brand: bool, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(key)
        .h(20.0)
        .min_w(20.0)
        .px(5.0)
        .items_center()
        .justify_center()
        .radius(4.0)
        .fill(t.surface)
        .border(0.5, t.border)
        .child(
            text(label)
                .font(ty.xs_medium)
                .color(if brand { t.brand } else { t.foreground }),
        )
}

fn small_icon_button(
    key: String,
    icon: &'static rune::Icon,
    label: String,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    row()
        .key(key)
        .size(28.0, 28.0)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(Color::TRANSPARENT)
        .hover(if enabled { t.hover } else { Color::TRANSPARENT })
        .press(if enabled {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label)
        .opacity(if enabled { 1.0 } else { 0.4 })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
        .child(icons::icon_el(icon, 14.0, t.foreground_subtle))
}

fn shortcut_error_text(s: &AppState, recording: &ShortcutRecording) -> Option<String> {
    let error = recording.error.as_deref()?;
    let text = match error {
        "no-modifier" => loc(
            s,
            "至少需要一个修饰键（Ctrl / Cmd / Alt）",
            "At least one modifier key is required (Ctrl / Cmd / Alt)",
        ),
        "unsupported-key" => loc(s, "不支持的按键", "Unsupported key"),
        "duplicate" => loc(s, "该组合已绑定到此命令", "Already bound to this command"),
        "reserved" => loc(
            s,
            "该组合为系统保留键位",
            "This combination is reserved by the system",
        ),
        "occupied" => {
            if let Some(owner) = recording.conflict_owner.as_deref() {
                shortcut_occupied_message(s, owner)
            } else {
                loc(
                    s,
                    "该组合已被其他命令占用",
                    "This combination is already in use",
                )
            }
        }
        other => other.to_string(),
    };
    Some(text)
}

fn shortcut_recorder(
    s: &AppState,
    t: &ZCodeTokens,
    recording: &ShortcutRecording,
    command_label: &str,
) -> El {
    let ty = t.typography();
    let error_text = shortcut_error_text(s, recording);
    let preview_text = recording
        .preview
        .clone()
        .unwrap_or_else(|| loc(s, "按下快捷键…", "Press new combination…"));
    let preview_color = if error_text.is_some() {
        t.destructive
    } else if recording.preview.is_some() {
        t.foreground
    } else {
        t.foreground_subtle
    };
    let mut body = col()
        .key("settings-shortcut-recorder")
        .grow(1.0)
        .min_w(0.0)
        .items_start()
        .gap(6.0)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_key_preview(shortcut_recording_handle_key)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(icons::icon_el(&icons::KEYBOARD, 16.0, t.foreground_subtle))
                .child(
                    row()
                        .key("settings-shortcut-recorder-preview")
                        .h(28.0)
                        .px(8.0)
                        .items_center()
                        .radius(6.0)
                        .fill(t.surface)
                        .border(
                            1.0,
                            if error_text.is_some() {
                                t.destructive
                            } else {
                                t.border
                            },
                        )
                        .child(text(preview_text).font(ty.mono_sm).color(preview_color)),
                )
                .child(
                    text(command_label.to_string())
                        .font(ty.xs)
                        .color(t.foreground_subtlest)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                ),
        );
    if let Some(error) = error_text {
        body = body.child(
            text(error)
                .key(format!("settings-shortcut-error-{}", recording.command_id))
                .font(ty.sm)
                .color(t.destructive)
                .wrap(),
        );
    } else {
        body = body.child(
            text(loc(
                s,
                "Esc 取消 · Backspace 恢复默认 · 冲突后直接重按新组合",
                "Esc to cancel · Backspace to reset · press a new combo after a conflict",
            ))
            .font(ty.xs)
            .color(t.foreground_subtlest)
            .wrap(),
        );
    }
    if let Some(binding) = recording.conflict_binding.clone() {
        let command_id = recording.command_id.clone();
        let binding_index = recording.binding_index;
        let steal_command_id = command_id.clone();
        let steal_binding = binding.clone();
        let steal_key = format!("settings-shortcut-steal-{}", command_id);
        let cancel_key = format!("settings-shortcut-cancel-{}", command_id);
        let steal_btn = action_button(
            &steal_key,
            &loc(s, "替换", "Replace"),
            false,
            !s.m3.shortcut_saving,
            move |s: &mut AppState, tx: &mut Tx| {
                shortcut_steal_binding(
                    s,
                    tx,
                    steal_command_id.clone(),
                    binding_index,
                    steal_binding.clone(),
                );
            },
            t,
        );
        let cancel_btn = action_button(
            &cancel_key,
            &loc(s, "取消", "Cancel"),
            false,
            true,
            move |s: &mut AppState, tx: &mut Tx| {
                shortcut_cancel_recording(s, tx);
            },
            t,
        );
        body = body.child(
            col()
                .key(format!("settings-shortcut-conflict-{}", command_id))
                .w_full()
                .min_w(0.0)
                .items_start()
                .gap(6.0)
                .px(8.0)
                .py(6.0)
                .radius(8.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .items_start()
                        .gap(6.0)
                        .child(
                            icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive)
                                .shrink_by(0.0),
                        )
                        .child(
                            text(loc(s, "按键冲突", "Shortcut conflict"))
                                .font(ty.xs_medium)
                                .color(t.destructive)
                                .wrap()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .items_center()
                        .gap(6.0)
                        .flex_wrap()
                        .child(steal_btn)
                        .child(cancel_btn),
                ),
        );
    }
    body
}

fn shortcut_reset_button(s: &AppState, t: &ZCodeTokens, has_overrides: bool) -> El {
    let ty = t.typography();
    let saving = s.m3.shortcut_saving;
    let enabled = !saving && has_overrides;
    let label = if saving {
        loc(s, "保存中…", "Saving…")
    } else {
        loc(s, "全部恢复默认", "Reset all to defaults")
    };
    row()
        .key("settings-shortcut-reset-all")
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover(if enabled { t.hover } else { Color::TRANSPARENT })
        .press(if enabled {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .opacity(if enabled { 1.0 } else { 0.45 })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if !s.m3.shortcut_saving && has_overrides {
                s.m3.data
                    .insert("shortcutResetConfirm".to_string(), json!(true));
                tx.instant();
            }
        })
        .child(icons::icon_el(
            &icons::ROTATE_CCW,
            14.0,
            t.foreground_subtle,
        ))
        .child(text(label).font(ty.sm_medium).color(t.foreground))
}

fn shortcut_search_box(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let armed = s.m3.shortcut_key_search_armed;
    let key_binding = s.m3.shortcut_key_search_binding.clone();
    let mac = crate::shortcuts::is_mac();
    let query_nonempty = !s.m3.shortcuts_search.text.is_empty();
    let mut box_el = row()
        .key("settings-shortcut-search-box")
        .w(300.0)
        .h(32.0)
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .px(8.0)
        .radius(8.0)
        .fill(t.input)
        .border(
            1.0,
            if armed {
                t.border_focus
            } else {
                t.input_border
            },
        )
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(icons::icon_el(&icons::SEARCH, 13.0, t.foreground_subtle));
    if let Some(binding) = key_binding.clone() {
        let parts = crate::shortcuts::format_binding_parts(&binding, mac);
        let mut chips = row().flex_wrap().gap(3.0).items_center();
        for (index, part) in parts.iter().enumerate() {
            chips = chips.child(shortcut_kbd_chip(
                format!("settings-shortcut-key-search-part-{}", index),
                part.clone(),
                true,
                t,
            ));
        }
        let binding_label = crate::shortcuts::format_binding_label(&binding, mac);
        let search_input = row()
            .key("settings-shortcut-search-input")
            .grow(1.0)
            .min_w(0.0)
            .h(28.0)
            .items_center()
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("textbox")
            .label(binding_label)
            .on_key_preview(shortcut_key_search_handle_key)
            .child(chips.key("settings-shortcut-key-search-chip"));
        box_el = box_el.child(search_input);
        box_el = box_el.child(small_icon_button(
            "settings-shortcut-key-search-clear".to_string(),
            &icons::X,
            loc(s, "清除按键搜索", "Clear key search"),
            true,
            move |s: &mut AppState, tx: &mut Tx| {
                s.m3.shortcut_key_search_binding = None;
                s.m3.shortcut_key_search_armed = false;
                tx.instant();
            },
            t,
        ));
    } else if armed {
        let placeholder = loc(
            s,
            "按下要搜索的组合键…",
            "Press a key combination to search…",
        );
        box_el = box_el.child(
            row()
                .key("settings-shortcut-search-input")
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .items_center()
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("textbox")
                .label(placeholder.clone())
                .on_key_preview(shortcut_key_search_handle_key)
                .child(
                    text(placeholder)
                        .font(ty.mono_sm)
                        .color(t.brand)
                        .truncate()
                        .min_w(0.0),
                ),
        );
    } else {
        let input = TextInput::new(&s.m3.shortcuts_search)
            .plain()
            .width(None)
            .placeholder(loc(s, "搜索快捷键", "Search shortcuts"))
            .text_style(ty.sm)
            .on_edit(|s: &mut AppState| &mut s.m3.shortcuts_search)
            .on_change(|_s: &mut AppState, tx: &mut Tx| {
                tx.instant();
            })
            .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                if ev.key == Key::Escape {
                    s.m3.shortcuts_search.replace_text(String::new());
                    tx.instant();
                    true
                } else {
                    false
                }
            })
            .build(k)
            .key("settings-shortcut-search-input")
            .grow(1.0)
            .min_w(0.0);
        box_el = box_el.child(input);
        if query_nonempty {
            box_el = box_el.child(small_icon_button(
                "settings-shortcut-search-clear".to_string(),
                &icons::X,
                loc(s, "清除搜索", "Clear search"),
                true,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.shortcuts_search.replace_text(String::new());
                    tx.instant();
                },
                t,
            ));
        }
    }
    let arm_current = armed;
    box_el = box_el.child(
        row()
            .key("settings-shortcut-key-search")
            .size(24.0, 24.0)
            .shrink_by(0.0)
            .items_center()
            .justify_center()
            .radius(6.0)
            .fill(if arm_current {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .hover(t.hover)
            .press(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(loc(s, "按组合键搜索", "Search by key combination"))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let was_armed = s.m3.shortcut_key_search_armed;
                if !was_armed {
                    s.m3.shortcut_recording = None;
                }
                s.m3.shortcut_key_search_armed = !was_armed;
                tx.instant();
                if !was_armed {
                    tx.focus_when_shown("settings-shortcut-search-input", false);
                }
            })
            .child(icons::icon_el(
                &icons::KEYBOARD,
                14.0,
                if arm_current {
                    t.brand
                } else {
                    t.foreground_subtle
                },
            )),
    );
    box_el
}

fn shortcuts_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mac = crate::shortcuts::is_mac();
    let saving = s.m3.shortcut_saving;
    let overrides = shortcut_overrides(s);
    let effective = crate::shortcuts::resolve_effective_bindings(&overrides);
    let has_overrides = shortcut_has_overrides(s);
    let query = s.m3.shortcuts_search.text.trim().to_lowercase();
    let key_binding = s.m3.shortcut_key_search_binding.clone();
    let visible: Vec<&crate::shortcuts::ShortcutCommand> = crate::shortcuts::COMMANDS
        .iter()
        .filter(|entry| {
            let label = loc(s, entry.label_zh, entry.label_en);
            let matches_text = query.is_empty()
                || entry.id.to_lowercase().contains(query.as_str())
                || label.to_lowercase().contains(query.as_str());
            let matches_key = key_binding.as_ref().is_none_or(|binding| {
                effective.get(entry.id).is_some_and(|bindings| {
                    bindings
                        .iter()
                        .any(|candidate| crate::shortcuts::is_same_binding(candidate, binding))
                })
            });
            matches_text && matches_key
        })
        .collect();

    let reset_button = shortcut_reset_button(s, t, has_overrides);
    let search_box = shortcut_search_box(s, t, k);
    let toolbar = row()
        .key("settings-shortcuts-toolbar")
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .flex_wrap()
        .child(reset_button)
        .child(search_box);

    let mut root = col()
        .key("settings-shortcuts-section")
        .w_full()
        .gap(16.0)
        .child(section_header(
            &loc(s, "键盘快捷键", "Keyboard Shortcuts"),
            "",
            t,
        ))
        .child(toolbar);

    if s.m3.shortcut_save_failed {
        root = root.child(
            row()
                .key("settings-shortcut-save-error")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .radius(10.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .role("alert")
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                .child(
                    text(loc(
                        s,
                        "快捷键保存失败，请重试。",
                        "Failed to save shortcuts. Try again.",
                    ))
                    .font(ty.sm)
                    .color(t.destructive_surface_foreground)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
                ),
        );
    }
    if let Some(notice) =
        s.m3.data
            .get("shortcutNotice")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    {
        root = root.child(
            row()
                .key("settings-shortcut-notice")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .radius(10.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .role("alert")
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                .child(
                    text(notice)
                        .font(ty.sm)
                        .color(t.destructive_surface_foreground)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(small_icon_button(
                    "settings-shortcut-notice-clear".to_string(),
                    &icons::X,
                    loc(s, "关闭提示", "Dismiss notice"),
                    true,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3.data.remove("shortcutNotice");
                        tx.instant();
                    },
                    t,
                )),
        );
    }
    let reset_confirming =
        s.m3.data
            .get("shortcutResetConfirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    if reset_confirming {
        root = root.child(
            col()
                .key("settings-shortcut-reset-confirm-banner")
                .w_full()
                .gap(8.0)
                .padding(12.0)
                .radius(10.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .child(
                    text(loc(s, "恢复全部默认快捷键？", "Reset all shortcuts to defaults?"))
                        .font(ty.base_medium)
                        .color(t.destructive_surface_foreground),
                )
                .child(
                    text(loc(
                        s,
                        "将清除所有自定义键位覆盖，全部命令回到默认绑定。",
                        "This clears all custom keybinding overrides and restores every command to its default binding.",
                    ))
                    .font(ty.sm)
                    .color(t.destructive_surface_foreground)
                    .wrap(),
                )
                .child(
                    row()
                        .items_center()
                        .gap(8.0)
                        .child(pill_btn(
                            "settings-shortcut-reset-confirm",
                            &loc(s, "恢复默认", "Reset defaults"),
                            true,
                            false,
                            true,
                            |s: &mut AppState, tx: &mut Tx| {
                                shortcut_persist(s, tx, json!({}));
                            },
                            t,
                        ))
                        .child(action_button(
                            "settings-shortcut-reset-cancel",
                            &loc(s, "取消", "Cancel"),
                            false,
                            true,
                            |s: &mut AppState, tx: &mut Tx| {
                                s.m3.data.insert(
                                    "shortcutResetConfirm".to_string(),
                                    json!(false),
                                );
                                tx.instant();
                            },
                            t,
                        )),
                ),
        );
    }

    let header_row = row()
        .key("settings-shortcuts-header")
        .w_full()
        .h(36.0)
        .items_center()
        .px(16.0)
        .gap(0.0)
        .fill(t.surface)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(
            text(loc(s, "命令", "Command"))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(loc(s, "按键绑定", "Keybinding"))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(loc(s, "作用域", "Scope"))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w(80.0)
                .shrink_by(0.0),
        )
        .child(
            text(loc(s, "操作", "Actions"))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w(68.0)
                .shrink_by(0.0),
        );

    let mut table = col()
        .key("settings-shortcuts-table")
        .w_full()
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.card)
        .child(header_row);
    if visible.is_empty() {
        let message = if let Some(binding) = key_binding.as_ref() {
            let label = crate::shortcuts::format_binding_label(binding, mac);
            if is_zh(s) {
                format!("没有命令绑定 {label}")
            } else {
                format!("No command is bound to {label}")
            }
        } else {
            loc(s, "没有匹配的命令", "No matching commands")
        };
        table = table.child(
            row()
                .key("settings-shortcut-search-empty")
                .w_full()
                .px(16.0)
                .py(28.0)
                .items_center()
                .justify_center()
                .child(text(message).font(ty.sm).color(t.foreground_subtle)),
        );
    } else {
        for (row_index, entry) in visible.iter().enumerate() {
            let entry = *entry;
            let command_label = loc(s, entry.label_zh, entry.label_en);
            let bindings = effective.get(entry.id).cloned().unwrap_or_else(|| {
                entry
                    .default_bindings
                    .iter()
                    .map(|b| (*b).to_string())
                    .collect()
            });
            let overridden = overrides.get(entry.id).is_some_and(Value::is_array);
            let recording_here =
                s.m3.shortcut_recording
                    .as_ref()
                    .filter(|recording| recording.command_id == entry.id);
            let rebind_label = shortcut_rebind_label(s, &command_label);
            let clear_label = shortcut_clear_label(s, &command_label);
            let scope_label = match entry.scope {
                crate::shortcuts::ShortcutScope::Composer => loc(s, "输入框", "Composer"),
                crate::shortcuts::ShortcutScope::Global => loc(s, "全局", "Global"),
            };
            let mut bindings_col = col()
                .key(format!("settings-shortcut-bindings-{}", entry.id))
                .grow(1.0)
                .min_w(0.0)
                .items_start()
                .gap(6.0);
            let mut recorder_placed = false;
            for (binding_index, binding) in bindings.iter().enumerate() {
                if let Some(recording) = recording_here {
                    if recording.binding_index == Some(binding_index) {
                        bindings_col =
                            bindings_col.child(shortcut_recorder(s, t, recording, &command_label));
                        recorder_placed = true;
                        continue;
                    }
                }
                let parts = crate::shortcuts::format_binding_parts(binding, mac);
                let mut chips = row().flex_wrap().gap(4.0).items_center();
                for (part_index, part) in parts.iter().enumerate() {
                    chips = chips.child(shortcut_kbd_chip(
                        format!(
                            "settings-shortcut-kbd-{}-{}-{}",
                            entry.id, binding_index, part_index
                        ),
                        part.clone(),
                        overridden,
                        t,
                    ));
                }
                let command_id = entry.id;
                let chip_button = row()
                    .key(format!(
                        "settings-shortcut-bind-{}-{}",
                        entry.id, binding_index
                    ))
                    .role("button")
                    .label(rebind_label.clone())
                    .cursor(if saving {
                        Cursor::Default
                    } else {
                        Cursor::Pointer
                    })
                    .focusable(!saving)
                    .focus_ring(2.0, 1.0, t.border_focus)
                    .radius(8.0)
                    .px(2.0)
                    .py(2.0)
                    .fill(Color::TRANSPARENT)
                    .hover(if saving { Color::TRANSPARENT } else { t.hover })
                    .press(if saving {
                        Color::TRANSPARENT
                    } else {
                        t.selected
                    })
                    .opacity(if saving { 0.55 } else { 1.0 })
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if !s.m3.shortcut_saving {
                            shortcut_begin_recording(s, tx, command_id, Some(binding_index));
                        }
                    })
                    .child(chips);
                let edit_button = small_icon_button(
                    format!("settings-shortcut-edit-{}-{}", entry.id, binding_index),
                    &icons::PENCIL,
                    rebind_label.clone(),
                    !saving,
                    move |s: &mut AppState, tx: &mut Tx| {
                        shortcut_begin_recording(s, tx, command_id, Some(binding_index));
                    },
                    t,
                );
                bindings_col = bindings_col.child(
                    row()
                        .key(format!(
                            "settings-shortcut-binding-{}-{}",
                            entry.id, binding_index
                        ))
                        .items_center()
                        .gap(4.0)
                        .child(chip_button)
                        .child(edit_button),
                );
            }
            if let Some(recording) = recording_here {
                if recording.binding_index.is_none() && !recorder_placed {
                    bindings_col =
                        bindings_col.child(shortcut_recorder(s, t, recording, &command_label));
                    recorder_placed = true;
                }
                if !recorder_placed {
                    bindings_col =
                        bindings_col.child(shortcut_recorder(s, t, recording, &command_label));
                }
            }
            if bindings.is_empty() && recording_here.is_none() {
                let command_id = entry.id;
                let unassigned = row()
                    .key(format!("settings-shortcut-bind-{}-unassigned", entry.id))
                    .role("button")
                    .label(rebind_label)
                    .cursor(if saving {
                        Cursor::Default
                    } else {
                        Cursor::Pointer
                    })
                    .focusable(!saving)
                    .focus_ring(2.0, 1.0, t.border_focus)
                    .radius(8.0)
                    .px(2.0)
                    .py(2.0)
                    .hover(if saving { Color::TRANSPARENT } else { t.hover })
                    .press(if saving {
                        Color::TRANSPARENT
                    } else {
                        t.selected
                    })
                    .opacity(if saving { 0.55 } else { 1.0 })
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if !s.m3.shortcut_saving {
                            shortcut_begin_recording(s, tx, command_id, None);
                        }
                    })
                    .child(shortcut_kbd_chip(
                        format!("settings-shortcut-unassigned-chip-{}", entry.id),
                        loc(s, "未分配", "Unassigned"),
                        overridden,
                        t,
                    ));
                bindings_col = bindings_col.child(unassigned);
            }
            let clear_enabled = !saving && !bindings.is_empty();
            let command_id = entry.id;
            let clear_button = small_icon_button(
                format!("settings-shortcut-clear-{}", entry.id),
                &icons::TRASH_2,
                clear_label,
                clear_enabled,
                move |s: &mut AppState, tx: &mut Tx| {
                    shortcut_unassign_bindings(s, tx, command_id);
                },
                t,
            );
            let restore_label = shortcut_restore_label(s, &command_label);
            let restore_button = if overridden {
                Some(small_icon_button(
                    format!("settings-shortcut-restore-{}", entry.id),
                    &icons::ROTATE_CCW,
                    restore_label,
                    !saving,
                    move |s: &mut AppState, tx: &mut Tx| {
                        shortcut_restore_default(s, tx, command_id);
                    },
                    t,
                ))
            } else {
                None
            };
            let mut actions_row = row()
                .key(format!("settings-shortcut-actions-{}", entry.id))
                .w(68.0)
                .shrink_by(0.0)
                .items_center()
                .justify_end()
                .gap(2.0);
            if let Some(button) = restore_button {
                actions_row = actions_row.child(button);
            }
            actions_row = actions_row.child(clear_button);
            let mut row_el = row()
                .key(format!("settings-shortcut-row-{}", entry.id))
                .w_full()
                .items_start()
                .gap(0.0)
                .px(16.0)
                .py(12.0);
            if row_index > 0 {
                row_el = row_el.border_sides([0.5, 0.0, 0.0, 0.0], t.border);
            }
            row_el = row_el
                .child(
                    col()
                        .key(format!("settings-shortcut-command-col-{}", entry.id))
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(command_label)
                                .key(format!("settings-shortcut-command-{}", entry.id))
                                .font(ty.base)
                                .color(t.foreground)
                                .wrap(),
                        ),
                )
                .child(bindings_col)
                .child(
                    col()
                        .key(format!("settings-shortcut-scope-col-{}", entry.id))
                        .w(80.0)
                        .shrink_by(0.0)
                        .child(
                            text(scope_label)
                                .key(format!("settings-shortcut-scope-{}", entry.id))
                                .font(ty.sm)
                                .color(t.foreground_subtle),
                        ),
                )
                .child(actions_row);
            table = table.child(row_el);
        }
    }
    root.child(table)
}

// ── Workspace File Search (.zcodeignore) ────────────────────────────────────

fn active_workspace_path(s: &AppState) -> Option<String> {
    if let Some(sid) = s.active_session_id.as_deref() {
        if let Some(path) = s.session_workspace(sid) {
            if !path.trim().is_empty() {
                return Some(path);
            }
        }
        if let Some(session) = s.session_by_id(sid) {
            if !session.workspace_path.trim().is_empty() {
                return Some(session.workspace_path.clone());
            }
        }
    }
    if let Some(project_id) = s.active_project_id.as_deref() {
        if let Some(project) = s.projects.iter().find(|project| project.id == project_id) {
            if let Some(root) = project
                .primary_root
                .clone()
                .or_else(|| project.roots.first().map(|root| root.root_path.clone()))
            {
                if !root.trim().is_empty() {
                    return Some(root);
                }
            }
        }
    }
    s.projects.iter().find_map(|project| {
        project
            .primary_root
            .clone()
            .or_else(|| project.roots.first().map(|root| root.root_path.clone()))
            .filter(|root| !root.trim().is_empty())
    })
}

fn workspace_file_search_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let workspace = active_workspace_path(s);
    let mut root = col()
        .key("settings-workspace-file-search")
        .w_full()
        .gap(16.0)
        .child(section_header(
            &loc(s, "工作区文件搜索", "Workspace File Search"),
            &loc(
                s,
                "编辑 .zcodeignore，控制工作区文件搜索索引范围",
                "Edit .zcodeignore to control which workspace files are indexed for search",
            ),
            t,
        ));
    let Some(workspace_path) = workspace else {
        return root.child(empty_box(
            &loc(s, "请先打开项目或会话", "Open a project or session first"),
            &loc(
                s,
                "工作区文件搜索忽略规则需要绑定到一个工作区。",
                "Workspace file-search ignore rules require an active workspace.",
            ),
            t,
        ));
    };
    let ignore_loading = loading_any(
        s,
        &["ignore.read", "ignore.write", "ignore.transform", "ignore"],
    );
    let ignore_error = error_any(
        s,
        &["ignore.read", "ignore.write", "ignore.transform", "ignore"],
    );
    let editor = TextArea::new(&s.m3.ignore_editor)
        .plain()
        .width(None)
        .auto_grow(8, 20)
        .scroll_fade(ScrollFade::strength(16.0).end_only())
        .label(loc(s, ".zcodeignore 内容", ".zcodeignore content"))
        .on_edit(|s: &mut AppState| &mut s.m3.ignore_editor)
        .on_change(|s: &mut AppState, tx: &mut Tx| {
            s.m3.ignore_dirty = true;
            tx.instant();
        })
        .build(k)
        .key("settings-ignore-editor");
    let editor_frame = col()
        .key("settings-ignore-editor-frame")
        .w_full()
        .min_h(190.0)
        .padding(8.0)
        .radius(8.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(editor);
    let ws_save = workspace_path.clone();
    let ws_sync = workspace_path.clone();
    let ws_reset = workspace_path.clone();
    let ws_reload = workspace_path.clone();
    let mut actions = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(pill_btn(
            "settings-ignore-save",
            &loc(s, "保存", "Save"),
            false,
            true,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                let content = s.m3.ignore_editor.text.clone();
                s.m3.ignore_dirty = false;
                s.m3_rpc(
                    "ignore.write",
                    json!({ "workspacePath": ws_save.clone(), "content": content }),
                );
            },
            t,
        ))
        .child(pill_btn(
            "settings-ignore-sync-gitignore",
            &loc(s, "同步 .gitignore", "Sync .gitignore"),
            false,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                let content = s.m3.ignore_editor.text.clone();
                s.m3_rpc(
                    "ignore.transform",
                    json!({
                        "workspacePath": ws_sync.clone(),
                        "action": "syncGitignore",
                        "content": content,
                    }),
                );
            },
            t,
        ))
        .child(pill_btn(
            "settings-ignore-reset",
            &loc(s, "恢复默认", "Reset defaults"),
            false,
            false,
            true,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc(
                    "ignore.transform",
                    json!({ "workspacePath": ws_reset.clone(), "action": "resetDefaults" }),
                );
            },
            t,
        ))
        .child(pill_btn(
            "settings-ignore-reload",
            &loc(s, "重新读取", "Reload"),
            false,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc("ignore.read", json!({ "workspacePath": ws_reload.clone() }));
            },
            t,
        ));
    if s.m3.ignore_dirty {
        actions = actions.child(badge(&loc(s, "未保存", "Unsaved"), BadgeTone::Warning, t));
    }
    let mut card_el = card(t)
        .key("settings-ignore-card")
        .child(
            text(format!("{}: {}", loc(s, "工作区", "Workspace"), workspace_path))
                .font(ty.mono_sm)
                .color(t.foreground_subtle)
                .wrap_anywhere(),
        )
        .child(
            text(loc(
                s,
                "规则语法与 .gitignore 类似，用于排除不希望进入文件搜索的路径；同步 .gitignore 会合并现有忽略规则。",
                "Rules follow .gitignore-like syntax to exclude paths from file search; syncing .gitignore merges existing ignore rules.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle)
            .wrap(),
        );
    if let Some(err) = ignore_error {
        card_el = card_el.child(error_box(&err, t));
    }
    if !s.m3.ignore_loaded && ignore_loading {
        card_el = card_el.child(loading_box(
            &loc(s, "正在读取 .zcodeignore…", "Loading .zcodeignore…"),
            t,
            k,
        ));
    }
    card_el = card_el.child(editor_frame).child(actions);
    root = root.child(card_el);
    root
}
