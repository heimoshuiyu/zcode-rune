# Security Policy

## Maintenance status

This repository is an **unmaintained proof of concept (POC)**. There are **no plans for ongoing security updates, patches, bug fixes, bug bounties, or guaranteed responses**. Use at your own risk, and prefer isolated data directories when testing.

If you still wish to leave a private note about a security issue, you may use GitHub Security Advisories (https://github.com/heimoshuiyu/zcode-rune/security/advisories) without posting real credentials, tokens, logs, or personal paths, though no fix or response is guaranteed.

## Security notes for users

### Shared `~/.zcode` data directory

Live mode (`--live`) reuses ZCode's local services and reads or writes the shared `~/.zcode` data directory. That directory can contain the ZCode database, settings, logs, cached provider runtime files, credentials and credential secrets, and this client's UI preferences (`~/.zcode/v2/rune-ui-prefs.json`). Running live mode can create, migrate, or update shared ZCode data and may affect an installed ZCode client using the same home directory. Back up important data first and use an isolated environment (for example `./scripts/run-live.sh --isolated`, or a dedicated `HOME` plus `ZCODE_DATA_BASE_DIR`) when testing. Do not commit or share the contents of `~/.zcode`.

### Background automation scheduler

The bridge's background automation scheduler is opt-in via `ZCODE_RUNE_ENABLE_SCHEDULER=1`; enable it only when you expect saved automations or off-peak tasks to run in the background without a foreground prompt. Current bridge code also disables background scheduler ticks when `ZCODE_RUNE_DISABLE_SCHEDULER=1` is set. Scheduled tasks execute through the same local services and configured permissions as interactive sessions, not in a separate security sandbox; review automations before enabling them.

### Credential storage and keyring fallback

On systems where a session D-Bus is available and `@napi-rs/keyring` loads, the live bridge prefers the system keyring through ZCode's system credential cipher. If the keyring is unavailable or a keyring operation fails, it falls back to a local private-file key (`credential-secret` under the ZCode data directory, or `ZCODE_CREDENTIAL_SECRET` / `ZCODE_CREDENTIAL_SECRET_FILE`) and logs that fallback occurred. This file-based fallback protects credentials with local filesystem permissions rather than OS keychain or hardware-backed security. Protect your home directory, backups, and `~/.zcode` contents accordingly, and prefer isolated homes for tests.

### Browser extension bridge and deep links

The Chrome extension bridge listens only on loopback when started on demand. Treat URLs, shared conversation imports, attachments, workspace files, and tool outputs as untrusted input; deep links and OAuth callbacks are validated but should be inspected before use. Never paste real credentials into reports or test fixtures.
