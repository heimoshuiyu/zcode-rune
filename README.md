> [!CAUTION]
> **PROOF OF CONCEPT (POC) ONLY — UNMAINTAINED / NO PLANS FOR FUTURE MAINTENANCE**
>
> This repository is **strictly a proof of concept** with **no plans for ongoing maintenance, bug fixes, or support**. It exists solely to demonstrate that rewriting ZCode with [Rune](https://github.com/anomalyco/rune) makes interactions much faster and can **fully replace Electron**.

# zcode-rune

> **Unofficial / Not Affiliated:** `zcode-rune` is an independent community project. It is not affiliated with, endorsed by, or sponsored by Zhipu AI / Z.AI, Anomaly, or the upstream ZCode or Rune projects. Apache-2.0 section 6 does not grant trademark rights; all product names, logos, and brand icons belong to their respective owners.

`zcode-rune` is a native Rust desktop client for ZCode local agent workflows, built on the MIT-licensed [Rune](https://github.com/anomalyco/rune) UI framework. It focuses on fast startup, low memory use, a faithful ZCode-style interface, and a thin local Node bridge that talks to a `zai-org/ZCode` checkout or a bundled standalone runtime.

## Demo

https://github.com/user-attachments/assets/2cdb7b19-abd1-403e-b350-19dbcd6bbe91

*Side-by-side comparison on Apple M1 (27.25 s, 1440p60, silent; real-time playback except the 0.2× slow-mo send-latency scene): Rune Rewrite vs Original Electron 4.2.1. Note: the recorded app UI inside the windows is in Chinese; overlay titles and metrics are in English.*

## Features

- Streaming v4 chat with incremental Markdown, thinking blocks, tool calls, permission prompts, and conversation snapshots/deltas.
- Markdown with math, Mermaid diagrams, GFM tables and footnotes, `::code-comment` cards, and syntax highlighting.
- 4-mode permission selector (including Plan mode) with YOLO confirmation and contextual guardrails.
- Context Usage ring and popover, token/usage reporting, and conversation queue controls.
- Dynamic multi-tab side pane with resizable layout and a New Tab Launcher.
- Native **read-only** PDF preview via `hayro` and native **read-only** Office preview (`.docx`, `.xlsx`, `.pptx`) via the bundled `zcode-office-engine` sidecar (no in-app Office editing or legacy `.doc`/`.xls`/`.ppt`), plus media playback, CSV/TSV table previews, and inert HTML previews (no scripts, styles, iframes, forms, images, or network fetches).
- Git pane with branches, staged/unstaged changes, commit/push controls, unified/split diffs, plus header branch and open-in-editor menus.
- Ghostty VT terminal on Linux x86_64 with a built-in `AnsiLogView` fallback on other platforms.
- 4-scope Command Center (All, Commands, Conversations, Files), global shortcuts, and a persistent settings surface with 22 sections.
- Model Provider management (OAuth, BYOK, presets, connectivity), Usage stats with heatmaps/charts, and Coding Plan quota views.
- Automations, Workflows, and Off-Peak tasks. Background scheduling is opt-in and disabled by default; enable it with `ZCODE_RUNE_ENABLE_SCHEDULER=1`.
- Plugin Marketplace, session Share dialog, messaging Bots with QR registration, and official provider/channel/plugin brand icons.

## Benchmarks

Measured 2026-12-21 on the same Apple M1 MacBook Air (`--live`, ZCode 4.2.1 vs `zcode-rune`, `1200×800`, dark, `zh-CN`, isolated environments against the same local deterministic mock LLM, binary MiB via `footprint -j`):

| Metric | ZCode (Electron) | zcode-rune (Rune) | Delta |
| --- | ---: | ---: | ---: |
| Window open (median of 3) | 0.95 s (951 ms) | 0.21 s (209 ms) | 4.6× faster |
| Fully ready (median of 3) | 3.70 s (3,695 ms) | 0.52 s (518 ms) | 7.1× faster |
| Send transition | 183 ms | ≤17 ms | 11× faster |
| First token (~1,000 tok/s stream) | 553 ms | 200 ms | 2.8× faster |
| Worst single frame (stream) | 350 ms | 9.9 ms | 35× lower |
| UI memory (idle) | 669 MB | 66 MB | 90% less |
| Total memory (idle, incl. backend) | 2,043 MB | 675 MB | 67% less |
| Idle processes (incl. backend) | 17 | 3 | 82% fewer |

*Notes: These match the `v5` side-by-side comparison video. In the single recorded cold-start take shown in the video, Electron reached ready in `4.08 s` (`7.9×` vs `0.52 s`). During the long-text streaming run (~1,000 tok/s), Rune finished in `1.95 s` with 0 frames over `16.7 ms` (`59.999 fps` CPU frame budget) vs Electron's `2.14 s` (`37.1 fps` avg, `0 fps` stall via Chromium `rAF`); CPU frame budget and Chromium `rAF` are different measurement bases.*

## Prerequisites & Build

- Rust `1.99.1` (pinned by `rust-toolchain.toml`) with Cargo.
- Node.js `>= 24` for source builds. Release packages bundle a stripped official Node.js 24 LTS runtime (`node` / `node.exe` only, without npm/npx/corepack) outside `runtime-pack.zst`, shipped with `NODE-LICENSE.txt`.
- The Rune dependency is pinned to `anomalyco/rune` git revision `521264d37095fc50112d955e08dfcfebd3f56433` in `Cargo.toml`.
- Linux build/runtime packages: `pkg-config`, Vulkan loader/headers, Wayland or X11, `xkbcommon`, GStreamer, fontconfig/freetype, and a C/C++ toolchain.
- Optional native terminal engine: `libghostty-vt` via `GHOSTTY_VT_LIB` (otherwise the build falls back to `AnsiLogView`).
- Local Office preview engine (bundled in v0.1.0 release packages): `zcode-office-engine` (`opencode-office-engine` 0.5.1.14, MIT, built on BetterOffice Apache-2.0 and Vello MIT/Apache-2.0) is resolved from `ZCODE_OFFICE_ENGINE_BIN`, next to the executable, macOS `../Resources`, Linux `../lib/zcode-rune` / `../share/zcode-rune`, Windows `%LOCALAPPDATA%`, or `~/.local/bin` (never searched on `PATH`). Source builds without the sidecar fall back to a metadata card and external-open action.

```sh
# Standard build (includes Rune tooling/headless features)
cargo build --release

# Lean release build without Rune tooling
cargo build --no-default-features --profile release-thin

# Tests
cargo test
```

## Running

```sh
# Offline demo backend (no ZCode checkout required)
./target/release/zcode-rune --demo
./target/release/zcode-rune --demo --demo-rate 120

# Live backend against a built zai-org/ZCode checkout
ZCODE_ROOT=/path/to/ZCode ./target/release/zcode-rune --live \
  --open-workspace /path/to/project --zcode-locale en-US

# Standalone embedded runtime (example for Linux x64)
ZCODE_ROOT=/path/to/ZCode node scripts/bundle-runtime.mjs
cargo build --release --features embedded-runtime
./target/release/zcode-rune --open-workspace /path/to/project
```

Runtime packs are built per target as `target/runtime-pack-<target>.zst` (`linux-x64`, `darwin-arm64`, `win32-x64`), with `target/runtime-pack.zst` as the default path read by `build.rs` (override with `ZCODE_RUNE_RUNTIME_PACK`). Each pack includes redistributed third-party license files under `licenses/`.

Key CLI options include `--demo`, `--live`, `--open-workspace <path>`, `--zcode-locale <zh-CN|en-US>`, `--demo-rate <n>`, and custom deep links using the `zcode-rune://` scheme. The background cron/off-peak scheduler is opt-in via `ZCODE_RUNE_ENABLE_SCHEDULER=1`. Helper scripts in `scripts/` cover demo/live launchers, headless snapshots, E2E smoke checks, and streaming benchmarks; design and protocol notes are in `docs/`.

## Release v0.1.0

Release packages are **unsigned** and target three platforms:

| OS | Architectures | Package formats |
| --- | --- | --- |
| Linux | x86_64 | `.tar.gz`, `.deb`, `.AppImage` (built on Ubuntu 22.04 / Debian 12, glibc 2.35–2.36 baseline) |
| macOS | arm64 | `.dmg` containing `ZCode Rune.app` |
| Windows | x86_64 | portable `.zip` + per-user NSIS `setup.exe` |

- **Unsigned v0.1.0:** packages carry no Apple Developer ID/notarization or Windows Authenticode signature. Verify `SHA256SUMS` from the release, then on macOS right-click `ZCode Rune.app` → **Open** or run `xattr -dr com.apple.quarantine "/Applications/ZCode Rune.app"`; on Windows SmartScreen choose **More info** → **Run anyway**.
- **Linux runtime:** install `libxkbcommon0`, `libwayland-client0`, `libxkbcommon-x11-0` (X11), `libvulkan1` / `mesa-vulkan-drivers`, GStreamer runtime libraries, `libfontconfig1`, and `libglib2.0-0` (Debian/Ubuntu names) for the desktop UI, media, and font handling. A desktop session (Wayland or X11) is recommended. If no Vulkan driver is available, the CPU-first fallback may be used.
- **Bundled Office preview sidecar (read-only):** `zcode-office-engine` 0.5.1.14 is bundled in all three v0.1.0 release packages for out-of-box **read-only** `.docx` / `.xlsx` / `.pptx` preview (pages, multi-sheet switching, zoom, pan). Linux users need `libvulkan1` / `mesa-vulkan-drivers` (for rendering, including Lavapipe CPU fallback) and a system CJK font such as `fonts-noto-cjk` for Chinese text. In-app Office editing, legacy `.doc`/`.xls`/`.ppt`, and web-based `plugin-ui` plugins (`wordcraft`, `gridcraft`, `pdfcraft`, `typst-workbench`, `zotero`) are **not** supported because no Chromium/CEF browser is embedded.
- **Not included:** Linux arm64 and macOS Intel (x86_64) packages (no further builds are planned).
- **Bundled Node.js 24 LTS:** a stripped official Node.js 24 LTS runtime (`node` / `node.exe`) is placed beside the executable or in the app bundle resources, outside `runtime-pack.zst`. Its official license ships as `NODE-LICENSE.txt`; static project-side license texts live in `packaging/licenses/`, and redistributed runtime-pack notices live under the embedded pack's `licenses/` directory.
- **Third-party notices:** see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and [NOTICE](NOTICE).

## Known Limitations & Intentional Boundaries

- No embedded Chromium/CEF browser and no Design Mode.
- No `plugin-ui` / `gen-ui` sandbox.
- No voice input.
- No mobile remote relay.
- No SSH / WSL / Source Server wizard.
- No system tray, OS notifications, or auto-updater.
- `--live` requires a built `zai-org/ZCode` checkout or an embedded `runtime-pack.zst`.
- v0.1.0 packages support Linux x86_64 (glibc ≥ 2.35), macOS arm64 (macOS 13.5+), and Windows x86_64; Linux arm64 and macOS Intel are not included. Runtime packs are produced for `linux-x64`, `darwin-arm64`, and `win32-x64`.
- Office previews (`.docx`/`.xlsx`/`.pptx`) are **read-only** via the bundled `zcode-office-engine` sidecar (no online/in-app editing, no legacy `.doc`/`.xls`/`.ppt`, no PPTX element-reference navigation).
- Ghostty VT terminal integration currently supports Linux x86_64 only (`AnsiLogView` fallback elsewhere).
- Dynamic workflow view is a read-only node list.
- Localization covers 2 of 10 ZCode locales (Simplified Chinese and English).

## License & Acknowledgments

- Project code is licensed under **MIT**; see [LICENSE](LICENSE), [NOTICE](NOTICE), [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md), and [assets/SOURCES.md](assets/SOURCES.md).
- ZCode is Apache-2.0 (Z.AI Co., Ltd / `zai-org/ZCode`). Theme tokens, localization strings, documentation excerpts, and optional bundled runtime components derive from ZCode and retain its Apache-2.0 notices; see `assets/ZCODE-LICENSE-Apache-2.0.txt` and `assets/ZCODE-NOTICE.md`.
- Rune is MIT-licensed (`anomalyco/rune`, pinned Cargo git dependency at `521264d37095fc50112d955e08dfcfebd3f56433`). Terminal VT code and documentation include notices from OpenCode (MIT) and Ghostty VT (MIT, Copyright (c) 2024 Mitchell Hashimoto and Ghostty contributors).
- Release packages bundle the official stripped Node.js 24 LTS runtime (MIT, Copyright Node.js contributors) with `NODE-LICENSE.txt`. Static license texts are collected under `packaging/licenses/`, including Rune's MIT license and third-party notices, Inter/IBM Plex Mono/KaTeX font licenses, and ZCode's Apache-2.0 license/notice.
- Icons include Lucide (ISC) and Feather-derived (MIT) glyphs; provider, channel, and plugin brand icons are trademarks of their respective owners, documented in `assets/SOURCES.md`, and used for identification only without endorsement.
- This repository is an **unmaintained proof of concept**; there are no plans to maintain issues, feature requests, or pull requests. See [SECURITY.md](SECURITY.md) for safety notes before running it against your own `~/.zcode` directory.
