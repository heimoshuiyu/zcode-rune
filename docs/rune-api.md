# Rune API cheatsheet (verified against /workspace/rune @ 5c175346)

Commit: `5c175346deb53a1a0f1fe0dd92f0e0e587f9b6a6`. Every signature below was copied from this checkout; paths are relative to `/workspace/rune`. Several names in the task brief (`.bg`, `.rounded`, `.overflow_scroll`, `.on_click`, `.select()`) do **not** exist in Rune; the real methods are listed below.

## 1. Cargo.toml / toolchain

Rune workspace uses edition 2024 and `rust-toolchain.toml` pins `channel = "1.99.1"` (`rust-toolchain.toml:1-4`). Host has rustup toolchains `1.99.1`, `1.97.0`, `1.95`, `stable` (`rustc 1.100.0` when not pinned); put a `rust-toolchain.toml` with `channel = "1.99.1"` in `zcode-rune` or run with `RUSTUP_TOOLCHAIN=1.99.1`.

For `/workspace/zcode-rune/Cargo.toml` (paths `../rune/crates/...` resolve to `/workspace/rune`):

```toml
[package]
name = "zcode-rune"
version = "0.1.0"
edition = "2024"

[dependencies]
# Recommended desktop app dependency: default features already include desktop-shell,
# devtools, headless, animated, cpu-boot, text-full, text-edit, virtual-list, embedded-fonts,
# x11/wayland, etc. — see crates/rune/Cargo.toml:9-13.
rune = { path = "../rune/crates/rune", features = ["tooling", "keys-overlay", "native-file-dialog"] }
# markdown/mermaid/math are opt-in on rune-kit; syntax + studio (CodeEditor/CodeView) are default.
rune-kit = { path = "../rune/crates/rune-kit", features = ["markdown", "mermaid", "math"] }
# Optional: direct use of token types (Kit/Palette/Radius/Type).
rune-kit-core = { path = "../rune/crates/rune-kit-core" }
```

Feature facts (all from source):
- `crates/rune/Cargo.toml:9-13`: `default = [a11y-tree, accessibility, animated, bmp, cpu-boot, dbus, desktop-shell, devtools, embedded-fonts, full-runtime, gif, headless, hunspell, icc, ico, icons, jpeg, json, jspi, layer-effects, macos-media, macos-standard-menus, media, metal-backend, ..., partial-damage, png, retained-paint, spellcheck, svg, svg-raster, text-edit, text-full, text-selection, uber-shaders, virtual-list, ..., web-browser, webp, ..., x11, ...]`.
- `rune/Cargo.toml`: `text-full` -> `rune-text/text-full` + runtime/host forwarding; `text-edit` optional; `desktop-shell` peripheral OS shell/platform backends; `animated` = animated image decoding (not UI motion); `virtual-list` optional; `devtools` includes headless+json; `tooling = ["devtools", "headless", ...]` enables release-build agent CLI flags; `keys-overlay` = `--keys`/`--pointer` overlay. Debug builds with `devtools` already parse tooling flags (`crates/rune-host/src/app/flags.rs:9-14`); release needs `tooling` or `hot`.
- `crates/rune-kit/Cargo.toml:12-36`: `default = ["syntax", "studio"]`; `syntax = ["rune-kit-core/syntax"]`; `markdown = ["rune-kit-core/markdown"]`; `mermaid = ["markdown", "rune-kit-core/mermaid"]`; `math = ["markdown", "rune-kit-core/math"]`; `code-editor = ["rune-kit-core/code-editor"]` is part of `studio`. `Markdown` requires `markdown`; `CodeView/CodeEditor` require `code-editor` (or default `studio`); `DiffView` is in unconditional `diff` module (`rune-kit-core/src/lib.rs:27`). `math` pulls `wasmi`, `rune-deflate`, `rune-font`, `rune-svg` (`rune-kit-core/Cargo.toml:88-100`).
- `rune-theme-opencode` (`../rune/themes/opencode`) is optional; ZCode has its own palette (§4).
- `rune-kit-core` depends on `rune` with `features = ["full-runtime","icons","text-full","virtual-list"]` (`crates/rune-kit-core/Cargo.toml:23-38`), so those unify in the graph anyway.
- Minimal explicit alternative for `rune-kit`: `default-features = false, features = ["syntax", "markdown", "mermaid", "math", "code-editor"]` (syntax needed for built-in code fences; drop mermaid/math if not needed).

## 2. Entry, main loop, windows, titlebar, exit

- `pub struct AppSpec<S: 'static>` (`crates/rune-host/src/app/spec.rs:7-49`) fields: `title: &'static str`, `size: (f32,f32)`, `min_size: Option<(f32,f32)>`, `init: fn() -> S`, `view: fn(&S, &mut Cx<S>) -> El`, `scenes: &'static [(&'static str, fn(&mut S))]`, `fonts: &'static [&'static [u8]]`, `families: (&'static str,&'static str)`, `setup: Option<fn(&mut S, Waker)>`, `poll: Option<fn(&mut S, f64, &mut Tx) -> bool>`, `on_key: Option<fn(&mut S, &KeyEvent, &mut Tx) -> bool>`.
- `AppSpec::new(title, size, init, view) -> Self` (`spec.rs:54-74`); `without_init(title,size,view)` (`83-89`); `with_init(self, impl FnOnce()->S + 'static) -> App<S>` (`96`); `with_state(self, S) -> App<S>` (`105`).
- `pub fn run<S: 'static>(spec: AppSpec<S>)` -> `App::new(spec).run()` (`crates/rune-host/src/app/start.rs:20-22`); `App::new` (`crates/rune-host/src/app.rs:324`); `App::run(self)` (`crates/rune-host/src/app/run.rs:286-305`, exits 1 on startup/display error, 2 on failed headless tooling); `App::try_run(self) -> Result<(), String>` (`331`). `App::handle(&self) -> AppHandle<S>` (`app.rs:693-698`).
- `App::init(self, impl FnOnce()->S+'static) -> Self` captures pre-built handles into state (`run.rs:156-159`); `with_state` (`216`); `keep_running` (`251`); `args` (`223`); `windowless` (`229`).
- `AppSpec::on_key` is a field (no `App::on_key` builder on native). App-wide capture hook: `App::on_key_capture(fn(&mut S, &KeyEvent, &mut Tx)->bool)` (`crates/rune-host/src/app/options.rs:135-160`); element-level `El::on_key(impl Fn(&mut S,&KeyEvent,&mut Tx)->bool)` (`crates/rune-el/src/el/focus.rs:232-241`). IME hook `App::on_ime(fn(&mut S,&Ime,&mut Tx)->bool)` (`hooks.rs:125-138`).
- Layout options: `App::window_options(WindowOptions)` (`crates/rune-host/src/app/options/window_policy.rs:224-239`). `WindowOptions` fields `transparent, borderless, click_through, always_on_top, visible, position: Option<(i32,i32)>, physical_size: Option<(u32,u32)>, min_size: Option<(f32,f32)>, max_size: Option<(f32,f32)>, resizable` (`crates/rune-host/src/window/spec/options.rs:23-68`); builder setters `84-85`; `WindowOptions::default()` resizable=true, min None => 420x400 (`73-81`, `DEFAULT_MIN_SIZE` `8`). `WindowSpec::new(key, AppSpec)` (`window/spec.rs:85`), `SharedWindowSpec::new(key, title, size, view)` (`window/spec/shared.rs:165`); multi-window example `examples/electron-port/src/main.rs:88-147` (`App::shared_window`, `.init(...).on_window(...).on_ready(...).run()`). Full app building example `examples/kit-gallery/src/lib.rs:399-426`.
- Custom titlebar: `App::titlebar(Titlebar)` (`window_policy.rs:131-135`). `Titlebar::new(height: f32)` (`crates/rune-el/src/window/titlebar.rs:43`), `.traffic_lights(x,y)` (`50`), `.controls(bool)` (`64`), `.own_frame(bool)` (`93`), `CAPTION_BUTTON_WIDTH = 46.0` (`41`). Draggable band: `El::window_drag(self)` (`crates/rune-el/src/el/layout/pointer.rs:44`) / `window_drag_only` (`52`) / `no_window_drag` (`62`); borderless resize edges `El::window_resize(self, ResizeEdge)` (`86`; variants `crates/rune-el/src/window/resize.rs:18-30`). Insets in view: `cx.titlebar_inset() -> f32` (`runtime/cx/window.rs:294`), `cx.chrome_insets() -> ChromeInsets { leading, trailing, height, top }` (`304`; struct `titlebar.rs:153-174`), `cx.full_screen_top_inset()` (`316`). Runtime overrides `cx.set_titlebar(Titlebar)` (`704`), `cx.titlebar_height(f32)` (`694`). `RUNE_LINUX_FRAME=0|1` overrides Linux native frame (`titlebar.rs:24-25`).
- Exit/lifecycle hooks on `App`: `on_close_request(fn(&mut S,&mut Tx)->CloseResponse)` (`hooks.rs:210-245`; `CloseResponse::{Close, Defer}` `crates/rune-el/src/runtime_pods.rs:91-98`), `on_close(fn(&mut S,&mut Tx))` (`hooks.rs:250-254`), `on_quit(fn(&mut S,&mut Tx))` (`255-275`), `on_quit_request(fn(&mut S,&mut Tx)->QuitResponse)` (`crates/rune-host/src/app/quit_request.rs:99`), `on_quit_request_with_reason(fn(&mut S,QuitReason,&mut Tx)->QuitResponse)` (`125`), `on_window(impl FnMut(&WindowHandle)+'static)` (`hooks.rs:622`), `on_ready(impl FnMut(&WindowHandle)+'static)` (`663`). In-handler: `tx.quit()` (`crates/rune-el/src/el/tx/quit.rs:22`), `tx.close_window()` (`tx/window.rs:76`), `tx.minimize()` (`95`), `tx.toggle_maximized()` (`103`), `tx.set_title(impl Into<String>)` (`152`), `tx.resize_window((f32,f32))` (`530`); from any thread `AppHandle::quit()` (`handle.rs:102`), `close()` (`84`), `focus()` (`60`), `hide()` (`55`), `open()` (`46`).

## 3. Background threads / async / timers / wake

Core primitive: `pub type Waker = std::sync::Arc<dyn Fn() + Send + Sync>;` (`crates/rune-core/src/lib.rs:146`), re-exported `rune::Waker` (`crates/rune/src/lib.rs:27,931`). `AppSpec::setup` receives the UI wake callback once at startup; `AppSpec::poll(s, now_secs, tx) -> bool` runs at frame start and whenever waker fires, returning `true` iff view-visible state changed (`spec.rs:31-44`).

**Pattern A — bridge stdout reader thread → poll (recommended for Node NDJSON):**

```rust
use std::{sync::mpsc::{self, Receiver, Sender}, thread};
use rune::{AppSpec, Cx, El, Tx, Waker, col, text};

enum BridgeEvent { Stdout(String), Exited(i32) }
struct State {
    tx: Option<Sender<BridgeEvent>>,
    rx: Receiver<BridgeEvent>,
    lines: Vec<String>,
    status: String,
}
fn init() -> State {
    let (tx, rx) = mpsc::channel();
    State { tx: Some(tx), rx, lines: Vec::new(), status: "connecting".into() }
}
fn setup(s: &mut State, waker: Waker) {
    let tx = s.tx.take().unwrap();
    thread::Builder::new().name("node-bridge".into()).spawn(move || {
        // spawn Node with stdout piped; for line in BufReader::new(stdout).lines() {
        //     if tx.send(BridgeEvent::Stdout(line.unwrap())).is_ok() { waker(); }
        // }
        let _ = (tx, waker);
    }).unwrap();
}
fn poll(s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(ev) = s.rx.try_recv() {
        match ev {
            BridgeEvent::Stdout(line) => { s.lines.push(line); changed = true; }
            BridgeEvent::Exited(code) => { s.status = format!("exited {code}"); changed = true; }
        }
    }
    changed // false skips view rebuild/redraw
}
fn view(s: &State, _: &mut Cx<State>) -> El {
    col().child(text(s.status.clone())).children(s.lines.iter().cloned().map(text))
}
fn main() {
    rune::run(AppSpec::<State> {
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new("ZCode", (1280.0, 800.0), init, view)
    });
}
```
The thread calls `waker()` after pushing to channel; `poll` drains everything queued and returns true once per frame. Never touch `S` from the worker.

**Pattern B — AppHandle from any thread:** `let handle = app.handle();` `handle.update(|s: &mut S, tx: &mut Tx| { ... })` runs on UI thread in call order, wakes and draws (`crates/rune-host/src/app/handle.rs:239-243`); `handle.update_if(|s,tx| -> bool)` skips redraw when false (`245-253`); `handle.wake()` only wakes `poll` (`35-39`). Capture handle in `App::init(move || State { ... })` (`examples/electron-port/src/main.rs:131-147`); `AppHandle<S>: Clone`.

**Off-thread helpers (`rune::task` is re-exported at `crates/rune/src/lib.rs:796-804`; source `crates/rune-core/src/task.rs`):** `task::spawn(name: impl Into<Cow<str>>, work: impl FnOnce()+Send+'static) -> std::io::Result<()>` (`crates/rune-core/src/task.rs:166-180`); `spawn_after(name, delay: Duration, work)` (`204-219`); `serve(name: impl Into<String>, rx: Receiver<T>, each: impl FnMut(T)->ControlFlow<()>+Send+'static)` (`224-279`); `sleep(Duration)` (`283`). `rune::Latest<T: Send + 'static>` (re-export `crates/rune/src/lib.rs:592`; type `latest.rs:106-111`): `Latest::default()`, `Latest::new(Waker)` (`446`), `.debounce(Duration)` (`492`), `.set_waker(Waker)` (`502`), `.request(input, |input| work)` (`510`), `.request_if_changed(&key, |k| work)` (`547`), `.take() -> Option<T>` (`659`), `.cancel()` (`701`). Working example `latest.rs:37-105`.

**Timers/wakes:** `Tx::wake_after(&mut self, Duration)` wakes `poll` after duration; `Duration::ZERO` requests next-frame animation ticking (`crates/rune-el/src/el/tx.rs:344-360`); `Tx::wake_at(&mut self, due_secs_on_tx_clock)` (`510-522`); `Tx::wake_at_key(key: WakeKey, due)` coalesces/replaces a keyed deadline (`tx/wake.rs:89-100`); `wake_after_key` (`109-113`); `wake_at_wall_time` (`121`); `wake_at_unix(epoch_ms)` (`138`); `cancel_wake(key)` (`159`); `WakeKey::new(u64)` (`20`) / `.raw()` (`26`). `tx.request_poll()` requests another poll round in same frame / schedules next turn (`tx.rs:362-391`). `tx.clock() -> f64` logical clock (`452`), `tx.t() -> f64` scaled animation time (`480`), `tx.scale() -> f32` (`498`).

## 4. Theme: Kit / Palette / KitTheme / provide (ZCode tokens)

Mechanism (`crates/rune-kit-core/src/tokens/theme.rs`): `KitTheme::new(|&KitEnv| -> Kit + 'static)` (`147-163`) or `KitTheme::fixed(Kit)` (`166-169`); trait `KitCx` on `rune::Cx<S>`: `cx.kit() -> Rc<Kit>` returns innermost theme for current `KitEnv`, `cx.with_kit(&theme, |cx| ...)` provides it for a subtree (`286-307`). `KitTheme` clones share cache/identity; construct once in app state. `KitEnv` (`22-39`) carries `dark, srgb_blend, increased_contrast, accent, text_scale, hour_cycle, touch_controls`; `KitEnv::of(cx)` (`57-67`).

Kit schema top fields (`crates/rune-kit-core/src/tokens/kit.rs:516-560`): `dark: bool`, `c: Palette` (`25-111`: `page, bg_base, bg_deep, layer_01..04, text_base, text_muted, text_faint, border_muted, border_base, border_strong, border_focus, hover, pressed, success/warning/danger/info: StateColors { bg, fg, border, icon }, scrim, white, black, knob, knob_on, ...`), `elevation: Elevation`, `glyph: Glyphs`, `ty: Type` (`175-196`: `ui, ui_medium, ui_compact, small, small_medium, body, body_medium, text_small, text_small_medium, text_xsmall, text_xsmall_medium, mono` all `TextStyle`), `radius: Radius { xs, sm, md, lg, xl }` (`209-215`), `motion: Motion`, `metrics: Metrics`, `roles: TextRoles`, `invalid_text`, etc. Bases: `Kit::neutral(dark)` (`tokens/neutral.rs:17`), `Kit::from_palette(PaletteSeed { bg, fg, accent })` (`tokens/palette.rs:11-15,97`), `from_palette_focus` (`111`); helpers `with_text_scale(&self, f32) -> Kit` (`tokens/text_scale.rs:97`), `with_fill_fields(&self, bool) -> Kit` (`tokens/kit/helpers.rs:74`), `increased_contrast(&self) -> Kit` (`tokens/contrast.rs:72`).

ZCode token source (`/workspace/ZCode/packages/ui/src/styles.css`):
- Zai Light lines 638-802: `background #f8f8f8` (642), `border rgba(13,13,13,.1)` (657), `hover rgba(13,13,13,.05)` (659), `panel/header #ffffff` (661-662), `sidebar #f0f0f0` (663), `surface rgba(13,13,13,.03)` (664), `card #ffffff` (667), `popover #ffffff` (670), `input #ffffff` (674), `primary #000000` (724), `foreground neutral-900` (736), `foreground-subtle 70%` (737), `foreground-subtlest 40%` (739), `success #1e8a3e` (742), `warning #e07b00` (748), `destructive #e03131` (746), `brand #000000` (645), `accent #ebf4ff` (654).
- Zai Dark lines 804-968: `background #161616` (807), `border rgba(255,255,255,.1)` (822), `hover rgba(255,255,255,.05)` (824), `panel/header #202020` (826-827), `sidebar #161616` (828), `surface rgba(255,255,255,.05)` (829), `card #2b2b2b` (832), `popover #2b2b2b` (835), `input #2b2b2b` (839), `primary #ffffff` (889), `primary-foreground #000000` (890), `foreground neutral-100` (901), `foreground-subtle 60% neutral-300` (902), `foreground-subtlest 30% neutral-300` (904), `success #46bf72` (907), `warning #ff8a30` (914), `destructive #ff5c5c` (911), `brand #ffffff` (810), `accent #001d3d` (819).
- Typography (`styles.css:94,263-275`): base `--ui-font-size: 14px`; `--text-ui-xl +4px = 18`, `lg +2 = 16`, `base 14`, `caption -1 = 13`, `sm -2 = 12`, `xs -4 = 10`; settings title `+10 = 24`, `lg +16 = 30`. CJK mono fallback stack includes `"Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC"` (`styles.css:259-261`).
- Radius tokens (`packages/ui/src/plugin-ui/domain/pluginUiStyleVariables.ts:84-88`): `xs=2, sm=4, md=6, lg=8, xl=12` px (2xl 16 used in dialog `components/ui/dialog.tsx:73`). Buttons/inputs default `rounded-md` (6) (`components/ui/button.tsx:10`, `components/ui/input.tsx:12`).

Exact whole-tree injection:

```rust
use rune::{Color, TextStyle};
use rune_kit::{Kit, KitCx, KitTheme, Radius, Type};

fn zc_hex(s: &str) -> Color { rune::color::hex(s).unwrap() }
fn zcode_kit(dark: bool) -> Kit {
    let mut k = Kit::neutral(dark);
    if dark {
        k.c.page = zc_hex("#161616");
        k.c.bg_base = zc_hex("#202020");
        k.c.bg_deep = zc_hex("#161616");
        k.c.layer_01 = zc_hex("#2b2b2b");
        k.c.layer_02 = zc_hex("#202020");
        k.c.layer_03 = zc_hex("#363636");
        k.c.text_base = zc_hex("#f5f5f5");
        k.c.text_muted = zc_hex("#d4d4d4").alpha(0.6);
        k.c.text_faint = zc_hex("#d4d4d4").alpha(0.3);
        k.c.border_base = Color::WHITE.alpha(0.10);
        k.c.border_strong = Color::WHITE.alpha(0.15);
        k.c.border_focus = zc_hex("#ffffff");
        k.c.hover = Color::WHITE.alpha(0.05);
        k.c.pressed = Color::WHITE.alpha(0.10);
        k.c.scrim = Color::BLACK.alpha(0.5);
        k.c.success.fg = zc_hex("#46bf72");
        k.c.warning.fg = zc_hex("#ff8a30");
        k.c.danger.fg = zc_hex("#ff5c5c");
        k.c.bg_accent = zc_hex("#001d3d");
        k.c.text_inverse = zc_hex("#000000");
    } else {
        k.c.page = zc_hex("#f8f8f8");
        k.c.bg_base = zc_hex("#ffffff");
        k.c.bg_deep = zc_hex("#f8f8f8");
        k.c.layer_01 = zc_hex("#ffffff");
        k.c.layer_02 = zc_hex("#f0f0f0");
        k.c.layer_03 = zc_hex("#e6e6e6");
        k.c.text_base = zc_hex("#171717");
        k.c.text_muted = zc_hex("#171717").alpha(0.7);
        k.c.text_faint = zc_hex("#171717").alpha(0.4);
        k.c.border_base = zc_hex("#0d0d0d").alpha(0.10);
        k.c.border_strong = zc_hex("#0d0d0d").alpha(0.15);
        k.c.border_focus = zc_hex("#000000");
        k.c.hover = zc_hex("#0d0d0d").alpha(0.05);
        k.c.pressed = zc_hex("#0d0d0d").alpha(0.10);
        k.c.success.fg = zc_hex("#1e8a3e");
        k.c.warning.fg = zc_hex("#e07b00");
        k.c.danger.fg = zc_hex("#e03131");
        k.c.bg_accent = zc_hex("#ebf4ff");
        k.c.text_inverse = zc_hex("#ffffff");
    }
    k.radius = Radius { xs: 2.0, sm: 4.0, md: 6.0, lg: 8.0, xl: 12.0 };
    let ui = TextStyle::new(14.0, 400.0).lh(20.0);
    k.ty = Type {
        ui,
        ui_medium: TextStyle { weight: 500.0, ..ui },
        ui_compact: ui.lh(18.0),
        small: TextStyle::new(12.0, 400.0).lh(16.0),
        small_medium: TextStyle::new(12.0, 500.0).lh(16.0),
        body: TextStyle::new(16.0, 400.0).lh(24.0),
        body_medium: TextStyle::new(16.0, 500.0).lh(24.0),
        text_small: TextStyle::new(13.0, 400.0).lh(18.0),
        text_small_medium: TextStyle::new(13.0, 500.0).lh(18.0),
        text_xsmall: TextStyle::new(12.0, 400.0).lh(16.0),
        text_xsmall_medium: TextStyle::new(12.0, 500.0).lh(16.0),
        mono: TextStyle::new(13.0, 400.0).mono().lh(20.0),
    };
    k
}

struct State { kit_theme: KitTheme }
fn init() -> State { State { kit_theme: KitTheme::new(|env| zcode_kit(env.dark)) } }

fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.with_kit(&s.kit_theme, |cx| {
        let k = cx.kit(); // Rc<Kit>; components take &k
        let btn = rune_kit::Button::new("发送").build(&k);
        rune::col().w_full().h_full().fill(k.c.page).child(btn)
    })
}
```
Fields of `Palette`/`Type` are public. Simpler option: skip `KitTheme` and compute `let k = zcode_kit(cx.system_dark());` in `view`, passing `&k` to every component. `KitCx` is re-exported from `rune_kit` (`rune-kit-core/src/lib.rs:434,436`). Reference theme builder: `themes/opencode/src/lib.rs:152-200`.

## 5. Core Element API (El) and kit components

Rune layout defaults: every El is flex row; `col()` column; `flex-shrink: 0`; text single-line unless `.wrap()`; borders take 0 layout space unless `.border_layout()`; grown scroll viewports need bounded ancestors + `.min_h(0.0)` (`crates/rune/README.md` layout rules).

### Builders / layout / paint (`crates/rune-el/src/el`)

- Constructors: `row()`, `col()`, `el()` (`el.rs:446-459`), `spacer()` (`463-465`), `text(impl IntoTextStr)` (`60`), `rich(content, Vec<Span>)` (`486`), `icon(impl IntoIconSource, size: f32)` (`504`), `hairline(Color)` (`470`), `rule(width, Color)` (`480`), `canvas(Shape)` (`527`), `canvas_with` (`533`). `row_reverse()`/`col_reverse()` (`layout/spacing.rs:165,177`). `El::key(impl IntoMemoKey) -> Self` (`el.rs:684`), `set_key` (`691`), `child(El)` (`704`), `push_child` (`710`), `children(impl IntoIterator<Item=El>)` (`717`).
- Macro `el_setter_pairs!` generates `pub fn name(mut self, args) -> Self` plus `set_name(&mut self, args) -> &mut Self` (`layout.rs:12-65`); `el_cold_setters!` (`layout.rs:67+`) same pattern for setter-only helpers.
- Size: `w(f32)` (`layout.rs:261`), `h(f32)` (`262`), `size(w,h)` (`263`), `w_full()` (`270`), `w_frac(f32)` (`272`), `w_fit()` (`285`), `h_full()` (`294`), `h_frac(f32)` (`303`), `h_fit()` (`323`), `aspect_ratio(f32)` (`268`), `aspect_fit(f32)` (`381`); `min_w(f32)`/`max_w(f32)` (`layout/spacing.rs:102,117`), `min_w_frac`/`max_w_frac`/`max_w_full` (`115-121`), `min_h(f32)`/`max_h(f32)` (`137-150`), `min_h_frac`/`max_h_frac`/`max_h_full`; `hidden(bool)` (`layout.rs:351`); `shrink()`/`shrink_by(f32)` (`layout/place.rs:156,187`); `grow(f32)` (`layout/spacing.rs:21`); `flex_basis(f32)`/`flex_basis_frac(f32)` (`91-99`); `absolute(left, top)` (`layout/place.rs:388`), `absolute_frac(left, top)` (`401`).
- Padding/margin/gap: `padding(f32)` (`spacing.rs:22`), `px(f32)` (`23`), `py(f32)` (`24`), `pt/pb/pl/pr` (`25-28,131`), `ml/mr/mt/mb/mx/my` (`29-30,125-130`), `gap(f32)` (`32`), `gaps(row, column)` (`116`).
- Alignment: `items_center()`/`center_y()` (cross-axis), `center()` (both), `justify_center()/justify_start/justify_end/justify_between/justify_around/justify_evenly`, `items_start/items_end/items_stretch/items_baseline`, `self_start/self_center/self_end/self_stretch/self_baseline/self_auto` (`layout/spacing.rs:33-88,153-157`). `El::align(Align)` only aligns text inside text/rich/text_input nodes (`text.rs:156`); `align_y(Align)` vertical text alignment (`181`). No generic `.justify(...)`.
- Paint: fill method is `.fill(Color)` (`visuals/paint.rs:8`), NOT `.bg`. `radius(r: f32)` (`9`), `border(width: f32, c: Color)` (`18`), `border_sides([top,right,bottom,left], c)` (`340+`), `border_layout()` (`62`), `corners([f32;4])` (`56`), `continuous_corners()` (`54`), `opacity(f32)` (`25`), `clip_soft(fade: f32)` (`27`; hard clip = `clip_soft(0.0)`), `clip_rounded(f32)` (`506`), `clip_corners([f32;4])` (`518`), `clip_x()`/`clip_y()` (`303,321`), `clip_fade(left,top,right,bottom)` (`328`), `shadow(y, blur, color)` (`115`), `box_shadow(Shadow)` (`124`), `gradient(top,bottom)` (`147`), `linear_gradient`/`radial_gradient` (`170,155`), `outline/w/focus_ring` (see `tokens/kit/helpers.rs:607`), `paint_order(i16)` (`motion.rs:369`), `raise()` (`366`), `motion(Spring)`/`token_motion(Spring)` (`motion.rs:340,343`), `offset(x,y)`/`offset_motion(impl Into<Anim>)` (`352,355`), `portal(target: impl Into<OverlayTarget>, content: El)` (`portal/mod.rs:451`).
- Scroll: real API `scroll(ScrollSpec)` (vertical) (`el/scroll.rs:26-40`), `scroll_x()` (`60-65`), `scroll_xy()` (`73-79`); no `.overflow_scroll()`. `ScrollSpec { stick_bottom: bool }` (`scroll.rs:485-492`), `ScrollSpec::default()`, `ScrollSpec::stick_bottom()` (`503`); `scroll_resize_proportion(bool)` (`110`). `on_scroll_offset(f: impl Fn(ScrollPos) + 'static) -> Self` (`layout_watch.rs:733`; `ScrollPos { offset:[f32;2], max, viewport, drawn, direction, source }` `57-65`); `on_at_bottom(|s: &mut S, bool|)` (`scroll.rs:256`); `on_scroll_tail_gap(margin, |s, far|)` (`380`). No `El::on_scroll`; use `on_scroll_offset` or `on_at_bottom`/`on_scroll_tail_gap`. Programmatic: `tx.scroll_into_view(key)` (`tx/scroll.rs:182`), `tx.scroll_to_bottom(key)` (`246`), `tx.scroll_to(key, x, y)` (`299`).
- Text: `El::font(TextStyle)` (`el/text.rs:125`), `color(Color)` (`137`), `align(Align)` (`156`), `align_y(Align)` (`181`). No `.weight()`/`.size()` on text — `size` is box size; set typography via `TextStyle::new(size, weight).lh(..).tracking(..).mono().family(Family::Named(..))` (`crates/rune-core/src/tok.rs:92-192`). `wrap()` (`text/wrap.rs:32`), `wrap_anywhere()` (`170`), `nowrap()` (`78`), `truncate()` (`88`), `truncate_middle()`/`truncate_head()` (`124,127`), `max_lines(usize)` (`345`), `text_indent(f32)` (`text.rs:204`), `hanging_indent(f32)` (`246`), `line_height_mode` (`324`). Selection: `selectable(bool)` (`text/selection.rs:22`), `selection_group(bool)` (`69`), `selection_color(Color)` (`337`), `selection_style(SelectionStyle)` (`331`), `caret_browsing(bool)` (`98`). No `.select()`.
- Events: `on_press<M>(impl IntoPressHandler<M>)` accepts `|s: &mut S| ...`, `|s: &mut S, tx: &mut Tx| ...`, function items or `TxHandler`; promotes group role to button (`handlers/press_drag.rs:13-38`); no `on_click` — use `on_press` (`on_background_press` `78` for non-controls). `on_double_press` (`94`), `on_middle_press` (`110`), `on_long_press` (`handlers/long_press.rs:23`). Hover: `on_hover(|s: &mut S|)` (`layout/pointer.rs:239`), `on_hover_change(|s, bool, tx|)` (`252`), `hover_delays(enter, leave)` (`294`). Key: `El::on_key(|s, &KeyEvent, &mut Tx| -> bool)` (`focus.rs:232-241`), `on_key_any` (`263`), `on_key_preview` (`289`), `chain_on_key` (`696`), `focusable(bool)` (`745`). Pointer: `on_pointer_move`/`on_pointer_move_any` (`layout/pointer.rs:190,223`), `cursor(Cursor)` (`10`), `window_drag` (`44`), `window_resize(ResizeEdge)` (`86`), `ime_cursor()` (`97`), `hit()`/`disabled(bool)`/`role(&'static str)`/`label(impl Into<String>)`/`checked(bool)` (used `examples/hello/src/main.rs:22-28`; `controls/text_input/mod.rs:105-115`).

### Animation: growth stacks, streaming vs fold_glide
- `GrowthSpec { spring: Spring, edge: StreamEdge }` (`crates/rune-el/src/el.rs:189-202`; default spring `GROWTH = Spring::new(0.32, 0.0)`, `crates/rune-core/src/growth.rs:46-47`; default edge `growth::edge::FEATHER`). Apply to scrollable column `.growth(GrowthSpec::default())` (`el/growth.rs:16-20`). `StreamEdge` fields `name, mask_max, floor, shrink, catch_up, duration, clip, overflow, word_fade, line_lag, trail, accel` (`growth.rs:13-41`). `El::streaming(on: bool)` (`el/growth.rs:41-46`), `.adaptive_stream(clearance: f32)` (`52-55`), `.arrives_whole()` (`59-62`), `.fold_glide(spring: Spring)` (`73-77`), `.fold_feather(pt: f32)` (`82-88`). **Constraint:** `streaming(true)` overrides/disables `fold_glide`: `GrowTrack::set_kind` does `let glide = glide.filter(|_| !streaming);` (`crates/rune-core/src/growth.rs:563-586`, line 576). Never bare-switch a newly mounted/just-opened disclosure row from `fold_glide` to `streaming(true)`; use `.fold_glide(Spring::new(0.20, 0.0))` opening, switch after settled, and keep streaming text rows on `.streaming(true)` (+ optional `.adaptive_stream(0.0)`), per `baseline-notes` §2. `on_growth_settled` only fires at final rest (can starve under streaming); pair with a deadline timer.
- Text reveal streaming: `El::reveal(word_fade: f32)` (`text/wrap.rs:130`), `reveal_unit(RevealUnit::Word|Grapheme)` (`135`), `reveal_graphemes(f32)` (`140`).

### Virtual lists
- `pub fn virtual_rows<S: 'static>(self, count: usize, estimated_row_height: f32, key: impl for<'a> Fn(&'a S, usize) -> Cow<'a, str> + 'static, build: impl Fn(&S, usize) -> El + 'static) -> Self` (`crates/rune-el/src/el/virtual_rows/builders.rs:102-110`). Must call `.growth(GrowthSpec::default())` on the same element and put it inside a `.scroll(..)` viewport; keys are `key(s,i)`; handlers in rows must find items by key/id, never index (`builders.rs:46-100`, compilable example `79-96`). `virtualize(estimated_row_height: f32)` (`37-44`) for `.children(rows)`. `virtual_cols(count, estimated_col_width, key, build)` (`155-163`); `virtual_overscan(overscan, edge)` (`299`); `virtual_row_heights(fn(&S,usize)->Option<f32>)` (`382`); `on_visible_rows(|s: &mut S, Range<usize>| -> bool)` (`565+`).

### TextEdit / TextInput / TextArea (IME, Enter vs Shift+Enter, clear)
- Model `rune::TextEdit`: `TextEdit::new(impl Into<String>)` (`crates/rune-edit/src/document.rs:7`); public `text: String` (`crates/rune-edit/src/lib.rs:97+`); `txt.clear()` (`document.rs:421-424`, calls `replace_text("")`; preserves focus, resets history/caret); `replace_text(impl Into<String>)` (`355-360`); `insert(&str)` (`crates/rune-edit/src/lib.rs:598`), `set_selection(anchor, focus)` (`577`), `range() -> (usize,usize)` (`563`), `selected() -> &str` (`593`), `rich(mut self) -> Self` (`document.rs:108`), `from_html` (`127`). Clear on submit: inside `.on_submit(|s: &mut S, tx: &mut Tx| { s.draft.clear(); ... })`; next commit refreshes the field from model (`el/input.rs:109-130`).
- Low-level `text_input(edit: &TextEdit, style: TextStyle) -> El` (`crates/rune-el/src/el/input.rs:94-132`); `auto_grow(field: El, min_lines, max_lines) -> El` (`140-169`). Bind: `.on_edit<S: 'static>(impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static)` (`el/text/selection/field.rs:162`), `.on_edit_opt` (`174`), `.on_submit<S>(impl Fn(&mut S,&mut Tx)+'static)` (`188-193`), `chain_on_submit` (`input.rs:601`), `.on_input_change<S>(impl Fn(&mut S,&mut Tx)+'static)` (`273-277`, fires after focused text change; use `TextEdit::amend_text` to filter), `.on_input_selection` (`299`), `.return_inserts_newline(bool)` (`223-231`; default false), `.placeholder(text, color)` (used `controls/text_input/mod.rs:80`), `.caret(color, selection)` (`81`), `.max_len(n)` (`184`), `.line_home_end(bool)` (`219`), `.select_all_on_focus(bool)` (`252`), `.drag_selection(bool)` (`257`), `.accepts_text_drop(bool)` (`265`), `.multi_caret_click` (`272`). IME: focused fields handle `Ime::Preedit/Commit/Enabled/Disabled`; custom editors call `El::ime_cursor()` (`layout/pointer.rs:97`) and handle `App::on_ime` (`hooks.rs:125-138`). **Enter semantics:** default (`return_inserts_newline(false)`) in a multi-line field: plain Return calls `on_submit` (or presses `El::default_button`); **Shift+Return and Option+Return insert newline** (also plain Return inside list/quote/code block). With `return_inserts_newline(true)`: plain Return inserts newline, primary-modifier+Return (`⌘Return` macOS/iOS, `Ctrl+Return` elsewhere) submits; active IME composition reserves Return to commit (`selection/field.rs:184-193`, `input.rs:223-230`).
- Kit `TextInput::new(edit: &TextEdit)` (`crates/rune-kit-core/src/controls/text_input/input.rs:48`), `.placeholder(impl Into<String>)` (`mod.rs:198`), `.on_edit(` `199`), `.on_submit(` `204`), `.on_change(` `238`), `.on_key(` `239`), `.on_key_preview(` `input.rs:112`), `.label(` `mod.rs:136`, `.text_style(TextStyle)` `147`, `.width(Option<f32>)` `153`, `.plain()` `170`, `.leading_icon(&'static Icon)` `155`, `.trailing(El)` `172`, `.clear_button()` `174`, `.read_only(bool)` `mod.rs:284`, `.invalid(bool)` `mod.rs:240`, `.auto_complete`, `.required`, `.state(State)`, `.build(self, k: &Kit) -> El` (`input.rs:210`).
- Kit `TextArea::new(edit: &TextEdit)` (`controls/text_input/area.rs:65`), `.rows(usize)` (field default 3, `area.rs:72`), `.auto_grow(min_rows, max_rows)` (`94`), `.return_inserts_newline(bool)` (`174`), `.on_key_preview(` `123`), `.on_edit(` `mod.rs:199`), `.on_submit(` `mod.rs:204`), `.read_only(bool)` (`mod.rs:284`), `.placeholder` etc via `mod.rs`, `.build(self, k: &Kit) -> El` (`area.rs:326`). **TextArea defaults to chat-composer semantics: plain Return submits; set `.return_inserts_newline(true)` for document/code editors** (`area.rs:16-39`). Example `TextArea::new(&s.body).rows(6).return_inserts_newline(true).on_edit(|s| &mut s.body).on_submit(...).build(&k)`.

### Markdown (feature `markdown`, optional mermaid/math/syntax)
- `Markdown::new(src: impl Into<String>) -> Markdown` (`crates/rune-kit-core/src/markdown/builder.rs:30`); `.key(impl Into<String>)` (`116`); `.selectable(bool)` (`211`), `.streaming(bool)` (`192`), `.streaming_motion(bool)` (`stream.rs:518-521`; default true), `.windowed(bool)` (`builder.rs:199`), `.reveal(word_fade: f32)` (`stream.rs:528-533`), `.reveal_unit(RevealUnit)` (`537`), `.reveal_graphemes(f32)` (`543`), `.reveal_caret_into(&Live<[f32;4]>` (`553`), `.scroll_wide(bool)` (`builder.rs:228`), `.wrap_code(bool)` (`299`), `.wrap_anywhere(bool)` (`240`), `.justify(bool)` (`182`), `.style(MarkdownStyle)` (`176`), `.block_keys(...)` (`135`), `.on_link` (see `links.rs:47+`; used `markdown.rs:18`), `.on_task` (`159`), `.highlights` (`107`), `.code_frame(|card: El, &CodeFrame| -> El)` (`272`), `.code_frame_key(impl Hash)` (`276`), `.diff_frame` (`293`), `.diagram_frame` (`254`), `.quote_frame` (`316`). Build: `.build(self, k: &Kit) -> El` (`markdown.rs:285`), or `.render(self, &MarkdownStyle) -> El` (`291`); `MarkdownStyle::from_kit(&Kit)` (`markdown/style.rs:190`), `MarkdownStyle::neutral(bool)` (`339`).
- Syntax highlighting callback: `.highlight(impl Fn(Option<&str>, &str) -> Vec<crate::syntax::Highlight> + 'static)` (`builder.rs:338-340`), `Highlight = (Range<usize>, Paint)`, `Paint::Kind(Syntax)` or `Paint::Color(Color)` (`crates/rune-kit-core/src/syntax.rs:133-154`); `Syntax` kinds `Keyword, String, Number, Comment, Type, Function, Property, Punctuation, Inserted, Deleted, Parameter, Heading, Link, Operator, Regex, Attribute, Variable` (`90-127`). Default `Highlighter::builtin()` (190 lexers, `builder.rs:67`, `syntax.rs:30-50`); custom example `builder.rs:328-336`. `SyntaxTheme::from_kit(&k).with(Syntax::Keyword, Color)` (`diff/view/look.rs:290-301`). Feature `syntax` (default on rune-kit) enables lexers; without it, pass `.highlight(...)` or code draws plain monospace (`rune-kit/Cargo.toml:15-29`).
- Mermaid/math: features `mermaid` and `math` add built-in native ```` ```mermaid ```` (17 diagram types, `rune-mermaid`) and sandboxed ```` ```math ````/```` ```latex ```` display math via `wasmi` (`rune-kit/Cargo.toml:22-28`, `rune-kit-core/src/markdown.rs:51-56`). Runtime overrides: `.diagram_renderer(|src: &str, &FenceContext| -> Option<El>)` (`markdown/renderers.rs:368-375`), `.math_renderer` (`380`), `.inline_math_renderer` (`391`), `.fence_renderer(lang, |src, ctx| Option<El>)` (`406`), or `MarkdownRenderers::new().with_diagram(...).with_math(...).with_fence(...)` + `.renderers(bundle)` (`renderers.rs:176-238,360`). `FenceContext { language, style, ink, available_width, streaming, streaming_motion, open, scroll_wide, index }` (`renderers.rs:79-99`). Unclosed fences stream safely; pair `.streaming(true)` with `.windowed(true)` for long transcripts in a scroll viewport (`builder.rs:183-199`).

### CodeView / CodeEditor / DiffView
- `CodeView<'a>::new(source: &'a str)` (`crates/rune-kit-core/src/code_editor/source.rs:111`), `CodeView::shared(impl Into<TextStr>)` (`95`), `from_static(&'static str)` (`102`). Surface builders via `impl_code_surface_builders!` (`code_editor/surface.rs:267`): `.language(impl Into<String>)` (`272`), `.language_opt` (`279`), `.highlighter(Highlighter)` (`286`), `.highlight_with(F: Fn(Option<&str>,&str)->Vec<Highlight>)` (`293`), `.highlight_spans(F: Fn(&str)->Vec<Span>)` (`303`), `.highlight_key(impl Hash)` (`310`), `.syntax_theme(SyntaxTheme)` (`321`), `.style(TextStyle)` (`327`), `.line_numbers(bool)` (`333`), `.first_line(usize)` (`340`), `.gutter_digits(usize)` (`347`), `.wrap(bool)` (`361`), `.wrap_anywhere(bool)` (`372`), `.key(impl Into<String>)` (`382`), `.label/description` (`402,408`), `.width(Option<f32>)` (`414`), `.rows(usize)` (`420`), `.height(f32)` (`426`), `.max_height(f32)` (`432`), `.plain()` (`439`), `.internal_scroll(bool)` (`450`), `.wrap_width(Option<f32>)` (`460`), `.padding(pad_x,pad_y)` (`468`), `.pad_y(f32)` (`477`); plus `.active_line(Option<usize>)` (`source.rs:144`), `.selectable(bool)` (`151`), `.by_line(bool)` (`158`), `.build(self, &Kit) -> El` (`164`). Example `source.rs:60-70`. Editable `CodeEditor::new(&TextEdit)` (`code_editor/mod.rs:150`), `.on_edit(` `347`), `.on_submit(` `365`), `.on_key(` `372`), `.on_change(` `378`), `.indent(IndentStyle)` (`223`), `.tab_width(usize)` (`229`), `.auto_indent(bool)` (`261`), `.build(k)` (`code_editor/view.rs:86`); needs `code-editor` feature.
- Diff: `rune_kit::diff::parse(patch: &str) -> Vec<FileDiff>` (`crates/rune-headless/src/diff/parse.rs:99`, re-export `rune-kit-core/src/diff/mod.rs:16-20`), `FileDiff::from_texts(path, old, new)` (`crates/rune-headless/src/diff/model.rs:416`), `DiffState::new(files: Vec<FileDiff>)` (`diff/state.rs:303`), `.set_files` (`310`), `.set_mode(DiffMode::{Unified,Split})` (`diff/state/display.rs:85`; enum `crates/rune-headless/src/diff/rows.rs:10-16`), `.set_wrap(bool)` (`display.rs:110`), `.set_highlighter(Highlighter)` (`121`), `.files()` (`state.rs:352`), `.annotations()/set_annotations` (`375,380`), `.key(...)`/`.handle_key(...)` (`diff/state/nav.rs:119`, `cursor.rs:87`). `DiffView::<S>::new(get: impl Fn(&S)->&DiffState + 'static, get_mut: impl Fn(&mut S)->&mut DiffState + 'static)` (`diff/view.rs:290-293`), `.key(` `312`), `.fold_row(FoldRow)` (`319`), `.labels(|DiffLabel| Option<String>)` (`355`), `.annotation(|s: &S, &Annotation| El)` (`362`), `.build(s: &S, k: &Kit) -> El` (`367-393`). More: `view/chrome.rs:52-103` (`header_height, file_header, header_actions, on_file_toggle, sticky_headers, whole, file_note, decorate_row, on_fetch_text`), `view/actions.rs:49-161` (`focusable, on_select, on_select_event, on_comment(|s, LineRange, tx|), on_visible_file, on_visible_rows, scroll_bar(bool), scroll_bar_styled`), `view/look.rs:261-321` (`look(DiffLook), syntax_theme(SyntaxTheme), code_font(TextStyle)`), `view/marks.rs:204,238` (`marks, marked_line`), `view/edit.rs:68` (`on_edit`). Uses virtual rows internally (`diff/view.rs:191`). Example docs `diff/view.rs:251-271`.

### Kit components (builders end `.build(&k) -> El`; overlays end `.build(&k, &mut layer) -> El`, need `rune_kit::root(body, layer)`)
`root(base: El, overlays: impl IntoIterator<Item=El>) -> El` re-exported `rune-kit-core/src/lib.rs:335` from `crates/rune-headless/src/lib.rs:632`. Pattern: `let mut layer = Vec::new(); let body = ...build(&k, &mut layer)...; rune_kit::root(body, layer)`.
- `Button::new(label: impl Into<String>)` (`controls/actions.rs:261`); shared action setters `control_size(ControlSize)` (`185`; `ControlSize` enum `rune-kit-core/src/lib.rs:473`), `.state(State)`/`.disabled(bool)`/`.aria_disabled(bool)` (`189-194`), `.help(impl Into<String>)` (`215`), `.shortcut(impl Into<String>)` (`219`), `.on_press(impl IntoPressHandler<M>)` (`235`), `.variant(ButtonVariant)` (`272`; enum `actions/skin.rs:6`: `Neutral, Contrast, Outline, Submit, Ghost, GhostMuted, GhostFaint, ...`), `.icon(&'static Icon)` (`273`), `.leading/.trailing` (`298,318`), `.rolling` (`328`), `.build(&k)` (`347`). Example: `Button::new("Save").variant(ButtonVariant::Contrast).on_press(|s: &mut App| s.save()).build(k)`.
- `IconButton::new(&'static Icon)` (`controls/actions/icon_button.rs:77`), `from_el(El)` (`84`), `from_el_with(|Color| El)` (`111`), shared action setters + `.variant(IconButtonVariant)` (`119`; `11-36`: `Neutral, Danger, GhostDanger, Outline, Contrast, Submit, Ghost, GhostMuted`), `.label(impl Into<String>)` (`123`), `.width/.height/.size_px/.side` (`132-154`), `.build(&k)` (`158`).
- `Badge::new(label: impl Into<String>)` (`containers/badge.rs:65`), `.variant(BadgeVariant)` (`85`; `Neutral, Accent, Subtle, Warning, Danger, Success` `8-19`), `.icon(&'static Icon)` (`101`), `.leading(El)/.trailing(El)` (`108,115`), `.fill/.color/.border_color/.colors` (`120-135`), `.font(TextStyle)` (`149`), `.build(&k)` (`257`). `Divider::horizontal()/vertical()` (`336,339`), `.build(&k)` (`342`).
- `Spinner::new()` (`feedback.rs:30`), `.essential(bool)` (`36`), `.size(f32)` (`40`), `.color(Color)` (`45`), `.fps(f32)` (`53`), `.build(k)` (`57`). Also `Loader`, `Progress::new(Option<f32>)` (`215`), `Skeleton::new()` (`540`).
- `Select::new(key: impl Into<String>, options: &[S: AsRef<str>])` (`overlays/select.rs:147`), `Select::options(key, impl IntoIterator<Item: Into<SelectOption>>)` (`179`), `Select::grouped(key, &[(&str,&str)])` (`189`), `.current(Option<&str>)` (`260`), `.current_label(Option<impl Into<String>>)` (`277`), `.open(bool)` (`294`), `.open_state(&SelectState, access)` (`227-234`), `.placeholder/label` (`278,281`), `.icon/leading/trailing` (`285-291`), `.width(f32)` (`244`), `.fill()` (`257`), `.appearance(SelectAppearance::{Inline,Field})` (`322`; enum `96`), `.on_toggle(|s|)`/`.on_close(|s|)`/`.on_choose(|s, &str, tx|)` (`343,348,360`), `.help` (`412`), `.max_height(f32)` (`404`), `.build(&k, &mut layer) -> El` (`565`), or split `.build_trigger(&k)` (`436`) + `.build_overlay(&k, &mut layer)` (`560`).
- `Dialog::new(key: impl Into<String>, title: impl Into<String>)` (`overlays/dialog/builder.rs:17`), `Dialog::alert(key,title)` (`31`), `.open(bool)` (`34`), `.modal(bool)` (`80`), `.width(f32)` (`243`), `.height(f32)` (`269`), `.fit()` (`281`), `.layer_margin(f32)` (`298`), `.body_padded(bool)` (`325`), `.body_scrollable(bool)` (`348`), `.header(bool)` (`372`), `.header_action(El)`/`.header_actions(iter)` (`392,412`), `.click_outside(bool)` (`416`), `.close_button(bool)`/`.close_label`/`.close_disabled` (`455,432,450`), `.footer(El)` (`492`), `.description(impl Into<String>)` (`241`), `.child(body: El)` (`242`), `.movable(offset, on_move)` (`109`), `.resizable(size, on_resize)` (`186`), `.on_close(|s|)` (`528`), `.on_close_tx(|s,tx|)` (`550`), `.on_key(|s,&KeyEvent,&mut Tx|->bool)` (`559`), `.build(&k, &mut layer)` returns `()` (adds to layer; `dialog.rs:214`). Example `Dialog::new("issues","Import issues").open(s.open).on_close(|s| s.open=false).build(&kit,&mut layer)` (`builder.rs:74-78`).
- `Tooltip::new(key: impl Into<String>)` (`overlays/overlay.rs:375`), `.trigger(El)` (`389`), `.text(&Kit, impl Into<String>)` (`409`), `.label(impl Into<String>)` (`416`), `.child(El)` (`421`), `.appearance(TooltipAppearance)` (`425`), `.open(bool)` (`429`), `.placement(Placement)` (`433`), `.gutter(f32)` (`438`), `.boundary(key)` (`446`), `.build(&k, &mut layer) -> El` (`560`). Styling `TooltipStyle::from_kit(&Kit, TooltipAppearance)` (`215`).
- `SplitView::new(main: El)` (`shell/split.rs:203`), `.sidebar<S>(&PaneState, access, content: El)` (`242`), `.inspector<...>` (`247`), `.toolbar(Toolbar)` (`253`), `.titlebar_inset(f32)` (`258`), `.hide_sidebar_toggle()` (`263`), `.titlebar(bool)` (`271`), `.background(Option<Color>)`/`.no_background()` (`277,282`), `.sidebar_toggle(SidebarToggle)` (`287`), `.frame_inset(f32)` (`294`), `.flat_main(bool)` (`318`), `.sidebar_padding(start,end)` (`331`), `.pane_motion(PaneMotion)` (`337`), `.sidebar_peek(SidebarPeek)` (`342`), `.main_min_width(f32)` (`395`), `.on_sidebar_width_change(|s,w|)` (`434`), `.on_inspector_width_change(|s,w|)` (`447`), `.key(impl Into<String>)` (`461`), `.build(&k)` (`466`). There is no `ScrollView` component; scrolling is `El::scroll(ScrollSpec)` + kit `.scroll_bar(&k)`/`.scroll_bars_xy(&k)` (`ScrollBarStyle`, README). Other shell: `Sidebar`, `Toolbar`, `Page`, `SidebarToggle::new()` (`split.rs:72`); `TextField` (legacy) replaced by `Field` + `TextInput`.

## 6. Fonts (CJK) and headless Lavapipe CLI

```rust
// AppSpec fields: fonts = embedded/owned font bytes; families = (sans CSS list, mono CSS list).
let spec = AppSpec::<State> {
    fonts: &[include_bytes!("../assets/InterVariable.ttf"), include_bytes!("../assets/NotoSansSC-Regular.otf")],
    families: ("Inter, Noto Sans SC", "IBM Plex Mono, Noto Sans Mono CJK SC"),
    ..AppSpec::new("ZCode", (1280.0, 800.0), init, view)
};
App::new(spec)
    .script_fallback("Hani", "Noto Sans CJK SC")
    .emoji_family("Noto Color Emoji")
    .run();
```
- `AppSpec::fonts` / `families` docs `crates/rune-host/src/app/spec.rs:25-30`; native defaults `("Inter","ui-monospace")`; Inter Regular/Medium/SemiBold embedded via `embedded-fonts` (`crates/rune/Cargo.toml:66-71`); system fonts load lazily on first use (`tok.rs:30-45`).
- Runtime font methods on `App`: `.script_fallback(script, family)` (`crates/rune-host/src/app/options.rs:349-353`), `.script_fallbacks` (`356`), `.emoji_family` (`337`), `.family_features(family, css)` (`375`), `.lazy_pua_fonts(&'static [&'static [u8]])` (`404-409`). In handlers/state: `tx.add_font(bytes: impl Into<Arc<[u8]>>) -> Vec<String>` (returns registered family names; then `tx.set_font_families(sans, mono)`) (`crates/rune-el/src/el/tx/appearance.rs:158-184`), `tx.set_font_families` (`77-79`), `tx.set_script_fallback` (`108-112`), `tx.add_static_font` (`186+`). Per-run `TextStyle::family(Family::Named("..."))` (`crates/rune-core/src/tok.rs:36-44,132-134`). TTF/OTF/TTC/variable supported; WOFF2 needs `rune/woff2` (`rune/Cargo.toml:174-177`).
- Host fonts (verified via `fc-list :lang=zh`): `/workspace/.local/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc` (Noto Sans CJK SC/TC/HK/JP/KR + Noto Sans Mono CJK) and `NotoSerifCJK-Regular.ttc`. ZCode stack uses PingFang SC on macOS, Microsoft YaHei on Windows, `Noto Sans CJK SC` on Linux (`packages/ui/src/styles.css:259-261`). Headless recipes may use a temp HOME, so explicitly name `"Noto Sans CJK SC"` in `families` or register bytes.
- Headless CLI flags (from `crates/rune-host/src/app/flags.rs`, `crates/rune/README.md:416-440`; debug with devtools or release with `tooling`):
  - `--snap OUT.png [--scene NAME] [--at SECONDS|mark:NAME±S] [--settle] [--size WxH] [--scale N] [--theme dark|light] [--text-scale N] [--prefer reduce-motion,reduce-transparency,increase-contrast] [--crop KEY|x,y,w,h]` — offscreen PNG (`flags.rs:150-154,160-164,245-284,380-385`; `--scale` default 2 `265-268`).
  - `--tree OUT.json` — element tree/layout/drawn rects/styles/a11y JSON (`flags.rs:396-400`); `--tree-at T1,T2,...` also writes `<tree>.<i>.json` (`401-405`).
  - `--script FILE.json [--frames N] [--every K] [--fps N] [--start SECONDS] [--duration SECONDS|auto] [--video OUT.mp4] [--strip OUT.png] [--out DIR] [--trace OUT.jsonl]` — timestamped headless input replay; file is JSON array or `{"events":[...]}`; steps `{"t":0.10,"type":"tap","key":"body-editor"}`, `{"t":...,"type":"type","text":"hello","every":0.02}` (focus first; `type` ignores `key`), `focus_key`, `key` with flags `cmd/ctrl/shift/alt/logo` (`README.md:442-479`). `--trace` writes per-frame rects/opacity motion-lint JSONL (`flags.rs:421-430`); `--video` streams to ffmpeg (.mp4/.mov/.webm; `/usr/bin/ffmpeg` present), `--fps` default 60 (`310-313`), `--duration` (`350-353`), `--keys`/`--pointer` require `keys-overlay` (`355-369`), `--seekable`, `--video-fps`, `--until-idle SECS`, `--max-duration SECS`, `--stage-only`, `--clip-out path.json` (`165-200`, `README.md:482-520`). `--realtime` paces to wall clock and runs `on_ready` (`437-439`); `--html OUT.html` (`406-409`); `--window KEY --list-windows` (`451-460`); `--list-scenes [--json]` (`201-206,225-229`); `--list-stories [PATH]` (`207-212`); `--playground [NAME]` (`230-234`); `--native` (`431-435`); `--desktop BACKDROP.png` (`370-374`); `--cpu-boot DIR` (`466-469`).
- linux-dev headless env (from the verified host baseline): no `/dev/dri`; Lavapipe Vulkan ICD `/usr/share/vulkan/icd.d/lvp_icd.json` -> `libvulkan_lvp.so` (`/usr/lib/libvulkan_lvp.so` installed) and ffmpeg `/usr/bin/ffmpeg`; no display needed for `--snap/--tree/--script/--trace/--video`. Recommended isolated invocation:
```sh
cd /workspace/zcode-rune
CARGO_TARGET_DIR=/tmp/zcode-rune/zcode-rune-target \
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
WGPU_BACKEND=vulkan WGPU_ADAPTER_NAME=llvmpipe \
RUNE_A11Y_WARN=0 HOME=/tmp/zcode-rune/rune-home \
./target/debug/zcode-rune --snap /tmp/zcode-rune/out.png --size 1280x800 --scale 1 --settle
```
  (`VK_ICD_FILENAMES` explicit; `WGPU_ADAPTER_NAME` pins software adapter so Rune skips hardware; `RUNE_CPU_FIRST=only` / `App::cpu_first(CpuFirst::Only)` selects pure `CpuPainter` instead — `crates/rune-host/src/window/cpu_first.rs:82-90`; `RUNE_GPU_LOG=1` prints adapter selection `crates/rune-gpu/src/pick.rs:686`; temp HOME avoids touching user config. Headless tests `App::headless_runtime` skip `on_ready` unless `--realtime`/opted in — `README.md:436-438`.)
- **Rust/Cargo cache check (read-only, 2026-12-19):** `/usr/bin/rustc`+`cargo` 1.100.0 active; rustup has 1.99.1 installed; `~/.cargo/registry` = 1.3G (cache 274M, src 940M, index 19M; 1754 crate versions cached); `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730` has 19 rune checkouts (latest `38d2a1c`, plus `3e3d6b3`, `974a6c1`, ...) so deps likely warm; `/workspace/opencode/packages/desktop/target` = 30G, `/tmp/zcode-rune/rune-target` = 1.1G (partial deps); machine 56 cores, 128 GiB RAM, 191G free on `/`, 54G on `/tmp`. `/workspace/rune` and `/workspace/ZCode` were clean and not modified.

## 7. Phase 2/3 APIs (verified against ~/rune @ 5c175346 on 2026-12-19)

All paths below are relative to `/workspace/rune`. Rune's root crate re-exports `rune::AnsiLog`, `DiffView`, `FileDialogs`, `open_path`, `reveal_path`, `decode_rgba_scaled`, `Pixels`, `Image`, etc. (see `crates/rune/src/lib.rs`).

### 7.1 `AnsiLog` / `AnsiLogView` / `LogView` (terminal log)
- `rune_kit_core::AnsiLog` (`crates/rune-kit-core/src/ansi_log/mod.rs:345`, re-exported by `rune_kit`):
  - `AnsiLog::new()` (:352), `AnsiLog::with_max_lines(n)` (:358, ring buffer), `AnsiLog::parse(&str)` (:365), `AnsiLog::parse_bytes(&[u8])` (:373), `impl From<&str>/From<String>` (:700/:706).
  - Streaming: `push(&str)` (:414), `push_bytes(&[u8])` (:423), `finish()` (:431), `clear()` (:436), `reset_style()` (:442), `overwrite_cr(bool)` (:382, default true: bare `\r` overwrites current line; `\r\n` ends line), `max_escape_bytes(usize)` (:394).
  - Inspection: `line_count()` (:466), `is_empty()` (:472), `line(i) -> Option<&AnsiLine>` (:510), `lines() -> Iter<AnsiLine>` (:516), `plain_text() -> String` (:528, ANSI-stripped joined by `\n`, trailing `\n` when stream ended with newline), `row_key(i)` (:522), `find_matches(query, case_sensitive)` (:648), `matching_lines(min_level, substring, case_sensitive)` (:715), `has_pending_escape()` (:454), `pending_escape_bytes()` (:460).
  - `AnsiLine`: `text()` (:116), `runs()` (:122), `links()` (:128), `level()` (:134), `timestamp()` (:140), `is_plain()` (:152), `resolve(&AnsiPalette)` (:157).
  - Built-in handling verified by rune tests: SGR colors/bold/underline, OSC hyperlinks, `CSI K`/`CSI 2K` erase-line, bare `\r` overwrite and `\r\n`. It does **not** implement a full VT screen, so `CSI 2J`/`CSI 3J` and `CSI H`/`CSI f` need app-side normalisation (implemented in `src/terminal.rs`).
- `rune_kit::AnsiLogView<'a>` (`crates/rune-kit-core/src/ansi_log/view.rs:354`):
  - `AnsiLogView::new(&AnsiLog)` (:365) then shared builder methods via `impl_ansi_view_builders!` (:150+): `.style(TextStyle)` (:151), `.bold_weight(f32)` (:158), `.palette(AnsiPalette)` (:167), `.wrap(bool)` (:174), `.wrap_anywhere(bool)` (:180), `.selectable(bool)` (:187), `.line_numbers(bool)` (:205), `.first_line(u64)` (:214), `.search_query(str)` (:235), `.search_case_sensitive(bool)` (:243), `.stick_bottom(bool)` (:256), `.scroll_bar()` (:262), `.plain()` (:274), `.pad_x/pad_y/width/height/max_height/rows` (:280-320), `.label/.description` (:326/332); view-specific `.by_line(bool)` (:379), `.internal_scroll(bool)` (:398), `.text_highlights(...)` (:404), `.active_match(Option<usize>)` (:410).
  - Build: `.build(&Kit) -> El` (:416). Renders `rich(...).selectable(true).by_line()` for spans or `text` for plain lines; outer rounded clip + internal scroll unless `.internal_scroll(false)`.
- For very large/streaming logs use `rune_kit::LogView<S>` (`crates/rune-kit-core/src/ansi_log/virtual_view.rs:42`, re-exported from rune-kit-core): `LogView::new(|s: &S| &s.log).build(s, &k)` pattern; it mounts only visible rows via virtual rows and supports the same builder methods (`style/wrap/selectable/line_numbers/stick_bottom/...`). `AnsiLogView` borrows `&AnsiLog`, so feeding `&s.terminal.active().log` in the view works without cloning.

### 7.2 `DiffView` / `DiffState` / `diff::parse`
- `rune_kit::diff::parse(patch: &str) -> Vec<FileDiff>` (`crates/rune-headless/src/diff/parse.rs:99`): parses unified diffs (`git diff`, `git show`, `format-patch`, `diff -u`), including renames/copies/mode changes/added/deleted/binary files/ANSI stripping; pairs word changes via `pairs::pair_lines`. `parse_folded(patch, context: u32)` (:115) folds eligible single-hunk files with context lines.
- `FileDiff::from_texts(path, old: &str, new: &str) -> FileDiff` (`crates/rune-headless/src/diff/model.rs:416`); `from_texts_with_context` (:422), `from_texts_with` (:444).
- `rune_kit::diff::DiffState` / `DiffMode` (`crates/rune-headless/src/diff/state.rs:20`, `rows.rs:10`):
  - `DiffState::new(Vec<FileDiff>)` (:34) initializes unified mode; `files()` (:46), `set_files(Vec<FileDiff>)` (:51) resets collapse/fold/cursor/selection/highlights; `mode()` (:62), `set_mode(DiffMode::Unified | DiffMode::Split)` (:67) switches split/unified; `visible_rows()` (:183); `cursor()/set_cursor` (:340/:354); `selection()/set_selection` (:380/:385); `toggle_file_collapsed` (:108), `set_file_collapsed` (:82), `expand_all_context` (:158), `reset_folds` (:173); `set_highlights` (:621) / `clear_highlights` (:626); `handle_key(&KeyEvent, page_step)` (:654) returns `DiffKeyAction`.
- `rune_kit::DiffView<S>` (`crates/rune-kit-core/src/diff/view.rs:290`):
  - `DiffView::new(get: impl Fn(&S) -> &DiffState + 'static, get_mut: impl Fn(&mut S) -> &mut DiffState + 'static)` (:291), `.key(impl Into<String>)` (:313), `.fold_row(FoldRow)` (:319), `.labels(...)` (:355), `.annotation(...)` (:362), and `.build(&S, &Kit) -> El` (:375). The build reads state through `get`/`get_mut` and uses the kit's syntax look; wire handlers (e.g. `.on_select`, `.on_fetch_text`) via `crates/rune-kit-core/src/diff/view/actions.rs:49-161`. Needs a `DiffState` field in app state (`AppState` can carry `diff_split: bool` and build `DiffState` on demand or cache it separately; `DiffView` itself holds `Rc` closures only).

### 7.3 `rune_shell::open_path` / `reveal_path` and `open_url`
- Free functions (re-exported by `rune` as `rune::open_path` / `rune::reveal_path` at `crates/rune/src/lib.rs:644-646`; source `crates/rune-shell/src/open_path.rs`):
  - `open_path(path: impl AsRef<Path>) -> Result<(), OpenPathError>` (:78) — open file/folder in default app (queues native request / uses xdg-open/open/explorer).
  - `reveal_path(path: impl AsRef<Path>) -> Result<(), OpenPathError>` (:94) — reveal in file manager.
  - `open_paths_with(application, paths)` (:140), `trash_paths`, `quick_look_path` also exist.
- Inside handlers via `Tx` (`crates/rune-el/src/open_path.rs`): `tx.open_path(&path)` (:348), `tx.reveal_path(&path)` (:368), `tx.open_paths_with(...)` (:421), `tx.open_paths_with_then(...)` (:447) — queued until the handler frame completes; headless runs expose `Runtime::take_path_requests` instead of launching apps.
- `Tx::open_url(&mut self, url: &str) -> Result<(), OpenUrlError>` (`crates/rune-el/src/el/tx/window.rs:341`) opens the system browser (validates scheme; headless records requests); `tx.open_url_same_tab(url)` (:354, web SPA only); `tx.open_url_then`/`open_url_redacted` variants in `crates/rune-el/src/open_url.rs:117-242`. `rune::open_url::OpenUrlError` / `rune::HistoryRequest` re-exported at `crates/rune/src/lib.rs:656`. There is no free `rune::open_url()` function on native; use `tx.open_url()`.

### 7.4 `FileDialogs` (pick files / folders) and `FileDialogOptions`
- `rune::FileDialogs` re-exported at `crates/rune/src/lib.rs:384-388` (source `crates/rune-shell/src/file_dialog.rs:101`, requires `full-runtime`; native backend needs Rune feature `native-file-dialog` which this project enables).
  - Construction: `FileDialogs::native()` (:114, opt-in capability; Linux requires an XDG desktop portal FileChooser); headless fixtures `FileDialogs::scripted(...)` (:124), `scripted_handles(...)` (:135), `scripted_files(...)` (:150), `scripted_folders(...)` (:160), `scripted_saves(...)` (:173), `scripted_choices(...)` (:189).
  - Async methods (never block the UI thread; poll asynchronously): `open(FileDialogOptions) -> FileDialogResult` (:244), `open_files(...) -> FileDialogFilesResult` (:262), `open_folder(...) -> FileDialogResult` (:304), `open_folders(...) -> FileDialogFilesResult` (:322), `save(...) -> FileDialogResult` (:277), `save_with_filter(...) -> SaveFileDialogResult` (:282), `pick_file/pick_files/pick_save_file -> FileHandleResult(s)` (:339/:346/:350), `show(FileDialogRequest) -> FileDialogChoiceResult` (:211, supports checkboxes/multi-select). `FileDialogResult = Result<Option<PathBuf>, FileDialogError>`; `FileDialogFilesResult = Result<Option<Vec<PathBuf>>, FileDialogError>`.
  - `FileDialogOptions` (`crates/rune-el/src/file_dialog.rs:15`): `title: String`, `directory: Option<PathBuf>`, `file_name: Option<String>`, `filters: Vec<(String, Vec<String>)>`, `add_to_recent: bool` (default true), `allow_directories: bool` (default false), `filter_label/confirm_label/name_field_label/message: Option<String>`, `checkboxes: Vec<FileDialogCheckbox>`; builders `.filter(name, &["rs"])` (:107), `.add_to_recent(bool)`, `.allow_directories(bool)`, `.filter_label/confirm_label/name_field_label/message/checkbox`; `Default`.
  - Interactive `Tx` API (`crates/rune-el/src/file_dialog/tx.rs`): `tx.open_file(options, |s, res, tx| ...)` (:34), `tx.open_files(options, ...)` (:132), `tx.save_file(options, ...)` (:151), `tx.open_folder(options, ...)` (:196), `tx.open_folders(options, ...)` (:233), `tx.pick_file/pick_files` (:254/:269), `tx.show_file_dialog(request, ...)` (:58); callbacks run on a later frame with `Ok(Some(path(s)))`, `Ok(None)` (cancel), or `Err(FileDialogError)`. Headless/scripted backends can be injected through `FileDialogs::scripted_*`.

### 7.5 `on_open_url` / deep links / `on_open_files`
- `App::on_open_url(f: fn(&mut S, &str, &mut Tx))` (`crates/rune-host/src/app/hooks.rs:395`): receives custom-scheme links (`myapp://...`, including the launch URL) on macOS/Windows/Linux/iOS/Android; each runs in arrival order as `AppHandle::update`. **There is no `on_deep_link` method in Rune 5c175346** — deep links are custom-scheme URLs delivered through `on_open_url`, with `rune::url_schemes(["zcode-rune"])` (`crates/rune-shell/src/open_url/instance.rs:150`, re-exported `crates/rune/src/lib.rs:649`) restricting which launch args count as links (Windows/Linux; call before launch/on startup; electron-port example line 33 does `rune::url_schemes([URL_SCHEME])` + `.on_open_url(...)` at line 96). `rune::LaunchArgs` (:649) exposes launch args; `rune::single_instance` forwards later launches' links. Web: `cx.current_url()` / `cx.on_url_change` (history push/pop) in `crates/rune-el/src/runtime/cx/window.rs:110`; headless scripts deliver `{"open_url": "..."}` (`crates/rune-host/src/app/headless_run.rs:233`).
- `App::on_open_files(f: fn(&mut S, &[std::path::PathBuf], &mut Tx))` (`hooks.rs:422`): macOS Finder/Open With batches and Linux `file://` arguments / portal Open; headless `{"open_files": [...]}` (`headless_run.rs:235`). **There is no singular `on_open_file`.** Also `App::on_open_args`, `on_reopen` in same macro; `App::on_open_url` and `on_open_files` receive the same hooks across extra windows (`hooks.rs:526`).
- For our OAuth deep link `zcode-rune://auth/callback?...`: register `App::new(spec).on_open_url(|s: &mut AppState, url: &str, _tx| { let _ = s.handle_deep_link(url); })`, and also call `state.handle_deep_link(url)` when the user pastes a callback URL. Validate/parse untrusted URLs before use; never log tokens.

### 7.6 `rune::image` file loading
- `rune::image` is a re-export of `rune_image` (`crates/rune/src/lib.rs:859`); root re-exports at `lib.rs:550-568`: `decode_rgba_scaled`, `crop_and_encode`, `downsample_rgba`, `to_png`, `probe_raster`, `probe_raster_with_format`, `raster_rgba_contain`, `svg_rgba_with_options`, `sanitize_svg`, `ImageLimits`, `Pixels`, `Image`, `ImageError`, etc.
- File → pixels flow for images in the preview:
  1. `let bytes = std::fs::read(path)?;` (enforce size caps before decode; live bridge already validates workspace paths).
  2. Raster: `let (w, h, rgba): (u32,u32,Vec<u8>) = rune::image::decode_rgba_scaled(bytes, max_side, rune::image::ImageLimits::new()).await?` (`crates/rune-image/src/transform.rs:566: pub async fn decode_rgba_scaled(bytes: impl Into<Arc<[u8]>>, max_side: u32, limits: ImageLimits) -> Result<(u32,u32,Vec<u8>), ImageError>`; runs off UI thread on a bounded worker pool, applies EXIF/orientation, scales longest side down to `max_side`, never blocks; dropping the future cancels). Synchronous alternatives: `rune::image::probe_raster(&bytes, ImageLimits::new()) -> Result<RasterInfo, ImageError>` (`probe.rs:97`) for dimensions/header without decoding, `raster_rgba_contain(&bytes, max_w, max_h, limits) -> Result<(u32,u32,Vec<u8>), ImageError>` (`contain.rs:97`), `svg_rgba_with_options(&bytes, &SvgRasterOptions)` (`svg.rs:326`; for SVG/SVG-in-HTML), `probe_raster_with_format` (`probe.rs:133`).
  3. Wrap pixels: `rune::Pixels::from_rgba(w, h, rgba)` (`crates/rune-image/src/pixels.rs:368`) or `Pixels::from_shared(w, h, Arc<[u8]>)` (:431) / `Pixels::from_rgba_gpu_only` (:389); render via `el().size(w, h).pixels(&pixels)` (`crates/rune-el/src/el/visuals/image.rs:11` `El::pixels(&Pixels)`; `.pixels_fit(&pixels, SurfaceFit::Fit)` :27; `.pixels_wrap(...)` :58; `.pixels_tint(color)` :110). `Pixels::new()` (:359) is an empty placeholder; `Pixels::to_rgba()` (:655) returns raw bytes.
  4. Markdown images: `Markdown::new(src).images(|src: &str| -> Option<rune::Image> { ... })` (`crates/rune-kit-core/src/markdown/image.rs:62`); missing images draw `MissingImage::Glyph` (default) / `AltText` / `Hidden` via `.missing_image(...)` (:104). `Markdown::image_frame(|el, &ImageFrame| ...)` (:86) wraps shown images for zoom/keys; `ImageFrame { src, alt, image }` (:36). For our preview, live bridge returns `localPath` + `mimeType` for images/SVG (docs/phase2-contract.md §4) so Rust reads/decodes that path; base64 is optional for small images and must be bounded (≤2 MiB).
- Note: `ImageCache`/`Image` (async content-addressed cache in `rune-image`) is separate from direct `decode_rgba_scaled` + `Pixels::from_rgba`; direct decoding avoids image-cache lifetime plumbing in `AppState` while still off UI thread via async.

### 7.7 `El::on_drag` (draggable split handle / width resize)
- `El::on_drag<S: 'static>(self, f: impl Fn(&mut S, &mut Drag, &mut Tx) + 'static) -> Self` (`crates/rune-el/src/el/handlers/press_drag.rs:223`; same file `:230 on_drag_any`, `:447 on_drag_start`, `:452 on_drag_end`, `:360 on_edge_drag`).
- `Drag` (`crates/rune-el/src/el/handlers.rs:93`, public fields): `phase: Phase` (`Phase::{Down, Move, Up}` at :83), `x, y, w, h` (pointer in the element's own layout points relative to its drawn top-left), `start_x, start_y`, `dx, dy` (pointer travel since press in window points, independent of moving element), `data: f32` (scratch across gesture phases), `clicks: u32`, `escaped: bool`, plus `cancelled()` (:142; true on Up after Escape/cancel). On Up always check `drag.cancelled()` and restore original size if cancelled; save starting width in `drag.data` on Down or in state.
- Typical resize-handle pattern:
  ```rust
  el().w(4.0).h_full().cursor(Cursor::ResizeEw).on_drag(|s: &mut AppState, d: &mut Drag, _tx: &mut Tx| {
      match d.phase {
          Phase::Down => d.data = s.settings.sidebar_width,
          Phase::Move => { let next = (d.data + d.dx).clamp(264.0, s.settings.window_width * 0.5); s.settings.sidebar_width = next; }
          Phase::Up => { if d.cancelled() { s.settings.sidebar_width = d.data; } }
      }
  })
  ```
  (matches `crates/rune-kit-core/src/shell/sidebar.rs:538` and `sortable` `on_drag` usage; `El::claims_drag_axis(false)` + `.drag_threshold(...)` are optional helpers seen in `sortable/handlers.rs:515`). `El::on_drag` marks layer isolation internally. Alternatively `SplitView::on_sidebar_width_change(|s, w| ...)` / `on_inspector_width_change` (`crates/rune-kit-core/src/shell/split.rs:434/447`) handles shell resizing for you; window-edge resize uses `El::window_resize(ResizeEdge::{North,South,East,West,NorthEast,...})` (`crates/rune-el/src/window/resize.rs:18`, builder `el/layout/pointer.rs:86`).