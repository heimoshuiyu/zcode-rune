# ZCode 1:1 视觉与 i18n 规范（Phase 1）

来源：只读提取自 `/workspace/ZCode`，HEAD = `82a618d43999f50b22115cfba5d602ec2c6b9e8b`（工作区干净）。
核心文件：`DESIGN.md`、`packages/ui/src/styles.css`、`useTheme.ts`、`lib/uiFontSize.ts`、`app-shell/WorkspaceShellLayout.tsx`、`app-shell/sidePaneLayout.ts`、`app-shell/animatedSidePanePanelModel.ts`、`project-sidebar/`、`v4/SessionPane.tsx`、`v4/ConversationTimeline.tsx`、`v4/ConversationComposer.tsx`、`v4/ConversationRowView.tsx`、`v4/ConversationUserInputBubble.tsx`、`v4/ConversationDraftEmptyState.tsx`、`prompt-editor/ChatPromptEditor.tsx`、`LexicalChatInput.tsx`、`ToolCallBlocks/*`、`components/ai-elements/reasoning.tsx`、`PermissionDialog.tsx`、`TaskInteractionBadge.tsx`、`PreviewPane.tsx`、`DesktopWindowControls.tsx`、`DesktopWindowFrame.tsx`、`WorkspaceHeader.tsx`、`i18n/locales/{zh-CN,en-US}.ts`、`node_modules/tailwindcss/{theme,preflight}.css`。

配套机读文件（同目录）：
- `i18n-phase1.json`：150 条 Phase 1 文案，`locales["zh-CN"]` / `locales["en-US"]` 两个扁平 map，可直接内嵌 Rust。
- `theme-tokens-computed.json`：4 套主题 × 458 个 `--color-*` 的完整换算结果（`hex`、`hex8`、`rgba`、`raw`）。

---

## 1. 主题与颜色 Token

### 1.1 主题机制
- `applyTheme` 同时切换根节点 class：`.dark` + `.theme-zai-light` 或 `.theme-zai-dark`；`system` 按系统偏好落到 `zai-light` / `zai-dark`。
- 用户可见主题仅为 **System / Light（backed by Zai Light）/ Dark（backed by Zai Dark）**；旧 `light`/`dark` 偏好会被归一化为 `zai-light`/`zai-dark`。
- `useTheme.ts` 无存储值时默认 `zai-dark`（旧文档 `docs/ui/default-theme.md` 写 dark，以当前源码为准）。持久化 key：`zcode-theme`。
- CSS 级联：`@theme` + `:root`（默认 light fallback）→ `.dark`（默认 dark fallback）→ `.theme-zai-light` 或 `.theme-zai-dark` 覆盖。Zai 主题下未覆盖的 token 继承对应 fallback（如 `--color-resize-handle` light `#00A6F4` / dark `#00BCFF`；`--color-voice-input-surface` light `#E0F2FE` / dark `#082F49`）。

### 1.2 换算方法（不手算、不猜色）
- 用 Node 解析 `styles.css` 的 `@theme`、`:root`、`.dark`、`.theme-zai-light`、`.theme-zai-dark` 与 Tailwind v4 `theme.css` 的 oklch 色板。
- `var()` 递归求值；`color-mix(in oklab/srgb, A p%, B)` 按 CSS 预乘 alpha 规则插值（与 `transparent` 混合等价于保留色相/明度并降低 alpha）；OKLCH/OKLab→线性 sRGB→sRGB gamma。越界通道按浏览器实际渲染做通道裁剪（校验锚点：`--color-sky-600: oklch(58.8% 0.158 241.966)` → `#0084D1`，与源码注释一致）。
- 表格格式：`#RRGGBB (r,g,b,a)`，alpha 为 u8（0–255）。`#RRGGBB` 只表示 RGB 通道；半透明 token 的 alpha 看四元组或 `theme-tokens-computed.json` 的 `hex8`。所有数值由脚本生成，未人工改色。

### 1.3 Zai 关键色速查
| 语义 | Zai Light | Zai Dark |
|---|---|---|
| 页面背景 | `#F8F8F8` | `#161616` |
| 侧栏 | `#F0F0F0` | `#161616` |
| Header / Panel | `#FFFFFF` | `#202020` |
| Card / Popover / Input / Menu | `#FFFFFF` | `#2B2B2B` |
| 主文字 | `#171717` | `#F5F5F5` |
| 次文字 | `#171717` @70% → (23,23,23,179) | `#D4D4D4` @60% → (212,212,212,153) |
| 三级文字 | `#171717` @40% → (23,23,23,102) | `#D4D4D4` @30% → (212,212,212,77) |
| 品牌 / 主按钮 | `#000000` / 前景 `#FFFFFF` | `#FFFFFF` / 前景 `#000000` |
| 边框 | rgba(13,13,13,0.1) → (13,13,13,26) | rgba(255,255,255,0.1) → (255,255,255,26) |
| 边框 hover | rgba(13,13,13,0.15) → 38 | rgba(255,255,255,0.15) → 38 |
| 输入聚焦边框 | 同 border-hover (13,13,13,38) | 同 border-hover (255,255,255,38) |
| 输入聚焦底色 | `#FFFFFF` | `#2B2B2B` |
| 用户消息气泡 | rgba(13,13,13,0.05) → 13 | rgba(255,255,255,0.08) → 20 |
| Surface | rgba(13,13,13,0.03) → 8 | rgba(255,255,255,0.05) → 13 |
| Destructive | `#E03131`，前景 `#FFFFFF` | `#FF5C5C`，前景 `#FFFFFF` |
| Success / Warning | `#1E8A3E` / `#E07B00`，前景均白 | `#46BF72` / `#FF8A30`，前景均黑 |
| Resize handle | `#00A6F4` | `#00BCFF` |

### 1.4 Zai Light / Zai Dark 语义 token 全表（149 项）
| Token | Zai Light (active default light) | Zai Dark (active default dark) |
|---|---|---|
| `--color-background` | #F8F8F8 (248,248,248,255) | #161616 (22,22,22,255) |
| `--color-background-alt` | #F8F8F8 (248,248,248,179) | #2B2B2B (43,43,43,153) |
| `--color-background-win-alt` | #ECECEE (236,236,238,255) | #2B2B2B (43,43,43,255) |
| `--color-sidebar` | #F0F0F0 (240,240,240,255) | #161616 (22,22,22,255) |
| `--color-header` | #FFFFFF (255,255,255,255) | #202020 (32,32,32,255) |
| `--color-panel` | #FFFFFF (255,255,255,255) | #202020 (32,32,32,255) |
| `--color-card` | #FFFFFF (255,255,255,255) | #2B2B2B (43,43,43,255) |
| `--color-card-selected` | #FFFFFF (255,255,255,255) | #2B2B2B (43,43,43,255) |
| `--color-card-border` | #0D0D0D (13,13,13,26) | #FFFFFF (255,255,255,26) |
| `--color-popover` | #FFFFFF (255,255,255,255) | #2B2B2B (43,43,43,255) |
| `--color-popover-foreground` | #171717 (23,23,23,255) | #F5F5F5 (245,245,245,255) |
| `--color-popover-header` | #F8F8F8 (248,248,248,255) | #202020 (32,32,32,255) |
| `--color-popover-border` | #0D0D0D (13,13,13,26) | #FFFFFF (255,255,255,26) |
| `--color-menu` | #FFFFFF (255,255,255,255) | #2B2B2B (43,43,43,255) |
| `--color-menu-hover` | #F0F0F0 (240,240,240,255) | #363636 (54,54,54,255) |
| `--color-input` | #FFFFFF (255,255,255,255) | #2B2B2B (43,43,43,255) |
| `--color-input-focused` | #FFFFFF (255,255,255,255) | #2B2B2B (43,43,43,255) |
| `--color-input-border` | #0D0D0D (13,13,13,26) | #FFFFFF (255,255,255,26) |
| `--color-input-border-hover` | #0D0D0D (13,13,13,38) | #FFFFFF (255,255,255,38) |
| `--color-input-border-focused` | #0D0D0D (13,13,13,38) | #FFFFFF (255,255,255,38) |
| `--color-surface` | #0D0D0D (13,13,13,8) | #FFFFFF (255,255,255,13) |
| `--color-surface-hover` | #0D0D0D (13,13,13,13) | #FFFFFF (255,255,255,26) |
| `--color-hover` | #0D0D0D (13,13,13,13) | #FFFFFF (255,255,255,13) |
| `--color-selected` | #0D0D0D (13,13,13,13) | #FFFFFF (255,255,255,26) |
| `--color-accent` | #EBF4FF (235,244,255,255) | #001D3D (0,29,61,255) |
| `--color-user-message-bubble` | #0D0D0D (13,13,13,13) | #FFFFFF (255,255,255,20) |
| `--color-tag` | #E6E6E6 (230,230,230,255) | #363636 (54,54,54,255) |
| `--color-foreground` | #171717 (23,23,23,255) | #F5F5F5 (245,245,245,255) |
| `--color-foreground-subtle` | #171717 (23,23,23,179) | #D4D4D4 (212,212,212,153) |
| `--color-foreground-subtlest` | #171717 (23,23,23,102) | #D4D4D4 (212,212,212,77) |
| `--color-foreground-inverse` | #FFFFFF (255,255,255,255) | #000000 (0,0,0,255) |
| `--color-brand` | #000000 (0,0,0,255) | #FFFFFF (255,255,255,255) |
| `--color-primary` | #000000 (0,0,0,255) | #FFFFFF (255,255,255,255) |
| `--color-primary-foreground` | #FFFFFF (255,255,255,255) | #000000 (0,0,0,255) |
| `--color-secondary` | #E6E6E6 (230,230,230,255) | #363636 (54,54,54,255) |
| `--color-icon-blue` | #0066DD (0,102,221,255) | #80BEFF (128,190,255,255) |
| `--color-icon-purple` | #9E77ED (158,119,237,255) | #A888F2 (168,136,242,255) |
| `--color-resize-handle` | #00A6F4 (0,166,244,255) | #00BCFF (0,188,255,255) |
| `--color-workspace-admission-unread` | #00A6F4 (0,166,244,255) | #00BCFF (0,188,255,255) |
| `--color-voice-input-surface` | #E0F2FE (224,242,254,255) | #082F49 (8,47,73,255) |
| `--color-voice-input-wave` | #0284C7 (2,132,199,255) | #7DD3FC (125,211,252,255) |
| `--color-success` | #1E8A3E (30,138,62,255) | #46BF72 (70,191,114,255) |
| `--color-success-foreground` | #FFFFFF (255,255,255,255) | #000000 (0,0,0,255) |
| `--color-success-surface` | #EAF7EE (234,247,238,255) | #46BF72 (70,191,114,41) |
| `--color-success-surface-foreground` | #166B32 (22,107,50,255) | #87D9A4 (135,217,164,255) |
| `--color-warning` | #E07B00 (224,123,0,255) | #FF8A30 (255,138,48,255) |
| `--color-warning-foreground` | #FFFFFF (255,255,255,255) | #000000 (0,0,0,255) |
| `--color-warning-surface` | #E07B00 (224,123,0,31) | #FF8A30 (255,138,48,41) |
| `--color-warning-surface-foreground` | #914E00 (145,78,0,255) | #FFA159 (255,161,89,255) |
| `--color-destructive` | #E03131 (224,49,49,255) | #FF5C5C (255,92,92,255) |
| `--color-destructive-foreground` | #FFFFFF (255,255,255,255) | #FFFFFF (255,255,255,255) |
| `--color-destructive-surface` | #E03131 (224,49,49,26) | #FF5C5C (255,92,92,41) |
| `--color-destructive-surface-foreground` | #B42020 (180,32,32,255) | #FF8585 (255,133,133,255) |
| `--color-interaction-ask-surface` | #EBF4FF (235,244,255,255) | #001D3D (0,29,61,255) |
| `--color-interaction-ask-foreground` | #0066DD (0,102,221,255) | #80BEFF (128,190,255,255) |
| `--color-interaction-ask-fill` | #46BF72 (70,191,114,51) | #46BF72 (70,191,114,61) |
| `--color-interaction-confirmation-surface` | #EAF7EE (234,247,238,255) | #46BF72 (70,191,114,41) |
| `--color-interaction-confirmation-foreground` | #166B32 (22,107,50,255) | #87D9A4 (135,217,164,255) |
| `--color-progress-surface` | #EFF6FF (239,246,255,255) | #4682F0 (70,130,240,41) |
| `--color-progress-surface-foreground` | #1447E6 (20,71,230,255) | #8EC5FF (142,197,255,255) |
| `--color-idle-task` | #9E77ED (158,119,237,255) | #7B5CE5 (123,92,229,255) |
| `--color-idle-task-surface` | #F5F3FF (245,243,255,255) | #160D38 (22,13,56,255) |
| `--color-diff-added` | #1E8A3E (30,138,62,255) | #46BF72 (70,191,114,255) |
| `--color-diff-added-foreground` | #FFFFFF (255,255,255,255) | #000000 (0,0,0,255) |
| `--color-diff-removed` | #E03131 (224,49,49,255) | #FF5C5C (255,92,92,255) |
| `--color-diff-removed-foreground` | #FFFFFF (255,255,255,255) | #000000 (0,0,0,255) |
| `--color-git-modified` | #E07B00 (224,123,0,255) | #FF8A30 (255,138,48,255) |
| `--color-git-added` | #1E8A3E (30,138,62,255) | #46BF72 (70,191,114,255) |
| `--color-git-deleted` | #E03131 (224,49,49,255) | #FF5C5C (255,92,92,255) |
| `--color-git-renamed` | #0B7FFF (11,127,255,255) | #4099FF (64,153,255,255) |
| `--color-git-untracked` | #1E8A3E (30,138,62,255) | #46BF72 (70,191,114,255) |
| `--color-git-ignored` | #171717 (23,23,23,102) | #D4D4D4 (212,212,212,77) |
| `--color-git-descendant` | #E07B00 (224,123,0,255) | #FF8A30 (255,138,48,255) |
| `--color-git-none` | #171717 (23,23,23,255) | #F5F5F5 (245,245,245,255) |
| `--color-toast` | #FFFFFF (255,255,255,255) | #2B2B2B (43,43,43,255) |
| `--color-tooltip` | #F0F0F0 (240,240,240,255) | #2B2B2B (43,43,43,255) |
| `--color-tooltip-foreground` | #0D0D0D (13,13,13,255) | #F8F8F8 (248,248,248,255) |
| `--color-tooltip-tag` | #E6E6E6 (230,230,230,255) | #363636 (54,54,54,255) |
| `--color-tooltip-tag-foreground` | #5C5C5C (92,92,92,255) | #ADADAD (173,173,173,255) |
| `--color-find-highlight` | #FFF4EB (255,244,235,255) | #542500 (84,37,0,255) |
| `--color-find-highlight-active` | #FFB26B (255,178,107,255) | #FF8A30 (255,138,48,255) |
| `--color-terminal-bg` | #F8F8F8 (248,248,248,255) | #161616 (22,22,22,255) |
| `--color-terminal-fg` | #171717 (23,23,23,255) | #F5F5F5 (245,245,245,255) |
| `--color-terminal-cursor` | #0D0D0D (13,13,13,255) | #F8F8F8 (248,248,248,255) |
| `--color-terminal-cursor-accent` | #F8F8F8 (248,248,248,255) | #161616 (22,22,22,255) |
| `--color-terminal-selection` | #0B7FFF (11,127,255,56) | #4099FF (64,153,255,71) |
| `--color-terminal-selection-inactive` | #0D0D0D (13,13,13,26) | #FFFFFF (255,255,255,26) |
| `--color-terminal-black` | #5C5C5C (92,92,92,255) | #363636 (54,54,54,255) |
| `--color-terminal-red` | #E03131 (224,49,49,255) | #FF5C5C (255,92,92,255) |
| `--color-terminal-green` | #1E8A3E (30,138,62,255) | #46BF72 (70,191,114,255) |
| `--color-terminal-yellow` | #E07B00 (224,123,0,255) | #FF8A30 (255,138,48,255) |
| `--color-terminal-blue` | #0B7FFF (11,127,255,255) | #4099FF (64,153,255,255) |
| `--color-terminal-magenta` | #9E77ED (158,119,237,255) | #7B5CE5 (123,92,229,255) |
| `--color-terminal-cyan` | #0AA7A7 (10,167,167,255) | #42C8C8 (66,200,200,255) |
| `--color-terminal-white` | #ADADAD (173,173,173,255) | #ADADAD (173,173,173,255) |
| `--color-terminal-bright-black` | #888888 (136,136,136,255) | #747474 (116,116,116,255) |
| `--color-terminal-bright-red` | #E03131 (224,49,49,255) | #FF9999 (255,153,153,255) |
| `--color-terminal-bright-green` | #1E8A3E (30,138,62,255) | #87D9A4 (135,217,164,255) |
| `--color-terminal-bright-yellow` | #E07B00 (224,123,0,255) | #FFB26B (255,178,107,255) |
| `--color-terminal-bright-blue` | #0066DD (0,102,221,255) | #80BEFF (128,190,255,255) |
| `--color-terminal-bright-magenta` | #9E77ED (158,119,237,255) | #A888F2 (168,136,242,255) |
| `--color-terminal-bright-cyan` | #0AA7A7 (10,167,167,255) | #8EE5E5 (142,229,229,255) |
| `--color-terminal-bright-white` | #0D0D0D (13,13,13,255) | #F8F8F8 (248,248,248,255) |
| `--color-file-node` | #1A70B8 (26,112,184,26) | #70AEE0 (112,174,224,41) |
| `--color-file-node-hover` | #1A70B8 (26,112,184,41) | #70AEE0 (112,174,224,56) |
| `--color-file-node-foreground` | #1A70B8 (26,112,184,255) | #8FC5EF (143,197,239,255) |
| `--color-skill-node` | #7453B0 (116,83,176,26) | #A689DA (166,137,218,41) |
| `--color-skill-node-hover` | #7453B0 (116,83,176,41) | #A689DA (166,137,218,56) |
| `--color-skill-node-foreground` | #7453B0 (116,83,176,255) | #BDA5E6 (189,165,230,255) |
| `--color-command-node` | #566270 (86,98,112,26) | #9AA6B4 (154,166,180,36) |
| `--color-command-node-hover` | #566270 (86,98,112,41) | #9AA6B4 (154,166,180,51) |
| `--color-command-node-foreground` | #566270 (86,98,112,255) | #B5C0CC (181,192,204,255) |
| `--color-subagent-node` | #6F7A2F (111,122,47,26) | #B7BD75 (183,189,117,41) |
| `--color-subagent-node-hover` | #6F7A2F (111,122,47,41) | #B7BD75 (183,189,117,56) |
| `--color-subagent-node-foreground` | #6F7A2F (111,122,47,255) | #C8CD90 (200,205,144,255) |
| `--color-session-node` | #14807A (20,128,122,26) | #68C4BC (104,196,188,41) |
| `--color-session-node-hover` | #14807A (20,128,122,41) | #68C4BC (104,196,188,56) |
| `--color-session-node-foreground` | #14807A (20,128,122,255) | #93D8D2 (147,216,210,255) |
| `--color-plugin-node` | #B87A1A (184,122,26,26) | #E0AE70 (224,174,112,41) |
| `--color-plugin-node-hover` | #B87A1A (184,122,26,41) | #E0AE70 (224,174,112,56) |
| `--color-plugin-node-foreground` | #B87A1A (184,122,26,255) | #EFC58F (239,197,143,255) |
| `--color-trajectory-user` | #2563EB (37,99,235,255) | #60A5FA (96,165,250,255) |
| `--color-trajectory-assistant` | #0F766E (15,118,110,255) | #2DD4BF (45,212,191,255) |
| `--color-trajectory-reasoning` | #7C3AED (124,58,237,255) | #A78BFA (167,139,250,255) |
| `--color-trajectory-tool-call` | #D97706 (217,119,6,255) | #F59E0B (245,158,11,255) |
| `--color-trajectory-tool-result` | #0284C7 (2,132,199,255) | #38BDF8 (56,189,248,255) |
| `--color-markdown-inline-code` | #E6E6E6 (230,230,230,255) | #363636 (54,54,54,255) |
| `--color-tab` | #F0F0F0 (240,240,240,255) | #202020 (32,32,32,255) |
| `--color-tab-active` | #FFFFFF (255,255,255,255) | #161616 (22,22,22,255) |
| `--color-tab-border` | #0D0D0D (13,13,13,26) | #FFFFFF (255,255,255,26) |
| `--color-workflow-rule` | #0D0D0D (13,13,13,14) | #FFFFFF (255,255,255,17) |
| `--color-workflow-trace` | #0D0D0D (13,13,13,77) | #FFFFFF (255,255,255,89) |
| `--color-workflow-trace-strong` | #0D0D0D (13,13,13,140) | #FFFFFF (255,255,255,153) |
| `--color-remote-foreground-muted` | #595959 (89,89,89,255) | #B3B3B3 (179,179,179,255) |
| `--color-remote-continuity-panel` | #202124 (32,33,36,255) | #202124 (32,33,36,255) |
| `--color-remote-continuity-panel-surface` | #2C2D30 (44,45,48,255) | #2C2D30 (44,45,48,255) |
| `--color-remote-continuity-panel-foreground` | #F8F8F8 (248,248,248,255) | #F8F8F8 (248,248,248,255) |
| `--color-remote-continuity-panel-subtle` | #A7A7AD (167,167,173,255) | #A7A7AD (167,167,173,255) |
| `--color-remote-ssh-surface` | #EBF4FF (235,244,255,255) | #4099FF (64,153,255,41) |
| `--color-remote-ssh-foreground` | #0867CE (8,103,206,255) | #8FC0FF (143,192,255,255) |
| `--color-remote-ssh-border` | #BAD9FF (186,217,255,255) | #4099FF (64,153,255,107) |
| `--color-remote-wsl-surface` | #EAF7EE (234,247,238,255) | #46BF72 (70,191,114,41) |
| `--color-remote-wsl-foreground` | #166B32 (22,107,50,255) | #87D9A4 (135,217,164,255) |
| `--color-remote-wsl-border` | #B7E0C2 (183,224,194,255) | #46BF72 (70,191,114,107) |
| `--color-remote-docker-surface` | #F2EFFF (242,239,255,255) | #9F84FF (159,132,255,41) |
| `--color-remote-docker-foreground` | #6047B4 (96,71,180,255) | #BFAAFF (191,170,255,255) |
| `--color-remote-docker-border` | #D4CAFF (212,202,255,255) | #9F84FF (159,132,255,107) |
| `--color-plugin-paid-plan-badge` | #FFE3C8 (255,227,200,255) | #5A341B (90,52,27,255) |
| `--color-plugin-paid-plan-badge-foreground` | #4B280F (75,40,15,255) | #FFD8B8 (255,216,184,255) |


### 1.5 Default fallback Light / Dark 语义 token 全表（149 项）

| Token | Default Light (fallback) | Default Dark (fallback) |
|---|---|---|
| `--color-background` | #FAFAFA (250,250,250,255) | #171717 (23,23,23,255) |
| `--color-background-alt` | #F5F5F5 (245,245,245,153) | #262626 (38,38,38,153) |
| `--color-background-win-alt` | #E5E5E5 (229,229,229,255) | #262626 (38,38,38,255) |
| `--color-sidebar` | #F5F5F5 (245,245,245,255) | #0A0A0A (10,10,10,255) |
| `--color-header` | #F5F5F5 (245,245,245,255) | #171717 (23,23,23,255) |
| `--color-panel` | #F5F5F5 (245,245,245,255) | #171717 (23,23,23,255) |
| `--color-card` | #FFFFFF (255,255,255,255) | #262626 (38,38,38,255) |
| `--color-card-selected` | #E5E5E5 (229,229,229,255) | #404040 (64,64,64,255) |
| `--color-card-border` | #0A0A0A (10,10,10,26) | #FAFAFA (250,250,250,26) |
| `--color-popover` | #FFFFFF (255,255,255,255) | #262626 (38,38,38,255) |
| `--color-popover-foreground` | #404040 (64,64,64,255) | #E5E5E5 (229,229,229,255) |
| `--color-popover-header` | #F5F5F5 (245,245,245,255) | #404040 (64,64,64,255) |
| `--color-popover-border` | #0A0A0A (10,10,10,26) | #FAFAFA (250,250,250,26) |
| `--color-menu` | #FFFFFF (255,255,255,255) | #0A0A0A (10,10,10,255) |
| `--color-menu-hover` | #F5F5F5 (245,245,245,255) | #171717 (23,23,23,255) |
| `--color-input` | #FFFFFF (255,255,255,255) | #262626 (38,38,38,255) |
| `--color-input-focused` | #FAFAFA (250,250,250,255) | #0A0A0A (10,10,10,255) |
| `--color-input-border` | #0A0A0A (10,10,10,26) | #FAFAFA (250,250,250,26) |
| `--color-input-border-hover` | #0A0A0A (10,10,10,51) | #FAFAFA (250,250,250,77) |
| `--color-input-border-focused` | #00BCFF (0,188,255,255) | #00A6F4 (0,166,244,255) |
| `--color-surface` | #0A0A0A (10,10,10,8) | #FFFFFF (255,255,255,13) |
| `--color-surface-hover` | #0A0A0A (10,10,10,13) | #FFFFFF (255,255,255,26) |
| `--color-hover` | #E5E5E5 (229,229,229,255) | #FFFFFF (255,255,255,26) |
| `--color-selected` | #0A0A0A (10,10,10,26) | #FFFFFF (255,255,255,26) |
| `--color-accent` | #F0F9FF (240,249,255,255) | #052F4A (5,47,74,128) |
| `--color-user-message-bubble` | #0A0A0A (10,10,10,13) | #FFFFFF (255,255,255,20) |
| `--color-tag` | #E5E5E5 (229,229,229,255) | #404040 (64,64,64,255) |
| `--color-foreground` | #404040 (64,64,64,255) | #E5E5E5 (229,229,229,255) |
| `--color-foreground-subtle` | #404040 (64,64,64,179) | #E5E5E5 (229,229,229,153) |
| `--color-foreground-subtlest` | #404040 (64,64,64,102) | #E5E5E5 (229,229,229,77) |
| `--color-foreground-inverse` | #FFFFFF (255,255,255,255) | #FFFFFF (255,255,255,255) |
| `--color-brand` | #00BCFF (0,188,255,255) | #00A6F4 (0,166,244,255) |
| `--color-primary` | #0A0A0A (10,10,10,255) | #FAFAFA (250,250,250,255) |
| `--color-primary-foreground` | #FAFAFA (250,250,250,255) | #0A0A0A (10,10,10,255) |
| `--color-secondary` | #D4D4D4 (212,212,212,255) | #404040 (64,64,64,255) |
| `--color-icon-blue` | #00A6F4 (0,166,244,255) | #0084D1 (0,132,209,255) |
| `--color-icon-purple` | #E12AFB (225,42,251,255) | #C800DE (200,0,222,255) |
| `--color-resize-handle` | #00A6F4 (0,166,244,255) | #00BCFF (0,188,255,255) |
| `--color-workspace-admission-unread` | #00A6F4 (0,166,244,255) | #00BCFF (0,188,255,255) |
| `--color-voice-input-surface` | #E0F2FE (224,242,254,255) | #082F49 (8,47,73,255) |
| `--color-voice-input-wave` | #0284C7 (2,132,199,255) | #7DD3FC (125,211,252,255) |
| `--color-success` | #00A63E (0,166,62,255) | #00C950 (0,201,80,255) |
| `--color-success-foreground` | #FFFFFF (255,255,255,255) | #FFFFFF (255,255,255,255) |
| `--color-success-surface` | #F0FDF4 (240,253,244,255) | #032E15 (3,46,21,115) |
| `--color-success-surface-foreground` | #008236 (0,130,54,255) | #7BF1A8 (123,241,168,255) |
| `--color-warning` | #D08700 (208,135,0,255) | #F0B100 (240,177,0,255) |
| `--color-warning-foreground` | #FFFFFF (255,255,255,255) | #FFFFFF (255,255,255,255) |
| `--color-warning-surface` | #D08700 (208,135,0,31) | #F0B100 (240,177,0,41) |
| `--color-warning-surface-foreground` | #894B00 (137,75,0,255) | #FDC700 (253,199,0,255) |
| `--color-destructive` | #E7000B (231,0,11,255) | #FB2C36 (251,44,54,255) |
| `--color-destructive-foreground` | #FFFFFF (255,255,255,255) | #FFFFFF (255,255,255,255) |
| `--color-destructive-surface` | #E7000B (231,0,11,26) | #FB2C36 (251,44,54,41) |
| `--color-destructive-surface-foreground` | #9F0712 (159,7,18,255) | #FFA2A2 (255,162,162,255) |
| `--color-interaction-ask-surface` | #F0F9FF (240,249,255,255) | #052F4A (5,47,74,128) |
| `--color-interaction-ask-foreground` | #0069A8 (0,105,168,255) | #74D4FF (116,212,255,255) |
| `--color-interaction-ask-fill` | #00C950 (0,201,80,51) | #05DF72 (5,223,114,61) |
| `--color-interaction-confirmation-surface` | #F0FDF4 (240,253,244,255) | #032E15 (3,46,21,115) |
| `--color-interaction-confirmation-foreground` | #008236 (0,130,54,255) | #7BF1A8 (123,241,168,255) |
| `--color-progress-surface` | #EFF6FF (239,246,255,255) | #162456 (22,36,86,255) |
| `--color-progress-surface-foreground` | #1447E6 (20,71,230,255) | #8EC5FF (142,197,255,255) |
| `--color-idle-task` | #7F22FE (127,34,254,255) | #A684FF (166,132,255,255) |
| `--color-idle-task-surface` | #F5F3FF (245,243,255,255) | #2F0D68 (47,13,104,128) |
| `--color-diff-added` | #00A63E (0,166,62,255) | #00C950 (0,201,80,255) |
| `--color-diff-added-foreground` | #FFFFFF (255,255,255,255) | #FFFFFF (255,255,255,255) |
| `--color-diff-removed` | #E7000B (231,0,11,255) | #FB2C36 (251,44,54,255) |
| `--color-diff-removed-foreground` | #FFFFFF (255,255,255,255) | #FFFFFF (255,255,255,255) |
| `--color-git-modified` | #E17100 (225,113,0,255) | #FFB900 (255,185,0,255) |
| `--color-git-added` | #009689 (0,150,137,255) | #00D5BE (0,213,190,255) |
| `--color-git-deleted` | #E7000B (231,0,11,255) | #FF6467 (255,100,103,255) |
| `--color-git-renamed` | #0084D1 (0,132,209,255) | #00BCFF (0,188,255,255) |
| `--color-git-untracked` | #009689 (0,150,137,255) | #00D5BE (0,213,190,255) |
| `--color-git-ignored` | #404040 (64,64,64,102) | #E5E5E5 (229,229,229,77) |
| `--color-git-descendant` | #E17100 (225,113,0,255) | #FFB900 (255,185,0,255) |
| `--color-git-none` | #404040 (64,64,64,255) | #E5E5E5 (229,229,229,255) |
| `--color-toast` | #FFFFFF (255,255,255,255) | #171717 (23,23,23,255) |
| `--color-tooltip` | #F5F5F5 (245,245,245,255) | #171717 (23,23,23,255) |
| `--color-tooltip-foreground` | #0A0A0A (10,10,10,255) | #FAFAFA (250,250,250,255) |
| `--color-tooltip-tag` | #E5E5E5 (229,229,229,255) | #262626 (38,38,38,255) |
| `--color-tooltip-tag-foreground` | #0A0A0A (10,10,10,153) | #FAFAFA (250,250,250,153) |
| `--color-find-highlight` | #FDE68A (253,230,138,255) | #713F12 (113,63,18,255) |
| `--color-find-highlight-active` | #FACC15 (250,204,21,255) | #A16207 (161,98,7,255) |
| `--color-terminal-bg` | #FAFAFA (250,250,250,255) | #0A0A0A (10,10,10,255) |
| `--color-terminal-fg` | #0A0A0A (10,10,10,255) | #FAFAFA (250,250,250,255) |
| `--color-terminal-cursor` | #0A0A0A (10,10,10,255) | #FAFAFA (250,250,250,255) |
| `--color-terminal-cursor-accent` | #FAFAFA (250,250,250,255) | #0A0A0A (10,10,10,255) |
| `--color-terminal-selection` | #00A6F4 (0,166,244,82) | #00A6F4 (0,166,244,66) |
| `--color-terminal-selection-inactive` | #00A6F4 (0,166,244,56) | #FAFAFA (250,250,250,41) |
| `--color-terminal-black` | #404040 (64,64,64,255) | #262626 (38,38,38,255) |
| `--color-terminal-red` | #FB2C36 (251,44,54,255) | #E7000B (231,0,11,255) |
| `--color-terminal-green` | #00C950 (0,201,80,255) | #00A63E (0,166,62,255) |
| `--color-terminal-yellow` | #F0B100 (240,177,0,255) | #D08700 (208,135,0,255) |
| `--color-terminal-blue` | #00A6F4 (0,166,244,255) | #0084D1 (0,132,209,255) |
| `--color-terminal-magenta` | #E12AFB (225,42,251,255) | #C800DE (200,0,222,255) |
| `--color-terminal-cyan` | #00B8DB (0,184,219,255) | #0092B8 (0,146,184,255) |
| `--color-terminal-white` | #737373 (115,115,115,255) | #E5E5E5 (229,229,229,255) |
| `--color-terminal-bright-black` | #737373 (115,115,115,255) | #737373 (115,115,115,255) |
| `--color-terminal-bright-red` | #FB2C36 (251,44,54,255) | #E7000B (231,0,11,255) |
| `--color-terminal-bright-green` | #00C950 (0,201,80,255) | #00A63E (0,166,62,255) |
| `--color-terminal-bright-yellow` | #F0B100 (240,177,0,255) | #D08700 (208,135,0,255) |
| `--color-terminal-bright-blue` | #00A6F4 (0,166,244,255) | #0084D1 (0,132,209,255) |
| `--color-terminal-bright-magenta` | #E12AFB (225,42,251,255) | #C800DE (200,0,222,255) |
| `--color-terminal-bright-cyan` | #00B8DB (0,184,219,255) | #0092B8 (0,146,184,255) |
| `--color-terminal-bright-white` | #0A0A0A (10,10,10,255) | #FAFAFA (250,250,250,255) |
| `--color-file-node` | #0084D1 (0,132,209,36) | #00BCFF (0,188,255,46) |
| `--color-file-node-hover` | #0084D1 (0,132,209,51) | #00BCFF (0,188,255,61) |
| `--color-file-node-foreground` | #0084D1 (0,132,209,255) | #74D4FF (116,212,255,255) |
| `--color-skill-node` | #7F22FE (127,34,254,36) | #A684FF (166,132,255,46) |
| `--color-skill-node-hover` | #7F22FE (127,34,254,51) | #A684FF (166,132,255,61) |
| `--color-skill-node-foreground` | #7F22FE (127,34,254,255) | #C4B4FF (196,180,255,255) |
| `--color-command-node` | #62748E (98,116,142,36) | #CAD5E2 (202,213,226,41) |
| `--color-command-node-hover` | #62748E (98,116,142,51) | #CAD5E2 (202,213,226,56) |
| `--color-command-node-foreground` | #45556C (69,85,108,255) | #CAD5E2 (202,213,226,255) |
| `--color-subagent-node` | #6F7A2F (111,122,47,36) | #B7BD75 (183,189,117,46) |
| `--color-subagent-node-hover` | #6F7A2F (111,122,47,51) | #B7BD75 (183,189,117,61) |
| `--color-subagent-node-foreground` | #6F7A2F (111,122,47,255) | #B7BD75 (183,189,117,255) |
| `--color-session-node` | #009689 (0,150,137,36) | #00D5BE (0,213,190,46) |
| `--color-session-node-hover` | #009689 (0,150,137,51) | #00D5BE (0,213,190,61) |
| `--color-session-node-foreground` | #009689 (0,150,137,255) | #46ECD5 (70,236,213,255) |
| `--color-plugin-node` | #E17100 (225,113,0,36) | #FFB900 (255,185,0,46) |
| `--color-plugin-node-hover` | #E17100 (225,113,0,51) | #FFB900 (255,185,0,61) |
| `--color-plugin-node-foreground` | #E17100 (225,113,0,255) | #FFD230 (255,210,48,255) |
| `--color-trajectory-user` | #2563EB (37,99,235,255) | #60A5FA (96,165,250,255) |
| `--color-trajectory-assistant` | #0F766E (15,118,110,255) | #2DD4BF (45,212,191,255) |
| `--color-trajectory-reasoning` | #7C3AED (124,58,237,255) | #A78BFA (167,139,250,255) |
| `--color-trajectory-tool-call` | #D97706 (217,119,6,255) | #F59E0B (245,158,11,255) |
| `--color-trajectory-tool-result` | #0284C7 (2,132,199,255) | #38BDF8 (56,189,248,255) |
| `--color-markdown-inline-code` | #E5E5E5 (229,229,229,255) | #404040 (64,64,64,255) |
| `--color-tab` | #F5F5F5 (245,245,245,255) | #262626 (38,38,38,255) |
| `--color-tab-active` | #FFFFFF (255,255,255,255) | #0A0A0A (10,10,10,255) |
| `--color-tab-border` | #0A0A0A (10,10,10,26) | #FAFAFA (250,250,250,26) |
| `--color-workflow-rule` | #0A0A0A (10,10,10,14) | #FFFFFF (255,255,255,17) |
| `--color-workflow-trace` | #0A0A0A (10,10,10,77) | #FFFFFF (255,255,255,89) |
| `--color-workflow-trace-strong` | #0A0A0A (10,10,10,140) | #FFFFFF (255,255,255,153) |
| `--color-remote-foreground-muted` | #595959 (89,89,89,255) | #B3B3B3 (179,179,179,255) |
| `--color-remote-continuity-panel` | #202124 (32,33,36,255) | #202124 (32,33,36,255) |
| `--color-remote-continuity-panel-surface` | #2C2D30 (44,45,48,255) | #2C2D30 (44,45,48,255) |
| `--color-remote-continuity-panel-foreground` | #F8F8F8 (248,248,248,255) | #F8F8F8 (248,248,248,255) |
| `--color-remote-continuity-panel-subtle` | #A7A7AD (167,167,173,255) | #A7A7AD (167,167,173,255) |
| `--color-remote-ssh-surface` | #F0F9FF (240,249,255,255) | #00A6F4 (0,166,244,46) |
| `--color-remote-ssh-foreground` | #0069A8 (0,105,168,255) | #74D4FF (116,212,255,255) |
| `--color-remote-ssh-border` | #B8E6FE (184,230,254,255) | #0069A8 (0,105,168,255) |
| `--color-remote-wsl-surface` | #F0FDF4 (240,253,244,255) | #00C950 (0,201,80,46) |
| `--color-remote-wsl-foreground` | #008236 (0,130,54,255) | #7BF1A8 (123,241,168,255) |
| `--color-remote-wsl-border` | #B9F8CF (185,248,207,255) | #008236 (0,130,54,255) |
| `--color-remote-docker-surface` | #F5F3FF (245,243,255,255) | #8E51FF (142,81,255,46) |
| `--color-remote-docker-foreground` | #7008E7 (112,8,231,255) | #C4B4FF (196,180,255,255) |
| `--color-remote-docker-border` | #DDD6FF (221,214,255,255) | #7008E7 (112,8,231,255) |
| `--color-plugin-paid-plan-badge` | #FFE3C8 (255,227,200,255) | #5A341B (90,52,27,255) |
| `--color-plugin-paid-plan-badge-foreground` | #4B280F (75,40,15,255) | #FFD8B8 (255,216,184,255) |


> 表中未列出的 usage-chart / context-breakdown / usage-heatmap / plugin paid badge 等 token 同样已换算，见 `theme-tokens-computed.json`。组件专属样式（`highspeed-activation.css`、`highspeed-share.css`、`nativeMediaControls.css`、`onboardingLogoSweep.css`、`terminalTheme.ts`）不属于 Phase 1 主界面，未并入本表。

---

## 2. 字体、排版尺度、圆角、阴影与间距

### 2.1 字族
- **UI Sans（默认 `font-sans`，Tailwind v4）**：`ui-sans-serif, system-ui, sans-serif, "Apple Color Emoji", "Segoe UI Emoji", "Segoe UI Symbol", "Noto Color Emoji"`。
- **UI Mono（`styles.css @theme --font-mono`）**：`ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", "Courier New", "Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", monospace`。
- `lang=ja` 额外覆盖：`--font-sans: "ZCode Han JP", "ZCode Han SC", ui-sans-serif, system-ui, sans-serif, "Apple Color Emoji", "Segoe UI Emoji", "Segoe UI Symbol", "Noto Color Emoji"`；`lang=ko` 仅覆盖 `--font-mono` 的 CJK 回退（Apple SD Gothic Neo / Malgun Gothic / Noto Sans CJK KR / Noto Sans KR）。
- 中文界面无独立 webfont，使用系统无衬线；等宽用于路径、命令、代码、ID、快捷键、commit hash、模型 ID、终端类数据。
- 根节点默认 `line-height: 1.5`（Tailwind preflight）；`leading-tight` 1.25 / `leading-snug` 1.375 / `leading-normal` 1.5 / `leading-relaxed` 1.625 / `leading-loose` 2。

### 2.2 `text-ui-*` 尺度（强制规范）
`--ui-font-size` 默认 `14px`，范围 12–20（整数），持久化 key `zcode-ui-font-size-px`；只写 `document.documentElement.style.setProperty("--ui-font-size", n+"px")`，**绝不改 html root font-size**，图标/间距/圆角不随字号缩放。

| Token | 公式 | 默认 px | 行高 | 主要角色 |
|---|---|---:|---:|---|
| `text-ui-xl` | `--ui-font-size + 4px` | 18 | 继承 1.5（未定义 token 级 line-height） | Markdown h1 / 一级阅读标题 |
| `text-ui-lg` | `--ui-font-size + 2px` | 16 | 继承 1.5 | Markdown h2、Side Pane launcher 区标题 |
| `text-ui-base` | `--ui-font-size` | 14 | 继承 1.5；Button 用 `text-ui-base/relaxed`=1.625 | 正文、h3–h6、按钮、区域/工作区标题；输入框正文 |
| `text-ui-caption` | `--ui-font-size - 1px` | 13 | 继承 1.5 | 比正文低一档的紧凑辅助说明 |
| `text-ui-sm` | `--ui-font-size - 2px` | 12 | 继承 1.5 | 次级信息、helper、Tooltip 正文、行内代码、元数据 |
| `text-ui-xs` | `--ui-font-size - 4px` | 10 | 继承 1.5 | 快捷键、badge、紧凑标签、计数、极弱元数据 |
| `text-ui-2xs` | `--ui-font-size - 5px` | 9 | — | **受限**：仅工作流图轴标签/通道码/单位后缀 |
| `text-ui-settings-title` | `--ui-font-size + 10px` | 24 | `4/3` → 32px | 仅 Settings 页大标题 |
| `text-ui-settings-title-lg` | `--ui-font-size + 16px` | 30 | `1.2` → 36px | 仅 Settings 页大标题 `lg:` |
| `text-mobile-input-safe` | 固定 16px | 16 | — | 仅移动 Web 可编辑控件防 iOS 聚焦缩放 |
| `text-3xl` 等 Tailwind 内置 | 1.875rem=30px | — | — | 仅空状态问候等特殊场景用字号适配/内联变量；应用 UI 禁止 `text-sm/base/xs` 与任意字号 |

字重：normal 400、medium 500、semibold 600、bold 700。UI 标题/标签通常 medium；Markdown h3/h4 semibold，h5 medium，h6 normal。正文常规 `text-ui-base font-normal`。

### 2.3 圆角
| Token / 类 | px | 用途 |
|---|---:|---|
| `rounded-xs` / `rounded-sm` | 2 / 4 | 最小嵌套层；tag/极小控件 |
| `rounded-md` | 6 | 基本控件在 `rounded-lg` 父容器内；菜单项/hover 背景；Windows 面板布局圆角 |
| `rounded-lg` | 8 | 基本控件（Button/Input/Textarea/Select 触发器）；菜单/下拉/右键/Select 浮层外壳；Tab item；icon-md 按钮 |
| `rounded-xl` | 12 | 第一层圆角内容容器（card、chat bubble、tool 详情块、普通 popover）；会话/Side Pane/Terminal 面板；Linux/Web 工作区面板 |
| `rounded-2xl` | 16 | 例外：主 Composer 输入壳、Conversation 状态浮层、Side Pane 全视图浮窗/answer bubble、Toast、品牌图底座；Dialog/确认弹窗/Permission 卡片外壳 |
| `rounded-full` | 圆形/胶囊 | 仅刻意 pill/圆钮：发送/停止按钮、badge、头像、进度条 |
| `rounded-[16px]` | 16 | Linux 桌面最外壳窗口圆角（最大化时 0） |

嵌套规则：第一个圆角容器从 `rounded-xl` 起，向内 `lg → md → sm` 逐级步降；主输入壳允许保持 `rounded-2xl` 且外层布局不扣一级；菜单外壳 `rounded-lg`、选项 `rounded-md`、选项内嵌套 `rounded-sm`。用户气泡源码类为 `rounded-xl rounded-tr-xs`，但被 `styles.css` 非分层规则覆盖为 `border-width:0; border-top-right-radius:12px; background:var(--color-user-message-bubble)`；支持 `corner-shape: squircle` 时变为 `border-radius:24px; border-top-right-radius:24px`。

### 2.4 阴影 / 边框 / 深度
- Tailwind 默认：`shadow-xs` = `0 1px 2px 0 rgb(0 0 0 / 0.05)`；`shadow-sm` = `0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)`；`shadow-md` = `0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)`；`shadow-lg` = `0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)`；`shadow-xl` = `0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)`；`shadow-2xl` = `0 25px 50px -12px rgb(0 0 0 / 0.25)`。
- `--shadow-composer-soft`：`:root` 为 `0 0 #0000`；`.theme-zai-light` 为 `0 1px 3px rgb(0 0 0 / 4%), 0 6px 18px rgb(0 0 0 / 4%)`；`.theme-zai-dark` 与 `.dark` 未覆盖（Zai Dark 继承 `:root` 的透明无阴影）。
- `--shadow-status-panel`：`0 4px 20px rgb(0 0 0 / 8%)`（全主题一致）。
- 深度原则：Base 无阴影靠背景对比；Surface 细边框；Overlay 菜单/popover/dialog 用 `shadow-md`；Toast/重要浮卡 `shadow-lg`；Composer 状态浮层专用 `--shadow-status-panel`。
- 面板边框：会话/终端/Side Pane 外框 `border-[0.5px] border-border shadow-xs`；Header/Tab 栏分隔 `border-b border-border/50`；Permission 卡 `border border-border shadow-xs`；Composer 壳 `border-[0.5px] border-input-border`。
- 滚动条：全局 `scrollbar-width: thin; scrollbar-color: var(--color-border) transparent`；会话滚动容器 `scrollbar-gutter: stable both-edges`；长列表可隐藏滚动条（`scrollbar-hide`）。

### 2.5 间距与控件尺寸
- 基础间距 4px；节奏 4（紧贴图标文字）/ 8（紧凑内边距与行内 gap）/ 12（密集列表、菜单行、panel padding）/ 16（标准卡片/面板 padding）/ 20–24（大区块/弹窗内部）。
- Tailwind 尺寸换算：`size-3`=12px、`size-3.5`=14px、`size-4`=16px（默认 UI 图标）、`size-5`=20、`size-6`=24；`h-5`=20、`h-6`=24、`h-7`=28、`h-8`=32、`h-9`=36。
- `Button` 尺寸（`components/ui/button.tsx`，基类 `rounded-md border border-transparent text-ui-base/relaxed`）：`xs` h-5 px-2 rounded-sm；`sm` h-6 px-2；`default` h-7 px-2；`lg` h-8 px-2.5 rounded-lg；`icon` size-7；`icon-xs` size-5 rounded-sm；`icon-sm` size-6；`icon-md` size-7 rounded-lg；`icon-lg` size-8 rounded-lg。默认按钮内嵌图标 14px，lg/icon* 为 16px，sm 为 12px，xs 为 10px。
- Button 变体：`default` bg-primary text-primary-foreground hover bg-primary/80；`outline` border-border text-foreground hover:border-border-hover hover:bg-input/50；`secondary` bg-secondary text-foreground；`ghost` 透明，hover:bg-hover；`destructive` bg-destructive text-destructive-foreground；`warning`；`link`。disabled opacity-50。

---

## 3. 布局骨架与组件结构（桌面 / 宽屏 Web）

### 3.1 壳层与总体
```text
DesktopWindowFrame (h-dvh flex-col; bg-background-alt on macOS, bg-background-win-alt on Win/Linux/Web; Linux rounded-[16px])
└─ WorkspaceShellLayout (relative flex h-full w-full overflow-hidden)
   ├─ Sidebar panel  w=[--workspace-sidebar-panel-width] max-w-[50%] (default/min 264px; collapsed 4/6px or 0)
   ├─ 4px resize handle (hover/focus/drag 显示 2px 圆角指示线)
   └─ #content flex min-w-[320px] flex-1 flex-col (mac/linux pr-1 pb-1=4px; Windows pr-1.5 pb-1.5=6px; top drag strip h-1 / h-1.5)
      └─ ResizablePanelGroup "workspace-body-layout" (conversation-column | browser)
         ├─ conversation-column (min 360px; defaultSize 52% when side pane visible)
         │  └─ vertical ResizablePanelGroup (conversation | terminal)
         │     ├─ conversation frame (section data-workspace-conversation-frame: bg-background, border 0.5px border-border,
         │     │   rounded-[--workspace-panel-radius], shadow-xs, overflow-hidden, flex-col)
         │     │   ├─ WorkspaceHeader (h-12 = 48px; p-2; gap-2; border-b border-border/50; draft: transparent)
         │     │   └─ main: SessionPane (ConversationTimeline + ConversationComposer dock + V4InteractionDialogs)
         │     └─ AnimatedTerminalPanel (separate frame; open target 30%, min 140px, max 50%; default declared 0px)
         └─ AnimatedSidePanePanel id="browser" (min 240px; max 100%; default declared 0px; open target 45%; remember width)
            ├─ tab bar h-12 (48px) border-b border-border/50
            └─ active tab content (PreviewPane / files / browser / terminal / review...)
```
- 面板圆角 `--workspace-panel-radius`：Windows 6px；macOS Tahoe 26+ 12px，Sequoia 15 及更早/未知 6px；Linux/Web 12px（Linux 类名仍 `rounded-xl` 但变量 12px）。Windows 6px 时类为 `rounded-md`；旧 macOS 6px `rounded-md`，Tahoe/Linux/Web `rounded-xl`。外框含 `border-border` 1px（会话/终端/Side Pane 另加 `border-[0.5px]` 与 `shadow-xs`）。
- 桌面外沿留白：macOS 4px，Linux 4px，Windows 6px；Web 0。`hasDesktopPanelInset` 时对话列与侧栏/Side Pane 外框各自留白，根背景透出。
- Resize Handle：`WORKSPACE_VERTICAL_RESIZE_HANDLE_CLASS_NAME` 竖向热区 `w-1`=4px 透明，指示线 `after:w-0.5`=2px `rounded-full`，桌面平台用 `--color-resize-handle`（Zai Light #00A6F4 / Zai Dark #00BCFF），Web 用 `foreground-subtlest/50`；默认 opacity-0，hover / focus-visible / data-separator=hover|active / resizing 时显示；竖向 `inset-y-[--workspace-panel-radius]`（桌面平台再按平台 resize inset）。Sidebar 手柄另有键盘左右每次 16px（Home 回最小值 264px）。
- 窗口变窄自动收起：仅响应用户 resize（idle 300ms 后判定）：conversation 宽 < 480px 收起 Side Pane，再 < 360px 收起 Sidebar；不监听 conversation 自身 ResizeObserver，避免用户打开面板被立刻关回去。

### 3.2 左侧栏（Project Sidebar）
- 默认宽度 = 最小宽度 = **264px**（256px 内容 + 8px 安全余量）；最大宽度 = 容器 50%；localStorage key `zcode:workspace-shell:sidebar-width-px`。
- 宽度与显隐：`w-[--workspace-sidebar-panel-width] max-w-[50%] flex-none overflow-hidden duration-200 ease-out transition-[width,opacity]`，展开 opacity-100，收起 opacity-0 pointer-events-none。
- 收起态：没有 icon rail；面板宽收缩为 **4px（macOS/Linux）/ 6px（Windows）/ 0px（Web）**，由左上角 `DesktopTopOverlay` 浮动工具组（高 `h-11`=44px）承载展开侧栏、新建任务、前进后退等按钮；收起时 WorkspaceHeader 左侧会依据 `resolveTopOverlayLeadingPaddingClass` 留出 pl-38/44/58/66 等避让。
- 侧栏顶部无独立顶栏；列表区：Projects / Tasks 二级 section（标题 `workspaceSidebar.projectsSection` / `conversationsSection`，可拖拽排序，默认 Projects → Tasks）；底部 footer `pl-4 pr-3`（Workspace 调用）；滚动列表使用系统细滚动条。

### 3.3 WorkspaceHeader
- 高度 **48px**（`h-12`），横向 `p-2`（8px）、`gap-2`、`justify-between`、`overflow-hidden`，`[app-region:drag]`（按钮 no-drag）。
- 变体：`task` 默认底部 `border-border/50`；`draft` 透明边框。含草稿 drop 蒙层时整栏 `bg-accent/55 backdrop-blur-sm`。
- 结构：左（任务态）ghost 工作区图标（Folder/Cloud，icon 按钮）+ 任务标题 + 状态/变更摘要等；右 action 区：终端开关、Side Pane 开关、帮助等 ghost `icon-md`（28px）按钮，Windows/Linux 内联自绘窗控在最右。收起 Side Pane 时窗控归 WorkspaceHeader，展开时归 Side Pane tab header（含 launcher 空态）。
- `WorkspaceHeaderTitleSection` 中任务标题使用 `text-ui-base` 截断；工作区信息浮层（图标 hover/focus）显示名称、路径、最近活动与分支。

### 3.4 Side Pane / 标签栏 / PreviewPane
- Side Pane 独立外框：`bg-background`、`border-[0.5px] border-border`、`shadow-xs`、`rounded-[--workspace-panel-radius]`、`overflow-hidden`；不因开关或主视图切换卸载（Browser Guest 保活）。
- 宽度：默认声明 `defaultSize: 0px`、`minSize: 240px`、`maxSize: 100%`、`collapsedSize: 0px`；打开时 `useAnimatedResizablePanel` 以 `SIDE_PANE_DEFAULT_EXPANDED_SIZE = "45%"` 为目标，`rememberExpandedSize: true`，200ms flex-grow ease-out 过渡（减少动态时无动画）；同时 `conversation-column` 默认 `52%` 且 `minSize 360px`，二者夹住最大宽度。
- 顶部 Tab 栏：高 **48px**（`h-12`），`p-0`、`border-b border-border/50`、`bg-transparent`，桌面开启 `[app-region:drag]`（按钮/tab no-drag）；左侧总览按钮容器 `py-2 pl-2 pr-1`（上下左 8px、右 4px）；tabs 滚动视口 `h-12 overflow-x-auto scrollbar-hide`，内容 `flex w-full gap-1 py-2.5`（gap 4px，上下 10px）；单个 tab 初始等宽最大 156px，最小宽 60px；溢出用左右 16px mask 淡出；右侧操作组 `gap-1 pl-1 pr-2`。Tab：ghost 风格，hover bg-hover / 选中 bg-selected，选中 hover 保持 bg-selected；关闭按钮 `size-4` 绝对定位不占布局，仅选中/hover/focus-within 显示。
- Launcher/空态：内容区 `overflow-y-auto px-7 py-6`，内层 `mx-auto max-w-3xl flex-col gap-6`；区标题 `text-ui-lg font-semibold`；卡片网格 `grid-cols-1 @min-[36rem]/launcher:grid-cols-2 gap-x-8 gap-y-1`。
- **PreviewPane**：不是独立可调宽面板，而是 Side Pane tab 内容的实现（承接 file/text/patch/image/media/pdf/office/pptx/code-review 预览）；宽度 = Side Pane tab 宽度（默认打开目标 45%，最小 240px）。自身顶栏 **40px**（`flex h-10 items-center gap-2 shrink-0`）；非嵌套 header 时 `bg-surface/30` 且文档类预览（pdf/pptx/media/office）加 `border-b border-border`；面包屑条 `flex min-w-max items-center px-3 gap-0.5 text-ui-base text-foreground-subtle`，当前文件名 `text-foreground`，分隔 Chevron `size-3.5 text-foreground-subtlest`，文件图标 14px；右侧操作组 `pr-1.5 gap-2`：ghost default 按钮（h-7）或 ghost `icon-md`（28px，More/Ellipsis 图标 14px），文件动作由 `OpenSplitButton` 提供；部分预览提示 `text-ui-sm text-warning truncate`。图片预览区 `p-10` + 4px 马赛克底；代码/文本 512KB 上限，Office 25MB，PPTX 64MB；PDF/Office/PPTX 文档头有 `border-border` 分隔线。

### 3.5 对话区 / 消息列（ConversationTimeline + SessionPane）
- 滚动容器：`min-h-0 flex-1 overflow-x-hidden overflow-y-auto [scrollbar-gutter:stable_both-edges]`；markdown 表格左右 inset 变量默认 16px（max-md 8px）；无外层横向滚动。
- 内容列宽：会话态 `w-full max-w-6xl` = **1152px**；草稿/空态居中布局 `max-w-2xl` = **768px**；均 `mx-auto w-full shrink-0`。桌面内容额外用 `.v4-conversation-inset { width: min(100%, calc(100cqw - 2 * var(--conversation-inset, 16px))); margin-inline:auto }`，默认左右各 16px 安全内缩；当同一查询下 turn navigator 已激活且有 ≥2 个匹配 turn，在 `@min-[800px]/conversation` 下变为 `mx-6` 且 `--conversation-inset:48px`。
- Turn 容器（`ConversationTurnGroup` section）：`relative mx-auto flex w-full flex-col gap-5 px-[var(--v4-message-inline-padding,16px)] @md/conversation:px-[var(--v4-message-inline-padding,24px)] pb-5`；首行无用户气泡时 `pt-0`，否则 `pt-14`=56px 顶部留白；桌面非浮窗/非居中空态时 `--v4-message-inline-padding:0px`（由共同内容列负责 gutter）。消息/工作项纵向 gap **20px（gap-5）**；连续 work-items 的 `[data-conversation-work-items] > * + *` 额外 `padding-top:12px`（组内列表为 4px）。
- 底部 Composer dock：`sticky bottom-0 pb-4`=16px 下留白；内容层与消息列同宽（`max-w-6xl`，草稿居中时 `max-w-2xl`），`z-20`；dock 背景用 `linear-gradient(to bottom, transparent, var(--color-background) calc(100% - 16px - var(--radius-2xl,16px)))` 遮盖滚动穿透；浮窗形态（Side Pane full-view）为 `absolute inset-x-0 bottom-0`，滚动区底部 `mb-[calc(floatingDockHeight+12px)] pb-4`。回到底部按钮：圆形居中位于 dock 上方 `mb-4`，运行中带环形渐变进度。
- **用户消息**：行 `flex flex-col items-end`（右对齐）；气泡 `ConversationUserInputBubble`：`flex max-w-full flex-col gap-2 rounded-xl rounded-tr-xs border border-border bg-surface px-4 py-3 text-ui-base text-foreground @min-[624px]/conversation:max-w-xl`；`styles.css` 覆盖为无边框、`border-top-right-radius:12px`、`background-color: var(--color-user-message-bubble)`；支持 squircle 时 `border-radius:24px; border-top-right-radius:24px`。即最大宽 **576px**（容器 ≥624px 时），padding 16px/12px，gap 8px，正文 14px/1.5；在 `@supports (corner-shape: squircle)` 下为 24px 连续圆角。附件区 `mb-2 flex max-w-xl flex-col items-end gap-2`，媒体/文件/引用 chips 右对齐 wrap gap-2；附件缩略图/文件胶囊 `rounded-lg border border-border bg-surface p-1.5`，纯文本附件 pill `rounded-full bg-surface px-3 py-1.5`。来源/时间/状态 `mt-1 text-right text-ui-sm text-foreground-subtlest`。复制/编辑动作行默认 `opacity-0 group-hover/user-row:opacity-100 focus-within:opacity-100`（手机远控常显）。
- **助手消息**：无气泡底色、占满内容列宽 `w-full text-ui-base`；Markdown 由 GenUiMessageResponse/Streamdown 渲染；操作行（复制/赞/踩/重试/分叉）在轮尾 `mt-1`，桌面默认 hover/focus 才显示（`opacity-0 group-hover/assistant-row:opacity-100 focus-within:opacity-100`），手机常显。Tool/Thinking/正文同属 `group/assistant-turn flex w-full flex-col gap-5`。标题层级：h1 text-ui-xl，h2 text-ui-lg，h3–h6 text-ui-base（h3/h4 semibold，h5 medium，h6 normal）；正文/链接/表格 text-ui-base；行内代码 `font-mono text-ui-sm` 背景 `--color-markdown-inline-code`＝`--color-tag`。

### 3.6 Thinking / Reasoning 块
来源：`components/ai-elements/reasoning.tsx` + `ConversationRowView`（`ReasoningRowView`）+ 文档 `docs/chat/reasoning-streaming-auto-collapse.md`。
- 外层 `Collapsible`：`not-prose min-w-0 flex flex-col w-full`，默认 `defaultOpen=false`（流式与完成均默认收起）；`autoCollapseKey` 变化且用户未手动交互时自动收起；收起后内容延迟 300ms 卸载。
- 触发摘要行：`summary-hover-text group/reasoning inline-flex max-w-full min-w-0 items-center gap-2 self-start text-ui-base transition-colors`。
  - 图标：`BrainIcon` `size-4 shrink-0 text-foreground-subtle group-hover/reasoning:text-foreground`（静态，不用旋转 spinner）。
  - 流式中且收起：标签 `正在思考`（en `Thinking`）+ `animated-gradient-text animated-gradient-text-foreground font-normal text-foreground-subtle`（foreground 低对比扫光渐变，4s linear infinite，300% 背景）；右侧跟单行原始流式摘要 `text-foreground-subtlest whitespace-nowrap flex-1 overflow-hidden min-w-0`，溢出时左右 16px mask 淡出并自动滚到末尾；换行时 300ms 翻滚、500ms 停留，最多当前+2 待播。
  - 完成：`思考`（en `Thought`）`font-normal text-foreground-subtle` + 间隔 `gap-2` + 耗时 `font-normal text-foreground-subtlest`；文案 `持续了几秒` / `持续了 {seconds} 秒`（en 无 for/took，直接 `N seconds`）；无 duration 时 `持续了几秒`。展开运行中标签切换为 `Thought · duration` 并每秒更新。
  - 折叠箭头：`ChevronRightIcon` `size-4 shrink-0 text-foreground-subtlest`，收起 opacity-0 hover 显示，展开 `rotate-90 opacity-100`（过渡 200ms）。
- 展开内容：`CollapsibleContent data-reasoning-content` → 内层 `pt-3`（12px）；滚动盒 `max-h-60`（240px）`space-y-2 overflow-auto text-ui-base text-foreground-subtlest ml-2 border-l border-border pl-3.5`（8px 左外边距 + 14px 左内边距 + 1px 左导线）；正文 `min-w-0 whitespace-pre-wrap break-words text-foreground-subtlest`；滚动时按位置加边缘 mask（顶部只在底部、底部只在顶部、中间上下）；默认吸底，用户上滑后暂停。CUA 组内嵌套 `variant="nested"` 时去掉左导线与 ml-2。

### 3.7 ToolCallBlocks（工具调用）
来源：`ToolCallBlocks/ToolLayout.tsx`、`ToolSummaryRow.tsx`、`ToolCallProgressIndicator.tsx`、`QueuedSummaryContent.tsx`、`docs/ui/tool-display-rendering.md`。
- **收起态即一行摘要**，无卡片外壳/无背景，`ToolLayout` 根 `w-full flex flex-col`；`ToolSummaryRow`：`summary-hover-text group/tool-summary inline-flex max-w-full cursor-pointer items-center gap-2 self-start text-left text-ui-base transition-colors`（不可展开或 action 模式对应 div/role=button；focus-visible ring-2 ring-input-border-focused）。行内顺序：图标 → kindLabel → kindDetail → sourceLabel → SummaryContent（primary/secondary/diff/status）→ chevron。
  - 图标槽：`shrink-0 text-foreground-subtle group-hover/tool-summary:text-foreground`，`size-4`；运行中保持静态不旋转。
  - kindLabel：`font-normal whitespace-nowrap shrink-0`；运行中 `animated-gradient-text animated-gradient-text-foreground`（扫光），非运行 `text-foreground-subtle`。
  - sourceLabel：`rounded border border-border bg-background-alt px-1.5 py-0.5 text-ui-xs leading-none text-foreground-subtlest`。
  - 摘要内容：`min-w-0 flex max-w-full items-center gap-2 font-normal text-foreground-subtle`；primaryText 支持摘要翻滚（同 Thinking，300ms/500ms）。hover 时文字通过 `.summary-hover-text:hover { -webkit-text-fill-color: var(--color-foreground) }` 提亮，图标同步到 foreground。
  - chevron：`size-4 text-foreground-subtlest opacity-0 group-hover/tool-summary:opacity-100`，展开 `rotate-90 opacity-100`；过渡 200ms。
- **状态**：
  - 状态标签不单独着色，随摘要 `font-normal text-foreground-subtle`；失败态文字加 `underline decoration-dotted underline-offset-2 cursor-help`，错误详情挂 Tooltip（`max-w-96`，3 行截断 + 复制按钮）；不因失败强制展开详情。
  - 通用状态文案 key：`chat.toolCall.status.pending/running/completed/failed/denied/stopped`（等待中/执行中/已执行/执行失败/已拒绝/已停止）。
  - 运行状态：kindLabel 扫光渐变；工具进度条 `h-1 w-16 shrink-0 overflow-hidden rounded-full bg-surface-hover`，填充 `bg-brand rounded-full`（有 fraction 定宽 200ms 过渡，否则 1/3 宽 indeterminate 1.2s ease-in-out 往返），后跟 `·` 与 `text-ui-sm text-foreground-subtle` message；reduced-motion 下 progress 无动画满宽。
  - 语义色（仅实际语义处）：成功/完成图标或状态用 `text-success`；警告/受阻 `text-warning`；失败/错误文本 `text-destructive`，错误块常用 `rounded-lg bg-destructive/10 px-3 py-2 text-ui-base text-destructive`；warning 边框 `border-warning/40`。不要为摘要行硬加状态色。
- **展开态**：`CollapsibleContent className="text-popover-foreground outline-none"`，内层 `pt-2`（8px）；收起延迟 300ms 卸载内容（保留 Radix 高度动画）；`autoOpen` 支持完成后首次自动展开一次；`forceOpen` 不可收起；`autoCollapseOnComplete`（子智能体）运行→完成边沿自动收起一次。展开具体块：文本结果/错误栈/代码常用 `bg-card border border-border rounded-xl`（12px 圆角、bg-card、1px border-border）；图片结果单列；工具展开内容 `pt-2`，thinking `pt-3`。展开记忆按 toolId 存入内存 Map（会话内保持）。
- **连续分组**（`ConsecutiveSummaryGroup`）：`min-w-0`；触发组头 `flex w-fit max-w-full min-w-0 cursor-pointer items-center gap-2 text-ui-base`，图标盒 `size-4`，统计文字 `min-w-0 truncate text-foreground-subtle`（组运行中且无活动项时扫光）；展开内容 `mt-2 max-h-[calc(16lh+30*var(--spacing))] overflow-y-auto text-ui-base`，内层 `relative ml-2 flex flex-col gap-2 pl-4 before:absolute before:inset-y-0 before:left-0 before:border-l before:border-border`（组内统一左导线，隐藏子摘要图标与子 thinking 导线），即 `[data-conversation-work-items="group"]`。普通 work items 纵向间隔由 `styles.css` 统一 `padding-top:12px`，明确分组列表保持 4px。

### 3.8 权限确认卡与等待徽标
来源：`PermissionDialog.tsx`、`TaskInteractionBadge.tsx`、`V4InteractionDialogs.tsx`。
- 呈现位置：bottom dock 内替换 Composer；当 `blockingRequestId` 存在时 Composer 保留挂载但 `display:none; aria-hidden=true`，权限/问答卡成为唯一底部交互。权限卡外层容器 `w-full shrink-0 relative z-1`。
- 卡片：`w-full rounded-2xl border border-border bg-popover shadow-xs overflow-hidden`（16px 圆角、bg-popover、1px border-border、shadow-xs）；内部 `flex flex-col gap-3 p-3`（12px padding/gap）。
- 头部：`flex flex-wrap items-center gap-2`；标题 `text-ui-base font-medium leading-tight text-foreground-subtle`（`需要权限` / en Need permission）；右侧 `InteractionRequestOriginBadge`。原因/描述行 `text-ui-base leading-5 text-foreground`（leading-5 = 20px）；工具预览块由具体 ToolCallBlock 渲染（同 §3.7 展开样式）。
- 选项列表：`role=listbox`，`space-y-1`（4px 行距）；每行 `flex w-full items-center gap-3 rounded-xl px-3 py-2 text-left outline-none transition-colors`；选中 `bg-selected`，hover `bg-hover`；被禁用 `opacity-50 cursor-not-allowed`。行内：序号 `w-5 shrink-0 text-ui-base font-medium self-center`（选中 text-foreground，否则 text-foreground-subtlest）；标签 `text-ui-base font-medium text-foreground`；说明 `text-ui-base leading-4 text-foreground-subtle`（16px 行高）；规则 scope 用 inline 前缀 chips。可带可选反馈行（序号 + 无边框 Textarea `max-h-[5lh]`，placeholder `告诉模型接下来应该怎么做...`，aria-label `拒绝时给模型的可选反馈`）。
- 错误行：`text-ui-base text-destructive`（role=alert）。
- 底栏：`flex shrink-0 items-center justify-between gap-2 px-1`；左侧 Info 图标（16px text-foreground）+ 键盘提示 `text-ui-base text-foreground-subtle`（`使用 Tab / 上下键选择，回车确认`）；右侧确认按钮 `Button size="lg"`（h-8=32px, rounded-lg 8px, px-2.5）`bg-brand text-foreground-inverse hover:bg-brand/80`，文案 `确认`。
- 等待徽标（任务列表/气泡）：`relative inline-flex h-5 shrink-0 items-center justify-center overflow-hidden rounded-full border border-transparent bg-interaction-confirmation-surface px-2 text-ui-sm font-medium text-interaction-confirmation-foreground`（20px 高胶囊，确认绿；权限与问答统一绿色，不混用 success/ask 蓝）；可倒计时时叠 `.zcode-task-interaction-countdown-fill absolute inset-0 origin-left bg-interaction-ask-fill` scaleX 进度动画，hover/focus 切换 snooze 文案。

### 3.9 Composer（输入区）
来源：`prompt-editor/ChatPromptEditor.tsx`、`LexicalChatInput.tsx`、`ConversationComposer.tsx`、`V4ComposerToolbar.tsx`、`V4ComposerModeControls.tsx`、`ChatPromptActionMenu.tsx`。
- 外层 `[data-testid=v4-composer]`：`chat-composer-region z-20 w-full shrink-0 @container/composer`，草稿居中时外层 `max-w-2xl`（768px）；会话态由 timeline dock 的 `max-w-6xl`（1152px）约束。
- 草稿态带 `contextHeader`（工作区菜单/Git 分支）时，外层 `.chat-composer-input-surface` 追加 `rounded-2xl bg-surface shadow-xl/5`，context header 行 `relative z-10 p-1.5 flex flex-wrap items-center gap-0`；错误横幅独立于输入壳（`mb-6 w-full`）不能并入同一圆角卡。
- **输入壳（`[data-composer-layout="stacked|inline"]`）**：`relative flex flex-col gap-3 overflow-hidden rounded-2xl border-[0.5px] border-input-border bg-input p-3 shadow-(--shadow-composer-soft) transition-colors hover:border-input-border-hover focus-within:!border-input-border-focused focus-within:bg-input-focused`。
  - 即：16px 圆角、0.5px 边框、bg-input、12px padding、12px 纵向 gap；hover 边框 border-hover，focus-within 边框 input-border-focused + 底色 input-focused。Zai Light focus 边框 rgba(13,13,13,0.15)，Zai Dark 为 rgba(255,255,255,0.15)；默认 light focused 是 brand。
  - 拖拽悬停：`border-brand bg-input-focused ring-1 ring-brand/30`，叠加 `absolute inset-0 z-10 rounded-2xl bg-accent/55 backdrop-blur-sm` 蒙层 + 居中 pill `rounded-full border border-border bg-accent px-4 py-2 text-ui-base shadow-sm`（Hand 图标 16px）。
  - 默认 `stacked`：顶部附件/上下文 chips（topContent，`flex max-w-full flex-wrap gap-2`；图片缩略图 `size-12 rounded-lg bg-surface`；文件 chip `h-12 w-fit max-w-full min-w-0 gap-2 rounded-lg border border-border bg-surface p-1.5 pr-6`）→ 编辑器 → 工具栏。`inline` 仅 Side Pane full-view 浮窗使用：`flex-row flex-wrap items-end gap-2 p-2`，`+` 菜单移到输入左侧，编辑器 `min-w-1/2 flex-1 py-1 [&_[contenteditable]]:min-h-5`。
  - 编辑器（Lexical ContentEditable）：`min-h-10 max-h-40 overflow-y-auto text-foreground outline-none`（最小 40px、最大 160px 纵向滚动），字号 `text-ui-base`（移动 Web 需防缩放时 `text-mobile-input-safe` 16px）；placeholder 绝对定位左上 `text-foreground-subtlest`，移动远控最多两行。桌面完整 placeholder：zh `向 ZCode 提问，使用 @ 添加上下文，使用 / 选择命令或能力`（准确原文见 JSON `chat.placeholder.newTask`）；手机 `chat.placeholder.newTaskMobile`；已有会话空闲 `提出后续修改要求`；处理中 `继续输入以排队后续修改`。历史快照未到达时不显示新任务 placeholder。
  - 工具栏：`group/toolbar flex items-end gap-3`（inline 时 `shrink-0 gap-1.5`）；左区 `flex min-w-0 flex-1 items-center`，leading content `flex shrink-0 items-center gap-1`：`+` action menu → 模式/权限选择 → 模型/思考/用量/语音簇（顺序由 `ConversationComposer` 组合；扩展 `composer.status` 位于用量圆环左侧）；右区 `ml-auto flex shrink-0 items-center justify-end gap-1.5`。
  - `+` 按钮（`ChatPromptActionMenu`）：ghost `icon-md` = **28×28px**，`rounded-lg`（8px），`PlusIcon` 16px。菜单 shell 走 DropdownMenu `rounded-lg bg-menu border-popover-border shadow-md p-1`，项 `rounded-md px-2 gap-2 text-ui-base h-7`，相邻项 `gap-0.5`=2px。
  - 模式/模型/思考 selector：紧凑 `Button size="sm"`（h-6=24px）或 toolbar 行高 28px，图标 16px，chevron 14px，text-ui-base / text-ui-sm；模型 trigger 按可用空间七档压缩（最后退化为 28px Package 图标按钮），名称单行；思考档位 off/on/minimal/low/medium/high/xhigh/max/ultra；模式 default/plan/acceptEdits（GLM 映射 guarded/default/plan/yolo 等）。快捷键 Ctrl+M 只打开模型菜单。
  - 语音按钮（可用时）ghost/icon 风格；录音胶囊用 `--color-voice-input-surface` / `--color-voice-input-wave`（sky 固定 hex，见 token 表）。
  - **发送按钮**：`Button size="icon-md"` = **28×28px**，`rounded-full`，`bg-brand text-ui-base text-foreground-inverse hover:bg-brand/80`，图标 `ArrowUpIcon size-4`（16px），pending 时换 `Spinner size-4`；Zai Light 黑底白箭头，Zai Dark 白底黑箭头；aria-label `发送`（增强 tooltip 含 Enter/Esc 快捷键提示）。
  - **停止按钮**（运行中且草稿为空时替换发送键）：`Button variant="secondary" size="icon-md" className="rounded-full"`，即 28×28px 圆钮 `bg-secondary text-foreground`，图标 `SquareIcon size-4 fill-current`；aria-label `停止生成`（chat.stop）。有草稿时仍显示发送键（提交会入队）。
  - 队列条（有排队消息）：位于输入壳上方紧邻，标题 `待发送消息（{count}）`，可拖拽排序/立即/编辑/删除，队列暂停提示与继续按钮；Phase 1 可仅做标题与基础列表。
  - 编辑器上方状态胶囊/Goal/Todo/Git 状态、错误横幅 `ChatErrorBanner`、初始化失败条（`mb-2 flex flex-wrap items-center gap-2 rounded-xl border-[0.5px] border-border bg-surface backdrop-blur-md py-2 pl-3 pr-2 text-ui-base`）。

### 3.10 欢迎 / 空状态（ConversationDraftEmptyState）
来源：`v4/ConversationDraftEmptyState.tsx`、`ConversationTimeline.tsx`、`docs/ui/chat-empty-greeting.md`、`chat-empty-state-logo.md`。
- 空态布局（新任务草稿、消息数为 0）：`responsiveCenteredEmptyLayout` 为 `flex min-h-full flex-col items-center px-2`，`::before` 顶部弹性留白 `min-h-[52px] basis-[29dvh]`，`::after` 底部 `min-h-4 flex-1`；空态容器 `flex w-full max-w-2xl shrink-0 items-center justify-center`（768px），其下直接是 Composer（草稿居中 `max-w-2xl`）。
- 组件根：`relative mb-10 flex w-full max-w-2xl flex-col items-center justify-center gap-6 text-foreground sm:mb-8`（gap 24px；底部 mb 40px / sm 32px）。
- 问候语：`relative z-10 w-full px-4 text-center font-medium text-foreground`，桌面字号在 **20–30px** 随容器宽度自适应（`--v4-draft-greeting-font-size`，基于标题自身可用宽与 30px 原始文本宽比例取 floor，最小 20px；行高 `1.2`；字体为默认无衬线，非 serif）；手机远控固定 20px（`text-xl/[1.2]`）。按本地小时取文案：
  | 时段 | zh key / 文案 | en 文案 |
  |---|---|---|
  | 05–09 | `chat.empty.greeting.morningEarly` 早上好呀，新的一天开始啦 | Morning, ready when you are |
  | 09–12 | `chat.empty.greeting.morning` 上午好呀，有什么想让我帮忙的吗 | Morning, how can I help? |
  | 12–14 | `chat.empty.greeting.noon` 中午好呀，要不要先休息一下 | Noon break? |
  | 14–18 | `chat.empty.greeting.afternoon` 下午好呀，接下来交给我吧 | Good afternoon! Leave the rest to me. |
  | 18–23 | `chat.empty.greeting.evening` 晚上好呀，今天辛苦啦 | Evening, nice work today |
  | 23–05 | `chat.empty.greeting.lateNight` 夜深啦，别忘了照顾好自己哦 | It's late—remember to take care of yourself. |
  | Office 模式 | `chat.empty.greeting.office` 今天有什么工作，交给我吧 | （对应 key 见 JSON） |
  边界时刻自动刷新；不拼接项目/工作区名。
- 背景 Logo：`pointer-events-none absolute left-1/2 top-1/2 aspect-[5/4] w-[min(72vw,25rem)] -mt-10 -translate-x-1/2 -translate-y-1/2 text-foreground-subtlest`（最大宽 400px，上移 40px；原始 400×320 比例）；浅色：内联 SVG 描边 `currentColor`，`opacity-70` + mask `linear-gradient(to_bottom, black 0%, transparent 70%, transparent 100%)`；深色（`.dark`）换成 `assets/Z.svg` 图片（自带渐变透明，不再叠 mask/opacity）。两套互斥（`dark:hidden` / `hidden dark:block`）。

### 3.11 桌面窗口框架与窗控
- `DesktopWindowFrame`：根 `flex h-dvh flex-col overflow-hidden border-border text-foreground`；macOS 根背景 `bg-background-alt`（透明 vibrancy 下层），Windows/Linux/Web `bg-background-win-alt`；Linux 桌面 `rounded-[16px]`，拖动/缩放时 `platform-linux-window-transforming:[clip-path:inset(0_round_16px)]`，最大化 `rounded-none`；内部 `relative flex-1 min-h-0 w-full`。
- `DesktopWindowControls`：仅 Windows/Linux 桌面在 Header 或 Side Header 右侧内联渲染；容器 `flex shrink-0 items-center gap-0.5 [app-region:no-drag]`（按钮间距 2px）；三个按钮依次 minimize(`MinusIcon`)/maximize(`WindowMaximizeIcon` 或 `WindowRestoreIcon`)/close(`XIcon`)，均 `Button variant="ghost" size="icon-md"` = **28×28px，rounded-lg，图标 16px**，默认文字色 `text-foreground`；普通按钮 hover `bg-hover`，关闭 hover `bg-destructive text-destructive-foreground`（Zai Light #E03131 白字 / Zai Dark #FF5C5C 白字）。macOS 使用系统原生红绿灯（不渲染自绘组）；Web/手机隐藏。
- 自绘窗口图标使用 `createLucideIcon`，24×24 viewBox，图形收在 5–19 坐标；WindowMaximize 为 5,5–19,19 圆角方框，WindowRestore 为前层 (5,9) 10×10 圆角矩形 + 后层路径。面板切换自定义图标：`PanelLeftExpanded/PanelLeftCollapsed/PanelRightExpanded/PanelRightCollapsed` 24×24 外框 + 对应竖线；完整视图 `PanelFullViewEnter/Exit`；默认线宽继承 1.5。

---

## 4. 图标风格（lucide-react）
- 来源：全线直接 `import ... from "lucide-react"`，应用根部 `Root.tsx` 用官方 `LucideProvider strokeWidth={DEFAULT_LUCIDE_STROKE_WIDTH}`，默认 **strokeWidth = 1.5**（`components/icons/windowIcons.ts`）；24×24 viewBox，圆端点/圆连接，`stroke="currentColor"`，默认无填充（少数状态如停止方块用 `fill-current`）。Rust 侧：SVG 直接使用 viewBox `0 0 24 24`、fill=none、stroke=currentColor、stroke-width 1.5、stroke-linecap=round、stroke-linejoin=round；或统一以 rune-kit 实现同路径。
- 尺寸基线：默认界面图标 **16px (`size-4`)**；轻量/行内 **14px (`size-3.5`)**；小号按钮/状态 **12px (`size-3`)**；大号/空态/头像 20–24px（`size-5`/`size-6`）；品牌/launcher 图标可用 32–40px。图标颜色随语义：正文/按钮 `currentColor`；次级 `text-foreground-subtle`；三级 `text-foreground-subtlest`；hover 通常提亮到 `text-foreground`。
- 次级/三级图标透明度（DESIGN.md）：次级 60%，三级浅色 40% / 深色 30%（`--lucide-subtlest-opacity`）；实现上标准 Lucide 图标是不透明整描边再整体混合，避免多路径交点叠加变深。Rust 侧可用整 SVG opacity（0.6 / 0.4 / 0.3）或对应 token 颜色，不要给每段 path 单独降 alpha。
- Phase 1 高频 Lucide 名称（按源码出现频次）：`ChevronRight`、`Check`、`ChevronDown`、`Copy`、`Info`、`AlertTriangle`/`TriangleAlert`、`Search`、`Plus`、`ArrowRight`、`ArrowLeft`、`ArrowUp`、`ArrowUpRight`、`Trash2`、`Minus`、`X`、`Folder`、`FolderOpen`、`File`、`FileText`、`FileCode2`、`Image`、`ExternalLink`、`RefreshCw`、`RotateCcw`、`Undo2`、`Pencil`、`Pen`、`Eye`、`Download`、`Globe`、`GitBranch`、`SquareTerminal`、`Square`、`Circle`、`CircleX`、`CircleAlert`、`AlertCircle`、`LoaderCircle`（加载可旋转）、`Spinner`、`Brain`、`Clock`、`Target`、`Wrench`、`Hand`、`Package`、`Rocket`、`Maximize2`、`PanelLeftExpanded/Collapsed`、`PanelRightExpanded/Collapsed`、`PanelFullViewEnter/Exit`、`MessageSquare`、`MessageSquareText`、`Settings`、`Sun`/`Moon`（主题切换可用）、`Monitor`、`Languages`、`Ellipsis`、`Paperclip`、`ArrowDown`。
- 自定义图标路径（`components/icons/windowIcons.ts`）：`WindowMaximize`: `M17.4444 5H6.55556C5.69645 5 5 5.69645 5 6.55556V17.4444C5 18.3036 5.69645 19 6.55556 19H17.4444C18.3036 19 19 18.3036 19 17.4444V6.55556C19 5.69645 18.3036 5 17.4444 5Z`；`WindowRestore`: path `M9 5H13C16.3137 5 19 7.68629 19 11V15` + rect x=5 y=9 w=10 h=10 rx=2；`PanelLeftExpanded` 外框 `M7 21H17C19.2091 21 21 19.2091 21 17V7C21 4.79086 19.2091 3 17 3H7C4.79086 3 3 4.79086 3 7V17C3 19.2091 4.79086 21 7 21Z` + `M9 3V21`。

---

## 5. 文案提取（Phase 1，zh-CN / en-US）
- 从 `packages/ui/src/i18n/locales/zh-CN.ts` 与 `en-US.ts` 用 Bun 直接加载原 TS 模块（包含末尾 spread 的 request-security 消息），按 key 逐条原样提取 **150 条**（无缺失）。占位符语法 `{name}`；ZCode `createIntl` 找不到 key 时回退显示 key 本身。
- 机读文件 `docs/i18n-phase1.json` 结构：`{ source, commit, note, locales: { "zh-CN": {key: text}, "en-US": {key: text} } }`，Rust 可直接 `include_str!` + serde 解析或生成 `phf`。
- Phase 1 文案表（按功能分组，共 150 条；与 JSON 同步）：

---

## 6. Rust / Rune 对齐要点（摘要）
1. 默认主题 `zai-dark`；System 跟随系统映射到 zai-light/zai-dark。根 class 语义用枚举 Theme。
2. 字号统一走 `text-ui-*` 层级（14 基准），只改 `--ui-font-size`；不要用 rem 缩放图标/间距。
3. 布局：Sidebar 264px（min 264 / max 50%、可隐藏），Header 48px，内容列 max 1152px（草稿 768px），Composer 壳 16px 圆角 + 12px padding，发送/停止 28px 圆钮，Permission 卡 16px 圆角 + bg-popover + 选项 rounded-xl 选中 bg-selected。
4. 视觉对齐优先复用上述 token；所有半透明边框/表面在 Rust 里用 rgba u8（见 token 表），例如 Zai Dark border = (255,255,255,26)，表面 = (255,255,255,13)，用户气泡 = (255,255,255,20)。
5. 图标 SVG 默认 strokeWidth 1.5、24 viewBox、size 16px；窗口控制 28px ghost 按钮间隔 2px，关闭 hover 用 destructive。

（本文件所有源码引用均来自只读检查；未修改 /workspace/ZCode。）

### common 常用

| key | zh-CN | en-US |
|---|---|---|
| `common.loading` | 加载中... | Loading... |
| `common.connecting` | 连接中... | Connecting... |
| `common.cancel` | 取消 | Cancel |
| `common.retry` | 重试 | Retry |
| `common.close` | 关闭 | Close |
| `common.confirm` | 确认 | Confirm |
| `common.open` | 打开 | Open |
| `common.save` | 保存 | Save |

### 导航 / 项目 / 任务

| key | zh-CN | en-US |
|---|---|---|
| `titleBar.menu.file.newTask` | 新建任务 | New task |
| `titleBar.menu.file.openWorkspace` | 打开工作区 | Open workspace |
| `workspaceSidebar.newConversation` | 新建任务 | New task |
| `workspaceSidebar.addProject` | 添加项目 | Add project |
| `workspaceSidebar.workspaces` | 任务 | Tasks |
| `workspaceSidebar.conversationsSection` | 任务 | Tasks |
| `workspaceSidebar.projectsSection` | 项目 | Projects |
| `workspaceSidebar.reconnect` | 重新连接 | Reconnect |
| `workspaceSidebar.connecting` | 连接中 | Connecting |
| `workspaceSidebar.connectionOffline` | 离线 | Offline |
| `workspaceSidebar.notConnected` | 未连接 | Not connected |
| `taskList.newThread` | 新建任务 | New task |
| `taskList.noTasks` | 暂无任务 | No tasks yet |
| `taskList.loading` | 正在获取任务... | Loading tasks... |
| `taskList.permissionTag` | 等待确认 | Awaiting approval |
| `taskList.untitled` | 新任务 | New task |
| `project.projects` | 项目 | Projects |
| `project.tasks` | 任务 | Tasks |
| `project.archived` | 已归档 | Archived |

### 搜索 / 命令面板

| key | zh-CN | en-US |
|---|---|---|
| `commandCenter.open` | 搜索 | Search |
| `commandCenter.placeholder` | 搜索操作、任务或文件 | Search actions, tasks, or files |
| `commandCenter.noResults` | 暂无相关结果 | No related results |
| `commandCenter.scope.commands` | 操作 | Actions |
| `commandCenter.scope.conversations` | 任务 | Tasks |
| `commandCenter.scope.files` | 文件 | Files |
| `quickPick.placeholder` | 输入命令 | Type a command |
| `quickPick.empty` | 没有找到匹配命令。 | No matching commands. |
| `quickPick.find.title` | 在任务中查找 | Find in task |
| `quickPick.find.placeholder.conversation` | 搜索消息... | Search messages... |
| `quickPick.find.noResults.conversation` | 没有找到消息 | No messages found |
| `quickPick.find.scope.conversation` | 搜索消息 | Search messages |
| `quickPick.find.scope.changes` | 搜索文件变更 | Search file changes |
| `quickPick.command.switchThemeToDark` | 切换主题到深色 | Switch theme to dark |
| `quickPick.command.switchThemeToLight` | 切换主题到浅色 | Switch theme to light |

### 设置 / 主题 / 模型

| key | zh-CN | en-US |
|---|---|---|
| `settings.title` | 设置 | Settings |
| `settings.themeMode.light` | 浅色 | Light |
| `settings.themeMode.dark` | 深色 | Dark |
| `settings.themeMode.system` | 系统 | System |
| `settings.uiFontSize` | 界面字号 | UI font size |
| `settings.locale.zh-CN` | 中文简体 | 中文简体 |
| `settings.locale.en-US` | English | English |
| `settings.modelProviderTitle` | 模型设置 | Model settings |
| `settings.modelProvider.baseUrl` | Base URL | Base URL |
| `settings.modelProvider.apiKey` | API Key | API key |
| `chat.toolbar.model.label` | 选择模型 | Choose model |
| `chat.toolbar.model.searchPlaceholder` | 搜索模型... | Search models... |
| `chat.toolbar.model.empty` | 未找到匹配模型 | No models found |
| `chat.toolbar.model.manageModels` | 管理模型 | Manage models |
| `chat.toolbar.model.remoteWaiting` | 等待远程模型 | Waiting for remote models |
| `chat.toolbar.combined.selectModel` | 选择模型 | Select model |
| `chat.toolbar.thoughtLevel.label` | 推理强度 | Reasoning effort |
| `chat.toolbar.thoughtLevel.value.medium` | 中 | Medium |
| `chat.toolbar.thoughtLevel.value.high` | 高 | High |
| `mode.plan` | 计划 | Plan |

### 对话核心 / 空状态 / Composer

| key | zh-CN | en-US |
|---|---|---|
| `chat.empty.greeting.morningEarly` | 早上好呀，新的一天开始啦 | Morning, ready when you are |
| `chat.empty.greeting.morning` | 上午好呀，有什么想让我帮忙的吗 | Morning, how can I help? |
| `chat.empty.greeting.noon` | 中午好呀，要不要先休息一下 | Noon break? |
| `chat.empty.greeting.afternoon` | 下午好呀，接下来交给我吧 | Good afternoon! Leave the rest to me. |
| `chat.empty.greeting.evening` | 晚上好呀，今天辛苦啦 | Evening, nice work today |
| `chat.empty.greeting.lateNight` | 夜深啦，别忘了照顾好自己哦 | It's late—remember to take care of yourself. |
| `chat.empty.greeting.office` | 今天有什么工作，交给我吧 | What's on your plate today? Leave it to me. |
| `chat.empty.title` | 开始对话 | Start a Conversation |
| `chat.placeholder.newTask` | 向 ZCode 提问，使用 @ 添加上下文，使用 / 选择命令或能力 | Ask ZCode anything, @ to add context, / for commands or capabilities |
| `chat.placeholder.newTaskMobile` | 向 ZCode 提问… | Ask ZCode anything… |
| `chat.placeholder.followUpAsk` | 提出后续修改要求 | Ask for follow-up changes |
| `chat.placeholder.followUpQueue` | 继续输入以排队后续修改 | Keep typing to queue follow-up changes |
| `chat.send` | 发送 | Send |
| `chat.stop` | 停止生成 | Stop |
| `chat.scrollToBottom` | 滚动到底部 | Scroll to bottom |
| `chat.initialization.failed` | 初始化失败，暂时无法发送 | Initialization failed. Sending is unavailable. |
| `chat.initialization.retry` | 重试 | Retry |
| `chat.queue.enqueue` | 加入队列 | Queue message |
| `chat.queue.title` | 待发送消息（{count}） | Queued messages ({count}) |
| `chat.message.copy` | 复制 | Copy |
| `chat.message.edit` | 编辑 | Edit |

### 思考块

| key | zh-CN | en-US |
|---|---|---|
| `chat.reasoning.thinking` | 正在思考 | Thinking |
| `chat.reasoning.thought` | 思考 | Thought |
| `chat.reasoning.durationFewSeconds` | 持续了几秒 | a few seconds |
| `chat.reasoning.durationSeconds` | 持续了 {seconds} 秒 | {seconds} seconds |

### 工具调用

| key | zh-CN | en-US |
|---|---|---|
| `chat.toolCall.status.pending` | 等待中 | Pending |
| `chat.toolCall.status.running` | 执行中 | Running |
| `chat.toolCall.status.completed` | 已执行 | Completed |
| `chat.toolCall.status.failed` | 执行失败 | Failed |
| `chat.toolCall.status.denied` | 已拒绝 | Denied |
| `chat.toolCall.status.stopped` | 已停止 | Stopped |
| `chat.toolCall.expandDetails` | 展开工具详情 | Expand tool details |
| `chat.toolCall.collapseDetails` | 收起工具详情 | Collapse tool details |
| `chat.toolCall.result` | 结果 | Result |
| `chat.toolCall.kind.read` | 读取 | Read |
| `chat.toolCall.kind.search` | 搜索 | Search |
| `chat.toolCall.kind.edit` | 编辑 | Edit |
| `chat.toolCall.kind.terminal` | 终端 | Terminal |
| `chat.toolCall.execute.running` | 正在执行 | Running |
| `chat.toolCall.execute.noOutput` | 没有输出。 | No output. |

### 权限确认

| key | zh-CN | en-US |
|---|---|---|
| `chat.permission.title` | 需要权限 | Permission required |
| `chat.permission.awaitingApproval` | 等待确认 | Awaiting approval |
| `chat.permission.approve` | 允许 | Allow |
| `chat.permission.approveAlways` | 始终允许 | Always allow |
| `chat.permission.allowForSession` | 允许本会话 | Allow for session |
| `chat.permission.deny` | 拒绝 | Deny |
| `chat.permission.denyAlways` | 始终拒绝 | Always deny |
| `chat.permission.fullAccess` | 完全访问 | Full access |
| `chat.permission.files` | 涉及文件 | Files |
| `chat.permission.keyboardHint` | 使用 Tab / 上下键选择，回车确认 | Use Tab / arrow keys to choose, then press Enter to confirm |
| `chat.permission.allowOnce.description` | 仅允许这一次 | Allow only this time |
| `chat.permission.allowAlways.description.command` | 后续相同命令不再询问 | Do not ask again for the same command |
| `chat.permission.denyOnce.description` | 这次先拒绝 | Reject it for now |
| `chat.permission.denyAlways.description.command` | 后续相同命令也会直接拒绝 | Always reject the same command in the future |
| `chat.permission.feedback.placeholder` | 告诉模型接下来应该怎么做... | Tell the model what to do instead... |
| `chat.permission.responseFailed` | 审批未完成，请重试。 | Approval did not complete. Please retry. |

### 代码 / 预览 / Side Pane

| key | zh-CN | en-US |
|---|---|---|
| `codeViewer.title` | 代码查看 | Code viewer |
| `codeViewer.loadingFile` | 正在读取文件... | Loading file... |
| `codeViewer.fileMissing` | 文件不存在，或当前环境无法访问该路径。 | The file does not exist, or this environment cannot access that path. |
| `codeViewer.viewCode` | 查看代码 | View code |
| `codeViewer.viewDiff` | 查看 Diff | View diff |
| `codeViewer.markdownPreview` | 预览 | Preview |
| `codeViewer.markdownSource` | 源码 | Source |
| `codeViewer.wrapLines` | 自动换行 | Wrap lines |
| `codeViewer.fileTooLarge` | 文件超过 512 KB 预览上限，请使用其他编辑器打开以查看完整内容。 | This file exceeds the 512 KB preview limit. Open it in another editor to view the full contents. |
| `codeViewer.partialPreview` | 只显示前 512 KB | Showing first 512 KB |
| `sidePane.expand` | 展开侧边面板 | Expand side pane |
| `sidePane.collapse` | 收起侧边面板 | Collapse side pane |
| `sidePane.newTab` | 新标签页 | New tab |
| `sidePane.launcher.browser` | 浏览网页和预览应用。 | Browse websites and preview apps. |
| `sidePane.launcher.terminal` | 运行命令和查看输出。 | Run commands and view output. |

### 连接 / 错误

| key | zh-CN | en-US |
|---|---|---|
| `remote.status.connected` | 已连接 | Connected |
| `remote.status.connecting` | 连接中 | Connecting |
| `remote.status.offline` | 未连接 | Not connected |
| `remote.status.failed` | 连接失败 | Connection failed |
| `remote.conversation.reconnect` | 重新连接 | Reconnect |
| `remote.action.connect` | 连接 | Connect |
| `remote.action.disconnect` | 断开 | Disconnect |
| `remote.error.unknown` | 连接失败 | Connection failed |
| `remote.error.connectionClosed` | 远程连接已断开 | The remote connection was closed |
| `remote.error.connectionTimeout` | 连接超时 | Connection timed out |
| `remote.error.hostUnreachable` | 无法连接到主机 | Unable to connect to host |
| `chat.error.connectionLost` | 与代理的连接已断开 | Connection to agent lost |
| `chat.error.sendFailed` | 发送失败，请稍后重试。 | Failed to send. Try again later. |
| `chat.error.noAvailableModel` | 当前没有可用模型。请开通编程套餐或配置自定义模型。 | No model available. Upgrade or set a custom model. |
| `chat.error.retry` | 重试 | Retry |
| `appError.title` | 应用界面出了点问题 | The app ran into a problem |
| `appError.retry` | 重试 | Try again |
