# ZCode Rune Phase 2 & 3 Contract (Frozen)

Extends `docs/bridge-protocol.md` (NDJSON v1 over stdin/stdout). All optional request params MUST omit `None` on the Rust side (`skip_serializing_if = "Option::is_none"`). All response/event structs MUST use `#[serde(default)]` and tolerate unknown fields.

## 1. Terminal PTY

### Requests
- `terminal.create` — params: `{ cwd?: string, cols?: number, rows?: number, title?: string }`
  result: `{ id: string, shell: string, cwd: string, cols: number, rows: number, title?: string }`
- `terminal.write` — params: `{ id: string, data: string }`
  result: `{ ok: true }`
- `terminal.resize` — params: `{ id: string, cols: number, rows: number }`
  result: `{ ok: true }`
- `terminal.dispose` — params: `{ id: string }`
  result: `{ ok: true }`

### Events
- `terminal.data` — params: `{ id: string, data: string }` (raw UTF-8 PTY output with ANSI escapes)
- `terminal.exit` — params: `{ id: string, exitCode: number }`

## 2. Git Enhancements

### Requests
- `git.branches` — params: `{ workspacePath: string }`
  result: `{ current?: string, branches: Array<{ name: string, current: boolean, upstream?: string, ahead?: number, behind?: number }> }`
- `git.switchBranch` — params: `{ workspacePath: string, branch: string }`
  result: `{ ok: true, branch: string }`
- `git.stage` — params: `{ workspacePath: string, paths: string[] }`
  result: `{ ok: true }`
- `git.unstage` — params: `{ workspacePath: string, paths: string[] }`
  result: `{ ok: true }`
- `git.discard` — params: `{ workspacePath: string, paths: string[] }`
  result: `{ ok: true }`
- `git.commit` — params: `{ workspacePath: string, message: string }`
  result: `{ ok: true, hash?: string, summary?: string }`

(Existing `git.status` / `git.diff` remain unchanged; `git.status` entries should include `staged?: boolean` when available, and `git.diff` accepts optional `staged?: boolean`.)

## 3. Dynamic Workflow (Read-Only Timeline)

### Requests
- `workflow.listRuns` — params: `{ sessionId?: string, workspacePath?: string }`
  result: `{ runs: WorkflowRun[] }`
- `workflow.getRun` — params: `{ runId: string, sessionId?: string, workspacePath?: string }`
  result: `{ run: WorkflowRun }`

### Shape: `WorkflowRun`
```json
{
  "id": "wf_run_01",
  "sessionId": "sess_rune_workflow",
  "title": "发布前全链路验证",
  "status": "running",
  "startedAt": 1797650000000,
  "finishedAt": null,
  "durationMs": 4280,
  "summary": "正在并行检查构建与协议兼容",
  "nodes": [
    {
      "id": "n1",
      "label": "扫描改动文件",
      "kind": "world-read",
      "status": "completed",
      "dependsOn": [],
      "startedAt": 1797650000000,
      "durationMs": 320,
      "summary": "共发现 14 个受影响模块",
      "detail": "src/ui/preview.rs ...",
      "error": null
    }
  ]
}
```
`status`: `"pending" | "running" | "completed" | "failed" | "blocked"`
`kind`: `"world-read" | "world-run" | "hole" | "synthesis" | "step"`

## 4. Attachments & Rich File Preview

- `session.send` — extend existing params with optional:
  `attachments?: Array<{ path: string, name: string, kind?: "image" | "text" | "pdf" | "office" | "media" | "binary", mimeType?: string, sizeBytes?: number }>`
- `files.read` — extend existing result with optional:
  `localPath?: string, mimeType?: string, previewKind?: "text" | "markdown" | "image" | "svg" | "pdf" | "office" | "html" | "media" | "binary", base64?: string`
  (For images/SVG in `live`, return `localPath` and `mimeType` after workspace root/realpath check so Rust loads directly; if `base64` is small/<=2MiB, optional. For PDF/Office/HTML/media/binary, return metadata only without dumping giant base64.)

## 5. Chrome Extension Bridge (Browser Use — Zero Embedded Chromium)

### Requests
- `browserExt.status` — params: `{}`
  result: `{ running: boolean, port?: number, host?: string, connected: boolean, extensionVersion?: string, extensionPath?: string, generation: number, tabs: BrowserExtTab[], error?: string }`
- `browserExt.start` — params: `{}` -> same status result
- `browserExt.stop` — params: `{}` -> same status result
- `browserExt.tabs` — params: `{}` -> `{ tabs: BrowserExtTab[] }`

`BrowserExtTab`: `{ id: number, windowId?: number, title: string, url: string, active: boolean, attached?: boolean }`

### Events
- `browserExt.changed` — params: `BrowserExtStatus`

## 6. Auth / OAuth (System Browser + Deep Link)

### Requests
- `auth.status` — params: `{}`
  result: `{ authenticated: boolean, provider?: string, accountLabel?: string, loginUrl: string, mode: "demo" | "live" }`
- `auth.startOAuth` — params: `{ provider?: string }`
  result: `{ authorizeUrl: string, state: string, provider: string }`
- `auth.handleCallback` — params: `{ url: string }`
  result: `{ ok: boolean, message?: string }`

## 7. Capabilities & Feature Flags

- `bridge.ready` / `hello` adds optional strings in `capabilities`: `"terminal"`, `"git.write"`, `"workflow"`, `"browserExt"`, `"auth"`, `"attachments"`.
- Rust `Cargo.toml`: `default = ["tooling"]`, `tooling = ["rune/tooling"]`, `[profile.release-thin]` (`inherits = "release"`, `lto = "thin"`, `codegen-units = 16`, `strip = "symbols"`).
- Rust settings persistence: `$XDG_CONFIG_HOME/zcode-rune/settings.json` (fallback `~/.config/zcode-rune/settings.json`), atomic write (`.tmp` + rename), skipped when running under `--scene`.
