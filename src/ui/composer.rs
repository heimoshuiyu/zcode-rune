//! ZCode bottom composer dock (input shell, toolbar, model / reasoning pickers).
//!
//! Mirrors ZCode's `ConversationComposer` / `ChatPromptEditor` / `V4ComposerToolbar`:
//! centred column (768 px for the empty draft, 1152 px once a session exists), 16 px
//! horizontal/bottom inset, 16 px rounded `bg-input` shell with 0.5 px `input-border`,
//! 12 px padding/gap, a multi-line `TextArea` (40–160 px, Enter submits, Shift+Enter
//! newlines, IME aware), leading toolbar controls (attach, model, reasoning, plan/mode)
//! and a 28 px circular send / stop action.

use rune::{
    Color, Cursor, Curve, Cx, Easing, El, FileDialogOptions, Key, KeyEvent, ScrollFade, ScrollSpec,
    Shape, Spring, SpringPair, TextStyle, Transition, Tx, col, el, row, text,
};
use rune_kit::{Kit, Placement, Popover, ScrollBar, Spinner, TextArea, TextAreaMetrics};

use crate::i18n::Locale;
use crate::icons;
use crate::m3_state::{MainView, SettingsSection};
use crate::protocol::{
    Attachment, BridgeError, ContextWindowUsage, ModelSelection, ModelsSelectParams, QueueItemView,
    QueueStateView, UsageState,
};
use crate::state::{AppState, BridgeStatus, MentionCandidate};
use crate::theme::ZCodeTokens;

/// 草稿首条消息切换、气泡飞行与输入框下移扩宽共用的临界阻尼 spring。
const DRAFT_TRANSITION_SPRING: Spring = Spring::new(0.40, 0.0);

/// Submit the composer with native motion: fly the prompt text into the optimistic
/// timeline bubble, keep a pinned timeline at its edge, and glide the scroll to bottom.
fn submit_with_motion(s: &mut AppState, tx: &mut Tx) {
    if s.editing_row.is_some() {
        if s.submit_editing_row() {
            s.update_mention_from_composer();
            tx.animated();
        }
        return;
    }
    if s.editing_queue_item.is_some() {
        if s.submit_editing_queue_item() {
            s.update_mention_from_composer();
            tx.animated();
        }
        return;
    }
    let was_at_bottom = s.timeline_at_bottom;
    let had_session = s.active_session_id.is_some();
    let was_draft = !had_session;
    let was_streaming = s
        .active_session_id
        .as_deref()
        .is_some_and(|sid| s.is_session_streaming(sid));
    let smooth = !s.settings.reduced_motion;
    if let Some(local_id) = s.submit_composer_returning_local_id() {
        if was_draft {
            if !smooth {
                return;
            }
            // 草稿首条消息：同一提交事务里直接切到会话骨架并从输入框飞向右上角气泡，
            // 输入框同时由居中位置下落并扩宽到会话宽度。
            tx.animated();
            tx.motion(DRAFT_TRANSITION_SPRING);
            tx.unclipped_flights();
            tx.launch("composer-input", format!("u-{local_id}/bubble"));
            return;
        }
        if !smooth {
            if !was_at_bottom {
                tx.scroll_to_y("timeline-scroll", f32::MAX);
            }
            return;
        }
        // 只有未贴底时才主动滚到底；已贴底时交给 stick_bottom + follow_edge +
        // 用户行 fold_glide(0.36) 平滑承接，避免提交瞬间强行 scroll_to_bottom 打断流式增长。
        if !was_at_bottom {
            tx.scroll_to("timeline-scroll", 0.0, f32::MAX);
        }
        tx.animated();
        tx.motion(Spring::new(0.36, 0.0));
        tx.follow_edge();
        if was_at_bottom && had_session {
            tx.unclipped_flights();
            let dest = format!("u-{local_id}/bubble");
            if was_streaming {
                tx.launch_rising("composer-input", dest, 106.0);
            } else {
                tx.launch("composer-input", dest);
            }
        }
    }
}

/// Build the bottom composer dock.
pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    let in_conversation = s.in_conversation_view();
    let max_width = if in_conversation {
        t.content_max_width
    } else {
        t.draft_max_width
    };

    let active_sid = s.active_session_id.clone();
    let queue_view = active_sid
        .as_deref()
        .and_then(|sid| s.snapshot(sid))
        .map(|snap| snap.queue_view());
    let has_queue = queue_view
        .as_ref()
        .is_some_and(|queue| !queue.items.is_empty());

    let mut stack = col()
        .key("composer-stack")
        .w_full()
        .max_w(max_width)
        .gap(if has_queue {
            0.0
        } else if in_conversation {
            8.0
        } else {
            10.0
        })
        // 不要使用 hold_landing_width()：它会把居中展开的输入框宽度首帧直接钉死到目标 1152px，
        // 而左边缘 x 仍在从草稿居中位往左插值，导致过渡前期右侧溢出并被窗口裁剪。
        .motion(DRAFT_TRANSITION_SPRING);
    if has_queue && let (Some(sid), Some(queue)) = (active_sid.as_deref(), queue_view.as_ref()) {
        stack = stack.child(queue_tray(s, sid, queue, t));
    }
    stack = stack.child(shell(s, t, k, in_conversation));
    if !in_conversation {
        stack = stack.child(quick_actions_row(s, t, k));
    }

    let composer_transition = Transition::asymmetric(
        Transition::offset(0.0, 6.0).combined(Transition::opacity()),
        Transition::opacity(),
    )
    .springs(SpringPair::new(
        Spring::new(0.40, 0.0),
        Spring::new(0.15, 0.0),
    ));

    col()
        .key("v4-composer")
        .w_full()
        .items_center()
        .px(t.conversation_inset)
        // Give the transcript a clear 8 px breathing gap above the composer
        // once a session exists (the empty welcome state keeps the full inset).
        .pt(if in_conversation { 8.0 } else { 0.0 })
        .pb(t.conversation_inset)
        .motion(DRAFT_TRANSITION_SPRING)
        .transition(composer_transition)
        .child(stack)
}

/// Mount the floating model / reasoning popovers into the root overlay layer.
pub fn push_overlays(
    s: &AppState,
    cx: &mut Cx<AppState>,
    t: &ZCodeTokens,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    // Match ZCode's menu surface: rounded-lg (8 px) popover fill + visible border.
    let mut pk = k.clone();
    pk.radius.md = t.radius_lg;
    pk.c.surface_raised = t.popover;
    let mut pm = pk
        .metrics
        .popover
        .unwrap_or_else(|| rune_kit::PopoverMetrics::kit(&pk));
    pm.border_width = 1.0;
    pm.border_color = Some(t.popover_border);
    pk.metrics.popover = Some(pm);

    Popover::new("composer-model-popover")
        .anchor_key("composer-model-pill")
        .content_key("composer-model-popover")
        .open(s.models.picker_open)
        .placement(Placement::TopEnd)
        .gutter(8.0)
        .width(288.0)
        .padding(4.0)
        .surface_fill(t.popover)
        .close_on_escape(true)
        .focus_return_key("composer-input")
        .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
            s.models.picker_open = false;
            s.pending_focus_composer = true;
            tx.focus("composer-input", false);
        })
        .child(model_picker(s, t, k))
        .build_overlay(&pk, layer);

    if let Some(content) = reasoning_picker(s, t, k) {
        Popover::new("composer-reasoning-popover")
            .anchor_key("composer-reasoning")
            .content_key("composer-reasoning-popover")
            .open(s.models.reasoning_open)
            .placement(Placement::TopEnd)
            .gutter(8.0)
            .width(180.0)
            .padding(4.0)
            .surface_fill(t.popover)
            .close_on_escape(true)
            .focus_return_key("composer-input")
            .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
                s.models.reasoning_open = false;
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
            })
            .child(content)
            .build_overlay(&pk, layer);
    }

    Popover::new("composer-draft-project-popover")
        .anchor_key("composer-draft-project-trigger")
        .content_key("composer-draft-project-popover")
        .open(s.draft_project_menu_open && s.active_session_id.is_none())
        .placement(Placement::TopStart)
        .gutter(6.0)
        .width(320.0)
        .padding(4.0)
        .surface_fill(t.popover)
        .label(composer_label(s, "Select project", "选择项目"))
        .close_on_escape(true)
        .focus_return_key("composer-input")
        .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
            s.draft_project_menu_open = false;
            s.pending_focus_composer = true;
            tx.focus("composer-input", false);
            tx.instant();
        })
        .child(draft_project_picker(s, t, k))
        .build_overlay(&pk, layer);

    Popover::new("composer-mode-menu")
        .anchor_key("composer-plan-mode")
        .content_key("composer-mode-menu")
        .open(s.composer_mode_menu_open)
        .placement(Placement::TopStart)
        .gutter(8.0)
        .width(280.0)
        .padding(4.0)
        .surface_fill(t.popover)
        .close_on_escape(true)
        .focus_return_key("composer-input")
        .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
            s.composer_mode_menu_open = false;
            s.pending_focus_composer = true;
            tx.focus("composer-input", false);
            tx.instant();
        })
        .child(mode_menu(s, t, k))
        .build_overlay(&pk, layer);

    if active_usage_snapshot(s)
        .and_then(|usage| usage.context_window.as_ref())
        .is_some_and(|context| context.max_tokens.unwrap_or(0) > 0)
    {
        Popover::new("composer-context-usage-popover")
            .anchor_key("composer-context-usage")
            .content_key("composer-context-usage-popover")
            .open(s.context_usage_popover_open)
            .placement(Placement::TopEnd)
            .gutter(8.0)
            .width(284.0)
            .padding(12.0)
            .surface_fill(t.popover)
            .close_on_escape(true)
            .focus_return_key("composer-input")
            .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
                s.context_usage_popover_open = false;
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
                tx.instant();
            })
            .child(context_usage_popover(s, t))
            .build_overlay(&pk, layer);
    }

    if s.mention_open {
        let fallback_w = if s.active_session_id.is_some() {
            t.content_max_width
        } else {
            t.draft_max_width
        };
        let measured = cx.layout_with("composer-shell", |r| r[2].round());
        let composer_w = measured
            .filter(|w| w.is_finite() && *w >= 240.0)
            .unwrap_or(fallback_w);
        Popover::new("composer-mention-popover")
            .anchor_key("composer-shell")
            .content_key("composer-mention-popover")
            .open(true)
            .placement(Placement::TopStart)
            .gutter(6.0)
            .width(composer_w)
            .padding(4.0)
            .surface_fill(t.popover)
            .close_on_escape(true)
            .non_blocking_dismiss(true)
            .focus_return(false)
            .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
                s.dismiss_mention();
                tx.instant();
            })
            .child(mention_panel(s, t, k))
            .build_overlay(&pk, layer);
    }
}

/// Rounded input shell: editor on top, toolbar underneath (12 px padding + gap).
fn shell(s: &AppState, t: &ZCodeTokens, k: &Kit, in_conversation: bool) -> El {
    let ty = t.typography();
    let streaming = s
        .active_session_id
        .as_deref()
        .is_some_and(|sid| s.is_session_streaming(sid));
    // Attachments count as draft content: send stays enabled even with an empty editor.
    let empty = s.composer_text().trim().is_empty() && s.composer_attachments.is_empty();

    let placeholder = if !in_conversation {
        s.tr("chat.placeholder.newTask")
    } else if streaming {
        s.tr("chat.placeholder.followUpQueue")
    } else {
        s.tr("chat.placeholder.followUpAsk")
    };

    // ZCode editor metrics: 14 px / 20 px line box, no inner padding (the shell owns the
    // 12 px padding), auto-growing from 2 lines (40 px) up to 8 lines (160 px).
    let mut editor_kit = k.clone();
    editor_kit.metrics.text_area = Some(TextAreaMetrics {
        style: TextStyle::new(t.text_base, 400.0).lh(20.0),
        padding: 0.0,
    });

    let editor = TextArea::new(&s.composer)
        .plain()
        .width(None)
        .auto_grow(2, 8)
        .animate_edit_layout()
        .scroll_fade(ScrollFade::feather(16.0).end_only())
        // Chat-composer Return semantics: Enter submits, Shift/Alt+Enter inserts a newline,
        // and an active IME preedit keeps Return for composition.
        .return_inserts_newline(false)
        .label(placeholder.clone())
        .placeholder(placeholder)
        .on_edit(|s: &mut AppState| &mut s.composer)
        .on_change(|s: &mut AppState, tx: &mut Tx| {
            let mention_was_open = s.mention_open;
            s.update_mention_from_composer();
            s.reset_prompt_history_nav();
            if mention_was_open || s.mention_open {
                tx.instant();
            } else {
                tx.follow_edge();
            }
        })
        .on_input_paste(
            |s: &mut AppState, content: &rune::ClipboardContent, tx: &mut Tx| {
                if let Some(img) = content.image() {
                    if s.attach_pasted_image(img.png()) {
                        tx.animated();
                        tx.follow_edge();
                        return true;
                    }
                }
                let files = content.files();
                if files.is_empty() {
                    return false;
                }
                for path in files {
                    s.attach_path(path.as_path());
                }
                tx.animated();
                tx.follow_edge();
                true
            },
        )
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape
                && (s.models.picker_open
                    || s.models.reasoning_open
                    || s.draft_project_menu_open
                    || s.composer_mode_menu_open
                    || s.context_usage_popover_open)
            {
                s.models.picker_open = false;
                s.models.reasoning_open = false;
                s.draft_project_menu_open = false;
                s.composer_mode_menu_open = false;
                s.context_usage_popover_open = false;
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
                tx.instant();
                return true;
            }
            let plain =
                !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.logo && !ev.mods.shift;
            if s.mention_open {
                if ev.key == Key::Escape {
                    s.dismiss_mention();
                    tx.instant();
                    return true;
                }
                if plain && !s.mention_candidates().is_empty() {
                    if ev.key == Key::Up {
                        s.step_mention(false);
                        tx.instant();
                        return true;
                    }
                    if ev.key == Key::Down {
                        s.step_mention(true);
                        tx.instant();
                        return true;
                    }
                    if ev.key == Key::Enter || ev.key == Key::Tab {
                        if s.accept_mention_selection() {
                            tx.instant();
                            return true;
                        }
                    }
                }
            }
            if ev.key == Key::Escape && !s.mention_open {
                if s.editing_row.is_some() {
                    s.cancel_editing_row();
                    s.update_mention_from_composer();
                    tx.instant();
                    return true;
                }
                if s.editing_queue_item.is_some() {
                    s.cancel_editing_queue_item();
                    s.update_mention_from_composer();
                    tx.instant();
                    return true;
                }
            }
            if plain
                && !s.models.picker_open
                && !s.models.reasoning_open
                && !s.composer_mode_menu_open
                && !s.context_usage_popover_open
            {
                if ev.key == Key::Up && s.step_prompt_history(true) {
                    tx.follow_edge();
                    return true;
                }
                if ev.key == Key::Down && s.step_prompt_history(false) {
                    tx.follow_edge();
                    return true;
                }
            }
            false
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| {
            submit_with_motion(s, tx);
        })
        .build(&editor_kit)
        .key("composer-input")
        .launch_fill(if in_conversation {
            t.input
        } else {
            t.background
        });

    let toolbar = row()
        .key("composer-toolbar")
        .w_full()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(8.0)
        .child({
            let mut leading = row()
                .key("composer-toolbar-leading")
                .items_center()
                .gap(4.0)
                .shrink_by(0.0)
                .child(attach_button(t, k))
                .child(plan_mode_pill(s, t, &ty, k));
            if s.settings.plan_enabled {
                leading = leading.child(plan_chip(s, t, &ty));
            }
            leading
        })
        .child({
            let mut trailing = row()
                .key("composer-toolbar-trailing")
                .items_center()
                .gap(4.0)
                .shrink_by(0.0)
                .child(model_pill(s, t, &ty, k));
            if !s.models.providers.is_empty() {
                trailing = trailing.child(reasoning_badge(s, t, &ty, k));
            }
            // 过渡窗口内延后挂载上下文用量环：若在输入框高速向右展开中途插入 28px 按钮，
            // trailing 容器的左边缘弹簧会因原有右向初速度过冲，把发送/停止按钮推到圆角框外。
            if !s.is_draft_transition_active()
                && let Some(context) = active_usage_snapshot(s)
                    .and_then(|usage| usage.context_window.as_ref())
                    .filter(|context| context.max_tokens.unwrap_or(0) > 0)
            {
                trailing = trailing.child(context_usage_button(s, context, t, k));
            }
            trailing.child(action_button(s, t, k, streaming, empty))
        });

    let focused = s.composer_focused;
    let border_color = if s.drop_hovering {
        t.brand
    } else if focused {
        t.input_border_focused
    } else {
        t.input_border
    };
    let fill_color = if s.drop_hovering {
        t.accent
    } else if focused {
        t.input_focused
    } else {
        t.input
    };
    let hover_border_color = if s.drop_hovering {
        t.brand
    } else {
        t.input_border_hover
    };
    // 统一外壳/内层 key 层级：输入框与工具栏不会在草稿↔会话切换时被重新挂载，
    // 仅切换外壳填充/边框/内边距与内层卡片样式，保证焦点、字形与飞行起点连续。
    let mut inner = col()
        .key("composer-inner")
        .w_full()
        .padding(t.composer_padding)
        .gap(t.composer_gap);
    if in_conversation {
        inner = inner.fill(Color::TRANSPARENT);
    } else {
        inner = inner
            .fill(if s.drop_hovering {
                t.accent
            } else {
                t.background
            })
            .radius(12.0)
            .border(1.0, t.border);
    }
    if s.editing_row.is_some() || s.editing_queue_item.is_some() {
        inner = inner.child(edit_mode_banner(s, t, &ty));
    }
    if !s.composer_attachments.is_empty() {
        inner = inner.child(attachments_row(s, t, &ty));
    }
    inner = inner.child(editor).child(toolbar);

    let mut shell = col()
        .key("composer-shell")
        .w_full()
        .radius(t.composer_radius)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .token_motion(k.motion.control)
        .on_focus_within_change(|s: &mut AppState, within, tx: &mut Tx| {
            if s.composer_focused != within {
                s.composer_focused = within;
                tx.animated();
            }
        });
    if in_conversation {
        shell = shell
            .fill(fill_color)
            .border(0.5, border_color)
            .hover_border(hover_border_color)
            .padding(0.0)
            .gap(0.0)
            .child(inner);
    } else {
        // ZCode 4.2.1 草稿态为双层卡片：外层较亮托盘承载项目选择行，内层较深圆角卡包裹编辑器和工具栏。
        shell = shell
            .fill(if s.drop_hovering { t.accent } else { t.card })
            .border(
                1.0,
                if s.drop_hovering {
                    t.brand
                } else if focused {
                    t.input_border_focused
                } else {
                    t.border
                },
            )
            .hover_border(hover_border_color)
            .padding(8.0)
            .gap(6.0)
            .child(draft_project_header(s, t, k))
            .child(inner);
    }

    // --shadow-composer-soft is transparent in Zai Dark and a soft two-layer shadow in Zai Light.
    if !t.mode.is_dark() {
        shell = shell.shadow(1.0, 3.0, Color::BLACK.alpha(0.04)).shadow(
            6.0,
            18.0,
            Color::BLACK.alpha(0.04),
        );
    }
    shell
}

fn composer_label(s: &AppState, en: &str, zh: &str) -> String {
    if matches!(s.locale, Locale::EnUs) {
        en.to_string()
    } else {
        zh.to_string()
    }
}

/// Integrated draft-header project switcher inside the composer shell.
fn draft_project_header(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let active = s.active_project();
    let has_active = active.is_some();
    let label = active
        .map(|project| project.name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| composer_label(s, "Select project", "选择项目"));
    let active_path = active
        .and_then(|project| {
            project
                .primary_root
                .clone()
                .or_else(|| project.roots.first().map(|root| root.root_path.clone()))
        })
        .unwrap_or_default();
    let menu_open = s.draft_project_menu_open;

    let mut trigger = row()
        .key("composer-draft-project-trigger")
        .role("button")
        .label(label.clone())
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(t.radius_lg)
        .fill(if menu_open {
            t.hover
        } else {
            Color::TRANSPARENT
        })
        .child(icons::icon_el(&icons::FOLDER, 14.0, t.foreground_subtle))
        .child(
            text(label)
                .font(ty.sm)
                .color(if has_active {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .max_w(260.0)
                .truncate(),
        )
        .child(icons::icon_el(
            &icons::CHEVRON_DOWN,
            13.0,
            t.foreground_subtle,
        ));
    if !active_path.is_empty() {
        trigger = trigger.help(active_path);
    }
    let trigger = trigger_interaction(trigger, t, k).on_press(|s: &mut AppState, tx: &mut Tx| {
        let opening = !s.draft_project_menu_open;
        s.close_all_popovers_except("draft-project");
        s.draft_project_menu_open = opening;
        if !opening {
            s.pending_focus_composer = true;
            tx.focus("composer-input", false);
        }
        tx.instant();
    });

    row()
        .key("composer-draft-project-header")
        .w_full()
        .items_center()
        .gap(6.0)
        .transition(
            Transition::asymmetric(Transition::opacity(), Transition::opacity()).springs(
                SpringPair::new(Spring::new(0.20, 0.0), Spring::new(0.12, 0.0)),
            ),
        )
        .child(trigger)
}

/// Floating project picker mounted inside composer-draft-project-popover.
fn draft_project_picker(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let active_id = s.active_project().map(|project| project.id.clone());
    let mut list = col().key("composer-draft-project-list").w_full().gap(1.0);
    let mut shown = 0usize;
    for project in &s.projects {
        if project.deleted || project.id.trim().is_empty() {
            continue;
        }
        shown += 1;
        let project_id = project.id.clone();
        let name = {
            let trimmed = project.name.trim();
            if trimmed.is_empty() {
                project.id.clone()
            } else {
                trimmed.to_string()
            }
        };
        let path = project
            .primary_root
            .clone()
            .or_else(|| project.roots.first().map(|root| root.root_path.clone()))
            .unwrap_or_default();
        let active = active_id.as_deref() == Some(project.id.as_str());

        let mut item = row()
            .key(format!("composer-draft-project-option-{}", project.id))
            .role("button")
            .label(name.clone())
            .w_full()
            .items_center()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .radius(t.radius_md)
            .child(icons::icon_el(&icons::FOLDER, 15.0, t.foreground_subtle))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text(name)
                            .font(ty.sm_medium)
                            .color(t.popover_foreground)
                            .truncate(),
                    )
                    .child(text(path).font(ty.xs).color(t.foreground_subtle).truncate()),
            );
        if active {
            item = item
                .fill(t.selected)
                .child(icons::icon_el(&icons::CHECK, 14.0, t.foreground));
        }
        let item =
            menu_row_interaction(item, t, k).on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.select_project(&project_id);
                s.draft_project_menu_open = false;
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
                tx.instant();
            });
        list = list.child(item);
    }
    if shown == 0 {
        list = list.child(
            row()
                .key("composer-draft-project-empty")
                .w_full()
                .px(8.0)
                .py(8.0)
                .child(
                    text(composer_label(s, "No projects yet", "还没有项目"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                ),
        );
    }

    let separator = row()
        .key("composer-draft-project-sep")
        .w_full()
        .px(6.0)
        .py(4.0)
        .child(el().w_full().h(1.0).fill(t.border));

    let add_project = menu_row_interaction(
        row()
            .key("composer-draft-project-add")
            .role("button")
            .label(composer_label(s, "Open project", "打开项目"))
            .w_full()
            .items_center()
            .gap(8.0)
            .px(8.0)
            .h(32.0)
            .radius(t.radius_md)
            .child(icons::icon_el(
                &icons::FOLDER_PLUS,
                15.0,
                t.foreground_subtle,
            ))
            .child(
                text(composer_label(s, "Open project", "打开项目"))
                    .font(ty.sm)
                    .color(t.popover_foreground),
            ),
        t,
        k,
    )
    .on_press(|s: &mut AppState, tx: &mut Tx| {
        s.draft_project_menu_open = false;
        s.begin_add_project_dialog();
        tx.instant();
    });

    col()
        .key("composer-draft-project-picker")
        .w_full()
        .gap(1.0)
        .child(list)
        .child(separator)
        .child(add_project)
}

#[derive(Clone, Copy)]
enum QuickAction {
    Weekly,
    FixBug,
    Slides,
    OffPeak,
}

fn quick_action_label(s: &AppState, action: QuickAction) -> String {
    match action {
        QuickAction::Weekly => composer_label(s, "Weekly report", "周报总结"),
        QuickAction::FixBug => composer_label(s, "Fix bug", "报错修复"),
        QuickAction::Slides => composer_label(s, "Create slides", "PPT 制作"),
        QuickAction::OffPeak => composer_label(s, "Off-peak task", "闲时任务"),
    }
}

fn quick_action_prompt(s: &AppState, action: QuickAction) -> String {
    match action {
        QuickAction::Weekly => composer_label(
            s,
            "Summarize this week's progress and draft a weekly report.",
            "帮我总结本周的工作进展，生成一份周报。",
        ),
        QuickAction::FixBug => {
            composer_label(s, "Help me find and fix a bug.", "帮我定位并修复一个报错。")
        }
        QuickAction::Slides => composer_label(
            s,
            "Help me create a slide deck.",
            "帮我制作一份 PPT 演示文稿。",
        ),
        QuickAction::OffPeak => String::new(),
    }
}

fn quick_action_pill(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    key: &str,
    icon: &'static rune::Icon,
    action: QuickAction,
) -> El {
    let ty = t.typography();
    let label = quick_action_label(s, action);
    let pill = row()
        .key(key.to_string())
        .role("button")
        .label(label.clone())
        .shrink_by(0.0)
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .radius(t.radius_lg)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover_fill(t.hover)
        .hover_border(t.border_hover)
        .hover_group()
        .child(icons::icon_el(icon, 14.0, t.foreground_subtle))
        .child(
            text(label)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .nowrap()
                .group_color(t.foreground),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            match action {
                QuickAction::OffPeak => {
                    s.m3.auto_page_tab = "automations".to_string();
                    s.m3.auto_inner_tab = "idle".to_string();
                    s.m3.auto_status_filter = "all".to_string();
                    s.m3.auto_editing_id = None;
                    s.m3.auto_runs_open_id = None;
                    s.m3.auto_create_menu_open = false;
                    s.m3.offpeak_form_open = true;
                    s.m3.data.remove("autoOffpeakEditingId");
                    s.m3.data.remove("autoUiFormError");
                    s.m3.offpeak_title.replace_text(String::new());
                    s.m3.offpeak_prompt.replace_text(String::new());
                    s.open_main_view(MainView::Automations);
                }
                _ => {
                    let prompt = quick_action_prompt(s, action);
                    s.set_composer_text(prompt);
                    s.pending_focus_composer = true;
                    tx.focus("composer-input", false);
                }
            }
            tx.instant();
        });
    trigger_interaction(pill, t, k)
}

fn quick_actions_row(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    row()
        .key("composer-quick-actions")
        .w_full()
        .items_center()
        .justify_center()
        .flex_wrap()
        .gap(8.0)
        .transition(
            Transition::asymmetric(
                Transition::opacity().combined(Transition::offset(0.0, 4.0)),
                Transition::opacity().combined(Transition::offset(0.0, 8.0)),
            )
            .springs(SpringPair::new(
                Spring::new(0.22, 0.0),
                Spring::new(0.14, 0.0),
            )),
        )
        .child(quick_action_pill(
            s,
            t,
            k,
            "composer-quick-action-weekly",
            &icons::CLOCK,
            QuickAction::Weekly,
        ))
        .child(quick_action_pill(
            s,
            t,
            k,
            "composer-quick-action-fix",
            &icons::BUG,
            QuickAction::FixBug,
        ))
        .child(quick_action_pill(
            s,
            t,
            k,
            "composer-quick-action-slides",
            &icons::PRESENTATION,
            QuickAction::Slides,
        ))
        .child(quick_action_pill(
            s,
            t,
            k,
            "composer-quick-action-offpeak",
            &icons::MOON,
            QuickAction::OffPeak,
        ))
}

/// Floating @ / slash completion panel body. Grouped by candidate kind with 32 px rows.
fn mention_panel(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let candidates = s.mention_candidates();
    let mut group_headers = 0usize;
    let mut last_group: Option<u8> = None;
    for candidate in &candidates {
        let group = match candidate {
            MentionCandidate::File(_) => 0,
            MentionCandidate::Command(_) => 1,
            MentionCandidate::Skill(_) => 2,
        };
        if last_group != Some(group) {
            group_headers += 1;
            last_group = Some(group);
        }
    }
    let rows_h = candidates.len() as f32 * 32.0 + group_headers as f32 * 32.0 + 4.0;
    let list_h = rows_h.clamp(32.0, 224.0);
    let mut list = col()
        .key("composer-mention-list")
        .w_full()
        .h(list_h)
        .clip_y()
        .gap(1.0)
        .motion(Spring::NONE)
        .scroll(ScrollSpec::default())
        .scroll_fade(
            ScrollFade::strength(24.0)
                .linear()
                .end_only()
                .with_end(ScrollFade::strength(8.0)),
        );
    if candidates.is_empty() {
        let loading_slash = s.mention_trigger == '/'
            && s.mention_commands.is_empty()
            && s.mention_skills.is_empty()
            && s.mention_query.is_empty();
        if loading_slash {
            return list.scroll_bar(k);
        }
        let empty_label = match s.locale {
            Locale::EnUs => "No matching results",
            Locale::ZhCn => "没有匹配结果",
        };
        return list.child(
            row()
                .key("composer-mention-empty")
                .w_full()
                .px(12.0)
                .py(12.0)
                .child(text(empty_label).font(ty.sm).color(t.foreground_subtle)),
        );
    }
    let active_index = s.mention_active_index.min(candidates.len() - 1);
    let mut current_group: Option<u8> = None;
    for (idx, candidate) in candidates.iter().enumerate() {
        let group = match candidate {
            MentionCandidate::File(_) => 0,
            MentionCandidate::Command(_) => 1,
            MentionCandidate::Skill(_) => 2,
        };
        if current_group != Some(group) {
            let header = match (s.locale, group) {
                (Locale::EnUs, 0) => "Files",
                (Locale::EnUs, 1) => "Commands",
                (Locale::EnUs, _) => "Skills",
                (_, 0) => "文件",
                (_, 1) => "命令",
                _ => "技能",
            };
            list = list.child(
                row()
                    .key(format!("composer-mention-group-{group}"))
                    .w_full()
                    .h(32.0)
                    .px(8.0)
                    .items_center()
                    .child(
                        text(header)
                            .font(ty.sm_medium)
                            .color(t.foreground_subtle)
                            .truncate(),
                    ),
            );
            current_group = Some(group);
        }
        let (icon, title, meta) = match candidate {
            MentionCandidate::File(file) => {
                (&icons::FILE, file.name.clone(), file.relative_path.clone())
            }
            MentionCandidate::Command(command) => (
                &icons::SQUARE_TERMINAL,
                format!("/{}", command.name),
                command
                    .description
                    .clone()
                    .filter(|detail| !detail.trim().is_empty())
                    .or_else(|| command.input_hint.clone())
                    .unwrap_or_default(),
            ),
            MentionCandidate::Skill(skill) => (
                &icons::WRENCH,
                skill.name.clone(),
                skill.description.clone().unwrap_or_default(),
            ),
        };
        let active = idx == active_index;
        let item = row()
            .key(format!("composer-mention-option-{idx}"))
            .role("option")
            .label(title.clone())
            .w_full()
            .h(32.0)
            .items_center()
            .gap(8.0)
            .px(8.0)
            .radius(t.radius_xl)
            .fill(if active {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(if active { t.selected } else { t.menu_hover })
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.mention_active_index = idx;
                if s.accept_mention_selection() {
                    tx.instant();
                    tx.focus("composer-input", false);
                }
            })
            .child(icons::icon_el(icon, 14.0, t.foreground_subtle))
            .child(
                text(title)
                    .font(ty.base)
                    .color(t.foreground)
                    .shrink()
                    .truncate(),
            )
            .child(el().grow(1.0))
            .child(
                text(meta)
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .max_w(220.0)
                    .truncate(),
            );
        list = list.child(item);
    }
    list.scroll_bar(k)
}

/// Queued follow-up tray tucked above the composer shell.
fn queue_tray(s: &AppState, sid: &str, queue: &QueueStateView, t: &ZCodeTokens) -> El {
    let mut panel = col()
        .key("composer-queue-tray")
        .w_full()
        .shrink_by(0.0)
        .fill(t.surface)
        .border(0.5, t.border)
        .corners([t.radius_2xl, t.radius_2xl, 0.0, 0.0])
        .padding(4.0)
        .pb(28.0)
        .mb(-28.0)
        .gap(2.0)
        .transition(
            Transition::offset(0.0, 4.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(
                    Spring::new(0.24, 0.0),
                    Spring::new(0.16, 0.0),
                )),
        );
    if !queue.auto_drain {
        panel = panel.child(queue_paused_banner(
            s,
            sid,
            queue.pause_reason.as_deref(),
            t,
        ));
    }
    for item in &queue.items {
        panel = panel.child(queue_row(s, sid, item, t));
    }
    panel
}

fn queue_paused_banner(s: &AppState, sid: &str, reason: Option<&str>, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let message = match (s.locale, reason) {
        (Locale::EnUs, Some("stopped")) => {
            "Queue paused because you interrupted the current response"
        }
        (Locale::EnUs, Some("error")) => {
            "Queue paused because the current response errored (nothing was lost)"
        }
        (Locale::EnUs, _) => "Queue paused",
        (_, Some("stopped")) => "由于你中断了当前响应，队列已暂停",
        (_, Some("error")) => "由于当前响应出错，队列已暂停（内容未丢失）",
        (_, _) => "队列已暂停",
    };
    let resume_label = match s.locale {
        Locale::EnUs => "Resume",
        Locale::ZhCn => "继续",
    };
    let sid_click = sid.to_string();
    let resume = row()
        .key("composer-queue-resume")
        .role("button")
        .label(resume_label)
        .h(24.0)
        .px(8.0)
        .items_center()
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.request_set_queue_auto_drain(&sid_click, true);
            tx.instant();
        })
        .child(text(resume_label).font(ty.sm_medium).color(t.foreground));
    row()
        .key("composer-queue-paused")
        .w_full()
        .min_h(40.0)
        .items_center()
        .gap(8.0)
        .px(8.0)
        .py(6.0)
        .radius(t.radius_xl)
        .border(0.5, t.border)
        .fill(t.card)
        .child(
            text(message)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(resume)
}

fn queue_row(s: &AppState, sid: &str, item: &QueueItemView, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let preview = if item.text.trim().is_empty() && !item.attachment_names.is_empty() {
        item.attachment_names.join(", ")
    } else {
        item.text.replace('\n', " ").replace('\r', " ")
    };
    let send_label = match s.locale {
        Locale::EnUs => "Send now",
        Locale::ZhCn => "立即",
    };
    let edit_label = match s.locale {
        Locale::EnUs => "Edit",
        Locale::ZhCn => "编辑",
    };
    let delete_label = match s.locale {
        Locale::EnUs => "Remove",
        Locale::ZhCn => "移除",
    };
    let sid_send = sid.to_string();
    let qid_send = item.queue_item_id.clone();
    let send = row()
        .key(format!("composer-queue-send-now-{}", item.queue_item_id))
        .role("button")
        .label(send_label)
        .h(24.0)
        .px(6.0)
        .gap(4.0)
        .items_center()
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .fill(t.secondary)
        .hover_fill(t.secondary.alpha(0.8))
        .press_fill(t.secondary.alpha(0.7))
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.request_send_queue_item_now(&sid_send, &qid_send);
            tx.instant();
        })
        .child(icons::icon_el(
            &icons::ARROW_UP_FROM_LINE,
            14.0,
            t.foreground_subtle,
        ))
        .child(text(send_label).font(ty.sm).color(t.foreground_subtle));
    let sid_edit = sid.to_string();
    let qid_edit = item.queue_item_id.clone();
    let edit_text = item.text.clone();
    let edit = queue_icon_button(
        format!("composer-queue-edit-{}", item.queue_item_id),
        edit_label,
        &icons::PENCIL,
        t,
        move |s: &mut AppState, tx: &mut Tx| {
            s.start_editing_queue_item(&sid_edit, qid_edit.clone(), edit_text.clone());
            s.update_mention_from_composer();
            tx.instant();
            tx.focus("composer-input", false);
        },
    );
    let sid_delete = sid.to_string();
    let qid_delete = item.queue_item_id.clone();
    let delete = queue_icon_button(
        format!("composer-queue-delete-{}", item.queue_item_id),
        delete_label,
        &icons::TRASH_2,
        t,
        move |s: &mut AppState, tx: &mut Tx| {
            s.request_delete_queue_item(&sid_delete, &qid_delete);
            tx.instant();
        },
    );
    row()
        .key(format!("composer-queue-item-{}", item.queue_item_id))
        .w_full()
        .min_h(32.0)
        .items_center()
        .gap(6.0)
        .px(6.0)
        .py(4.0)
        .radius(t.radius_xl)
        .hover_fill(t.hover)
        .transition(Transition::opacity().springs(SpringPair::new(
            Spring::new(0.20, 0.0),
            Spring::new(0.14, 0.0),
        )))
        .child(
            text(preview)
                .font(ty.base)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(send)
        .child(edit)
        .child(delete)
}

fn queue_icon_button(
    key: String,
    label: &'static str,
    icon: &'static rune::Icon,
    t: &ZCodeTokens,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .size(24.0, 24.0)
        .center()
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
        .child(icons::icon_el(icon, 14.0, t.foreground_subtle))
}

/// Inline edit-mode bar at the top of the composer shell.
fn edit_mode_banner(s: &AppState, t: &ZCodeTokens, ty: &crate::theme::ZCodeType) -> El {
    let editing_row = s.editing_row.as_ref();
    let label = if editing_row.is_some() {
        match s.locale {
            Locale::EnUs => "Editing previous message",
            Locale::ZhCn => "正在编辑上一条消息",
        }
    } else {
        match s.locale {
            Locale::EnUs => "Editing queued message",
            Locale::ZhCn => "正在编辑排队消息",
        }
    };
    let mut bar = row()
        .key("composer-edit-banner")
        .w_full()
        .items_center()
        .gap(8.0)
        .px(8.0)
        .py(5.0)
        .radius(t.radius_md)
        .fill(t.surface)
        .border(0.5, t.border)
        .transition(
            Transition::offset(0.0, 4.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(
                    Spring::new(0.24, 0.0),
                    Spring::new(0.16, 0.0),
                )),
        )
        .child(icons::icon_el(&icons::PENCIL, 14.0, t.foreground_subtle))
        .child(
            text(label)
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        );
    if let Some(edit) = editing_row {
        bar = bar.child(rewind_files_checkbox(edit.rewind_files, s.locale, t, ty));
    }
    let cancel_label = match s.locale {
        Locale::EnUs => "Cancel",
        Locale::ZhCn => "取消",
    };
    let cancel = row()
        .key("composer-edit-cancel")
        .role("button")
        .label(cancel_label)
        .h(24.0)
        .px(8.0)
        .items_center()
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if s.editing_row.is_some() {
                s.cancel_editing_row();
            } else {
                s.cancel_editing_queue_item();
            }
            s.update_mention_from_composer();
            tx.instant();
            tx.focus("composer-input", false);
        })
        .child(text(cancel_label).font(ty.sm).color(t.foreground_subtle));
    bar.child(cancel)
}

fn rewind_files_checkbox(
    checked: bool,
    locale: Locale,
    t: &ZCodeTokens,
    ty: &crate::theme::ZCodeType,
) -> El {
    let label = match locale {
        Locale::EnUs => "Rewind files too",
        Locale::ZhCn => "同时重置文件",
    };
    let mut box_el = el()
        .size(16.0, 16.0)
        .radius(4.0)
        .border(1.0, if checked { t.brand } else { t.border })
        .fill(if checked { t.brand } else { Color::TRANSPARENT })
        .center();
    if checked {
        box_el = box_el.child(icons::icon_el(&icons::CHECK, 12.0, t.foreground_inverse));
    }
    row()
        .key("composer-edit-rewind-files")
        .role("checkbox")
        .checked(checked)
        .label(label)
        .items_center()
        .gap(6.0)
        .h(24.0)
        .px(6.0)
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if let Some(edit) = s.editing_row.as_mut() {
                edit.rewind_files = !edit.rewind_files;
                tx.instant();
            }
        })
        .child(box_el)
        .child(text(label).font(ty.sm).color(t.foreground_subtle))
}

/// Shared hover/press/focus treatment for composer toolbar triggers.
fn trigger_interaction(el: El, t: &ZCodeTokens, k: &Kit) -> El {
    let el = el
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hover_fill(t.hover)
        .press_fill(t.selected);
    k.apply_interaction_motion(k.focus_ring(el, 1.5, -1.5))
}

/// Shared hover/press/focus treatment for popover menu rows.
fn menu_row_interaction(el: El, t: &ZCodeTokens, k: &Kit) -> El {
    let el = el
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hover_fill(t.menu_hover)
        .press_fill(t.selected);
    k.apply_interaction_motion(k.focus_ring(el, 1.5, -1.5))
}

/// OpenCode stop_glyph_swap: scale+opacity swap between distinct keyed glyphs.
fn glyph_swap(key: &'static str, glyph: El) -> El {
    glyph.key(key).transition(
        Transition::scale(0.5)
            .allow_small_scale()
            .combined(Transition::opacity())
            .springs(SpringPair::new(
                Spring::new(0.20, 0.0),
                Spring::new(0.14, 0.0),
            )),
    )
}

/// Leading `+` attachment button (28 px, rounded-lg, 16 px Plus glyph).
/// Opens Rune's native multi-file picker and attaches every chosen path.
fn attach_button(t: &ZCodeTokens, k: &Kit) -> El {
    let button = row()
        .key("composer-attach")
        .role("button")
        .label("Attach")
        .size(28.0, 28.0)
        .center()
        .radius(t.radius_lg)
        .child(icons::icon_default(&icons::PLUS, t.foreground_subtle))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            open_attach_dialog(s, tx);
        });
    trigger_interaction(button, t, k)
}

/// Start the native multi-file picker for composer attachments.
fn open_attach_dialog(s: &mut AppState, tx: &mut Tx) {
    // Only one OS picker can be presented at a time; keep an in-flight dialog's pending record.
    if s.pending_file_dialog.is_some() {
        return;
    }
    s.begin_attach_dialog();
    let title = match s.locale {
        Locale::EnUs => "Attach files",
        Locale::ZhCn => "添加附件",
    };
    let options = FileDialogOptions {
        title: title.to_string(),
        ..Default::default()
    };
    tx.open_files(options, |s: &mut AppState, result, tx: &mut Tx| {
        s.clear_pending_file_dialog();
        match result {
            Ok(Some(paths)) => {
                if !paths.is_empty() {
                    for path in paths {
                        s.attach_path(path);
                    }
                    tx.animated();
                    tx.follow_edge();
                }
            }
            Ok(None) => {}
            Err(err) => {
                s.last_error = Some(BridgeError {
                    code: String::new(),
                    message: attach_dialog_error_message(s, &err),
                    details: None,
                    retryable: Some(true),
                });
            }
        }
    });
}

fn attach_dialog_error_message(s: &AppState, err: &rune::FileDialogError) -> String {
    let base = match s.locale {
        Locale::EnUs => {
            "Couldn't open the file picker. Check that a system file dialog service is available, then try again."
        }
        Locale::ZhCn => "无法打开文件选择器，请确认系统文件对话框服务可用后重试。",
    };
    let detail = err.to_string();
    let detail = detail.trim();
    if detail.is_empty() {
        base.to_string()
    } else {
        format!("{base} ({detail})")
    }
}

/// Wrapping row of composer attachment chips, placed above the editor inside the shell.
fn attachments_row(s: &AppState, t: &ZCodeTokens, ty: &crate::theme::ZCodeType) -> El {
    let mut row_el = row()
        .key("composer-attachments")
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(8.0)
        .transition(
            Transition::opacity().springs(SpringPair::new(Spring::new(0.36, 0.0), Spring::NONE)),
        );
    for attachment in &s.composer_attachments {
        row_el = row_el.child(attachment_chip(attachment, t, ty));
    }
    row_el
}

fn attachment_chip(attachment: &Attachment, t: &ZCodeTokens, ty: &crate::theme::ZCodeType) -> El {
    let icon = attachment_icon(attachment);
    let size_label = format_attachment_size(attachment.size_bytes);
    let path_for_remove = attachment.path.clone();
    row()
        .key(format!("composer-attachment-{}", attachment.path))
        .role("group")
        .label(attachment.path.clone())
        .h(40.0)
        .items_center()
        .gap(8.0)
        .pl(8.0)
        .pr(4.0)
        .radius(t.radius_lg)
        .fill(t.surface)
        .border(0.5, t.border)
        .child(icons::icon_el(icon, 16.0, t.foreground_subtle))
        .child(
            text(attachment.name.clone())
                .font(ty.sm_medium)
                .color(t.foreground)
                .max_w(200.0)
                .truncate(),
        )
        .child(text(size_label).font(ty.sm).color(t.foreground_subtlest))
        .child(
            row()
                .key(format!("composer-attachment-remove-{}", attachment.path))
                .role("button")
                .label(format!("Remove {}", attachment.name))
                .size(24.0, 24.0)
                .center()
                .radius(t.radius_md)
                .child(icons::icon_el(&icons::X, 14.0, t.foreground_subtle))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if s.remove_composer_attachment(&path_for_remove) {
                        tx.animated();
                        tx.follow_edge();
                    }
                }),
        )
}

fn attachment_icon(attachment: &Attachment) -> &'static rune::Icon {
    match attachment.kind.as_deref() {
        Some("image") => &icons::IMAGE,
        Some("text") => {
            if is_code_attachment(&attachment.name)
                || attachment.mime_type.as_deref().is_some_and(is_code_mime)
            {
                &icons::FILE_CODE
            } else {
                &icons::FILE_TEXT
            }
        }
        Some("pdf") | Some("office") => &icons::FILE_TEXT,
        Some("media") | Some("binary") => &icons::FILE,
        _ => {
            let mime = attachment.mime_type.as_deref();
            if is_code_attachment(&attachment.name) || mime.is_some_and(is_code_mime) {
                &icons::FILE_CODE
            } else if mime.is_some_and(|value| value.starts_with("image/"))
                || has_extension(&attachment.name, IMAGE_EXTENSIONS)
            {
                &icons::IMAGE
            } else if mime.is_some_and(|value| value.starts_with("text/"))
                || has_extension(&attachment.name, DOCUMENT_EXTENSIONS)
            {
                &icons::FILE_TEXT
            } else {
                &icons::FILE
            }
        }
    }
}

const CODE_EXTENSIONS: &[&str] = &[
    ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".json", ".py", ".go", ".sh", ".bash", ".html",
    ".htm", ".css", ".toml", ".yaml", ".yml", ".c", ".h", ".cpp", ".hpp",
];
const IMAGE_EXTENSIONS: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp", ".ico", ".avif",
];
const DOCUMENT_EXTENSIONS: &[&str] = &[
    ".md",
    ".markdown",
    ".mdx",
    ".txt",
    ".rst",
    ".pdf",
    ".doc",
    ".docx",
    ".xls",
    ".xlsx",
    ".ppt",
    ".pptx",
    ".odt",
    ".ods",
    ".odp",
];

fn is_code_attachment(name: &str) -> bool {
    has_extension(name, CODE_EXTENSIONS)
}

fn is_code_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    lower.contains("json")
        || lower.contains("javascript")
        || lower.contains("typescript")
        || lower.contains("xml")
        || lower.contains("toml")
        || lower.contains("yaml")
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    let lower = name.to_ascii_lowercase();
    extensions.iter().any(|ext| lower.ends_with(ext))
}

fn format_attachment_size(size_bytes: Option<u64>) -> String {
    match size_bytes {
        Some(bytes) => format_bytes(bytes),
        None => "—".to_string(),
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value < KB {
        format!("{bytes} B")
    } else if value < MB {
        format_decimal(value / KB, "KB")
    } else if value < GB {
        format_decimal(value / MB, "MB")
    } else {
        format_decimal(value / GB, "GB")
    }
}

fn format_decimal(value: f64, unit: &str) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded.fract().abs() < f64::EPSILON {
        format!("{rounded:.0} {unit}")
    } else {
        format!("{rounded:.1} {unit}")
    }
}

/// Model selector pill (Package icon, single-line model id, chevron). Toggles the model picker.
fn model_pill(s: &AppState, t: &ZCodeTokens, ty: &crate::theme::ZCodeType, k: &Kit) -> El {
    let no_models = s.models.providers.is_empty();
    let active = s.models.active_selection.as_ref();
    let label = if no_models {
        s.tr("chat.toolbar.model.manageModels")
    } else {
        active
            .map(|sel| sel.model_id.clone())
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| s.tr("chat.toolbar.combined.selectModel"))
    };
    let full_label = if no_models {
        label.clone()
    } else {
        active
            .map(|sel| {
                format!(
                    "{} / {}",
                    provider_display(s, &sel.provider_id),
                    sel.model_id
                )
            })
            .unwrap_or_else(|| s.tr("chat.toolbar.model.label"))
    };

    let pill = row()
        .key("composer-model-pill")
        .role("button")
        .label(full_label)
        .items_center()
        .gap(4.0)
        .h(28.0)
        .px(8.0)
        .radius(t.radius_lg)
        .child(icons::icon_default(&icons::PACKAGE, t.foreground_subtle))
        .child(
            text(label)
                .font(ty.base)
                .color(t.foreground)
                .max_w(180.0)
                .truncate(),
        )
        .child(icons::icon_el(
            &icons::CHEVRON_DOWN,
            14.0,
            t.foreground_subtle,
        ))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if s.models.providers.is_empty() {
                s.close_all_popovers_except("model");
                s.open_settings_section(SettingsSection::ModelProvider);
                tx.instant();
                return;
            }
            let opening = !s.models.picker_open;
            s.close_all_popovers_except("model");
            s.models.picker_open = opening;
            tx.animated();
            if !opening {
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
            }
            if opening
                && s.models.providers.is_empty()
                && s.connection.status == BridgeStatus::Ready
            {
                let _ = s.request_models_list(None);
            }
        });
    let pill = trigger_interaction(pill, t, k);
    if s.models.picker_open && !no_models {
        pill.fill(t.hover)
    } else {
        pill
    }
}

/// Reasoning-effort badge (Brain icon + current level + chevron). Toggles the effort picker.
fn reasoning_badge(s: &AppState, t: &ZCodeTokens, ty: &crate::theme::ZCodeType, k: &Kit) -> El {
    let active_level = s
        .models
        .active_selection
        .as_ref()
        .and_then(|sel| sel.reasoning_level())
        .filter(|level| !level.trim().is_empty())
        .map(ToOwned::to_owned);
    let levels = s.models.selected_reasoning_levels();
    let level = active_level
        .or_else(|| levels.first().cloned())
        .unwrap_or_default();
    let label = reasoning_text(s, &level);

    let badge = row()
        .key("composer-reasoning")
        .role("button")
        .label(s.tr("chat.toolbar.thoughtLevel.label"))
        .items_center()
        .gap(4.0)
        .h(28.0)
        .px(6.0)
        .radius(t.radius_lg)
        .child(icons::icon_default(&icons::BRAIN, t.foreground_subtle))
        .child(text(label).font(ty.base).color(t.foreground))
        .child(icons::icon_el(
            &icons::CHEVRON_DOWN,
            14.0,
            t.foreground_subtle,
        ))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let opening = !s.models.reasoning_open;
            s.close_all_popovers_except("reasoning");
            s.models.reasoning_open = opening;
            tx.animated();
            if !opening {
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
            }
        });
    let badge = trigger_interaction(badge, t, k);
    if s.models.reasoning_open {
        badge.fill(t.hover)
    } else {
        badge
    }
}

/// Plan / mode capsule. Enabled Plan uses the accent surface; otherwise shows the active mode.
fn permission_mode_display(s: &AppState, mode: &str) -> (&'static rune::Icon, String) {
    match mode.trim() {
        "guarded" => (
            &icons::SHIELD_CHECK,
            composer_label(s, "Autonomous", "自主模式"),
        ),
        "yolo" => (
            &icons::SHIELD_ALERT,
            composer_label(s, "Full access", "完全访问"),
        ),
        // Historical edit mode is not offered in the 4.2.1 menu, but must still display truthfully.
        "edit" => (&icons::PENCIL, composer_label(s, "Edit mode", "编辑模式")),
        "build" | "default" | "" => (
            &icons::HAND,
            composer_label(s, "Confirm before edits", "变更前确认"),
        ),
        other => (&icons::TARGET, mode_text(s, other)),
    }
}

/// Permission / mode trigger capsule. Toggles the real 4-item mode menu; Plan is a separate chip.
fn plan_mode_pill(s: &AppState, t: &ZCodeTokens, ty: &crate::theme::ZCodeType, k: &Kit) -> El {
    let (mode_icon, label) = permission_mode_display(s, s.settings.mode.as_str());
    let ink = t.foreground_subtle;
    let menu_open = s.composer_mode_menu_open;

    let pill = row()
        .key("composer-plan-mode")
        .role("button")
        .label(label.clone())
        .items_center()
        .gap(4.0)
        .h(28.0)
        .px(8.0)
        .radius(t.radius_lg)
        .fill(if menu_open {
            t.hover
        } else {
            Color::TRANSPARENT
        })
        .child(icons::icon_el(mode_icon, 14.0, ink))
        .child(text(label).font(ty.base).color(ink))
        .child(icons::icon_el(&icons::CHEVRON_DOWN, 12.0, ink))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let opening = !s.composer_mode_menu_open;
            s.close_all_popovers_except("composer-mode");
            s.composer_mode_menu_open = opening;
            if !opening {
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
            }
            tx.instant();
        });
    trigger_interaction(pill, t, k)
}

/// Compact accent Plan chip beside the permission trigger; × clears plan mode independently.
fn plan_chip(s: &AppState, t: &ZCodeTokens, ty: &crate::theme::ZCodeType) -> El {
    let label = composer_label(s, "Plan", "计划模式");
    let ink = t.interaction_ask_foreground;
    row()
        .key("composer-plan-chip")
        .items_center()
        .gap(3.0)
        .h(24.0)
        .pl(7.0)
        .pr(4.0)
        .radius(t.radius_full)
        .fill(t.accent)
        .border(1.0, ink.alpha(0.22))
        .child(icons::icon_el(&icons::LIGHTBULB, 12.0, ink))
        .child(text(label).font(ty.xs_medium).color(ink))
        .child(
            row()
                .key("composer-plan-chip-clear")
                .role("button")
                .label(composer_label(s, "Turn off plan mode", "关闭计划模式"))
                .size(16.0, 16.0)
                .center()
                .radius(t.radius_full)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .hover_fill(ink.alpha(0.16))
                .press_fill(ink.alpha(0.24))
                .focus_ring(1.5, 1.0, t.border_focus)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    s.set_plan_enabled(false);
                    tx.instant();
                })
                .child(icons::icon_el(&icons::X, 10.0, ink)),
        )
}

fn mode_menu(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mode = s.settings.mode.trim();
    let plan_on = s.settings.plan_enabled;
    let plan_title = composer_label(s, "Plan mode", "计划模式");
    let plan_subtitle = composer_label(s, "Plan before editing.", "编辑前先出计划。");
    let mut plan_row = row()
        .key("composer-mode-plan")
        .role("checkbox")
        .checked(plan_on)
        .label(format!("{plan_title}: {plan_subtitle}"))
        .w_full()
        .items_center()
        .gap(10.0)
        .px(10.0)
        .py(8.0)
        .radius(t.radius_md)
        .fill(if plan_on {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .child(icons::icon_el(&icons::LIGHTBULB, 16.0, t.foreground_subtle))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(plan_title)
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .truncate(),
                )
                .child(
                    text(plan_subtitle)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate(),
                ),
        );
    if plan_on {
        plan_row = plan_row.child(
            icons::icon_el(&icons::CHECK, 14.0, t.foreground).key("composer-mode-plan-check"),
        );
    }
    let plan_row =
        menu_row_interaction(plan_row, t, k).on_press(|s: &mut AppState, tx: &mut Tx| {
            // Radix checkbox item stays open so users can flip Plan alongside the permission radio.
            s.set_plan_enabled(!s.settings.plan_enabled);
            tx.instant();
        });

    let divider = row()
        .key("composer-mode-divider")
        .w_full()
        .px(4.0)
        .py(3.0)
        .child(el().w_full().h(1.0).fill(t.border));

    let build_selected = matches!(mode, "" | "build" | "default");
    col()
        .key("composer-mode-menu-body")
        .w_full()
        .gap(2.0)
        .child(plan_row)
        .child(divider)
        .child(mode_menu_row(
            t,
            k,
            "composer-mode-build",
            &icons::HAND,
            composer_label(s, "Confirm before edits", "变更前确认"),
            composer_label(s, "Ask before editing files.", "改文件前先问我。"),
            build_selected,
            "build",
        ))
        .child(mode_menu_row(
            t,
            k,
            "composer-mode-guarded",
            &icons::SHIELD_CHECK,
            composer_label(s, "Autonomous", "自主模式"),
            composer_label(s, "Ask when risky", "在有风险时询问"),
            mode == "guarded",
            "guarded",
        ))
        .child(mode_menu_row(
            t,
            k,
            "composer-mode-yolo",
            &icons::SHIELD_ALERT,
            composer_label(s, "Full access", "完全访问"),
            composer_label(s, "Reduce confirmation prompts.", "减少确认次数。"),
            mode == "yolo",
            "yolo",
        ))
}

fn mode_menu_row(
    t: &ZCodeTokens,
    k: &Kit,
    key: &str,
    icon: &'static rune::Icon,
    title: String,
    subtitle: String,
    selected: bool,
    mode: &'static str,
) -> El {
    let ty = t.typography();
    let mut item = row()
        .key(key.to_string())
        .role("radio")
        .checked(selected)
        .label(format!("{title}: {subtitle}"))
        .w_full()
        .items_center()
        .gap(10.0)
        .px(10.0)
        .py(8.0)
        .radius(t.radius_md)
        .child(icons::icon_el(icon, 16.0, t.foreground_subtle))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(title)
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .truncate(),
                )
                .child(
                    text(subtitle)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate(),
                ),
        );
    if selected {
        item = item.child(icons::icon_el(&icons::CHECK, 14.0, t.foreground));
    }
    menu_row_interaction(item, t, k).on_press(move |s: &mut AppState, tx: &mut Tx| {
        s.composer_mode_menu_open = false;
        s.request_set_permission_mode(mode);
        if !s.yolo_confirm_open {
            s.pending_focus_composer = true;
            tx.focus("composer-input", false);
        }
        tx.instant();
    })
}

fn active_usage_snapshot(s: &AppState) -> Option<&UsageState> {
    s.active_session_id
        .as_deref()
        .and_then(|sid| s.snapshot(sid))
        .map(|snapshot| &snapshot.usage)
}

fn usage_percentage(used: i64, max: i64) -> f32 {
    if max <= 0 {
        0.0
    } else {
        (used.max(0) as f32 / max as f32 * 100.0).max(0.0)
    }
}

fn usage_ring_color(pct: f32, t: &ZCodeTokens) -> Color {
    if pct >= 95.0 {
        t.destructive
    } else if pct >= 80.0 {
        t.warning
    } else {
        t.foreground_subtle
    }
}

fn format_scaled_tokens(value: f64, suffix: &str) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded.fract().abs() < f64::EPSILON {
        format!("{rounded:.0}{suffix}")
    } else {
        format!("{rounded:.1}{suffix}")
    }
}

fn format_token_count(value: i64) -> String {
    let value = value.max(0);
    if value >= 1_000_000 {
        format_scaled_tokens(value as f64 / 1_000_000.0, "M")
    } else if value >= 1_000 {
        format_scaled_tokens(value as f64 / 1_000.0, "K")
    } else {
        value.to_string()
    }
}

fn ring_arc_points(cx: f32, cy: f32, radius: f32, start: f32, sweep: f32) -> Vec<[f32; 2]> {
    let steps = ((sweep.abs() / std::f32::consts::TAU * 48.0).ceil().max(2.0)) as usize;
    (0..=steps)
        .map(|index| {
            let angle = start + sweep * index as f32 / steps as f32;
            [cx + radius * angle.cos(), cy + radius * angle.sin()]
        })
        .collect()
}

fn context_ring_shape(size: f32, fraction: f32, track: Color, progress: Color) -> Shape {
    let cx = size * 0.5;
    let cy = size * 0.5;
    let radius = (size * 0.5 - 1.5).max(1.0);
    let start = -std::f32::consts::FRAC_PI_2;
    let mut shape = Shape::new();
    shape = shape.stroke(
        ring_arc_points(cx, cy, radius, start, std::f32::consts::TAU),
        2.0,
        track,
    );
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        shape = shape.stroke(
            ring_arc_points(cx, cy, radius, start, fraction * std::f32::consts::TAU),
            2.0,
            progress,
        );
    }
    shape
}

fn context_usage_button(
    s: &AppState,
    context: &ContextWindowUsage,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let max = context.max_tokens.unwrap_or(0).max(0);
    let used = context.used_tokens.unwrap_or(0).max(0);
    let pct = usage_percentage(used, max);
    let fraction = (pct / 100.0).clamp(0.0, 1.0);
    let color = usage_ring_color(pct, t);
    let detail = format!(
        "{} / {} ({:.0}%)",
        format_token_count(used),
        format_token_count(max),
        pct
    );
    let label = composer_label(s, "Context usage", "上下文用量");
    let ring = el()
        .key("composer-context-usage-ring")
        .size(20.0, 20.0)
        .shape(context_ring_shape(20.0, fraction, t.border, color));
    let button = row()
        .key("composer-context-usage")
        .role("button")
        .label(format!("{label}: {detail}"))
        .help(detail)
        .size(24.0, 24.0)
        .center()
        .radius(t.radius_full)
        .fill(if s.context_usage_popover_open {
            t.hover
        } else {
            Color::TRANSPARENT
        })
        .child(ring)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let opening = !s.context_usage_popover_open;
            s.close_all_popovers_except("context-usage");
            s.context_usage_popover_open = opening;
            if !opening {
                s.pending_focus_composer = true;
                tx.focus("composer-input", false);
            }
            tx.instant();
        });
    trigger_interaction(button, t, k)
}

fn context_stat_row(key: &str, label: String, value: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(
            text(label)
                .font(ty.xs)
                .color(t.foreground_subtle)
                .min_w(0.0)
                .truncate(),
        )
        .child(text(value).font(ty.xs_medium).color(t.foreground_subtle))
}

fn context_usage_popover(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let Some(usage) = active_usage_snapshot(s) else {
        return col().key("composer-context-usage-body").w_full();
    };
    let Some(context) = usage
        .context_window
        .as_ref()
        .filter(|context| context.max_tokens.unwrap_or(0) > 0)
    else {
        return col().key("composer-context-usage-body").w_full();
    };
    let max = context.max_tokens.unwrap_or(0).max(0);
    let used = context.used_tokens.unwrap_or(0).max(0);
    let pct = usage_percentage(used, max);
    let bar_color = usage_ring_color(pct, t);
    let mut content = col()
        .key("composer-context-usage-body")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .key("composer-context-usage-header")
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(
                    text(composer_label(s, "Context usage", "上下文用量"))
                        .font(ty.sm_medium)
                        .color(t.foreground),
                )
                .child(
                    text(format!("{pct:.0}%"))
                        .key("composer-context-usage-percent")
                        .font(ty.sm_medium)
                        .color(bar_color),
                ),
        )
        .child(
            text(format!(
                "{} / {}",
                format_token_count(used),
                format_token_count(max)
            ))
            .key("composer-context-usage-tokens")
            .font(ty.base_medium)
            .color(t.foreground),
        );
    let mut bar = row()
        .key("composer-context-usage-bar")
        .w_full()
        .h(6.0)
        .radius(t.radius_full)
        .fill(t.surface_hover);
    if pct >= 100.0 {
        bar = bar.child(
            el().key("composer-context-usage-fill")
                .w_full()
                .h(6.0)
                .radius(t.radius_full)
                .fill(bar_color),
        );
    } else if pct > 0.0 {
        bar = bar
            .child(
                el().key("composer-context-usage-fill")
                    .h(6.0)
                    .radius(t.radius_full)
                    .fill(bar_color)
                    .grow(pct),
            )
            .child(
                el().key("composer-context-usage-rest")
                    .h(6.0)
                    .grow(100.0 - pct),
            );
    }
    content = content.child(bar);
    if let Some(threshold) = context
        .auto_compact_threshold_tokens
        .filter(|value| *value > 0)
    {
        content = content.child(context_stat_row(
            "composer-context-threshold",
            composer_label(s, "Auto-compact threshold", "自动压缩阈值"),
            format_token_count(threshold),
            t,
        ));
    }
    if let Some(cumulative) = usage.cumulative.as_ref() {
        let input = cumulative.input_tokens.unwrap_or(0).max(0);
        let cache_read = cumulative.cache_read_tokens.unwrap_or(0).max(0);
        let cache_write = cumulative.cache_write_tokens.unwrap_or(0).max(0);
        if cache_read > 0 || input > 0 {
            let denom = input + cache_read;
            let hit = if denom > 0 {
                cache_read as f32 / denom as f32 * 100.0
            } else {
                0.0
            };
            content = content.child(
                col()
                    .key("composer-context-cache-stats")
                    .w_full()
                    .gap(4.0)
                    .child(context_stat_row(
                        "composer-context-cache-read",
                        composer_label(s, "Cache read", "缓存读取"),
                        format_token_count(cache_read),
                        t,
                    ))
                    .child(context_stat_row(
                        "composer-context-cache-write",
                        composer_label(s, "Cache write", "缓存写入"),
                        format_token_count(cache_write),
                        t,
                    ))
                    .child(context_stat_row(
                        "composer-context-cache-hit",
                        composer_label(s, "Cache hit rate", "缓存命中率"),
                        format!("{hit:.0}%"),
                        t,
                    )),
            );
        }
    }
    let compact_label = composer_label(s, "Compact context", "压缩上下文");
    content = content.child(
        row()
            .key("composer-context-compact")
            .role("button")
            .label(compact_label.clone())
            .w_full()
            .h(32.0)
            .items_center()
            .justify_center()
            .gap(6.0)
            .radius(t.radius_md)
            .fill(t.secondary)
            .hover_fill(t.secondary.alpha(0.8))
            .press_fill(t.secondary.alpha(0.7))
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .child(icons::icon_el(&icons::MINIMIZE_2, 14.0, t.foreground))
            .child(text(compact_label).font(ty.sm_medium).color(t.foreground))
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                let Some(sid) = s.active_session_id.clone() else {
                    s.push_ui_notice(composer_label(
                        s,
                        "No active session to compact.",
                        "没有可压缩的会话。",
                    ));
                    tx.instant();
                    return;
                };
                if s.is_session_streaming(&sid) {
                    s.push_ui_notice(composer_label(
                        s,
                        "Wait for the current response to finish before compacting.",
                        "请等待当前响应结束后再压缩上下文。",
                    ));
                    tx.instant();
                    return;
                }
                match s.request_session_send(&sid, "/compact") {
                    Ok(_) => {
                        s.context_usage_popover_open = false;
                        s.pending_focus_composer = true;
                        tx.focus("composer-input", false);
                    }
                    Err(_) => {
                        s.push_ui_notice(composer_label(
                            s,
                            "Unable to compact context right now.",
                            "暂时无法压缩上下文。",
                        ));
                    }
                }
                tx.instant();
            }),
    );
    content
}

/// 28 px circular primary action: brand send arrow, or secondary stop square while streaming.
fn action_button(s: &AppState, t: &ZCodeTokens, k: &Kit, streaming: bool, empty: bool) -> El {
    // Matches ZCode: while running with an empty draft the button stops; typing switches it back
    // to send so the follow-up is queued. An in-flight send keeps the spinner until the command
    // settles.
    let pending = s.pending_send.is_some();
    let show_stop = streaming && empty && !pending;
    if show_stop {
        let stop = row()
            .key("composer-stop")
            .role("button")
            .label(s.tr("chat.stop"))
            .size(t.send_button_size, t.send_button_size)
            .center()
            .radius(t.radius_full)
            .fill(t.secondary)
            .hover_fill(t.secondary.alpha(0.8))
            .press_fill(t.secondary.alpha(0.7))
            .cursor(Cursor::Pointer)
            .focusable(true)
            .child(glyph_swap(
                "composer-stop-square",
                icons::stop_square(t.foreground),
            ))
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                let _ = s.cancel_active_session();
                tx.animated();
            });
        return k.apply_interaction_motion(k.focus_ring(stop, 1.5, -1.5));
    }

    let mut send = row()
        .key("composer-send")
        .role("button")
        .label(s.tr("chat.send"))
        .size(t.send_button_size, t.send_button_size)
        .center()
        .radius(t.radius_full)
        .fill(t.brand)
        .hover_fill(t.brand.alpha(0.8))
        .press_fill(t.brand.alpha(0.7))
        .cursor(Cursor::Pointer)
        .focusable(true);
    send = k.apply_interaction_motion(k.focus_ring(send, 1.5, -1.5));
    if pending {
        send = send.opacity(0.5).disabled(true).child(glyph_swap(
            "composer-send-spinner",
            Spinner::new()
                .size(16.0)
                .color(t.foreground_inverse)
                .build(k),
        ));
    } else if empty {
        send = send.opacity(0.4).disabled(true).child(glyph_swap(
            "composer-send-arrow",
            icons::send_arrow(t.foreground_inverse),
        ));
    } else {
        send = send
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                submit_with_motion(s, tx);
            })
            .child(glyph_swap(
                "composer-send-arrow",
                icons::send_arrow(t.foreground_inverse),
            ));
    }
    send
}

/// Provider / model picker content mounted inside `composer-model-popover`.
fn model_picker(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let active = s.models.active_selection.as_ref();
    let active_provider = active.map(|sel| sel.provider_id.clone());
    let active_model = active.map(|sel| sel.model_id.clone());
    let active_level = active
        .and_then(|sel| sel.reasoning_level())
        .map(ToOwned::to_owned);

    let mut header_rows = 0usize;
    let mut model_rows = 0usize;
    for provider in &s.models.providers {
        if provider.models.is_empty() {
            continue;
        }
        header_rows += 1;
        model_rows += provider.models.len();
    }
    let model_rows_h = header_rows as f32 * 32.0 + model_rows as f32 * 32.0 + 4.0;
    let model_list_h = model_rows_h.clamp(32.0, 320.0);
    let mut list = col()
        .key("composer-model-list")
        .w_full()
        .h(model_list_h)
        .clip_y()
        .gap(1.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(
            ScrollFade::strength(24.0)
                .linear()
                .end_only()
                .with_end(ScrollFade::strength(8.0)),
        );
    let mut rows = 0usize;

    for provider in &s.models.providers {
        if provider.models.is_empty() {
            continue;
        }
        let provider_id = provider.provider_id.clone();
        let provider_label = provider
            .provider_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| provider_id.clone());
        list = list.child(
            row()
                .key(format!("composer-provider-{provider_id}"))
                .w_full()
                .pt(6.0)
                .pb(2.0)
                .px(8.0)
                .child(
                    text(provider_label)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .truncate(),
                ),
        );

        for model in &provider.models {
            rows += 1;
            let is_active = active_provider.as_deref() == Some(provider.provider_id.as_str())
                && active_model.as_deref() == Some(model.model_id.as_str());
            let reasoning = active_level
                .as_deref()
                .filter(|level| model.reasoning_levels.iter().any(|l| l == level))
                .map(ToOwned::to_owned)
                .or_else(|| model.reasoning_levels.first().cloned());
            let pid = provider.provider_id.clone();
            let mid = model.model_id.clone();

            let mut item = row()
                .key(format!("composer-model-option-{pid}-{mid}"))
                .role("button")
                .label(mid.clone())
                .w_full()
                .h(32.0)
                .items_center()
                .gap(8.0)
                .px(8.0)
                .radius(t.radius_md)
                .child(icons::icon_default(&icons::PACKAGE, t.foreground_subtle))
                .child(
                    text(mid.clone())
                        .font(ty.base)
                        .color(t.popover_foreground)
                        .grow(1.0)
                        .truncate(),
                );
            if is_active {
                item = item.fill(t.selected).child(icons::icon_el(
                    &icons::CHECK,
                    16.0,
                    t.foreground_subtle,
                ));
            }
            item = menu_row_interaction(item, t, k);
            let pid_click = pid.clone();
            let mid_click = mid.clone();
            let level_click = reasoning.clone();
            item = item.on_press(move |s: &mut AppState, tx: &mut Tx| {
                select_model(
                    s,
                    tx,
                    pid_click.clone(),
                    mid_click.clone(),
                    level_click.clone(),
                );
            });
            list = list.child(item);
        }
    }

    if rows == 0 {
        row()
            .key("composer-model-empty")
            .w_full()
            .padding(12.0)
            .justify_center()
            .child(
                text(s.tr("chat.toolbar.model.empty"))
                    .font(ty.sm)
                    .color(t.foreground_subtle),
            )
    } else {
        col()
            .key("composer-model-picker")
            .w_full()
            .gap(1.0)
            .child(list.scroll_bar(k))
    }
}

/// Reasoning-effort content mounted inside `composer-reasoning-popover`.
fn reasoning_picker(s: &AppState, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    let sel = s.models.active_selection.as_ref()?;
    let levels = s.models.reasoning_levels(&sel.provider_id, &sel.model_id);
    if levels.is_empty() {
        return None;
    }
    let ty = t.typography();
    let active_level = sel.reasoning_level().map(ToOwned::to_owned);
    let pid = sel.provider_id.clone();
    let mid = sel.model_id.clone();

    let reasoning_rows_h = levels.len() as f32 * 32.0 + 4.0;
    let reasoning_list_h = reasoning_rows_h.clamp(32.0, 320.0);
    let mut list = col()
        .key("composer-reasoning-list")
        .w_full()
        .h(reasoning_list_h)
        .clip_y()
        .gap(1.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(
            ScrollFade::strength(24.0)
                .linear()
                .end_only()
                .with_end(ScrollFade::strength(8.0)),
        );
    for level in levels {
        let is_active = active_level.as_deref() == Some(level.as_str());
        let label = reasoning_text(s, &level);
        let mut item = row()
            .key(format!("composer-reasoning-option-{level}"))
            .role("button")
            .label(label.clone())
            .w_full()
            .h(32.0)
            .items_center()
            .gap(8.0)
            .px(8.0)
            .radius(t.radius_md)
            .child(
                text(label)
                    .font(ty.base)
                    .color(t.popover_foreground)
                    .grow(1.0)
                    .truncate(),
            );
        if is_active {
            item = item.fill(t.selected).child(icons::icon_el(
                &icons::CHECK,
                16.0,
                t.foreground_subtle,
            ));
        }
        item = menu_row_interaction(item, t, k);
        let pid_click = pid.clone();
        let mid_click = mid.clone();
        let level_click = level.clone();
        item = item.on_press(move |s: &mut AppState, tx: &mut Tx| {
            select_model(
                s,
                tx,
                pid_click.clone(),
                mid_click.clone(),
                Some(level_click.clone()),
            );
        });
        list = list.child(item);
    }

    Some(
        col()
            .key("composer-reasoning-picker")
            .w_full()
            .gap(1.0)
            .child(
                row()
                    .key("composer-reasoning-heading")
                    .w_full()
                    .px(8.0)
                    .pt(6.0)
                    .pb(2.0)
                    .child(
                        text(s.tr("chat.toolbar.thoughtLevel.label"))
                            .font(ty.sm)
                            .color(t.foreground_subtle)
                            .truncate(),
                    ),
            )
            .child(list.scroll_bar(k)),
    )
}

/// Send `models.select` for the chosen provider/model/level and update local active state.
fn select_model(
    s: &mut AppState,
    tx: &mut Tx,
    provider_id: String,
    model_id: String,
    reasoning_level: Option<String>,
) {
    let session_id = s.active_session_id.clone();
    let workspace_path = session_id
        .as_deref()
        .and_then(|sid| s.session_workspace(sid));
    let workspace_identity = session_id.as_deref().and_then(|sid| {
        s.conversation(sid)
            .and_then(|conv| conv.workspace_identity.clone())
    });
    let params = ModelsSelectParams {
        provider_id: provider_id.clone(),
        model_id: model_id.clone(),
        reasoning_level: reasoning_level.clone(),
        session_id,
        workspace_path,
        workspace_identity,
    };
    let _ = s.request_models_select(params);
    s.models
        .set_active(ModelSelection::new(provider_id, model_id, reasoning_level));
    s.models.picker_open = false;
    s.models.reasoning_open = false;
    s.pending_focus_composer = true;
    tx.focus("composer-input", false);
}

fn provider_display(s: &AppState, provider_id: &str) -> String {
    s.models
        .find_provider(provider_id)
        .and_then(|provider| provider.provider_name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| provider_id.to_string())
}

fn mode_text(s: &AppState, mode: &str) -> String {
    match mode {
        "plan" => s.tr("mode.plan"),
        "build" => "Build".to_string(),
        "default" => "Default".to_string(),
        "acceptEdits" => "Accept edits".to_string(),
        "yolo" => "Yolo".to_string(),
        "guarded" => "Guarded".to_string(),
        "" => "Build".to_string(),
        other => cap_first(other),
    }
}

fn normalize_reasoning_level(level: &str) -> Option<&'static str> {
    match level.trim().to_ascii_lowercase().as_str() {
        "disabled" | "false" | "no" | "none" | "nothink" | "no-think" | "no_think" | "off" => {
            Some("off")
        }
        "enable" | "enabled" | "on" | "true" => Some("on"),
        "minimal" => Some("minimal"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "extra-high" | "extra_high" | "xhigh" => Some("xhigh"),
        "max" => Some("max"),
        "ultra" => Some("ultra"),
        _ => None,
    }
}

fn reasoning_text(s: &AppState, level: &str) -> String {
    let trimmed = level.trim();
    if trimmed.is_empty() {
        return s.tr("chat.toolbar.thoughtLevel.value.medium");
    }
    let Some(normalized) = normalize_reasoning_level(trimmed) else {
        return trimmed.to_string();
    };
    let key = format!("chat.toolbar.thoughtLevel.value.{normalized}");
    let translated = s.tr(&key);
    if translated == key {
        trimmed.to_string()
    } else {
        translated
    }
}

fn cap_first(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
