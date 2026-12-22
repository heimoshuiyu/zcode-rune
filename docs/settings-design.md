# Settings Design (ADR)

Status: Accepted (Milestone 1)

## Context

ZCode 4.2.0 owns `{ZCODE_DESKTOP_HOME_DIR || HOME || USERPROFILE}/.zcode/v2/setting.json`. Its
settings service validates the full `AppSettings` schema, strips unknown keys on every
read/write, and serializes updates behind its own lock while rewriting the complete parsed
object. Writing Rune-only preferences into that file would either be silently discarded or
risk clobbering ZCode's own settings. At the same time, four groups of preferences are
meaningfully shared between ZCode and Rune and should stay in sync when both run.

## Decision

### Shared fields — ZCode `setting.json` is authoritative

Rune never writes `setting.json` directly. It reads and writes the shared fields only through
the bridge's `settings.get` / `settings.update` methods, which call `ISettingService`
(`get()` / `update(patch)`). The bridge forwards `settings.changed` events so external
changes can be applied.

The shared groups are exactly:

1. `locale` + `localePreference` — Rune maps `zh-CN` / `en-US` to its UI locale. If ZCode
   holds another supported locale (for example `ja-JP`), Rune keeps displaying its own
   locale and remembers the official value; it never overwrites that locale unless the user
   explicitly toggles locale in Rune (which sends `locale` + `localePreference`).
2. `messageStreamShowReasoning` ↔ Rune `show_thinking`.
3. `zcodeInteractionBehavior` (`queue` | `guide`) ↔ Rune `followup_mode`.
4. `desktopWindowSize` (`{ width, height, maximized }`) ↔ Rune window bounds. Rune clamps
   written values to the ZCode minimums `width >= 480`, `height >= 640` and always sends all
   three keys because the object is replaced wholesale.

`settings.changed` and `settings.update` responses are applied to Rune's in-memory settings
with `pending_settle = true` so shared preference changes do not animate the timeline.

### Rune-only - `rune-ui-prefs.json`

Rune's own preferences live in:

`{ZCODE_DESKTOP_HOME_DIR || HOME || USERPROFILE}/.zcode/v2/rune-ui-prefs.json`.

Path overrides, in order:

- `ZCODE_RUNE_CONFIG_PATH` uses the exact path verbatim.
- If `ZCODE_DESKTOP_HOME_DIR` is unset and `XDG_CONFIG_HOME` is explicitly set to a
  non-default location (not `$HOME/.config`), Rune uses
  `$XDG_CONFIG_HOME/zcode-rune/settings.json` to keep headless `--scene` and test runs
  isolated.
- Otherwise the `.zcode/v2/rune-ui-prefs.json` path above is used.

When the target file is missing, Rune reads `~/.config/zcode-rune/settings.json` once as a
migration fallback; the legacy file is left untouched. Saves are atomic (same-directory
temporary file + fsync + rename) and skipped under `--scene`.

The file stores all Rune-only shell preferences (theme, UI font size, sidebar/side-pane
open state and widths, reduced motion, mode/plan defaults, demo knobs, window bounds) and
an offline last-known cache of the shared fields (`locale`, `showThinking`,
`followupMode`, window size/maximized). In live mode the bridge's `settings.get` result
overrides the cached shared fields; the cache keeps demo/no-bridge startup and first paint
usable. Unknown JSON fields are ignored.

### Auth logout cleanup

`auth.logout` calls the official OAuth `logout` / `logoutAll` service path. The bridge then
clears Rune's cached auth state, and the account-provider cleanup patch
(`providerFamilyDomain: ""`, `providerFamilyDomainUpdatedAt`, `providerFamilyDomainMigrated: true`)
is sent through `ISettingService.update` — never by editing `setting.json`.
