//! Native video and audio preview backed by `rune::Player`.
//!
//! Keeps a thread-local LRU of at most two players keyed by path (pausing the
//! others when switching), renders a video surface or a sleek audio pill card
//! with shared play/pause, seek, time, mute and speed controls, and falls back
//! to a clean static card in snapshot scenes, for demo virtual assets, or when
//! the file is missing or cannot be played (with an "open externally" action).

use std::cell::RefCell;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use rune::{Align, Color, Cursor, El, Player, PlayerState, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Kit, Slider};

use crate::bridge::BridgeMode;
use crate::i18n::Locale;
use crate::icons;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

const VIDEO_EXTENSIONS: &[&str] = &[".mp4", ".mov", ".webm", ".mkv", ".m4v"];
const AUDIO_EXTENSIONS: &[&str] = &[".mp3", ".m4a", ".wav", ".flac", ".ogg", ".aac", ".opus"];
const RATE_STEPS: &[f32] = &[1.0, 1.25, 1.5, 2.0, 0.75];

fn has_extension(path: &str, extensions: &[&str]) -> bool {
    let lower = path.to_ascii_lowercase();
    extensions.iter().any(|ext| lower.ends_with(ext))
}

/// Recognize video paths (`.mp4`, `.mov`, `.webm`, `.mkv`, `.m4v`), case-insensitively.
pub fn is_video_path(path: &str) -> bool {
    has_extension(path, VIDEO_EXTENSIONS)
}

/// Recognize audio paths (`.mp3`, `.m4a`, `.wav`, `.flac`, `.ogg`, `.aac`, `.opus`), case-insensitively.
pub fn is_audio_path(path: &str) -> bool {
    has_extension(path, AUDIO_EXTENSIONS)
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

fn basename(path: &str) -> &str {
    path.rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(path)
}

fn display_name(path: &str) -> String {
    let name = basename(path).trim();
    if name.is_empty() {
        path.trim().to_string()
    } else {
        name.to_string()
    }
}

fn file_extension_upper(path: &str) -> String {
    basename(path)
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_uppercase())
        .unwrap_or_default()
}

fn format_time(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds.floor() as u64
    } else {
        0
    };
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn rate_label(rate: f32) -> String {
    if !rate.is_finite() || rate <= 0.0 {
        return "1×".to_string();
    }
    let rounded = rate.round();
    if (rate - rounded).abs() < 0.001 {
        format!("{}×", rounded as i32)
    } else {
        let text = format!("{rate:.2}");
        format!("{}×", text.trim_end_matches('0').trim_end_matches('.'))
    }
}

struct CachedPlayer {
    path: String,
    player: Player,
}

/// App-wide wake callback attached to every created `Player` so loaded/ended/failed
/// transitions trigger a poll immediately.
static APP_WAKER: OnceLock<rune::Waker> = OnceLock::new();

/// Install the app waker; applies to players constructed afterwards (and any already
/// cached on this thread).
pub fn set_app_waker(waker: rune::Waker) {
    let _ = APP_WAKER.set(waker);
    let Some(stored) = APP_WAKER.get() else {
        return;
    };
    let players: Vec<Player> = PLAYER_CACHE.with(|cache| {
        cache
            .borrow()
            .entries
            .iter()
            .map(|entry| entry.player.clone())
            .collect()
    });
    for player in players {
        player.set_waker(stored.clone());
    }
}

/// Most-recently-used player cache, capped at two entries.
#[derive(Default)]
struct PlayerCache {
    entries: Vec<CachedPlayer>,
}

impl PlayerCache {
    fn acquire(&mut self, path: &str, audio: bool) -> Player {
        if let Some(index) = self.entries.iter().position(|entry| entry.path == path) {
            let entry = self.entries.remove(index);
            let player = entry.player.clone();
            for other in &self.entries {
                other.player.pause();
            }
            self.entries.insert(0, entry);
            return player;
        }
        for other in &self.entries {
            other.player.pause();
        }
        let player = if audio {
            Player::audio(path)
        } else {
            Player::file(path)
        };
        if let Some(waker) = APP_WAKER.get() {
            player.set_waker(waker.clone());
        }
        if !audio {
            player.preload();
        }
        while self.entries.len() >= 2 {
            self.entries.pop();
        }
        self.entries.insert(
            0,
            CachedPlayer {
                path: path.to_string(),
                player: player.clone(),
            },
        );
        player
    }
}

thread_local! {
    static PLAYER_CACHE: RefCell<PlayerCache> = RefCell::new(PlayerCache::default());
    static PLAYBACK_SYNC: RefCell<PlaybackSync> = RefCell::new(PlaybackSync::default());
}

#[derive(Default)]
struct PlaybackSync {
    last_path: Option<String>,
    last_state: Option<u8>,
    last_bucket: Option<u64>,
}

fn state_code(state: &PlayerState) -> u8 {
    match state {
        PlayerState::Loading => 0,
        PlayerState::Ready => 1,
        PlayerState::Playing => 2,
        PlayerState::Ended => 3,
        PlayerState::Failed(_) => 4,
        _ => 5,
    }
}

fn time_bucket_250ms(player: &Player) -> u64 {
    let time = player.time();
    if time.is_finite() && time > 0.0 {
        (time * 4.0).floor() as u64
    } else {
        0
    }
}

/// Pause every cached player that is not the active media path, schedule a 250 ms
/// poll tick while the active player is playing, and report whether anything the UI
/// displays (player presence/state/path, 250 ms time bucket, or a pause) changed.
pub fn sync_playback(active_media_path: Option<&str>, tx: &mut rune::Tx) -> bool {
    let mut paused_any = false;
    PLAYER_CACHE.with(|cache| {
        let cache = cache.borrow();
        for entry in &cache.entries {
            if active_media_path != Some(entry.path.as_str()) && entry.player.is_playing() {
                entry.player.pause();
                paused_any = true;
            }
        }
    });
    let active = active_media_path.and_then(|path| {
        PLAYER_CACHE.with(|cache| {
            cache
                .borrow()
                .entries
                .iter()
                .find(|entry| entry.path.as_str() == path)
                .map(|entry| entry.player.clone())
        })
    });
    let state = active.as_ref().map(|player| state_code(&player.state()));
    let bucket = active.as_ref().map(time_bucket_250ms);
    let playing = active.as_ref().is_some_and(|player| player.is_playing());
    if playing {
        tx.wake_after(Duration::from_millis(250));
    }
    PLAYBACK_SYNC.with(|sync| {
        let mut sync = sync.borrow_mut();
        let path_changed = sync.last_path.as_deref() != active_media_path;
        let state_changed = sync.last_state != state;
        let bucket_changed = sync.last_bucket != bucket;
        sync.last_path = active_media_path.map(|path| path.to_string());
        sync.last_state = state;
        sync.last_bucket = bucket;
        paused_any || path_changed || state_changed || bucket_changed
    })
}

fn is_demo(s: &AppState) -> bool {
    s.connection.mode == Some(BridgeMode::Demo)
        || s.connection
            .info
            .as_ref()
            .is_some_and(|info| info.is_demo())
}

fn pill(label: String, warn: bool, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .h(18.0)
        .px(6.0)
        .items_center()
        .radius(4.0)
        .fill(if warn { t.warning_surface } else { t.surface })
        .child(text(label).font(ty.xs).color(if warn {
            t.warning_surface_foreground
        } else {
            t.foreground_subtle
        }))
}

fn play_button(s: &AppState, player: &Player, playing: bool, size: f32, t: &ZCodeTokens) -> El {
    let label = if playing {
        loc(s, "暂停", "Pause")
    } else {
        loc(s, "播放", "Play")
    };
    let glyph = if playing { &icons::PAUSE } else { &icons::PLAY };
    let toggle = player.clone();
    el().key("media-play")
        .size(size, size)
        .center()
        .radius(size * 0.5)
        .fill(t.brand)
        .hover(t.background.alpha(0.16))
        .press(t.selected)
        .focusable(true)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            if toggle.is_playing() {
                toggle.pause();
            } else {
                toggle.play();
            }
            tx.instant();
        })
        .child(
            rune::icon(glyph, size * 0.5)
                .color(t.primary_foreground)
                .a11y_hidden(),
        )
}

fn mute_button(s: &AppState, player: &Player, muted: bool, t: &ZCodeTokens) -> El {
    let label = if muted {
        loc(s, "取消静音", "Unmute")
    } else {
        loc(s, "静音", "Mute")
    };
    let glyph = if muted {
        &icons::VOLUME_X
    } else {
        &icons::VOLUME_2
    };
    let toggle = player.clone();
    el().key("media-mute")
        .size(28.0, 28.0)
        .center()
        .radius(8.0)
        .fill(Color::TRANSPARENT)
        .hover_group_pointer()
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .focusable(true)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            toggle.set_muted(!toggle.muted());
            tx.instant();
        })
        .child(
            rune::icon(glyph, 16.0)
                .color(t.foreground_subtle)
                .group_color(t.foreground)
                .a11y_hidden(),
        )
}

fn rate_button(s: &AppState, player: &Player, rate: f32, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let label = loc(s, "播放速度", "Playback speed");
    let cycler = player.clone();
    row()
        .key("media-rate")
        .h(24.0)
        .px(8.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(t.surface)
        .hover(t.hover)
        .press(t.selected)
        .focusable(true)
        .role("button")
        .label(format!("{} {}", label, rate_label(rate)))
        .cursor(Cursor::Pointer)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let current = cycler.rate();
            let position = RATE_STEPS
                .iter()
                .position(|step| (*step - current).abs() < 0.01)
                .unwrap_or(0);
            let next = RATE_STEPS[(position + 1) % RATE_STEPS.len()];
            cycler.set_rate(next);
            tx.instant();
        })
        .child(
            text(rate_label(rate))
                .font(ty.xs_medium)
                .color(t.foreground_subtle),
        )
}

fn seek_slider(s: &AppState, player: &Player, time: f64, duration: f64, k: &Kit) -> El {
    let value = if duration > 0.0 {
        (time / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let seek_player = player.clone();
    let slider = Slider::new("media-seek", value)
        .range(0.0..=1.0)
        .step(0.01)
        .knobless()
        .fill()
        .label(loc(s, "播放进度", "Seek"))
        .hide_label()
        .value_text(format!("{} / {}", format_time(time), format_time(duration)))
        .disabled(duration <= 0.0)
        .on_change_tx(
            move |_s: &mut AppState, next: f32, _done: bool, tx: &mut Tx| {
                let total = seek_player
                    .duration()
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .unwrap_or(0.0);
                if total > 0.0 {
                    let target = (f64::from(next) * total).clamp(0.0, total);
                    seek_player.seek(target);
                    tx.instant();
                }
            },
        )
        .build(k);
    slider.grow(1.0).min_w(40.0)
}

fn time_label(time: f64, duration: f64, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    text(format!("{} / {}", format_time(time), format_time(duration)))
        .key("media-time")
        .font(ty.mono_sm)
        .color(t.foreground_subtle)
        .shrink_by(0.0)
}

fn video_control_bar(
    s: &AppState,
    player: &Player,
    time: f64,
    duration: f64,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let playing = player.is_playing();
    let muted = player.muted();
    let rate = player.rate();
    row()
        .key("media-controls")
        .w_full()
        .h(44.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .fill(t.header)
        .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
        .child(play_button(s, player, playing, 28.0, t))
        .child(time_label(time, duration, t))
        .child(seek_slider(s, player, time, duration, k))
        .child(mute_button(s, player, muted, t))
        .child(rate_button(s, player, rate, t))
}

fn video_view(s: &AppState, player: &Player, t: &ZCodeTokens, k: &Kit) -> El {
    let time = player.time().max(0.0);
    let duration = player
        .duration()
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(0.0);
    let video = el()
        .key("media-video")
        .w_full()
        .grow(1.0)
        .min_h(180.0)
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(Color::BLACK)
        .video(player, SurfaceFit::Fit);
    col()
        .key("media-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .child(
            col()
                .key("media-video-stage")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .padding(12.0)
                .child(video),
        )
        .child(video_control_bar(s, player, time, duration, t, k))
}

fn audio_view(s: &AppState, path: &str, player: &Player, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let time = player.time().max(0.0);
    let duration = player
        .duration()
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(0.0);
    let playing = player.is_playing();
    let muted = player.muted();
    let rate = player.rate();
    let name = display_name(path);
    let ext = file_extension_upper(path);
    let size = std::fs::metadata(path)
        .ok()
        .map(|meta| format_bytes(meta.len()))
        .unwrap_or_default();
    let mut meta_parts = vec![loc(s, "音频", "Audio")];
    if !ext.is_empty() {
        meta_parts.push(ext);
    }
    if !size.is_empty() {
        meta_parts.push(size);
    }
    let meta = meta_parts.join(" · ");
    let disc = el()
        .key("media-audio-disc")
        .size(48.0, 48.0)
        .center()
        .radius(24.0)
        .fill(t.brand)
        .child(
            rune::icon(&icons::VOLUME_2, 22.0)
                .color(t.primary_foreground)
                .a11y_hidden(),
        );
    col()
        .key("media-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(
            col()
                .key("media-audio-card")
                .w_full()
                .max_w(440.0)
                .gap(14.0)
                .padding(18.0)
                .radius(24.0)
                .fill(t.card)
                .border(0.5, t.border)
                .shadow(2.0, 12.0, Color::BLACK.alpha(0.12))
                .child(
                    row()
                        .key("media-audio-head")
                        .w_full()
                        .items_center()
                        .gap(12.0)
                        .child(disc)
                        .child(
                            col()
                                .key("media-audio-title")
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    text(name)
                                        .font(ty.base_medium)
                                        .color(t.foreground)
                                        .truncate()
                                        .grow(1.0)
                                        .shrink()
                                        .min_w(0.0),
                                )
                                .child(
                                    text(meta)
                                        .font(ty.xs)
                                        .color(t.foreground_subtle)
                                        .truncate()
                                        .grow(1.0)
                                        .shrink()
                                        .min_w(0.0),
                                ),
                        ),
                )
                .child(
                    row()
                        .key("media-audio-seek")
                        .w_full()
                        .items_center()
                        .gap(10.0)
                        .child(seek_slider(s, player, time, duration, k))
                        .child(time_label(time, duration, t)),
                )
                .child(
                    row()
                        .key("media-audio-controls")
                        .w_full()
                        .items_center()
                        .justify_center()
                        .gap(12.0)
                        .child(play_button(s, player, playing, 36.0, t))
                        .child(mute_button(s, player, muted, t))
                        .child(rate_button(s, player, rate, t)),
                ),
        )
}

fn static_placeholder(s: &AppState, path: &str, audio: bool, missing: bool, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let name = display_name(path);
    let ext = file_extension_upper(path);
    let subtitle = if missing {
        loc(
            s,
            "文件不存在或无法从磁盘读取",
            "File is missing or unreadable on disk",
        )
    } else {
        loc(
            s,
            "静态预览，不启动媒体播放器",
            "Static preview; the media player is not started",
        )
    };
    let badge = if missing {
        loc(s, "文件不可用", "File unavailable")
    } else {
        loc(s, "静态预览", "Static preview")
    };
    let mut meta = row().gap(6.0).items_center().pt(2.0);
    if !ext.is_empty() {
        meta = meta.child(pill(ext, false, t));
    }
    meta = meta.child(pill(badge, missing, t));

    if audio {
        col()
            .key("media-preview")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(t.panel)
            .items_center()
            .justify_center()
            .padding(20.0)
            .child(
                row()
                    .key("media-static-audio")
                    .w_full()
                    .max_w(440.0)
                    .items_center()
                    .gap(12.0)
                    .padding(16.0)
                    .radius(24.0)
                    .fill(t.card)
                    .border(0.5, t.border)
                    .child(
                        el().key("media-static-icon")
                            .size(48.0, 48.0)
                            .center()
                            .radius(24.0)
                            .fill(t.surface)
                            .child(
                                rune::icon(&icons::VOLUME_2, 22.0)
                                    .color(t.foreground_subtle)
                                    .a11y_hidden(),
                            ),
                    )
                    .child(
                        col()
                            .key("media-static-copy")
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(
                                text(name)
                                    .font(ty.base_medium)
                                    .color(t.foreground)
                                    .truncate()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0),
                            )
                            .child(text(subtitle).font(ty.xs).color(t.foreground_subtle).wrap())
                            .child(meta),
                    ),
            )
    } else {
        col()
            .key("media-preview")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(t.panel)
            .items_center()
            .justify_center()
            .padding(20.0)
            .child(
                col()
                    .key("media-static-card")
                    .w_full()
                    .max_w(440.0)
                    .radius(16.0)
                    .fill(t.card)
                    .border(0.5, t.border)
                    .shadow(1.0, 4.0, Color::BLACK.alpha(0.08))
                    .clip_rounded(16.0)
                    .child(
                        el().key("media-static-stage")
                            .w_full()
                            .h(196.0)
                            .fill(t.background)
                            .center()
                            .child(
                                el().key("media-static-play")
                                    .size(56.0, 56.0)
                                    .center()
                                    .radius(28.0)
                                    .fill(t.selected)
                                    .child(
                                        rune::icon(&icons::PLAY, 22.0)
                                            .color(t.foreground_subtle)
                                            .a11y_hidden(),
                                    ),
                            ),
                    )
                    .child(
                        col()
                            .key("media-static-copy")
                            .w_full()
                            .padding(16.0)
                            .gap(4.0)
                            .items_center()
                            .child(
                                text(name)
                                    .font(ty.base_medium)
                                    .color(t.foreground)
                                    .truncate()
                                    .max_w(360.0),
                            )
                            .child(
                                text(subtitle)
                                    .font(ty.xs)
                                    .color(t.foreground_subtle)
                                    .wrap()
                                    .max_w(360.0)
                                    .align(Align::Center),
                            )
                            .child(meta),
                    ),
            )
    }
}

fn failed_card(s: &AppState, path: &str, message: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let name = display_name(path);
    let label = loc(s, "外部打开", "Open externally");
    let target = path.to_string();
    let card = col()
        .key("media-failed-card")
        .w_full()
        .max_w(430.0)
        .items_center()
        .gap(8.0)
        .padding(20.0)
        .radius(16.0)
        .fill(t.surface)
        .border(0.5, t.border)
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 28.0, t.destructive))
        .child(
            text(loc(s, "无法播放此媒体", "Unable to play this media"))
                .font(ty.lg)
                .color(t.foreground),
        )
        .child(
            text(name)
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .truncate()
                .max_w(360.0),
        )
        .child(
            text(message.to_string())
                .font(ty.xs)
                .color(t.destructive)
                .wrap_anywhere()
                .max_w(380.0),
        )
        .child(
            row()
                .key("media-open-external")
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
                .role("button")
                .label(label.clone())
                .cursor(Cursor::Pointer)
                .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                    let _ = tx.open_path(Path::new(target.as_str()));
                })
                .child(icons::icon_el(&icons::EXTERNAL_LINK, 14.0, t.foreground))
                .child(text(label).font(ty.button).color(t.foreground)),
        )
        .child(
            text(path.to_string())
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .wrap_anywhere()
                .max_w(380.0),
        );
    col()
        .key("media-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(card)
}

/// Build the native media preview for `path` (video or audio by extension).
pub fn view(s: &AppState, path: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let audio = is_audio_path(path);
    let exists = !path.trim().is_empty() && Path::new(path).is_file();
    if s.scene_mode || !exists {
        // Demo fixtures can be virtual (in-memory bytes, no file on disk): show the
        // calm static-preview variant there, while a real live path that is missing
        // stays an explicit unavailable card.
        let missing = !exists && !s.scene_mode && !is_demo(s);
        return static_placeholder(s, path, audio, missing, t);
    }
    let player = PLAYER_CACHE.with(|cache| cache.borrow_mut().acquire(path, audio));
    if let PlayerState::Failed(message) = player.state() {
        return failed_card(s, path, &message, t);
    }
    if audio {
        audio_view(s, path, &player, t, k)
    } else {
        video_view(s, &player, t, k)
    }
}
