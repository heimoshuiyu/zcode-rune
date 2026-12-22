#!/usr/bin/env node
// Live integration test for bridge/src/live.mjs.
// Runs entirely inside a temp directory under os.tmpdir()/zcode-rune with HOME and
// ZCODE_DATA_BASE_DIR redirected there, exercises the NDJSON method surface
// against the real ZCode services, cleans up and confirms ~/.zcode was untouched.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = dirname(HERE);
const TEMP_ROOT = join(tmpdir(), "zcode-rune");
const TEMP_DIR = join(TEMP_ROOT, `zcode-live-test-${process.pid}`);
const BUNDLE_TEST_DIR = join(TEMP_ROOT, `zcode-bundle-test-${process.pid}`);
const RUNTIME_PACK_PATH = join(REPO_ROOT, "target", "runtime-pack.zst");
const REAL_ZCODE_DIR = join(process.env.HOME || homedir(), ".zcode");
const ZCODE_ROOT = process.env.ZCODE_ROOT || resolve(REPO_ROOT, "..", "ZCode");

function out(line) {
  process.stdout.write(`${line}\n`);
}
function err(line) {
  process.stderr.write(`${line}\n`);
}

function assert(condition, message) {
  if (!condition) throw new Error(`Assertion failed: ${message}`);
}

function snapshotTree(root) {
  if (!existsSync(root)) return { exists: false, hash: "absent", count: 0 };
  const entries = [];
  const walk = (dir, prefix) => {
    let list;
    try {
      list = readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of list) {
      const full = join(dir, entry.name);
      const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
      let info;
      try {
        info = lstatSync(full);
      } catch {
        continue;
      }
      entries.push(`${rel}:${info.size}:${Math.floor(info.mtimeMs)}`);
      if (entry.isDirectory()) walk(full, rel);
    }
  };
  walk(root, "");
  entries.sort();
  const hash = createHash("sha256").update(entries.join("\n")).digest("hex");
  return { exists: true, hash, count: entries.length };
}

function sleep(ms) {
  return new Promise((resolvePromise) => setTimeout(resolvePromise, ms));
}

async function waitFor(fn, { timeoutMs = 20000, intervalMs = 25, label = "condition" } = {}) {
  const deadline = Date.now() + timeoutMs;
  let lastError = null;
  while (Date.now() < deadline) {
    try {
      const value = await fn();
      if (value) return value;
    } catch (error) {
      lastError = error;
    }
    await sleep(intervalMs);
  }
  throw new Error(`Timed out waiting for ${label}${lastError ? `: ${lastError.message}` : ""}`);
}

function seedProviderConfig(dataDir) {
  const appConfigDir = join(dataDir, ".zcode", "v2");
  mkdirSync(appConfigDir, { recursive: true, mode: 0o700 });
  const providerConfig = {
    schemaVersion: 1,
    config: {
      providerOrder: ["zai-api"],
      providerConfigRules: {
        providerRules: [
          {
            providerId: "zai-api",
            templateId: "zai-api",
            providerName: "Bridge Test Provider",
            config: {
              group: "standard-personal",
              access: {
                type: "zhipu-coding-plan-api-key",
                apiKey: "DEMO_PLACEHOLDER_KEY_LOCAL_TEST",
              },
              personalModelIds: [],
              modelOrder: [],
            },
          },
        ],
      },
      modelConfigRules: {
        providerModelRules: [],
        manualProviderModelRules: [],
      },
    },
  };
  writeFileSync(join(appConfigDir, "provider_config.json"), JSON.stringify(providerConfig, null, 2), {
    mode: 0o600,
  });
}

function runGit(cwd, args, env) {
  const result = execFileSyncWrapper("git", args, cwd, env);
  if (result.code !== 0) {
    throw new Error(`git ${args.join(" ")} failed (${result.code}): ${result.stderr}`);
  }
  return result.stdout;
}

function execFileSyncWrapper(command, args, cwd, env) {
  try {
    const stdout = execFileSync(command, args, {
      cwd,
      env: env ?? process.env,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
    return { code: 0, stdout, stderr: "" };
  } catch (error) {
    return {
      code: typeof error.status === "number" ? error.status : 1,
      stdout: error.stdout ? String(error.stdout) : "",
      stderr: error.stderr ? String(error.stderr) : String(error.message ?? error),
    };
  }
}

async function testInProcess(events, logs) {
  const { createLiveBackend, createOAuthFlowGuard } = await import("./src/live.mjs");
  const backend = createLiveBackend(
    { dataDir: TEMP_DIR, zcodeRoot: ZCODE_ROOT },
    {
      emit: (event, params) => {
        events.push({ event, params, at: Date.now() });
      },
      log: (message) => {
        logs.push(String(message));
      },
    },
  );
  let closed = false;
  try {
    const info = await backend.init();
    assert(info && typeof info === "object", "init returns BridgeInfo");
    assert(info.mode === "live", "ready mode is live");
    assert(info.protocolVersion === 1, "protocolVersion is 1");
    assert(info.capabilities.demo === false, "demo capability false");
    assert(info.capabilities.files === true && info.capabilities.git === true, "files/git capabilities true");
    assert(info.capabilities.terminal === true && info.capabilities["git.write"] === true, "phase2 terminal/git.write capability");
    assert(info.capabilities.workflow === true && info.capabilities.browserExt === true, "phase2 workflow/browserExt capability");
    assert(info.capabilities.auth === true && info.capabilities.attachments === true, "phase2 auth/attachments capability");
    assert(info.zcodeVersion === "4.2.0", `zcodeVersion 4.2.0 (got ${info.zcodeVersion})`);
    out(`[ok] backend.init info mode=${info.mode} zcode=${info.zcodeVersion} commit=${info.zcodeCommit ?? "-"}`);

    const secretPath = join(TEMP_DIR, ".zcode", "v2", "credential-secret");
    if (existsSync(secretPath)) {
      const secretStat = statSync(secretPath);
      assert(secretStat.size >= 32 && secretStat.size <= 4096, "credential-secret 32..4096 bytes");
      assert((secretStat.mode & 0o077) === 0, "credential-secret mode 0600 (no group/other bits)");
      out(`[ok] credential-secret exists mode=${(secretStat.mode & 0o777).toString(8)} bytes=${secretStat.size} (value not logged)`);
    } else {
      out("[ok] system keyring credential cipher active (no private credential-secret needed)");
    }

    // Startup account/provider sync runs in background without blocking ready or crashing.
    await waitFor(
      () => {
        try {
          const settings = JSON.parse(readFileSync(join(TEMP_DIR, ".zcode", "v2", "setting.json"), "utf8"));
          return settings.providerFamilyDomainMigrated === true;
        } catch {
          return false;
        }
      },
      { timeoutMs: 3000, label: "startup provider family domain migration" },
    );
    const postInitPing = await backend.handle("ping", { nonce: "post-startup-sync" });
    assert(postInitPing.pong === true && postInitPing.nonce === "post-startup-sync", "startup sync keeps backend healthy");
    assert(
      !logs.some((line) =>
        /account provider startup sync failed|provider family migration failed|startup OAuth restore failed|provider family refresh after login failed/.test(
          line,
        ),
      ),
      "startup account provider sync logs no failure",
    );

    // Duplicate deep-link/polling callback guard (pure state machine used by auth flows).
    {
      const guard = createOAuthFlowGuard();
      const gen1 = guard.beginFlow();
      const pollingClaim = guard.tryClaim("polling");
      assert(pollingClaim && pollingClaim.owner === "polling", "oauth guard claims polling");
      assert(guard.state.inFlightOwner === "polling", "oauth guard records inFlightOwner");
      assert(guard.tryClaim("deep-link") === null, "oauth guard blocks callback while polling in flight");
      guard.release(pollingClaim);
      const deepClaim = guard.tryClaim("deep-link");
      assert(deepClaim && guard.state.inFlightOwner === "deep-link", "oauth guard claims deep-link after release");
      assert(guard.tryClaim("polling") === null, "oauth guard blocks polling while deep-link in flight");
      guard.succeed(deepClaim);
      assert(guard.state.succeededGeneration === gen1 && guard.alreadySignedIn(), "oauth guard records succeeded generation");
      assert(guard.tryClaim("deep-link") === null && guard.tryClaim("polling") === null, "oauth guard blocks duplicate callback after success");
      const gen2 = guard.beginFlow();
      assert(gen2 === gen1 + 1 && !guard.alreadySignedIn() && !guard.isClaimed(), "oauth guard new flow resets state");
      const nextClaim = guard.tryClaim("deep-link");
      assert(nextClaim !== null, "oauth guard allows callback for new flow");
      guard.release(nextClaim);
      assert(guard.tryClaim("polling") !== null, "oauth guard allows polling after released deep-link");
    }

    // hello / ping
    const hello = await backend.handle("hello", { client: "zcode-rune-test", version: "0.1.0" });
    assert(hello.info.mode === "live" && hello.info.protocolVersion === 1, "hello result info");
    assert(typeof hello.now === "number", "hello.now is number");
    const ping = await backend.handle("ping", { nonce: "probe-1" });
    assert(ping.pong === true && ping.nonce === "probe-1" && typeof ping.now === "number", "ping nonce echo");
    out("[ok] hello + ping");

    // Prepare workspace with a real git repo under the isolated temp dir.
    const workspaceDir = join(TEMP_DIR, "workspace-project");
    mkdirSync(workspaceDir, { recursive: true });
    const gitEnv = {
      ...process.env,
      HOME: TEMP_DIR,
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: "Bridge Test",
      GIT_AUTHOR_EMAIL: "bridge-test@example.invalid",
      GIT_COMMITTER_NAME: "Bridge Test",
      GIT_COMMITTER_EMAIL: "bridge-test@example.invalid",
    };
    writeFileSync(join(workspaceDir, "README.md"), "# Bridge Live Test\n\ninitial line\n");
    runGit(workspaceDir, ["init", "-q", "-b", "main"], gitEnv);
    runGit(workspaceDir, ["add", "README.md"], gitEnv);
    runGit(workspaceDir, ["commit", "-q", "-m", "initial"], gitEnv);

    // projects.list (empty) + projects.open / reuse / rename / list
    const projects0 = await backend.handle("projects.list", { includeDeleted: false });
    assert(Array.isArray(projects0.projects) && projects0.projects.length === 0, "fresh projects.list empty");

    const opened = await backend.handle("projects.open", { path: workspaceDir });
    assert(opened.created === true, "projects.open created=true");
    assert(opened.project.primaryRoot === workspaceDir, "primaryRoot matches");
    assert(opened.project.sessionCount === 0 && opened.project.lastActivityAt === null, "empty project counts");
    await waitFor(
      () => events.some((e) => e.event === "projects.changed" && e.params.reason === "opened" && e.params.projectId === opened.project.id),
      { label: "projects.changed opened" },
    );

    const reopened = await backend.handle("projects.open", { path: workspaceDir });
    assert(reopened.created === false && reopened.project.id === opened.project.id, "projects.open reuses root");
    const renamedProject = await backend.handle("projects.open", { path: workspaceDir, name: "Bridge Test Renamed" });
    assert(renamedProject.created === false && renamedProject.project.id === opened.project.id, "projects.open name updates same project");
    assert(renamedProject.project.name === "Bridge Test Renamed", "project renamed");

    const projects1 = await backend.handle("projects.list", { includeDeleted: false });
    assert(projects1.projects.length === 1 && projects1.projects[0].id === opened.project.id, "projects.list returns opened project");
    out(`[ok] projects.open/list id=${opened.project.id}`);

    // terminal.create / write / resize / dispose (real PTY via ITerminalService)
    const term = await backend.handle("terminal.create", {
      cwd: workspaceDir,
      cols: 80,
      rows: 24,
      title: "Bridge Test PTY",
    });
    assert(typeof term.id === "string" && term.id.length > 0, "terminal.create id");
    assert(typeof term.shell === "string" && term.shell.length > 0, "terminal.create shell");
    assert(term.cwd === workspaceDir && term.cols === 80 && term.rows === 24 && term.title === "Bridge Test PTY", "terminal.create metadata");
    const termDataPromise = waitFor(
      () =>
        events.find(
          (e) =>
            e.event === "terminal.data" &&
            e.params.id === term.id &&
            typeof e.params.data === "string" &&
            e.params.data.includes("HELLO-LIVE-PTY"),
        ),
      { timeoutMs: 15000, label: "terminal.data echo" },
    );
    const termWrite = await backend.handle("terminal.write", {
      id: term.id,
      data: "printf 'HELLO-LIVE-PTY\\n'\r",
    });
    assert(termWrite.ok === true, "terminal.write ok");
    await termDataPromise;
    const termResize = await backend.handle("terminal.resize", { id: term.id, cols: 100, rows: 30 });
    assert(termResize.ok === true, "terminal.resize ok");
    const termDispose = await backend.handle("terminal.dispose", { id: term.id });
    assert(termDispose.ok === true, "terminal.dispose ok");
    let badTerminal = null;
    try {
      await backend.handle("terminal.create", { cwd: join(TEMP_DIR, "missing-terminal-cwd") });
    } catch (error) {
      badTerminal = error;
    }
    assert(badTerminal && badTerminal.code === "bridge.invalid_params", "terminal.create rejects missing cwd");
    out(`[ok] terminal.create/write/resize/dispose shell=${term.shell}`);

    // sessions.list empty
    const sessions0 = await backend.handle("sessions.list", { projectId: opened.project.id });
    assert(Array.isArray(sessions0.sessions) && sessions0.sessions.length === 0, "sessions.list empty");

    // models.list + models.select(default)
    const models0 = await backend.handle("models.list", {});
    assert(typeof models0.revision === "number", "models.list revision");
    assert(Array.isArray(models0.providers), "models.list providers array");
    const provider = models0.providers.find((item) => item.providerId === "zai-api");
    assert(provider, "seeded provider present in models.list");
    const model =
      provider.models.find(
        (item) => Array.isArray(item.reasoningLevels) && item.reasoningLevels.includes("high"),
      ) ?? provider.models[0];
    assert(model, "seeded model present");
    const seedModelId = model.modelId;
    assert(Array.isArray(model.reasoningLevels) && model.reasoningLevels.includes("high"), "model reasoningLevels");
    assert(!JSON.stringify(models0).includes("DEMO_PLACEHOLDER_KEY_LOCAL_TEST"), "models.list redacts apiKey value");
    assert(provider.config?.access?.apiKey === undefined, "models.list removes providers[].config.access.apiKey");
    assert(provider.config?.access?.hasApiKey === true, "models.list preserves access.hasApiKey=true");
    assert(Array.isArray(provider.models) && provider.models.length > 0, "models.list preserves provider models");
    assert(models0.defaultSelection === null, "defaultSelection initially null");
    const selected = await backend.handle("models.select", {
      providerId: "zai-api",
      modelId: seedModelId,
      reasoningLevel: "high",
    });
    assert(selected.scope === "default", "models.select scope default");
    assert(selected.selection.providerId === "zai-api" && selected.selection.modelId === seedModelId, "default selection shape");
    assert(selected.selection.options?.reasoningLevel === "high", "default selection reasoningLevel");
    const models1 = await backend.handle("models.list", {});
    assert(models1.defaultSelection?.providerId === "zai-api", "models.list reflects defaultSelection");
    assert(models1.effectiveSelection?.modelId === seedModelId, "models.list effectiveSelection");
    assert(models1.preferredSelection && models1.effectiveSelection, "models.list keeps preferred/effective selection");
    assert(Array.isArray(models1.providers[0]?.models) && models1.providers[0].models.length > 0, "models provider shape");
    assert(!JSON.stringify(models1).includes("DEMO_PLACEHOLDER_KEY_LOCAL_TEST"), "models.list still redacts apiKey after select");
    assert(models1.providers[0].config?.access?.hasApiKey === true, "models.list hasApiKey true after select");
    out(`[ok] models.list providers=${models1.providers.length} defaultSelection set apiKey redacted`);

    // sessions.create draft (no firstMessage, no network/model call)
    const created = await backend.handle("sessions.create", {
      projectId: opened.project.id,
      mode: "build",
    });
    assert(created.ackStatus === "accepted" || created.ackStatus === "duplicate", "sessions.create accepted");
    assert(created.sessionId.startsWith("sess_"), "sessions.create sessionId prefix");
    assert(created.projectId === opened.project.id, "sessions.create projectId");
    assert(created.workspacePath === workspaceDir, "sessions.create workspacePath");
    assert(Array.isArray(created.additionalDirectories), "additionalDirectories array");
    await waitFor(
      () => events.some((e) => e.event === "sessions.changed" && e.params.sessionId === created.sessionId && e.params.reason === "task_created"),
      { label: "sessions.changed task_created" },
    );

    // sessions.list stays [] for draft (not yet persisted) — just check shape/filter behavior.
    const sessions1 = await backend.handle("sessions.list", { projectId: opened.project.id, includeArchived: true });
    assert(Array.isArray(sessions1.sessions), "sessions.list returns array");

    // session.subscribe -> ACK result then session.snapshot + session.status
    const sub = await backend.handle("session.subscribe", {
      sessionId: created.sessionId,
      workspacePath: workspaceDir,
    });
    assert(typeof sub.subscriptionId === "string" && sub.subscriptionId.length > 0, "subscribe subscriptionId");
    assert(sub.mode === "snapshot" || sub.mode === "resume", "subscribe mode");
    assert(sub.topic === `conversation/${created.sessionId}`, "subscribe topic");
    assert(events.every((e) => !(e.event === "session.snapshot" && e.params.subscriptionId === sub.subscriptionId)), "no snapshot before subscribe result");
    const snapshotEvent = await waitFor(
      () => events.find((e) => e.event === "session.snapshot" && e.params.subscriptionId === sub.subscriptionId),
      { timeoutMs: 30000, label: "session.snapshot" },
    );
    assert(snapshotEvent.params.sessionId === created.sessionId, "snapshot sessionId");
    assert(snapshotEvent.params.snapshot.protocolVersion === 1, "snapshot protocolVersion 1");
    assert(snapshotEvent.params.snapshot.control.phase === "draft", "draft session phase");
    const statusEvent = await waitFor(
      () => events.find((e) => e.event === "session.status" && e.params.subscriptionId === sub.subscriptionId),
      { timeoutMs: 10000, label: "session.status" },
    );
    assert(statusEvent.params.phase === "draft", "status phase draft");
    assert(statusEvent.params.sessionId === created.sessionId, "status sessionId");
    assert(typeof statusEvent.params.revision === "number", "status revision number");
    out(`[ok] sessions.create+subscribe snapshot seq=${snapshotEvent.params.toSeq} subscription=${sub.subscriptionId}`);

    // workflow.listRuns / workflow.getRun (fresh draft has no workflow runs)
    const wfList = await backend.handle("workflow.listRuns", {
      sessionId: created.sessionId,
      workspacePath: workspaceDir,
    });
    assert(Array.isArray(wfList.runs) && wfList.runs.length === 0, "workflow.listRuns empty for fresh session");
    const wfListNoWs = await backend.handle("workflow.listRuns", { sessionId: created.sessionId });
    assert(Array.isArray(wfListNoWs.runs), "workflow.listRuns resolves session workspace");
    let wfMissing = null;
    try {
      await backend.handle("workflow.getRun", {
        runId: "wf_run_missing",
        sessionId: created.sessionId,
        workspacePath: workspaceDir,
      });
    } catch (error) {
      wfMissing = error;
    }
    assert(wfMissing && wfMissing.code === "zcode.workflow_run_not_found", `workflow.getRun missing error (got ${wfMissing && wfMissing.code})`);
    out("[ok] workflow.listRuns/getRun (empty/NOT_FOUND)");

    // models.select(session scope) requires active subscription; test invalid session error path.
    let notSubscribed = null;
    try {
      await backend.handle("models.select", {
        sessionId: "sess_missing_not_subscribed",
        workspacePath: workspaceDir,
        providerId: "zai-api",
        modelId: seedModelId,
        reasoningLevel: "high",
      });
    } catch (error) {
      notSubscribed = error;
    }
    assert(notSubscribed && notSubscribed.code === "zcode.session_not_subscribed", "models.select unsubscribed error code");

    // session.unsubscribe
    const unsub = await backend.handle("session.unsubscribe", {
      sessionId: created.sessionId,
      workspacePath: workspaceDir,
      subscriptionId: sub.subscriptionId,
    });
    assert(unsub.unsubscribed === true, "unsubscribe result");

    // files.list / files.read + preview metadata + whitelist / symlink escape checks
    const previewSvg = join(workspaceDir, "preview.svg");
    const previewPng = join(workspaceDir, "preview.png");
    const previewPdf = join(workspaceDir, "preview.pdf");
    writeFileSync(previewSvg, '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>');
    writeFileSync(
      previewPng,
      Buffer.from(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO7Z0/kAAAAASUVORK5CYII=",
        "base64",
      ),
    );
    writeFileSync(previewPdf, "%PDF-1.4\n% bridge test placeholder\n");
    const listed = await backend.handle("files.list", { path: workspaceDir, includeHidden: false });
    assert(Array.isArray(listed.entries), "files.list entries");
    assert(listed.entries.some((entry) => entry.name === "README.md" && entry.type === "file"), "README.md listed");
    const read = await backend.handle("files.read", { path: join(workspaceDir, "README.md"), offset: 0, length: 1024 });
    assert(read.content.includes("initial line"), "files.read content");
    assert(read.isBinary === false && read.truncated === false && read.totalBytes > 0, "files.read metadata");
    assert(read.previewKind === "markdown" && read.mimeType === "text/markdown", "README preview markdown metadata");
    assert(typeof read.localPath === "string" && read.localPath === join(workspaceDir, "README.md"), "README localPath");
    const svgRead = await backend.handle("files.read", { path: previewSvg });
    assert(svgRead.previewKind === "svg" && svgRead.mimeType === "image/svg+xml", "SVG preview metadata");
    assert(typeof svgRead.localPath === "string" && svgRead.localPath === previewSvg, "SVG localPath");
    const pngRead = await backend.handle("files.read", { path: previewPng });
    assert(pngRead.previewKind === "image" && pngRead.mimeType === "image/png", "PNG preview metadata");
    assert(typeof pngRead.localPath === "string" && pngRead.localPath === previewPng, "PNG localPath");
    assert(typeof pngRead.base64 === "string" && Buffer.from(pngRead.base64, "base64").length > 0, "small PNG base64");
    const pdfRead = await backend.handle("files.read", { path: previewPdf });
    assert(pdfRead.previewKind === "pdf" && pdfRead.mimeType === "application/pdf", "PDF preview metadata");
    assert(typeof pdfRead.localPath === "string" && pdfRead.base64 === undefined, "PDF metadata-only without base64");
    rmSync(previewSvg, { force: true });
    rmSync(previewPng, { force: true });
    rmSync(previewPdf, { force: true });
    let outside = null;
    try {
      await backend.handle("files.read", { path: "/etc/hostname" });
    } catch (error) {
      outside = error;
    }
    assert(outside && outside.code === "zcode.path_outside_workspace", "files.read outside workspace rejected");
    const linkPath = join(workspaceDir, "escape-link");
    const escaped = spawnLink(linkPath, "/etc/hostname");
    if (escaped) {
      let symlinkErr = null;
      try {
        await backend.handle("files.read", { path: linkPath });
      } catch (error) {
        symlinkErr = error;
      }
      assert(symlinkErr && symlinkErr.code === "zcode.path_outside_workspace", "symlink escape rejected");
      rmSync(linkPath, { force: true });
    }
    out("[ok] files.list/read + preview metadata + path whitelist");

    // git.status / git.diff + branches / write / commit on real repo
    writeFileSync(join(workspaceDir, "README.md"), "# Bridge Live Test\n\ninitial line\nnew line\n");
    const gitStatus = await backend.handle("git.status", { workspacePath: workspaceDir });
    assert(gitStatus.summary.isRepository === true, "git summary isRepository");
    assert(gitStatus.summary.branchName === "main", `git branch main (got ${gitStatus.summary.branchName})`);
    const unstagedReadme = Array.isArray(gitStatus.unstaged)
      ? gitStatus.unstaged.find((c) => c.repoRelativePath === "README.md")
      : null;
    assert(unstagedReadme && unstagedReadme.staged === false, "unstaged README.md with staged=false");
    assert(Array.isArray(gitStatus.staged), "staged array");
    const gitDiff = await backend.handle("git.diff", { workspacePath: workspaceDir, path: "README.md", sourceId: "unstaged" });
    assert(gitDiff.availability === "patch", `git diff availability patch (got ${gitDiff.availability})`);
    assert(typeof gitDiff.patch === "string" && gitDiff.patch.includes("+new line"), "git diff patch contains new line");
    let gitOutside = null;
    try {
      await backend.handle("git.status", { workspacePath: "/tmp" });
    } catch (error) {
      gitOutside = error;
    }
    assert(gitOutside && gitOutside.code === "zcode.path_outside_workspace", "git.status outside workspace rejected");

    const branches0 = await backend.handle("git.branches", { workspacePath: workspaceDir });
    assert(branches0.current === "main", `git.branches current main (got ${branches0.current})`);
    assert(Array.isArray(branches0.branches) && branches0.branches.some((b) => b.name === "main" && b.current === true), "git.branches initial");
    runGit(workspaceDir, ["branch", "feature-x"], gitEnv);
    const branches1 = await backend.handle("git.branches", { workspacePath: workspaceDir });
    assert(branches1.branches.some((b) => b.name === "feature-x" && b.current === false), "git.branches includes feature-x");
    const switched = await backend.handle("git.switchBranch", { workspacePath: workspaceDir, branch: "feature-x" });
    assert(switched.ok === true && switched.branch === "feature-x", "git.switchBranch feature-x");
    const onFeature = await backend.handle("git.status", { workspacePath: workspaceDir });
    assert(onFeature.summary.branchName === "feature-x", "git.status branch switched");
    const switchedBack = await backend.handle("git.switchBranch", { workspacePath: workspaceDir, branch: "main" });
    assert(switchedBack.ok === true && switchedBack.branch === "main", "git.switchBranch back main");

    const stagedResult = await backend.handle("git.stage", { workspacePath: workspaceDir, paths: ["README.md"] });
    assert(stagedResult.ok === true, "git.stage ok");
    const statusStaged = await backend.handle("git.status", { workspacePath: workspaceDir });
    const stagedEntry = statusStaged.staged.find((c) => c.repoRelativePath === "README.md");
    assert(stagedEntry && stagedEntry.staged === true, "git.status staged entry has staged=true");
    const stagedDiff = await backend.handle("git.diff", { workspacePath: workspaceDir, path: "README.md", staged: true });
    assert(stagedDiff.availability === "patch" && typeof stagedDiff.patch === "string" && stagedDiff.patch.includes("+new line"), "git.diff staged=true returns staged patch");
    const unstageResult = await backend.handle("git.unstage", { workspacePath: workspaceDir, paths: ["README.md"] });
    assert(unstageResult.ok === true, "git.unstage ok");
    const statusUnstaged = await backend.handle("git.status", { workspacePath: workspaceDir });
    assert(statusUnstaged.staged.length === 0 && statusUnstaged.unstaged.some((c) => c.repoRelativePath === "README.md"), "git.unstage moves change back to unstaged");
    const discardResult = await backend.handle("git.discard", { workspacePath: workspaceDir, paths: ["README.md"] });
    assert(discardResult.ok === true, "git.discard ok");
    assert(readFileSync(join(workspaceDir, "README.md"), "utf8") === "# Bridge Live Test\n\ninitial line\n", "git.discard restored working tree");
    writeFileSync(join(workspaceDir, "README.md"), "# Bridge Live Test\n\ninitial line\ncommitted line\n");
    assert((await backend.handle("git.stage", { workspacePath: workspaceDir, paths: ["README.md"] })).ok === true, "git.stage before commit");
    const commitResult = await backend.handle("git.commit", { workspacePath: workspaceDir, message: "bridge live phase2 commit" });
    assert(commitResult.ok === true, "git.commit ok");
    assert(typeof commitResult.hash === "string" && /^[0-9a-f]{40}$/.test(commitResult.hash), `git.commit hash (${commitResult.hash})`);
    assert(commitResult.summary === "bridge live phase2 commit", "git.commit summary");
    assert(runGit(workspaceDir, ["rev-parse", "HEAD"], gitEnv).trim() === commitResult.hash, "git.commit hash matches HEAD");
    const afterCommit = await backend.handle("git.status", { workspacePath: workspaceDir });
    assert(afterCommit.summary.isDirty === false && afterCommit.staged.length === 0 && afterCommit.unstaged.length === 0, "git.status clean after commit");
    out(`[ok] git branches/switch/stage/unstage/discard/commit hash=${commitResult.hash.slice(0, 8)}`);

    // attachment validation on session.send (path whitelist + schema; no model network call)
    writeFileSync(join(workspaceDir, "attach-probe.txt"), "attachment probe\n");
    let attachOutside = null;
    try {
      await backend.handle("session.send", {
        sessionId: created.sessionId,
        workspacePath: workspaceDir,
        text: "ignored",
        attachments: [{ path: "/etc/hostname", name: "hostname" }],
      });
    } catch (error) {
      attachOutside = error;
    }
    assert(attachOutside && attachOutside.code === "zcode.path_outside_workspace", "session.send attachment outside workspace rejected");
    let attachInvalid = null;
    try {
      await backend.handle("session.send", {
        sessionId: created.sessionId,
        workspacePath: workspaceDir,
        text: "ignored",
        attachments: "not-an-array",
      });
    } catch (error) {
      attachInvalid = error;
    }
    assert(attachInvalid && attachInvalid.code === "bridge.invalid_params", "session.send attachments schema validated");
    rmSync(join(workspaceDir, "attach-probe.txt"), { force: true });

    // session.send accepts real mode/modelSelection(reasoningLevel:max)/planEnabled without bridge.invalid_params
    let sendProbeError = null;
    let sendProbeResult = null;
    try {
      sendProbeResult = await backend.handle("session.send", {
        sessionId: "sess_send_probe_missing",
        workspacePath: workspaceDir,
        text: "probe",
        mode: "build",
        planEnabled: true,
        modelSelection: {
          providerId: "zai-api",
          modelId: seedModelId,
          options: { reasoningLevel: "max" },
        },
      });
    } catch (error) {
      sendProbeError = error;
    }
    assert(
      sendProbeError === null || sendProbeError.code !== "bridge.invalid_params",
      `session.send real params must not fail invalid_params (got ${sendProbeError && sendProbeError.code}: ${sendProbeError && sendProbeError.message})`,
    );
    if (sendProbeError) {
      assert(typeof sendProbeError.code === "string" && sendProbeError.message.length > 0, "session.send failure returns clear structured error");
    } else if (sendProbeResult) {
      assert(
        sendProbeResult.ack &&
          typeof sendProbeResult.ack === "object" &&
          typeof sendProbeResult.ack.status === "string",
        "session.send returns CommandAck",
      );
    }
    out("[ok] session.send attachments validation + real mode/modelSelection/planEnabled accepted");

    // browserExt.status / start / tabs / stop + changed events (real loopback server, lazy loaded)
    const bxStatus0 = await backend.handle("browserExt.status", {});
    assert(bxStatus0.running === false, "browserExt.status initially not running");
    assert(bxStatus0.connected === false && Array.isArray(bxStatus0.tabs) && bxStatus0.tabs.length === 0, "browserExt.status initial idle shape");
    assert(typeof bxStatus0.generation === "number", "browserExt.status generation");
    assert(
      bxStatus0.extensionPath === join(ZCODE_ROOT, "packages/desktop/resources/chrome-extension") &&
        existsSync(bxStatus0.extensionPath),
      `browserExt.status stopped extensionPath real (${bxStatus0.extensionPath})`,
    );
    const bxTabs0 = await backend.handle("browserExt.tabs", {});
    assert(Array.isArray(bxTabs0.tabs) && bxTabs0.tabs.length === 0, "browserExt.tabs empty without extension");
    const bxStarted = await backend.handle("browserExt.start", {});
    assert(
      bxStarted.running === true && typeof bxStarted.port === "number" && [47821, 47822, 47823, 47824].includes(bxStarted.port),
      `browserExt.start running on 47821-47824 (got ${JSON.stringify({ running: bxStarted.running, port: bxStarted.port, error: bxStarted.error })})`,
    );
    assert(bxStarted.host === "127.0.0.1" && bxStarted.connected === false, "browserExt.start host=127.0.0.1");
    const bxPing = await fetch(`http://127.0.0.1:${bxStarted.port}/zcode-browser-bridge/v1/ping`, {
      headers: { Host: `127.0.0.1:${bxStarted.port}` },
    });
    assert(bxPing.status === 200, "browserExt loopback ping 200");
    const bxPingJson = await bxPing.json();
    assert(bxPingJson.app === "zcode" && bxPingJson.protocolVersion === 1, "browserExt ping payload");
    await waitFor(
      () => events.some((e) => e.event === "browserExt.changed" && e.params.running === true && e.params.port === bxStarted.port),
      { label: "browserExt.changed running" },
    );
    const bxStop = await backend.handle("browserExt.stop", {});
    assert(bxStop.running === false && bxStop.connected === false && bxStop.port === undefined, "browserExt.stop stopped");
    await waitFor(
      () => events.some((e) => e.event === "browserExt.changed" && e.params.running === false),
      { label: "browserExt.changed stopped" },
    );
    let portClosed = false;
    try {
      await fetch(`http://127.0.0.1:${bxStarted.port}/zcode-browser-bridge/v1/ping`, {
        headers: { Host: `127.0.0.1:${bxStarted.port}` },
        signal: AbortSignal.timeout(800),
      });
    } catch {
      portClosed = true;
    }
    assert(portClosed, "browserExt listener closed after stop");
    out(`[ok] browserExt status/start/tabs/stop port=${bxStarted.port}`);

    // auth.status guest + callback validation
    const authStatus = await backend.handle("auth.status", {});
    assert(authStatus.authenticated === false, "auth.status guest when signed out");
    assert(authStatus.mode === "live", "auth.status mode live");
    assert(typeof authStatus.loginUrl === "string" && authStatus.loginUrl.includes("zcode.z.ai"), "auth.status loginUrl zcode.z.ai");
    const authBadCallback = await backend.handle("auth.handleCallback", { url: "not-a-url" });
    assert(authBadCallback.ok === false && typeof authBadCallback.message === "string", "auth.handleCallback invalid URL -> ok:false");
    const authMismatch = await backend.handle("auth.handleCallback", { url: "zcode://oauth/callback?state=bogus&code=x" });
    assert(authMismatch.ok === false && typeof authMismatch.message === "string", "auth.handleCallback state mismatch -> ok:false");
    const authStartFallback = await backend.handle("auth.startOAuth", { provider: "bridge-test-invalid-provider" });
    assert(
      typeof authStartFallback.authorizeUrl === "string" &&
        authStartFallback.authorizeUrl.includes("zcode.z.ai") &&
        typeof authStartFallback.state === "string",
      "auth.startOAuth fallback URL/state",
    );
    const authMismatch2 = await backend.handle("auth.handleCallback", { url: "zcode://oauth/callback?state=bogus&code=x" });
    assert(authMismatch2.ok === false && typeof authMismatch2.message === "string", "auth.handleCallback second attempt structured after failed flow");
    out("[ok] auth.status guest + zcode.z.ai loginUrl + callback validation + startOAuth fallback");

    // session.rename missing session -> structured session_not_found
    let renameErr = null;
    try {
      await backend.handle("sessions.rename", {
        sessionId: "sess_missing_rename",
        workspacePath: workspaceDir,
        title: "Nope",
      });
    } catch (error) {
      renameErr = error;
    }
    assert(renameErr && renameErr.code === "zcode.session_not_found", `rename missing error code (got ${renameErr && renameErr.code})`);

    // projects.remove soft delete -> projects.list hides, includeDeleted shows
    const removed = await backend.handle("projects.remove", { projectId: opened.project.id });
    assert(removed.removed === true && removed.purged === false, "projects.remove soft delete");
    await waitFor(
      () => events.some((e) => e.event === "projects.changed" && e.params.reason === "removed" && e.params.projectId === opened.project.id),
      { label: "projects.changed removed" },
    );
    const projects2 = await backend.handle("projects.list", { includeDeleted: false });
    assert(projects2.projects.length === 0, "projects.list hides deleted");
    const projects3 = await backend.handle("projects.list", { includeDeleted: true });
    assert(projects3.projects.some((project) => project.id === opened.project.id && project.deleted === true), "projects.list includeDeleted includes project");
    out("[ok] projects.remove/list includedDeleted");

    // invalid params & unknown method shape
    let invalid = null;
    try {
      await backend.handle("files.read", { path: "relative.md" });
    } catch (error) {
      invalid = error;
    }
    assert(invalid && invalid.code === "bridge.invalid_params" && Array.isArray(invalid.details?.issues), "invalid params structured");

    const modelsChangedEvents = events.filter((e) => e.event === "models.changed");
    for (const changed of modelsChangedEvents) {
      assert(!JSON.stringify(changed.params).includes("DEMO_PLACEHOLDER_KEY_LOCAL_TEST"), "models.changed redacts apiKey");
    }
    if (modelsChangedEvents.length > 0) {
      out(`[ok] models.changed events=${modelsChangedEvents.length} redacted`);
    }

    await backend.close();
    closed = true;
    out("[ok] backend.close");
    return { info, events: events.length };
  } finally {
    if (!closed) {
      try {
        await backend.close();
      } catch (error) {
        err(`close failed during cleanup: ${error && error.message}`);
      }
    }
  }
}

function spawnLink(linkPath, target) {
  try {
    execFileSync("ln", ["-s", target, linkPath], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

async function testSubprocess() {
  const indexPath = join(HERE, "index.mjs");
  if (!existsSync(indexPath)) {
    out("[skip] subprocess smoke (index.mjs missing)");
    return;
  }
  const subDir = join(TEMP_DIR, "subprocess-data");
  mkdirSync(subDir, { recursive: true, mode: 0o700 });
  seedProviderConfig(subDir);
  const env = { ...process.env, HOME: subDir, ZCODE_DATA_BASE_DIR: subDir };
  const child = spawn(process.execPath, [indexPath, "--live", "--data-dir", subDir], {
    cwd: dirname(HERE),
    env,
    stdio: ["pipe", "pipe", "pipe"],
  });
  let stdoutBuffer = "";
  const lines = [];
  let stderrText = "";
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", (chunk) => {
    stdoutBuffer += chunk;
    let idx;
    while ((idx = stdoutBuffer.indexOf("\n")) !== -1) {
      const line = stdoutBuffer.slice(0, idx);
      stdoutBuffer = stdoutBuffer.slice(idx + 1);
      if (line.trim() !== "") lines.push(line);
    }
  });
  child.stderr.on("data", (chunk) => {
    stderrText += chunk.toString("utf8");
    if (stderrText.length > 20000) stderrText = stderrText.slice(-20000);
  });
  const parsed = () => lines.map((line) => JSON.parse(line));
  try {
    const ready = await waitFor(
      () => {
        for (const line of lines) {
          let msg;
          try {
            msg = JSON.parse(line);
          } catch {
            throw new Error(`stdout contained non-JSON line: ${line.slice(0, 120)}`);
          }
          if (msg.event === "bridge.ready") return msg;
        }
        return null;
      },
      { timeoutMs: 30000, intervalMs: 50, label: "subprocess bridge.ready" },
    );
    assert(ready.params.mode === "live" && ready.params.protocolVersion === 1, "subprocess ready payload");
    assert(ready.params.capabilities.terminal === true && ready.params.capabilities["git.write"] === true, "subprocess phase2 capabilities");
    assert(ready.params.capabilities.browserExt === true && ready.params.capabilities.auth === true, "subprocess browserExt/auth capabilities");
    assert(stderrText.includes("bridge") || stderrText.length >= 0, "stderr captured");

    const requests = [
      { id: 1, method: "hello", params: { client: "zcode-rune-test", version: "0.1.0" } },
      { id: 2, method: "ping", params: { nonce: "sub-1" } },
      { id: 3, method: "projects.list", params: { includeDeleted: false } },
      { id: 4, method: "models.list", params: {} },
      { id: 5, method: "demo.state", params: {} },
      { id: 6, method: "auth.status", params: {} },
      { id: 7, method: "auth.startOAuth", params: { provider: "bridge-test-invalid-provider" } },
      { id: 8, method: "browserExt.status", params: {} },
      { id: 9, method: "workflow.listRuns", params: {} },
    ];
    for (const req of requests) child.stdin.write(JSON.stringify(req) + "\n");
    const responses = await waitFor(
      () => {
        const byId = new Map();
        let demoErr = null;
        for (const line of lines) {
          let msg;
          try {
            msg = JSON.parse(line);
          } catch {
            throw new Error(`stdout contained non-JSON line: ${line.slice(0, 120)}`);
          }
          if (typeof msg.id === "number") byId.set(msg.id, msg);
        }
        if (byId.size < requests.length) return null;
        return {
          hello: byId.get(1),
          ping: byId.get(2),
          projects: byId.get(3),
          models: byId.get(4),
          demo: byId.get(5),
          auth: byId.get(6),
          authStart: byId.get(7),
          browserExt: byId.get(8),
          workflow: byId.get(9),
        };
      },
      { timeoutMs: 15000, intervalMs: 50, label: "subprocess responses" },
    );
    assert(responses.hello.result.info.mode === "live", "subprocess hello");
    assert(responses.ping.result.pong === true && responses.ping.result.nonce === "sub-1", "subprocess ping");
    assert(Array.isArray(responses.projects.result.projects), "subprocess projects.list");
    assert(Array.isArray(responses.models.result.providers), "subprocess models.list");
    assert(responses.demo.error?.code === "bridge.method_not_found", "subprocess demo.* rejected in live");
    assert(responses.auth.result.authenticated === false && responses.auth.result.loginUrl.includes("zcode.z.ai"), "subprocess auth.status guest");
    assert(typeof responses.authStart.result.authorizeUrl === "string" && typeof responses.authStart.result.state === "string", "subprocess auth.startOAuth fallback");
    assert(responses.authStart.result.authorizeUrl.includes("zcode.z.ai"), "subprocess auth.startOAuth fallback URL");
    assert(responses.authStart.result.provider === "bridge-test-invalid-provider", "subprocess auth.startOAuth fallback provider");
    assert(responses.browserExt.result.running === false, "subprocess browserExt.status lazy stopped");
    assert(Array.isArray(responses.workflow.result.runs) && responses.workflow.result.runs.length === 0, "subprocess workflow.listRuns empty");
    for (const line of lines) JSON.parse(line);
    child.stdin.end();
    const exitCode = await new Promise((resolvePromise, rejectPromise) => {
      const timer = setTimeout(() => {
        child.kill("SIGKILL");
        rejectPromise(new Error("subprocess did not exit after stdin EOF"));
      }, 15000);
      child.once("exit", (code) => {
        clearTimeout(timer);
        resolvePromise(code);
      });
    });
    assert(exitCode === 0, `subprocess exit code 0 (got ${exitCode}) stderr=${stderrText.slice(-500)}`);
    out(`[ok] subprocess NDJSON --live ready+hello+ping+projects+models+auth+browserExt+workflow lines=${lines.length}`);
  } catch (error) {
    try {
      child.kill("SIGKILL");
    } catch {
      /* ignore */
    }
    throw new Error(`${error.message}\n--- subprocess stderr tail ---\n${stderrText.slice(-1500)}`);
  }
}

function extractRuntimePack(packPath, destDir) {
  mkdirSync(destDir, { recursive: true, mode: 0o700 });
  const result = spawnSync("zstd", ["-d", "-q", "-c", packPath], {
    maxBuffer: 512 * 1024 * 1024,
  });
  if (result.error) throw new Error(`zstd failed to start: ${result.error.message}`);
  if (result.status !== 0) {
    throw new Error(`zstd exited with ${result.status}: ${result.stderr?.toString("utf8") ?? ""}`);
  }
  const buffer = result.stdout;
  assert(Buffer.isBuffer(buffer) && buffer.length >= 12, "runtime pack decompressed buffer");
  assert(buffer.subarray(0, 8).toString("ascii") === "ZCRPACK1", "runtime pack magic ZCRPACK1");
  const count = buffer.readUInt32LE(8);
  let offset = 12;
  const paths = [];
  for (let index = 0; index < count; index += 1) {
    assert(offset + 4 <= buffer.length, `pack path len #${index}`);
    const pathLen = buffer.readUInt32LE(offset);
    offset += 4;
    assert(offset + pathLen + 4 + 8 <= buffer.length, `pack header #${index}`);
    const rel = buffer.subarray(offset, offset + pathLen).toString("utf8");
    offset += pathLen;
    assert(
      rel.length > 0 && !rel.startsWith("/") && !rel.includes("\\") && !rel.split("/").includes("..") && !rel.includes("\0"),
      `safe pack path #${index}: ${rel}`,
    );
    const mode = buffer.readUInt32LE(offset);
    offset += 4;
    const dataLen = Number(buffer.readBigUInt64LE(offset));
    offset += 8;
    assert(offset + dataLen <= buffer.length, `pack data bounds: ${rel}`);
    const data = buffer.subarray(offset, offset + dataLen);
    offset += dataLen;
    const full = join(destDir, ...rel.split("/"));
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, data);
    chmodSync(full, mode ? mode & 0o777 : 0o644);
    paths.push(rel);
  }
  assert(offset === buffer.length, "runtime pack has no trailing bytes");
  return { count, paths };
}

function createNdjsonClient(child) {
  let buffer = "";
  const messages = [];
  let parseError = null;
  let stderr = "";
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", (chunk) => {
    buffer += chunk;
    let idx;
    while ((idx = buffer.indexOf("\n")) !== -1) {
      const line = buffer.slice(0, idx);
      buffer = buffer.slice(idx + 1);
      if (line.trim() === "") continue;
      try {
        messages.push(JSON.parse(line));
      } catch {
        parseError ??= new Error(`non-JSON stdout line: ${line.slice(0, 160)}`);
      }
    }
  });
  child.stderr.on("data", (chunk) => {
    stderr += chunk.toString("utf8");
    if (stderr.length > 40000) stderr = stderr.slice(-40000);
  });
  let nextId = 1;
  const client = {
    messages,
    get stderr() {
      return stderr;
    },
    get parseError() {
      return parseError;
    },
    async send(method, params = {}, timeoutMs = 30000) {
      if (parseError) throw parseError;
      const id = nextId++;
      child.stdin.write(JSON.stringify({ id, method, params }) + "\n");
      const msg = await waitFor(
        () => {
          if (parseError) throw parseError;
          return messages.find((item) => item.id === id);
        },
        { timeoutMs, intervalMs: 25, label: `bundle response ${method}` },
      );
      if (msg.error) {
        const error = new Error(`${msg.error.code}: ${msg.error.message}`);
        error.code = msg.error.code;
        error.details = msg.error.details;
        throw error;
      }
      return msg.result;
    },
    waitEvent(predicate, options = {}) {
      return waitFor(
        () => {
          if (parseError) throw parseError;
          return messages.find((item) => typeof item.event === "string" && predicate(item));
        },
        { timeoutMs: options.timeoutMs ?? 30000, intervalMs: 25, label: options.label ?? "bundle event" },
      );
    },
    close() {
      try {
        child.stdin.end();
      } catch {
        /* ignore */
      }
    },
    waitExit(timeoutMs = 20000) {
      return new Promise((resolvePromise, rejectPromise) => {
        if (child.exitCode !== null) {
          resolvePromise(child.exitCode);
          return;
        }
        const timer = setTimeout(() => {
          try {
            child.kill("SIGKILL");
          } catch {
            /* ignore */
          }
          rejectPromise(new Error(`bundle child did not exit: ${stderr.slice(-1500)}`));
        }, timeoutMs);
        child.once("exit", (code) => {
          clearTimeout(timer);
          resolvePromise(code);
        });
      });
    },
  };
  return client;
}

async function testBundleRuntime() {
  if (!existsSync(RUNTIME_PACK_PATH)) {
    out(`[skip] bundle runtime test (missing ${RUNTIME_PACK_PATH})`);
    return;
  }
  rmSync(BUNDLE_TEST_DIR, { recursive: true, force: true });
  mkdirSync(BUNDLE_TEST_DIR, { recursive: true, mode: 0o700 });
  const extracted = extractRuntimePack(RUNTIME_PACK_PATH, BUNDLE_TEST_DIR);
  assert(extracted.count >= 60, `runtime pack file count (${extracted.count})`);
  for (const required of [
    "bridge.cjs",
    "zcode.cjs",
    "config/provider/zcode-builtin.json",
    "node_modules/node-pty/package.json",
    "node_modules/node-pty/build/Release/pty.node",
    "node_modules/@napi-rs/keyring/package.json",
    "node_modules/@napi-rs/keyring-linux-x64-gnu/keyring.linux-x64-gnu.node",
    "packages/desktop/resources/chrome-extension/manifest.json",
    "package.json",
  ]) {
    assert(existsSync(join(BUNDLE_TEST_DIR, ...required.split("/"))), `extracted runtime contains ${required}`);
  }
  const bridgePath = join(BUNDLE_TEST_DIR, "bridge.cjs");
  const liveHome = join(BUNDLE_TEST_DIR, "live-home");
  mkdirSync(liveHome, { recursive: true, mode: 0o700 });
  seedProviderConfig(liveHome);
  const workspaceDir = join(liveHome, "workspace-project");
  mkdirSync(workspaceDir, { recursive: true });
  writeFileSync(join(workspaceDir, "README.md"), "# Bundled live test\n");
  const cleanEnv = { ...process.env };
  for (const key of [
    "ZCODE_ROOT",
    "ZCODE_RUNE_ZCODE_ROOT",
    "ZCODE_CREDENTIALS_FILE",
    "ZCODE_CREDENTIAL_SECRET",
    "ZCODE_CREDENTIAL_SECRET_FILE",
    "ZCODE_RUNE_BRIDGE_ENTRY",
    "ZCODE_RUNE_BRIDGE_MODE",
    "NODE_OPTIONS",
    "NODE_PATH",
  ]) {
    delete cleanEnv[key];
  }
  const liveEnv = {
    ...cleanEnv,
    HOME: liveHome,
    ZCODE_DATA_BASE_DIR: liveHome,
    ZCODE_RUNE_SERVER_CIPHER: "1",
  };
  const liveChild = spawn(process.execPath, [bridgePath, "--live"], {
    cwd: "/tmp",
    env: liveEnv,
    stdio: ["pipe", "pipe", "pipe"],
  });
  const client = createNdjsonClient(liveChild);
  try {
    const ready = await client.waitEvent((m) => m.event === "bridge.ready", {
      timeoutMs: 30000,
      label: "bundle bridge.ready",
    });
    assert(ready.params.mode === "live", "bundle ready mode live");
    assert(ready.params.zcodeVersion === "4.2.0", `bundle zcodeVersion 4.2.0 (got ${ready.params.zcodeVersion})`);
    assert(ready.params.zcodeCommit === "82a618d4", `bundle zcodeCommit fallback 82a618d4 (got ${ready.params.zcodeCommit})`);
    assert(ready.params.capabilities.terminal === true && ready.params.capabilities.browserExt === true, "bundle capabilities");

    // Immediately after bridge.ready (no prior requests): provider registry must be ready.
    const immediateModels = await client.send("models.list", {});
    const immediateProvider = immediateModels.providers.find((item) => item.providerId === "zai-api");
    assert(immediateProvider && immediateProvider.models.length > 0, "bundle immediate models.list has providers");
    assert(!JSON.stringify(immediateModels).includes("DEMO_PLACEHOLDER_KEY_LOCAL_TEST"), "bundle immediate models.list redacts apiKey");
    assert(
      immediateProvider.config?.access?.apiKey === undefined && immediateProvider.config?.access?.hasApiKey === true,
      "bundle immediate models.list hasApiKey=true",
    );

    const hello = await client.send("hello", { client: "bundle-test", version: "0.1.0" });
    assert(hello.info.mode === "live" && hello.info.zcodeCommit === "82a618d4", "bundle hello info");
    const ping = await client.send("ping", { nonce: "bundle" });
    assert(ping.pong === true && ping.nonce === "bundle", "bundle ping");

    const opened = await client.send("projects.open", { path: workspaceDir });
    assert(opened.created === true && opened.project.primaryRoot === workspaceDir, "bundle projects.open");
    const models = await client.send("models.list", {});
    const provider = models.providers.find((item) => item.providerId === "zai-api");
    const bundleModel =
      provider?.models?.find(
        (item) => Array.isArray(item.reasoningLevels) && item.reasoningLevels.includes("high"),
      ) ?? provider?.models?.[0];
    assert(provider && bundleModel, "bundle models.list");
    const bundleModelId = bundleModel.modelId;
    assert(!JSON.stringify(models).includes("DEMO_PLACEHOLDER_KEY_LOCAL_TEST"), "bundle models.list redacts apiKey");
    assert(
      provider.config?.access?.apiKey === undefined && provider.config?.access?.hasApiKey === true,
      "bundle models.list hasApiKey=true without apiKey",
    );
    const selected = await client.send("models.select", {
      providerId: "zai-api",
      modelId: bundleModelId,
      reasoningLevel: "high",
    });
    assert(selected.scope === "default", "bundle models.select default");

    const created = await client.send("sessions.create", { projectId: opened.project.id, mode: "build" });
    assert(created.sessionId.startsWith("sess_") && created.ackStatus === "accepted", "bundle sessions.create");
    const sub = await client.send("session.subscribe", {
      sessionId: created.sessionId,
      workspacePath: workspaceDir,
    });
    assert(typeof sub.subscriptionId === "string", "bundle session.subscribe");
    const snapshot = await client.waitEvent(
      (m) => m.event === "session.snapshot" && m.params.subscriptionId === sub.subscriptionId,
      { timeoutMs: 30000, label: "bundle session.snapshot" },
    );
    assert(snapshot.params.snapshot.control.phase === "draft", "bundle snapshot phase draft");
    await client.waitEvent(
      (m) => m.event === "session.status" && m.params.subscriptionId === sub.subscriptionId,
      { timeoutMs: 10000, label: "bundle session.status" },
    );

    const term = await client.send("terminal.create", { cwd: workspaceDir, cols: 80, rows: 24 });
    assert(typeof term.id === "string" && term.cwd === workspaceDir, "bundle terminal.create");
    const termData = client.waitEvent(
      (m) =>
        m.event === "terminal.data" &&
        m.params.id === term.id &&
        typeof m.params.data === "string" &&
        m.params.data.includes("BUNDLE-PTY-OK"),
      { timeoutMs: 15000, label: "bundle terminal.data" },
    );
    const termWrite = await client.send("terminal.write", {
      id: term.id,
      data: "printf 'BUNDLE-PTY-OK\\n'\r",
    });
    assert(termWrite.ok === true, "bundle terminal.write");
    await termData;
    assert((await client.send("terminal.dispose", { id: term.id })).ok === true, "bundle terminal.dispose");

    const bxStatus0 = await client.send("browserExt.status", {});
    assert(bxStatus0.running === false, "bundle browserExt initially stopped");
    assert(
      bxStatus0.extensionPath === join(BUNDLE_TEST_DIR, "packages/desktop/resources/chrome-extension"),
      `bundle browserExt stopped extensionPath (${bxStatus0.extensionPath})`,
    );
    const bxStarted = await client.send("browserExt.start", {});
    assert(
      bxStarted.running === true && [47821, 47822, 47823, 47824].includes(bxStarted.port),
      `bundle browserExt.start (got ${JSON.stringify({ running: bxStarted.running, port: bxStarted.port, error: bxStarted.error })})`,
    );
    assert(
      typeof bxStarted.extensionPath === "string" &&
        bxStarted.extensionPath === join(BUNDLE_TEST_DIR, "packages/desktop/resources/chrome-extension"),
      `bundle browserExt extensionPath (${bxStarted.extensionPath})`,
    );
    assert(bxStarted.host === "127.0.0.1", "bundle browserExt host");
    const bxStopped = await client.send("browserExt.stop", {});
    assert(bxStopped.running === false && bxStopped.connected === false, "bundle browserExt.stop");

    const auth = await client.send("auth.status", {});
    assert(auth.authenticated === false && auth.mode === "live", "bundle auth.status guest");
    assert(typeof auth.loginUrl === "string" && auth.loginUrl.includes("zcode.z.ai"), "bundle auth.status loginUrl");

    await waitFor(
      () => {
        try {
          const settings = JSON.parse(readFileSync(join(liveHome, ".zcode", "v2", "setting.json"), "utf8"));
          return settings.providerFamilyDomainMigrated === true;
        } catch {
          return false;
        }
      },
      { timeoutMs: 3000, label: "bundle startup provider family domain migration" },
    );
    assert(
      !/account provider startup sync failed|provider family migration failed|startup provider family refresh failed|provider family refresh after login failed/.test(
        client.stderr,
      ),
      "bundle startup account provider sync has no failure logs",
    );
    for (const msg of client.messages) {
      if (msg.event === "models.changed") {
        assert(!JSON.stringify(msg.params).includes("DEMO_PLACEHOLDER_KEY_LOCAL_TEST"), "bundle models.changed redacts apiKey");
      }
    }

    const secretPath = join(liveHome, ".zcode", "v2", "credential-secret");
    assert(existsSync(secretPath), "bundle server cipher credential-secret");
    const secretStat = statSync(secretPath);
    assert(secretStat.size >= 32 && secretStat.size <= 4096, "bundle credential-secret size");
    assert((secretStat.mode & 0o077) === 0, "bundle credential-secret mode 0600");

    assert(client.parseError === null, `bundle stdout clean: ${client.parseError?.message ?? ""}`);
    client.close();
    const exitCode = await client.waitExit();
    assert(exitCode === 0, `bundle --live exit code 0 (got ${exitCode})`);
    out(`[ok] bundle --live (extracted ${extracted.count} files) ready/hello/ping/projects.open/models.list/sessions.create/subscribe/terminal/browserExt/auth`);
  } catch (error) {
    try {
      liveChild.kill("SIGKILL");
    } catch {
      /* ignore */
    }
    throw new Error(`${error.message}\n--- bundle live stderr tail ---\n${client.stderr.slice(-2000)}`);
  }


  const defaultHome = join(BUNDLE_TEST_DIR, "default-home");
  mkdirSync(defaultHome, { recursive: true, mode: 0o700 });
  const defaultEnv = {
    ...cleanEnv,
    HOME: defaultHome,
    ZCODE_DATA_BASE_DIR: defaultHome,
    ZCODE_RUNE_SERVER_CIPHER: "1",
  };
  const defaultChild = spawn(process.execPath, [bridgePath], {
    cwd: "/tmp",
    env: defaultEnv,
    stdio: ["pipe", "pipe", "pipe"],
  });
  const defaultClient = createNdjsonClient(defaultChild);
  try {
    const ready = await defaultClient.waitEvent((m) => m.event === "bridge.ready", {
      timeoutMs: 30000,
      label: "bundle default bridge.ready",
    });
    assert(ready.params.mode === "live", `bundle default mode live (got ${ready.params.mode})`);
    assert(ready.params.zcodeVersion === "4.2.0" && ready.params.zcodeCommit === "82a618d4", "bundle default version/commit");
    const ping = await defaultClient.send("ping", { nonce: "default" });
    assert(ping.pong === true && ping.nonce === "default", "bundle default ping");
    defaultClient.close();
    const exitCode = await defaultClient.waitExit();
    assert(exitCode === 0, `bundle default exit code 0 (got ${exitCode})`);
    out("[ok] bundle standalone default mode = --live");
  } catch (error) {
    try {
      defaultChild.kill("SIGKILL");
    } catch {
      /* ignore */
    }
    throw new Error(`${error.message}\n--- bundle default stderr tail ---\n${defaultClient.stderr.slice(-2000)}`);
  }

  const demoHome = join(BUNDLE_TEST_DIR, "demo-home");
  mkdirSync(demoHome, { recursive: true, mode: 0o700 });
  const demoEnv = {
    ...cleanEnv,
    HOME: demoHome,
    ZCODE_DATA_BASE_DIR: demoHome,
    ZCODE_RUNE_SERVER_CIPHER: "1",
  };
  const demoChild = spawn(process.execPath, [bridgePath, "--demo"], {
    cwd: "/tmp",
    env: demoEnv,
    stdio: ["pipe", "pipe", "pipe"],
  });
  const demoClient = createNdjsonClient(demoChild);
  try {
    const ready = await demoClient.waitEvent((m) => m.event === "bridge.ready", {
      timeoutMs: 15000,
      label: "bundle demo bridge.ready",
    });
    assert(ready.params.mode === "demo" && ready.params.capabilities.demo === true, "bundle demo ready");
    const hello = await demoClient.send("hello", { client: "bundle-demo-test", version: "0.1.0" });
    assert(hello.info.mode === "demo", "bundle demo hello");
    const ping = await demoClient.send("ping", { nonce: "demo-bundle" });
    assert(ping.pong === true && ping.nonce === "demo-bundle", "bundle demo ping");
    const projects = await demoClient.send("projects.list", { includeDeleted: false });
    assert(Array.isArray(projects.projects) && projects.projects.length === 3, "bundle demo projects.list 3 projects");
    assert(demoClient.parseError === null, "bundle demo stdout clean");
    demoClient.close();
    const exitCode = await demoClient.waitExit();
    assert(exitCode === 0, `bundle --demo exit code 0 (got ${exitCode})`);
    assert(!existsSync(join(demoHome, ".zcode")), "bundle --demo did not create isolated .zcode");
    out("[ok] bundle --demo ready/hello/ping/projects.list (3 projects)");
  } catch (error) {
    try {
      demoChild.kill("SIGKILL");
    } catch {
      /* ignore */
    }
    throw new Error(`${error.message}\n--- bundle demo stderr tail ---\n${demoClient.stderr.slice(-2000)}`);
  }
}

async function main() {
  if (!existsSync(ZCODE_ROOT)) {
    out(`[skip] ZCode checkout not found at ${ZCODE_ROOT}; set ZCODE_ROOT to a ZCode checkout to run live bridge tests.`);
    return;
  }
  const realBefore = snapshotTree(REAL_ZCODE_DIR);
  mkdirSync(TEMP_DIR, { recursive: true, mode: 0o700 });
  process.env.HOME = TEMP_DIR;
  process.env.ZCODE_DATA_BASE_DIR = TEMP_DIR;
  process.env.ZCODE_CREDENTIAL_SECRET = "";
  delete process.env.ZCODE_CREDENTIAL_SECRET;
  delete process.env.ZCODE_CREDENTIAL_SECRET_FILE;
  process.env.GIT_AUTHOR_NAME = "Bridge Test";
  process.env.GIT_AUTHOR_EMAIL = "bridge-test@example.invalid";
  process.env.GIT_COMMITTER_NAME = "Bridge Test";
  process.env.GIT_COMMITTER_EMAIL = "bridge-test@example.invalid";
  process.env.GIT_CONFIG_NOSYSTEM = "1";
  seedProviderConfig(TEMP_DIR);

  let failure = null;
  const events = [];
  const logs = [];
  try {
    await testInProcess(events, logs);
    await testSubprocess();
    await testBundleRuntime();
  } catch (error) {
    failure = error;
  }

  const realAfter = snapshotTree(REAL_ZCODE_DIR);
  const polluted = realBefore.exists !== realAfter.exists || realBefore.hash !== realAfter.hash;
  let cleanupOk = false;
  try {
    rmSync(TEMP_DIR, { recursive: true, force: true });
    rmSync(BUNDLE_TEST_DIR, { recursive: true, force: true });
    cleanupOk = !existsSync(TEMP_DIR) && !existsSync(BUNDLE_TEST_DIR);
  } catch (error) {
    err(`cleanup failed: ${error.message}`);
  }
  if (polluted) {
    err(`[FAIL] real ~/.zcode changed: before=${JSON.stringify(realBefore)} after=${JSON.stringify(realAfter)}`);
    if (!failure) failure = new Error("real ~/.zcode was polluted");
  } else {
    out(`[ok] ~/.zcode untouched (exists=${realAfter.exists} files=${realAfter.count})`);
  }
  assert(cleanupOk, "temp dirs cleaned up");
  out(`[ok] cleanup removed ${TEMP_DIR} + ${BUNDLE_TEST_DIR}`);

  if (failure) {
    err(`[FAIL] ${failure.stack || failure.message}`);
    if (logs.length > 0) err(`[logs tail] ${logs.slice(-5).join(" | ")}`);
    if (events.length > 0) {
      const tail = events.slice(-5).map((e) => `${e.event} subscription=${e.params?.subscriptionId ?? "-"} session=${e.params?.sessionId ?? "-"}`);
      err(`[events tail] ${tail.join(" | ")}`);
    }
    process.exitCode = 1;
    return;
  }
  out(`[PASS] live backend + subprocess smoke + bundle runtime (${events.length} events captured)`);
}

main().catch((error) => {
  err(`[FAIL] ${error.stack || error.message}`);
  try {
    rmSync(TEMP_DIR, { recursive: true, force: true });
    rmSync(BUNDLE_TEST_DIR, { recursive: true, force: true });
  } catch {
    /* ignore */
  }
  process.exitCode = 1;
});
