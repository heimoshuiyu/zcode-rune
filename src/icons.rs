//! Lucide-style 24×24 outline icons (stroke-width 1.5, round caps/joins).
//!
//! Paths mirror the lucide-react icons used by ZCode's Phase 1 UI; render them
//! with `icon_el(icon, size, color)` or `rune::icon(icon, size).color(color)`.

use rune::{Color, El, Icon};

macro_rules! lucide {
    ($name:literal, $body:literal) => {
        Icon {
            name: $name,
            view: 24.0,
            body: concat!(
                "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
                $body,
                "</g>"
            ),
        }
    };
}

pub static CHEVRON_RIGHT: Icon = lucide!("lucide:chevron-right", r#"<path d="m9 18 6-6-6-6"/>"#);
pub static CHEVRON_LEFT: Icon = lucide!("lucide:chevron-left", r#"<path d="m15 18-6-6 6-6"/>"#);
pub static CHEVRON_DOWN: Icon = lucide!("lucide:chevron-down", r#"<path d="m6 9 6 6 6-6"/>"#);
pub static CHEVRON_UP: Icon = lucide!("lucide:chevron-up", r#"<path d="m18 15-6-6-6 6"/>"#);
pub static CHECK: Icon = lucide!("lucide:check", r#"<path d="M20 6 9 17l-5-5"/>"#);
pub static COPY: Icon = lucide!(
    "lucide:copy",
    r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#
);
pub static INFO: Icon = lucide!(
    "lucide:info",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>"#
);
pub static TRIANGLE_ALERT: Icon = lucide!(
    "lucide:triangle-alert",
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
pub static SEARCH: Icon = lucide!(
    "lucide:search",
    r#"<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>"#
);
pub static PLUS: Icon = lucide!("lucide:plus", r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#);
pub static MINUS: Icon = lucide!("lucide:minus", r#"<path d="M5 12h14"/>"#);
pub static X: Icon = lucide!(
    "lucide:x",
    r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#
);
pub static ARROW_RIGHT: Icon = lucide!(
    "lucide:arrow-right",
    r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#
);
pub static ARROW_LEFT: Icon = lucide!(
    "lucide:arrow-left",
    r#"<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>"#
);
pub static ARROW_UP: Icon = lucide!(
    "lucide:arrow-up",
    r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#
);
pub static ARROW_DOWN: Icon = lucide!(
    "lucide:arrow-down",
    r#"<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>"#
);
pub static ARROW_UP_RIGHT: Icon = lucide!(
    "lucide:arrow-up-right",
    r#"<path d="M7 7h10v10"/><path d="M7 17 17 7"/>"#
);
pub static TRASH_2: Icon = lucide!(
    "lucide:trash-2",
    r#"<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><path d="M10 11v6"/><path d="M14 11v6"/>"#
);
pub static FOLDER: Icon = lucide!(
    "lucide:folder",
    r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
);
pub static FOLDER_OPEN: Icon = lucide!(
    "lucide:folder-open",
    r#"<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>"#
);
pub static FILE: Icon = lucide!(
    "lucide:file",
    r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>"#
);
pub static FILE_TEXT: Icon = lucide!(
    "lucide:file-text",
    r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>"#
);
pub static FILE_CODE: Icon = lucide!(
    "lucide:file-code-2",
    r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="m10 13-2 2 2 2"/><path d="m14 17 2-2-2-2"/>"#
);
pub static IMAGE: Icon = lucide!(
    "lucide:image",
    r#"<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/>"#
);
pub static EXTERNAL_LINK: Icon = lucide!(
    "lucide:external-link",
    r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
);
pub static REFRESH_CW: Icon = lucide!(
    "lucide:refresh-cw",
    r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#
);
pub static ROTATE_CCW: Icon = lucide!(
    "lucide:rotate-ccw",
    r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>"#
);
pub static UNDO_2: Icon = lucide!(
    "lucide:undo-2",
    r#"<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5v0a5.5 5.5 0 0 1-5.5 5.5H11"/>"#
);
pub static PENCIL: Icon = lucide!(
    "lucide:pencil",
    r#"<path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/><path d="m15 5 4 4"/>"#
);
pub static EYE: Icon = lucide!(
    "lucide:eye",
    r#"<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/>"#
);
pub static DOWNLOAD: Icon = lucide!(
    "lucide:download",
    r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/><path d="M12 15V3"/>"#
);
pub static GLOBE: Icon = lucide!(
    "lucide:globe",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>"#
);
pub static GIT_BRANCH: Icon = lucide!(
    "lucide:git-branch",
    r#"<path d="M6 3v12"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>"#
);
pub static SQUARE_TERMINAL: Icon = lucide!(
    "lucide:square-terminal",
    r#"<path d="m7 11 2-2-2-2"/><path d="M11 13h4"/><rect width="18" height="18" x="3" y="3" rx="2" ry="2"/>"#
);
pub static SQUARE: Icon = lucide!(
    "lucide:square",
    r#"<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/>"#
);
pub static CIRCLE: Icon = lucide!("lucide:circle", r#"<circle cx="12" cy="12" r="10"/>"#);
pub static CIRCLE_X: Icon = lucide!(
    "lucide:circle-x",
    r#"<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>"#
);
pub static CIRCLE_ALERT: Icon = lucide!(
    "lucide:circle-alert",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
);
pub static ALERT_CIRCLE: Icon = lucide!(
    "lucide:circle-alert",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
);
pub static ALERT_TRIANGLE: Icon = lucide!(
    "lucide:triangle-alert",
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
pub static LOADER_CIRCLE: Icon = lucide!(
    "lucide:loader-circle",
    r#"<path d="M21 12a9 9 0 1 1-6.219-8.56"/>"#
);
pub static BRAIN: Icon = lucide!(
    "lucide:brain",
    r#"<path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/><path d="M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4"/>"#
);
pub static CLOCK: Icon = lucide!(
    "lucide:clock",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>"#
);
pub static TARGET: Icon = lucide!(
    "lucide:target",
    r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="6"/><circle cx="12" cy="12" r="2"/>"#
);
pub static WRENCH: Icon = lucide!(
    "lucide:wrench",
    r#"<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>"#
);
pub static HAND: Icon = lucide!(
    "lucide:hand",
    r#"<path d="M18 11V6a2 2 0 0 0-4 0v5"/><path d="M14 10V4a2 2 0 0 0-4 0v6"/><path d="M10 10.5V6a2 2 0 0 0-4 0v8"/><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/>"#
);
pub static PACKAGE: Icon = lucide!(
    "lucide:package",
    r#"<path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/><path d="M12 22V12"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="m7.5 4.27 9 5.15"/>"#
);
pub static ROCKET: Icon = lucide!(
    "lucide:rocket",
    r#"<path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09z"/><path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z"/><path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0"/><path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5"/>"#
);
pub static MAXIMIZE_2: Icon = lucide!(
    "lucide:maximize-2",
    r#"<path d="M15 3h6v6"/><path d="M9 21H3v-6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/>"#
);
pub static PANEL_LEFT: Icon = lucide!(
    "lucide:panel-left",
    r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/>"#
);
pub static PANEL_RIGHT: Icon = lucide!(
    "lucide:panel-right",
    r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"#
);
pub static PANEL_LEFT_EXPANDED: Icon = lucide!(
    "lucide:panel-left-expanded",
    r#"<path d="M7 21H17C19.2091 21 21 19.2091 21 17V7C21 4.79086 19.2091 3 17 3H7C4.79086 3 3 4.79086 3 7V17C3 19.2091 4.79086 21 7 21Z"/><path d="M9 3V21"/>"#
);
pub static PANEL_LEFT_COLLAPSED: Icon = lucide!(
    "lucide:panel-left-collapsed",
    r#"<path d="M7 21H17C19.2091 21 21 19.2091 21 17V7C21 4.79086 19.2091 3 17 3H7C4.79086 3 3 4.79086 3 7V17C3 19.2091 4.79086 21 7 21Z"/><path d="M9 3V21"/><path d="m14 9-3 3 3 3"/>"#
);
pub static PANEL_RIGHT_EXPANDED: Icon = lucide!(
    "lucide:panel-right-expanded",
    r#"<path d="M7 21H17C19.2091 21 21 19.2091 21 17V7C21 4.79086 19.2091 3 17 3H7C4.79086 3 3 4.79086 3 7V17C3 19.2091 4.79086 21 7 21Z"/><path d="M15 3V21"/>"#
);
pub static PANEL_RIGHT_COLLAPSED: Icon = lucide!(
    "lucide:panel-right-collapsed",
    r#"<path d="M7 21H17C19.2091 21 21 19.2091 21 17V7C21 4.79086 19.2091 3 17 3H7C4.79086 3 3 4.79086 3 7V17C3 19.2091 4.79086 21 7 21Z"/><path d="M15 3V21"/><path d="m10 9 3 3-3 3"/>"#
);
pub static PANEL_FULL_VIEW_ENTER: Icon = lucide!(
    "lucide:panel-full-view-enter",
    r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"#
);
pub static PANEL_FULL_VIEW_EXIT: Icon = lucide!(
    "lucide:panel-full-view-exit",
    r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"#
);
pub static MESSAGE_SQUARE: Icon = lucide!(
    "lucide:message-square",
    r#"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>"#
);
pub static MESSAGE_SQUARE_TEXT: Icon = lucide!(
    "lucide:message-square-text",
    r#"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/><path d="M13 8H7"/><path d="M17 12H7"/>"#
);
pub static SETTINGS: Icon = lucide!(
    "lucide:settings",
    r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#
);
pub static SUN: Icon = lucide!(
    "lucide:sun",
    r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>"#
);
pub static MOON: Icon = lucide!(
    "lucide:moon",
    r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>"#
);
pub static MONITOR: Icon = lucide!(
    "lucide:monitor",
    r#"<rect width="20" height="14" x="2" y="3" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/>"#
);
pub static LANGUAGES: Icon = lucide!(
    "lucide:languages",
    r#"<path d="m5 8 6 6"/><path d="m4 14 6-6 2-3"/><path d="M2 5h12"/><path d="M7 2h1"/><path d="m22 22-5-10-5 10"/><path d="M14 18h6"/>"#
);
pub static ELLIPSIS: Icon = lucide!(
    "lucide:ellipsis",
    r#"<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>"#
);
pub static PAPERCLIP: Icon = lucide!(
    "lucide:paperclip",
    r#"<path d="M13.234 20.252 21 12.3"/><path d="m16 6-8.414 8.586a2 2 0 0 0 0 2.828 2 2 0 0 0 2.828 0l8.414-8.586a4 4 0 0 0 0-5.656 4 4 0 0 0-5.656 0l-8.415 8.585a6 6 0 1 0 8.486 8.486"/>"#
);
pub static WINDOW_MAXIMIZE: Icon = lucide!(
    "lucide:window-maximize",
    r#"<path d="M17.4444 5H6.55556C5.69645 5 5 5.69645 5 6.55556V17.4444C5 18.3036 5.69645 19 6.55556 19H17.4444C18.3036 19 19 18.3036 19 17.4444V6.55556C19 5.69645 18.3036 5 17.4444 5Z"/>"#
);
pub static WINDOW_RESTORE: Icon = lucide!(
    "lucide:window-restore",
    r#"<path d="M9 5H13C16.3137 5 19 7.68629 19 11V15"/><rect x="5" y="9" width="10" height="10" rx="2"/>"#
);
pub static PIN: Icon = lucide!(
    "lucide:pin",
    r#"<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>"#
);
pub static ARCHIVE: Icon = lucide!(
    "lucide:archive",
    r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#
);
pub static ARCHIVE_RESTORE: Icon = lucide!(
    "lucide:archive-restore",
    r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h2"/><path d="M20 8v11a2 2 0 0 1-2 2h-2"/><path d="m9 15 3-3 3 3"/><path d="M12 12v8"/>"#
);
pub static LOG_OUT: Icon = lucide!(
    "lucide:log-out",
    r#"<path d="m16 17 5-5-5-5"/><path d="M21 12H9"/><path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/>"#
);
pub static ARROW_UP_FROM_LINE: Icon = lucide!(
    "lucide:arrow-up-from-line",
    r#"<path d="M12 3v12"/><path d="m17 8-5-5-5 5"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/>"#
);
pub static UPLOAD: Icon = lucide!(
    "lucide:upload",
    r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m17 7-5-5-5 5"/><path d="M12 2v14"/>"#
);
pub static ARROW_DOWN_TO_LINE: Icon = lucide!(
    "lucide:arrow-down-to-line",
    r#"<path d="M12 17V3"/><path d="m6 11 6 6 6-6"/><path d="M19 21H5"/>"#
);
pub static FOLDER_PLUS: Icon = lucide!(
    "lucide:folder-plus",
    r#"<path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
);
pub static FILE_PLUS: Icon = lucide!(
    "lucide:file-plus",
    r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M9 15h6"/><path d="M12 18v-6"/>"#
);
pub static SAVE: Icon = lucide!(
    "lucide:save",
    r#"<path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"/><path d="M7 3v4a1 1 0 0 0 1 1h7"/>"#
);
pub static PLAY: Icon = lucide!("lucide:play", r#"<path d="M6 3l14 9-14 9z"/>"#);
pub static PAUSE: Icon = lucide!(
    "lucide:pause",
    r#"<rect x="14" y="4" width="4" height="16" rx="1"/><rect x="6" y="4" width="4" height="16" rx="1"/>"#
);
pub static VOLUME_2: Icon = lucide!(
    "lucide:volume-2",
    r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/>"#
);
pub static VOLUME_X: Icon = lucide!(
    "lucide:volume-x",
    r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="m22 9-6 6"/><path d="m16 9 6 6"/>"#
);
pub static TABLE: Icon = lucide!(
    "lucide:table",
    r#"<path d="M12 3v18"/><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/><path d="M3 15h18"/>"#
);
pub static ARCHIVE_BOX: Icon = lucide!(
    "lucide:archive-box",
    r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#
);
pub static SHARE_2: Icon = lucide!(
    "lucide:share-2",
    r#"<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><path d="m8.59 13.51 6.83 3.98"/><path d="m15.41 6.51-6.82 3.98"/>"#
);
pub static BOT: Icon = lucide!(
    "lucide:bot",
    r#"<path d="M12 8V4H8"/><rect width="16" height="12" x="4" y="8" rx="2"/><path d="M2 14h2"/><path d="M20 14h2"/><path d="M15 13v2"/><path d="M9 13v2"/>"#
);
pub static PLUG: Icon = lucide!(
    "lucide:plug",
    r#"<path d="M12 22v-5"/><path d="M9 8V2"/><path d="M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/>"#
);
pub static PALETTE: Icon = lucide!(
    "lucide:palette",
    r#"<circle cx="13.5" cy="6.5" r=".5"/><circle cx="17.5" cy="10.5" r=".5"/><circle cx="8.5" cy="7.5" r=".5"/><circle cx="6.5" cy="12.5" r=".5"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.640 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z"/>"#
);
pub static USER: Icon = lucide!(
    "lucide:user",
    r#"<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>"#
);
pub static SLIDERS_HORIZONTAL: Icon = lucide!(
    "lucide:sliders-horizontal",
    r#"<path d="M21 4h-7"/><path d="M10 4H3"/><path d="M21 12h-9"/><path d="M8 12H3"/><path d="M21 20h-5"/><path d="M12 20H3"/><path d="M14 2v4"/><path d="M8 10v4"/><path d="M16 18v4"/>"#
);
pub static KEYBOARD: Icon = lucide!(
    "lucide:keyboard",
    r#"<rect width="20" height="16" x="2" y="4" rx="2"/><path d="M6 8h.01"/><path d="M10 8h.01"/><path d="M14 8h.01"/><path d="M18 8h.01"/><path d="M8 12h.01"/><path d="M12 12h.01"/><path d="M16 12h.01"/><path d="M7 16h10"/>"#
);
pub static HARD_DRIVE: Icon = lucide!(
    "lucide:hard-drive",
    r#"<path d="M22 12H2"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><path d="M6 16h.01"/><path d="M10 16h.01"/>"#
);
pub static BAR_CHART_3: Icon = lucide!(
    "lucide:bar-chart-3",
    r#"<path d="M3 3v16a2 2 0 0 0 2 2h16"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/>"#
);
pub static ANCHOR: Icon = lucide!(
    "lucide:anchor",
    r#"<path d="M12 22V8"/><path d="M5 12H2a10 10 0 0 0 20 0h-3"/><circle cx="12" cy="5" r="3"/>"#
);
pub static SPARKLES: Icon = lucide!(
    "lucide:sparkles",
    r#"<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/><path d="M4 17v2"/><path d="M5 18H3"/>"#
);
pub static BLOCKS: Icon = lucide!(
    "lucide:blocks",
    r#"<rect width="7" height="7" x="14" y="3" rx="1"/><path d="M10 21V8a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5a1 1 0 0 0-1-1H3"/>"#
);
pub static ACTIVITY: Icon = lucide!(
    "lucide:activity",
    r#"<path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/>"#
);
pub static LIST: Icon = lucide!(
    "lucide:list",
    r#"<path d="M3 12h.01"/><path d="M3 18h.01"/><path d="M3 6h.01"/><path d="M8 12h13"/><path d="M8 18h13"/><path d="M8 6h13"/>"#
);
pub static BUG: Icon = lucide!(
    "lucide:bug",
    r#"<path d="m8 2 1.88 1.88"/><path d="M14.12 3.88 16 2"/><path d="M9 7.13v-1a3.003 3.003 0 1 1 6 0v1"/><path d="M12 20c-3.3 0-6-2.7-6-6v-3a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v3c0 3.3-2.7 6-6 6"/><path d="M12 20v-9"/><path d="M6.53 9C4.6 8.8 3 7.1 3 5"/><path d="M6 13H2"/><path d="M3 21c0-2.1 1.7-3.9 3.8-4"/><path d="M20.97 5c0 2.1-1.6 3.8-3.5 4"/><path d="M22 13h-4"/><path d="M17.2 17c2.1.1 3.8 1.9 3.8 4"/>"#
);
pub static PRESENTATION: Icon = lucide!(
    "lucide:presentation",
    r#"<path d="M2 3h20"/><path d="M21 3v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V3"/><path d="m7 21 5-5 5 5"/>"#
);

pub static CABLE: Icon = lucide!(
    "lucide:cable",
    r#"<path d="M17 19a1 1 0 0 1-1-1v-2a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2a1 1 0 0 1-1 1z"/><path d="M17 21v-2"/><path d="M19 14V6.5a1 1 0 0 0-7 0v11a1 1 0 0 1-7 0V10"/><path d="M21 21v-2"/><path d="M3 5V3"/><path d="M4 10a2 2 0 0 1-2-2V6a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2a2 2 0 0 1-2 2z"/><path d="M7 5V3"/>"#
);
pub static WAND_SPARKLES: Icon = lucide!(
    "lucide:wand-sparkles",
    r#"<path d="m21.64 3.64-1.28-1.28a1.21 1.21 0 0 0-1.72 0L2.36 18.64a1.21 1.21 0 0 0 0 1.72l1.28 1.28a1.2 1.2 0 0 0 1.72 0L21.64 5.36a1.2 1.2 0 0 0 0-1.72"/><path d="m14 7 3 3"/><path d="M5 6v4"/><path d="M19 14v4"/><path d="M10 2v2"/><path d="M7 8H3"/><path d="M21 16h-4"/><path d="M11 3H9"/>"#
);
pub static SHIELD_CHECK: Icon = lucide!(
    "lucide:shield-check",
    r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>"#
);
pub static SHIELD_ALERT: Icon = lucide!(
    "lucide:shield-alert",
    r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
);
pub static LIGHTBULB: Icon = lucide!(
    "lucide:lightbulb",
    r#"<path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5"/><path d="M9 18h6"/><path d="M10 22h4"/>"#
);
pub static MINIMIZE_2: Icon = lucide!(
    "lucide:minimize-2",
    r#"<path d="m14 10 7-7"/><path d="M20 10h-6V4"/><path d="m3 21 7-7"/><path d="M4 14h6v6"/>"#
);
pub static CHEVRONS_DOWN: Icon = lucide!(
    "lucide:chevrons-down",
    r#"<path d="m7 6 5 5 5-5"/><path d="m7 13 5 5 5-5"/>"#
);
pub static PANEL_RIGHT_CLOSE: Icon = lucide!(
    "lucide:panel-right-close",
    r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/><path d="m8 9 3 3-3 3"/>"#
);
pub static GIT_COMMIT_HORIZONTAL: Icon = lucide!(
    "lucide:git-commit-horizontal",
    r#"<circle cx="12" cy="12" r="3"/><line x1="3" x2="9" y1="12" y2="12"/><line x1="15" x2="21" y1="12" y2="12"/>"#
);
pub static TERMINAL: Icon = lucide!(
    "lucide:terminal",
    r#"<path d="M12 19h8"/><path d="m4 17 6-6-6-6"/>"#
);
pub static FILE_DIFF: Icon = lucide!(
    "lucide:file-diff",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M9 10h6"/><path d="M12 13V7"/><path d="M9 17h6"/>"#
);

/// Every registered icon with its lookup key (handy for snapshots/galleries).
pub static ALL: &[(&str, &Icon)] = &[
    ("chevron-right", &CHEVRON_RIGHT),
    ("chevron-left", &CHEVRON_LEFT),
    ("chevron-down", &CHEVRON_DOWN),
    ("chevron-up", &CHEVRON_UP),
    ("check", &CHECK),
    ("copy", &COPY),
    ("info", &INFO),
    ("triangle-alert", &TRIANGLE_ALERT),
    ("search", &SEARCH),
    ("plus", &PLUS),
    ("minus", &MINUS),
    ("x", &X),
    ("arrow-right", &ARROW_RIGHT),
    ("arrow-left", &ARROW_LEFT),
    ("arrow-up", &ARROW_UP),
    ("arrow-down", &ARROW_DOWN),
    ("arrow-up-right", &ARROW_UP_RIGHT),
    ("trash-2", &TRASH_2),
    ("folder", &FOLDER),
    ("folder-open", &FOLDER_OPEN),
    ("file", &FILE),
    ("file-text", &FILE_TEXT),
    ("file-code-2", &FILE_CODE),
    ("image", &IMAGE),
    ("external-link", &EXTERNAL_LINK),
    ("refresh-cw", &REFRESH_CW),
    ("rotate-ccw", &ROTATE_CCW),
    ("undo-2", &UNDO_2),
    ("pencil", &PENCIL),
    ("eye", &EYE),
    ("download", &DOWNLOAD),
    ("globe", &GLOBE),
    ("git-branch", &GIT_BRANCH),
    ("square-terminal", &SQUARE_TERMINAL),
    ("square", &SQUARE),
    ("circle", &CIRCLE),
    ("circle-x", &CIRCLE_X),
    ("circle-alert", &CIRCLE_ALERT),
    ("loader-circle", &LOADER_CIRCLE),
    ("brain", &BRAIN),
    ("clock", &CLOCK),
    ("target", &TARGET),
    ("wrench", &WRENCH),
    ("hand", &HAND),
    ("package", &PACKAGE),
    ("rocket", &ROCKET),
    ("maximize-2", &MAXIMIZE_2),
    ("panel-left", &PANEL_LEFT),
    ("panel-right", &PANEL_RIGHT),
    ("panel-left-expanded", &PANEL_LEFT_EXPANDED),
    ("panel-left-collapsed", &PANEL_LEFT_COLLAPSED),
    ("panel-right-expanded", &PANEL_RIGHT_EXPANDED),
    ("panel-right-collapsed", &PANEL_RIGHT_COLLAPSED),
    ("panel-full-view-enter", &PANEL_FULL_VIEW_ENTER),
    ("panel-full-view-exit", &PANEL_FULL_VIEW_EXIT),
    ("message-square", &MESSAGE_SQUARE),
    ("message-square-text", &MESSAGE_SQUARE_TEXT),
    ("settings", &SETTINGS),
    ("sun", &SUN),
    ("moon", &MOON),
    ("monitor", &MONITOR),
    ("languages", &LANGUAGES),
    ("ellipsis", &ELLIPSIS),
    ("paperclip", &PAPERCLIP),
    ("window-maximize", &WINDOW_MAXIMIZE),
    ("window-restore", &WINDOW_RESTORE),
    ("pin", &PIN),
    ("archive", &ARCHIVE),
    ("archive-restore", &ARCHIVE_RESTORE),
    ("log-out", &LOG_OUT),
    ("arrow-up-from-line", &ARROW_UP_FROM_LINE),
    ("upload", &UPLOAD),
    ("arrow-down-to-line", &ARROW_DOWN_TO_LINE),
    ("folder-plus", &FOLDER_PLUS),
    ("file-plus", &FILE_PLUS),
    ("save", &SAVE),
    ("play", &PLAY),
    ("pause", &PAUSE),
    ("volume-2", &VOLUME_2),
    ("volume-x", &VOLUME_X),
    ("table", &TABLE),
    ("archive-box", &ARCHIVE_BOX),
    ("share-2", &SHARE_2),
    ("bot", &BOT),
    ("plug", &PLUG),
    ("palette", &PALETTE),
    ("user", &USER),
    ("sliders-horizontal", &SLIDERS_HORIZONTAL),
    ("keyboard", &KEYBOARD),
    ("hard-drive", &HARD_DRIVE),
    ("bar-chart-3", &BAR_CHART_3),
    ("anchor", &ANCHOR),
    ("sparkles", &SPARKLES),
    ("blocks", &BLOCKS),
    ("cable", &CABLE),
    ("wand-sparkles", &WAND_SPARKLES),
    ("shield-check", &SHIELD_CHECK),
    ("shield-alert", &SHIELD_ALERT),
    ("lightbulb", &LIGHTBULB),
    ("minimize-2", &MINIMIZE_2),
    ("chevrons-down", &CHEVRONS_DOWN),
    ("panel-right-close", &PANEL_RIGHT_CLOSE),
    ("git-commit-horizontal", &GIT_COMMIT_HORIZONTAL),
    ("terminal", &TERMINAL),
    ("file-diff", &FILE_DIFF),
];

/// Default UI icon size (16 px, `size-4`).
pub const DEFAULT_SIZE: f32 = 16.0;
/// Lightweight inline icon size (14 px, `size-3.5`).
pub const SMALL_SIZE: f32 = 14.0;
/// Small button/status icon size (12 px, `size-3`).
pub const TINY_SIZE: f32 = 12.0;

/// Build a sized, tinted icon element.
pub fn icon_el(icon: &'static Icon, size: f32, color: Color) -> El {
    rune::icon(icon, size).color(color)
}

/// Build a default-sized (16 px) icon element.
pub fn icon_default(icon: &'static Icon, color: Color) -> El {
    icon_el(icon, DEFAULT_SIZE, color)
}

/// Build a 28 px icon button glyph (send/stop buttons use 16 px glyphs).
pub fn send_arrow(color: Color) -> El {
    icon_el(&ARROW_UP, 16.0, color)
}

/// Stop square glyph (`fill-current`): solid 12×12 rounded square centered in the 16 px glyph box.
pub fn stop_square(color: Color) -> El {
    rune::row()
        .size(16.0, 16.0)
        .center()
        .child(rune::el().size(12.0, 12.0).radius(2.0).fill(color))
}

/// Find an icon by its kebab-case key (`"chevron-right"`).
pub fn by_name(name: &str) -> Option<&'static Icon> {
    ALL.iter().find(|(n, _)| *n == name).map(|(_, icon)| *icon)
}

/// Convert a snake_case or kebab-case key into the icon lookup.
pub fn lookup(name: &str) -> Option<&'static Icon> {
    by_name(name).or_else(|| {
        let kebab = name.replace('_', "-").to_ascii_lowercase();
        ALL.iter()
            .find(|(n, _)| *n == kebab.as_str())
            .map(|(_, icon)| *icon)
    })
}
