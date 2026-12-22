# ZCRPACK1 Standalone Runtime Pack Format

All integers are little-endian.
- Header: `8 bytes` ASCII magic `"ZCRPACK1"` + `u32 count`
- Repeated `count` times:
  - `u32 path_len`
  - `[u8; path_len]` UTF-8 POSIX relative path (forward slashes `/`, no leading `/`, no `..`, no `\`)
  - `u32 unix_mode` (e.g. `0o644` or `0o755`)
  - `u64 data_len`
  - `[u8; data_len]` raw file bytes

Compressed with `zstd -19` into `target/runtime-pack.zst`.
Expected staged layout inside the archive:
- `bridge.cjs` (esbuild CJS bundle containing bridge CLI + `--demo` + `--live` + ZCode services + ChromeExtensionBridgeServer)
- `zcode.cjs` (agent CLI runtime from `/workspace/ZCode/apps/zcode-cli/packages/cli/dist/zcode.cjs`)
- `config/provider/zcode-builtin.json` (289 KB production catalog)
- `node_modules/node-pty/...` (minimal Linux x64 runtime: `package.json`, `lib/`, `build/Release/pty.node`, `bin/linux-x64-*/node-pty.node`)
- `node_modules/@napi-rs/keyring/...` + `node_modules/@napi-rs/keyring-linux-x64-gnu/...` (minimal Linux x64 runtime)
- `packages/desktop/resources/chrome-extension/...` (MV3 extension)
- `package.json` (`{"version":"4.2.0"}`)

## Licenses bundled in the archive

`scripts/bundle-runtime.mjs` bundles third-party license/notice files (`ZCode`, `node-pty`, `playwright-core`) under `licenses/` inside the archive.

New NDJSON event:
- `{ "event": "auth.changed", "params": AuthStatusResult }`
