// Live backend for the ZCode Rune bridge.
// Loads @zcode/services/node from the ZCode checkout through ZCode's bundled tsx API,
// builds a single trusted desktop-continuous V4 connection scope and maps the narrow
// Bridge NDJSON surface defined in docs/bridge-protocol.md onto it.
import { execFile, execFileSync } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import {
  chmod,
  lstat,
  mkdir,
  readFile,
  readdir,
  realpath,
  rename as renamePath,
  rm,
  stat,
  unlink,
  writeFile,
} from "node:fs/promises";
import { createRequire } from "node:module";
import { homedir } from "node:os";
import { basename, dirname, extname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { handleM3Request } from "./m3-live.mjs";

const BRIDGE_VERSION = "0.1.0";
const CLIENT_ID = "zcode-rune-bridge";
function resolveDefaultZcodeRoot() {
  try {
    const siblingRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..", "ZCode");
    if (existsSync(siblingRoot)) return siblingRoot;
    const parentSiblingRoot = resolve(
      dirname(fileURLToPath(import.meta.url)),
      "..",
      "..",
      "..",
      "ZCode",
    );
    if (existsSync(parentSiblingRoot)) return parentSiblingRoot;
  } catch {
    /* fall back to HOME/ZCode when import.meta.url is unavailable */
  }
  return join(homedir(), "ZCode");
}
const DEFAULT_ZCODE_ROOT = resolveDefaultZcodeRoot();
const SHARE_STDERR_MASK = "••••";
const shareRedactionState = (() => {
  const key = Symbol.for("zcode-rune.bridge.share-stderr-redaction");
  if (!globalThis[key]) {
    globalThis[key] = { secrets: new Set(), installed: false };
  }
  return globalThis[key];
})();

function redactShareTextForStderr(text) {
  if (typeof text !== "string" || text.length === 0) return text;
  if (!text.includes("/shares/") && shareRedactionState.secrets.size === 0) return text;
  let out = "";
  let index = 0;
  while (index < text.length) {
    const found = text.indexOf("/shares/", index);
    if (found === -1) {
      out += text.slice(index);
      break;
    }
    out += text.slice(index, found + "/shares/".length);
    let end = found + "/shares/".length;
    const segStart = end;
    while (end < text.length) {
      const ch = text[end];
      if (
        ch === "/" ||
        ch === "?" ||
        ch === "#" ||
        ch === "'" ||
        ch === '"' ||
        ch === " " ||
        ch === "\n" ||
        ch === "\r" ||
        ch === "\t" ||
        ch === ")" ||
        ch === "]" ||
        ch === "}" ||
        ch === "\\" ||
        ch === "," ||
        ch === ";"
      ) {
        break;
      }
      end += 1;
    }
    if (end > segStart) out += SHARE_STDERR_MASK;
    index = end;
  }
  let result = out;
  for (const secret of shareRedactionState.secrets) {
    if (typeof secret === "string" && secret.length > 0 && result.includes(secret)) {
      result = result.split(secret).join(SHARE_STDERR_MASK);
    }
  }
  return result;
}

function registerShareRedactionSecret(value) {
  if (typeof value !== "string") return;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 4096) return;
  shareRedactionState.secrets.add(trimmed);
  if (shareRedactionState.secrets.size > 500) {
    const oldest = shareRedactionState.secrets.values().next().value;
    if (oldest !== undefined) shareRedactionState.secrets.delete(oldest);
  }
}

function installShareStderrRedaction() {
  if (shareRedactionState.installed) return;
  shareRedactionState.installed = true;
  const originalWrite = process.stderr.write.bind(process.stderr);
  process.stderr.write = function redactedStderrWrite(chunk, encoding, callback) {
    let nextChunk = chunk;
    try {
      if (typeof chunk === "string") {
        nextChunk = redactShareTextForStderr(chunk);
      } else if (chunk instanceof Uint8Array) {
        nextChunk = redactShareTextForStderr(Buffer.from(chunk).toString("utf8"));
      }
    } catch {
      nextChunk = chunk;
    }
    if (typeof encoding === "function") return originalWrite(nextChunk, encoding);
    if (encoding !== undefined) return originalWrite(nextChunk, encoding, callback);
    return originalWrite(nextChunk, callback);
  };
}

installShareStderrRedaction();

// Process-wide cache: tsx registration can only happen once per namespace and the
// ZCode module graph is expensive to load (several seconds).
const stateCache = (() => {
  const key = Symbol.for("zcode-rune.bridge.live.cache");
  if (!globalThis[key]) {
    globalThis[key] = {
      tsx: null,
      modulesByRoot: new Map(),
      consoleSaved: null,
    };
  }
  return globalThis[key];
})();

class BridgeError extends Error {
  constructor(code, message, details, retryable) {
    super(message);
    this.name = "BridgeError";
    this.isBridgeError = true;
    this.code = code;
    if (details !== undefined) this.details = details;
    if (retryable !== undefined) this.retryable = retryable;
  }
}

function fail(code, message, details, retryable) {
  throw new BridgeError(code, message, details, retryable);
}

function invalidParams(issues) {
  return new BridgeError("bridge.invalid_params", "Invalid params", { issues });
}

function isPlainObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function nowMs() {
  return Date.now();
}

async function readSafeConfiguredDataBaseDir() {
  try {
    const home = process.env.HOME?.trim() || homedir();
    if (!home) return undefined;
    const raw = await readFile(join(home, ".zcode", "v2", "setting.json"), "utf8");
    const parsed = JSON.parse(raw);
    const candidate = typeof parsed?.dataBaseDir === "string" ? parsed.dataBaseDir.trim() : "";
    if (!candidate || !isAbsolute(candidate)) return undefined;
    if (candidate.includes("..") || candidate.includes("\u0000")) return undefined;
    for (const ch of candidate) {
      const code = ch.codePointAt(0);
      if (code < 32 || code === 127) return undefined;
    }
    return candidate;
  } catch {
    return undefined;
  }
}

function runExecFile(command, args, options = {}) {
  return new Promise((resolvePromise) => {
    let settled = false;
    const finish = (error, stdout, stderr) => {
      if (settled) return;
      settled = true;
      const code = error
        ? typeof error.code === "number"
          ? error.code
          : error.code === "ENOENT"
            ? "ENOENT"
            : 1
        : 0;
      resolvePromise({
        error: error ?? null,
        code,
        stdout: typeof stdout === "string" ? stdout : String(stdout ?? ""),
        stderr: typeof stderr === "string" ? stderr : String(stderr ?? ""),
      });
    };
    try {
      execFile(
        command,
        args,
        {
          encoding: "utf8",
          maxBuffer: 16 * 1024 * 1024,
          shell: false,
          ...options,
          // Windows 下避免 git 等辅助进程闪出控制台窗口。
          windowsHide: true,
        },
        (error, stdout, stderr) => finish(error, stdout, stderr),
      );
    } catch (error) {
      finish(error, "", "");
    }
  });
}

function gitBranchNameError(value) {
  if (typeof value !== "string" || value.length === 0) return "must be a non-empty string";
  if (value.startsWith("-")) return "must not start with '-'";
  if (value === "@") return "must not be '@'";
  if (value.includes("..") || value.includes("//")) return "contains invalid branch sequence";
  if (value.endsWith("/") || value.endsWith(".") || value.endsWith(".lock")) {
    return "has invalid branch suffix";
  }
  for (const ch of value) {
    const code = ch.codePointAt(0);
    if (code === undefined || code <= 0x20 || code === 0x7f || ch.trim().length === 0) {
      return "must not contain whitespace or control characters";
    }
    if ("~^:\\*?[".includes(ch)) return `must not contain '${ch}'`;
  }
  return null;
}

function gitRemoteNameError(value) {
  if (typeof value !== "string" || value.length === 0) return "must be a non-empty string";
  if (value.startsWith("-")) return "must not start with '-'";
  if (value.includes("/") || value.includes("\\")) return "must be a named remote, not a path";
  if (value.includes(":")) return "must be a named remote, not a URL";
  if (value.includes("..") || value === ".") return "must be a named remote";
  if (value.includes("@{") || value.includes("~") || value.includes("^") || value.includes("*") || value.includes("?")) {
    return "contains invalid remote name characters";
  }
  for (const ch of value) {
    const code = ch.codePointAt(0);
    if (code === undefined || code <= 0x20 || code === 0x7f || ch.trim().length === 0) {
      return "must not contain whitespace or control characters";
    }
  }
  return null;
}

function resolveInsideWorkspace(workspacePath, candidatePath) {
  const root = resolve(workspacePath);
  const target = resolve(root, candidatePath);
  const rel = relative(root, target);
  if (
    rel === "" ||
    isAbsolute(rel) ||
    rel === ".." ||
    rel.startsWith(".." + sep)
  ) {
    return null;
  }
  return { root, target, relativePath: rel.split(sep).join("/") };
}

function isPathInsideRoot(root, candidate) {
  const rel = relative(root, candidate);
  return rel === "" || (!isAbsolute(rel) && rel !== ".." && !rel.startsWith(".." + sep));
}

async function pathIsReallyConfined(realRoot, targetPath) {
  let probe = resolve(targetPath);
  const root = resolve(realRoot);
  for (let depth = 0; depth < 512; depth += 1) {
    try {
      const real = await realpath(probe);
      return isPathInsideRoot(root, real);
    } catch (error) {
      if (!error || (error.code !== "ENOENT" && error.code !== "ELOOP")) return false;
      let info = null;
      try {
        info = await lstat(probe);
      } catch (lstatError) {
        if (!lstatError || lstatError.code !== "ENOENT") return false;
      }
      if (info) {
        // The path exists but cannot be resolved (e.g. dangling symlink); fail closed.
        return false;
      }
      const parent = dirname(probe);
      if (parent === probe) return false;
      probe = parent;
    }
  }
  return false;
}

function uuidv7() {
  const bytes = randomBytes(16);
  let ts = BigInt(Date.now());
  for (let i = 5; i >= 0; i -= 1) {
    bytes[i] = Number(ts & 0xffn);
    ts >>= 8n;
  }
  bytes[6] = (bytes[6] & 0x0f) | 0x70;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = bytes.toString("hex");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function redirectConsoleToStderr() {
  if (stateCache.consoleSaved) return;
  stateCache.consoleSaved = {
    log: console.log,
    info: console.info,
    warn: console.warn,
    debug: console.debug,
  };
  const writeStderr = console.error.bind(console);
  const forward = (...args) => {
    try {
      writeStderr(...args);
    } catch {
      /* logging must never break the bridge */
    }
  };
  console.log = forward;
  console.info = forward;
  console.warn = forward;
  console.debug = forward;
}

function restoreConsole() {
  if (!stateCache.consoleSaved) return;
  Object.assign(console, stateCache.consoleSaved);
  stateCache.consoleSaved = null;
}

function getBundledModules() {
  const bundled = globalThis.__ZCODE_BUNDLED_MODULES__;
  if (
    bundled &&
    typeof bundled === "object" &&
    bundled.nodeMod &&
    bundled.svcMod &&
    bundled.credMod &&
    bundled.v4
  ) {
    return bundled;
  }
  return null;
}

async function loadZcodeModules(zcodeRoot) {
  const bundled = getBundledModules();
  if (bundled) {
    const modules = {
      nodeMod: bundled.nodeMod,
      svcMod: bundled.svcMod,
      credMod: bundled.credMod,
      v4: bundled.v4,
      ...(bundled.chromeExtMod ? { chromeExtMod: bundled.chromeExtMod } : {}),
      ...(bundled.chromeExtBackendMod ? { chromeExtBackendMod: bundled.chromeExtBackendMod } : {}),
      ...(bundled.authProviderHelpers ? { authProviderHelpers: bundled.authProviderHelpers } : {}),
    };
    stateCache.modulesByRoot.set(zcodeRoot, modules);
    return modules;
  }
  const cached = stateCache.modulesByRoot.get(zcodeRoot);
  if (cached) return cached;
  const tsxApiEntry = join(zcodeRoot, "node_modules", "tsx", "dist", "esm", "api", "index.mjs");
  const tsxApi = await import(pathToFileURL(tsxApiEntry).href);
  if (!stateCache.tsx) {
    stateCache.tsx = tsxApi.register({ namespace: "zcode-rune-live" });
  }
  const importer = stateCache.tsx;
  const load = (relativePath) => importer.import(join(zcodeRoot, relativePath), import.meta.url);
  const [nodeMod, svcMod, credMod, v4] = await Promise.all([
    load("packages/services/src/node.ts"),
    load("packages/services/src/index.ts"),
    load("packages/shared/src/credential-security/module.ts"),
    load("packages/shared/src/zcode-protocol-v4/index.ts"),
  ]);
  const modules = { nodeMod, svcMod, credMod, v4 };
  stateCache.modulesByRoot.set(zcodeRoot, modules);
  return modules;
}

function readZcodeVersion(zcodeRoot) {
  try {
    const pkg = JSON.parse(readFileSync(join(zcodeRoot, "package.json"), "utf8"));
    if (typeof pkg.version === "string" && pkg.version) return pkg.version;
  } catch {
    /* fall through */
  }
  return "4.2.0";
}

function readZcodeCommit(zcodeRoot) {
  try {
    const out = execFileSync("git", ["-C", zcodeRoot, "rev-parse", "--short", "HEAD"], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
      windowsHide: true,
    }).trim();
    if (out) return out;
  } catch {
    /* bundled runtime or source copy without .git */
  }
  return "82a618d4";
}

function canLoadNapiKeyring(zcodeRoot) {
  try {
    const requireFromRoot = createRequire(join(zcodeRoot, "package.json"));
    const loaded = requireFromRoot("@napi-rs/keyring");
    const mod = loaded && loaded.default && !loaded.AsyncEntry ? loaded.default : loaded;
    return Boolean(
      mod &&
        (typeof mod.AsyncEntry === "function" || typeof mod.Entry === "function"),
    );
  } catch {
    return false;
  }
}

function selectionFromParams(value) {
  if (value === undefined || value === null) return undefined;
  if (!isPlainObject(value)) return undefined;
  const options = isPlainObject(value.options) ? value.options : undefined;
  return {
    providerId: value.providerId,
    modelId: value.modelId,
    ...(options && typeof options.reasoningLevel === "string"
      ? { options: { reasoningLevel: options.reasoningLevel } }
      : {}),
  };
}

function normalizeSelectionInput(value) {
  return selectionFromParams(value);
}

function bridgeSelection(selection) {
  if (!selection) return selection;
  return {
    providerId: selection.providerId,
    modelId: selection.modelId,
    ...(selection.options?.reasoningLevel !== undefined
      ? { options: { reasoningLevel: selection.options.reasoningLevel } }
      : {}),
  };
}

function isWithin(root, candidate) {
  const rel = relative(root, candidate);
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
}

function summarizeProject(project, tasks) {
  const projectTasks = (tasks ?? []).filter((task) => task.projectId === project.id);
  let lastActivityAt = null;
  for (const task of projectTasks) {
    if (typeof task.updatedAt === "number" && (lastActivityAt === null || task.updatedAt > lastActivityAt)) {
      lastActivityAt = task.updatedAt;
    }
  }
  const roots = (project.roots ?? []).map((root) => ({
    rootPath: root.rootPath,
    position: root.position,
    isPrimary: root.isPrimary === true,
  }));
  const primary = roots.find((root) => root.isPrimary)?.rootPath ?? project.primaryRoot ?? null;
  return {
    id: project.id,
    name: project.name,
    nameOverridden: project.nameOverridden === true,
    hostId: project.hostId ?? "local",
    roots,
    primaryRoot: primary,
    ...(project.primaryRootStatus !== undefined ? { primaryRootStatus: project.primaryRootStatus } : {}),
    pinned: project.pinned === true,
    deleted: project.deleted === true,
    position: project.position ?? 0,
    createdAt: project.createdAt ?? 0,
    updatedAt: project.updatedAt ?? 0,
    sessionCount: projectTasks.length,
    lastActivityAt,
  };
}

function statusForTaskPhase(phase) {
  switch (phase) {
    case "prewarming":
    case "running":
      return "running";
    case "error":
      return "error";
    case "completedSuccess":
    case "completedInterrupted":
      return "completed";
    default:
      return undefined;
  }
}

function summarizeTask(task, extra = {}) {
  const merged = { ...task, ...extra };
  const mappedStatus =
    typeof merged.phase === "string" ? statusForTaskPhase(merged.phase) : undefined;
  const status = mappedStatus ?? merged.status;
  return {
    sessionId: merged.taskId ?? merged.sessionId,
    projectId: merged.projectId ?? null,
    hostId: merged.hostId ?? "local",
    workspacePath: merged.workspacePath,
    ...(merged.workspaceIdentity !== undefined ? { workspaceIdentity: merged.workspaceIdentity } : {}),
    ...(merged.cwd && merged.cwd !== merged.workspacePath ? { cwd: merged.cwd } : {}),
    ...(merged.worktreeRoot !== undefined ? { worktreeRoot: merged.worktreeRoot } : {}),
    title: merged.title ?? "",
    titleOverridden: merged.titleOverridden === true,
    createdAt: merged.createdAt ?? 0,
    updatedAt: merged.updatedAt ?? 0,
    archived: merged.archived === true,
    pinned: merged.pinned === true,
    ...(merged.unreadAt !== undefined ? { unreadAt: merged.unreadAt } : {}),
    ...(merged.provider !== undefined ? { provider: merged.provider } : {}),
    ...(merged.model !== undefined ? { model: merged.model } : {}),
    ...(merged.thoughtLevel !== undefined ? { thoughtLevel: merged.thoughtLevel } : {}),
    ...(status !== undefined ? { status } : {}),
    ...(merged.phase !== undefined ? { phase: merged.phase } : {}),
    ...(merged.lastError !== undefined && merged.lastError !== null
      ? {
          lastError: {
            ...(merged.lastError.code !== undefined ? { code: merged.lastError.code } : {}),
            message: merged.lastError.message ?? String(merged.lastError),
            ...(merged.lastError.traceId !== undefined ? { traceId: merged.lastError.traceId } : {}),
          },
        }
      : {}),
  };
}

function sortProjects(projects) {
  return projects.sort((a, b) => {
    if (a.position !== b.position) return a.position - b.position;
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
  });
}

function sortSessions(sessions) {
  return sessions.sort((a, b) => {
    const pin = (b.pinned ? 1 : 0) - (a.pinned ? 1 : 0);
    if (pin !== 0) return pin;
    if (a.updatedAt !== b.updatedAt) return b.updatedAt - a.updatedAt;
    return a.sessionId < b.sessionId ? -1 : a.sessionId > b.sessionId ? 1 : 0;
  });
}

// ── phase 2 helpers: preview / workflow mapping / attachments ──────────────────

const EXT_PREVIEW = {
  ".md": { mime: "text/markdown", previewKind: "markdown" },
  ".markdown": { mime: "text/markdown", previewKind: "markdown" },
  ".mdx": { mime: "text/markdown", previewKind: "markdown" },
  ".txt": { mime: "text/plain", previewKind: "text" },
  ".log": { mime: "text/plain", previewKind: "text" },
  ".ini": { mime: "text/plain", previewKind: "text" },
  ".cfg": { mime: "text/plain", previewKind: "text" },
  ".conf": { mime: "text/plain", previewKind: "text" },
  ".json": { mime: "application/json", previewKind: "text" },
  ".jsonc": { mime: "application/json", previewKind: "text" },
  ".js": { mime: "text/javascript", previewKind: "text" },
  ".mjs": { mime: "text/javascript", previewKind: "text" },
  ".cjs": { mime: "text/javascript", previewKind: "text" },
  ".jsx": { mime: "text/javascript", previewKind: "text" },
  ".ts": { mime: "text/x-typescript", previewKind: "text" },
  ".tsx": { mime: "text/x-typescript", previewKind: "text" },
  ".css": { mime: "text/css", previewKind: "text" },
  ".yaml": { mime: "application/yaml", previewKind: "text" },
  ".yml": { mime: "application/yaml", previewKind: "text" },
  ".toml": { mime: "application/toml", previewKind: "text" },
  ".xml": { mime: "application/xml", previewKind: "text" },
  ".csv": { mime: "text/csv", previewKind: "text" },
  ".tsv": { mime: "text/tab-separated-values", previewKind: "text" },
  ".rs": { mime: "text/x-rust", previewKind: "text" },
  ".py": { mime: "text/x-python", previewKind: "text" },
  ".go": { mime: "text/x-go", previewKind: "text" },
  ".c": { mime: "text/x-c", previewKind: "text" },
  ".h": { mime: "text/x-c", previewKind: "text" },
  ".cpp": { mime: "text/x-c++", previewKind: "text" },
  ".hpp": { mime: "text/x-c++", previewKind: "text" },
  ".java": { mime: "text/x-java", previewKind: "text" },
  ".sql": { mime: "application/sql", previewKind: "text" },
  ".sh": { mime: "text/x-shellscript", previewKind: "text" },
  ".bash": { mime: "text/x-shellscript", previewKind: "text" },
  ".svg": { mime: "image/svg+xml", previewKind: "svg" },
  ".png": { mime: "image/png", previewKind: "image" },
  ".jpg": { mime: "image/jpeg", previewKind: "image" },
  ".jpeg": { mime: "image/jpeg", previewKind: "image" },
  ".gif": { mime: "image/gif", previewKind: "image" },
  ".webp": { mime: "image/webp", previewKind: "image" },
  ".bmp": { mime: "image/bmp", previewKind: "image" },
  ".ico": { mime: "image/x-icon", previewKind: "image" },
  ".avif": { mime: "image/avif", previewKind: "image" },
  ".tif": { mime: "image/tiff", previewKind: "image" },
  ".tiff": { mime: "image/tiff", previewKind: "image" },
  ".pdf": { mime: "application/pdf", previewKind: "pdf" },
  ".doc": { mime: "application/msword", previewKind: "office" },
  ".docx": { mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document", previewKind: "office" },
  ".xls": { mime: "application/vnd.ms-excel", previewKind: "office" },
  ".xlsx": { mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", previewKind: "office" },
  ".ppt": { mime: "application/vnd.ms-powerpoint", previewKind: "office" },
  ".pptx": { mime: "application/vnd.openxmlformats-officedocument.presentationml.presentation", previewKind: "office" },
  ".odt": { mime: "application/vnd.oasis.opendocument.text", previewKind: "office" },
  ".ods": { mime: "application/vnd.oasis.opendocument.spreadsheet", previewKind: "office" },
  ".odp": { mime: "application/vnd.oasis.opendocument.presentation", previewKind: "office" },
  ".html": { mime: "text/html", previewKind: "html" },
  ".htm": { mime: "text/html", previewKind: "html" },
  ".xhtml": { mime: "application/xhtml+xml", previewKind: "html" },
  ".mp3": { mime: "audio/mpeg", previewKind: "media" },
  ".wav": { mime: "audio/wav", previewKind: "media" },
  ".ogg": { mime: "audio/ogg", previewKind: "media" },
  ".flac": { mime: "audio/flac", previewKind: "media" },
  ".m4a": { mime: "audio/mp4", previewKind: "media" },
  ".aac": { mime: "audio/aac", previewKind: "media" },
  ".mp4": { mime: "video/mp4", previewKind: "media" },
  ".webm": { mime: "video/webm", previewKind: "media" },
  ".mkv": { mime: "video/x-matroska", previewKind: "media" },
  ".mov": { mime: "video/quicktime", previewKind: "media" },
  ".avi": { mime: "video/x-msvideo", previewKind: "media" },
  ".m4v": { mime: "video/x-m4v", previewKind: "media" },
};

const MIME_TYPE_RE = /^[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*\/[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*$/;
const PREVIEW_BASE64_MAX_BYTES = 2 * 1024 * 1024;
const ATTACHMENT_CHUNK_BYTES = 384 * 1024;
const ATTACHMENT_MAX_BYTES = 20 * 1024 * 1024;

function inferFilePreview(filePath, isBinary) {
  const known = EXT_PREVIEW[extname(filePath).toLowerCase()];
  if (known) return known;
  if (isBinary === true) return { mime: "application/octet-stream", previewKind: "binary" };
  if (isBinary === false) return { mime: "text/plain", previewKind: "text" };
  return { mime: "application/octet-stream", previewKind: "binary" };
}

function inferAttachmentMime(filePath, kindHint) {
  const known = EXT_PREVIEW[extname(filePath).toLowerCase()];
  if (known) return known.mime;
  switch (kindHint) {
    case "text":
      return "text/plain";
    case "image":
      return "image/png";
    case "pdf":
      return "application/pdf";
    case "office":
      return "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    case "media":
      return "application/octet-stream";
    default:
      return "application/octet-stream";
  }
}

const WORKFLOW_STATUS_MAP = {
  pending: "pending",
  running: "running",
  completed: "completed",
  errored: "failed",
  stopped: "blocked",
};

function mapWorkflowStatus(status) {
  return WORKFLOW_STATUS_MAP[status] ?? "pending";
}

function mapWorkflowNodeStatus(node) {
  if (node.phase === "settled") {
    if (node.outcome === "failed") return "failed";
    if (node.outcome === "cancelled") return "blocked";
    return "completed";
  }
  if (node.phase === "queued" || node.phase === "dispatched" || node.phase === "waiting") {
    return "pending";
  }
  return "running";
}

function mapWorkflowRunState(run, { sessionId, summary }) {
  const status = mapWorkflowStatus(run.status);
  const updatedAt = typeof summary?.updatedAt === "number" ? summary.updatedAt : null;
  const startedAt = updatedAt ?? 0;
  const terminal = status === "completed" || status === "failed" || status === "blocked";
  const finishedAt = terminal ? (updatedAt ?? null) : null;
  const nodes = Array.isArray(run.nodes)
    ? run.nodes.map((node) => ({
        id: `${node.siteId}:${node.ordinal}`,
        label: node.instructionsHead || `${node.siteId}#${node.ordinal}`,
        kind: node.kind === "world-read" ? "world-read" : "step",
        status: mapWorkflowNodeStatus(node),
        dependsOn: [],
        startedAt: 0,
        durationMs: 0,
        summary: node.instructionsHead || "",
        detail: node.lastTool
          ? `${node.lastTool.name}${node.lastTool.target ? `: ${node.lastTool.target}` : ""}`
          : "",
        error: node.outcome === "failed" ? "node failed" : null,
      }))
    : [];
  const summaryText =
    (typeof summary?.failureMessage === "string" && summary.failureMessage) ||
    (typeof run.error === "string" && run.error) ||
    (typeof run.resultPreview === "string" ? run.resultPreview : "");
  return {
    id: run.runId,
    sessionId: sessionId ?? "",
    title: (typeof summary?.label === "string" && summary.label) || run.runId,
    status,
    startedAt,
    finishedAt,
    durationMs: startedAt !== null && finishedAt !== null ? Math.max(0, finishedAt - startedAt) : 0,
    summary: summaryText,
    nodes,
  };
}

function mapWorkflowRunSummary(summary, { sessionId }) {
  const status = mapWorkflowStatus(summary.status);
  const updatedAt = typeof summary.updatedAt === "number" ? summary.updatedAt : 0;
  const terminal = status === "completed" || status === "failed" || status === "blocked";
  return {
    id: summary.runId,
    sessionId: sessionId ?? "",
    title: (typeof summary.label === "string" && summary.label) || summary.runId,
    status,
    startedAt: updatedAt,
    finishedAt: terminal && updatedAt ? updatedAt : null,
    durationMs: 0,
    summary: typeof summary.failureMessage === "string" ? summary.failureMessage : "",
    nodes: [],
  };
}

// ── param validators ───────────────────────────────────────────────────────────

function asParams(params) {
  if (params === undefined || params === null) return {};
  if (!isPlainObject(params)) {
    throw invalidParams([{ path: "", message: "params must be an object" }]);
  }
  return params;
}

function finalizeValidation(issues) {
  if (issues.length > 0) throw invalidParams(issues);
}

function reqString(params, key, issues, { nonEmpty = true, absolute = false } = {}) {
  const value = params[key];
  if (typeof value !== "string" || (nonEmpty && value.length === 0)) {
    issues.push({ path: key, message: `${key} must be a ${nonEmpty ? "non-empty " : ""}string` });
    return undefined;
  }
  if (absolute && !isAbsolute(value)) {
    issues.push({ path: key, message: `${key} must be an absolute path` });
    return undefined;
  }
  return value;
}

function optString(params, key, issues, { nonEmpty = false, absolute = false } = {}) {
  const value = params[key];
  if (value === undefined) return undefined;
  if (typeof value !== "string" || (nonEmpty && value.length === 0)) {
    issues.push({ path: key, message: `${key} must be a string` });
    return undefined;
  }
  if (absolute && !isAbsolute(value)) {
    issues.push({ path: key, message: `${key} must be an absolute path` });
    return undefined;
  }
  return value;
}

function optBool(params, key, issues) {
  const value = params[key];
  if (value === undefined) return undefined;
  if (typeof value !== "boolean") {
    issues.push({ path: key, message: `${key} must be a boolean` });
    return undefined;
  }
  return value;
}

function reqBool(params, key, issues) {
  const value = params[key];
  if (typeof value !== "boolean") {
    issues.push({ path: key, message: `${key} must be a boolean` });
    return undefined;
  }
  return value;
}

function optInt(params, key, issues, { min = Number.MIN_SAFE_INTEGER, max = Number.MAX_SAFE_INTEGER } = {}) {
  const value = params[key];
  if (value === undefined) return undefined;
  if (typeof value !== "number" || !Number.isInteger(value) || value < min || value > max) {
    issues.push({ path: key, message: `${key} must be an integer in [${min}, ${max}]` });
    return undefined;
  }
  return value;
}

function reqInt(params, key, issues, options = {}) {
  const value = optInt(params, key, issues, options);
  if (params[key] === undefined) {
    issues.push({ path: key, message: `${key} is required` });
  }
  return value;
}

function reqEnum(params, key, values, issues) {
  const value = optEnum(params, key, values, issues);
  if (params[key] === undefined) {
    issues.push({ path: key, message: `${key} is required` });
  }
  return value;
}

function optEnum(params, key, values, issues) {
  const value = params[key];
  if (value === undefined) return undefined;
  if (typeof value !== "string" || !values.includes(value)) {
    issues.push({ path: key, message: `${key} must be one of ${values.join(", ")}` });
    return undefined;
  }
  return value;
}

function parseModelSelection(value, path, issues, { nullable = false } = {}) {
  if (value === undefined) return undefined;
  if (value === null) {
    if (nullable) return null;
    issues.push({ path, message: "modelSelection must be an object" });
    return undefined;
  }
  if (!isPlainObject(value)) {
    issues.push({ path, message: "modelSelection must be an object" });
    return undefined;
  }
  let ok = true;
  if (typeof value.providerId !== "string" || value.providerId.length === 0) {
    issues.push({ path: `${path}.providerId`, message: "providerId must be a non-empty string" });
    ok = false;
  }
  if (typeof value.modelId !== "string" || value.modelId.length === 0) {
    issues.push({ path: `${path}.modelId`, message: "modelId must be a non-empty string" });
    ok = false;
  }
  let reasoningLevel;
  if (value.options !== undefined) {
    if (!isPlainObject(value.options)) {
      issues.push({ path: `${path}.options`, message: "options must be an object" });
      ok = false;
    } else if (value.options.reasoningLevel !== undefined) {
      if (typeof value.options.reasoningLevel !== "string" || value.options.reasoningLevel.length === 0) {
        issues.push({
          path: `${path}.options.reasoningLevel`,
          message: "reasoningLevel must be a non-empty string",
        });
        ok = false;
      } else {
        reasoningLevel = value.options.reasoningLevel;
      }
    }
  }
  if (!ok) return undefined;
  return {
    providerId: value.providerId,
    modelId: value.modelId,
    ...(reasoningLevel !== undefined ? { options: { reasoningLevel } } : {}),
  };
}

function deepRedactApiKeys(value) {
  if (Array.isArray(value)) return value.map((item) => deepRedactApiKeys(item));
  if (!isPlainObject(value)) return value;
  const out = {};
  let hadApiKey = false;
  let hasNonEmptyApiKey = false;
  for (const [key, nested] of Object.entries(value)) {
    if (key === "apiKey") {
      hadApiKey = true;
      if (typeof nested === "string" && nested.trim().length > 0) hasNonEmptyApiKey = true;
      continue;
    }
    // 原因：models.changed 会广播完整 Provider 配置，headers 值属于凭据；
    // 只允许暴露 header 名称，不能把 Authorization 等原始值写入事件流。
    if (key === "headers" && isPlainObject(nested)) {
      const headerKeys = Object.keys(nested);
      out.headerKeys = headerKeys;
      out.hasHeaders = headerKeys.length > 0;
      continue;
    }
    out[key] = deepRedactApiKeys(nested);
  }
  if (hadApiKey) {
    out.hasApiKey = hasNonEmptyApiKey || value.hasApiKey === true;
  }
  return out;
}

export function createOAuthFlowGuard() {
  const state = { generation: 0, inFlightOwner: null, succeededGeneration: null };
  return {
    state,
    beginFlow() {
      state.generation += 1;
      state.inFlightOwner = null;
      state.succeededGeneration = null;
      return state.generation;
    },
    tryClaim(owner) {
      if (state.succeededGeneration === state.generation || state.inFlightOwner !== null) {
        return null;
      }
      state.inFlightOwner = owner;
      return { generation: state.generation, owner };
    },
    release(claim) {
      if (claim && state.generation === claim.generation && state.inFlightOwner === claim.owner) {
        state.inFlightOwner = null;
      }
    },
    succeed(claim) {
      if (claim && state.generation === claim.generation) {
        state.succeededGeneration = claim.generation;
        if (state.inFlightOwner === claim.owner) state.inFlightOwner = null;
      }
    },
    alreadySignedIn() {
      return state.succeededGeneration === state.generation;
    },
    isClaimed() {
      return state.inFlightOwner !== null;
    },
  };
}

// ── backend factory ────────────────────────────────────────────────────────────

export function createLiveBackend(opts = {}, io = {}) {
  const options = isPlainObject(opts) ? opts : {};
  const bundledRoot =
    typeof globalThis.__ZCODE_BUNDLED_ROOT__ === "string" && globalThis.__ZCODE_BUNDLED_ROOT__
      ? globalThis.__ZCODE_BUNDLED_ROOT__
      : undefined;
  const zcodeRoot =
    options.zcodeRoot ||
    options.zcode_root ||
    process.env.ZCODE_ROOT ||
    process.env.ZCODE_RUNE_ZCODE_ROOT ||
    bundledRoot ||
    DEFAULT_ZCODE_ROOT;
  const bundledCliCandidate = join(zcodeRoot, "zcode.cjs");
  const defaultCliPath = existsSync(bundledCliCandidate)
    ? bundledCliCandidate
    : join(zcodeRoot, "apps", "zcode-cli", "packages", "cli", "dist", "zcode.cjs");
  const cliPath =
    options.cliPath ||
    options.cli_path ||
    options.zcodeCli ||
    options.zcode_cli ||
    options.zcodeCliPath ||
    defaultCliPath;
  const providerConfigPath =
    options.providerConfigPath ||
    options.provider_config_path ||
    options.providerConfig ||
    options.provider_config ||
    join(zcodeRoot, "config", "provider", "zcode-builtin.json");
  const requestedDataDir = options.dataDir || options.data_dir || undefined;

  const emit = (event, params) => {
    if (typeof io.emit === "function") io.emit(event, params);
  };
  const log = (message) => {
    if (typeof io.log === "function") {
      try {
        io.log(message);
      } catch {
        /* ignore log sink failures */
      }
    } else if (typeof io.log !== "function") {
      try {
        process.stderr.write(`[bridge-live] ${message}\n`);
      } catch {
        /* ignore */
      }
    }
  };
  const emitBridgeError = (code, message, fatal, details, requestId = null) => {
    if (closed && !fatal) return;
    emit("bridge.error", {
      code,
      message,
      requestId,
      fatal: fatal === true,
      ...(details !== undefined ? { details } : {}),
    });
  };

  let closed = false;
  let initPromise = null;
  let startedAt = nowMs();
  let info = null;
  let nodeMod;
  let svcMod;
  let credMod;
  let v4Mod;
  let cipher;
  let services;
  let projectSvc;
  let taskSvc;
  let modelSvc;
  let fileSvc;
  let gitSvc;
  let broadcastSvc;
  let rawAgent;
  let scope;
  let agent;
  let broadcastSubscription;
  let defaultSelection = null;
  let terminalSvc = null;
  let oauthSvc = null;
  let nodePtyFallbackModule = null;
  let terminalFallbackSeq = 0;
  let browserExtModule = null;
  let browserExtBackendModule = null;
  let browserExtBackend = null;
  let browserExtBackendStarting = null;
  let browserExtBackendSubscription = null;
  let browserExtServer = null;
  let browserExtStarting = null;
  let browserExtGeneration = 0;
  let browserExtLastError = null;
  let browserExtStopping = false;
  let lastOAuthStart = null;
  let oauthSessionSubscription = null;
  let oauthPollTimer = null;
  let oauthPollDeadlineTimer = null;
  let oauthPollGeneration = 0;
  let oauthPollInFlight = false;
  let oauthPollingActive = false;
  const oauthFlowGuard = createOAuthFlowGuard();
  const oauthFlowState = oauthFlowGuard.state;
  let settingSvc = null;
  let settingUpdateSubscription = null;
  let sessionSvc = null;
  let commandsSvc = null;
  let providerSettingsSvc = null;
  let usageStatsSvc = null;
  let codingPlanSubscriptionSvc = null;
  let serviceAccessor = null;
  let accountSyncPromise = null;
  let accountSyncInFlight = false;
  let modelChangeSubscription = null;
  let modelsChangedTimer = null;
  let automationRepo = null;
  const cronRunSubscriptions = new Map();
  let offPeakTaskRepo = null;
  let schedulerTimer = null;
  let schedulerTickInFlight = null;
  let schedulerDisposed = false;
  let schedulerRecoveredOffPeak = false;
  let schedulerStdinStopListener = null;
  const offPeakRetryAt = new Map();
  const offPeakRetryAttempts = new Map();
  const offPeakInFlight = new Set();
  const offPeakRunSubscriptions = new Map();
  const SCHEDULER_POLL_INTERVAL_MS = 20_000;
  const SCHEDULER_MISFIRE_GRACE_MS = 5 * 60_000;
  const OFF_PEAK_DISPATCH_RETRY_BASE_MS = 30_000;
  const OFF_PEAK_DISPATCH_RETRY_CAP_MS = 15 * 60_000;
  // 续跑提示词与官方 host 一致：恢复中断的执行时接续剩余工作，而不是从头重做。
  const OFF_PEAK_RESUME_PROMPT = "Continue the previous task from where it left off. The run was interrupted (app restart or execution window expired). Do not start over; review what has already been done and complete the remaining work.";

  const subsBySubId = new Map();
  // agent.prewarm：按工作区去重进行中的预热并记录已热身的工作区（子进程退出后需可重试）。
  const prewarmInFlightByWorkspace = new Map();
  const prewarmedWorkspaces = new Set();
  const activeByTopic = new Map();
  const pendingByTopic = new Map();
  const workspaceFrameWatchers = new Map();
  const taskWatchers = new Map();
  const taskMetaCache = new Map();
  const sessionWorkspaces = new Map();
  const terminals = new Map();
  const browserConnections = new Map();
  let assembler;

  const DEFAULT_LOGIN_URL = "https://zcode.z.ai/app/oauth/login?redirect=zcode%3A%2F%2Foauth%2Fcallback";

  function redirect() {
    redirectConsoleToStderr();
  }

  async function prepareCredentialSecret(nodeModRef) {
    const appConfigDir = nodeModRef.getAppConfigDir();
    await mkdir(appConfigDir, { recursive: true, mode: 0o700 });
    const credentialsFilePath = nodeModRef.getCredentialsFilePath();
    const credentialsDir = dirname(credentialsFilePath);
    await mkdir(credentialsDir, { recursive: true, mode: 0o700 });
    const env = process.env;
    if (!env.ZCODE_CREDENTIAL_SECRET && !env.ZCODE_CREDENTIAL_SECRET_FILE) {
      const secretPath = join(credentialsDir, "credential-secret");
      let exists = false;
      try {
        const info = await stat(secretPath);
        exists = info.isFile();
      } catch (error) {
        if (error && error.code !== "ENOENT") throw error;
      }
      if (!exists) {
        const secretValue = randomBytes(32).toString("hex");
        try {
          await writeFile(secretPath, secretValue, { mode: 0o600, flag: "wx" });
          await chmod(secretPath, 0o600);
        } catch (error) {
          if (!error || error.code !== "EEXIST") throw error;
        }
      }
    }
    return credentialsFilePath;
  }

  function makeAgentResolver() {
    return (context) => ({
      command: process.execPath,
      args: [cliPath, "app-server", "--stdio"],
      cwd: context.workspacePath,
    });
  }

  function ensureFrameWatcher(workspacePath, workspaceIdentity) {
    const key = (workspaceIdentity && workspaceIdentity.trim()) || workspacePath;
    if (workspaceFrameWatchers.has(key)) return;
    const target = {
      workspacePath,
      ...(workspaceIdentity ? { workspaceIdentity } : {}),
    };
    try {
      const subscription = agent.onDynamicConversationFrame(target)((wire) => onWireFrame(wire));
      workspaceFrameWatchers.set(key, subscription);
    } catch (error) {
      log(`failed to attach conversation frame watcher: ${error && error.message}`);
    }
  }

  function ensureTaskWatcher(workspacePath, workspaceIdentity) {
    if (!workspacePath) return;
    const key = (workspaceIdentity && workspaceIdentity.trim()) || workspacePath;
    if (taskWatchers.has(key)) return;
    const target = {
      workspacePath,
      ...(workspaceIdentity ? { workspaceIdentity } : {}),
    };
    try {
      const subscription = taskSvc.onDynamicWorkspaceEvent(target)((event) => {
        void onWorkspaceTaskEvent(event);
      });
      taskWatchers.set(key, subscription);
    } catch (error) {
      log(`failed to attach task watcher: ${error && error.message}`);
    }
  }

  function onWireFrame(wire) {
    if (closed || !wire || typeof wire !== "object") return;
    const topic = wire.topic;
    const subscriptionId = wire.subscriptionId;
    if (typeof topic !== "string" || typeof subscriptionId !== "string") return;
    if (!topic.startsWith("conversation/")) return;
    const sub = subsBySubId.get(subscriptionId);
    if (sub) {
      if (sub.replaced) return;
      if (sub.live) deliverWire(sub, wire);
      else sub.bufferedFrames.push(wire);
      return;
    }
    const tokens = pendingByTopic.get(topic);
    if (tokens && tokens.length > 0) {
      for (const token of tokens) token.frames.push(wire);
    }
  }

  function deliverWire(sub, wire) {
    if (closed || sub.replaced) return;
    let events;
    try {
      events = assembler.accept(wire, nowMs());
    } catch (error) {
      emitBridgeError(
        "proto.frameAssemblyFault",
        `wire frame assembly failed: ${error && error.message ? error.message : String(error)}`,
        false,
        { sessionId: sub.sessionId, subscriptionId: sub.subscriptionId },
      );
      return;
    }
    for (const event of events) {
      if (closed || sub.replaced) return;
      if (event.kind === "complete") {
        handleLogicalFrame(sub, event.frame, event.deliveryKind);
      } else if (event.kind === "fault") {
        const fault = event.fault ?? {};
        emitBridgeError(
          typeof fault.reasonCode === "string" && fault.reasonCode ? fault.reasonCode : "proto.frameAssemblyFault",
          `wire frame assembly failed: ${fault.reasonCode ?? "unknown"}`,
          false,
          { ...fault, sessionId: sub.sessionId, subscriptionId: sub.subscriptionId },
        );
      }
    }
  }

  function emitPermissionEvent(sub, action, interactionId, kind, interaction) {
    emit("session.permission", {
      sessionId: sub.sessionId,
      workspacePath: sub.workspacePath,
      ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
      subscriptionId: sub.subscriptionId,
      action,
      interactionId,
      kind,
      interaction: action === "request" ? interaction : null,
    });
  }

  function emitPermissionDiff(sub, previousList, nextList) {
    const prev = Array.isArray(previousList) ? previousList : [];
    const next = Array.isArray(nextList) ? nextList : [];
    const prevMap = new Map();
    for (const item of prev) {
      if (item && typeof item.interactionId === "string") prevMap.set(item.interactionId, item);
    }
    const nextMap = new Map();
    for (const item of next) {
      if (item && typeof item.interactionId === "string") nextMap.set(item.interactionId, item);
    }
    for (const [id, old] of prevMap) {
      if (!nextMap.has(id)) {
        emitPermissionEvent(sub, "resolved", id, old.kind ?? "permission", null);
      }
    }
    for (const [id, cur] of nextMap) {
      const old = prevMap.get(id);
      let changed = !old;
      if (old) {
        try {
          changed = JSON.stringify(old) !== JSON.stringify(cur);
        } catch {
          changed = true;
        }
      }
      if (changed) {
        emitPermissionEvent(sub, "request", id, cur.kind ?? "permission", cur);
      }
    }
  }

  function deriveStatus(sub) {
    const st = sub.state || {};
    const control = isPlainObject(st.control) ? st.control : {};
    const config = isPlainObject(st.config) ? st.config : {};
    const meta = isPlainObject(st.meta) ? st.meta : {};
    const bg = Array.isArray(st.backgroundWorks) ? st.backgroundWorks : [];
    const activeWorks = Array.isArray(control.activeWorks) ? control.activeWorks : [];
    const pending = Array.isArray(st.pendingInteractions) ? st.pendingInteractions : [];
    let pendingInteraction = null;
    if (pending.length > 0) {
      let permissionCount = 0;
      let userInputCount = 0;
      for (const item of pending) {
        if (item?.kind === "permission") permissionCount += 1;
        else if (item?.kind === "userInput") userInputCount += 1;
      }
      pendingInteraction = { permissionCount, userInputCount };
    }
    return {
      sessionId: sub.sessionId,
      workspacePath: sub.workspacePath,
      ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
      subscriptionId: sub.subscriptionId,
      revision: typeof st.revision === "number" ? st.revision : 0,
      phase: control.phase ?? "draft",
      sessionEnded: control.sessionEnded === true,
      canStop: control.canStop === true,
      stopState: control.stopState ?? "idle",
      stopTargetKind: control.stopTargetKind ?? "unknown",
      activeWorkCount: activeWorks.length,
      hasBackgroundWork: bg.some((work) => work && work.status === "running"),
      title: meta.title ?? "",
      titleSource: meta.titleSource ?? "default",
      provider: config.provider ?? "",
      model: config.model ?? "",
      thought: config.thought ?? "",
      mode: config.mode ?? "build",
      lastError: control.lastError ?? null,
      pendingInteraction,
    };
  }

  function replaceWorkflowRuns(sub, state) {
    const map = new Map();
    const runs = Array.isArray(state?.runs) ? state.runs : [];
    for (const run of runs) {
      if (run && typeof run.runId === "string") map.set(run.runId, run);
    }
    sub.workflowRuns = map;
  }

  function claimSnapshot(sub, snapshot) {
    sub.state = {
      revision: typeof snapshot.revision === "number" ? snapshot.revision : 0,
      control: snapshot.control ?? null,
      meta: snapshot.meta ?? null,
      config: snapshot.config ?? null,
      backgroundWorks: Array.isArray(snapshot.backgroundWorks) ? snapshot.backgroundWorks : [],
      pendingInteractions: Array.isArray(snapshot.pendingInteractions)
        ? snapshot.pendingInteractions
        : [],
    };
    replaceWorkflowRuns(sub, snapshot.workflowRuns);
    sessionWorkspaces.set(sub.sessionId, {
      workspacePath: sub.workspacePath,
      ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
    });
    const waiters = sub.snapshotWaiters.splice(0);
    for (const waiter of waiters) waiter.resolve(sub.state);
  }

  function handleLogicalFrame(sub, frame, deliveryKind) {
    if (closed || sub.replaced || !frame || typeof frame !== "object") return;
    if (frame.subscriptionId !== sub.subscriptionId) return;
    const payload = frame.payload;
    if (!payload || typeof payload !== "object") return;
    const base = {
      sessionId: sub.sessionId,
      workspacePath: sub.workspacePath,
      ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
      subscriptionId: sub.subscriptionId,
      topic: frame.topic ?? sub.topic,
    };
    if (payload.kind === "snapshot") {
      const snapshot = payload.snapshot;
      if (!snapshot || typeof snapshot !== "object") return;
      const previousPending = sub.state?.pendingInteractions ?? [];
      if (typeof snapshot.logEpoch === "string") sub.logEpoch = snapshot.logEpoch;
      emit("session.snapshot", {
        ...base,
        logEpoch: sub.logEpoch,
        fromSeq: typeof frame.fromSeq === "number" ? frame.fromSeq : 0,
        toSeq: frame.toSeq,
        sentAt: frame.sentAt,
        snapshot,
      });
      const nextPending = Array.isArray(snapshot.pendingInteractions) ? snapshot.pendingInteractions : [];
      emitPermissionDiff(sub, previousPending, nextPending);
      claimSnapshot(sub, snapshot);
      const status = deriveStatus(sub);
      sub.lastStatusJson = JSON.stringify(status);
      emit("session.status", status);
      return;
    }
    if (payload.kind === "deltas") {
      const deltas = Array.isArray(payload.deltas) ? payload.deltas : [];
      emit("session.delta", {
        ...base,
        fromSeq: frame.fromSeq,
        toSeq: frame.toSeq,
        sentAt: frame.sentAt,
        deltas,
      });
      if (!sub.state) {
        sub.state = {
          revision: 0,
          control: null,
          meta: null,
          config: null,
          backgroundWorks: [],
          pendingInteractions: [],
        };
      }
      for (const delta of deltas) {
        if (!delta || typeof delta !== "object") continue;
        if (delta.op === "workflowRun.updated" && isPlainObject(delta) && typeof delta.runId === "string") {
          const existing = sub.workflowRuns?.get(delta.runId);
          if (existing) {
            const merged = { ...existing };
            if (isPlainObject(delta.run)) {
              const next = { ...merged };
              for (const [key, value] of Object.entries(delta.run)) {
                if (value !== undefined) next[key] = value;
              }
              if (Array.isArray(delta.cleared)) {
                for (const key of delta.cleared) delete next[key];
              }
              merged.status = next.status ?? merged.status;
              merged.error = next.error ?? merged.error;
              merged.resultPreview = next.resultPreview ?? merged.resultPreview;
              merged.nodes = Array.isArray(next.nodes) ? next.nodes : merged.nodes;
            }
            if (Array.isArray(delta.removedNodes) || Array.isArray(delta.nodes)) {
              const nodeMap = new Map();
              for (const node of merged.nodes ?? []) {
                if (node && typeof node.siteId === "string") {
                  nodeMap.set(`${node.siteId}:${node.ordinal}`, node);
                }
              }
              for (const ref of delta.removedNodes ?? []) {
                if (ref && typeof ref.siteId === "string") nodeMap.delete(`${ref.siteId}:${ref.ordinal}`);
              }
              for (const node of delta.nodes ?? []) {
                if (node && typeof node.siteId === "string") {
                  const key = `${node.siteId}:${node.ordinal}`;
                  nodeMap.set(key, { ...(nodeMap.get(key) ?? {}), ...node });
                }
              }
              merged.nodes = [...nodeMap.values()];
            }
            sub.workflowRuns.set(delta.runId, merged);
          }
          continue;
        }
        if (delta.op === "workflowRun.removed" && typeof delta.runId === "string") {
          sub.workflowRuns?.delete(delta.runId);
          continue;
        }
        if (delta.op !== "state.updated") continue;
        const patch = delta.patch;
        if (!isPlainObject(patch)) continue;
        if (patch.revision !== undefined) sub.state.revision = patch.revision;
        if (patch.control !== undefined) sub.state.control = patch.control;
        if (patch.meta !== undefined) sub.state.meta = patch.meta;
        if (patch.config !== undefined) sub.state.config = patch.config;
        if (patch.backgroundWorks !== undefined) sub.state.backgroundWorks = patch.backgroundWorks;
        if (patch.pendingInteractions !== undefined && Array.isArray(patch.pendingInteractions)) {
          const previousPending = sub.state.pendingInteractions ?? [];
          emitPermissionDiff(sub, previousPending, patch.pendingInteractions);
          sub.state.pendingInteractions = patch.pendingInteractions;
        }
        if (patch.workflowRuns !== undefined) {
          replaceWorkflowRuns(sub, patch.workflowRuns);
        }
      }
      const status = deriveStatus(sub);
      const serialized = JSON.stringify(status);
      if (serialized !== sub.lastStatusJson) {
        sub.lastStatusJson = serialized;
        emit("session.status", status);
      }
    }
  }

  function findActiveSub(sessionId, workspacePath) {
    const topic = `conversation/${sessionId}`;
    const subId = activeByTopic.get(topic);
    if (!subId) return null;
    const sub = subsBySubId.get(subId);
    if (!sub || sub.replaced) return null;
    if (workspacePath && sub.workspacePath !== workspacePath) return null;
    return sub;
  }

  function waitForSnapshot(sub, timeoutMs = 8000) {
    if (sub.state) return Promise.resolve(sub.state);
    return new Promise((resolvePromise, rejectPromise) => {
      const waiter = {
        resolve(value) {
          clearTimeout(timer);
          resolvePromise(value);
        },
      };
      const timer = setTimeout(() => {
        const index = sub.snapshotWaiters.indexOf(waiter);
        if (index >= 0) sub.snapshotWaiters.splice(index, 1);
        rejectPromise(
          new BridgeError(
            "zcode.upstream_error",
            "Timed out waiting for session snapshot",
            { cause: "snapshot_timeout", sessionId: sub.sessionId },
          ),
        );
      }, timeoutMs);
      sub.snapshotWaiters.push(waiter);
    });
  }

  function cacheTaskMeta(task) {
    if (!task || typeof task.taskId !== "string") return;
    const key = `${task.workspacePath ?? ""}\u0000${task.taskId}`;
    taskMetaCache.set(key, {
      projectId: task.projectId ?? null,
      hostId: task.hostId ?? "local",
      pinned: task.pinned === true,
      archived: task.archived === true,
    });
  }

  function cachedTaskExtras(taskId, workspacePath) {
    const key = `${workspacePath ?? ""}\u0000${taskId}`;
    return taskMetaCache.get(key);
  }

  function subscriptionPhaseFor(taskId, workspacePath) {
    const sub = findActiveSub(taskId, workspacePath);
    if (!sub || !sub.state) return undefined;
    const phase = sub.state.control?.phase;
    return typeof phase === "string" ? phase : undefined;
  }

  function sessionSummaryForTask(task) {
    const extra = cachedTaskExtras(task.taskId ?? task.sessionId, task.workspacePath) ?? {};
    const phase = subscriptionPhaseFor(task.taskId ?? task.sessionId, task.workspacePath);
    return summarizeTask(task, {
      ...extra,
      ...(phase !== undefined ? { phase } : {}),
    });
  }

  async function readTaskIndex() {
    return projectSvc.readTree({ includeDeleted: false, includeDeletedTasks: false, includeTasks: true });
  }

  async function findTaskSummary(sessionId, workspacePath) {
    try {
      const tree = await readTaskIndex();
      const task = (tree.tasks ?? []).find(
        (item) => item.taskId === sessionId && (!workspacePath || item.workspacePath === workspacePath),
      );
      if (task) {
        cacheTaskMeta(task);
        return sessionSummaryForTask(task);
      }
    } catch {
      /* ignore cache lookup failures */
    }
    return null;
  }

  function mapTaskRealtimeReason(reason) {
    const allowed = new Set([
      "task_created",
      "task_deleted",
      "task_meta_changed",
      "task_title_changed",
      "task_status_changed",
      "task_model_changed",
      "task_archived",
      "task_unarchived",
      "task_pinned",
      "task_unpinned",
      "user_message_saved",
      "assistant_message_saved",
    ]);
    return allowed.has(reason) ? reason : "task_meta_changed";
  }

  async function onWorkspaceTaskEvent(event) {
    if (closed || !event || event.type !== "workspace_task_list_changed") return;
    const workspacePath = event.workspacePath;
    if (typeof workspacePath !== "string") return;
    const workspaceIdentity = event.workspaceIdentity;
    const sessionId = event.taskId ?? event.taskMeta?.taskId ?? null;
    let session = null;
    if (event.taskMeta) {
      let extras = cachedTaskExtras(event.taskMeta.taskId, event.taskMeta.workspacePath ?? workspacePath);
      if (!extras) {
        const found = await findTaskSummary(event.taskMeta.taskId, event.taskMeta.workspacePath ?? workspacePath);
        if (found) {
          session = found;
        }
        extras = cachedTaskExtras(event.taskMeta.taskId, event.taskMeta.workspacePath ?? workspacePath) ?? {};
      }
      if (!session) {
        const mergedMeta = {
          ...event.taskMeta,
          projectId: extras.projectId ?? null,
          hostId: extras.hostId ?? "local",
          pinned: extras.pinned === true,
          archived: extras.archived === true,
        };
        const phase = subscriptionPhaseFor(mergedMeta.taskId, mergedMeta.workspacePath ?? workspacePath);
        session = summarizeTask(mergedMeta, {
          ...(phase !== undefined ? { phase } : {}),
        });
      }
    } else if (sessionId) {
      session = await findTaskSummary(sessionId, workspacePath);
    }
    if (closed) return;
    emit("sessions.changed", {
      workspacePath,
      ...(workspaceIdentity ? { workspaceIdentity } : {}),
      sessionId: sessionId ?? session?.sessionId ?? null,
      reason: mapTaskRealtimeReason(event.reason),
      session,
      at: nowMs(),
    });
  }

  async function collectAllowedRoots() {
    const roots = new Set();
    try {
      const tree = await projectSvc.readTree({
        includeDeleted: false,
        includeDeletedTasks: false,
        includeTasks: true,
      });
      for (const project of tree.projects ?? []) {
        for (const root of project.roots ?? []) {
          if (typeof root?.rootPath === "string") roots.add(resolve(root.rootPath));
        }
        if (typeof project.primaryRoot === "string") roots.add(resolve(project.primaryRoot));
      }
      for (const task of tree.tasks ?? []) {
        if (typeof task.workspacePath === "string") roots.add(resolve(task.workspacePath));
        if (typeof task.cwd === "string") roots.add(resolve(task.cwd));
        if (typeof task.worktreeRoot === "string") roots.add(resolve(task.worktreeRoot));
      }
    } catch {
      /* fall back to active subscriptions */
    }
    for (const sub of subsBySubId.values()) {
      if (!sub.replaced) roots.add(resolve(sub.workspacePath));
    }
    return [...roots];
  }

  async function assertPathAllowed(requestedPath, { allowMissing = false } = {}) {
    const normalized = resolve(requestedPath);
    const lexicalRoots = await collectAllowedRoots();
    const lexicallyAllowed = lexicalRoots.some((root) => isWithin(root, normalized));
    if (!lexicallyAllowed) {
      fail("zcode.path_outside_workspace", `Path is outside allowed workspace roots: ${requestedPath}`, {
        path: requestedPath,
        allowedRoots: lexicalRoots,
      });
    }
    let realTarget = null;
    try {
      realTarget = await realpath(normalized);
    } catch (error) {
      if (!allowMissing) {
        if (error && error.code === "ENOENT") {
          fail("zcode.upstream_error", `Path does not exist: ${requestedPath}`, {
            cause: "ENOENT",
            path: requestedPath,
          });
        }
        throw error;
      }
      return { path: normalized, allowedRoots: lexicalRoots, realPath: normalized };
    }
    const realRoots = [];
    for (const root of lexicalRoots) {
      try {
        realRoots.push(await realpath(root));
      } catch {
        realRoots.push(root);
      }
    }
    if (!realRoots.some((root) => isWithin(root, realTarget))) {
      fail("zcode.path_outside_workspace", `Path resolves outside allowed workspace roots: ${requestedPath}`, {
        path: requestedPath,
        allowedRoots: lexicalRoots,
      });
    }
    return { path: normalized, allowedRoots: lexicalRoots, realPath: realTarget ?? normalized };
  }

  function mapZcodeError(error, context = {}) {
    if (error && error.isBridgeError) return error;
    const message = error && typeof error.message === "string" ? error.message : String(error);
    const rawCode = error && error.code !== undefined ? error.code : undefined;
    const codeText = rawCode !== undefined ? String(rawCode) : "";
    const haystack = `${codeText} ${message}`;
    if (
      /ZCODE_AGENT_RUNTIME_UNAVAILABLE|agent server command is not configured|runtime_unavailable|failed to spawn|spawn .*ENOENT/i.test(
        haystack,
      )
    ) {
      return new BridgeError(
        "zcode.runtime_unavailable",
        message,
        {
          ...(context.workspacePath ? { workspaceKey: context.workspacePath } : {}),
          cause: message,
        },
      );
    }
    if (/ZCODE_AGENT_PROVIDER_NOT_READY/.test(haystack)) {
      const data = error && isPlainObject(error.data) ? { ...error.data } : undefined;
      return new BridgeError("zcode.upstream_error", message, {
        cause: message,
        code: codeText || "ZCODE_AGENT_PROVIDER_NOT_READY",
        ...(data ? { data } : {}),
      });
    }
    if (
      /ZCODE_AGENT_SESSION_NOT_FOUND|session_not_found|session-not-found|session not found/i.test(haystack) ||
      (rawCode === -32004 && context.sessionId)
    ) {
      return new BridgeError("zcode.session_not_found", message, {
        sessionId: context.sessionId ?? null,
        ...(context.workspacePath ? { workspacePath: context.workspacePath } : {}),
      });
    }
    return new BridgeError("zcode.upstream_error", message, {
      cause: message,
      ...(codeText ? { code: codeText } : {}),
    });
  }

  function commandEnvelope({ sessionId, type, payload, baseRevision, baseLogEpoch }) {
    return {
      commandId: uuidv7(),
      clientId: CLIENT_ID,
      sessionId: sessionId ?? null,
      ...(baseRevision !== undefined ? { baseRevision } : {}),
      ...(baseLogEpoch !== undefined ? { baseLogEpoch } : {}),
      type,
      payload,
      issuedAt: nowMs(),
    };
  }

  function commandTarget(params) {
    return {
      sessionId: params.sessionId,
      workspacePath: params.workspacePath,
      ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
    };
  }

  async function dispatchAgentCommand(params, { sessionId, type, payload, baseRevision, baseLogEpoch }) {
    const envelope = commandEnvelope({
      sessionId: sessionId ?? params.sessionId,
      type,
      payload,
      baseRevision,
      baseLogEpoch,
    });
    try {
      return await agent.sendConversationCommandV4({
        ...commandTarget(params),
        ...(sessionId !== undefined ? { sessionId } : {}),
        envelope,
      });
    } catch (error) {
      throw mapZcodeError(error, { workspacePath: params.workspacePath, sessionId: sessionId ?? params.sessionId });
    }
  }

  function commandResponse(ack) {
    return { ok: true, ...(ack !== undefined ? { ack } : {}) };
  }

  function isDirectoryPath(value) {
    try {
      return statSync(value).isDirectory();
    } catch {
      return false;
    }
  }

  function resolveTerminalCwd(cwd) {
    if (cwd !== undefined) {
      const resolved = resolve(cwd);
      if (!isDirectoryPath(resolved)) {
        throw invalidParams([{ path: "cwd", message: "cwd must be an existing directory" }]);
      }
      return resolved;
    }
    // 不用 "/" 兜底：Windows 上会落到当前盘根目录，homedir() 才是用户目录。
    const candidates = [process.env.HOME, homedir()];
    for (const candidate of candidates) {
      if (typeof candidate === "string" && candidate && isDirectoryPath(candidate)) {
        return resolve(candidate);
      }
    }
    fail("zcode.upstream_error", "No usable working directory for terminal", { cause: "no_terminal_cwd" });
  }

  async function loadNodePtyFallback() {
    if (nodePtyFallbackModule) return nodePtyFallbackModule;
    try {
      const requireFromZcode = createRequire(join(zcodeRoot, "package.json"));
      const loaded = requireFromZcode("node-pty");
      nodePtyFallbackModule = loaded && loaded.default && typeof loaded.default.spawn === "function" ? loaded.default : loaded;
      if (!nodePtyFallbackModule || typeof nodePtyFallbackModule.spawn !== "function") {
        throw new Error("node-pty did not export spawn()");
      }
      return nodePtyFallbackModule;
    } catch (error) {
      throw new BridgeError(
        "zcode.upstream_error",
        `node-pty is unavailable in this runtime: ${error && error.message ? error.message : String(error)}`,
        { cause: error && error.message ? error.message : String(error) },
      );
    }
  }

  function resolveFallbackShell() {
    if (process.platform === "win32") {
      // Windows 没有 /bin/* 路径；优先系统 ComSpec，再回退 PowerShell/cmd。
      const candidates = [process.env.ComSpec, "powershell.exe", "cmd.exe"];
      for (const candidate of candidates) {
        if (typeof candidate !== "string" || !candidate) continue;
        if (!isAbsolute(candidate)) return candidate;
        try {
          const info = statSync(candidate);
          if (info.isFile()) return candidate;
        } catch {
          /* try next */
        }
      }
      return "cmd.exe";
    }
    const candidates = [process.env.SHELL, "/bin/zsh", "/bin/bash", "/bin/sh"];
    for (const candidate of candidates) {
      if (!candidate) continue;
      try {
        const info = statSync(candidate);
        if (info.isFile()) return candidate;
      } catch {
        /* try next */
      }
    }
    return "/bin/sh";
  }

  function emitTerminalExitAndCleanup(id, entry, code) {
    emit("terminal.exit", { id, exitCode: typeof code === "number" ? code : 0 });
    if (terminals.get(id) === entry) terminals.delete(id);
    try {
      entry.dataSub?.dispose?.();
    } catch {
      /* ignore */
    }
    try {
      entry.exitSub?.dispose?.();
    } catch {
      /* ignore */
    }
  }

  async function disposeTerminalEntry(id, { callService = true } = {}) {
    const entry = terminals.get(id);
    if (!entry) return;
    terminals.delete(id);
    try {
      entry.dataSub?.dispose?.();
    } catch {
      /* ignore */
    }
    try {
      entry.exitSub?.dispose?.();
    } catch {
      /* ignore */
    }
    if (entry.kind === "service") {
      if (callService && terminalSvc && typeof terminalSvc.dispose === "function") {
        try {
          await terminalSvc.dispose({ id: entry.serviceId });
        } catch {
          /* ignore */
        }
      }
    } else if (entry.pty) {
      try {
        entry.pty.kill();
      } catch {
        /* ignore */
      }
    }
  }

  async function createTerminalHandle(params) {
    const issues = [];
    const cwdParam = optString(params, "cwd", issues, { nonEmpty: true });
    let cols = 80;
    if (params.cols !== undefined) {
      if (
        typeof params.cols !== "number" ||
        !Number.isInteger(params.cols) ||
        params.cols < 1 ||
        params.cols > 4000
      ) {
        issues.push({ path: "cols", message: "cols must be an integer between 1 and 4000" });
      } else {
        cols = params.cols;
      }
    }
    let rows = 24;
    if (params.rows !== undefined) {
      if (
        typeof params.rows !== "number" ||
        !Number.isInteger(params.rows) ||
        params.rows < 1 ||
        params.rows > 2000
      ) {
        issues.push({ path: "rows", message: "rows must be an integer between 1 and 2000" });
      } else {
        rows = params.rows;
      }
    }
    const title = optString(params, "title", issues, { nonEmpty: false });
    finalizeValidation(issues);
    const resolvedCwd = resolveTerminalCwd(cwdParam);
    if (terminalSvc && typeof terminalSvc.create === "function") {
      let created;
      try {
        created = await terminalSvc.create({ cols, rows, cwd: resolvedCwd });
      } catch (error) {
        throw mapZcodeError(error, { workspacePath: resolvedCwd });
      }
      const id = String(created.id);
      const entry = {
        kind: "service",
        serviceId: created.id,
        shell: created.shell,
        cwd: resolvedCwd,
        cols,
        rows,
        title,
      };
      try {
        entry.dataSub = terminalSvc.onDynamicData(created.id)((data) => {
          if (closed) return;
          emit("terminal.data", { id, data: typeof data === "string" ? data : String(data) });
        });
        entry.exitSub = terminalSvc.onDynamicExit(created.id)((code) => {
          if (closed) return;
          emitTerminalExitAndCleanup(id, entry, code);
        });
      } catch (error) {
        try {
          entry.dataSub?.dispose?.();
        } catch {
          /* ignore */
        }
        try {
          entry.exitSub?.dispose?.();
        } catch {
          /* ignore */
        }
        try {
          await terminalSvc.dispose({ id: created.id });
        } catch {
          /* ignore */
        }
        throw mapZcodeError(error, { workspacePath: resolvedCwd });
      }
      terminals.set(id, entry);
      return {
        id,
        shell: created.shell,
        cwd: resolvedCwd,
        cols,
        rows,
        ...(title !== undefined ? { title } : {}),
      };
    }
    const nodePty = await loadNodePtyFallback();
    const shell = resolveFallbackShell();
    const id = `term-${++terminalFallbackSeq}`;
    let pty;
    try {
      pty = nodePty.spawn(shell, [], {
        name: "xterm-256color",
        cols,
        rows,
        cwd: resolvedCwd,
        env: process.env,
      });
    } catch (error) {
      throw mapZcodeError(error, { workspacePath: resolvedCwd });
    }
    const entry = { kind: "pty", pty, shell, cwd: resolvedCwd, cols, rows, title };
    pty.onData((data) => {
      if (closed) return;
      emit("terminal.data", { id, data: typeof data === "string" ? data : String(data) });
    });
    pty.onExit(({ exitCode }) => {
      if (closed) return;
      emitTerminalExitAndCleanup(id, entry, exitCode);
    });
    terminals.set(id, entry);
    return {
      id,
      shell,
      cwd: resolvedCwd,
      cols,
      rows,
      ...(title !== undefined ? { title } : {}),
    };
  }

  function browserExtExtensionPath() {
    const candidate = join(zcodeRoot, "packages", "desktop", "resources", "chrome-extension");
    return existsSync(candidate) ? candidate : undefined;
  }

  function normalizeBrowserExtTab(info) {
    return {
      id: info.tabId,
      ...(typeof info.windowId === "number" ? { windowId: info.windowId } : {}),
      title: typeof info.title === "string" ? info.title : "",
      url: typeof info.url === "string" ? info.url : "",
      active: info.active === true,
      attached: false,
    };
  }

  function browserExtStatus() {
    const listening = Boolean(browserExtServer && typeof browserExtServer.port === "number");
    const connections = [...browserConnections.values()];
    const tabs = [];
    for (const entry of connections) {
      for (const tab of entry.tabs) tabs.push(tab);
    }
    const first = connections[0];
    const extVersion = first?.connection?.hello?.extensionVersion;
    const extensionPath = browserExtExtensionPath();
    return {
      running: listening,
      ...(listening ? { port: browserExtServer.port, host: "127.0.0.1" } : {}),
      connected: connections.length > 0,
      ...(typeof extVersion === "string" && extVersion ? { extensionVersion: extVersion } : {}),
      ...(extensionPath ? { extensionPath } : {}),
      generation: browserExtGeneration,
      tabs,
      ...(browserExtLastError ? { error: browserExtLastError } : {}),
    };
  }

  function emitBrowserExtChanged() {
    if (closed) return;
    emit("browserExt.changed", browserExtStatus());
  }

  async function refreshBrowserConnectionTabs(entry) {
    if (!entry || !entry.connection || entry.connection.closed) return;
    try {
      const list = await entry.connection.request("tabs.list", {}, { timeoutMs: 3000 });
      if (Array.isArray(list)) entry.tabs = list.map(normalizeBrowserExtTab);
    } catch {
      /* keep last known tabs when the extension cannot answer */
    }
  }

  function browserBridgeLogger() {
    return {
      info: (message) => log(String(message)),
      warn: (message) => log(String(message)),
      debug: (message) => log(String(message)),
    };
  }

  function onBrowserExtConnection(connection) {
    const entry = { connection, tabs: [], hello: connection.hello };
    browserConnections.set(connection.id, entry);
    browserExtGeneration += 1;
    try {
      connection.onEvent((event) => {
        if (typeof event === "string" && event.startsWith("tabs.")) {
          void refreshBrowserConnectionTabs(entry).then(() => {
            if (!browserExtStopping) emitBrowserExtChanged();
          });
        }
      });
      connection.onClose(() => {
        browserConnections.delete(connection.id);
        browserExtGeneration += 1;
        if (!browserExtStopping) emitBrowserExtChanged();
      });
    } catch (error) {
      log(`browser extension connection setup failed: ${error && error.message}`);
    }
    if (browserExtBackend && typeof browserExtBackend.attachConnection === "function") {
      try {
        browserExtBackend.attachConnection(connection);
      } catch (error) {
        log(`browser extension backend attach failed: ${error && error.message ? error.message : String(error)}`);
      }
    }
    void refreshBrowserConnectionTabs(entry).then(() => {
      if (!browserExtStopping) emitBrowserExtChanged();
    });
    emitBrowserExtChanged();
  }

  async function loadBrowserExtModule() {
    if (browserExtModule) return browserExtModule;
    const bundled = getBundledModules();
    if (bundled && bundled.chromeExtMod) {
      browserExtModule = bundled.chromeExtMod;
      return browserExtModule;
    }
    if (!stateCache.tsx) await loadZcodeModules(zcodeRoot);
    const mod = await stateCache.tsx.import(
      join(zcodeRoot, "packages", "desktop", "src", "main", "browserView", "chromeExtension", "chromeExtensionBridgeServer.ts"),
      import.meta.url,
    );
    browserExtModule = mod;
    return mod;
  }

  async function loadBrowserExtBackendModule() {
    if (browserExtBackendModule) return browserExtBackendModule;
    const bundled = getBundledModules();
    if (bundled && bundled.chromeExtBackendMod) {
      browserExtBackendModule = bundled.chromeExtBackendMod;
      return browserExtBackendModule;
    }
    if (!stateCache.tsx) await loadZcodeModules(zcodeRoot);
    const mod = await stateCache.tsx.import(
      join(
        zcodeRoot,
        "packages",
        "desktop",
        "src",
        "main",
        "browserView",
        "chromeExtension",
        "chromeExtensionBrowserBackend.ts",
      ),
      import.meta.url,
    );
    browserExtBackendModule = mod;
    return mod;
  }

  async function ensureBrowserExtBackend() {
    if (browserExtBackend) return browserExtBackend;
    if (browserExtBackendStarting) return await browserExtBackendStarting;
    browserExtBackendStarting = (async () => {
      try {
        const mod = await loadBrowserExtBackendModule();
        const BackendCtor = mod.ChromeExtensionBrowserBackend;
        if (typeof BackendCtor !== "function") {
          throw new Error("ChromeExtensionBrowserBackend export unavailable");
        }
        const backend = new BackendCtor({ logger: browserBridgeLogger() });
        if (typeof backend.onDescriptorsChanged === "function") {
          try {
            const subscription = backend.onDescriptorsChanged(() => {
              if (closed || browserExtStopping) return;
              emitBrowserExtChanged();
            });
            if (typeof subscription === "function") browserExtBackendSubscription = subscription;
          } catch (error) {
            log(
              `browser extension descriptors subscription failed: ${error && error.message ? error.message : String(error)}`,
            );
          }
        }
        browserExtBackend = backend;
        return backend;
      } catch (error) {
        log(
          `browser extension backend unavailable: ${error && error.message ? error.message : String(error)}`,
        );
        return null;
      } finally {
        browserExtBackendStarting = null;
      }
    })();
    return await browserExtBackendStarting;
  }

  async function browserExtDescribe() {
    const backend = browserExtBackend ?? (await ensureBrowserExtBackend());
    let browsers = [];
    if (backend && typeof backend.descriptors === "function") {
      try {
        const list = backend.descriptors();
        if (Array.isArray(list)) browsers = list;
      } catch (error) {
        log(
          `browserExt.describe descriptors failed: ${error && error.message ? error.message : String(error)}`,
        );
      }
    }
    return { browsers, connectedCount: browsers.length };
  }

  async function browserExtExecute(params) {
    const issues = [];
    const browserId = optString(params, "browserId", issues, { nonEmpty: true });
    const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
    const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
    const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
    if (!isPlainObject(params.command)) {
      issues.push({ path: "command", message: "command must be an object" });
    }
    finalizeValidation(issues);
    const backend = browserExtBackend ?? (await ensureBrowserExtBackend());
    if (!backend || typeof backend.execute !== "function") {
      return {
        ok: false,
        error: { code: "backend_unavailable", message: "browser control not available", elapsedMs: 0 },
      };
    }
    let descriptors = [];
    try {
      const list = backend.descriptors();
      if (Array.isArray(list)) descriptors = list;
    } catch {
      descriptors = [];
    }
    const descriptor = browserId !== undefined
      ? descriptors.find((item) => item && item.id === browserId)
      : descriptors[0];
    const selectedBrowserId = browserId ?? (descriptor && typeof descriptor.id === "string" ? descriptor.id : "");
    const selectedGeneration =
      descriptor && typeof descriptor.generation === "number" ? descriptor.generation : 0;
    let result;
    try {
      result = await backend.execute(
        {
          requestId: `bridge-${randomUUID()}`,
          browserId: selectedBrowserId,
          browserGeneration: selectedGeneration,
          sessionId,
          workspaceKey: (workspaceIdentity && workspaceIdentity.trim()) || workspacePath || sessionId,
        },
        params.command,
      );
    } catch (error) {
      return {
        ok: false,
        error: {
          code: "backend_error",
          message: error && error.message ? error.message : String(error),
        },
      };
    }
    if (!result || typeof result !== "object") {
      return { ok: false, error: { code: "backend_error", message: "Invalid browser result" } };
    }
    return {
      ok: result.ok === true,
      result,
      ...(result.ok === false && result.error !== undefined ? { error: result.error } : {}),
    };
  }

  async function startBrowserExt() {
    browserExtLastError = null;
    if (browserExtServer && typeof browserExtServer.port === "number") return browserExtStatus();
    if (browserExtStarting) {
      await browserExtStarting;
      return browserExtStatus();
    }
    browserExtStarting = (async () => {
      try {
        await ensureBrowserExtBackend();
        const mod = await loadBrowserExtModule();
        const ServerCtor = mod.ChromeExtensionBridgeServer;
        if (typeof ServerCtor !== "function") {
          throw new Error("ChromeExtensionBridgeServer export unavailable");
        }
        const server = new ServerCtor({
          appName: "ZCode Rune",
          logger: browserBridgeLogger(),
          onConnection: (connection) => onBrowserExtConnection(connection),
        });
        const port = await server.start();
        if (typeof port !== "number") {
          try {
            await server.close();
          } catch {
            /* ignore */
          }
          browserExtServer = null;
          browserExtLastError = "no free Chrome extension bridge port (47821-47824)";
          return;
        }
        browserExtServer = server;
        browserExtGeneration += 1;
        emitBrowserExtChanged();
      } catch (error) {
        browserExtServer = null;
        browserExtLastError = error && error.message ? error.message : String(error);
      }
    })();
    try {
      await browserExtStarting;
    } finally {
      browserExtStarting = null;
    }
    return browserExtStatus();
  }

  async function stopBrowserExt({ emitChanged = true } = {}) {
    browserExtStopping = true;
    const server = browserExtServer;
    browserExtServer = null;
    if (server) {
      try {
        await server.close();
      } catch (error) {
        browserExtLastError = error && error.message ? error.message : String(error);
      }
    }
    if (browserExtBackend && typeof browserExtBackend.close === "function") {
      try {
        browserExtBackend.close();
      } catch (error) {
        log(`browser extension backend close failed: ${error && error.message ? error.message : String(error)}`);
      }
    }
    for (const entry of browserConnections.values()) {
      try {
        entry.connection.close();
      } catch {
        /* ignore */
      }
    }
    browserConnections.clear();
    browserExtStopping = false;
    browserExtGeneration += 1;
    browserExtLastError = null;
    if (emitChanged) emitBrowserExtChanged();
    return browserExtStatus();
  }

  async function browserExtTabs() {
    if (browserConnections.size === 0) return { tabs: [] };
    const entries = [...browserConnections.values()];
    await Promise.all(entries.map((entry) => refreshBrowserConnectionTabs(entry)));
    return { tabs: browserExtStatus().tabs };
  }

  async function resolveWorkflowTarget(sessionId, workspacePathParam, workspaceIdentityParam) {
    let workspacePath = workspacePathParam;
    let workspaceIdentity = workspaceIdentityParam;
    if (!workspacePath) {
      const active = findActiveSub(sessionId, null);
      if (active) {
        workspacePath = active.workspacePath;
        workspaceIdentity = workspaceIdentity ?? active.workspaceIdentity;
      }
    }
    if (!workspacePath) {
      const known = sessionWorkspaces.get(sessionId);
      if (known) {
        workspacePath = known.workspacePath;
        workspaceIdentity = workspaceIdentity ?? known.workspaceIdentity;
      }
    }
    if (!workspacePath) {
      try {
        const tree = await readTaskIndex();
        const task = (tree.tasks ?? []).find((item) => item.taskId === sessionId);
        if (task) {
          workspacePath = task.workspacePath;
          workspaceIdentity = workspaceIdentity ?? task.workspaceIdentity;
        }
      } catch {
        /* ignore */
      }
    }
    if (!workspacePath) return null;
    return {
      workspacePath,
      ...(workspaceIdentity ? { workspaceIdentity } : {}),
    };
  }

  async function uploadSessionAttachments({ sessionId, workspacePath, workspaceIdentity, inputs }) {
    const refs = [];
    const target = {
      sessionId,
      workspacePath,
      ...(workspaceIdentity ? { workspaceIdentity } : {}),
    };
    for (const input of inputs) {
      const checked = await assertPathAllowed(input.path, { allowMissing: false });
      let fileInfo;
      try {
        fileInfo = await stat(checked.realPath);
      } catch (error) {
        throw mapZcodeError(error, { workspacePath });
      }
      if (!fileInfo.isFile()) {
        throw invalidParams([{ path: "attachments.path", message: `Not a file: ${input.path}` }]);
      }
      if (fileInfo.size > ATTACHMENT_MAX_BYTES) {
        throw invalidParams([
          {
            path: "attachments.path",
            message: `Attachment exceeds ${ATTACHMENT_MAX_BYTES} bytes: ${input.path}`,
          },
        ]);
      }
      let bytes;
      try {
        bytes = await readFile(checked.realPath);
      } catch (error) {
        throw mapZcodeError(error, { workspacePath });
      }
      const fileName = input.name || basename(checked.path);
      if (fileName.length === 0 || fileName.length > 255 || /[\0\r\n]/.test(fileName)) {
        throw invalidParams([{ path: "attachments.name", message: "name must be 1..255 chars without CR/LF/NUL" }]);
      }
      const mime = input.mimeType || inferAttachmentMime(checked.path, input.kind);
      if (typeof mime !== "string" || !MIME_TYPE_RE.test(mime)) {
        throw invalidParams([{ path: "attachments.mimeType", message: `Invalid MIME type: ${String(mime)}` }]);
      }
      const uploadId = `upload-${randomUUID()}`;
      const checksum = `sha256:${createHash("sha256").update(bytes).digest("hex")}`;
      const totalChunks = Math.ceil(bytes.length / ATTACHMENT_CHUNK_BYTES);
      let began = false;
      try {
        const begin = await agent.attachmentBeginV4({
          ...target,
          uploadId,
          fileName,
          mime,
          totalBytes: bytes.length,
          totalChunks,
          checksum,
        });
        began = true;
        let ref;
        if (begin && begin.state === "committed" && typeof begin.ref === "string") {
          ref = begin.ref;
        } else {
          const startChunk =
            begin && typeof begin.nextChunkIndex === "number" ? begin.nextChunkIndex : 0;
          for (let chunkIndex = startChunk; chunkIndex < totalChunks; chunkIndex += 1) {
            const start = chunkIndex * ATTACHMENT_CHUNK_BYTES;
            const end = Math.min(start + ATTACHMENT_CHUNK_BYTES, bytes.length);
            const chunkResult = await agent.attachmentChunkV4({
              ...target,
              uploadId,
              chunkIndex,
              dataBase64: bytes.subarray(start, end).toString("base64"),
            });
            if (!chunkResult || chunkResult.nextChunkIndex !== chunkIndex + 1) {
              throw new Error("fault.attachment.invalidServerProgress");
            }
          }
          const committed = await agent.attachmentCommitV4({ ...target, uploadId });
          ref = committed?.ref;
        }
        if (typeof ref !== "string" || ref.length === 0) {
          throw new Error("fault.attachment.invalidRef");
        }
        refs.push({
          ref,
          fileName,
          mime,
          bytes: bytes.length,
        });
      } catch (error) {
        if (began) {
          try {
            await agent.attachmentAbortV4({ ...target, uploadId });
          } catch {
            /* ignore abort failures */
          }
        }
        throw mapZcodeError(error, { workspacePath, sessionId });
      }
    }
    return refs;
  }

  function parseAttachmentInputs(params, workspacePath, issues) {
    if (params.attachments === undefined) return { provided: false, inputs: [] };
    const inputs = [];
    if (!Array.isArray(params.attachments)) {
      issues.push({ path: "attachments", message: "attachments must be an array" });
      return { provided: true, inputs };
    }
    for (let index = 0; index < params.attachments.length; index += 1) {
      const item = params.attachments[index];
      const basePath = `attachments[${index}]`;
      if (!isPlainObject(item)) {
        issues.push({ path: basePath, message: "attachment must be an object" });
        continue;
      }
      if (typeof item.path !== "string" || item.path.length === 0) {
        issues.push({ path: `${basePath}.path`, message: "path must be a non-empty string" });
      }
      let name;
      if (item.name !== undefined) {
        if (typeof item.name !== "string" || item.name.length === 0 || item.name.length > 255) {
          issues.push({ path: `${basePath}.name`, message: "name must be a 1..255 character string" });
        } else {
          name = item.name;
        }
      }
      let kind;
      if (item.kind !== undefined) {
        if (!["image", "text", "pdf", "office", "media", "binary"].includes(item.kind)) {
          issues.push({ path: `${basePath}.kind`, message: "invalid attachment kind" });
        } else {
          kind = item.kind;
        }
      }
      let mimeType;
      if (item.mimeType !== undefined) {
        if (typeof item.mimeType !== "string" || !MIME_TYPE_RE.test(item.mimeType)) {
          issues.push({ path: `${basePath}.mimeType`, message: "invalid mimeType" });
        } else {
          mimeType = item.mimeType;
        }
      }
      if (item.sizeBytes !== undefined) {
        if (
          typeof item.sizeBytes !== "number" ||
          !Number.isFinite(item.sizeBytes) ||
          item.sizeBytes < 0
        ) {
          issues.push({ path: `${basePath}.sizeBytes`, message: "sizeBytes must be a non-negative number" });
        }
      }
      if (typeof item.path === "string" && item.path.length > 0) {
        inputs.push({
          path: isAbsolute(item.path) ? resolve(item.path) : resolve(workspacePath, item.path),
          name,
          kind,
          mimeType,
        });
      }
    }
    return { provided: true, inputs };
  }

  async function authStatus() {
    const base = { loginUrl: DEFAULT_LOGIN_URL, mode: "live" };
    if (!oauthSvc || typeof oauthSvc.restoreCachedSessionState !== "function") {
      return { authenticated: false, ...base };
    }
    try {
      const restored = await oauthSvc.restoreCachedSessionState();
      if (restored && restored.status === "authenticated") {
        let provider;
        try {
          provider = await oauthSvc.getActiveProvider();
        } catch {
          /* ignore */
        }
        const userInfo = restored.userInfo ?? {};
        const accountLabel =
          (typeof userInfo.displayName === "string" && userInfo.displayName) ||
          (typeof userInfo.username === "string" && userInfo.username) ||
          undefined;
        return {
          authenticated: true,
          ...(typeof provider === "string" && provider ? { provider } : {}),
          ...(accountLabel ? { accountLabel } : {}),
          ...base,
        };
      }
    } catch (error) {
      log(`auth.status restore failed: ${error && error.message}`);
    }
    return { authenticated: false, ...base };
  }

  function getAuthProviderHelpers() {
    const bundled = getBundledModules();
    const helpers = bundled?.authProviderHelpers;
    if (
      helpers &&
      typeof helpers.ensureProviderFamilyDomainMigration === "function" &&
      typeof helpers.refreshRestoredOAuthProviderFamilyAfterStartup === "function" &&
      typeof helpers.refreshLatestModelProviderFamilySelectionAfterLogin === "function"
    ) {
      return helpers;
    }
    return null;
  }

  function inferProviderFamilyDomainFromOAuthProviderId(provider) {
    if (provider === "zai") return "zai";
    if (provider === "bigmodel") return "bigmodel";
    return null;
  }

  function inferProviderFamilyDomainFromSelection(providers) {
    const domains = new Set();
    for (const provider of providers ?? []) {
      const id = typeof provider?.providerId === "string" ? provider.providerId.toLowerCase() : "";
      if (!id) continue;
      if (id.includes("bigmodel")) domains.add("bigmodel");
      else if (id.includes("zai")) domains.add("zai");
    }
    return domains.size === 1 ? [...domains][0] : null;
  }

  async function fallbackEnsureProviderFamilyDomainMigration(accessor) {
    try {
      if (!accessor?.settingService || typeof accessor.settingService.get !== "function") return;
      const settings = await accessor.settingService.get();
      if (settings.providerFamilyDomain || settings.providerFamilyDomainMigrated) return;
      let inferredDomain = null;
      try {
        inferredDomain =
          inferProviderFamilyDomainFromOAuthProviderId(
            await accessor.oauthService?.getActiveProvider?.(),
          ) ?? null;
      } catch {
        /* ignore */
      }
      let selectableProviders = null;
      if (!inferredDomain) {
        try {
          const view = await accessor.modelSelectionService?.getView?.();
          selectableProviders = Array.isArray(view?.providers) ? view.providers : [];
          inferredDomain = inferProviderFamilyDomainFromSelection(selectableProviders);
        } catch (error) {
          log(`provider family migration fallback view failed: ${error && error.message ? error.message : String(error)}`);
        }
      }
      if (!inferredDomain && Array.isArray(selectableProviders) && selectableProviders.length === 0) {
        return;
      }
      await accessor.settingService.update({
        ...(inferredDomain ? { providerFamilyDomain: inferredDomain } : {}),
        providerFamilyDomainUpdatedAt: Date.now(),
        providerFamilyDomainMigrated: true,
      });
    } catch (error) {
      log(`provider family migration fallback failed: ${error && error.message ? error.message : String(error)}`);
    }
  }

  async function fallbackSetProviderFamilyDomainIfUnset(accessor, provider) {
    try {
      if (!accessor?.settingService || typeof accessor.settingService.get !== "function") return;
      const settings = await accessor.settingService.get();
      if (settings.providerFamilyDomain) return;
      let domain = inferProviderFamilyDomainFromOAuthProviderId(provider);
      if (!domain && provider === "zai_cn") domain = "bigmodel";
      if (!domain) {
        try {
          const view = await accessor.modelSelectionService?.getView?.();
          domain = inferProviderFamilyDomainFromSelection(view?.providers ?? []);
        } catch {
          /* ignore */
        }
      }
      if (!domain) return;
      await accessor.settingService.update({
        providerFamilyDomain: domain,
        providerFamilyDomainUpdatedAt: Date.now(),
        providerFamilyDomainMigrated: true,
      });
    } catch (error) {
      log(`provider family domain fallback failed: ${error && error.message ? error.message : String(error)}`);
    }
  }

  async function refreshProviderSettingsSafely(reason) {
    if (closed || !providerSettingsSvc || typeof providerSettingsSvc.refresh !== "function") return;
    try {
      await providerSettingsSvc.refresh(reason);
    } catch (error) {
      log(`provider settings refresh (${reason}) failed: ${error && error.message ? error.message : String(error)}`);
    }
  }

  function buildModelsListResult(view) {
    const redactedProviders = deepRedactApiKeys(view?.providers ?? []);
    const redactedPreferred =
      view?.preferredSelection !== undefined
        ? deepRedactApiKeys(view.preferredSelection)
        : undefined;
    const redactedEffective =
      view?.effectiveSelection !== undefined
        ? deepRedactApiKeys(view.effectiveSelection)
        : undefined;
    const providers = redactedProviders.map((provider) => ({
      providerId: provider.providerId,
      ...(provider.providerName !== undefined ? { providerName: provider.providerName } : {}),
      ...(provider.templateId !== undefined ? { templateId: provider.templateId } : {}),
      config: provider.config,
      models: (provider.models ?? []).map((model) => {
        const levels = model?.config?.optionSpecs?.reasoningLevel?.values;
        return {
          modelId: model.modelId,
          config: model.config,
          reasoningLevels: Array.isArray(levels) ? levels.filter((value) => typeof value === "string") : [],
        };
      }),
    }));
    const effectiveRaw = redactedEffective ?? redactedPreferred ?? null;
    return {
      revision: typeof view?.revision === "number" ? view.revision : 0,
      providers,
      ...(redactedPreferred !== undefined
        ? { preferredSelection: bridgeSelection(redactedPreferred) }
        : {}),
      effectiveSelection: bridgeSelection(effectiveRaw),
      ...(view?.selectionIssue !== undefined ? { selectionIssue: view.selectionIssue } : {}),
      defaultSelection: defaultSelection ? bridgeSelection(defaultSelection) : null,
    };
  }

  async function emitModelsChanged() {
    if (closed || !modelSvc) return;
    try {
      const view = await modelSvc.getView({ selection: defaultSelection ?? null });
      if (closed) return;
      emit("models.changed", buildModelsListResult(view));
    } catch (error) {
      log(`failed to emit models.changed: ${error && error.message ? error.message : String(error)}`);
    }
  }

  function scheduleModelsChanged() {
    if (closed) return;
    if (modelsChangedTimer) return;
    modelsChangedTimer = setTimeout(() => {
      modelsChangedTimer = null;
      void emitModelsChanged();
    }, 150);
    modelsChangedTimer.unref?.();
  }

  async function syncAccountProvidersAfterLogin(provider) {
    if (closed || !serviceAccessor) return;
    const helpers = getAuthProviderHelpers();
    try {
      if (helpers) {
        await helpers.refreshLatestModelProviderFamilySelectionAfterLogin({
          provider,
          services: serviceAccessor,
        });
      } else {
        await fallbackSetProviderFamilyDomainIfUnset(serviceAccessor, provider);
      }
    } catch (error) {
      log(`provider family refresh after login failed: ${error && error.message ? error.message : String(error)}`);
    }
    if (closed) return;
    await refreshProviderSettingsSafely("oauth-login");
  }

  async function syncAccountProvidersOnStartup() {
    if (closed || !serviceAccessor || !oauthSvc) return;
    const helpers = getAuthProviderHelpers();
    try {
      if (helpers) {
        await helpers.ensureProviderFamilyDomainMigration(serviceAccessor);
      } else {
        await fallbackEnsureProviderFamilyDomainMigration(serviceAccessor);
      }
    } catch (error) {
      log(`provider family migration failed: ${error && error.message ? error.message : String(error)}`);
    }
    if (closed) return;
    let restored = null;
    try {
      restored = await oauthSvc.restoreCachedSessionState();
    } catch (error) {
      log(`startup OAuth restore failed: ${error && error.message ? error.message : String(error)}`);
      return;
    }
    if (closed || !restored || restored.status !== "authenticated") return;
    try {
      await oauthSvc.refreshAccountProfile();
    } catch (error) {
      log(`startup refreshAccountProfile failed: ${error && error.message ? error.message : String(error)}`);
    }
    if (closed) return;
    let activeProvider = null;
    try {
      activeProvider = await oauthSvc.getActiveProvider();
    } catch {
      /* ignore */
    }
    if (closed) return;
    try {
      if (helpers) {
        await helpers.refreshRestoredOAuthProviderFamilyAfterStartup({
          activeProvider,
          services: serviceAccessor,
        });
      } else if (activeProvider) {
        await fallbackSetProviderFamilyDomainIfUnset(serviceAccessor, activeProvider);
      }
    } catch (error) {
      log(`startup provider family refresh failed: ${error && error.message ? error.message : String(error)}`);
    }
    if (closed) return;
    await refreshProviderSettingsSafely("startup-oauth-restore");
    if (closed) return;
    await emitModelsChanged();
  }

  function startAccountProvidersStartupSync() {
    if (accountSyncPromise) return accountSyncPromise;
    accountSyncInFlight = true;
    accountSyncPromise = syncAccountProvidersOnStartup()
      .catch((error) => {
        log(`account provider startup sync failed: ${error && error.message ? error.message : String(error)}`);
      })
      .finally(() => {
        accountSyncInFlight = false;
      });
    return accountSyncPromise;
  }

  function stopOAuthPolling() {
    oauthPollGeneration += 1;
    if (oauthPollTimer) {
      clearInterval(oauthPollTimer);
      oauthPollTimer = null;
    }
    if (oauthPollDeadlineTimer) {
      clearTimeout(oauthPollDeadlineTimer);
      oauthPollDeadlineTimer = null;
    }
    oauthPollingActive = false;
  }

  async function pollOAuthOnce(generation) {
    if (closed || generation !== oauthPollGeneration) return;
    if (oauthPollInFlight) return;
    if (!oauthSvc || typeof oauthSvc.pollPendingOAuth !== "function") {
      stopOAuthPolling();
      return;
    }
    const claim = oauthFlowGuard.tryClaim("polling");
    if (!claim) {
      if (oauthFlowGuard.alreadySignedIn()) stopOAuthPolling();
      return;
    }
    oauthPollInFlight = true;
    try {
      const result = await oauthSvc.pollPendingOAuth();
      if (closed || generation !== oauthPollGeneration || oauthFlowState.generation !== claim.generation) {
        oauthFlowGuard.release(claim);
        return;
      }
      if (result) {
        oauthFlowGuard.succeed(claim);
        stopOAuthPolling();
        if (result.kind === "session") {
          log("OAuth polling completed sign-in");
          await syncAccountProvidersAfterLogin(result.provider);
          await emitAuthChanged();
          await emitModelsChanged();
        } else {
          await emitAuthChanged();
        }
      } else {
        oauthFlowGuard.release(claim);
      }
    } catch (error) {
      oauthFlowGuard.release(claim);
      if (closed || generation !== oauthPollGeneration) return;
      log(`OAuth polling failed: ${error && error.message ? error.message : String(error)}`);
      stopOAuthPolling();
      await emitAuthChanged();
    } finally {
      oauthPollInFlight = false;
    }
  }

  function startOAuthPolling() {
    stopOAuthPolling();
    const generation = oauthPollGeneration;
    oauthPollingActive = true;
    oauthPollTimer = setInterval(() => {
      void pollOAuthOnce(generation);
    }, 1500);
    oauthPollTimer.unref?.();
    oauthPollDeadlineTimer = setTimeout(() => {
      if (generation === oauthPollGeneration) {
        log("OAuth polling timed out after 5 minutes");
        stopOAuthPolling();
      }
    }, 300000);
    oauthPollDeadlineTimer.unref?.();
  }

  async function emitAuthChanged() {
    if (closed) return;
    try {
      const status = await authStatus();
      if (closed) return;
      emit("auth.changed", status);
    } catch (error) {
      log(`failed to emit auth.changed: ${error && error.message}`);
    }
  }

  async function authStartOAuth(params) {
    const issues = [];
    const provider = optString(params, "provider", issues, { nonEmpty: true }) ?? "zai";
    finalizeValidation(issues);
    stopOAuthPolling();
    oauthFlowGuard.beginFlow();
    let started = null;
    let usedPolling = false;
    if (oauthSvc && typeof oauthSvc.startOAuthWithPolling === "function") {
      try {
        const result = await oauthSvc.startOAuthWithPolling(provider);
        if (
          result &&
          typeof result.authorizeUrl === "string" &&
          result.authorizeUrl.length > 0 &&
          typeof result.state === "string" &&
          result.state.length > 0
        ) {
          started = result;
          usedPolling = true;
        }
      } catch (error) {
        log(`oauth startOAuthWithPolling failed: ${error && error.message ? error.message : String(error)}`);
      }
    }
    if (!started && oauthSvc && typeof oauthSvc.startOAuth === "function") {
      try {
        const result = await oauthSvc.startOAuth(provider);
        if (
          result &&
          typeof result.authorizeUrl === "string" &&
          result.authorizeUrl.length > 0 &&
          typeof result.state === "string" &&
          result.state.length > 0
        ) {
          started = result;
        }
      } catch (error) {
        log(`oauth startOAuth failed: ${error && error.message ? error.message : String(error)}`);
      }
    }
    if (started) {
      const resolvedProvider = typeof started.provider === "string" ? started.provider : provider;
      lastOAuthStart = {
        authorizeUrl: started.authorizeUrl,
        state: started.state,
        provider: resolvedProvider,
      };
      if (usedPolling) startOAuthPolling();
      return {
        authorizeUrl: started.authorizeUrl,
        state: started.state,
        provider: resolvedProvider,
      };
    }
    const state = randomBytes(16).toString("hex");
    const authorizeUrl = `https://zcode.z.ai/app/oauth/login?redirect=${encodeURIComponent(
      "zcode://oauth/callback",
    )}&state=${state}&provider=${encodeURIComponent(provider)}`;
    lastOAuthStart = { authorizeUrl, state, provider };
    return { authorizeUrl, state, provider };
  }

  async function authHandleCallback(params) {
    const issues = [];
    const url = reqString(params, "url", issues, { nonEmpty: true });
    finalizeValidation(issues);
    try {
      new URL(url);
    } catch {
      return { ok: false, message: "Invalid callback URL" };
    }
    const claim = oauthFlowGuard.tryClaim("deep-link");
    if (!claim) {
      return { ok: true, message: "Already signed in" };
    }
    if (oauthSvc && typeof oauthSvc.handleCallback === "function") {
      let result;
      try {
        result = await oauthSvc.handleCallback(url);
      } catch (error) {
        oauthFlowGuard.release(claim);
        return {
          ok: false,
          message: error && error.message ? error.message : String(error),
        };
      }
      if (oauthFlowState.generation !== claim.generation) {
        oauthFlowGuard.release(claim);
        return { ok: false, message: "OAuth flow was replaced" };
      }
      if (!result) {
        oauthFlowGuard.release(claim);
        return { ok: false, message: "OAuth callback was ignored" };
      }
      if (result.kind === "duplicate") {
        oauthFlowGuard.succeed(claim);
        return { ok: true };
      }
      if (result.kind === "session") {
        oauthFlowGuard.succeed(claim);
        stopOAuthPolling();
        await syncAccountProvidersAfterLogin(result.provider);
        await emitAuthChanged();
        await emitModelsChanged();
        const label =
          result.userInfo?.displayName || result.userInfo?.username || result.userInfo?.id || "user";
        return { ok: true, message: `Signed in as ${label}` };
      }
      oauthFlowGuard.release(claim);
      return { ok: true, message: `OAuth callback accepted (${result.kind})` };
    }
    oauthFlowGuard.release(claim);
    if (lastOAuthStart) {
      try {
        const parsed = new URL(url);
        if (parsed.searchParams.get("state") === lastOAuthStart.state) {
          return { ok: false, message: "OAuth service is unavailable in this build" };
        }
      } catch {
        /* ignore */
      }
    }
    return { ok: false, message: "OAuth service is unavailable" };
  }

  async function handleSettingsGet() {
    if (!settingSvc || typeof settingSvc.get !== "function") {
      fail("zcode.settings_read_failed", "Setting service is unavailable", {
        reason: "setting_service_unavailable",
      });
    }
    try {
      return { settings: await settingSvc.get() };
    } catch (error) {
      if (error && error.isBridgeError) throw error;
      const message = error && error.message ? error.message : String(error);
      fail("zcode.settings_read_failed", message, { cause: message });
    }
  }

  async function handleSettingsUpdate(params) {
    const issues = [];
    if (!isPlainObject(params.patch)) {
      issues.push({ path: "patch", message: "patch must be an object" });
    }
    finalizeValidation(issues);
    if (!settingSvc || typeof settingSvc.update !== "function") {
      fail("zcode.settings_update_failed", "Setting service is unavailable", {
        reason: "setting_service_unavailable",
      });
    }
    try {
      await settingSvc.update(params.patch);
      const settings = await settingSvc.get();
      return { settings };
    } catch (error) {
      if (error && error.isBridgeError) throw error;
      const message = error && error.message ? error.message : String(error);
      fail("zcode.settings_update_failed", message, {
        cause: message,
        ...(Array.isArray(error?.issues) ? { issues: error.issues } : {}),
      });
    }
  }

  async function handleAuthLogout(params) {
    const issues = [];
    const provider = optString(params, "provider", issues, { nonEmpty: true });
    const all = optBool(params, "all", issues);
    finalizeValidation(issues);
    stopOAuthPolling();
    oauthFlowGuard.beginFlow();
    // Cancel any in-flight pending OAuth even for guests / sessions without an active provider.
    try {
      await oauthSvc?.cancelPending?.();
    } catch (error) {
      log(
        `auth.logout cancelPending failed: ${error && error.message ? error.message : String(error)}`,
      );
    }
    if (oauthSvc) {
      try {
        if (all === true) {
          if (typeof oauthSvc.logoutAll === "function") await oauthSvc.logoutAll();
          else if (typeof oauthSvc.logout === "function") await oauthSvc.logout();
        } else if (typeof oauthSvc.logout === "function") {
          if (provider !== undefined) await oauthSvc.logout(provider);
          else await oauthSvc.logout();
        }
      } catch (error) {
        throw mapZcodeError(error, {});
      }
    }
    if (settingSvc && typeof settingSvc.update === "function") {
      try {
        await settingSvc.update({
          providerFamilyDomain: "",
          providerFamilyDomainUpdatedAt: Date.now(),
          providerFamilyDomainMigrated: true,
        });
      } catch (error) {
        log(
          `auth.logout clearing providerFamilyDomain failed: ${error && error.message ? error.message : String(error)}`,
        );
      }
    }
    await refreshProviderSettingsSafely("oauth-logout");
    const auth = await authStatus();
    if (!closed) emit("auth.changed", auth);
    await emitModelsChanged();
    return { ok: true, auth };
  }

  function normalizeSlashCommandName(name) {
    if (typeof name !== "string") return "";
    let value = name.trim();
    while (value.startsWith("/")) value = value.slice(1);
    return value;
  }

  function mapSlashCommands(list) {
    const out = [];
    const seen = new Set();
    for (const item of Array.isArray(list) ? list : []) {
      if (!item || typeof item.name !== "string") continue;
      const name = normalizeSlashCommandName(item.name);
      if (!name || seen.has(name)) continue;
      seen.add(name);
      const inputHint =
        typeof item.inputHint === "string" && item.inputHint.length > 0 ? item.inputHint : undefined;
      let argumentHint;
      if (inputHint) {
        const trimmed = inputHint.trim();
        const prefix = `/${name}`;
        if (trimmed.startsWith(prefix)) {
          const rest = trimmed.slice(prefix.length).trim();
          if (rest.length > 0) argumentHint = rest;
        }
      }
      out.push({
        name,
        ...(typeof item.description === "string" ? { description: item.description } : {}),
        ...(inputHint ? { inputHint } : {}),
        ...(argumentHint ? { argumentHint } : {}),
        ...(typeof item.source === "string" && item.source.length > 0 ? { source: item.source } : {}),
        enabled: true,
      });
    }
    return out;
  }

  function mapUserCommand(item) {
    const name = normalizeSlashCommandName(item.name);
    const argumentHint =
      typeof item.argumentHint === "string" && item.argumentHint.trim()
        ? item.argumentHint.trim()
        : undefined;
    const hint = argumentHint ? `/${name} ${argumentHint}` : `/${name}`;
    const body =
      typeof item.prompt === "string"
        ? item.prompt
        : typeof item.content === "string"
          ? item.content.trim()
          : undefined;
    return {
      name,
      description: typeof item.description === "string" ? item.description : "",
      inputHint: hint,
      ...(argumentHint ? { argumentHint } : {}),
      ...(body !== undefined ? { body } : {}),
      source: "custom",
      enabled: item.enabled !== false,
    };
  }

  function mapSkillCatalog(list) {
    const out = [];
    for (const item of Array.isArray(list) ? list : []) {
      if (!item || typeof item.name !== "string" || !item.name) continue;
      const id = typeof item.id === "string" && item.id ? item.id : item.name;
      out.push({
        id,
        name: item.name,
        ...(typeof item.description === "string" ? { description: item.description } : {}),
        ...(typeof item.path === "string" ? { path: item.path } : {}),
        ...(typeof item.scope === "string" ? { scope: item.scope } : {}),
        ...(typeof item.pluginName === "string" && item.pluginName ? { pluginName: item.pluginName } : {}),
      });
    }
    return out;
  }

  async function handleCommandsList(params) {
    const issues = [];
    const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
    const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
    const sessionId = optString(params, "sessionId", issues, { nonEmpty: true });
    const includeDisabled = optBool(params, "includeDisabled", issues) === true;
    finalizeValidation(issues);
    let presentationCommands = [];
    if (sessionSvc && typeof sessionSvc.readWorkspacePresentation === "function") {
      try {
        const presentation = await sessionSvc.readWorkspacePresentation({
          workspacePath,
          ...(workspaceIdentity ? { workspaceIdentity } : {}),
        });
        presentationCommands = mapSlashCommands(presentation?.slashCommands);
      } catch (error) {
        log(
          `commands.list readWorkspacePresentation failed: ${error && error.message ? error.message : String(error)}`,
        );
      }
    }
    let userCommands = [];
    if (commandsSvc && typeof commandsSvc.list === "function") {
      try {
        const result = await commandsSvc.list({
          agentSource: "zcodeAgent",
          workspacePath,
          ...(workspaceIdentity ? { workspaceIdentity } : {}),
        });
        userCommands = Array.isArray(result?.userCommands)
          ? result.userCommands
          : (result?.commands ?? []).filter((command) => command.source === "user");
      } catch (error) {
        log(
          `commands.list commandsService.list failed: ${error && error.message ? error.message : String(error)}`,
        );
      }
    }
    const userByName = new Map();
    for (const item of userCommands) {
      if (!item || typeof item.name !== "string") continue;
      const name = normalizeSlashCommandName(item.name);
      if (!name || userByName.has(name)) continue;
      userByName.set(name, item);
    }
    const commands = [];
    const seen = new Set();
    for (const item of presentationCommands) {
      if (!item || !item.name || seen.has(item.name)) continue;
      seen.add(item.name);
      const user = userByName.get(item.name);
      if (user) {
        if (user.enabled !== false || includeDisabled) {
          commands.push(mapUserCommand(user));
        }
        continue;
      }
      commands.push(item);
    }
    for (const [name, item] of userByName) {
      if (seen.has(name)) continue;
      if (item.enabled === false && !includeDisabled) continue;
      seen.add(name);
      commands.push(mapUserCommand(item));
    }
    let skills = [];
    if (agent && typeof agent.getSkillReferenceCatalog === "function") {
      try {
        const catalog = await agent.getSkillReferenceCatalog({
          workspacePath,
          ...(workspaceIdentity ? { workspaceIdentity } : {}),
          ...(sessionId ? { sessionId } : {}),
        });
        skills = mapSkillCatalog(catalog?.skills);
      } catch (error) {
        log(
          `commands.list getSkillReferenceCatalog failed: ${error && error.message ? error.message : String(error)}`,
        );
      }
    }
    return { commands, skills };
  }

  function parseSessionActionParams(
    params,
    issues,
    { requireBaseRevision = false, requireBaseLogEpoch = false } = {},
  ) {
    const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
    const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
    const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
    const baseRevision = requireBaseRevision
      ? reqInt(params, "baseRevision", issues, { min: 0 })
      : undefined;
    const baseLogEpoch = requireBaseLogEpoch
      ? reqString(params, "baseLogEpoch", issues, { nonEmpty: true })
      : undefined;
    return { sessionId, workspacePath, workspaceIdentity, baseRevision, baseLogEpoch };
  }

  function gitCommandError(result, workspacePath, fallbackMessage) {
    const stderr = typeof result?.stderr === "string" ? result.stderr.trim() : "";
    const stdout = typeof result?.stdout === "string" ? result.stdout.trim() : "";
    const errorMessage =
      result && result.error && typeof result.error.message === "string" ? result.error.message : "";
    const message = stderr || stdout || errorMessage || fallbackMessage || "git command failed";
    return new BridgeError("zcode.upstream_error", message, {
      cause: message,
      ...(workspacePath ? { workspacePath } : {}),
      ...(result && result.code !== 0 ? { exitCode: result.code } : {}),
    });
  }

  async function runGitInWorkspace(workspacePath, args, { timeoutMs = 30000 } = {}) {
    const checked = await assertPathAllowed(workspacePath, { allowMissing: true });
    const result = await runExecFile("git", args, { cwd: checked.path, timeout: timeoutMs });
    return { ...result, cwd: checked.path };
  }

  function formatGitOutput(result) {
    const stdout = typeof result?.stdout === "string" ? result.stdout.trim() : "";
    const stderr = typeof result?.stderr === "string" ? result.stderr.trim() : "";
    return [stdout, stderr].filter(Boolean).join("\n");
  }

  async function gitRemoteNames(cwd) {
    const result = await runExecFile("git", ["remote"], { cwd, timeout: 10000 });
    if (result.code !== 0) return null;
    return result.stdout
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean);
  }

  async function gitDefaultRemote(cwd) {
    const names = await gitRemoteNames(cwd);
    if (!names) return undefined;
    if (names.includes("origin")) return "origin";
    return names.length === 1 ? names[0] : undefined;
  }

  async function assertNamedGitRemoteExists(cwd, remoteName, field = "remote") {
    const error = gitRemoteNameError(remoteName);
    if (error) {
      fail("bridge.invalid_params", "Invalid git remote name", {
        issues: [{ path: field, message: `${field} ${error}` }],
      });
    }
    const names = await gitRemoteNames(cwd);
    if (!names || !names.includes(remoteName)) {
      fail("bridge.invalid_params", "Unknown git remote", {
        issues: [{ path: field, message: `${field} does not exist in this repository` }],
      });
    }
  }

  async function gitCurrentBranch(cwd) {
    const result = await runExecFile("git", ["symbolic-ref", "--quiet", "--short", "HEAD"], {
      cwd,
      timeout: 10000,
    });
    if (result.code !== 0) return undefined;
    const branch = result.stdout.trim();
    return branch || undefined;
  }

  function resolveWorkspaceTargetPath(workspacePath, candidatePath, issues, field) {
    const resolved = resolveInsideWorkspace(workspacePath, candidatePath);
    if (!resolved) {
      issues.push({
        path: field,
        message: "path must be strictly inside workspacePath and must not be the workspace root",
      });
      return null;
    }
    return resolved;
  }

  async function prepareFsWorkspace(workspacePath) {
    const checked = await assertPathAllowed(workspacePath, { allowMissing: false });
    let realRoot;
    try {
      realRoot = checked.realPath ?? (await realpath(checked.path));
    } catch (error) {
      throw mapZcodeError(error, { workspacePath });
    }
    return { workspacePath: checked.path, realRoot };
  }

  async function assertFsTargetConfined(realRoot, targetPath) {
    const confined = await pathIsReallyConfined(realRoot, targetPath);
    if (!confined) {
      fail("zcode.path_outside_workspace", "Path resolves outside allowed workspace root", {
        path: targetPath,
      });
    }
  }

  function rgMatchPath(rawPath, workspaceRoot) {
    if (typeof rawPath !== "string" || !rawPath) return null;
    let clean = rawPath;
    while (clean.startsWith("./")) clean = clean.slice(2);
    const absolute = isAbsolute(clean) ? resolve(clean) : resolve(workspaceRoot, clean);
    const rel = relative(workspaceRoot, absolute);
    if (rel === "" || isAbsolute(rel) || rel === ".." || rel.startsWith(".." + sep)) return null;
    return { absolute, relativePath: rel.split(sep).join("/") };
  }

  function parseRgJsonMatches(output, workspaceRoot, limit) {
    const matches = [];
    for (const line of output.split("\n")) {
      if (!line.trim()) continue;
      let parsed;
      try {
        parsed = JSON.parse(line);
      } catch {
        continue;
      }
      if (!parsed || parsed.type !== "match" || !parsed.data) continue;
      const rawPath = parsed.data.path?.text;
      const pathInfo = rgMatchPath(rawPath, workspaceRoot);
      if (!pathInfo) continue;
      const rawLines = parsed.data.lines?.text;
      let text = typeof rawLines === "string" ? rawLines : "";
      if (text.endsWith("\n")) text = text.slice(0, -1);
      if (text.endsWith("\r")) text = text.slice(0, -1);
      const lineNumber = typeof parsed.data.line_number === "number" ? parsed.data.line_number : 1;
      const firstSubmatch = Array.isArray(parsed.data.submatches) ? parsed.data.submatches[0] : null;
      const start = firstSubmatch && typeof firstSubmatch.start === "number" ? firstSubmatch.start : 0;
      matches.push({
        path: pathInfo.absolute,
        relativePath: pathInfo.relativePath,
        line: lineNumber,
        column: start + 1,
        text,
      });
      if (matches.length >= limit) break;
    }
    return matches;
  }

  async function searchTextWithNode(workspaceRoot, query, limit) {
    const matches = [];
    const lowerQuery = query.toLowerCase();
    const caseSensitive = query !== lowerQuery;
    const visit = async (dir) => {
      if (matches.length >= limit) return;
      let entries;
      try {
        entries = await readdir(dir, { withFileTypes: true });
      } catch {
        return;
      }
      entries.sort((left, right) => left.name.localeCompare(right.name));
      for (const entry of entries) {
        if (matches.length >= limit) return;
        if (entry.name.startsWith(".")) continue;
        const fullPath = join(dir, entry.name);
        if (entry.isDirectory()) {
          await visit(fullPath);
          continue;
        }
        if (!entry.isFile()) continue;
        let fileInfo;
        try {
          fileInfo = await stat(fullPath);
        } catch {
          continue;
        }
        if (!fileInfo.isFile() || fileInfo.size > 1024 * 1024) continue;
        let content;
        try {
          content = await readFile(fullPath, "utf8");
        } catch {
          continue;
        }
        if (content.includes("\0")) continue;
        const rel = relative(workspaceRoot, fullPath);
        const relativePath = rel.split(sep).join("/");
        const lines = content.split("\n");
        let fileMatchCount = 0;
        for (let index = 0; index < lines.length; index += 1) {
          if (matches.length >= limit || fileMatchCount >= 20) break;
          let lineText = lines[index];
          if (lineText.endsWith("\r")) lineText = lineText.slice(0, -1);
          const haystack = caseSensitive ? lineText : lineText.toLowerCase();
          const needle = caseSensitive ? query : lowerQuery;
          const found = haystack.indexOf(needle);
          if (found >= 0) {
            matches.push({
              path: fullPath,
              relativePath,
              line: index + 1,
              column: found + 1,
              text: lineText,
            });
            fileMatchCount += 1;
          }
        }
      }
    };
    await visit(workspaceRoot);
    return matches;
  }

  async function resolvePrewarmWorkspacePath(params) {
    const issues = [];
    let projectId;
    if (params.projectId !== undefined && params.projectId !== null) {
      if (typeof params.projectId !== "string" || params.projectId.length === 0) {
        issues.push({ path: "projectId", message: "projectId must be a non-empty string or null" });
      } else {
        projectId = params.projectId;
      }
    }
    let requestedWorkspace;
    if (params.workspacePath !== undefined && params.workspacePath !== null) {
      if (typeof params.workspacePath !== "string" || params.workspacePath.length === 0) {
        issues.push({
          path: "workspacePath",
          message: "workspacePath must be a non-empty string or null",
        });
      } else {
        requestedWorkspace = params.workspacePath;
      }
    }
    finalizeValidation(issues);
    const ensureDirectory = async (candidate) => {
      const workspacePath = resolve(candidate);
      try {
        const info = await stat(workspacePath);
        return info.isDirectory() ? workspacePath : null;
      } catch {
        return null;
      }
    };
    if (requestedWorkspace !== undefined) {
      const workspacePath = await ensureDirectory(requestedWorkspace);
      return workspacePath ? { workspacePath } : null;
    }
    let targetProjectId = projectId;
    let fallbackPrimaryRoot = null;
    try {
      const tree = await projectSvc.readTree({
        includeDeleted: false,
        includeDeletedTasks: false,
        includeTasks: false,
      });
      const projects = Array.isArray(tree?.projects) ? tree.projects : [];
      const project = projectId
        ? projects.find((item) => item.id === projectId)
        : projects[0];
      if (project) {
        if (!targetProjectId && typeof project.id === "string") {
          targetProjectId = project.id;
        }
        const root =
          project.primaryRoot ??
          project.roots?.find((item) => item?.isPrimary)?.rootPath ??
          project.roots?.[0]?.rootPath;
        if (typeof root === "string" && root.length > 0) fallbackPrimaryRoot = root;
      }
    } catch {
      /* 读项目树失败按 no_workspace 处理，不把底层错误抛给 RPC */
    }
    if (targetProjectId) {
      try {
        const prepared = await projectSvc.prepareSession({ projectId: targetProjectId });
        if (
          prepared &&
          typeof prepared.workspacePath === "string" &&
          prepared.workspacePath.length > 0
        ) {
          const workspacePath = await ensureDirectory(prepared.workspacePath);
          if (workspacePath) {
            return {
              workspacePath,
              ...(prepared.workspaceIdentity ? { workspaceIdentity: prepared.workspaceIdentity } : {}),
            };
          }
        }
      } catch {
        /* project.not-found / primaryRootMissing 等按 no_workspace 处理 */
      }
    }
    if (fallbackPrimaryRoot) {
      const workspacePath = await ensureDirectory(fallbackPrimaryRoot);
      if (workspacePath) return { workspacePath };
    }
    return null;
  }

  async function handleAgentPrewarm(params) {
    if (process.env.ZCODE_RUNE_DISABLE_PREWARM === "1") {
      return { available: false, reason: "disabled" };
    }
    const workspace = await resolvePrewarmWorkspacePath(params);
    if (!workspace) return { available: false, reason: "no_workspace" };
    const key = resolveWorkspaceKey(workspace);
    if (prewarmedWorkspaces.has(key)) {
      // 子进程可能已退出/被回收/切换模型重启；复用前验证 runtime 仍存活，
      // 避免把已退出的进程误报为已预热（验证失败则重新走 initialize）。
      try {
        if (rawAgent && typeof rawAgent.getWorkspaceRuntimeIdentity === "function") {
          await rawAgent.getWorkspaceRuntimeIdentity(workspace);
          return { available: true, cached: true };
        }
      } catch {
        prewarmedWorkspaces.delete(key);
      }
    }
    const inFlight = prewarmInFlightByWorkspace.get(key);
    if (inFlight) {
      const outcome = await inFlight;
      if (outcome && outcome.available) return { available: true, cached: true };
      return outcome ?? { available: false, reason: "unavailable" };
    }
    const task = (async () => {
      if (!rawAgent || typeof rawAgent.initialize !== "function") {
        return { available: false, reason: "unavailable" };
      }
      try {
        const result = await rawAgent.initialize(workspace);
        if (result && result.available === true) {
          prewarmedWorkspaces.add(key);
          return { available: true, cached: false };
        }
        prewarmedWorkspaces.delete(key);
        if (result && result.reasonCode === "provider_not_ready") {
          return { available: false, reason: "provider_not_ready" };
        }
        // 非预期原因可能夹带路径或凭据片段：日志只记录脱敏后的截断文本，RPC 返回稳定错误码。
        const rawReason = result && typeof result.reason === "string" ? result.reason.trim() : "";
        if (rawReason) {
          log(`agent.prewarm unavailable: ${redactShareTextForStderr(rawReason).slice(0, 200)}`);
        }
        return { available: false, reason: "unavailable" };
      } catch (error) {
        prewarmedWorkspaces.delete(key);
        const message = error && typeof error.message === "string" ? error.message : String(error);
        log(`agent.prewarm failed: ${redactShareTextForStderr(message).slice(0, 200)}`);
        return { available: false, reason: "unavailable" };
      }
    })();
    prewarmInFlightByWorkspace.set(key, task);
    try {
      return await task;
    } finally {
      if (prewarmInFlightByWorkspace.get(key) === task) {
        prewarmInFlightByWorkspace.delete(key);
      }
    }
  }

  async function execute(method, rawParams) {
    const params = asParams(rawParams);
    switch (method) {
      case "hello": {
        return { info: getInfo(), now: nowMs() };
      }
      case "ping": {
        const issues = [];
        let nonce;
        if (params.nonce !== undefined) {
          if (typeof params.nonce !== "string" && typeof params.nonce !== "number") {
            issues.push({ path: "nonce", message: "nonce must be a string or number" });
          } else {
            nonce = params.nonce;
          }
        }
        finalizeValidation(issues);
        return { pong: true, now: nowMs(), ...(nonce !== undefined ? { nonce } : {}) };
      }
      case "agent.prewarm": {
        return await handleAgentPrewarm(params);
      }
      case "projects.list": {
        const issues = [];
        const includeDeleted = optBool(params, "includeDeleted", issues);
        finalizeValidation(issues);
        const tree = await projectSvc.readTree({
          includeDeleted: includeDeleted === true,
          includeTasks: true,
        });
        for (const task of tree.tasks ?? []) cacheTaskMeta(task);
        const projects = sortProjects((tree.projects ?? []).map((project) => summarizeProject(project, tree.tasks)));
        for (const project of tree.projects ?? []) {
          for (const root of project.roots ?? []) {
            if (typeof root?.rootPath === "string") ensureTaskWatcher(root.rootPath);
          }
        }
        return { projects };
      }
      case "projects.open": {
        const issues = [];
        const path = reqString(params, "path", issues, { absolute: true });
        const name = optString(params, "name", issues, { nonEmpty: false });
        finalizeValidation(issues);
        const normalized = resolve(path);
        const treeBefore = await projectSvc.readTree({
          includeDeleted: false,
          includeDeletedTasks: false,
          includeTasks: true,
        });
        const existing = (treeBefore.projects ?? []).find((project) =>
          (project.roots ?? []).some((root) => resolve(root.rootPath) === normalized),
        );
        let saved;
        let created;
        if (name !== undefined) {
          saved = await projectSvc.saveProject({
            roots: [normalized],
            primaryRoot: normalized,
            name,
            ...(existing ? { id: existing.id } : {}),
          });
          created = !existing;
        } else if (existing) {
          saved = existing;
          created = false;
        } else {
          saved = await projectSvc.saveProject({
            roots: [normalized],
            primaryRoot: normalized,
          });
          created = true;
        }
        const treeAfter = await projectSvc.readTree({
          includeDeleted: false,
          includeDeletedTasks: false,
          includeTasks: true,
        });
        for (const task of treeAfter.tasks ?? []) cacheTaskMeta(task);
        const projectAfter =
          (treeAfter.projects ?? []).find((project) => project.id === saved.id) ?? saved;
        ensureTaskWatcher(normalized);
        for (const root of projectAfter.roots ?? []) ensureTaskWatcher(root.rootPath);
        const project = summarizeProject(projectAfter, treeAfter.tasks);
        setImmediate(() => {
          if (closed) return;
          emit("projects.changed", { reason: "opened", projectId: project.id, at: nowMs() });
        });
        return { project, created };
      }
      case "projects.remove": {
        const issues = [];
        const projectId = reqString(params, "projectId", issues, { nonEmpty: true });
        const purgeData = optBool(params, "purgeData", issues);
        finalizeValidation(issues);
        const tree = await projectSvc.readTree({
          includeDeleted: true,
          includeDeletedTasks: false,
          includeTasks: true,
        });
        const found = (tree.projects ?? []).find((project) => project.id === projectId);
        if (!found) {
          fail("zcode.project_not_found", `Project not found: ${projectId}`, { projectId });
        }
        const tasksBefore = (tree.tasks ?? []).filter((task) => task.projectId === projectId);
        await projectSvc.deleteProject(projectId);
        let purged = false;
        if (purgeData === true) {
          await projectSvc.deleteProjectData(projectId);
          purged = true;
        }
        setImmediate(() => {
          if (closed) return;
          const at = nowMs();
          emit("projects.changed", { reason: "removed", projectId, at });
          for (const task of tasksBefore) {
            emit("sessions.changed", {
              workspacePath: task.workspacePath,
              ...(task.workspaceIdentity ? { workspaceIdentity: task.workspaceIdentity } : {}),
              sessionId: task.taskId,
              reason: "task_deleted",
              session: null,
              at,
            });
          }
        });
        return { projectId, removed: true, purged };
      }
      case "sessions.list": {
        const issues = [];
        let projectId;
        if (params.projectId !== undefined) {
          if (params.projectId === null) projectId = null;
          else if (typeof params.projectId !== "string") {
            issues.push({ path: "projectId", message: "projectId must be a string or null" });
          } else projectId = params.projectId;
        }
        const workspacePath = optString(params, "workspacePath", issues, { nonEmpty: true });
        const includeArchived = optBool(params, "includeArchived", issues);
        const includeDeleted = optBool(params, "includeDeleted", issues);
        finalizeValidation(issues);
        const tree = await projectSvc.readTree({
          includeDeleted: false,
          includeDeletedTasks: includeDeleted === true,
          includeTasks: true,
        });
        for (const task of tree.tasks ?? []) {
          cacheTaskMeta(task);
          sessionWorkspaces.set(task.taskId, {
            workspacePath: task.workspacePath,
            ...(task.workspaceIdentity ? { workspaceIdentity: task.workspaceIdentity } : {}),
          });
        }
        let tasks = tree.tasks ?? [];
        if (projectId !== undefined && projectId !== null) {
          tasks = tasks.filter((task) => task.projectId === projectId);
        }
        if (workspacePath !== undefined) {
          tasks = tasks.filter((task) => task.workspacePath === workspacePath);
        }
        if (includeArchived === false) {
          tasks = tasks.filter((task) => task.archived !== true);
        }
        for (const task of tasks) ensureTaskWatcher(task.workspacePath, task.workspaceIdentity);
        const sessions = sortSessions(tasks.map((task) => sessionSummaryForTask(task)));
        return { sessions };
      }
      case "sessions.create": {
        const issues = [];
        let projectId;
        if (params.projectId !== undefined && params.projectId !== null) {
          if (typeof params.projectId !== "string" || params.projectId.length === 0) {
            issues.push({ path: "projectId", message: "projectId must be a non-empty string or null" });
          } else projectId = params.projectId;
        }
        const workspacePathParam = optString(params, "workspacePath", issues, {
          nonEmpty: true,
          absolute: true,
        });
        const modelSelection = parseModelSelection(params.modelSelection, "modelSelection", issues);
        const firstMessage = optString(params, "firstMessage", issues, { nonEmpty: false });
        const mode = optEnum(params, "mode", ["build", "edit", "plan", "yolo", "guarded"], issues);
        const planEnabled = optBool(params, "planEnabled", issues);
        const sessionIdParam = optString(params, "sessionId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        let prepared;
        if (projectId !== undefined && projectId !== null) {
          prepared = await projectSvc.prepareSession({ projectId });
        } else if (workspacePathParam !== undefined) {
          prepared = {
            workspacePath: resolve(workspacePathParam),
            additionalDirectories: [],
            projectId: null,
          };
        } else {
          prepared = await projectSvc.prepareSession();
        }
        const sessionId = sessionIdParam ?? `sess_${randomUUID()}`;
        const selection = modelSelection ?? defaultSelection ?? undefined;
        const workspacePath = prepared.workspacePath;
        const payload = {
          sessionId,
          workspaceId: prepared.workspaceIdentity?.trim() || workspacePath,
          additionalDirectories: Array.isArray(prepared.additionalDirectories)
            ? prepared.additionalDirectories
            : [],
        };
        if (selection || mode !== undefined || planEnabled !== undefined) {
          payload.config = {
            ...(selection
              ? {
                  provider: selection.providerId,
                  model: selection.modelId,
                  ...(selection.options?.reasoningLevel !== undefined
                    ? { thought: selection.options.reasoningLevel }
                    : {}),
                  modelSelection: selection,
                }
              : {}),
            ...(mode !== undefined ? { mode } : {}),
            ...(planEnabled !== undefined ? { planEnabled } : {}),
          };
        }
        if (firstMessage !== undefined) {
          payload.firstInput = {
            text: firstMessage,
            ...(selection ? { modelSelection: selection } : {}),
            ...(mode !== undefined ? { mode } : {}),
            ...(planEnabled !== undefined ? { planEnabled } : {}),
          };
        }
        const envelope = commandEnvelope({
          sessionId: null,
          type: "createSession",
          payload,
        });
        let ack;
        try {
          ack = await agent.sendConversationCommandV4({
            workspacePath,
            ...(prepared.workspaceIdentity ? { workspaceIdentity: prepared.workspaceIdentity } : {}),
            projectId: prepared.projectId ?? null,
            envelope,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        const accepted =
          (ack?.status === "accepted" || ack?.status === "duplicate") &&
          ack?.result?.type === "createSession" &&
          typeof ack.result.sessionId === "string";
        if (!accepted) {
          fail("zcode.command_rejected", "createSession rejected", { ack });
        }
        const resolvedSessionId = ack.result.sessionId;
        sessionWorkspaces.set(resolvedSessionId, {
          workspacePath,
          ...(prepared.workspaceIdentity ? { workspaceIdentity: prepared.workspaceIdentity } : {}),
        });
        ensureTaskWatcher(workspacePath, prepared.workspaceIdentity);
        setImmediate(() => {
          if (closed) return;
          emit("sessions.changed", {
            workspacePath,
            ...(prepared.workspaceIdentity ? { workspaceIdentity: prepared.workspaceIdentity } : {}),
            sessionId: resolvedSessionId,
            reason: "task_created",
            session: null,
            at: nowMs(),
          });
        });
        return {
          sessionId: resolvedSessionId,
          projectId: prepared.projectId ?? null,
          workspacePath,
          ...(prepared.workspaceIdentity ? { workspaceIdentity: prepared.workspaceIdentity } : {}),
          additionalDirectories: Array.isArray(prepared.additionalDirectories)
            ? prepared.additionalDirectories
            : [],
          ackStatus: ack.status,
        };
      }
      case "sessions.rename": {
        const issues = [];
        const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const title = reqString(params, "title", issues, { nonEmpty: false });
        finalizeValidation(issues);
        let existing = null;
        try {
          const tree = await readTaskIndex();
          existing = (tree.tasks ?? []).find(
            (task) => task.taskId === sessionId && task.workspacePath === workspacePath,
          );
        } catch {
          /* ignore lookup errors; task service remains the authority below */
        }
        if (!existing) {
          fail("zcode.session_not_found", `Session not found in local index: ${sessionId}`, {
            sessionId,
            workspacePath,
          });
        }
        let meta;
        try {
          meta = await taskSvc.renameTask({
            taskId: sessionId,
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            title,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        const summary = sessionSummaryForTask({
          ...(existing ?? {}),
          ...meta,
          taskId: sessionId,
          workspacePath,
          projectId: meta.projectId ?? existing?.projectId ?? null,
          hostId: meta.hostId ?? existing?.hostId ?? "local",
          pinned: meta.pinned ?? existing?.pinned ?? false,
          archived: meta.archived ?? existing?.archived ?? false,
        });
        ensureTaskWatcher(workspacePath, workspaceIdentity);
        setImmediate(() => {
          if (closed) return;
          emit("sessions.changed", {
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            sessionId,
            reason: "bridge_renamed",
            session: summary,
            at: nowMs(),
          });
        });
        return { session: summary };
      }
      case "sessions.delete": {
        const issues = [];
        const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        finalizeValidation(issues);
        let existing = null;
        try {
          const tree = await readTaskIndex();
          existing = (tree.tasks ?? []).find(
            (task) => task.taskId === sessionId && task.workspacePath === workspacePath,
          );
        } catch {
          /* ignore lookup errors; task service remains the authority below */
        }
        if (!existing) {
          fail("zcode.session_not_found", `Session not found in local index: ${sessionId}`, {
            sessionId,
            workspacePath,
          });
        }
        try {
          await taskSvc.deleteTask({
            taskId: sessionId,
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        setImmediate(() => {
          if (closed) return;
          emit("sessions.changed", {
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            sessionId,
            reason: "bridge_deleted",
            session: null,
            at: nowMs(),
          });
        });
        return { sessionId, deleted: true };
      }
      case "session.subscribe": {
        const issues = [];
        const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        let base;
        if (params.base !== undefined) {
          if (
            !isPlainObject(params.base) ||
            typeof params.base.logEpoch !== "string" ||
            params.base.logEpoch.length === 0 ||
            typeof params.base.seq !== "number" ||
            !Number.isInteger(params.base.seq) ||
            params.base.seq < 0
          ) {
            issues.push({ path: "base", message: "base must be {logEpoch: string, seq: non-negative integer}" });
          } else {
            base = { logEpoch: params.base.logEpoch, seq: params.base.seq };
          }
        }
        const visibility = optEnum(params, "visibility", ["foreground", "background"], issues);
        finalizeValidation(issues);
        ensureFrameWatcher(workspacePath, workspaceIdentity);
        ensureTaskWatcher(workspacePath, workspaceIdentity);
        const topic = `conversation/${sessionId}`;
        const token = { frames: [] };
        let tokens = pendingByTopic.get(topic);
        if (!tokens) {
          tokens = [];
          pendingByTopic.set(topic, tokens);
        }
        tokens.push(token);
        const removeToken = () => {
          const list = pendingByTopic.get(topic);
          if (!list) return;
          const index = list.indexOf(token);
          if (index >= 0) list.splice(index, 1);
          if (list.length === 0) pendingByTopic.delete(topic);
        };
        let result;
        try {
          result = await agent.subscribeConversationV4({
            sessionId,
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            ...(base ? { base } : {}),
            ...(visibility ? { visibility } : {}),
          });
        } catch (error) {
          removeToken();
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        const ack = result?.ack;
        if (!ack || typeof ack.subscriptionId !== "string") {
          removeToken();
          fail("zcode.upstream_error", "subscribeConversationV4 returned no ACK", { sessionId });
        }
        removeToken();
        const subscriptionId = ack.subscriptionId;
        const queuedFrames = token.frames.filter((frame) => frame.subscriptionId === subscriptionId);
        const previousSubId = activeByTopic.get(topic);
        if (previousSubId && previousSubId !== subscriptionId) {
          const previous = subsBySubId.get(previousSubId);
          if (previous) {
            previous.replaced = true;
            previous.live = false;
          }
          subsBySubId.delete(previousSubId);
          try {
            assembler.discard(topic, previousSubId);
          } catch {
            /* ignore */
          }
        }
        const sub = {
          subscriptionId,
          sessionId,
          workspacePath,
          ...(workspaceIdentity ? { workspaceIdentity } : {}),
          topic,
          logEpoch: ack.logEpoch,
          mode: ack.mode,
          live: false,
          replaced: false,
          bufferedFrames: queuedFrames,
          state: null,
          workflowRuns: new Map(),
          lastStatusJson: null,
          snapshotWaiters: [],
        };
        subsBySubId.set(subscriptionId, sub);
        activeByTopic.set(topic, subscriptionId);
        sessionWorkspaces.set(sessionId, {
          workspacePath,
          ...(workspaceIdentity ? { workspaceIdentity } : {}),
        });
        setImmediate(() => {
          if (closed || sub.replaced) return;
          if (activeByTopic.get(topic) !== subscriptionId) return;
          sub.live = true;
          const frames = sub.bufferedFrames.splice(0);
          for (const frame of frames) {
            if (closed || sub.replaced) break;
            deliverWire(sub, frame);
          }
        });
        return {
          sessionId,
          workspacePath,
          subscriptionId,
          mode: ack.mode,
          logEpoch: ack.logEpoch,
          topic,
          ...(ack.openTiming !== undefined ? { openTiming: ack.openTiming } : {}),
        };
      }
      case "session.unsubscribe": {
        const issues = [];
        const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const subscriptionId = reqString(params, "subscriptionId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        try {
          await agent.unsubscribeConversationV4({
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            subscriptionId,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        const sub = subsBySubId.get(subscriptionId);
        if (sub) {
          sub.replaced = true;
          sub.live = false;
          subsBySubId.delete(subscriptionId);
          const topic = sub.topic;
          if (activeByTopic.get(topic) === subscriptionId) activeByTopic.delete(topic);
          try {
            assembler.discard(topic, subscriptionId);
          } catch {
            /* ignore */
          }
        }
        return { unsubscribed: true };
      }
      case "session.send": {
        const issues = [];
        const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const text = reqString(params, "text", issues, { nonEmpty: false });
        const requestedDelivery = optEnum(params, "requestedDelivery", ["startNow", "queue", "guide"], issues);
        const modelSelection = parseModelSelection(params.modelSelection, "modelSelection", issues);
        const mode = optEnum(params, "mode", ["build", "edit", "plan", "yolo", "guarded"], issues);
        const planEnabled = optBool(params, "planEnabled", issues);
        const commandId = optString(params, "commandId", issues, { nonEmpty: true });
        let attachmentInputs = [];
        if (params.attachments !== undefined) {
          if (!Array.isArray(params.attachments)) {
            issues.push({ path: "attachments", message: "attachments must be an array" });
          } else {
            for (let index = 0; index < params.attachments.length; index += 1) {
              const item = params.attachments[index];
              const basePath = `attachments[${index}]`;
              if (!isPlainObject(item)) {
                issues.push({ path: basePath, message: "attachment must be an object" });
                continue;
              }
              if (typeof item.path !== "string" || item.path.length === 0) {
                issues.push({ path: `${basePath}.path`, message: "path must be a non-empty string" });
              }
              let name;
              if (item.name !== undefined) {
                if (typeof item.name !== "string" || item.name.length === 0 || item.name.length > 255) {
                  issues.push({ path: `${basePath}.name`, message: "name must be a 1..255 character string" });
                } else {
                  name = item.name;
                }
              }
              let kind;
              if (item.kind !== undefined) {
                if (!["image", "text", "pdf", "office", "media", "binary"].includes(item.kind)) {
                  issues.push({ path: `${basePath}.kind`, message: "invalid attachment kind" });
                } else {
                  kind = item.kind;
                }
              }
              let mimeType;
              if (item.mimeType !== undefined) {
                if (typeof item.mimeType !== "string" || !MIME_TYPE_RE.test(item.mimeType)) {
                  issues.push({ path: `${basePath}.mimeType`, message: "invalid mimeType" });
                } else {
                  mimeType = item.mimeType;
                }
              }
              if (item.sizeBytes !== undefined) {
                if (
                  typeof item.sizeBytes !== "number" ||
                  !Number.isFinite(item.sizeBytes) ||
                  item.sizeBytes < 0
                ) {
                  issues.push({ path: `${basePath}.sizeBytes`, message: "sizeBytes must be a non-negative number" });
                }
              }
              if (typeof item.path === "string" && item.path.length > 0) {
                attachmentInputs.push({
                  path: isAbsolute(item.path) ? resolve(item.path) : resolve(workspacePath, item.path),
                  name,
                  kind,
                  mimeType,
                });
              }
            }
          }
        }
        finalizeValidation(issues);
        const attachmentRefs =
          attachmentInputs.length > 0
            ? await uploadSessionAttachments({
                sessionId,
                workspacePath,
                workspaceIdentity,
                inputs: attachmentInputs,
              })
            : [];
        const selection = modelSelection ?? defaultSelection ?? undefined;
        const payload = {
          text,
          ...(requestedDelivery ? { requestedDelivery } : {}),
          ...(selection ? { modelSelection: selection } : {}),
          ...(mode ? { mode } : {}),
          ...(planEnabled !== undefined ? { planEnabled } : {}),
          ...(attachmentRefs.length > 0 ? { attachments: attachmentRefs } : {}),
          inputOrigin: "desktop",
        };
        const envelope = {
          commandId: commandId ?? uuidv7(),
          clientId: CLIENT_ID,
          sessionId,
          type: "sendText",
          payload,
          issuedAt: nowMs(),
        };
        let ack;
        try {
          ack = await agent.sendConversationCommandV4({
            ...commandTarget(params),
            envelope,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        return { ack };
      }
      case "session.cancel": {
        const issues = [];
        const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const expectedForegroundExecutionId = optString(params, "expectedForegroundExecutionId", issues, {
          nonEmpty: true,
        });
        const commandId = optString(params, "commandId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const envelope = {
          commandId: commandId ?? uuidv7(),
          clientId: CLIENT_ID,
          sessionId,
          type: "stop",
          payload: expectedForegroundExecutionId ? { expectedForegroundExecutionId } : {},
          issuedAt: nowMs(),
        };
        let ack;
        try {
          ack = await agent.sendConversationCommandV4({
            ...commandTarget(params),
            envelope,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        return { ack };
      }
      case "session.replyPermission": {
        const issues = [];
        const sessionId = reqString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const interactionId = reqString(params, "interactionId", issues, { nonEmpty: true });
        const optionId = optString(params, "optionId", issues, { nonEmpty: false });
        const freeText = optString(params, "freeText", issues, { nonEmpty: false });
        const action = optEnum(params, "action", ["accept", "decline", "cancel"], issues);
        let content;
        if (params.content !== undefined) {
          if (!isPlainObject(params.content)) {
            issues.push({ path: "content", message: "content must be an object" });
          } else {
            content = params.content;
          }
        }
        const commandId = optString(params, "commandId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const answer = {
          ...(optionId !== undefined ? { optionId } : {}),
          ...(freeText !== undefined ? { freeText } : {}),
          ...(action !== undefined ? { action } : {}),
          ...(content !== undefined ? { content } : {}),
        };
        const envelope = {
          commandId: commandId ?? uuidv7(),
          clientId: CLIENT_ID,
          sessionId,
          type: "resolveInteraction",
          payload: { interactionId, answer },
          issuedAt: nowMs(),
        };
        let ack;
        try {
          ack = await agent.sendConversationCommandV4({
            ...commandTarget(params),
            envelope,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        return { ack };
      }
      case "models.list": {
        const issues = [];
        let selectionInput;
        if (params.selection !== undefined) {
          if (params.selection === null) selectionInput = null;
          else selectionInput = parseModelSelection(params.selection, "selection", issues, { nullable: true });
        }
        finalizeValidation(issues);
        const requestedSelection =
          params.selection !== undefined ? selectionInput : defaultSelection ?? null;
        let view = await modelSvc.getView({ selection: requestedSelection });
        // ProviderRuntime.start() is kicked off asynchronously by createLocalServices;
        // also wait for the background startup OAuth/provider sync when needed.
        if (!Array.isArray(view?.providers) || view.providers.length === 0) {
          if (accountSyncInFlight && accountSyncPromise) {
            await Promise.race([
              accountSyncPromise.catch(() => {}),
              new Promise((resolveDelay) => setTimeout(resolveDelay, 5000)),
            ]);
            try {
              const next = await modelSvc.getView({ selection: requestedSelection });
              if (next) view = next;
            } catch {
              /* fall through to the bounded retry loop */
            }
          }
          if (!Array.isArray(view?.providers) || view.providers.length === 0) {
            const deadline = nowMs() + 3000;
            while (nowMs() < deadline) {
              await new Promise((resolveDelay) => setTimeout(resolveDelay, 75));
              try {
                const next = await modelSvc.getView({ selection: requestedSelection });
                if (next) view = next;
                if (Array.isArray(view?.providers) && view.providers.length > 0) break;
              } catch {
                /* retry until the 3s deadline */
              }
            }
          }
        }
        return buildModelsListResult(view);
      }
      case "models.select": {
        const issues = [];
        const providerId = reqString(params, "providerId", issues, { nonEmpty: true });
        const modelId = reqString(params, "modelId", issues, { nonEmpty: true });
        const reasoningLevel = optString(params, "reasoningLevel", issues, { nonEmpty: true });
        const sessionId = optString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePath = optString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        if (sessionId !== undefined && workspacePath === undefined) {
          issues.push({ path: "workspacePath", message: "workspacePath is required when sessionId is provided" });
        }
        finalizeValidation(issues);
        if (sessionId === undefined) {
          const selection = {
            providerId,
            modelId,
            ...(reasoningLevel !== undefined ? { options: { reasoningLevel } } : {}),
          };
          defaultSelection = selection;
          return { selection, scope: "default" };
        }
        const sub = findActiveSub(sessionId, workspacePath);
        if (!sub) {
          fail(
            "zcode.session_not_subscribed",
            `Session is not actively subscribed: ${sessionId}`,
            { sessionId },
          );
        }
        let snapshotState;
        try {
          snapshotState = await waitForSnapshot(sub);
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        let level = reasoningLevel;
        if (level === undefined) {
          const thought = snapshotState?.config?.thought;
          if (typeof thought === "string" && thought.length > 0) level = thought;
        }
        if (level === undefined) {
          try {
            const view = await modelSvc.getView({ selection: null });
            const provider = (view.providers ?? []).find((item) => item.providerId === providerId);
            const model = provider?.models?.find((item) => item.modelId === modelId);
            const values = model?.config?.optionSpecs?.reasoningLevel?.values;
            if (Array.isArray(values) && typeof values[0] === "string" && values[0].length > 0) {
              level = values[0];
            }
          } catch {
            /* fall through to invalid_params */
          }
        }
        if (level === undefined) {
          throw invalidParams([
            {
              path: "reasoningLevel",
              message: "reasoningLevel is required (no snapshot thought or model levels available)",
            },
          ]);
        }
        const selection = {
          providerId,
          modelId,
          options: { reasoningLevel: level },
        };
        const baseRevision =
          typeof snapshotState?.revision === "number" ? snapshotState.revision : 0;
        const envelope = {
          commandId: uuidv7(),
          clientId: CLIENT_ID,
          sessionId,
          baseRevision,
          type: "switchModelConfig",
          payload: { provider: providerId, model: modelId, thought: level },
          issuedAt: nowMs(),
        };
        let ack;
        try {
          ack = await agent.sendConversationCommandV4({
            sessionId,
            workspacePath: sub.workspacePath,
            ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
            envelope,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        if (ack?.status !== "accepted" && ack?.status !== "duplicate") {
          fail("zcode.command_rejected", "switchModelConfig rejected", { ack });
        }
        return { selection, scope: "session", ack };
      }
      case "files.list": {
        const issues = [];
        const path = reqString(params, "path", issues, { nonEmpty: true, absolute: true });
        const includeHidden = optBool(params, "includeHidden", issues);
        finalizeValidation(issues);
        const checked = await assertPathAllowed(path, { allowMissing: false });
        let entries;
        try {
          entries = await fileSvc.readdir({
            path: checked.path,
            ...(includeHidden !== undefined ? { includeHidden } : {}),
          });
        } catch (error) {
          throw mapZcodeError(error, {});
        }
        return { path: checked.path, entries };
      }
      case "files.read": {
        const issues = [];
        const path = reqString(params, "path", issues, { nonEmpty: true, absolute: true });
        let offset;
        if (params.offset !== undefined) {
          if (
            typeof params.offset !== "number" ||
            !Number.isInteger(params.offset) ||
            params.offset < 0
          ) {
            issues.push({ path: "offset", message: "offset must be a non-negative integer" });
          } else offset = params.offset;
        }
        let length;
        if (params.length !== undefined) {
          if (
            typeof params.length !== "number" ||
            !Number.isInteger(params.length) ||
            params.length < 1
          ) {
            issues.push({ path: "length", message: "length must be a positive integer" });
          } else length = params.length;
        }
        finalizeValidation(issues);
        const checked = await assertPathAllowed(path, { allowMissing: false });
        try {
          const slice = await fileSvc.readTextFile({
            path: checked.path,
            ...(offset !== undefined ? { offset } : {}),
            ...(length !== undefined ? { length } : {}),
          });
          const preview = inferFilePreview(checked.path, slice.isBinary);
          const result = {
            ...slice,
            localPath: checked.realPath ?? checked.path,
            mimeType: preview.mime,
            previewKind: preview.previewKind,
          };
          const fullRead =
            (offset === undefined || offset === 0) &&
            (length === undefined || length >= slice.totalBytes);
          if (
            (preview.previewKind === "image" || preview.previewKind === "svg") &&
            fullRead &&
            slice.totalBytes > 0 &&
            slice.totalBytes <= PREVIEW_BASE64_MAX_BYTES
          ) {
            try {
              const raw = await readFile(checked.realPath ?? checked.path);
              result.base64 = raw.toString("base64");
            } catch {
              /* localPath remains available for direct loading */
            }
          }
          return result;
        } catch (error) {
          throw mapZcodeError(error, {});
        }
      }
      case "git.status": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const checked = await assertPathAllowed(workspacePath, { allowMissing: true });
        try {
          const [summary, unstagedRaw, stagedRaw] = await Promise.all([
            gitSvc.getRepositorySummary({ workspacePath: checked.path }),
            gitSvc.getChanges({ workspacePath: checked.path, sourceId: "unstaged" }),
            gitSvc.getChanges({ workspacePath: checked.path, sourceId: "staged" }),
          ]);
          const unstaged = (unstagedRaw ?? []).map((change) => ({
            ...change,
            staged: change.isStaged === true,
          }));
          const staged = (stagedRaw ?? []).map((change) => ({
            ...change,
            staged: change.isStaged !== false,
          }));
          return { summary, unstaged, staged };
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
      }
      case "git.diff": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const path = reqString(params, "path", issues, { nonEmpty: true });
        const staged = optBool(params, "staged", issues);
        const sourceId = optEnum(params, "sourceId", ["unstaged", "staged", "branch", "last-turn"], issues);
        finalizeValidation(issues);
        const checkedWorkspace = await assertPathAllowed(workspacePath, { allowMissing: true });
        const candidatePath = isAbsolute(path) ? resolve(path) : resolve(checkedWorkspace.path, path);
        await assertPathAllowed(candidatePath, { allowMissing: true });
        try {
          return await gitSvc.getDiff({
            workspacePath: checkedWorkspace.path,
            path,
            ...(staged !== undefined ? { staged } : {}),
            ...(sourceId !== undefined ? { sourceId } : {}),
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
      }
      case "terminal.create": {
        return await createTerminalHandle(params);
      }
      case "terminal.write": {
        const issues = [];
        const id = reqString(params, "id", issues, { nonEmpty: true });
        const data = reqString(params, "data", issues, { nonEmpty: false });
        finalizeValidation(issues);
        const entry = terminals.get(id);
        if (!entry) {
          fail("zcode.upstream_error", `Terminal not found: ${id}`, {
            cause: "terminal_not_found",
            id,
          });
        }
        try {
          if (entry.kind === "service") {
            await terminalSvc.write({ id: entry.serviceId, data });
          } else {
            entry.pty.write(data);
          }
        } catch (error) {
          throw mapZcodeError(error, {});
        }
        return { ok: true };
      }
      case "terminal.resize": {
        const issues = [];
        const id = reqString(params, "id", issues, { nonEmpty: true });
        let cols;
        if (params.cols === undefined || typeof params.cols !== "number" || !Number.isInteger(params.cols) || params.cols < 1 || params.cols > 4000) {
          issues.push({ path: "cols", message: "cols must be an integer between 1 and 4000" });
        } else cols = params.cols;
        let rows;
        if (params.rows === undefined || typeof params.rows !== "number" || !Number.isInteger(params.rows) || params.rows < 1 || params.rows > 2000) {
          issues.push({ path: "rows", message: "rows must be an integer between 1 and 2000" });
        } else rows = params.rows;
        finalizeValidation(issues);
        const entry = terminals.get(id);
        if (!entry) {
          fail("zcode.upstream_error", `Terminal not found: ${id}`, {
            cause: "terminal_not_found",
            id,
          });
        }
        try {
          if (entry.kind === "service") {
            await terminalSvc.resize({ id: entry.serviceId, cols, rows });
          } else {
            entry.pty.resize(cols, rows);
          }
          entry.cols = cols;
          entry.rows = rows;
        } catch (error) {
          throw mapZcodeError(error, {});
        }
        return { ok: true };
      }
      case "terminal.dispose": {
        const issues = [];
        const id = reqString(params, "id", issues, { nonEmpty: true });
        finalizeValidation(issues);
        await disposeTerminalEntry(id, { callService: true });
        return { ok: true };
      }
      case "git.branches": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const checked = await assertPathAllowed(workspacePath, { allowMissing: true });
        try {
          const result = await gitSvc.getLocalBranches({ workspacePath: checked.path });
          const current = typeof result.currentBranchName === "string" ? result.currentBranchName : undefined;
          return {
            ...(current !== undefined ? { current } : {}),
            branches: (result.branches ?? []).map((branch) => ({
              name: branch.name,
              current: branch.isCurrent === true,
              ...(typeof branch.upstreamName === "string" && branch.upstreamName
                ? { upstream: branch.upstreamName }
                : {}),
            })),
          };
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
      }
      case "git.switchBranch": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const branch = reqString(params, "branch", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const checked = await assertPathAllowed(workspacePath, { allowMissing: true });
        try {
          const result = await gitSvc.switchBranch({
            workspacePath: checked.path,
            targetBranchName: branch,
          });
          if (!result || result.ok !== true) {
            const issue = Array.isArray(result?.issues) ? result.issues[0] : undefined;
            fail(
              "zcode.upstream_error",
              issue?.message || `Failed to switch branch to ${branch}`,
              { cause: "branch_switch_failed", issues: result?.issues ?? [] },
            );
          }
          return { ok: true, branch: result.branchName ?? branch };
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
      }
      case "git.stage":
      case "git.unstage":
      case "git.discard": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        let paths;
        if (!Array.isArray(params.paths) || params.paths.some((item) => typeof item !== "string" || item.length === 0)) {
          issues.push({ path: "paths", message: "paths must be an array of non-empty strings" });
        } else {
          paths = params.paths;
        }
        const staged = optBool(params, "staged", issues);
        finalizeValidation(issues);
        const checked = await assertPathAllowed(workspacePath, { allowMissing: true });
        for (const item of paths) {
          const candidate = isAbsolute(item) ? resolve(item) : resolve(checked.path, item);
          await assertPathAllowed(candidate, { allowMissing: true });
        }
        try {
          if (method === "git.stage") {
            await gitSvc.stagePaths({ workspacePath: checked.path, paths });
          } else if (method === "git.unstage") {
            await gitSvc.unstagePaths({ workspacePath: checked.path, paths });
          } else {
            await gitSvc.discardPaths({
              workspacePath: checked.path,
              paths,
              ...(staged !== undefined ? { staged } : {}),
            });
          }
          return { ok: true };
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
      }
      case "git.commit": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const message = reqString(params, "message", issues, { nonEmpty: true });
        let paths;
        if (params.paths !== undefined) {
          if (!Array.isArray(params.paths) || params.paths.some((item) => typeof item !== "string" || item.length === 0)) {
            issues.push({ path: "paths", message: "paths must be an array of non-empty strings" });
          } else {
            paths = params.paths;
          }
        }
        const stagedOnly = optBool(params, "stagedOnly", issues);
        finalizeValidation(issues);
        const checked = await assertPathAllowed(workspacePath, { allowMissing: true });
        if (paths) {
          for (const item of paths) {
            const candidate = isAbsolute(item) ? resolve(item) : resolve(checked.path, item);
            await assertPathAllowed(candidate, { allowMissing: true });
          }
        }
        try {
          const result = await gitSvc.commit({
            workspacePath: checked.path,
            message,
            ...(paths ? { paths } : {}),
            ...(stagedOnly !== undefined ? { stagedOnly } : {}),
          });
          return {
            ok: true,
            ...(typeof result?.commitHash === "string" && result.commitHash
              ? { hash: result.commitHash }
              : {}),
            summary: message,
          };
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
      }
      case "workflow.listRuns": {
        const issues = [];
        const sessionId = optString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePathParam = optString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentityParam = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        finalizeValidation(issues);
        if (!sessionId) return { runs: [] };
        const target = await resolveWorkflowTarget(sessionId, workspacePathParam, workspaceIdentityParam);
        if (!target) {
          fail("zcode.session_not_found", `Session not found: ${sessionId}`, {
            sessionId,
            ...(workspacePathParam ? { workspacePath: workspacePathParam } : {}),
          });
        }
        const sub = findActiveSub(sessionId, target.workspacePath);
        let summaries = [];
        try {
          const result = await agent.conversationWorkflowRunsV4({
            sessionId,
            workspacePath: target.workspacePath,
            ...(target.workspaceIdentity ? { workspaceIdentity: target.workspaceIdentity } : {}),
          });
          summaries = Array.isArray(result?.runs) ? result.runs : [];
        } catch (error) {
          if (!sub || !sub.workflowRuns || sub.workflowRuns.size === 0) {
            throw mapZcodeError(error, { workspacePath: target.workspacePath, sessionId });
          }
        }
        const runs = new Map();
        for (const summary of summaries) {
          const full = sub?.workflowRuns?.get(summary.runId);
          runs.set(
            summary.runId,
            full
              ? mapWorkflowRunState(full, { sessionId, summary })
              : mapWorkflowRunSummary(summary, { sessionId }),
          );
        }
        if (sub?.workflowRuns) {
          for (const [runId, runState] of sub.workflowRuns) {
            if (!runs.has(runId)) {
              runs.set(runId, mapWorkflowRunState(runState, { sessionId, summary: null }));
            }
          }
        }
        return { runs: [...runs.values()] };
      }
      case "workflow.getRun": {
        const issues = [];
        const runId = reqString(params, "runId", issues, { nonEmpty: true });
        const sessionId = optString(params, "sessionId", issues, { nonEmpty: true });
        const workspacePathParam = optString(params, "workspacePath", issues, { nonEmpty: true });
        const workspaceIdentityParam = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        finalizeValidation(issues);
        if (sessionId) {
          const target = await resolveWorkflowTarget(sessionId, workspacePathParam, workspaceIdentityParam);
          if (!target) {
            fail("zcode.session_not_found", `Session not found: ${sessionId}`, {
              sessionId,
              ...(workspacePathParam ? { workspacePath: workspacePathParam } : {}),
            });
          }
          const sub = findActiveSub(sessionId, target.workspacePath);
          const full = sub?.workflowRuns?.get(runId);
          let summary = null;
          let queryError = null;
          try {
            const result = await agent.conversationWorkflowRunsV4({
              sessionId,
              workspacePath: target.workspacePath,
              ...(target.workspaceIdentity ? { workspaceIdentity: target.workspaceIdentity } : {}),
            });
            summary = (result?.runs ?? []).find((item) => item.runId === runId) ?? null;
          } catch (error) {
            queryError = mapZcodeError(error, { workspacePath: target.workspacePath, sessionId });
          }
          if (full) return { run: mapWorkflowRunState(full, { sessionId, summary }) };
          if (summary) return { run: mapWorkflowRunSummary(summary, { sessionId }) };
          if (queryError && !sub) throw queryError;
          fail("zcode.workflow_run_not_found", `Workflow run not found: ${runId}`, {
            runId,
            sessionId,
          });
        }
        for (const sub of subsBySubId.values()) {
          if (sub.replaced) continue;
          if (workspacePathParam && sub.workspacePath !== workspacePathParam) continue;
          const full = sub.workflowRuns?.get(runId);
          if (full) return { run: mapWorkflowRunState(full, { sessionId: sub.sessionId, summary: null }) };
        }
        fail("zcode.workflow_run_not_found", `Workflow run not found: ${runId}`, {
          runId,
          ...(sessionId ? { sessionId } : {}),
        });
      }
      case "browserExt.status": {
        return browserExtStatus();
      }
      case "browserExt.start": {
        return await startBrowserExt();
      }
      case "browserExt.stop": {
        return await stopBrowserExt();
      }
      case "browserExt.tabs": {
        return await browserExtTabs();
      }
      case "browserExt.describe": {
        return await browserExtDescribe();
      }
      case "browserExt.execute": {
        return await browserExtExecute(params);
      }
      case "auth.status": {
        return await authStatus();
      }
      case "auth.startOAuth": {
        return await authStartOAuth(params);
      }
      case "auth.handleCallback": {
        return await authHandleCallback(params);
      }
      case "settings.get": {
        return await handleSettingsGet();
      }
      case "settings.update": {
        return await handleSettingsUpdate(params);
      }
      case "auth.logout": {
        return await handleAuthLogout(params);
      }
      case "sessions.pin": {
        const issues = [];
        const { sessionId, workspacePath, workspaceIdentity } = parseSessionActionParams(params, issues);
        const pinned = reqBool(params, "pinned", issues);
        finalizeValidation(issues);
        ensureTaskWatcher(workspacePath, workspaceIdentity);
        try {
          await taskSvc.setTaskPinned({
            taskId: sessionId,
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            pinned,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        return { ok: true };
      }
      case "sessions.archive": {
        const issues = [];
        const { sessionId, workspacePath, workspaceIdentity } = parseSessionActionParams(params, issues);
        const archived = reqBool(params, "archived", issues);
        finalizeValidation(issues);
        ensureTaskWatcher(workspacePath, workspaceIdentity);
        try {
          const target = {
            taskId: sessionId,
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
          };
          if (archived) await taskSvc.archiveTask(target);
          else await taskSvc.unarchiveTask(target);
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        return { ok: true };
      }
      case "sessions.setUnread": {
        const issues = [];
        const { sessionId, workspacePath, workspaceIdentity } = parseSessionActionParams(params, issues);
        const unread = reqBool(params, "unread", issues);
        const expectedUnreadAt = optInt(params, "expectedUnreadAt", issues, { min: 0 });
        finalizeValidation(issues);
        ensureTaskWatcher(workspacePath, workspaceIdentity);
        try {
          await taskSvc.setTaskUnread({
            taskId: sessionId,
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            unread,
            ...(expectedUnreadAt !== undefined ? { expectedUnreadAt } : {}),
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        return { ok: true };
      }
      case "session.loadOlder": {
        const issues = [];
        const { sessionId, workspacePath, workspaceIdentity } = parseSessionActionParams(params, issues);
        const beforeRowId = reqInt(params, "beforeRowId", issues, { min: 0 });
        const limit = optInt(params, "limit", issues, { min: 1, max: 200 });
        finalizeValidation(issues);
        let result;
        try {
          result = await agent.conversationRowsRangeV4({
            sessionId,
            workspacePath,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            beforeRowId,
            limit: limit ?? 60,
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath, sessionId });
        }
        return {
          rows: Array.isArray(result?.rows) ? result.rows : [],
          ...(typeof result?.atSeq === "number" ? { atSeq: result.atSeq } : {}),
          ...(typeof result?.atRevision === "number" ? { atRevision: result.atRevision } : {}),
          ...(typeof result?.atLogEpoch === "string" ? { atLogEpoch: result.atLogEpoch } : {}),
          hasMore: result?.hasMore === true,
        };
      }
      case "session.replyUserInput": {
        const issues = [];
        const { sessionId, workspacePath } = parseSessionActionParams(params, issues);
        const interactionId = reqString(params, "interactionId", issues, { nonEmpty: true });
        if (!isPlainObject(params.answer)) {
          issues.push({ path: "answer", message: "answer must be an object" });
        }
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "resolveInteraction",
          payload: { interactionId, answer: params.answer },
        });
        return commandResponse(ack);
      }
      case "session.editQuery": {
        const issues = [];
        const { sessionId, workspacePath, workspaceIdentity, baseRevision, baseLogEpoch } =
          parseSessionActionParams(params, issues, { requireBaseRevision: true, requireBaseLogEpoch: true });
        const rowId = reqInt(params, "rowId", issues, { min: 0 });
        const entityId = reqString(params, "entityId", issues, { nonEmpty: true });
        const newText = reqString(params, "newText", issues, { nonEmpty: false });
        const workspaceMode = optEnum(params, "workspaceMode", ["preserve", "rewind"], issues);
        const parsedAttachments = parseAttachmentInputs(
          params,
          typeof workspacePath === "string" && workspacePath ? workspacePath : ".",
          issues,
        );
        finalizeValidation(issues);
        let attachmentRefs;
        if (parsedAttachments.provided) {
          attachmentRefs =
            parsedAttachments.inputs.length > 0
              ? await uploadSessionAttachments({
                  sessionId,
                  workspacePath,
                  workspaceIdentity,
                  inputs: parsedAttachments.inputs,
                })
              : [];
        }
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "editUserQuery",
          baseRevision,
          baseLogEpoch,
          payload: {
            target: { rowId, entityId },
            newText,
            ...(workspaceMode !== undefined ? { workspaceMode } : {}),
            ...(parsedAttachments.provided ? { attachments: attachmentRefs ?? [] } : {}),
          },
        });
        return commandResponse(ack);
      }
      case "session.fork": {
        const issues = [];
        const { sessionId, baseRevision, baseLogEpoch } = parseSessionActionParams(params, issues, {
          requireBaseRevision: true,
          requireBaseLogEpoch: true,
        });
        const rowId = reqInt(params, "rowId", issues, { min: 0 });
        const entityId = reqString(params, "entityId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "forkAssistant",
          baseRevision,
          baseLogEpoch,
          payload: { target: { rowId, entityId } },
        });
        const forkedSessionId =
          ack && ack.result && typeof ack.result.sessionId === "string" ? ack.result.sessionId : undefined;
        return {
          ...commandResponse(ack),
          ...(forkedSessionId ? { sessionId: forkedSessionId } : {}),
        };
      }
      case "session.rewindFiles": {
        const issues = [];
        const { sessionId, baseRevision, baseLogEpoch } = parseSessionActionParams(params, issues, {
          requireBaseRevision: true,
          requireBaseLogEpoch: true,
        });
        const rowId = reqInt(params, "rowId", issues, { min: 0 });
        const entityId = reqString(params, "entityId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "applyFileRewind",
          baseRevision,
          baseLogEpoch,
          payload: { target: { rowId, entityId } },
        });
        return commandResponse(ack);
      }
      case "queue.delete": {
        const issues = [];
        const { sessionId, baseRevision } = parseSessionActionParams(params, issues, {
          requireBaseRevision: true,
        });
        const queueItemId = reqString(params, "queueItemId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "deleteQueueItem",
          baseRevision,
          payload: { queueItemId },
        });
        return commandResponse(ack);
      }
      case "queue.sendNow": {
        const issues = [];
        const { sessionId, baseRevision } = parseSessionActionParams(params, issues, {
          requireBaseRevision: true,
        });
        const queueItemId = reqString(params, "queueItemId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "sendQueuedNow",
          baseRevision,
          payload: { queueItemId },
        });
        return commandResponse(ack);
      }
      case "queue.edit": {
        const issues = [];
        const { sessionId } = parseSessionActionParams(params, issues);
        const queueItemId = reqString(params, "queueItemId", issues, { nonEmpty: true });
        const newText = reqString(params, "newText", issues, { nonEmpty: false });
        const editorId = optString(params, "editorId", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "editQueueItem",
          payload: {
            queueItemId,
            newText,
            ...(editorId !== undefined ? { editorId } : {}),
          },
        });
        return commandResponse(ack);
      }
      case "queue.setAutoDrain": {
        const issues = [];
        const { sessionId, baseRevision } = parseSessionActionParams(params, issues, {
          requireBaseRevision: true,
        });
        const autoDrain = reqBool(params, "autoDrain", issues);
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "setAutoDrain",
          baseRevision,
          payload: { autoDrain },
        });
        return commandResponse(ack);
      }
      case "queue.setFollowupMode": {
        const issues = [];
        const { sessionId, baseRevision } = parseSessionActionParams(params, issues, {
          requireBaseRevision: true,
        });
        const mode = reqEnum(params, "mode", ["queue", "guide"], issues);
        finalizeValidation(issues);
        const ack = await dispatchAgentCommand(params, {
          sessionId,
          type: "setFollowupMode",
          baseRevision,
          payload: { mode },
        });
        return commandResponse(ack);
      }
      case "files.search": {
        const issues = [];
        const rootPath = reqString(params, "rootPath", issues, { nonEmpty: true });
        const workspaceIdentity = optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const query = reqString(params, "query", issues, { nonEmpty: false });
        const limit = optInt(params, "limit", issues, { min: 0 });
        const refresh = optBool(params, "refresh", issues);
        finalizeValidation(issues);
        const checked = await assertPathAllowed(rootPath, { allowMissing: false });
        if (!fileSvc || typeof fileSvc.searchWorkspaceFiles !== "function") {
          fail("zcode.runtime_unavailable", "File service search is unavailable", {
            cause: "file_search_unavailable",
          });
        }
        let entries;
        try {
          entries = await fileSvc.searchWorkspaceFiles({
            rootPath: checked.path,
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            query,
            ...(limit !== undefined ? { limit } : {}),
            ...(refresh !== undefined ? { refresh } : {}),
          });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath: checked.path });
        }
        const files = (Array.isArray(entries) ? entries : []).map((entry) => ({
          name: entry.name,
          path: entry.path,
          relativePath: entry.relativePath,
          type: entry.type,
        }));
        return { files };
      }
      case "commands.list": {
        return await handleCommandsList(params);
      }
      case "git.push": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        const remote = optString(params, "remote", issues, { nonEmpty: true });
        const branch = optString(params, "branch", issues, { nonEmpty: true });
        const setUpstream = optBool(params, "setUpstream", issues);
        if (remote !== undefined) {
          const error = gitRemoteNameError(remote);
          if (error) issues.push({ path: "remote", message: `remote ${error}` });
        }
        if (branch !== undefined) {
          const error = gitBranchNameError(branch);
          if (error) issues.push({ path: "branch", message: `branch ${error}` });
        }
        finalizeValidation(issues);
        const checked = await assertPathAllowed(workspacePath, { allowMissing: true });
        const cwd = checked.path;
        let pushRemote = remote;
        let pushBranch = branch;
        if (pushRemote !== undefined) {
          await assertNamedGitRemoteExists(cwd, pushRemote, "remote");
        }
        if (pushBranch !== undefined && pushRemote === undefined) {
          const configResult = await runExecFile(
            "git",
            ["config", "--get", `branch.${pushBranch}.remote`],
            { cwd, timeout: 10000 },
          );
          const configuredRemote = configResult.code === 0 ? configResult.stdout.trim() : "";
          if (configuredRemote) {
            const error = gitRemoteNameError(configuredRemote);
            if (error) {
              fail("bridge.invalid_params", "Invalid configured git remote", {
                issues: [
                  { path: "remote", message: `branch.${pushBranch}.remote ${error}` },
                ],
              });
            }
            await assertNamedGitRemoteExists(cwd, configuredRemote, "remote");
            pushRemote = configuredRemote;
          } else {
            pushRemote = await gitDefaultRemote(cwd);
          }
          if (!pushRemote) {
            fail("bridge.invalid_params", "remote is required when branch is specified", {
              issues: [{ path: "remote", message: "remote is required when branch is specified" }],
            });
          }
          await assertNamedGitRemoteExists(cwd, pushRemote, "remote");
        }
        if (setUpstream === true) {
          if (pushBranch === undefined) pushBranch = await gitCurrentBranch(cwd);
          if (pushRemote === undefined) pushRemote = await gitDefaultRemote(cwd);
          if (!pushRemote) {
            fail("bridge.invalid_params", "remote is required when setUpstream is true", {
              issues: [{ path: "remote", message: "remote is required when setUpstream is true" }],
            });
          }
          await assertNamedGitRemoteExists(cwd, pushRemote, "remote");
          if (!pushBranch) {
            fail("bridge.invalid_params", "branch is required when setUpstream is true", {
              issues: [{ path: "branch", message: "branch is required when setUpstream is true" }],
            });
          }
          const branchError = gitBranchNameError(pushBranch);
          if (branchError) {
            fail("bridge.invalid_params", "Invalid branch name", {
              issues: [{ path: "branch", message: `branch ${branchError}` }],
            });
          }
        }
        const args = ["push"];
        if (setUpstream === true) args.push("-u");
        if (pushRemote !== undefined) args.push(pushRemote);
        if (pushBranch !== undefined) args.push(pushBranch);
        const result = await runExecFile("git", args, { cwd, timeout: 120000 });
        if (result.code !== 0) throw gitCommandError(result, workspacePath, "git push failed");
        const output = formatGitOutput(result);
        return { ok: true, ...(output ? { output } : {}) };
      }
      case "git.pull": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        finalizeValidation(issues);
        const result = await runGitInWorkspace(workspacePath, ["pull"], { timeoutMs: 120000 });
        if (result.code !== 0) throw gitCommandError(result, workspacePath, "git pull failed");
        const output = formatGitOutput(result);
        return { ok: true, ...(output ? { output } : {}) };
      }
      case "git.fetch": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        finalizeValidation(issues);
        const result = await runGitInWorkspace(workspacePath, ["fetch", "--prune"], {
          timeoutMs: 120000,
        });
        if (result.code !== 0) throw gitCommandError(result, workspacePath, "git fetch failed");
        const output = formatGitOutput(result);
        return { ok: true, ...(output ? { output } : {}) };
      }
      case "git.createBranch": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const name = reqString(params, "name", issues, { nonEmpty: true });
        const checkout = optBool(params, "checkout", issues);
        if (name !== undefined) {
          const error = gitBranchNameError(name);
          if (error) issues.push({ path: "name", message: `name ${error}` });
        }
        finalizeValidation(issues);
        const shouldCheckout = checkout !== false;
        const result = await runGitInWorkspace(
          workspacePath,
          shouldCheckout ? ["checkout", "-b", name] : ["branch", name],
          { timeoutMs: 30000 },
        );
        if (result.code !== 0) throw gitCommandError(result, workspacePath, "git createBranch failed");
        return { ok: true, branch: name };
      }
      case "git.deleteBranch": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const name = reqString(params, "name", issues, { nonEmpty: true });
        const force = optBool(params, "force", issues);
        if (name !== undefined) {
          const error = gitBranchNameError(name);
          if (error) issues.push({ path: "name", message: `name ${error}` });
        }
        finalizeValidation(issues);
        const result = await runGitInWorkspace(
          workspacePath,
          ["branch", force === true ? "-D" : "-d", "--", name],
          { timeoutMs: 30000 },
        );
        if (result.code !== 0) throw gitCommandError(result, workspacePath, "git deleteBranch failed");
        return { ok: true };
      }
      case "git.stash": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const message = optString(params, "message", issues, { nonEmpty: false });
        finalizeValidation(issues);
        const result = await runGitInWorkspace(
          workspacePath,
          message ? ["stash", "push", "-m", message] : ["stash", "push"],
          { timeoutMs: 30000 },
        );
        if (result.code !== 0) throw gitCommandError(result, workspacePath, "git stash failed");
        const output = formatGitOutput(result);
        return { ok: true, ...(output ? { output } : {}) };
      }
      case "git.stashPop": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        finalizeValidation(issues);
        const result = await runGitInWorkspace(workspacePath, ["stash", "pop"], { timeoutMs: 30000 });
        if (result.code !== 0) throw gitCommandError(result, workspacePath, "git stash pop failed");
        const output = formatGitOutput(result);
        return { ok: true, ...(output ? { output } : {}) };
      }
      case "git.log": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        let limit = 20;
        if (params.limit !== undefined) {
          if (typeof params.limit !== "number" || !Number.isFinite(params.limit)) {
            issues.push({ path: "limit", message: "limit must be a number" });
          } else {
            limit = Math.min(100, Math.max(1, Math.trunc(params.limit)));
          }
        }
        finalizeValidation(issues);
        const result = await runGitInWorkspace(
          workspacePath,
          ["log", "-n", String(limit), "--format=%H%x1f%h%x1f%s%x1f%an%x1f%aI"],
          { timeoutMs: 30000 },
        );
        if (result.code !== 0) {
          const combined = `${result.stderr || ""} ${result.stdout || ""}`;
          if (
            combined.includes("does not have any commits yet") ||
            combined.includes("unknown revision or path not in the working tree")
          ) {
            return { commits: [] };
          }
          throw gitCommandError(result, workspacePath, "git log failed");
        }
        const commits = [];
        for (const rawLine of result.stdout.split("\n")) {
          let line = rawLine;
          if (line.endsWith("\r")) line = line.slice(0, -1);
          if (!line.trim()) continue;
          const parts = line.split("\x1f");
          if (parts.length < 5) continue;
          const hash = parts[0];
          const shortHash = parts[1];
          const date = parts[parts.length - 1];
          const author = parts[parts.length - 2];
          const subject = parts.slice(2, parts.length - 2).join("\x1f");
          commits.push({ hash, shortHash, subject, author, date });
        }
        return { commits };
      }
      case "files.write": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const path = reqString(params, "path", issues, { nonEmpty: true });
        const content = reqString(params, "content", issues, { nonEmpty: false });
        finalizeValidation(issues);
        const workspace = await prepareFsWorkspace(workspacePath);
        const target = resolveWorkspaceTargetPath(workspace.workspacePath, path, issues, "path");
        finalizeValidation(issues);
        await assertFsTargetConfined(workspace.realRoot, target.target);
        try {
          await mkdir(dirname(target.target), { recursive: true });
          await writeFile(target.target, content, "utf8");
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
        return { ok: true, bytes: Buffer.byteLength(content, "utf8") };
      }
      case "files.createDir": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const path = reqString(params, "path", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const workspace = await prepareFsWorkspace(workspacePath);
        const target = resolveWorkspaceTargetPath(workspace.workspacePath, path, issues, "path");
        finalizeValidation(issues);
        await assertFsTargetConfined(workspace.realRoot, target.target);
        try {
          await mkdir(target.target, { recursive: true });
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
        return { ok: true };
      }
      case "files.rename": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const from = reqString(params, "from", issues, { nonEmpty: true });
        const to = reqString(params, "to", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const workspace = await prepareFsWorkspace(workspacePath);
        const targetIssues = [];
        const fromTarget = resolveWorkspaceTargetPath(workspace.workspacePath, from, targetIssues, "from");
        const toTarget = resolveWorkspaceTargetPath(workspace.workspacePath, to, targetIssues, "to");
        finalizeValidation(targetIssues);
        await assertFsTargetConfined(workspace.realRoot, fromTarget.target);
        await assertFsTargetConfined(workspace.realRoot, toTarget.target);
        try {
          await renamePath(fromTarget.target, toTarget.target);
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
        return { ok: true };
      }
      case "files.delete": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const path = reqString(params, "path", issues, { nonEmpty: true });
        finalizeValidation(issues);
        const workspace = await prepareFsWorkspace(workspacePath);
        const target = resolveWorkspaceTargetPath(workspace.workspacePath, path, issues, "path");
        finalizeValidation(issues);
        // Validate the parent chain first. A final-leaf symlink is unlinked as a link without following it.
        await assertFsTargetConfined(workspace.realRoot, dirname(target.target));
        let leafInfo = null;
        try {
          leafInfo = await lstat(target.target);
        } catch (error) {
          if (!error || error.code !== "ENOENT") {
            throw mapZcodeError(error, { workspacePath });
          }
        }
        try {
          if (leafInfo && leafInfo.isSymbolicLink()) {
            await unlink(target.target);
          } else {
            await rm(target.target, { recursive: true, force: false });
          }
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
        return { ok: true };
      }
      case "files.searchText": {
        const issues = [];
        const workspacePath = reqString(params, "workspacePath", issues, { nonEmpty: true });
        optString(params, "workspaceIdentity", issues, { nonEmpty: false });
        const query = reqString(params, "query", issues, { nonEmpty: false });
        let limit = 100;
        if (params.limit !== undefined) {
          if (typeof params.limit !== "number" || !Number.isFinite(params.limit)) {
            issues.push({ path: "limit", message: "limit must be a number" });
          } else {
            limit = Math.min(500, Math.max(1, Math.trunc(params.limit)));
          }
        }
        finalizeValidation(issues);
        const workspace = await prepareFsWorkspace(workspacePath);
        const workspaceRoot = workspace.realRoot;
        let workspaceInfo;
        try {
          workspaceInfo = await stat(workspaceRoot);
        } catch (error) {
          throw mapZcodeError(error, { workspacePath });
        }
        if (!workspaceInfo.isDirectory()) {
          fail("bridge.invalid_params", "workspacePath must be a directory", {
            issues: [{ path: "workspacePath", message: "workspacePath must be a directory" }],
          });
        }
        if (query.length === 0) return { matches: [] };
        const rgResult = await runExecFile(
          "rg",
          ["--json", "--fixed-strings", "--smart-case", "--max-count", "20", "--max-filesize", "1M", "--", query, "."],
          { cwd: workspaceRoot, timeout: 30000 },
        );
        if (rgResult.code === "ENOENT") {
          return { matches: await searchTextWithNode(workspaceRoot, query, limit) };
        }
        if (rgResult.code !== 0 && rgResult.code !== 1) {
          throw new Error(rgResult.stderr.trim() || `rg failed with code ${rgResult.code}`);
        }
        return { matches: parseRgJsonMatches(rgResult.stdout, workspaceRoot, limit) };
      }
      default:
        return await handleM3Request(method, params, {
          services,
          svcMod,
          nodeMod,
          rawAgent,
          agent,
          sessionSvc,
          assertPathAllowed,
          collectAllowedRoots,
          dispatchAgentCommand,
          emit,
          registerShareSecret: registerShareRedactionSecret,
        });
    }
  }

  function resolveWorkspaceKey(params) {
    return params.workspaceIdentity?.trim() || params.workspacePath;
  }

  function formatModelPickerValue(selection) {
    if (!selection) return "";
    const base = `${selection.providerId}/${selection.modelId}`;
    const reasoningLevel = selection.options?.reasoningLevel;
    return reasoningLevel ? `${base}$${reasoningLevel}` : base;
  }

  async function resolveAutomationSubmissionModelSelection(params) {
    if (params.fixedSelection) return params.fixedSelection;
    const selection = params.readSelection ? await params.readSelection() : params.selection;
    if (selection) {
      const view = await params.modelSelectionService.getView({ selection });
      if (view.selectionIssue || !view.effectiveSelection?.options?.reasoningLevel) {
        throw new Error("Automation 模型选择不可用，请重新选择模型与思考档位");
      }
      return view.effectiveSelection;
    }
    const preferredSelection = (await params.modelSelectionService.getView()).preferredSelection;
    if (!preferredSelection?.options?.reasoningLevel) {
      throw new Error("Automation 无法从目标 Host 解析首选模型");
    }
    return preferredSelection;
  }

  async function getAutomationRepo() {
    if (automationRepo) return automationRepo;
    if (!nodeMod || typeof nodeMod.AutomationRepo !== "function") {
      throw new Error("AutomationRepo is unavailable in this runtime");
    }
    const repo = new nodeMod.AutomationRepo();
    automationRepo = repo;
    try {
      if (typeof repo.ensureReady === "function") await repo.ensureReady();
    } catch (error) {
      if (automationRepo === repo) automationRepo = null;
      throw error;
    }
    return repo;
  }

  function parseCronRunScheduledAt(runId, automationId) {
    const prefix = `${automationId}:`;
    if (!runId.startsWith(prefix)) return null;
    const value = Number(runId.slice(prefix.length).split(":")[0]);
    return Number.isSafeInteger(value) && value > 0 ? value : null;
  }

  function logAutomationWarn(message, error) {
    const detail = error && error.message ? error.message : String(error ?? "");
    log(`${message}${detail ? `: ${detail}` : ""}`);
  }

  async function recordCronRunOutcomeBestEffort(params) {
    try {
      await params.repo.ensureRunClaimed({
        runId: params.runId,
        automationId: params.automationId,
        workspaceKey: params.workspaceKey,
        scheduledAt: params.scheduledAt,
        trigger: params.trigger,
      });
      await params.repo.markRunOutcome(params.runId, params.outcome, params.error);
    } catch (error) {
      logAutomationWarn(
        `回写定时任务运行结果失败 automation=${params.automationId} runId=${params.runId}`,
        error,
      );
    }
  }

  async function releaseManualClaimBestEffort(params) {
    try {
      await params.repo.releaseManualClaim(params.automationId, params.workspaceKey);
    } catch (error) {
      logAutomationWarn(
        `释放 manual automation claim 失败 automation=${params.automationId} runId=${params.runId}`,
        error,
      );
    }
  }

  async function settleManualDispatchFailureBestEffort(params) {
    const errorMessage =
      params.dispatchError instanceof Error
        ? params.dispatchError.message
        : String(params.dispatchError);
    try {
      await params.repo.markRunDispatch({
        runId: params.runId,
        dispatchStatus: "failed_to_dispatch",
        error: errorMessage,
      });
    } catch (error) {
      logAutomationWarn(
        `回写 manual automation 派发失败状态失败 automation=${params.automationId} runId=${params.runId}`,
        error,
      );
    }
    await releaseManualClaimBestEffort(params);
  }

  async function settleCronRunTerminalOutcome(params) {
    await recordCronRunOutcomeBestEffort(params);
    if (params.trigger !== "manual") return;
    await releaseManualClaimBestEffort(params);
  }

  function startManualClaimHeartbeat(params) {
    const timer = setInterval(() => {
      void params.repo.touchManualClaim(params.automationId, params.workspaceKey).catch((error) => {
        logAutomationWarn(
          `续租 manual automation claim 失败 automation=${params.automationId} runId=${params.runId}`,
          error,
        );
      });
    }, 60000);
    if (typeof timer.unref === "function") timer.unref();
    return { dispose: () => clearInterval(timer) };
  }

  async function watchCronRunBotDeliveryLocal(params) {
    const target = await params.repo.getBotDeliveryTarget(params.automationId, params.workspaceKey);
    if (!target) return false;
    await params.botsService.watchAutomationRun({
      target,
      ...(params.runId ? { runId: params.runId } : {}),
      taskId: params.taskId,
      workspacePath: params.workspacePath,
      ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
    });
    return true;
  }

  async function applyCronRunConfigToExistingTask(params) {
    let thoughtAppliedWithModel = false;
    let modeAppliedWithModel = false;
    if (params.modelSelection) {
      await params.zcodeTaskService.setAutomationSessionConfig({
        taskId: params.taskId,
        traceId: params.traceId,
        modelSelection: params.modelSelection,
        thoughtLevel: params.modelSelection.options?.reasoningLevel,
        mode: params.mode?.trim() || undefined,
      });
      thoughtAppliedWithModel = true;
      modeAppliedWithModel = true;
    }
    if (!modeAppliedWithModel && params.mode?.trim()) {
      await params.zcodeTaskService.setConfigOption({
        taskId: params.taskId,
        traceId: params.traceId,
        configId: "mode",
        value: params.mode.trim(),
      });
    }
    if (!thoughtAppliedWithModel && params.modelSelection?.options?.reasoningLevel) {
      await params.zcodeTaskService.setConfigOption({
        taskId: params.taskId,
        traceId: params.traceId,
        configId: "thought_level",
        value: params.modelSelection.options.reasoningLevel,
      });
    }
  }

  function disposeCronRunSubscription(key) {
    const subscription = cronRunSubscriptions.get(key);
    if (!subscription) return;
    cronRunSubscriptions.delete(key);
    try {
      subscription.dispose();
    } catch {
      /* ignore */
    }
  }

  function trackCronRunOutcome(params) {
    const key = `${params.taskId}\u0000${params.traceId}`;
    disposeCronRunSubscription(key);
    void recordCronRunOutcomeBestEffort({ ...params, outcome: "running" });
    let disposable = null;
    const event = params.zcodeTaskService.onDynamicTaskTerminalOutcome(params.taskId);
    const listener = (result) => {
      if (!result || result.inputId !== params.traceId) return;
      void settleCronRunTerminalOutcome({
        ...params,
        outcome: result.outcome,
        error: result.error,
      });
      try {
        void params.zcodeTaskService.setTaskUnread({
          taskId: params.taskId,
          workspacePath: params.workspacePath,
          ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
          unread: true,
        });
      } catch {
        /* ignore */
      }
      disposeCronRunSubscription(key);
    };
    try {
      disposable =
        typeof event === "function" ? event(listener) : typeof event?.subscribe === "function" ? event.subscribe(listener) : null;
    } catch (error) {
      logAutomationWarn("订阅 automation 终态失败", error);
    }
    const claimHeartbeat =
      params.trigger === "manual"
        ? startManualClaimHeartbeat({
            automationId: params.automationId,
            runId: params.runId,
            workspaceKey: params.workspaceKey,
            repo: params.repo,
          })
        : null;
    cronRunSubscriptions.set(key, {
      dispose() {
        try {
          claimHeartbeat?.dispose();
        } catch {
          /* ignore */
        }
        try {
          if (typeof disposable === "function") disposable();
          else if (disposable && typeof disposable.dispose === "function") disposable.dispose();
        } catch {
          /* ignore */
        }
      },
    });
  }

  async function dispatchCronRun(request) {
    if (request.workspaceIdentity && String(request.workspaceIdentity).startsWith("remote:")) {
      throw new Error("Automation 目标 Remote Host 当前不可用");
    }
    if (!services) throw new Error("Local Host services are not initialized.");
    const zcodeTaskService = taskSvc ?? services.getOptional(svcMod.IZCodeTaskService);
    if (!zcodeTaskService) throw new Error("ZCode task service is not initialized.");
    const modelSelectionService = modelSvc ?? services.getOptional(svcMod.IModelSelectionService);
    if (!modelSelectionService) throw new Error("目标 Host Model Selection service is not initialized.");
    const repo = await getAutomationRepo();
    const workspaceKey = resolveWorkspaceKey(request);
    const existingRun = await repo.getRun(request.runId);
    const resolvedSubmissionModelSelection = await resolveAutomationSubmissionModelSelection({
      selection: request.modelSelection,
      fixedSelection: existingRun?.modelSelection,
      modelSelectionService,
      readSelection: () => repo.getModelSelectionForDispatch(request.automationId, workspaceKey),
    });
    const submissionModelSelection = await repo.fixRunModelSelection(
      request.runId,
      resolvedSubmissionModelSelection,
    );
    const trigger = request.runId.includes(":manual:") ? "manual" : "schedule";
    const scheduledAt = parseCronRunScheduledAt(request.runId, request.automationId);
    let trackedKey = null;
    try {
      const task = request.targetTaskId
        ? { taskId: request.targetTaskId }
        : await zcodeTaskService.createTask({
            projectId: request.projectId,
            workspacePath: request.workspacePath,
            workspaceIdentity: request.workspaceIdentity,
            additionalDirectories: request.additionalDirectories,
            model: formatModelPickerValue(submissionModelSelection),
            mode: request.mode,
            thoughtLevel: submissionModelSelection.options?.reasoningLevel,
            automationId: request.automationId,
          });
      const promptTraceId = request.runId;
      if (request.targetTaskId) {
        await zcodeTaskService.resumeTask({
          taskId: task.taskId,
          workspacePath: request.workspacePath,
          workspaceIdentity: request.workspaceIdentity,
          additionalDirectories: request.additionalDirectories,
          model: formatModelPickerValue(submissionModelSelection),
          thoughtLevel: submissionModelSelection.options?.reasoningLevel,
          automationId: request.automationId,
        });
        await applyCronRunConfigToExistingTask({
          zcodeTaskService,
          taskId: task.taskId,
          traceId: promptTraceId,
          modelSelection: submissionModelSelection,
          mode: request.mode,
        });
      }
      const botsService = services.getOptional(svcMod.IBotsService);
      if (botsService) {
        try {
          await watchCronRunBotDeliveryLocal({
            automationId: request.automationId,
            runId: promptTraceId,
            workspaceKey,
            workspacePath: request.workspacePath,
            ...(request.workspaceIdentity ? { workspaceIdentity: request.workspaceIdentity } : {}),
            taskId: task.taskId,
            repo,
            botsService,
          });
        } catch (error) {
          logAutomationWarn(
            `automation Bot delivery subscription failed automation=${request.automationId}`,
            error,
          );
        }
      }
      trackedKey = `${task.taskId}\u0000${promptTraceId}`;
      trackCronRunOutcome({
        zcodeTaskService,
        taskId: task.taskId,
        traceId: promptTraceId,
        workspacePath: request.workspacePath,
        workspaceIdentity: request.workspaceIdentity,
        runId: request.runId,
        automationId: request.automationId,
        workspaceKey,
        scheduledAt,
        trigger,
        repo,
      });
      await zcodeTaskService.sendPrompt({
        taskId: task.taskId,
        traceId: promptTraceId,
        content: request.prompt,
        clientMode: "desktop-continuous",
        automationId: request.automationId,
      });
      return { taskId: task.taskId, sessionId: task.taskId };
    } catch (error) {
      if (trackedKey) disposeCronRunSubscription(trackedKey);
      void recordCronRunOutcomeBestEffort({
        runId: request.runId,
        automationId: request.automationId,
        workspaceKey,
        scheduledAt,
        trigger,
        outcome: "failed",
        error: error instanceof Error ? error.message : String(error),
        repo,
      });
      throw error;
    }
  }

  async function dispatchManualAutomationRun(params) {
    const repo = await getAutomationRepo();
    let result;
    try {
      result = await dispatchCronRun({
        automationId: params.automation.automationId,
        runId: params.run.runId,
        prompt: params.automation.prompt,
        targetTaskId: params.automation.targetTaskId,
        modelSelection: params.run.modelSelection ?? params.automation.modelSelection,
        mode: params.automation.mode,
        workspacePath: params.automation.workspacePath,
        workspaceIdentity: params.automation.workspaceIdentity,
        projectId: params.automation.projectId,
        hostId: params.automation.hostId,
        additionalDirectories: params.automation.additionalDirectories,
      });
    } catch (error) {
      logAutomationWarn(
        `manual automation dispatch failed automation=${params.automation.automationId} runId=${params.run.runId}`,
        error,
      );
      await settleManualDispatchFailureBestEffort({
        repo,
        automationId: params.automation.automationId,
        runId: params.run.runId,
        workspaceKey: params.automation.workspaceKey,
        scheduledAt: params.run.scheduledAt ?? null,
        trigger: "manual",
        dispatchError: error,
      });
      throw error;
    }
    try {
      await repo.markManualRunDispatched({
        runId: params.run.runId,
        sessionId: result.sessionId,
        dispatchedAt: Date.now(),
      });
    } catch (error) {
      logAutomationWarn(
        `回写 manual automation dispatched 状态失败 automation=${params.automation.automationId} runId=${params.run.runId}`,
        error,
      );
    }
  }

  async function getOffPeakTaskRepo() {
    if (offPeakTaskRepo) return offPeakTaskRepo;
    if (!nodeMod || typeof nodeMod.OffPeakTaskRepo !== "function") {
      throw new Error("OffPeakTaskRepo is unavailable in this runtime");
    }
    const repo = new nodeMod.OffPeakTaskRepo();
    offPeakTaskRepo = repo;
    try {
      if (typeof repo.ensureReady === "function") await repo.ensureReady();
    } catch (error) {
      if (offPeakTaskRepo === repo) offPeakTaskRepo = null;
      throw error;
    }
    return repo;
  }

  function schedulerNextRunAt(automation, now) {
    try {
      if (nodeMod && typeof nodeMod.computeAutomationNextRunAt === "function") {
        return nodeMod.computeAutomationNextRunAt(automation, now);
      }
    } catch (error) {
      logAutomationWarn("计算 automation 下次运行时间失败", error);
    }
    return null;
  }

  function schedulerIsOneShot(automation) {
    try {
      return nodeMod && typeof nodeMod.isOneShotAutomation === "function"
        ? nodeMod.isOneShotAutomation(automation)
        : false;
    } catch {
      return false;
    }
  }

  async function handleClaimedScheduledAutomation(automation, now, repo) {
    const scheduledAt = automation.nextRunAt ?? automation.retryAt ?? now;
    const runId = `${automation.automationId}:${scheduledAt}`;
    const workspaceKey = resolveWorkspaceKey({
      workspacePath: automation.workspacePath,
      workspaceIdentity: automation.workspaceIdentity,
    });
    const isRetry = typeof automation.dispatchAttempts === "number" && automation.dispatchAttempts > 0;
    const missed =
      !isRetry &&
      automation.nextRunAt !== null &&
      automation.nextRunAt !== undefined &&
      automation.nextRunAt <= now - SCHEDULER_MISFIRE_GRACE_MS;
    if (missed) {
      const finalize = schedulerIsOneShot(automation);
      const nextRunAt = finalize ? null : schedulerNextRunAt(automation, now);
      await repo.skipAndReschedule({
        automationId: automation.automationId,
        runId,
        workspaceKey,
        scheduledAt,
        reason: "computer_asleep_or_app_not_running",
        nextRunAt,
        finalize,
      });
      log(`scheduler skipped missed automation=${automation.automationId} finalize=${finalize}`);
      return;
    }
    await repo.upsertRunClaimed({
      runId,
      automationId: automation.automationId,
      workspaceKey,
      scheduledAt,
      trigger: "schedule",
    });
    let result;
    try {
      result = await dispatchCronRun({
        automationId: automation.automationId,
        runId,
        prompt: automation.prompt,
        targetTaskId: automation.targetTaskId,
        modelSelection: automation.modelSelection,
        mode: automation.mode,
        workspacePath: automation.workspacePath,
        workspaceIdentity: automation.workspaceIdentity,
        projectId: automation.projectId,
        hostId: automation.hostId,
        additionalDirectories: automation.additionalDirectories,
      });
    } catch (error) {
      const failedAt = Date.now();
      const message = error instanceof Error ? error.message : String(error);
      try {
        await repo.markRunDispatch({
          runId,
          dispatchStatus: "failed_to_dispatch",
          error: message,
        });
      } catch (markError) {
        logAutomationWarn(`记录 automation 派发失败状态失败 automation=${automation.automationId}`, markError);
      }
      let current = null;
      try {
        current = await repo.get(automation.automationId);
      } catch {
        current = null;
      }
      const nextRunAt = current ? schedulerNextRunAt(current, failedAt) : null;
      try {
        await repo.markDispatchFailed(automation.automationId, {
          failedAt,
          error: message,
          kind: "transient",
          nextRunAt,
        });
      } catch (markError) {
        logAutomationWarn(`回写 automation 派发失败状态失败 automation=${automation.automationId}`, markError);
      }
      logAutomationWarn(
        `scheduler automation dispatch failed automation=${automation.automationId} runId=${runId}`,
        error,
      );
      return;
    }
    const dispatchedAt = Date.now();
    await repo.markRunDispatch({
      runId,
      dispatchStatus: "dispatched",
      sessionId: result?.sessionId ?? result?.taskId ?? null,
    });
    const current = await repo.get(automation.automationId);
    const nextRunAt = current ? schedulerNextRunAt(current, dispatchedAt) : null;
    await repo.markDispatched(automation.automationId, { dispatchedAt, nextRunAt });
  }

  function isOffPeakTerminalStatus(status) {
    return status === "completed" || status === "failed" || status === "cancelled";
  }

  function isOffPeakPermanentError(error) {
    if (!error) return false;
    if (
      nodeMod &&
      typeof nodeMod.OffPeakPermanentDispatchError === "function" &&
      error instanceof nodeMod.OffPeakPermanentDispatchError
    ) {
      return true;
    }
    const name = typeof error.name === "string" ? error.name : "";
    return name === "OffPeakPermanentDispatchError" || name === "OffPeakBoundSessionDeletedError";
  }

  function resolveOffPeakDispatchKind(request) {
    if (typeof request.conversationId === "string" && request.conversationId.trim()) return "resume";
    if (typeof request.sessionId === "string" && request.sessionId.trim()) return "bound-first-run";
    return "init";
  }

  function disposeOffPeakRunSubscription(key) {
    const subscription = offPeakRunSubscriptions.get(key);
    if (!subscription) return;
    offPeakRunSubscriptions.delete(key);
    try {
      subscription.dispose();
    } catch {
      /* ignore */
    }
  }

  async function resolveOffPeakFilesChanged(params) {
    try {
      if (!params.zcodeTaskService || typeof params.zcodeTaskService.getTaskSnapshot !== "function") {
        return undefined;
      }
      const snapshot = await params.zcodeTaskService.getTaskSnapshot({
        taskId: params.taskId,
        workspacePath: params.workspacePath,
        ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
      });
      const fileChanges = snapshot?.fileChanges;
      if (!fileChanges) return undefined;
      if (nodeMod && typeof nodeMod.buildTaskChangeSummary === "function") {
        const summary = nodeMod.buildTaskChangeSummary(fileChanges);
        return summary?.fileCount ?? 0;
      }
      return undefined;
    } catch (error) {
      logAutomationWarn("off-peak files_changed 汇总失败", error);
      return undefined;
    }
  }

  async function finalizeOffPeakRun(params) {
    const repo = await getOffPeakTaskRepo();
    const status =
      params.outcome === "succeeded"
        ? "completed"
        : params.outcome === "stopped"
          ? "cancelled"
          : "failed";
    const filesChanged = await resolveOffPeakFilesChanged(params);
    const updated = await repo.markTerminal(params.offPeakTaskId, {
      status,
      endedAt: Date.now(),
      ...(params.error ? { failureReason: params.error } : {}),
      ...(filesChanged !== undefined ? { filesChanged } : {}),
    });
    if (!updated) {
      log(`off-peak terminal writeback dropped task=${params.offPeakTaskId}`);
      return;
    }
    try {
      if (params.zcodeTaskService && typeof params.zcodeTaskService.setTaskUnread === "function") {
        void params.zcodeTaskService.setTaskUnread({
          taskId: params.taskId,
          workspacePath: params.workspacePath,
          ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
          unread: true,
        });
      }
    } catch {
      /* ignore */
    }
  }

  function trackOffPeakRunOutcome(params) {
    const key = `${params.taskId}\u0000${params.traceId}`;
    disposeOffPeakRunSubscription(key);
    const target = {
      workspacePath: params.workspacePath,
      ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
    };
    if (
      !params.service?.residentExecutions ||
      typeof params.zcodeAgentService?.controlOffPeakExecutionV4 !== "function" ||
      typeof params.zcodeAgentService?.onDynamicOffPeakLifecycle !== "function"
    ) {
      throw new Error("off-peak runtime is not available");
    }
    const lifecycleEvent = params.zcodeAgentService.onDynamicOffPeakLifecycle(target);
    const listen =
      typeof lifecycleEvent === "function"
        ? lifecycleEvent
        : lifecycleEvent && typeof lifecycleEvent.subscribe === "function"
          ? lifecycleEvent.subscribe.bind(lifecycleEvent)
          : null;
    if (!listen) throw new Error("off-peak lifecycle subscription unavailable");
    const registration = params.service.residentExecutions.register({
      offPeakTaskId: params.offPeakTaskId,
      executionId: params.traceId,
      sessionId: params.taskId,
      ticketId: params.ticketId,
      control: (control) =>
        params.zcodeAgentService.controlOffPeakExecutionV4({ ...target, control }),
      complete: (outcome) => finalizeOffPeakRun({ ...params, outcome }),
      disposed: () => disposeOffPeakRunSubscription(key),
    });
    let disposable;
    try {
      disposable = listen((notification) => {
        if (
          !notification ||
          notification.executionId !== params.traceId ||
          notification.sessionId !== params.taskId
        ) {
          return;
        }
        void params.service.residentExecutions.handle(notification).catch((error) => {
          logAutomationWarn("off-peak 生命周期处理失败", error);
        });
      });
    } catch (error) {
      try {
        registration.dispose();
      } catch {
        /* ignore */
      }
      throw error;
    }
    offPeakRunSubscriptions.set(key, {
      dispose() {
        try {
          if (typeof disposable === "function") disposable();
          else if (disposable && typeof disposable.dispose === "function") disposable.dispose();
        } catch {
          /* ignore */
        }
        try {
          registration.dispose();
        } catch {
          /* ignore */
        }
      },
    });
    return registration;
  }

  async function dispatchOffPeakRun(request) {
    const zcodeTaskService = services?.getOptional(svcMod.IZCodeTaskService);
    const zcodeAgentService = rawAgent ?? services?.getOptional(svcMod.IZCodeAgentService);
    if (!zcodeTaskService || !zcodeAgentService) {
      throw new Error("ZCode task service is not initialized.");
    }
    const offSvc = services?.getOptional(svcMod.IOffPeakTaskService);
    const buildRequestAuth =
      nodeMod && typeof nodeMod.getOffPeakRequestAuthBuilder === "function"
        ? nodeMod.getOffPeakRequestAuthBuilder(services)
        : undefined;
    if (
      !offSvc ||
      !buildRequestAuth ||
      !offSvc.residentExecutions ||
      typeof offSvc.validateDispatchModelSelection !== "function"
    ) {
      throw new Error("off-peak runtime is not available");
    }
    const repo = await getOffPeakTaskRepo();
    if (!request.serverTicketId) {
      throw new Error("off-peak dispatch without server ticket");
    }
    const currentTask = await repo.get(request.offPeakTaskId);
    if (!currentTask || isOffPeakTerminalStatus(currentTask.status)) {
      await offSvc.residentExecutions.discardTicket(request.serverTicketId);
      const sessionId = currentTask?.conversationId ?? request.conversationId ?? request.sessionId;
      return { conversationId: sessionId, sessionId, lifecycleManaged: true };
    }
    if (offSvc.residentExecutions.has(request.offPeakTaskId)) {
      const stillNeedsTicket = offSvc.residentExecutions.retakeGuard(request.offPeakTaskId);
      const auth = offSvc.residentExecutions.isUserOwned(request.offPeakTaskId)
        ? {}
        : await buildRequestAuth(request.serverTicketId);
      await repo.markRunning(request.offPeakTaskId, { startedAt: Date.now() });
      try {
        const resident = await offSvc.residentExecutions.deliverTicket(
          request.offPeakTaskId,
          request.serverTicketId,
          auth,
        );
        if (resident) {
          return {
            conversationId: resident.sessionId,
            sessionId: resident.sessionId,
            lifecycleManaged: true,
          };
        }
        await offSvc.residentExecutions.discardTicket(request.serverTicketId);
        const sessionId = currentTask.conversationId ?? request.conversationId ?? request.sessionId;
        return { conversationId: sessionId, sessionId, lifecycleManaged: true };
      } catch (error) {
        if (stillNeedsTicket()) {
          try {
            await repo.requeueForContinuation(request.offPeakTaskId);
          } catch {
            /* ignore */
          }
        }
        throw error;
      }
    }
    const idleSelection = request.modelSelection;
    if (!(await offSvc.validateDispatchModelSelection(idleSelection))) {
      if (nodeMod && typeof nodeMod.OffPeakPermanentDispatchError === "function") {
        throw new nodeMod.OffPeakPermanentDispatchError("idlePlan");
      }
      const error = new Error("idlePlan");
      error.name = "OffPeakPermanentDispatchError";
      throw error;
    }
    const requestAuth = await buildRequestAuth(request.serverTicketId);
    const dispatchKind = resolveOffPeakDispatchKind(request);
    const offPeakRunType = dispatchKind === "resume" ? "resume" : "init";
    let trackedKey = null;
    try {
      let taskId;
      let traceId;
      let promptContent = request.prompt;
      if (dispatchKind === "bound-first-run") {
        taskId = request.sessionId;
        traceId = `${request.offPeakTaskId}:bound:${randomUUID()}`;
        const workspaceScope = {
          workspacePath: request.workspacePath,
          workspaceIdentity: request.workspaceIdentity,
          additionalDirectories: request.additionalDirectories,
        };
        const [deletedIds, activeIds] = await Promise.all([
          zcodeTaskService.listDeletedTaskIds(workspaceScope),
          zcodeTaskService.listActiveTaskIds(workspaceScope),
        ]);
        if (Array.isArray(deletedIds) && deletedIds.includes(taskId)) {
          const error = new Error(`off-peak bound session was deleted: ${taskId}`);
          error.name = "OffPeakBoundSessionDeletedError";
          throw error;
        }
        if (Array.isArray(activeIds) && activeIds.includes(taskId)) {
          throw new Error(`off-peak bound session is busy: ${taskId}`);
        }
        await zcodeTaskService.resumeTask({
          ...workspaceScope,
          taskId,
          offPeakTaskId: request.offPeakTaskId,
        });
        await zcodeTaskService.setConfigOption({
          taskId,
          traceId,
          configId: "mode",
          value: request.permissionMode,
        });
      } else if (dispatchKind === "resume") {
        taskId = request.conversationId;
        traceId = `${request.offPeakTaskId}:resume:${randomUUID()}`;
        promptContent = OFF_PEAK_RESUME_PROMPT;
        await zcodeTaskService.resumeTask({
          taskId,
          workspacePath: request.workspacePath,
          workspaceIdentity: request.workspaceIdentity,
          additionalDirectories: request.additionalDirectories,
          offPeakTaskId: request.offPeakTaskId,
        });
        await zcodeTaskService.setConfigOption({
          taskId,
          traceId,
          configId: "mode",
          value: request.permissionMode,
        });
      } else {
        const task = await zcodeTaskService.createTask({
          projectId: request.projectId,
          workspacePath: request.workspacePath,
          workspaceIdentity: request.workspaceIdentity,
          additionalDirectories: request.additionalDirectories,
          mode: request.permissionMode,
          deferPersistenceUntilFirstPrompt: true,
          offPeakTaskId: request.offPeakTaskId,
        });
        taskId = task.taskId;
        traceId = task.traceId;
      }
      const beforeAdmission = await repo.get(request.offPeakTaskId);
      if (!beforeAdmission || isOffPeakTerminalStatus(beforeAdmission.status)) {
        await offSvc.residentExecutions.discardTicket(request.serverTicketId);
        return { conversationId: taskId, sessionId: taskId, lifecycleManaged: true };
      }
      trackedKey = `${taskId}\u0000${traceId}`;
      const lifecycle = trackOffPeakRunOutcome({
        zcodeTaskService,
        zcodeAgentService,
        service: offSvc,
        ticketId: request.serverTicketId,
        offPeakTaskId: request.offPeakTaskId,
        taskId,
        traceId,
        workspacePath: request.workspacePath,
        ...(request.workspaceIdentity ? { workspaceIdentity: request.workspaceIdentity } : {}),
      });
      await zcodeTaskService.sendPrompt({
        taskId,
        traceId,
        content: promptContent,
        clientMode: "desktop-continuous",
        toolDenylist: ["CronCreate", "OffPeakCreate"],
        modelSelection: idleSelection,
        modelExecution: {
          memoryExtraction: "skip",
          selectionScope: "execution",
          offPeak: {
            executionId: traceId,
            ticketId: request.serverTicketId,
            providerErrorCode: "3102",
          },
          requestAuth,
          subagents: {
            foregroundModel: "submission",
            background: "allow",
          },
        },
        offPeakTaskId: request.offPeakTaskId,
        offPeakRunType,
      });
      await repo.markRunning(request.offPeakTaskId, {
        startedAt: Date.now(),
        conversationId: taskId,
        sessionId: taskId,
      });
      if (lifecycle && typeof lifecycle.admitted === "function") lifecycle.admitted();
      return { conversationId: taskId, sessionId: taskId, lifecycleManaged: true };
    } catch (error) {
      if (trackedKey) disposeOffPeakRunSubscription(trackedKey);
      throw error;
    }
  }

  async function settleOffPeakDispatchResult(result) {
    const repo = await getOffPeakTaskRepo();
    const now = Date.now();
    if (result.ok) {
      offPeakRetryAt.delete(result.offPeakTaskId);
      offPeakRetryAttempts.delete(result.offPeakTaskId);
      if (result.lifecycleManaged) return;
      if (typeof repo.markRunning === "function") {
        const updated = await repo.markRunning(result.offPeakTaskId, {
          startedAt: now,
          ...(result.conversationId ? { conversationId: result.conversationId } : {}),
          ...(result.sessionId ? { sessionId: result.sessionId } : {}),
        });
        if (!updated) {
          await repo.releaseClaim(result.offPeakTaskId, { now });
          log(`off-peak dispatch result dropped task=${result.offPeakTaskId}`);
        }
      }
      return;
    }
    const error = result.error ?? "dispatch failed";
    if (result.failureKind === "permanent") {
      offPeakRetryAt.delete(result.offPeakTaskId);
      offPeakRetryAttempts.delete(result.offPeakTaskId);
      if (typeof repo.markTerminal === "function") {
        const failed = await repo.markTerminal(result.offPeakTaskId, {
          status: "failed",
          endedAt: now,
          failureReason: error,
          dispatchError: error,
        });
        if (!failed) await repo.releaseClaim(result.offPeakTaskId, { now });
      }
      return;
    }
    const attempts = (offPeakRetryAttempts.get(result.offPeakTaskId) ?? 0) + 1;
    offPeakRetryAttempts.set(result.offPeakTaskId, attempts);
    const backoff = Math.min(
      OFF_PEAK_DISPATCH_RETRY_BASE_MS * 2 ** Math.max(0, attempts - 1),
      OFF_PEAK_DISPATCH_RETRY_CAP_MS,
    );
    offPeakRetryAt.set(result.offPeakTaskId, now + backoff);
    await repo.releaseClaim(result.offPeakTaskId, { error, now });
    log(`off-peak dispatch failed task=${result.offPeakTaskId} attempts=${attempts} retryIn=${backoff}ms: ${error}`);
  }

  async function handleOffPeakClaimed(task, now) {
    const repo = await getOffPeakTaskRepo();
    const retryAt = offPeakRetryAt.get(task.offPeakTaskId) ?? 0;
    if (retryAt > now) {
      await repo.releaseClaim(task.offPeakTaskId, { now });
      return;
    }
    if (!task.modelSelection) {
      await repo.releaseClaim(task.offPeakTaskId, { now });
      log(`off-peak task claimed without model selection task=${task.offPeakTaskId}`);
      return;
    }
    offPeakInFlight.add(task.offPeakTaskId);
    try {
      const result = await dispatchOffPeakRun({
        offPeakTaskId: task.offPeakTaskId,
        prompt: task.prompt,
        permissionMode: task.permissionMode,
        modelSelection: task.modelSelection,
        ...(task.conversationId ? { conversationId: task.conversationId } : {}),
        ...(task.sessionId ? { sessionId: task.sessionId } : {}),
        ...(task.serverTicketId ? { serverTicketId: task.serverTicketId } : {}),
        workspacePath: task.workspacePath,
        projectId: task.projectId,
        hostId: task.hostId,
        additionalDirectories: task.additionalDirectories,
        ...(task.workspaceIdentity ? { workspaceIdentity: task.workspaceIdentity } : {}),
      });
      await settleOffPeakDispatchResult({
        offPeakTaskId: task.offPeakTaskId,
        ok: true,
        ...(result ?? {}),
      });
    } catch (error) {
      await settleOffPeakDispatchResult({
        offPeakTaskId: task.offPeakTaskId,
        ok: false,
        error: error instanceof Error ? error.message : String(error),
        failureKind: isOffPeakPermanentError(error) ? "permanent" : "transient",
      });
    } finally {
      offPeakInFlight.delete(task.offPeakTaskId);
    }
  }

  async function tickOffPeakScheduler(now) {
    if (!nodeMod || typeof nodeMod.OffPeakTaskRepo !== "function") return;
    const repo = await getOffPeakTaskRepo();
    if (!schedulerRecoveredOffPeak) {
      schedulerRecoveredOffPeak = true;
      if (typeof repo.recoverInterrupted === "function") {
        try {
          const recovered = await repo.recoverInterrupted(now);
          if (recovered > 0) log(`off-peak recovered ${recovered} interrupted task(s)`);
        } catch (error) {
          logAutomationWarn("off-peak recoverInterrupted failed", error);
        }
      }
    }
    if (typeof repo.claimDue !== "function") return;
    const claimed = await repo.claimDue(now);
    for (const task of Array.isArray(claimed) ? claimed : []) {
      if (closed || schedulerDisposed) {
        try {
          await repo.releaseClaim(task.offPeakTaskId, { now });
        } catch {
          /* ignore */
        }
        continue;
      }
      try {
        await handleOffPeakClaimed(task, now);
      } catch (error) {
        logAutomationWarn(`处理到期 off-peak 任务失败 task=${task.offPeakTaskId}`, error);
        try {
          await repo.releaseClaim(task.offPeakTaskId, {
            error: error instanceof Error ? error.message : String(error),
            now,
          });
        } catch {
          /* ignore */
        }
      }
    }
  }

  async function tickScheduler() {
    if (closed || schedulerDisposed || !services) return;
    const now = Date.now();
    let repo = null;
    try {
      repo = await getAutomationRepo();
    } catch (error) {
      logAutomationWarn("scheduler automation repo unavailable", error);
      repo = null;
    }
    if (repo) {
      try {
        const claimed = await repo.claimDue(now);
        for (const automation of Array.isArray(claimed) ? claimed : []) {
          if (closed || schedulerDisposed) break;
          try {
            await handleClaimedScheduledAutomation(automation, now, repo);
          } catch (error) {
            logAutomationWarn(
              `处理到期 automation 失败 automation=${automation.automationId}`,
              error,
            );
          }
        }
      } catch (error) {
        logAutomationWarn("scheduler automation claim failed", error);
      }
      try {
        if (typeof repo.claimManualRuns === "function") {
          const manualRuns = await repo.claimManualRuns(now);
          for (const claimed of Array.isArray(manualRuns) ? manualRuns : []) {
            if (closed || schedulerDisposed) break;
            try {
              await dispatchManualAutomationRun(claimed);
            } catch (error) {
              logAutomationWarn(
                `scheduler manual dispatch failed automation=${claimed?.automation?.automationId ?? "unknown"}`,
                error,
              );
            }
          }
        }
      } catch (error) {
        logAutomationWarn("scheduler manual claim failed", error);
      }
    }
    try {
      await tickOffPeakScheduler(now);
    } catch (error) {
      logAutomationWarn("scheduler off-peak tick failed", error);
    }
  }

  function schedulerOptInEnabled() {
    return (
      process.env.ZCODE_RUNE_ENABLE_SCHEDULER === "1" &&
      process.env.ZCODE_RUNE_DISABLE_SCHEDULER !== "1"
    );
  }

  function scheduleSchedulerTick() {
    if (!schedulerOptInEnabled()) return null;
    if (closed || schedulerDisposed || schedulerTickInFlight) return schedulerTickInFlight;
    let promise;
    promise = tickScheduler()
      .catch((error) => {
        logAutomationWarn("scheduler tick failed", error);
      })
      .finally(() => {
        if (schedulerTickInFlight === promise) schedulerTickInFlight = null;
      });
    schedulerTickInFlight = promise;
    return promise;
  }

  function stopBackgroundScheduler() {
    schedulerDisposed = true;
    if (schedulerTimer) {
      clearInterval(schedulerTimer);
      schedulerTimer = null;
    }
    if (
      schedulerStdinStopListener &&
      process.stdin &&
      typeof process.stdin.off === "function"
    ) {
      process.stdin.off("end", schedulerStdinStopListener);
      process.stdin.off("close", schedulerStdinStopListener);
    }
    schedulerStdinStopListener = null;
  }

  function startBackgroundScheduler() {
    // 定时/闲时后台调度器默认关闭（opt-in）：与官方 ZCode Desktop 共用数据目录时，
    // 只有显式设置 ZCODE_RUNE_ENABLE_SCHEDULER=1 才会自动触发到期 automation 或恢复 off-peak；
    // ZCODE_RUNE_DISABLE_SCHEDULER=1 始终优先强制关闭。
    if (process.env.ZCODE_RUNE_DISABLE_SCHEDULER === "1") {
      log("info: 后台调度器已关闭（ZCODE_RUNE_DISABLE_SCHEDULER=1；设置 ZCODE_RUNE_ENABLE_SCHEDULER=1 可启用）");
      return;
    }
    if (process.env.ZCODE_RUNE_ENABLE_SCHEDULER !== "1") {
      log("info: 后台调度器默认关闭，未启用；如需自动运行到期 automation 或恢复 off-peak 任务，请设置 ZCODE_RUNE_ENABLE_SCHEDULER=1 后重启（ZCODE_RUNE_DISABLE_SCHEDULER=1 可强制关闭）");
      return;
    }
    if (schedulerTimer) return;
    log("info: 后台调度器已启用（每 20 秒轮询）");
    schedulerDisposed = false;
    schedulerTimer = setInterval(() => {
      void scheduleSchedulerTick();
    }, SCHEDULER_POLL_INTERVAL_MS);
    if (typeof schedulerTimer.unref === "function") schedulerTimer.unref();
    if (
      !schedulerStdinStopListener &&
      process.stdin &&
      typeof process.stdin.on === "function"
    ) {
      schedulerStdinStopListener = () => stopBackgroundScheduler();
      process.stdin.on("end", schedulerStdinStopListener);
      process.stdin.on("close", schedulerStdinStopListener);
    }
    void scheduleSchedulerTick();
  }

  async function init() {
    if (initPromise) return initPromise;
    initPromise = (async () => {
      startedAt = nowMs();
      redirect();
      if (options.homeDir && !process.env.HOME) process.env.HOME = options.homeDir;
      let bootstrappedDataDir;
      if (requestedDataDir) {
        if (!process.env.ZCODE_DATA_BASE_DIR) process.env.ZCODE_DATA_BASE_DIR = requestedDataDir;
      } else if (!process.env.ZCODE_DATA_BASE_DIR || !process.env.ZCODE_DATA_BASE_DIR.trim()) {
        // setting.json 中已提交的数据目录只在未显式指定 dataBaseDir/env 时生效，
        // 且必须在加载 @zcode/services 前应用（paths.ts 在模块加载时缓存 env 值）。
        bootstrappedDataDir = await readSafeConfiguredDataBaseDir();
        if (bootstrappedDataDir) process.env.ZCODE_DATA_BASE_DIR = bootstrappedDataDir;
      }
      const loaded = await loadZcodeModules(zcodeRoot);
      nodeMod = loaded.nodeMod;
      svcMod = loaded.svcMod;
      credMod = loaded.credMod;
      v4Mod = loaded.v4;
      if (requestedDataDir) nodeMod.setDataBaseDir(requestedDataDir);
      else if (bootstrappedDataDir) nodeMod.setDataBaseDir(bootstrappedDataDir);
      const env = process.env;
      const credentialsFilePath = nodeMod.getCredentialsFilePath();
      const appConfigDir = nodeMod.getAppConfigDir();
      await mkdir(appConfigDir, { recursive: true, mode: 0o700 });
      await mkdir(dirname(credentialsFilePath), { recursive: true, mode: 0o700 });
      const useSystemCipher =
        env.ZCODE_RUNE_SERVER_CIPHER !== "1" &&
        !env.ZCODE_CREDENTIALS_FILE &&
        typeof env.DBUS_SESSION_BUS_ADDRESS === "string" &&
        env.DBUS_SESSION_BUS_ADDRESS.trim().length > 0 &&
        canLoadNapiKeyring(zcodeRoot);
      let cipherReady = null;
      if (useSystemCipher) {
        try {
          if (
            typeof credMod.enablePrivateFileKeyFallback !== "function" ||
            typeof credMod.createSystemCredentialCipher !== "function"
          ) {
            throw new Error("system credential cipher API unavailable");
          }
          credMod.enablePrivateFileKeyFallback({
            onFallback: (diagnostic) => {
              log(
                `credential: system keyring unavailable, using private file key fallback (stage=${diagnostic?.stage ?? "unknown"})`,
              );
            },
            onReset: (event) => {
              log(`credential: store reset (${event?.status ?? "unknown"})`);
            },
          });
          const systemCipher = credMod.createSystemCredentialCipher({
            filePath: credentialsFilePath,
            env,
          });
          if (systemCipher && typeof systemCipher.initialize === "function") {
            await systemCipher.initialize();
          }
          cipherReady = systemCipher;
        } catch (error) {
          log(
            `WARNING: OS keyring unavailable and ZCODE_RUNE_SERVER_CIPHER is unset; falling back to LOCAL FILE cipher (本地文件加密 credential-secret) — credentials are protected only by local files, not the system keyring: ${error && error.message ? error.message : String(error)}`,
          );
          cipherReady = null;
        }
      }
      if (!cipherReady) {
        const preparedCredentialsPath = await prepareCredentialSecret(nodeMod);
        try {
          cipherReady = await credMod.createServerCredentialCipher({
            filePath: preparedCredentialsPath,
            env,
          });
        } catch (error) {
          throw new BridgeError(
            "zcode.runtime_unavailable",
            `Failed to create server credential cipher: ${error && error.message ? error.message : String(error)}`,
            { cause: error && error.message ? error.message : String(error) },
          );
        }
      }
      cipher = cipherReady;
      await nodeMod.migrateApplicationStorage(await nodeMod.createSettingService().get());
      await ensureBrowserExtBackend();
      const browserControlExecutor = {
        async list() {
          const backend = browserExtBackend ?? (await ensureBrowserExtBackend());
          if (!backend || typeof backend.descriptors !== "function") return [];
          try {
            const list = backend.descriptors();
            return Array.isArray(list) ? list : [];
          } catch (error) {
            log(
              `browserControlExecutor.list failed: ${error && error.message ? error.message : String(error)}`,
            );
            return [];
          }
        },
        async execute(input) {
          const backend = browserExtBackend ?? (await ensureBrowserExtBackend());
          if (!backend || typeof backend.execute !== "function") {
            return {
              ok: false,
              error: { code: "backend_unavailable", message: "browser control not available", elapsedMs: 0 },
            };
          }
          let descriptors = [];
          try {
            const list = backend.descriptors();
            if (Array.isArray(list)) descriptors = list;
          } catch {
            descriptors = [];
          }
          const requestedId =
            typeof input?.browserId === "string" && input.browserId ? input.browserId : undefined;
          const descriptor = requestedId
            ? descriptors.find((item) => item && item.id === requestedId)
            : descriptors[0];
          const browserId =
            requestedId ?? (descriptor && typeof descriptor.id === "string" ? descriptor.id : "");
          const browserGeneration =
            typeof input?.browserGeneration === "number"
              ? input.browserGeneration
              : descriptor && typeof descriptor.generation === "number"
                ? descriptor.generation
                : 0;
          const workspaceIdentity =
            typeof input?.workspaceIdentity === "string" ? input.workspaceIdentity.trim() : "";
          const workspaceKey =
            workspaceIdentity ||
            (typeof input?.workspaceKey === "string" && input.workspaceKey) ||
            (typeof input?.workspacePath === "string" && input.workspacePath) ||
            String(input?.sessionId ?? "");
          try {
            const result = await backend.execute(
              {
                requestId:
                  typeof input?.requestId === "string" && input.requestId
                    ? input.requestId
                    : `bridge-${randomUUID()}`,
                browserId,
                browserGeneration,
                sessionId: typeof input?.sessionId === "string" ? input.sessionId : "",
                ...(typeof input?.turnId === "string" && input.turnId ? { turnId: input.turnId } : {}),
                workspaceKey,
                ...(typeof input?.remoteSessionId === "string" && input.remoteSessionId
                  ? { remoteSessionId: input.remoteSessionId }
                  : {}),
              },
              input?.command,
            );
            if (!result || typeof result !== "object") {
              return { ok: false, error: { code: "backend_error", message: "Invalid browser result" } };
            }
            return result;
          } catch (error) {
            return {
              ok: false,
              error: {
                code: "backend_error",
                message: error && error.message ? error.message : String(error),
              },
            };
          }
        },
      };
      services = nodeMod.createLocalServices({
        credentialCipherProvider: cipher,
        zcodeBuiltinProviderConfigFilePath: providerConfigPath,
        zcodeAgentCommandResolver: makeAgentResolver(),
        browserControlExecutor,
        onAutomationManualRunRequested: dispatchManualAutomationRun,
        onOffPeakSchedulerWakeRequested: () => {
          void scheduleSchedulerTick();
        },
      });
      services.register(
        svcMod.IDeviceSyncStateService,
        nodeMod.createDeviceSyncStateService({
          filePath: join(nodeMod.getAppConfigDir(), "data-sync-state.json"),
        }),
      );
      services.register(svcMod.IProviderProvisioningStatusService, {
        async getStatus() {
          return { lane: "none" };
        },
        async retry() {
          return { lane: "none" };
        },
      });
      projectSvc = services.get(svcMod.IProjectService);
      taskSvc = services.get(svcMod.IZCodeTaskService);
      modelSvc = services.get(svcMod.IModelSelectionService);
      fileSvc = services.get(svcMod.IFileService);
      gitSvc = services.get(svcMod.IGitService);
      broadcastSvc = services.get(svcMod.IBroadcastService);
      const getOptionalService = (descriptor) => {
        if (!descriptor) return null;
        try {
          if (typeof services.getOptional === "function") {
            return services.getOptional(descriptor) ?? null;
          }
          return services.get(descriptor) ?? null;
        } catch {
          return null;
        }
      };
      terminalSvc = getOptionalService(svcMod.ITerminalService);
      oauthSvc = getOptionalService(svcMod.IOAuthService);
      settingSvc = getOptionalService(svcMod.ISettingService);
      sessionSvc = getOptionalService(svcMod.IZCodeSessionService);
      commandsSvc = getOptionalService(svcMod.ICommandsService);
      providerSettingsSvc = getOptionalService(svcMod.IProviderSettingsService);
      usageStatsSvc = getOptionalService(svcMod.IUsageStatsService);
      codingPlanSubscriptionSvc = getOptionalService(svcMod.ICodingPlanSubscriptionService);
      serviceAccessor = {
        settingService: settingSvc,
        oauthService: oauthSvc,
        modelSelectionService: modelSvc,
        providerSettingsService: providerSettingsSvc,
        usageStatsService: usageStatsSvc,
        codingPlanSubscriptionService: codingPlanSubscriptionSvc,
      };
      if (settingSvc && typeof settingSvc.onDidUpdate === "function") {
        try {
          settingUpdateSubscription = settingSvc.onDidUpdate((event) => {
            if (closed) return;
            const keys = Array.isArray(event?.keys) ? event.keys.map((key) => String(key)) : [];
            void (async () => {
              try {
                const settings = await settingSvc.get();
                if (closed) return;
                emit("settings.changed", { keys, settings });
              } catch (error) {
                log(
                  `settings.changed read failed: ${error && error.message ? error.message : String(error)}`,
                );
              }
            })();
          });
        } catch (error) {
          log(`failed to subscribe setting updates: ${error && error.message ? error.message : String(error)}`);
        }
      }
      if (oauthSvc && typeof oauthSvc.onDidChangeSession === "function") {
        try {
          oauthSessionSubscription = oauthSvc.onDidChangeSession(() => {
            if (closed) return;
            // Note: do not stop polling here. pollPendingOAuth fires "signed-in"
            // synchronously before returning its result; resetting the polling
            // generation would drop the login sync/models.changed completion.
            void emitAuthChanged();
          });
        } catch (error) {
          log(`failed to subscribe auth session changes: ${error && error.message}`);
        }
      }
      if (modelSvc && typeof modelSvc.onDidChange === "function") {
        try {
          modelChangeSubscription = modelSvc.onDidChange(() => {
            scheduleModelsChanged();
          });
        } catch (error) {
          log(`failed to subscribe model selection changes: ${error && error.message}`);
        }
      }
      rawAgent = services.get(svcMod.IZCodeAgentService);
      scope = svcMod.createZCodeAgentConnectionScope(rawAgent, {
        connectionId: `rune-bridge-${randomUUID()}`,
        clientMode: "desktop-continuous",
        role: "trusted-host-relay",
      });
      agent = scope.service;
      assembler = new v4Mod.TopicWireFrameAssembler(v4Mod.conversationTopicFrameSchema);
      try {
        broadcastSubscription = broadcastSvc.onMessage((message) => {
          if (closed || !message || message.channel !== "state:projects") return;
          emit("projects.changed", {
            reason: "updated",
            projectId: null,
            at: nowMs(),
          });
        });
      } catch (error) {
        log(`failed to subscribe broadcast service: ${error && error.message}`);
      }
      try {
        const tree = await projectSvc.readTree({
          includeDeleted: false,
          includeDeletedTasks: false,
          includeTasks: true,
        });
        for (const project of tree.projects ?? []) {
          for (const root of project.roots ?? []) {
            if (typeof root?.rootPath === "string") ensureTaskWatcher(root.rootPath);
          }
        }
        for (const task of tree.tasks ?? []) {
          cacheTaskMeta(task);
          ensureTaskWatcher(task.workspacePath, task.workspaceIdentity);
        }
      } catch (error) {
        log(`initial workspace watcher setup failed: ${error && error.message}`);
      }
      const zcodeVersion = readZcodeVersion(zcodeRoot);
      const zcodeCommit = readZcodeCommit(zcodeRoot);
      info = {
        protocolVersion: 1,
        bridgeVersion: options.bridgeVersion || BRIDGE_VERSION,
        mode: "live",
        zcodeVersion,
        ...(zcodeCommit ? { zcodeCommit } : {}),
        pid: process.pid,
        startedAt,
        capabilities: {
          streaming: true,
          permissions: true,
          files: true,
          git: true,
          demo: false,
          terminal: true,
          "git.write": true,
          workflow: true,
          browserExt: true,
          auth: true,
          attachments: true,
        },
      };
      // Single-flight background account/provider sync; never blocks bridge.ready.
      startAccountProvidersStartupSync();
      startBackgroundScheduler();
      return info;
    })();
    try {
      return await initPromise;
    } catch (error) {
      initPromise = null;
      if (error instanceof BridgeError) throw error;
      throw new BridgeError(
        "zcode.runtime_unavailable",
        `Failed to initialize ZCode live backend: ${error && error.message ? error.message : String(error)}`,
        { cause: error && error.message ? error.message : String(error) },
      );
    }
  }

  function getInfo() {
    if (info) return info;
    const zcodeVersion = readZcodeVersion(zcodeRoot);
    const zcodeCommit = readZcodeCommit(zcodeRoot);
    return {
      protocolVersion: 1,
      bridgeVersion: options.bridgeVersion || BRIDGE_VERSION,
      mode: "live",
      zcodeVersion,
      ...(zcodeCommit ? { zcodeCommit } : {}),
      pid: process.pid,
      startedAt,
      capabilities: {
        streaming: true,
        permissions: true,
        files: true,
        git: true,
        demo: false,
        terminal: true,
        "git.write": true,
        workflow: true,
        browserExt: true,
        auth: true,
        attachments: true,
      },
    };
  }

  async function handle(method, params) {
    if (closed) {
      throw new BridgeError("bridge.internal_error", "Live backend is closed", { reason: "closed" });
    }
    if (typeof method !== "string" || method.length === 0) {
      throw new BridgeError("bridge.invalid_request", "method must be a non-empty string", {
        reason: "invalid_method",
      });
    }
    if (!services || !agent) {
      // Requests before init are normally queued by the main loop; initializing lazily
      // here keeps direct embedders safe as well.
      await init();
    }
    try {
      return await execute(method, params);
    } catch (error) {
      if (error && error.isBridgeError) throw error;
      if (typeof error === "object" && error !== null) {
        error.isBridgeError = false;
      }
      throw mapZcodeError(error, {});
    }
  }

  async function close() {
    if (closed) return;
    closed = true;
    stopBackgroundScheduler();
    if (schedulerTickInFlight) {
      try {
        await schedulerTickInFlight;
      } catch {
        /* ignore */
      }
    }
    for (const subscription of cronRunSubscriptions.values()) {
      try {
        subscription.dispose();
      } catch {
        /* ignore */
      }
    }
    cronRunSubscriptions.clear();
    for (const subscription of offPeakRunSubscriptions.values()) {
      try {
        subscription.dispose();
      } catch {
        /* ignore */
      }
    }
    offPeakRunSubscriptions.clear();
    if (offPeakTaskRepo) {
      for (const taskId of offPeakInFlight) {
        try {
          await offPeakTaskRepo.releaseClaim(taskId);
        } catch {
          /* ignore */
        }
      }
    }
    offPeakInFlight.clear();
    offPeakRetryAt.clear();
    offPeakRetryAttempts.clear();
    try {
      if (offPeakTaskRepo && typeof offPeakTaskRepo.close === "function") offPeakTaskRepo.close();
    } catch {
      /* ignore */
    }
    offPeakTaskRepo = null;
    try {
      if (automationRepo && typeof automationRepo.close === "function") automationRepo.close();
    } catch {
      /* ignore */
    }
    automationRepo = null;
    const hadOAuthPolling = oauthPollingActive;
    stopOAuthPolling();
    if (hadOAuthPolling && oauthSvc && typeof oauthSvc.cancelPending === "function") {
      try {
        await oauthSvc.cancelPending();
      } catch {
        /* ignore cancel failures on close */
      }
    }
    if (oauthSessionSubscription && typeof oauthSessionSubscription.dispose === "function") {
      try {
        oauthSessionSubscription.dispose();
      } catch {
        /* ignore */
      }
    }
    oauthSessionSubscription = null;
    if (settingUpdateSubscription) {
      try {
        if (typeof settingUpdateSubscription === "function") settingUpdateSubscription();
        else if (typeof settingUpdateSubscription.dispose === "function") settingUpdateSubscription.dispose();
      } catch {
        /* ignore */
      }
    }
    settingUpdateSubscription = null;
    if (modelsChangedTimer) {
      clearTimeout(modelsChangedTimer);
      modelsChangedTimer = null;
    }
    if (modelChangeSubscription && typeof modelChangeSubscription.dispose === "function") {
      try {
        modelChangeSubscription.dispose();
      } catch {
        /* ignore */
      }
    }
    modelChangeSubscription = null;
    try {
      if (browserExtServer || browserExtStarting) {
        if (browserExtStarting) {
          try {
            await browserExtStarting;
          } catch {
            /* ignore */
          }
        }
        await stopBrowserExt({ emitChanged: false });
      }
    } catch (error) {
      log(`browserExt close failed: ${error && error.message}`);
    }
    if (browserExtBackendSubscription) {
      try {
        if (typeof browserExtBackendSubscription === "function") browserExtBackendSubscription();
        else if (typeof browserExtBackendSubscription.dispose === "function") browserExtBackendSubscription.dispose();
      } catch {
        /* ignore */
      }
    }
    browserExtBackendSubscription = null;
    if (browserExtBackend) {
      try {
        if (typeof browserExtBackend.close === "function") browserExtBackend.close();
      } catch {
        /* ignore */
      }
    }
    browserExtBackend = null;
    for (const id of [...terminals.keys()]) {
      try {
        await disposeTerminalEntry(id, { callService: true });
      } catch (error) {
        log(`terminal close failed: ${error && error.message}`);
      }
    }
    terminals.clear();
    try {
      if (terminalSvc && typeof terminalSvc.disposeAll === "function") terminalSvc.disposeAll();
    } catch {
      /* ignore */
    }
    const disposers = [];
    for (const sub of workspaceFrameWatchers.values()) {
      if (sub && typeof sub.dispose === "function") disposers.push(sub);
    }
    workspaceFrameWatchers.clear();
    for (const sub of taskWatchers.values()) {
      if (sub && typeof sub.dispose === "function") disposers.push(sub);
    }
    taskWatchers.clear();
    if (broadcastSubscription && typeof broadcastSubscription.dispose === "function") {
      disposers.push(broadcastSubscription);
    }
    broadcastSubscription = null;
    for (const sub of disposers) {
      try {
        sub.dispose();
      } catch {
        /* ignore dispose errors */
      }
    }
    for (const sub of subsBySubId.values()) {
      sub.replaced = true;
      sub.live = false;
      const waiters = sub.snapshotWaiters.splice(0);
      for (const waiter of waiters) {
        try {
          waiter.resolve(null);
        } catch {
          /* ignore */
        }
      }
    }
    subsBySubId.clear();
    activeByTopic.clear();
    pendingByTopic.clear();
    try {
      assembler?.clear();
    } catch {
      /* ignore */
    }
    try {
      if (scope && typeof scope.dispose === "function") await scope.dispose();
    } catch (error) {
      log(`scope dispose failed: ${error && error.message}`);
    }
    try {
      if (services && nodeMod?.disposeServiceResourcesAndWait) {
        await nodeMod.disposeServiceResourcesAndWait(services);
      }
    } catch (error) {
      log(`service dispose failed: ${error && error.message}`);
    }
    services = null;
    agent = null;
    scope = null;
    restoreConsole();
  }

  return {
    init,
    handle,
    close,
    getInfo: () => getInfo(),
  };
}

export default { createLiveBackend };
