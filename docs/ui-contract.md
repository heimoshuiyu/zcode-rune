# Wave 3 UI Module Contract (Frozen)

All UI modules live under `/workspace/zcode-rune/src/ui/` and export the exact signature:

```rust
use rune::{Cx, El};
use rune_kit::Kit;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El
```

Modules & exclusive owners:
- `src/ui/sidebar.rs` — `ui-sidebar`
- `src/ui/timeline.rs` — `ui-timeline` (also optionally `pub fn welcome_view(...)` if helpful, though `view` handles both empty & active states)
- `src/ui/composer.rs` — `ui-composer`
- `src/ui/preview.rs` — `ui-preview-overlays`
- `src/ui/overlays.rs` — `ui-preview-overlays` (returns `El` — either empty zero-size `rune::el()` or overlaid portal/modal/toast)
- `src/ui/header.rs` — `ui-shell-scenes`
- `src/ui/mod.rs` — `ui-shell-scenes`
- `src/scenes.rs` — `ui-shell-scenes`
- `src/main.rs` — `ui-shell-scenes`

Rules:
- Read `docs/rust-contract.md`, `docs/rune-api.md`, `docs/design-spec.md`, and `src/theme.rs` / `src/state.rs` / `src/protocol.rs` / `src/icons.rs` directly for exact field/method names (NEVER guess!).
- Do NOT edit files outside your exclusive ownership. Keep helpers local to your file.
- Do NOT run `cargo check` / `cargo build` in Wave 3 leaf workers (Wave 4 integrator compiles all 5 modules together once to avoid lock contention).
- Note on `Rune` APIs: `El` has NO `.bg()` / `.rounded()` / `.overflow_scroll()` / `.on_click()` / `.select()`. Use `.fill()`, `.radius()`, `.scroll()`, `.on_press()`, `.selectable(true)`.
- Use `s.tr("key")` / `s.trf("key", ...)` for localized strings (check `docs/i18n-phase1.json` exact keys before calling!).

## Phase 2 & 3 Module Additions (Wave 7)

- `src/ui/terminal.rs` — `ui-terminal` (new)
  - `pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El`
- `src/ui/workflow.rs` — `ui-workflow` (new)
  - `pub fn view_run(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit, run: &crate::protocol::WorkflowRun) -> El`
- `src/ui/mod.rs` — `ui-shell` adds `pub mod terminal; pub mod workflow;`
- `src/scenes.rs` — `ui-scenes` exports 10 scenes: `dark, light, empty, mega, permission, preview, workflow, terminal, diff, settings`
