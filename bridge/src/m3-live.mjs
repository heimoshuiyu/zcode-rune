// M3-A live RPC handlers: 22-section settings data + ecosystem views.
// All secrets are read-only redacted here; write paths preserve existing stored secrets
// when the UI submits empty/masked secret fields. Every workspacePath parameter is
// validated through the live bridge's assertPathAllowed boundary.
import { randomUUID } from "node:crypto";
import { lstat, realpath, rename, stat } from "node:fs/promises";
import { hostname } from "node:os";
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path";

const MASK = "••••";
const DEFAULT_CODING_PLAN_UPGRADE_URL = "https://zcode.z.ai/coding-plan";
const VALID_HOOK_EVENTS = new Set([
  "SessionStart",
  "UserPromptSubmit",
  "PreToolUse",
  "PermissionRequest",
  "PostToolUse",
  "PostToolUseFailure",
  "Stop",
]);
const BUILTIN_COMMAND_NAMES = new Set(["goal", "workflow", "compact", "init", "help"]);
const MODEL_DISPLAY_NAMES = new Map();

function modelDisplayNameKey(providerId, modelId) {
  return `${providerId}\u0000${modelId}`;
}

function setModelDisplayName(providerId, modelId, name) {
  const key = modelDisplayNameKey(providerId, modelId);
  if (typeof name === "string" && name.trim().length > 0) {
    MODEL_DISPLAY_NAMES.set(key, name.trim());
  } else {
    MODEL_DISPLAY_NAMES.delete(key);
  }
}

function getModelDisplayName(providerId, modelId) {
  return MODEL_DISPLAY_NAMES.get(modelDisplayNameKey(providerId, modelId));
}

function forgetModelDisplayName(providerId, modelId) {
  MODEL_DISPLAY_NAMES.delete(modelDisplayNameKey(providerId, modelId));
}

export const M3_METHODS = new Set([
  "system.info",
  "system.updateDataBaseDir",
  "instructions.get",
  "instructions.save",
  "ignore.read",
  "ignore.write",
  "ignore.transform",
  "cua.status",
  "cua.restartHelper",
  "providers.get",
  "providers.createFromTemplate",
  "providers.reorder",
  "providers.addModel",
  "providers.updateModel",
  "providers.deleteModel",
  "providers.setFamilySelection",
  "providers.getCodingPlanCredits",
  "providers.saveCustom",
  "providers.setEnabled",
  "providers.deleteCustom",
  "providers.test",
  "memory.load",
  "memory.save",
  "memory.clear",
  "memory.listProject",
  "memory.readProject",
  "subagents.list",
  "subagents.setEnabled",
  "subagents.save",
  "subagents.delete",
  "subagents.setModelOverride",
  "plugins.list",
  "plugins.describe",
  "plugins.sources",
  "plugins.configure",
  "plugins.setTrust",
  "plugins.setEnabled",
  "plugins.install",
  "plugins.uninstall",
  "plugins.update",
  "plugins.restoreBuiltin",
  "mcp.list",
  "mcp.save",
  "mcp.delete",
  "mcp.setTrust",
  "mcp.oauth",
  "skills.list",
  "skills.setEnabled",
  "skills.delete",
  "skills.setCommon",
  "commands.save",
  "commands.delete",
  "commands.setEnabled",
  "hooks.list",
  "hooks.save",
  "hooks.setTrust",
  "usage.get",
  "usage.codingPlan",
  "usage.reset",
  "projects.manage",
  "worktrees.list",
  "worktrees.remove",
  "worktrees.prune",
  "sync.status",
  "remoteDevices.snapshot",
  "shares.list",
  "shares.capabilities",
  "shares.preflight",
  "shares.publish",
  "shares.getPreview",
  "shares.import",
  "shares.mutate",
  "settingsSync.detect",
  "settingsSync.importSelected",
  "settingsSync.copyClaudeAgents",
  "automations.list",
  "automations.mutate",
  "automations.runs",
  "automations.offPeak",
  "automations.workflow",
  "bots.list",
  "bots.mutate",
]);

class M3BridgeError extends Error {
  constructor(code, message, details, retryable) {
    super(message);
    this.name = "M3BridgeError";
    this.code = code;
    this.isBridgeError = true;
    if (details !== undefined) this.details = details;
    if (retryable !== undefined) this.retryable = retryable;
  }
}

function isPlainObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function fail(code, message, details, retryable) {
  throw new M3BridgeError(code, message, details, retryable);
}

function invalidParams(path, message) {
  throw new M3BridgeError("bridge.invalid_params", "Invalid params", {
    issues: [{ path, message }],
  });
}

function isMaskedSecret(value) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  if (trimmed === "") return true;
  for (const ch of trimmed) {
    if (ch !== "•" && ch !== "*") return false;
  }
  return true;
}

function validateCommandName(raw) {
  if (typeof raw !== "string") return null;
  let value = raw;
  if (value.startsWith("/")) value = value.slice(1);
  if (value.length < 1 || value.length > 64) return null;
  for (const ch of value) {
    const code = ch.codePointAt(0);
    const isDigit = code >= 48 && code <= 57;
    const isUpper = code >= 65 && code <= 90;
    const isLower = code >= 97 && code <= 122;
    if (!isDigit && !isUpper && !isLower && ch !== "-" && ch !== "_") return null;
  }
  return value;
}

function isPathInsideOrEqual(root, candidate) {
  const rel = relative(root, candidate);
  return rel === "" || (!isAbsolute(rel) && rel !== ".." && !rel.startsWith(".." + sep));
}

function assertSafePluginId(value, field = "pluginId") {
  if (typeof value !== "string" || value.length === 0 || value.trim().length === 0) {
    invalidParams(field, `${field} is required`);
  }
  if (value !== value.trim()) {
    invalidParams(field, `${field} contains leading or trailing whitespace`);
  }
  for (const ch of value) {
    const code = ch.codePointAt(0);
    if (code <= 32 || code === 127) {
      invalidParams(field, `${field} contains invalid characters`);
    }
  }
  if (value.includes("..") || value.includes("/") || value.includes("\\")) {
    invalidParams(field, `${field} contains invalid path characters`);
  }
  if (value === "__proto__" || value === "constructor" || value === "prototype") {
    invalidParams(field, `${field} is not a valid plugin id`);
  }
  return value;
}

function parsePluginIdentity(pluginId, sourceId) {
  if (typeof pluginId !== "string" || pluginId.length === 0) {
    invalidParams("pluginId", "pluginId is required");
  }
  const trimmedId = pluginId.trim();
  let pluginName = trimmedId;
  let marketplace =
    typeof sourceId === "string" && sourceId.length > 0 ? sourceId : undefined;
  const at = trimmedId.lastIndexOf("@");
  if (at !== -1) {
    if (at === 0 || at === trimmedId.length - 1) {
      invalidParams("pluginId", "pluginId must contain both plugin name and marketplace");
    }
    pluginName = trimmedId.slice(0, at);
    const idMarketplace = trimmedId.slice(at + 1);
    if (!marketplace) marketplace = idMarketplace;
    else if (marketplace !== idMarketplace) {
      invalidParams("sourceId", "sourceId does not match pluginId marketplace");
    }
  }
  if (!pluginName) invalidParams("pluginId", "pluginId is required");
  return { pluginName, marketplace };
}

async function assertWorkspaceIgnoreFileSafe(realRoot, filePath) {
  let info;
  try {
    info = await lstat(filePath);
  } catch (error) {
    if (error && error.code === "ENOENT") return;
    if (error && error.code === "ELOOP") {
      fail("zcode.path_outside_workspace", "Workspace ignore path resolves outside workspace root", {
        path: filePath,
      });
    }
    throw error;
  }
  if (info.isSymbolicLink()) {
    let resolved;
    try {
      resolved = await realpath(filePath);
    } catch {
      fail("zcode.path_outside_workspace", "Workspace ignore symlink escapes workspace root", {
        path: filePath,
      });
    }
    if (!isPathInsideOrEqual(realRoot, resolved)) {
      fail("zcode.path_outside_workspace", "Workspace ignore symlink escapes workspace root", {
        path: filePath,
      });
    }
    return;
  }
  let resolved;
  try {
    resolved = await realpath(filePath);
  } catch {
    fail("zcode.path_outside_workspace", "Workspace ignore path is not accessible", { path: filePath });
  }
  if (!isPathInsideOrEqual(realRoot, resolved)) {
    fail("zcode.path_outside_workspace", "Workspace ignore path resolves outside workspace root", {
      path: filePath,
    });
  }
}

async function assertWorkspaceIgnoreFilesSafe(realRoot) {
  await assertWorkspaceIgnoreFileSafe(realRoot, join(realRoot, ".zcodeignore"));
  await assertWorkspaceIgnoreFileSafe(realRoot, join(realRoot, ".gitignore"));
}

async function resolvePrimaryCommandsDir(commandsSvc) {
  if (!commandsSvc || typeof commandsSvc.getPrimaryUserCommandsDirectory !== "function") {
    fail("zcode.upstream_error", "User commands directory is unavailable", {
      cause: "commands_dir_unavailable",
    });
  }
  const result = await commandsSvc.getPrimaryUserCommandsDirectory({ agentSource: "zcodeAgent" });
  const dirPath = result && typeof result.path === "string" ? result.path : "";
  if (!dirPath) {
    fail("zcode.upstream_error", "User commands directory is unavailable", {
      cause: "commands_dir_unavailable",
    });
  }
  const normalizedDir = resolve(dirPath);
  let realDir;
  try {
    realDir = await realpath(normalizedDir);
  } catch (error) {
    throw error;
  }
  return { dirPath: normalizedDir, realDir };
}

async function assertCommandTargetConfined(dirInfo, candidatePath) {
  const target = resolve(candidatePath);
  const lexicalRoot = resolve(dirInfo.dirPath);
  if (!isPathInsideOrEqual(lexicalRoot, target) && !isPathInsideOrEqual(dirInfo.realDir, target)) {
    fail("zcode.path_outside_workspace", "Command target escapes user commands directory", {
      path: candidatePath,
    });
  }
  let parentReal;
  try {
    parentReal = await realpath(dirname(target));
  } catch {
    fail("zcode.path_outside_workspace", "Command target parent is outside user commands directory", {
      path: candidatePath,
    });
  }
  if (!isPathInsideOrEqual(dirInfo.realDir, parentReal)) {
    fail("zcode.path_outside_workspace", "Command target parent escapes user commands directory", {
      path: candidatePath,
    });
  }
  let info = null;
  try {
    info = await lstat(target);
  } catch (error) {
    if (!error || error.code !== "ENOENT") throw error;
  }
  if (info) {
    if (info.isSymbolicLink()) {
      fail("zcode.path_outside_workspace", "Command target must not be a symlink", {
        path: candidatePath,
      });
    }
    const realTarget = await realpath(target);
    if (!isPathInsideOrEqual(dirInfo.realDir, realTarget)) {
      fail("zcode.path_outside_workspace", "Command target escapes user commands directory", {
        path: candidatePath,
      });
    }
  }
  return target;
}

function normalizedCommandName(value) {
  if (typeof value !== "string") return "";
  return value.startsWith("/") ? value.slice(1) : value;
}

function expandSecretValues(secrets) {
  const values = [];
  const add = (value) => {
    if (typeof value === "string" && value.length > 0 && !values.includes(value)) {
      values.push(value);
    }
  };
  for (const rawSecret of Array.isArray(secrets) ? secrets : []) {
    if (typeof rawSecret !== "string" || rawSecret.length === 0) continue;
    add(rawSecret);
    const trimmed = rawSecret.trim();
    if (trimmed !== rawSecret) add(trimmed);
    const lower = trimmed.toLowerCase();
    for (const prefix of ["bearer ", "basic ", "token "]) {
      if (lower.startsWith(prefix)) {
        const bare = trimmed.slice(prefix.length).trim();
        if (bare.length > 0) add(bare);
        break;
      }
    }
  }
  values.sort((left, right) => right.length - left.length);
  return values;
}

function redactSecretValues(text, secrets) {
  let out = typeof text === "string" ? text : String(text ?? "");
  for (const secret of expandSecretValues(secrets)) {
    out = out.split(secret).join(MASK);
  }
  return out;
}

function isAsciiAlphaNumericCode(code) {
  return (
    (code >= 48 && code <= 57) ||
    (code >= 65 && code <= 90) ||
    (code >= 97 && code <= 122)
  );
}

function isRedactionDelimiter(ch) {
  return (
    ch === " " ||
    ch === "\t" ||
    ch === "\n" ||
    ch === "\r" ||
    ch === "," ||
    ch === ";" ||
    ch === "&" ||
    ch === ")" ||
    ch === "]" ||
    ch === "}" ||
    ch === '"' ||
    ch === "'" ||
    ch === "<" ||
    ch === ">" ||
    ch === "\\"
  );
}

function redactSensitiveText(message) {
  let text = typeof message === "string" ? message : String(message ?? "");
  if (!text) return text;
  let out = "";
  let index = 0;
  while (index < text.length) {
    const lower = text.slice(index, index + 6).toLowerCase();
    const schemeLength = lower.startsWith("bearer") ? 6 : lower.startsWith("basic") ? 5 : 0;
    if (schemeLength > 0) {
      const prevCode = index > 0 ? text.charCodeAt(index - 1) : 0;
      const prevBoundary = !isAsciiAlphaNumericCode(prevCode) && prevCode !== 95;
      const nextIndex = index + schemeLength;
      if (
        prevBoundary &&
        nextIndex < text.length &&
        (text[nextIndex] === " " || text[nextIndex] === "\t")
      ) {
        let wsEnd = nextIndex;
        while (wsEnd < text.length && (text[wsEnd] === " " || text[wsEnd] === "\t")) wsEnd += 1;
        let valueStart = wsEnd;
        const quote = text[valueStart] === '"' || text[valueStart] === "'" ? text[valueStart] : "";
        if (quote) valueStart += 1;
        let valueEnd = valueStart;
        while (valueEnd < text.length) {
          const ch = text[valueEnd];
          if (quote) {
            if (ch === quote) break;
          } else if (isRedactionDelimiter(ch)) {
            break;
          }
          valueEnd += 1;
        }
        if (valueEnd > valueStart) {
          out += text.slice(index, valueStart) + MASK;
          if (quote && valueEnd < text.length && text[valueEnd] === quote) {
            out += quote;
            valueEnd += 1;
          }
          index = valueEnd;
          continue;
        }
      }
    }
    out += text[index];
    index += 1;
  }
  text = out;
  for (const key of ["token=", "api_key=", "apikey=", "api-key=", "access_token="]) {
    let searchFrom = 0;
    while (searchFrom < text.length) {
      const found = text.toLowerCase().indexOf(key, searchFrom);
      if (found === -1) break;
      const prevCode = found > 0 ? text.charCodeAt(found - 1) : 0;
      if (
        isAsciiAlphaNumericCode(prevCode) ||
        prevCode === 95 ||
        prevCode === 45
      ) {
        searchFrom = found + key.length;
        continue;
      }
      let valueStart = found + key.length;
      while (valueStart < text.length && (text[valueStart] === " " || text[valueStart] === "\t")) {
        valueStart += 1;
      }
      const quote = text[valueStart] === '"' || text[valueStart] === "'" ? text[valueStart] : "";
      if (quote) valueStart += 1;
      let valueEnd = valueStart;
      while (valueEnd < text.length) {
        const ch = text[valueEnd];
        if (quote) {
          if (ch === quote) break;
        } else if (isRedactionDelimiter(ch)) {
          break;
        }
        valueEnd += 1;
      }
      if (valueEnd > valueStart) {
        text = text.slice(0, valueStart) + MASK + text.slice(valueEnd);
        searchFrom = valueStart + MASK.length;
      } else {
        searchFrom = found + key.length;
      }
    }
  }
  return text;
}

function sanitizeMessage(message, secrets = []) {
  const text = redactSensitiveText(redactSecretValues(message, secrets));
  return text.replace(/\s+/g, " ").trim().slice(0, 500) || "upstream request failed";
}

function isHttpOrHttpsUrl(value) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  if (!trimmed) return false;
  const lower = trimmed.toLowerCase();
  if (!lower.startsWith("http://") && !lower.startsWith("https://")) return false;
  for (const ch of trimmed) {
    const code = ch.codePointAt(0);
    if (code <= 32 || code === 127) return false;
  }
  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

function redactSharePathSegments(text) {
  if (typeof text !== "string") return "";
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
    if (end > segStart) out += MASK;
    index = end;
  }
  return out;
}

function redactShareValue(value, secrets) {
  if (typeof value !== "string") return value;
  return redactSharePathSegments(redactSecretValues(value, secrets));
}

function redactShareDetails(value, secrets, depth = 0) {
  if (depth > 4) return undefined;
  if (typeof value === "string") return redactShareValue(value, secrets);
  if (typeof value === "number" || typeof value === "boolean" || value === null) return value;
  if (Array.isArray(value)) {
    return value
      .slice(0, 50)
      .map((item) => redactShareDetails(item, secrets, depth + 1))
      .filter((item) => item !== undefined);
  }
  if (isPlainObject(value)) {
    const out = {};
    for (const [key, item] of Object.entries(value)) {
      if (key === "cause" || key === "stack") continue;
      const redacted = redactShareDetails(item, secrets, depth + 1);
      if (redacted !== undefined) out[key] = redacted;
    }
    return out;
  }
  return undefined;
}

function shareUpstreamError(error, secrets = []) {
  const structured =
    error?.name === "ConversationShareServiceError" ||
    typeof error?.kind === "string" ||
    typeof error?.reasonCode === "string" ||
    isPlainObject(error?.details);
  const rawMessage = error && typeof error.message === "string" ? error.message : "";
  const safe = structured && rawMessage
    ? sanitizeMessage(redactSharePathSegments(rawMessage), secrets)
    : "Conversation share request failed";
  const details = {};
  const rawDetails = isPlainObject(error?.details) ? error.details : null;
  if (rawDetails) {
    for (const key of [
      "reasonCode",
      "issues",
      "diagnostics",
      "issueCount",
      "omittedIssueCount",
      "status",
      "code",
      "requestId",
      "clientRequestId",
      "rejection",
    ]) {
      if (rawDetails[key] === undefined || key === "cause") continue;
      const redacted = redactShareDetails(rawDetails[key], secrets);
      if (redacted !== undefined) details[key] = redacted;
    }
  }
  for (const key of ["kind", "reasonCode", "status", "code", "requestId", "clientRequestId", "rejection"]) {
    if (details[key] !== undefined) continue;
    const value = error?.[key];
    if (typeof value === "string" && value.length > 0) details[key] = redactShareValue(value, secrets);
    else if (typeof value === "number") details[key] = value;
    else if (isPlainObject(value)) {
      const redacted = redactShareDetails(value, secrets);
      if (redacted !== undefined) details[key] = redacted;
    }
  }
  return new M3BridgeError(
    "zcode.upstream_error",
    safe,
    Object.keys(details).length > 0 ? details : undefined,
  );
}

function upstreamError(error, secrets = []) {
  const message = error && typeof error.message === "string" ? error.message : String(error ?? "upstream error");
  const safe = sanitizeMessage(message, secrets);
  return new M3BridgeError("zcode.upstream_error", safe, { cause: safe });
}

function isNoActiveWorkspaceError(error, depth = 0) {
  if (!error || depth > 3) return false;
  if (error.code === "no_active_workspace") return true;
  const message = typeof error.message === "string" ? error.message : String(error);
  if (message.includes("no_active_workspace")) return true;
  return error.cause ? isNoActiveWorkspaceError(error.cause, depth + 1) : false;
}

function reqString(params, key, { nonEmpty = true } = {}) {
  const value = params[key];
  if (typeof value !== "string") invalidParams(key, `${key} must be a string`);
  if (nonEmpty && value.length === 0) invalidParams(key, `${key} must be non-empty`);
  return value;
}

function optString(params, key, { nonEmpty = false } = {}) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "string") invalidParams(key, `${key} must be a string`);
  if (nonEmpty && value.length === 0) invalidParams(key, `${key} must be non-empty`);
  return value;
}

function optBool(params, key) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "boolean") invalidParams(key, `${key} must be a boolean`);
  return value;
}

function reqBool(params, key) {
  const value = optBool(params, key);
  if (value === undefined) invalidParams(key, `${key} must be a boolean`);
  return value;
}

function optNumber(params, key) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "number" || !Number.isFinite(value)) {
    invalidParams(key, `${key} must be a finite number`);
  }
  return value;
}

function optEnum(params, key, values) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "string" || !values.includes(value)) {
    invalidParams(key, `${key} must be one of ${values.join(", ")}`);
  }
  return value;
}

function reqEnum(params, key, values) {
  const value = optEnum(params, key, values);
  if (value === undefined) invalidParams(key, `${key} is required`);
  return value;
}

function optStringArray(params, key) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (!Array.isArray(value) || value.some((item) => typeof item !== "string")) {
    invalidParams(key, `${key} must be an array of strings`);
  }
  return value;
}

function optObject(params, key) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (!isPlainObject(value)) invalidParams(key, `${key} must be an object`);
  return value;
}

function clone(value) {
  if (value === undefined) return undefined;
  return JSON.parse(JSON.stringify(value));
}

function isSecretKey(key) {
  const lower = String(key).toLowerCase();
  return (
    lower.includes("secret") ||
    lower.includes("token") ||
    lower.includes("password") ||
    lower.includes("passwd") ||
    lower.includes("auth") ||
    lower.includes("cookie") ||
    lower.includes("credential") ||
    lower === "apikey" ||
    lower.includes("api_key") ||
    lower.includes("api-key") ||
    lower.includes("accesskey") ||
    lower.includes("access_key") ||
    lower.includes("privatekey") ||
    lower.includes("private_key")
  );
}

function collectPluginMutationDiagnostics(result, fallbackMessage) {
  const rawDiagnostics = Array.isArray(result?.diagnostics) ? result.diagnostics : [];
  const diagnostics = rawDiagnostics.map((diagnostic) => {
    if (!isPlainObject(diagnostic)) return diagnostic;
    const mapped = {};
    for (const [key, value] of Object.entries(diagnostic)) {
      if (typeof value === "string") mapped[key] = redactSensitiveText(value);
      else mapped[key] = redactDeep(value);
    }
    return mapped;
  });
  const failed = diagnostics.find((diagnostic) => {
    if (!isPlainObject(diagnostic)) return false;
    const severity = typeof diagnostic.severity === "string" ? diagnostic.severity.toLowerCase() : "";
    const level = typeof diagnostic.level === "string" ? diagnostic.level.toLowerCase() : "";
    return severity === "error" || level === "error";
  });
  if (failed) {
    const text = redactSensitiveText(
      String(failed.message ?? failed.code ?? fallbackMessage ?? "plugin operation failed"),
    );
    throw new M3BridgeError("zcode.upstream_error", text || "plugin operation failed", {
      diagnostics,
    });
  }
  return diagnostics;
}

// Generic redaction used only for opaque/nested diagnostic objects that we do not map field-by-field.
function redactDeep(value) {
  if (Array.isArray(value)) return value.map((item) => redactDeep(item));
  if (!isPlainObject(value)) return value;
  const out = {};
  for (const [key, item] of Object.entries(value)) {
    if (key === "hasApiKey" || key === "hasSecret" || key === "hasSecrets" || key === "envKeys" || key === "headerKeys" || key === "apiKeyMasked") {
      out[key] = item;
    } else if (isSecretKey(key)) {
      out[key] = MASK;
    } else {
      out[key] = redactDeep(item);
    }
  }
  return out;
}

function normalizeApiFormat(value) {
  if (typeof value !== "string" || value.trim().length === 0) {
    invalidParams("apiFormat", "apiFormat must be a non-empty string");
  }
  const raw = value.trim();
  if (raw === "openai" || raw === "openai-chat" || raw === "openai-chat-completions") {
    return "openai-chat-completions";
  }
  if (raw === "anthropic" || raw === "anthropic-messages") return "anthropic-messages";
  if (raw === "openai-responses" || raw === "responses") return "openai-responses";
  if (raw === "google-interactions" || raw === "google-generative-ai") return raw;
  invalidParams("apiFormat", "unsupported apiFormat");
}

const OFFICIAL_PROVIDER_TEMPLATE_IDS = new Set([
  "bigmodel-api",
  "zai-api",
  "bigmodel-standard-api",
  "zai-standard-api",
]);

const PROVIDER_FAMILY_SPECS = [
  {
    id: "zai",
    label: "Z.ai",
    manageUrl: "https://z.ai/manage-apikey/subscription",
    individualProviderId: "account:zai-individual-coding-plan",
    startProviderId: "account:zai-start-plan",
    teamProviderId: "account:zai-team-coding-plan",
  },
  {
    id: "bigmodel",
    label: "BigModel",
    manageUrl: "https://bigmodel.cn/coding-plan/personal/overview",
    individualProviderId: "account:bigmodel-individual-coding-plan",
    startProviderId: "account:bigmodel-start-plan",
    teamProviderId: "account:bigmodel-team-coding-plan",
  },
];

const CODING_PLAN_ACCOUNT_MODES = new Set([
  "start-plan",
  "individual-coding-plan",
  "team-coding-plan",
  "off-peak",
  "highspeed",
]);

function mapProviderModel(model, providerId) {
  const cfg = isPlainObject(model?.effectiveConfig)
    ? model.effectiveConfig
    : isPlainObject(model?.config)
      ? model.config
      : {};
  const props = isPlainObject(cfg.properties) ? cfg.properties : {};
  const inputFormat = isPlainObject(props.inputFormat) ? props.inputFormat : {};
  const optionSpecs = isPlainObject(cfg.optionSpecs) ? cfg.optionSpecs : {};
  const reasoningSpec = isPlainObject(optionSpecs.reasoningLevel) ? optionSpecs.reasoningLevel : {};
  const maxSpec = isPlainObject(optionSpecs.maxOutputTokens) ? optionSpecs.maxOutputTokens : {};
  const id = String(model.modelId);
  const contextWindow =
    typeof props.contextWindow === "number" && Number.isFinite(props.contextWindow)
      ? props.contextWindow
      : undefined;
  const maxOutputTokens =
    typeof maxSpec.max === "number" && Number.isFinite(maxSpec.max) ? maxSpec.max : undefined;
  const reasoningLevels = Array.isArray(reasoningSpec.values)
    ? reasoningSpec.values.filter((value) => typeof value === "string")
    : [];
  const reasoningEnabled = reasoningLevels.some((level) => level !== "disabled" && level !== "none");
  const inputModalities = [];
  if (inputFormat.supportsText === true) inputModalities.push("text");
  if (inputFormat.supportsImage === true) inputModalities.push("image");
  if (inputFormat.supportsVideo === true) inputModalities.push("video");
  if (inputFormat.supportsAudio === true) inputModalities.push("audio");
  if (inputFormat.supportsPdf === true) inputModalities.push("pdf");
  const displayName =
    (providerId ? getModelDisplayName(providerId, id) : undefined) ??
    (typeof model.name === "string" && model.name.trim().length > 0 ? model.name.trim() : id);
  return {
    id,
    name: displayName,
    ...(typeof model.enabled === "boolean" ? { enabled: model.enabled } : {}),
    ...(contextWindow !== undefined ? { contextWindow } : {}),
    ...(maxOutputTokens !== undefined ? { maxOutputTokens } : {}),
    vision: inputFormat.supportsImage === true,
    reasoning: reasoningEnabled,
    tools: props.supportsToolCall === true,
    ...(inputModalities.length > 0 ? { inputModalities } : {}),
    ...(reasoningLevels.length > 0 ? { reasoningLevels } : {}),
    isCustom: model.builtin !== true,
  };
}

function providerFamilyFromProviderId(providerId) {
  const id = String(providerId ?? "");
  if (id.startsWith("account:zai-")) return "zai";
  if (id.startsWith("account:bigmodel-")) return "bigmodel";
  return undefined;
}

function providerModeFromProviderId(providerId) {
  const id = String(providerId ?? "");
  if (id.endsWith("-individual-coding-plan")) return "individual-coding-plan";
  if (id.endsWith("-team-coding-plan")) return "team-coding-plan";
  if (id.endsWith("-start-plan")) return "start-plan";
  return undefined;
}

function mapProvider(provider) {
  const effective = isPlainObject(provider.effectiveConfig) ? provider.effectiveConfig : {};
  const personal = isPlainObject(provider.personalConfig) ? provider.personalConfig : {};
  const effectiveApi = isPlainObject(effective.api) ? effective.api : {};
  const personalApi = isPlainObject(personal.api) ? personal.api : {};
  const effectiveAccess = isPlainObject(effective.access) ? effective.access : {};
  const personalAccess = isPlainObject(personal.access) ? personal.access : {};
  const rawKey =
    typeof personalAccess.apiKey === "string" && personalAccess.apiKey.length > 0
      ? personalAccess.apiKey
      : typeof effectiveAccess.apiKey === "string" && effectiveAccess.apiKey.length > 0
        ? effectiveAccess.apiKey
        : "";
  const effectiveHeaders = isPlainObject(effectiveApi.headers) ? effectiveApi.headers : {};
  const personalHeaders = isPlainObject(personalApi.headers) ? personalApi.headers : {};
  const mergedHeaders = { ...effectiveHeaders, ...personalHeaders };
  const headerKeys = Object.keys(mergedHeaders);
  const apiFormat =
    typeof personalApi.type === "string" && personalApi.type
      ? personalApi.type
      : typeof effectiveApi.type === "string" && effectiveApi.type
        ? effectiveApi.type
        : undefined;
  const baseUrl =
    typeof personalApi.baseUrl === "string" && personalApi.baseUrl
      ? personalApi.baseUrl
      : typeof effectiveApi.baseUrl === "string" && effectiveApi.baseUrl
        ? effectiveApi.baseUrl
        : undefined;
  const providerId = String(provider.providerId);
  const models = Array.isArray(provider.models)
    ? provider.models.map((model) => mapProviderModel(model, providerId))
    : [];
  const group =
    typeof effective.group === "string"
      ? effective.group
      : typeof personal.group === "string"
        ? personal.group
        : undefined;
  const isAccountProvider =
    providerId.startsWith("account:") || group === "zai-family" || group === "bigmodel-family";
  const familyId =
    typeof effectiveAccess.accountType === "string" && effectiveAccess.accountType
      ? effectiveAccess.accountType
      : group === "zai-family"
        ? "zai"
        : group === "bigmodel-family"
          ? "bigmodel"
          : providerFamilyFromProviderId(providerId);
  const status =
    provider.enabled === false ? "disabled" : provider.executable === true ? "ready" : "unavailable";
  return {
    id: providerId,
    label: typeof provider.providerName === "string" && provider.providerName ? provider.providerName : providerId,
    kind: isAccountProvider ? "preset" : "custom",
    ...(typeof provider.templateId === "string" && provider.templateId
      ? { templateId: provider.templateId }
      : {}),
    ...(familyId ? { familyId } : {}),
    ...(apiFormat ? { apiFormat } : {}),
    ...(baseUrl ? { baseUrl } : {}),
    enabled: provider.enabled === true,
    hasApiKey: Boolean(rawKey),
    ...(rawKey ? { apiKeyMasked: MASK } : {}),
    headerKeys,
    hasHeaders: headerKeys.length > 0,
    models,
    connected: provider.executable === true || provider.accountState?.entitled === true,
    status,
  };
}

function mapProviderTemplate(template) {
  const id = String(template?.templateId ?? "");
  const names = isPlainObject(template?.templateNameMap) ? template.templateNameMap : {};
  const cfg = isPlainObject(template?.config) ? template.config : {};
  const api = isPlainObject(cfg.api) ? cfg.api : {};
  const access = isPlainObject(cfg.access) ? cfg.access : {};
  const nameEn = typeof names["en-US"] === "string" && names["en-US"] ? names["en-US"] : undefined;
  const nameZh = typeof names["zh-CN"] === "string" && names["zh-CN"] ? names["zh-CN"] : undefined;
  const fallbackName = Object.values(names).find((value) => typeof value === "string" && value.length > 0);
  const defaultModels = Array.isArray(cfg.builtinModelIds)
    ? cfg.builtinModelIds.filter((value) => typeof value === "string")
    : undefined;
  return {
    id,
    name: nameEn ?? nameZh ?? (typeof fallbackName === "string" ? fallbackName : id),
    ...(nameZh ? { nameZh } : {}),
    group: OFFICIAL_PROVIDER_TEMPLATE_IDS.has(id) ? "zhipu" : "other",
    ...(typeof api.type === "string" && api.type ? { apiFormat: api.type } : {}),
    ...(typeof api.baseUrl === "string" && api.baseUrl ? { baseUrl: api.baseUrl } : {}),
    ...(typeof access.apiKeyManagementUrl === "string" && access.apiKeyManagementUrl
      ? { manageUrl: access.apiKeyManagementUrl }
      : {}),
    ...(defaultModels && defaultModels.length > 0 ? { defaultModels } : {}),
  };
}

function resolveProviderDomain(settings, availability) {
  const configured = settings?.providerFamilyDomain;
  if (configured === "zai" || configured === "bigmodel") return configured;
  const loginProvider = availability?.loginProvider;
  if (loginProvider === "zai") return "zai";
  if (loginProvider === "bigmodel") return "bigmodel";
  if (loginProvider === "zai_cn" || loginProvider === "zai-cn") return "bigmodel";
  return "zai";
}

function buildProviderFamilies(view, settings, availability) {
  const providers = Array.isArray(view?.providers) ? view.providers : [];
  const selections = isPlainObject(settings?.providerFamilyConnectionSelections)
    ? settings.providerFamilyConnectionSelections
    : {};
  const linkedFamilies = new Set(
    Array.isArray(availability?.families)
      ? availability.families.filter((value) => typeof value === "string")
      : [],
  );
  return PROVIDER_FAMILY_SPECS.map((spec) => {
    const familyProviders = [
      spec.individualProviderId,
      spec.startProviderId,
      spec.teamProviderId,
    ]
      .map((id) => providers.find((provider) => provider?.providerId === id))
      .filter(Boolean);
    const activeProvider = familyProviders.find(
      (provider) =>
        provider.accountState?.current === true || provider.accountState?.entitled === true,
    );
    const connected =
      linkedFamilies.has(spec.id) ||
      familyProviders.some(
        (provider) =>
          provider.accountState?.availability === "available" ||
          provider.accountState?.entitled === true ||
          provider.executable === true,
      );
    const anyEnabled = familyProviders.some((provider) => provider.enabled !== false);
    const status = !anyEnabled
      ? "disabled"
      : connected || familyProviders.some((provider) => provider.enabled !== false && provider.executable === true)
        ? "ready"
        : "unavailable";
    const selection = isPlainObject(selections[spec.id]) ? selections[spec.id] : undefined;
    const connectionMode =
      typeof selection?.kind === "string" && selection.kind
        ? selection.kind
        : activeProvider
          ? providerModeFromProviderId(activeProvider.providerId)
          : undefined;
    const plans = [
      { id: spec.individualProviderId, kind: "coding" },
      { id: spec.startProviderId, kind: "start" },
      { id: spec.teamProviderId, kind: "team" },
    ].flatMap((definition) => {
      const provider = providers.find((item) => item?.providerId === definition.id);
      if (!provider) return [];
      const active =
        provider.accountState?.entitled === true || provider.accountState?.current === true;
      return [
        {
          id: definition.id,
          kind: definition.kind,
          name:
            typeof provider.providerName === "string" && provider.providerName
              ? provider.providerName
              : definition.id,
          active,
          upgradeUrl: spec.manageUrl,
        },
      ];
    });
    const accountLabel =
      activeProvider && typeof activeProvider.providerName === "string" && activeProvider.providerName
        ? activeProvider.providerName
        : undefined;
    return {
      id: spec.id,
      label: spec.label,
      domain: spec.id,
      ...(connectionMode ? { connectionMode } : {}),
      connected,
      ...(accountLabel ? { accountLabel } : {}),
      status,
      plans,
    };
  });
}

function builtinCodingPlanAccountAccess(providerId) {
  const family = providerFamilyFromProviderId(providerId);
  const mode = providerModeFromProviderId(providerId);
  if (!family || !mode || mode === "team-coding-plan") return undefined;
  return { type: "zhipu-account", family, planKind: mode };
}

function resolveProviderInspectionAccess(provider) {
  if (!provider || !isPlainObject(provider.effectiveConfig)) return null;
  const access = provider.effectiveConfig.access;
  if (!isPlainObject(access) || access.type !== "zhipu-account") return null;
  const { accountType, mode, entitled } = access;
  if (accountType !== "zai" && accountType !== "bigmodel") return null;
  if (!CODING_PLAN_ACCOUNT_MODES.has(mode)) return null;
  if (typeof entitled !== "boolean") return null;
  if (mode === "off-peak") return null;
  if (provider.accountState?.availability === "unavailable") {
    const allowedStartInspection =
      mode === "start-plan" && provider.accountState?.unavailableReason === "not-entitled";
    if (!allowedStartInspection) return null;
  }
  if (!provider.accountState && entitled !== true) return null;
  return { type: "zhipu-account", accountType, mode, entitled };
}

function mapCodingPlanCreditsSnapshot(snapshot) {
  const balance = isPlainObject(snapshot?.balance)
    ? {
        remainingPercent:
          typeof snapshot.balance.remainingPercent === "number" &&
          Number.isFinite(snapshot.balance.remainingPercent)
            ? snapshot.balance.remainingPercent
            : null,
        packageCount:
          typeof snapshot.balance.packageCount === "number" && Number.isFinite(snapshot.balance.packageCount)
            ? snapshot.balance.packageCount
            : 0,
        nearestExpireTime:
          typeof snapshot.balance.nearestExpireTime === "string"
            ? snapshot.balance.nearestExpireTime
            : null,
      }
    : undefined;
  const purchase = isPlainObject(snapshot?.purchase)
    ? {
        purchasable: snapshot.purchase.purchasable === true,
        hasProducts: snapshot.purchase.hasProducts === true,
      }
    : undefined;
  return {
    available: true,
    ...(balance ? { balance } : {}),
    ...(purchase ? { purchase } : {}),
  };
}

function hasOwnField(object, key) {
  return Object.prototype.hasOwnProperty.call(object, key);
}

function parseModelPositiveInteger(value, path) {
  if (typeof value === "number" && Number.isSafeInteger(value) && value > 0) return value;
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (trimmed.length > 0) {
      let digitsOnly = true;
      for (const ch of trimmed) {
        const code = ch.codePointAt(0);
        if (code < 48 || code > 57) {
          digitsOnly = false;
          break;
        }
      }
      if (digitsOnly) {
        const parsed = Number(trimmed);
        if (Number.isSafeInteger(parsed) && parsed > 0) return parsed;
      }
    }
  }
  invalidParams(path, `${path} must be a positive integer`);
}

function parseModelBoolean(value, path) {
  if (typeof value !== "boolean") invalidParams(path, `${path} must be a boolean`);
  return value;
}

function parseReasoningLevels(value, path) {
  if (!Array.isArray(value) || value.length === 0) {
    invalidParams(path, `${path} must be a non-empty array of strings`);
  }
  const levels = [];
  for (const item of value) {
    if (typeof item !== "string" || item.trim().length === 0) {
      invalidParams(path, `${path} must contain non-empty strings`);
    }
    const trimmed = item.trim();
    if (levels.includes(trimmed)) {
      invalidParams(path, `${path} must not contain duplicates`);
    }
    levels.push(trimmed);
  }
  return levels;
}

function applyModelFormFields(baseConfig, model) {
  if (!isPlainObject(model)) invalidParams("model", "model must be an object");
  const config = isPlainObject(baseConfig) ? clone(baseConfig) : {};
  if (hasOwnField(model, "enabled")) {
    if (model.enabled === null) delete config.enabled;
    else config.enabled = parseModelBoolean(model.enabled, "model.enabled");
  }
  const ensureProperties = () => {
    if (!isPlainObject(config.properties)) config.properties = {};
    return config.properties;
  };
  const cleanupProperties = () => {
    if (isPlainObject(config.properties) && Object.keys(config.properties).length === 0) {
      delete config.properties;
    }
  };
  if (hasOwnField(model, "contextWindow")) {
    if (model.contextWindow === null) {
      if (isPlainObject(config.properties)) delete config.properties.contextWindow;
    } else {
      ensureProperties().contextWindow = parseModelPositiveInteger(
        model.contextWindow,
        "model.contextWindow",
      );
    }
  }
  if (hasOwnField(model, "vision")) {
    if (model.vision === null) {
      if (isPlainObject(config.properties?.inputFormat)) {
        delete config.properties.inputFormat.supportsImage;
        if (Object.keys(config.properties.inputFormat).length === 0) {
          delete config.properties.inputFormat;
        }
      }
    } else {
      const vision = parseModelBoolean(model.vision, "model.vision");
      const props = ensureProperties();
      if (!isPlainObject(props.inputFormat)) props.inputFormat = {};
      props.inputFormat.supportsImage = vision;
    }
  }
  if (hasOwnField(model, "tools")) {
    if (model.tools === null) {
      if (isPlainObject(config.properties)) delete config.properties.supportsToolCall;
    } else {
      ensureProperties().supportsToolCall = parseModelBoolean(model.tools, "model.tools");
    }
  }
  cleanupProperties();
  const ensureOptionSpecs = () => {
    if (!isPlainObject(config.optionSpecs)) config.optionSpecs = {};
    return config.optionSpecs;
  };
  if (hasOwnField(model, "maxOutputTokens")) {
    if (model.maxOutputTokens === null) {
      if (isPlainObject(config.optionSpecs?.maxOutputTokens)) {
        delete config.optionSpecs.maxOutputTokens.max;
        if (Object.keys(config.optionSpecs.maxOutputTokens).length === 0) {
          delete config.optionSpecs.maxOutputTokens;
        }
      }
    } else {
      const max = parseModelPositiveInteger(model.maxOutputTokens, "model.maxOutputTokens");
      const specs = ensureOptionSpecs();
      if (!isPlainObject(specs.maxOutputTokens)) specs.maxOutputTokens = {};
      specs.maxOutputTokens.max = max;
    }
  }
  if (hasOwnField(model, "reasoning")) {
    if (model.reasoning === null) {
      if (isPlainObject(config.optionSpecs)) delete config.optionSpecs.reasoningLevel;
    } else {
      const reasoning = parseModelBoolean(model.reasoning, "model.reasoning");
      const specs = ensureOptionSpecs();
      if (!reasoning) {
        if (!isPlainObject(specs.reasoningLevel)) specs.reasoningLevel = {};
        specs.reasoningLevel.values = ["disabled"];
      } else if (
        !isPlainObject(specs.reasoningLevel) ||
        !Array.isArray(specs.reasoningLevel.values) ||
        !specs.reasoningLevel.values.some((level) => typeof level === "string" && level !== "disabled" && level !== "none")
      ) {
        if (!isPlainObject(specs.reasoningLevel)) specs.reasoningLevel = {};
        specs.reasoningLevel.values = ["low", "medium", "high"];
      }
    }
  }
  if (hasOwnField(model, "reasoningLevels")) {
    if (model.reasoningLevels === null) {
      if (isPlainObject(config.optionSpecs?.reasoningLevel)) {
        delete config.optionSpecs.reasoningLevel.values;
        if (Object.keys(config.optionSpecs.reasoningLevel).length === 0) {
          delete config.optionSpecs.reasoningLevel;
        }
      }
    } else {
      const levels = parseReasoningLevels(model.reasoningLevels, "model.reasoningLevels");
      const specs = ensureOptionSpecs();
      if (!isPlainObject(specs.reasoningLevel)) specs.reasoningLevel = {};
      specs.reasoningLevel.values = levels;
    }
  }
  if (isPlainObject(config.optionSpecs) && Object.keys(config.optionSpecs).length === 0) {
    delete config.optionSpecs;
  }
  return config;
}

function providerSecretValues(provider) {
  const values = [];
  const personal = isPlainObject(provider?.personalConfig) ? provider.personalConfig : {};
  const effective = isPlainObject(provider?.effectiveConfig) ? provider.effectiveConfig : {};
  for (const access of [personal.access, effective.access]) {
    if (isPlainObject(access) && typeof access.apiKey === "string" && access.apiKey.length > 0) {
      values.push(access.apiKey);
    }
  }
  for (const api of [personal.api, effective.api]) {
    if (isPlainObject(api?.headers)) {
      for (const value of Object.values(api.headers)) {
        if (typeof value === "string" && value.length > 0) values.push(value);
      }
    }
  }
  return values;
}

function deriveCodingPlan(view) {
  const providers = Array.isArray(view?.providers) ? view.providers : [];
  const accounts = providers.filter((p) => typeof p.providerId === "string" && p.providerId.startsWith("account:"));
  const active =
    accounts.find((p) => p.accountState?.current === true) ??
    accounts.find((p) => p.accountState?.entitled === true) ??
    accounts.find((p) => p.accountState?.availability === "available" && p.enabled === true);
  if (!active) return { active: false, upgradeUrl: DEFAULT_CODING_PLAN_UPGRADE_URL };
  return {
    active: true,
    planName: active.providerName ?? active.providerId,
    status: active.accountState?.availability ?? "available",
    upgradeUrl: DEFAULT_CODING_PLAN_UPGRADE_URL,
  };
}

function finiteNumberOr(value, fallback = 0) {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function nullableNumber(value) {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function mapAppHeatmap(heatmap) {
  const raw = isPlainObject(heatmap) ? heatmap : {};
  const weeks = Array.isArray(raw.weeks)
    ? raw.weeks.map((week) => ({
        weekIndex: finiteNumberOr(week?.weekIndex, 0),
        days: Array.isArray(week?.days)
          ? week.days.map((cell) => {
              if (!isPlainObject(cell)) return null;
              return {
                date: typeof cell.date === "string" ? cell.date : "",
                level: Math.max(0, Math.min(4, Math.trunc(finiteNumberOr(cell.level, 0)))),
                totalTokens: finiteNumberOr(cell.totalTokens, 0),
                turnCount: finiteNumberOr(cell.turnCount, 0),
                toolCallCount: finiteNumberOr(cell.toolCallCount, 0),
              };
            })
          : [],
      }))
    : [];
  return {
    startDate: typeof raw.startDate === "string" ? raw.startDate : null,
    endDate: typeof raw.endDate === "string" ? raw.endDate : null,
    maxTokens: finiteNumberOr(raw.maxTokens, 0),
    weeks,
  };
}

function mapAppUsageSnapshot(snapshot, requestRange, requestTimeZone) {
  const raw = isPlainObject(snapshot) ? snapshot : {};
  const summaryRaw = isPlainObject(raw.summary) ? raw.summary : {};
  const favoriteRaw = isPlainObject(summaryRaw.favoriteModel) ? summaryRaw.favoriteModel : null;
  const summary = {
    totalTokens: finiteNumberOr(summaryRaw.totalTokens),
    inputTokens: finiteNumberOr(summaryRaw.inputTokens),
    outputTokens: finiteNumberOr(summaryRaw.outputTokens),
    reasoningTokens: finiteNumberOr(summaryRaw.reasoningTokens),
    cacheCreationTokens: finiteNumberOr(summaryRaw.cacheCreationTokens),
    cacheReadTokens: finiteNumberOr(summaryRaw.cacheReadTokens),
    cacheHitRate: finiteNumberOr(summaryRaw.cacheHitRate),
    totalSessions: finiteNumberOr(summaryRaw.totalSessions),
    totalTurns: finiteNumberOr(summaryRaw.totalTurns),
    toolCallCount: finiteNumberOr(summaryRaw.toolCallCount),
    toolErrorRate: finiteNumberOr(summaryRaw.toolErrorRate),
    modelErrorRate: finiteNumberOr(summaryRaw.modelErrorRate),
    avgTimeToFirstTokenMs: nullableNumber(summaryRaw.avgTimeToFirstTokenMs),
    avgTurnDurationMs: nullableNumber(summaryRaw.avgTurnDurationMs),
    activeDays: finiteNumberOr(summaryRaw.activeDays),
    currentStreakDays: finiteNumberOr(summaryRaw.currentStreakDays),
    longestSessionMs: finiteNumberOr(summaryRaw.longestSessionMs),
    longestStreakDays: finiteNumberOr(summaryRaw.longestStreakDays),
    peakDayTokens: finiteNumberOr(summaryRaw.peakDayTokens),
    favoriteModel: favoriteRaw
      ? {
          modelId: typeof favoriteRaw.modelId === "string" ? favoriteRaw.modelId : null,
          totalTokens: finiteNumberOr(favoriteRaw.totalTokens),
          share: finiteNumberOr(favoriteRaw.share),
        }
      : null,
  };
  const heatmap = mapAppHeatmap(raw.heatmap);
  const models = Array.isArray(raw.models)
    ? raw.models.map((model) => ({
        modelId: typeof model?.modelId === "string" ? model.modelId : null,
        totalTokens: finiteNumberOr(model?.totalTokens),
        inputTokens: finiteNumberOr(model?.inputTokens),
        outputTokens: finiteNumberOr(model?.outputTokens),
        requestCount: finiteNumberOr(model?.requestCount),
        share: finiteNumberOr(model?.share),
      }))
    : [];
  const tools = Array.isArray(raw.tools)
    ? raw.tools.map((tool) => ({
        toolName: typeof tool?.toolName === "string" ? tool.toolName : "",
        callCount: finiteNumberOr(tool?.callCount),
        errorCount: finiteNumberOr(tool?.errorCount),
        errorRate: finiteNumberOr(tool?.errorRate),
        avgDurationMs: nullableNumber(tool?.avgDurationMs),
      }))
    : [];
  const dailyModelUsage = Array.isArray(raw.dailyModelUsage)
    ? raw.dailyModelUsage.map((day) => ({
        date: typeof day?.date === "string" ? day.date : "",
        models: Array.isArray(day?.models)
          ? day.models.map((model) => ({
              modelId: typeof model?.modelId === "string" ? model.modelId : null,
              totalTokens: finiteNumberOr(model?.totalTokens),
            }))
          : [],
      }))
    : [];
  const range =
    raw.range === "7d" || raw.range === "30d" || raw.range === "all" ? raw.range : requestRange;
  const timeZone =
    typeof raw.timeZone === "string" && raw.timeZone
      ? raw.timeZone
      : requestTimeZone ??
        Intl.DateTimeFormat().resolvedOptions().timeZone ??
        "UTC";
  const generatedAt =
    typeof raw.generatedAt === "number" && Number.isFinite(raw.generatedAt)
      ? raw.generatedAt
      : Date.now();
  const totalRequests = models.reduce((sum, model) => sum + model.requestCount, 0);
  return {
    range,
    generatedAt,
    timeZone,
    source: typeof raw.source === "string" && raw.source ? raw.source : "agent-db",
    summary,
    heatmap,
    dailyModelUsage,
    models,
    tools,
    // Backwards-compatible flat projections for older Rune usage views.
    totalRequests,
    totalInputTokens: summary.inputTokens,
    totalOutputTokens: summary.outputTokens,
    totalCostUsd: 0,
    byModel: models.map((model) => ({
      model: model.modelId ?? "unknown",
      requests: model.requestCount,
      tokens: model.totalTokens,
      costUsd: 0,
    })),
    daily: dailyModelUsage.map((day) => ({
      date: day.date,
      tokens: day.models.reduce((sum, model) => sum + model.totalTokens, 0),
      requests: 0,
    })),
  };
}

function classifyQuotaLimit(limit, index) {
  const type = typeof limit?.type === "string" ? limit.type : "";
  const unit = limit?.unit;
  const numberValue = limit?.number;
  const tokenType = type === "TOKENS_LIMIT" || type === "CREDIT_LIMIT";
  if (tokenType && unit === 3 && numberValue === 5) {
    return { id: "fiveHour", label: "5-hour quota", kind: "fiveHour" };
  }
  if (tokenType && unit === 6) {
    return { id: "weekly", label: "Weekly quota", kind: "weekly" };
  }
  if (type === "TIME_LIMIT" && unit === 5 && numberValue === 1) {
    return { id: "monthlyTool", label: "Monthly tool calls", kind: "monthlyTool" };
  }
  const usageLabels = Array.isArray(limit?.usageDetails)
    ? limit.usageDetails
        .map((detail) => {
          if (typeof detail?.displayName === "string" && detail.displayName) return detail.displayName;
          if (typeof detail?.modelCode === "string" && detail.modelCode) return detail.modelCode;
          return "";
        })
        .filter(Boolean)
    : [];
  const id =
    typeof limit?.bucketId === "string" && limit.bucketId
      ? limit.bucketId
      : `${type || "quota"}:${unit ?? ""}:${numberValue ?? ""}:${index}`;
  return {
    id,
    label:
      usageLabels.join(" / ") ||
      (tokenType ? "Token quota" : type === "TIME_LIMIT" ? "Monthly tool calls" : type || "Quota"),
    kind: tokenType ? "tokens" : type === "TIME_LIMIT" ? "time" : type ? type.toLowerCase() : "quota",
  };
}

function mapQuotaLimit(limit, index) {
  const classification = classifyQuotaLimit(limit, index);
  const usedRaw =
    typeof limit?.usage === "number" && Number.isFinite(limit.usage)
      ? limit.usage
      : typeof limit?.currentValue === "number" && Number.isFinite(limit.currentValue)
        ? limit.currentValue
        : undefined;
  const remainingRaw =
    typeof limit?.remaining === "number" && Number.isFinite(limit.remaining)
      ? limit.remaining
      : undefined;
  const totalRaw =
    typeof limit?.number === "number" && Number.isFinite(limit.number)
      ? limit.number
      : typeof usedRaw === "number" && typeof remainingRaw === "number"
        ? usedRaw + remainingRaw
        : undefined;
  const usedValue =
    typeof usedRaw === "number"
      ? usedRaw
      : typeof totalRaw === "number" && typeof remainingRaw === "number"
        ? totalRaw - remainingRaw
        : undefined;
  const clampPct = (value) => Math.max(0, Math.min(100, value));
  let usedPct;
  let remainingPct;
  if (typeof limit?.percentage === "number" && Number.isFinite(limit.percentage)) {
    usedPct = clampPct(limit.percentage);
    remainingPct = clampPct(100 - usedPct);
  } else if (
    typeof totalRaw === "number" &&
    totalRaw > 0 &&
    typeof remainingRaw === "number"
  ) {
    remainingPct = clampPct((remainingRaw / totalRaw) * 100);
    usedPct = clampPct(100 - remainingPct);
  } else if (typeof totalRaw === "number" && totalRaw > 0 && typeof usedValue === "number") {
    usedPct = clampPct((usedValue / totalRaw) * 100);
    remainingPct = clampPct(100 - usedPct);
  } else {
    usedPct = 0;
    remainingPct = 100;
  }
  return {
    id: classification.id,
    label: classification.label,
    usedPct,
    remainingPct,
    ...(typeof usedValue === "number" ? { usedText: String(usedValue) } : {}),
    ...(typeof totalRaw === "number" ? { limitText: String(totalRaw) } : {}),
    ...(typeof limit?.nextResetTime === "number" && Number.isFinite(limit.nextResetTime)
      ? { resetAt: limit.nextResetTime }
      : {}),
    kind: classification.kind,
  };
}

function mapNumberArray(value) {
  return Array.isArray(value)
    ? value.map((item) => finiteNumberOr(item, 0))
    : [];
}

function mapOptionalNumberArray(value) {
  if (!Array.isArray(value)) return undefined;
  return value.map((item) => finiteNumberOr(item, 0));
}

function mapCodingPlanUsageSnapshot(snapshot) {
  const raw = isPlainObject(snapshot) ? snapshot : {};
  const result = { available: true };
  if (isPlainObject(raw.sourceProvider)) {
    result.sourceProvider = {
      id: String(raw.sourceProvider.id ?? ""),
      name: String(raw.sourceProvider.name ?? ""),
    };
  }
  if (isPlainObject(raw.quota)) {
    const limits = Array.isArray(raw.quota.limits) ? raw.quota.limits : [];
    result.quota = { items: limits.map((limit, index) => mapQuotaLimit(limit, index)) };
  }
  if (isPlainObject(raw.activity)) {
    const summaryRaw = isPlainObject(raw.activity.summary) ? raw.activity.summary : {};
    result.activity = {
      summary: {
        totalTokens: finiteNumberOr(summaryRaw.totalTokens),
        peakDailyTokens: finiteNumberOr(summaryRaw.peakDailyTokens),
        peakDailyTokensDate:
          typeof summaryRaw.peakDailyTokensDate === "string" ? summaryRaw.peakDailyTokensDate : null,
        totalUsageDurationMs: finiteNumberOr(summaryRaw.totalUsageDurationMs),
        currentStreakDays: finiteNumberOr(summaryRaw.currentStreakDays),
        longestStreakDays: finiteNumberOr(summaryRaw.longestStreakDays),
        favoriteModelName:
          typeof summaryRaw.favoriteModelName === "string" ? summaryRaw.favoriteModelName : null,
      },
      heatmap: mapAppHeatmap(raw.activity.heatmap),
    };
  }
  if (isPlainObject(raw.modelUsage)) {
    const modelUsageRaw = raw.modelUsage;
    result.modelUsage = {
      xTime: Array.isArray(modelUsageRaw.xTime) ? modelUsageRaw.xTime.map(String) : [],
      granularity: modelUsageRaw.granularity === "hour" ? "hour" : "day",
      totalModelCallCount: finiteNumberOr(modelUsageRaw.totalModelCallCount),
      totalTokensUsage: finiteNumberOr(modelUsageRaw.totalTokensUsage),
      modelDataList: Array.isArray(modelUsageRaw.modelDataList)
        ? modelUsageRaw.modelDataList.map((item) => ({
            modelName: String(item?.modelName ?? ""),
            sortOrder: finiteNumberOr(item?.sortOrder),
            tokensUsage: mapNumberArray(item?.tokensUsage),
            ...(mapOptionalNumberArray(item?.creditsUsage) !== undefined
              ? { creditsUsage: mapOptionalNumberArray(item.creditsUsage) }
              : {}),
            ...(mapOptionalNumberArray(item?.cachedInputTokensUsage) !== undefined
              ? { cachedInputTokensUsage: mapOptionalNumberArray(item.cachedInputTokensUsage) }
              : {}),
            ...(mapOptionalNumberArray(item?.uncachedInputTokensUsage) !== undefined
              ? { uncachedInputTokensUsage: mapOptionalNumberArray(item.uncachedInputTokensUsage) }
              : {}),
            ...(mapOptionalNumberArray(item?.outputTokensUsage) !== undefined
              ? { outputTokensUsage: mapOptionalNumberArray(item.outputTokensUsage) }
              : {}),
            ...(mapOptionalNumberArray(item?.cachedInputCreditsUsage) !== undefined
              ? { cachedInputCreditsUsage: mapOptionalNumberArray(item.cachedInputCreditsUsage) }
              : {}),
            ...(mapOptionalNumberArray(item?.uncachedInputCreditsUsage) !== undefined
              ? { uncachedInputCreditsUsage: mapOptionalNumberArray(item.uncachedInputCreditsUsage) }
              : {}),
            ...(mapOptionalNumberArray(item?.outputCreditsUsage) !== undefined
              ? { outputCreditsUsage: mapOptionalNumberArray(item.outputCreditsUsage) }
              : {}),
            totalTokens: finiteNumberOr(item?.totalTokens),
            ...(typeof item?.totalCredits === "number" && Number.isFinite(item.totalCredits)
              ? { totalCredits: item.totalCredits }
              : {}),
          }))
        : [],
      modelSummaryList: Array.isArray(modelUsageRaw.modelSummaryList)
        ? modelUsageRaw.modelSummaryList.map((item) => ({
            modelName: String(item?.modelName ?? ""),
            totalTokens: finiteNumberOr(item?.totalTokens),
            ...(typeof item?.totalCredits === "number" && Number.isFinite(item.totalCredits)
              ? { totalCredits: item.totalCredits }
              : {}),
            sortOrder: finiteNumberOr(item?.sortOrder),
          }))
        : [],
    };
  }
  if (isPlainObject(raw.toolUsage)) {
    const toolUsageRaw = raw.toolUsage;
    result.toolUsage = {
      xTime: Array.isArray(toolUsageRaw.xTime) ? toolUsageRaw.xTime.map(String) : [],
      granularity: toolUsageRaw.granularity === "hour" ? "hour" : "day",
      toolDataList: Array.isArray(toolUsageRaw.toolDataList)
        ? toolUsageRaw.toolDataList.map((item) => ({
            toolCode: String(item?.toolCode ?? ""),
            toolName: String(item?.toolName ?? ""),
            sortOrder: finiteNumberOr(item?.sortOrder),
            usageCount: mapNumberArray(item?.usageCount),
            ...(mapOptionalNumberArray(item?.creditsUsage) !== undefined
              ? { creditsUsage: mapOptionalNumberArray(item.creditsUsage) }
              : {}),
            totalUsageCount: finiteNumberOr(item?.totalUsageCount),
            ...(typeof item?.totalCredits === "number" && Number.isFinite(item.totalCredits)
              ? { totalCredits: item.totalCredits }
              : {}),
          }))
        : [],
      toolSummaryList: Array.isArray(toolUsageRaw.toolSummaryList)
        ? toolUsageRaw.toolSummaryList.map((item) => ({
            toolCode: String(item?.toolCode ?? ""),
            toolName: String(item?.toolName ?? ""),
            totalUsageCount: finiteNumberOr(item?.totalUsageCount),
            ...(typeof item?.totalCredits === "number" && Number.isFinite(item.totalCredits)
              ? { totalCredits: item.totalCredits }
              : {}),
            sortOrder: finiteNumberOr(item?.sortOrder),
          }))
        : [],
    };
  }
  if (isPlainObject(raw.health)) {
    result.health = {
      xTime: Array.isArray(raw.health.xTime) ? raw.health.xTime.map(String) : [],
      proMaxDecodeSpeed: mapNumberArray(raw.health.proMaxDecodeSpeed),
      liteDecodeSpeed: mapNumberArray(raw.health.liteDecodeSpeed),
    };
  }
  if (isPlainObject(raw.credits)) {
    result.credits = {
      ...(typeof raw.credits.remaining === "number" && Number.isFinite(raw.credits.remaining)
        ? { remaining: raw.credits.remaining }
        : {}),
      ...(typeof raw.credits.total === "number" && Number.isFinite(raw.credits.total)
        ? { total: raw.credits.total }
        : {}),
      ...(typeof raw.credits.used === "number" && Number.isFinite(raw.credits.used)
        ? { used: raw.credits.used }
        : {}),
    };
  } else if (
    typeof raw.detail?.model?.totalCredits === "number" &&
    Number.isFinite(raw.detail.model.totalCredits)
  ) {
    result.credits = { used: raw.detail.model.totalCredits };
  }
  return result;
}

function buildUsageSources(view, settings) {
  const providers = Array.isArray(view?.providers) ? view.providers : [];
  const selections = isPlainObject(settings?.providerFamilyConnectionSelections)
    ? settings.providerFamilyConnectionSelections
    : {};
  const sources = [];
  for (const spec of PROVIDER_FAMILY_SPECS) {
    const individual = providers.find((item) => item?.providerId === spec.individualProviderId);
    const individualAccess = resolveProviderInspectionAccess(individual);
    if (
      individual &&
      individualAccess &&
      individualAccess.mode === "individual-coding-plan" &&
      (individual.accountState?.availability === "available" ||
        individual.accountState?.entitled === true ||
        individual.executable === true ||
        individualAccess.entitled === true)
    ) {
      sources.push({
        id: String(individual.providerId),
        name: `${spec.label} - Coding Plan`,
        kind: "personal",
      });
    }
    const selection = selections[spec.id];
    if (isPlainObject(selection) && selection.kind === "team-coding-plan") {
      const team = providers.find((item) => item?.providerId === spec.teamProviderId);
      const teamAccess = resolveProviderInspectionAccess(team);
      if (
        team &&
        teamAccess &&
        (team.accountState?.availability === "available" ||
          team.accountState?.entitled === true ||
          team.executable === true ||
          teamAccess.entitled === true)
      ) {
        sources.push({
          id: String(team.providerId),
          name: `${spec.label} - Team Plan`,
          kind: "team",
        });
      }
    }
  }
  return sources;
}

function normalizeResetType(value) {
  if (typeof value !== "string") return undefined;
  const normalized = value.trim().toUpperCase().replace(/-/g, "_");
  if (normalized.startsWith("FIVE_HOUR:")) return "FIVE_HOUR";
  if (normalized.startsWith("WEEK:")) return "WEEK";
  if (
    normalized === "FIVE_HOUR" ||
    normalized === "FIVEHOUR" ||
    normalized === "5H" ||
    normalized === "5_HOUR" ||
    normalized === "FIVE"
  ) {
    return "FIVE_HOUR";
  }
  if (normalized === "WEEK" || normalized === "WEEKLY" || normalized === "7D") return "WEEK";
  return undefined;
}

function mapCodingPlanResetStatusSnapshot(status) {
  const fiveHour = Array.isArray(status?.availableFiveHourResets)
    ? status.availableFiveHourResets
    : [];
  const week = Array.isArray(status?.availableWeekResets) ? status.availableWeekResets : [];
  const opportunities = [
    ...fiveHour.map((item, index) => ({
      id: `FIVE_HOUR:${finiteNumberOr(item?.expireAt, 0)}:${index}`,
      resetType: "FIVE_HOUR",
      expiresAt: finiteNumberOr(item?.expireAt, 0),
    })),
    ...week.map((item, index) => ({
      id: `WEEK:${finiteNumberOr(item?.expireAt, 0)}:${index}`,
      resetType: "WEEK",
      expiresAt: finiteNumberOr(item?.expireAt, 0),
    })),
  ];
  const history = [];
  if (typeof status?.latestFiveHourResetHistory?.usedAt === "number") {
    history.push({
      resetType: "FIVE_HOUR",
      usedAt: status.latestFiveHourResetHistory.usedAt,
    });
  }
  if (typeof status?.latestWeekResetHistory?.usedAt === "number") {
    history.push({ resetType: "WEEK", usedAt: status.latestWeekResetHistory.usedAt });
  }
  const remainingOpportunities = fiveHour.length + week.length;
  return {
    ok: true,
    available: true,
    eligible: true,
    remainingOpportunities,
    canRequest: remainingOpportunities === 0,
    unreadCount: status?.hasUnreadHistory === true ? 1 : 0,
    history,
    opportunities,
    message: "Reset status loaded",
  };
}

function mapMemory(memory) {
  const content = memory && typeof memory.content === "string" ? memory.content : "";
  return { content, enabled: memory?.enabled !== false };
}

function mapSubagent(agent) {
  const source =
    agent.source === "plugin" || typeof agent.pluginId === "string"
      ? "plugin"
      : agent.source === "built-in" || agent.source === "builtin" || agent.scope === "built-in"
        ? "builtin"
        : "user";
  const selection =
    agent.modelSelection && isPlainObject(agent.modelSelection)
      ? agent.modelSelection
      : agent.modelSelectionOverride && isPlainObject(agent.modelSelectionOverride)
        ? agent.modelSelectionOverride
        : agent.defaultModelSelection && isPlainObject(agent.defaultModelSelection)
          ? agent.defaultModelSelection
          : undefined;
  const model = selection?.modelId;
  const override =
    agent.modelSelectionOverride && isPlainObject(agent.modelSelectionOverride)
      ? clone(agent.modelSelectionOverride)
      : undefined;
  return {
    id: String(agent.id),
    name: String(agent.name),
    description: typeof agent.description === "string" ? agent.description : "",
    source,
    enabled: agent.enabled === true,
    ...(typeof agent.color === "string" ? { color: agent.color } : {}),
    ...(model ? { model: String(model) } : {}),
    ...(selection ? { modelSelection: clone(selection) } : {}),
    ...(override ? { modelSelectionOverride: override } : {}),
    ...(agent.defaultModelSelection && isPlainObject(agent.defaultModelSelection)
      ? { defaultModelSelection: clone(agent.defaultModelSelection) }
      : {}),
    ...(typeof agent.inheritParentModel === "boolean"
      ? { inheritParentModel: agent.inheritParentModel }
      : {}),
    ...(typeof selection?.options?.reasoningLevel === "string"
      ? { thoughtLevel: selection.options.reasoningLevel }
      : {}),
    ...(Array.isArray(agent.tools) ? { tools: agent.tools.map(String) } : {}),
    ...(Array.isArray(agent.disallowedTools) ? { disallowedTools: agent.disallowedTools.map(String) } : {}),
    ...(Array.isArray(agent.skills) ? { skills: agent.skills.map(String) } : {}),
    ...(typeof agent.injectAgentsMd === "boolean" ? { injectAgentsMd: agent.injectAgentsMd } : {}),
    ...(typeof agent.permissionMode === "string" ? { permissionMode: agent.permissionMode } : {}),
    ...(typeof agent.maxTurns === "number" ? { maxTurns: agent.maxTurns } : {}),
    ...(typeof agent.background === "boolean" ? { background: agent.background } : {}),
    ...(Array.isArray(agent.mcpServers) ? { mcpServers: clone(agent.mcpServers) } : {}),
    ...(typeof agent.path === "string" ? { path: agent.path } : {}),
    ...(typeof agent.scope === "string" ? { scope: agent.scope } : {}),
    ...(typeof agent.readOnly === "boolean" ? { readOnly: agent.readOnly } : {}),
    ...(typeof agent.projectPath === "string" ? { projectPath: agent.projectPath } : {}),
    ...(typeof agent.pluginId === "string" ? { pluginId: agent.pluginId } : {}),
    ...(typeof agent.pluginName === "string" ? { pluginName: agent.pluginName } : {}),
    ...(Array.isArray(agent.diagnostics) ? { diagnostics: clone(agent.diagnostics) } : {}),
    instructions: typeof agent.systemPrompt === "string" ? agent.systemPrompt : "",
  };
}

function parseSubagentModelSelectionInput(value, providerView, fallbackProviderId = "zai-api") {
  if (value === undefined || value === null) return undefined;
  if (isPlainObject(value)) {
    if (typeof value.providerId === "string" && value.providerId && typeof value.modelId === "string" && value.modelId) {
      return {
        providerId: value.providerId,
        modelId: value.modelId,
        ...(isPlainObject(value.options) ? { options: clone(value.options) } : {}),
      };
    }
    return undefined;
  }
  if (typeof value !== "string") return undefined;
  let text = value.trim();
  if (!text || text === "inherit" || text === "default") return undefined;
  if (text === "follow-main" || text === "followMain") return "follow-main";
  let reasoningLevel;
  const dollar = text.lastIndexOf("$");
  if (dollar > 0 && dollar < text.length - 1) {
    reasoningLevel = text.slice(dollar + 1).trim() || undefined;
    text = text.slice(0, dollar).trim();
  }
  const slash = text.indexOf("/");
  if (slash > 0) {
    const providerId = text.slice(0, slash).trim();
    const modelId = text.slice(slash + 1).trim();
    if (!providerId || !modelId) return undefined;
    return {
      providerId,
      modelId,
      ...(reasoningLevel ? { options: { reasoningLevel } } : {}),
    };
  }
  const matched = (providerView?.providers ?? []).find((provider) =>
    (provider.models ?? []).some((model) => model.modelId === text),
  );
  return {
    providerId: matched?.providerId ?? fallbackProviderId,
    modelId: text,
    ...(reasoningLevel ? { options: { reasoningLevel } } : {}),
  };
}

function extractMcpMap(config, keys) {
  for (const key of keys) {
    const value = config?.[key];
    if (isPlainObject(value)) return value;
  }
  return {};
}

function mapMcpServer(record, statusEntry) {
  const config = isPlainObject(record.config) ? record.config : {};
  const env = extractMcpMap(config, ["env", "environment"]);
  const headers = extractMcpMap(config, ["headers", "http_headers"]);
  const envKeys = Object.keys(env);
  const headerKeys = Object.keys(headers);
  const type = typeof config.type === "string" ? config.type : "";
  const transport = type === "http" || type === "streamableHttp" ? "http" : type === "sse" ? "sse" : "stdio";
  const scope = record.scope === "workspace" ? "workspace" : "user";
  const enabled = record.enabled !== false && config.enabled !== false;
  const hasSecrets =
    envKeys.length > 0 ||
    headerKeys.length > 0 ||
    Boolean(config.oauth) ||
    Boolean(config.apiKey) ||
    Boolean(config.personalAccessToken) ||
    Boolean(config.dsn);
  const trusted = statusEntry?.workspaceTrust?.trusted;
  const status = statusEntry?.status ?? (enabled ? undefined : "disabled");
  const authorizationUrl =
    typeof statusEntry?.authorization?.authorizationUrl === "string" &&
    statusEntry.authorization.authorizationUrl
      ? statusEntry.authorization.authorizationUrl
      : undefined;
  return {
    id: String(record.name),
    name: String(record.name),
    scope,
    transport,
    ...(typeof config.command === "string" ? { command: config.command } : {}),
    ...(Array.isArray(config.args) ? { args: config.args.map((arg) => String(arg)) } : {}),
    ...(typeof config.url === "string" ? { url: config.url } : {}),
    enabled,
    ...(status ? { status } : {}),
    ...(typeof trusted === "boolean" ? { trusted } : {}),
    ...(typeof statusEntry?.toolCount === "number" ? { toolCount: statusEntry.toolCount } : {}),
    ...(typeof statusEntry?.failureKind === "string" ? { failureKind: statusEntry.failureKind } : {}),
    ...(typeof statusEntry?.error === "string"
      ? { error: redactSensitiveText(statusEntry.error) }
      : {}),
    ...(authorizationUrl ? { authorizationUrl } : {}),
    ...(isPlainObject(statusEntry?.workspaceTrust)
      ? {
          workspaceTrust: {
            state: statusEntry.workspaceTrust.trusted ? "trusted" : "pending",
            declarationDigest: statusEntry.workspaceTrust.declarationDigest,
            transport: statusEntry.workspaceTrust.transport,
            display: statusEntry.workspaceTrust.display,
            configuredEnabled: statusEntry.workspaceTrust.configuredEnabled,
          },
        }
      : {}),
    ...(typeof config.timeoutMs === "number" ? { timeoutMs: config.timeoutMs } : {}),
    ...(typeof config.protocolVersion === "string" ? { protocolVersion: config.protocolVersion } : {}),
    ...(typeof config.isolation === "string" ? { isolation: config.isolation } : {}),
    ...(isPlainObject(config.oauth) ? { hasOAuth: true } : {}),
    ...(envKeys.length > 0 ? { envKeys } : {}),
    ...(headerKeys.length > 0 ? { headerKeys } : {}),
    hasSecrets,
  };
}

function toMcpProtocolServer(record) {
  const config = isPlainObject(record?.config) ? record.config : {};
  const scope = record?.scope === "workspace" ? "workspace" : "user";
  const name = String(record?.name ?? "");
  if (!name) return undefined;
  const timeoutMs =
    typeof config.timeoutMs === "number" && Number.isInteger(config.timeoutMs) && config.timeoutMs > 0
      ? config.timeoutMs
      : undefined;
  const protocolVersion = ["legacy", "auto", "2026-07-28"].includes(config.protocolVersion)
    ? config.protocolVersion
    : undefined;
  const isolation = ["session", "workspace"].includes(config.isolation)
    ? config.isolation
    : undefined;
  const alwaysLoad = typeof config.alwaysLoad === "boolean" ? config.alwaysLoad : undefined;
  if (typeof config.command === "string" && config.command) {
    const env = extractMcpMap(config, ["env", "environment"]);
    return {
      name,
      scope,
      command: config.command,
      ...(typeof config.cwd === "string" && config.cwd ? { cwd: config.cwd } : {}),
      args: Array.isArray(config.args) ? config.args.map(String) : [],
      env: Object.entries(env).map(([key, value]) => ({ name: key, value: String(value) })),
      ...(isolation ? { isolation } : {}),
      ...(protocolVersion ? { protocolVersion } : {}),
      ...(alwaysLoad !== undefined ? { alwaysLoad } : {}),
      ...(timeoutMs !== undefined ? { timeoutMs } : {}),
    };
  }
  if (typeof config.url === "string" && config.url) {
    const headers = extractMcpMap(config, ["headers", "http_headers"]);
    let oauth;
    if (isPlainObject(config.oauth)) {
      if (config.oauth.type === "client_credentials" && config.oauth.clientId && config.oauth.clientSecret) {
        oauth = {
          type: "client_credentials",
          clientId: String(config.oauth.clientId),
          clientSecret: String(config.oauth.clientSecret),
          ...(typeof config.oauth.clientName === "string" ? { clientName: config.oauth.clientName } : {}),
          ...(typeof config.oauth.scope === "string" ? { scope: config.oauth.scope } : {}),
        };
      } else if (config.oauth.type === "authorization_code") {
        oauth = {
          type: "authorization_code",
          ...(typeof config.oauth.clientId === "string" ? { clientId: config.oauth.clientId } : {}),
          ...(typeof config.oauth.clientSecret === "string" ? { clientSecret: config.oauth.clientSecret } : {}),
          ...(typeof config.oauth.clientName === "string" ? { clientName: config.oauth.clientName } : {}),
          ...(typeof config.oauth.redirectPath === "string" ? { redirectPath: config.oauth.redirectPath } : {}),
          ...(typeof config.oauth.scope === "string" ? { scope: config.oauth.scope } : {}),
        };
      }
    }
    return {
      name,
      scope,
      type: config.type === "sse" ? "sse" : "http",
      url: config.url,
      headers: Object.entries(headers).map(([key, value]) => ({ name: key, value: String(value) })),
      ...(oauth ? { oauth } : {}),
      ...(isolation ? { isolation } : {}),
      ...(protocolVersion ? { protocolVersion } : {}),
      ...(alwaysLoad !== undefined ? { alwaysLoad } : {}),
      ...(timeoutMs !== undefined ? { timeoutMs } : {}),
    };
  }
  return undefined;
}

function mergeSecretMap(existing, incoming, field) {
  const base = isPlainObject(existing) ? { ...existing } : {};
  if (incoming === undefined || incoming === null) {
    return Object.keys(base).length > 0 ? base : undefined;
  }
  if (!isPlainObject(incoming)) invalidParams(field, `${field} must be an object`);
  for (const [key, value] of Object.entries(incoming)) {
    if (typeof value !== "string") invalidParams(`${field}.${key}`, "value must be a string");
    if (isMaskedSecret(value)) {
      if (typeof base[key] === "string" && base[key].length > 0) continue;
      if (isSecretKey(key)) continue;
      continue;
    }
    base[key] = value;
  }
  return Object.keys(base).length > 0 ? base : undefined;
}

function mapBot(bot, runtime) {
  const status = runtime?.status ?? (bot.enabled === false ? "disabled" : undefined);
  const workspacePath = Array.isArray(bot.allowedWorkspaces)
    ? bot.allowedWorkspaces.find((item) => typeof item === "string" && item !== "*")
    : undefined;
  return {
    id: String(bot.id),
    name: String(bot.name ?? ""),
    provider: String(bot.provider ?? "webhook"),
    enabled: bot.enabled !== false,
    hasSecret: Boolean(bot.credentialRef || bot.webhookSecretRef),
    allowedWorkspaces: Array.isArray(bot.allowedWorkspaces)
      ? bot.allowedWorkspaces.map((item) => String(item))
      : ["*"],
    allowedCommands: isPlainObject(bot.allowedCommands) ? clone(bot.allowedCommands) : {},
    currentOptions: isPlainObject(bot.currentOptions) ? clone(bot.currentOptions) : {},
    replyMode:
      typeof bot.replyMode === "string" && bot.replyMode
        ? bot.replyMode
        : bot.provider === "feishu" || bot.provider === "lark"
          ? "streaming_card"
          : "assistant_changes",
    ...(typeof bot.webhookUrl === "string" && bot.webhookUrl ? { webhookUrl: bot.webhookUrl } : {}),
    ...(typeof bot.webhookAuthHeaderName === "string" && bot.webhookAuthHeaderName
      ? { webhookAuthHeaderName: bot.webhookAuthHeaderName }
      : {}),
    ...(typeof bot.feishuAppId === "string" && bot.feishuAppId ? { feishuAppId: bot.feishuAppId } : {}),
    ...(typeof bot.providerUserId === "string" && bot.providerUserId
      ? { providerUserId: bot.providerUserId }
      : {}),
    ...(typeof bot.displayName === "string" && bot.displayName ? { displayName: bot.displayName } : {}),
    ...(status ? { status: String(status) } : {}),
    ...(workspacePath ? { workspacePath } : {}),
  };
}

function extractErrorCodeFromMessage(message) {
  if (typeof message !== "string") return undefined;
  let digits = "";
  for (const ch of message) {
    if (ch >= "0" && ch <= "9") {
      digits += ch;
    } else {
      if (digits.length >= 7) return digits;
      digits = "";
    }
  }
  return digits.length >= 7 ? digits : undefined;
}

function mapBotRuntime(entry) {
  const safeMessage =
    typeof entry.message === "string" && entry.message
      ? sanitizeMessage(entry.message)
      : undefined;
  const errorCode =
    typeof entry.errorCode === "string" && entry.errorCode
      ? entry.errorCode
      : extractErrorCodeFromMessage(safeMessage ?? entry.message);
  const safeDeliveryError =
    typeof entry.deliveryError === "string" && entry.deliveryError
      ? sanitizeMessage(entry.deliveryError)
      : undefined;
  return {
    botId: String(entry.botId ?? ""),
    ...(typeof entry.provider === "string" && entry.provider ? { provider: entry.provider } : {}),
    status: typeof entry.status === "string" && entry.status ? entry.status : "unknown",
    ...(typeof entry.messageId === "string" && entry.messageId ? { messageId: entry.messageId } : {}),
    ...(safeMessage ? { message: safeMessage } : {}),
    ...(errorCode ? { errorCode } : {}),
    ...(safeDeliveryError ? { deliveryError: safeDeliveryError } : {}),
    ...(typeof entry.deliveryRetryId === "string" && entry.deliveryRetryId
      ? { deliveryRetryId: entry.deliveryRetryId }
      : {}),
    ...(typeof entry.lastUpdateAt === "number" ? { lastUpdateAt: entry.lastUpdateAt } : {}),
    ...(typeof entry.offset === "number" ? { offset: entry.offset } : {}),
  };
}

function mapBotWorkspaceRef(ref) {
  return {
    id: String(ref.id ?? ""),
    label: String(ref.label ?? ""),
    workspacePath: String(ref.workspacePath ?? ""),
    ...(typeof ref.workspaceIdentity === "string" && ref.workspaceIdentity
      ? { workspaceIdentity: ref.workspaceIdentity }
      : {}),
    ...(typeof ref.projectId === "string" && ref.projectId ? { projectId: ref.projectId } : {}),
    ...(typeof ref.hostId === "string" && ref.hostId ? { hostId: ref.hostId } : {}),
    ...(Array.isArray(ref.rootPaths) ? { rootPaths: ref.rootPaths.map(String) } : {}),
  };
}

function normalizeAllowedWorkspacesWithRefs(values, refs) {
  const raw = Array.isArray(values)
    ? values.map((item) => String(item).trim()).filter((item) => item.length > 0)
    : [];
  if (raw.length === 0 || raw.includes("*")) return ["*"];
  const workspaceRefs = Array.isArray(refs) ? refs : [];
  const normalized = raw.map((value) => {
    const exact = workspaceRefs.find((ref) => String(ref?.id ?? "") === value);
    if (exact) return String(exact.id);
    const candidates = workspaceRefs.filter(
      (ref) =>
        String(ref?.workspaceIdentity ?? "") === value ||
        (!ref?.workspaceIdentity &&
          Array.isArray(ref?.rootPaths) &&
          ref.rootPaths.map(String).includes(value)) ||
        String(ref?.workspacePath ?? "") === value,
    );
    return candidates.length === 1 ? String(candidates[0].id) : value;
  });
  return [...new Set(normalized)];
}

function mapBotGroupState(group) {
  if (!isPlainObject(group)) return undefined;
  const out = {};
  for (const key of ["chatId", "threadId", "name", "ownerId", "authorizationId"]) {
    if (typeof group[key] === "string" && group[key]) out[key] = group[key];
  }
  if (typeof group.enabled === "boolean") out.enabled = group.enabled;
  if (typeof group.historyEnabled === "boolean") out.historyEnabled = group.historyEnabled;
  if (typeof group.topicActive === "boolean") out.topicActive = group.topicActive;
  if (Array.isArray(group.taskIds)) out.taskIds = group.taskIds.map(String);
  if (isPlainObject(group.taskWorkspaces)) {
    out.taskWorkspaces = {};
    for (const [key, value] of Object.entries(group.taskWorkspaces)) {
      if (!isPlainObject(value)) continue;
      out.taskWorkspaces[key] = {
        workspacePath: String(value.workspacePath ?? ""),
        ...(typeof value.workspaceIdentity === "string" && value.workspaceIdentity
          ? { workspaceIdentity: value.workspaceIdentity }
          : {}),
      };
    }
  }
  if (isPlainObject(group.deliveries)) {
    out.deliveries = {};
    for (const [key, value] of Object.entries(group.deliveries)) {
      if (!isPlainObject(value)) continue;
      out.deliveries[key] = {
        ...(typeof value.id === "string" ? { id: value.id } : {}),
        ...(typeof value.taskId === "string" ? { taskId: value.taskId } : {}),
        ...(typeof value.threadId === "string" ? { threadId: value.threadId } : {}),
        ...(typeof value.sourceCommandId === "string" ? { sourceCommandId: value.sourceCommandId } : {}),
        ...(typeof value.providerMessageId === "string" ? { providerMessageId: value.providerMessageId } : {}),
        ...(typeof value.status === "string" ? { status: value.status } : {}),
        ...(typeof value.lastError === "string" ? { lastError: value.lastError } : {}),
        ...(typeof value.updatedAt === "number" ? { updatedAt: value.updatedAt } : {}),
      };
    }
  }
  if (isPlainObject(group.inputs)) {
    out.inputs = {};
    for (const [key, value] of Object.entries(group.inputs)) {
      if (!isPlainObject(value)) continue;
      let progress;
      if (typeof value.progress === "string") {
        progress = value.progress;
      } else if (isPlainObject(value.progress)) {
        const projected = {};
        if (typeof value.progress.status === "string" && value.progress.status) {
          projected.status = value.progress.status;
        }
        if (typeof value.progress.interruptionReason === "string" && value.progress.interruptionReason) {
          projected.interruptionReason = value.progress.interruptionReason;
        }
        if (typeof value.progress.cardMessageId === "string" && value.progress.cardMessageId) {
          projected.cardMessageId = value.progress.cardMessageId;
        }
        if (typeof value.progress.cardStatus === "string" && value.progress.cardStatus) {
          projected.cardStatus = value.progress.cardStatus;
        }
        if (Object.keys(projected).length > 0) progress = projected;
      }
      out.inputs[key] = {
        ...(typeof value.taskId === "string" ? { taskId: value.taskId } : {}),
        ...(typeof value.admission === "string" ? { admission: value.admission } : {}),
        ...(progress !== undefined ? { progress } : {}),
      };
    }
  }
  return Object.keys(out).length > 0 ? out : undefined;
}

function mapBotState(state) {
  const group = mapBotGroupState(state?.group);
  return {
    botId: String(state?.botId ?? ""),
    ...(typeof state?.weixinActivatedAt === "number" ? { weixinActivatedAt: state.weixinActivatedAt } : {}),
    ...(group ? { group } : {}),
  };
}

function hasOwn(object, key) {
  return Object.prototype.hasOwnProperty.call(object, key);
}

function assertSafeIdValue(value, field, { rejectAt = false } = {}) {
  if (typeof value !== "string") invalidParams(field, `${field} must be a string`);
  const trimmed = value.trim();
  if (!trimmed) invalidParams(field, `${field} must be non-empty`);
  if (
    trimmed.includes("..") ||
    trimmed.includes("/") ||
    trimmed.includes("\\") ||
    trimmed.includes("\0") ||
    (rejectAt && trimmed.includes("@"))
  ) {
    invalidParams(field, `${field} contains invalid path characters`);
  }
  for (const ch of trimmed) {
    const code = ch.codePointAt(0);
    if (code < 32 || code === 127) invalidParams(field, `${field} contains control characters`);
  }
  return trimmed;
}

function parseNonNegativeInt(value) {
  if (typeof value === "number" && Number.isInteger(value) && value >= 0) return value;
  if (typeof value === "string" && value.trim().length > 0) {
    let digits = true;
    for (const ch of value.trim()) {
      const code = ch.codePointAt(0);
      if (code < 48 || code > 57) { digits = false; break; }
    }
    if (digits) return Number(value.trim());
  }
  return undefined;
}

function parseCronRuleFallback(cronExpr, automation) {
  const parts = typeof cronExpr === "string" ? cronExpr.trim().split(/\s+/) : [];
  const minuteToken = parts[0] ?? "";
  const hourToken = parts[1] ?? "";
  const domToken = parts[2] ?? "*";
  const monthToken = parts[3] ?? "*";
  const dowToken = parts[4] ?? "*";
  let minute = 0;
  let hour = 9;
  let unit = "daily";
  let interval = 1;
  let daysOfWeek = [];
  let dayOfMonth = 1;
  let month = 1;
  if (minuteToken.startsWith("*/")) {
    unit = "minute";
    interval = parseNonNegativeInt(minuteToken.slice(2)) || 1;
  } else {
    const parsedMinute = parseNonNegativeInt(minuteToken);
    if (parsedMinute !== undefined && parsedMinute <= 59) minute = parsedMinute;
    if (hourToken === "*") {
      unit = "hourly";
    } else if (hourToken.startsWith("*/")) {
      unit = "hourly";
      interval = parseNonNegativeInt(hourToken.slice(2)) || 1;
    } else {
      const parsedHour = parseNonNegativeInt(hourToken);
      if (parsedHour !== undefined && parsedHour <= 23) hour = parsedHour;
      if (domToken.startsWith("*/")) {
        unit = "daily";
        interval = parseNonNegativeInt(domToken.slice(2)) || 1;
      } else if (dowToken !== "*") {
        unit = "weekly";
        if (dowToken === "1-5") daysOfWeek = [1, 2, 3, 4, 5];
        else {
          daysOfWeek = dowToken
            .split(",")
            .map((part) => parseNonNegativeInt(part.split("#")[0]))
            .filter((value) => typeof value === "number" && value >= 0 && value <= 6);
        }
      } else if (domToken !== "*" && monthToken === "*") {
        unit = "monthly";
        dayOfMonth = parseNonNegativeInt(domToken.split(",")[0]) || 1;
      } else if (monthToken !== "*") {
        unit = "yearly";
        month = parseNonNegativeInt(monthToken) || 1;
        dayOfMonth = parseNonNegativeInt(domToken) || 1;
      }
    }
  }
  const anchorAt = typeof automation.createdAt === "number" ? automation.createdAt : Date.now();
  return {
    unit,
    interval,
    hour,
    minute,
    anchorAt,
    ...(daysOfWeek.length > 0 ? { weekdays: daysOfWeek } : {}),
    ...(unit === "monthly" || unit === "yearly" ? { monthDays: [dayOfMonth] } : {}),
    ...(unit === "yearly" ? { months: [month] } : {}),
  };
}

function mapAutomationScheduleRule(automation) {
  const raw = isPlainObject(automation.scheduleRule)
    ? automation.scheduleRule
    : parseCronRuleFallback(automation.cronExpr, automation);
  const unit = ["minute", "hourly", "daily", "weekly", "monthly", "yearly"].includes(raw.unit)
    ? raw.unit
    : "daily";
  const interval = typeof raw.interval === "number" && raw.interval > 0 ? raw.interval : 1;
  const hour = typeof raw.hour === "number" ? raw.hour : 9;
  const minute = typeof raw.minute === "number" ? raw.minute : 0;
  const daysOfWeek = Array.isArray(raw.weekdays)
    ? raw.weekdays.filter((v) => typeof v === "number")
    : Array.isArray(raw.daysOfWeek)
      ? raw.daysOfWeek.filter((v) => typeof v === "number")
      : [];
  const dayOfMonth =
    Array.isArray(raw.monthDays) && typeof raw.monthDays[0] === "number"
      ? raw.monthDays[0]
      : typeof raw.dayOfMonth === "number"
        ? raw.dayOfMonth
        : 1;
  const month =
    Array.isArray(raw.months) && typeof raw.months[0] === "number"
      ? raw.months[0]
      : typeof raw.month === "number"
        ? raw.month
        : typeof raw.anchorAt === "number"
          ? new Date(raw.anchorAt).getMonth() + 1
          : 1;
  return {
    unit,
    interval,
    hour,
    minute,
    daysOfWeek,
    dayOfMonth,
    month,
    endDate: typeof automation.endAt === "number" ? automation.endAt : typeof raw.endDate === "number" ? raw.endDate : null,
    maxRuns: typeof automation.maxRuns === "number" ? automation.maxRuns : typeof raw.maxRuns === "number" ? raw.maxRuns : null,
    recurring: automation.recurring !== false && raw.recurring !== false,
  };
}

function mapAutomation(automation) {
  const cronExpr = typeof automation.cronExpr === "string" ? automation.cronExpr : undefined;
  return {
    id: String(automation.automationId),
    title: String(automation.title ?? ""),
    ...(typeof automation.prompt === "string" ? { prompt: automation.prompt } : {}),
    scheduleText: cronExpr,
    scheduleRule: mapAutomationScheduleRule(automation),
    ...(cronExpr !== undefined ? { cronExpr } : {}),
    enabled: automation.enabled === true,
    ...(typeof automation.mode === "string" && automation.mode ? { mode: automation.mode, permissionMode: automation.mode } : {}),
    ...(isPlainObject(automation.modelSelection) ? { modelSelection: clone(automation.modelSelection) } : {}),
    ...(typeof automation.lastRunAt === "number" ? { lastRunAt: automation.lastRunAt } : {}),
    ...(typeof automation.nextRunAt === "number" ? { nextRunAt: automation.nextRunAt } : {}),
    runCount: typeof automation.runCount === "number" ? automation.runCount : 0,
    ...(typeof automation.lifecycleStatus === "string" && automation.lifecycleStatus
      ? { status: automation.lifecycleStatus }
      : typeof automation.dispatchStatus === "string" && automation.dispatchStatus
        ? { status: automation.dispatchStatus }
        : {}),
    ...(typeof automation.dispatchStatus === "string" ? { dispatchStatus: automation.dispatchStatus } : {}),
    ...(typeof automation.lastError === "string" && automation.lastError ? { lastError: automation.lastError } : {}),
    ...(typeof automation.workspacePath === "string" ? { workspacePath: automation.workspacePath } : {}),
    ...(typeof automation.workspaceIdentity === "string" && automation.workspaceIdentity
      ? { workspaceIdentity: automation.workspaceIdentity }
      : {}),
    ...(typeof automation.createdAt === "number" ? { createdAt: automation.createdAt } : {}),
    ...(typeof automation.updatedAt === "number" ? { updatedAt: automation.updatedAt } : {}),
    ...(typeof automation.scheduleEditedByUser === "boolean"
      ? { scheduleEditedByUser: automation.scheduleEditedByUser }
      : {}),
  };
}

function mapAutomationRun(run) {
  const startedAt =
    typeof run.startedAt === "number"
      ? run.startedAt
      : typeof run.createdAt === "number"
        ? run.createdAt
        : typeof run.scheduledAt === "number"
          ? run.scheduledAt
          : undefined;
  const terminal =
    run.outcome === "succeeded" || run.outcome === "failed" || run.outcome === "stopped" ||
    run.dispatchStatus === "failed_to_dispatch" || run.dispatchStatus === "skipped";
  const finishedAt = terminal && typeof run.updatedAt === "number" ? run.updatedAt : undefined;
  return {
    id: String(run.runId ?? ""),
    ...(typeof run.runId === "string" ? { runId: run.runId } : {}),
    ...(typeof run.automationId === "string" ? { automationId: run.automationId } : {}),
    status:
      typeof run.outcome === "string" && run.outcome
        ? run.outcome
        : typeof run.dispatchStatus === "string" && run.dispatchStatus
          ? run.dispatchStatus
          : "unknown",
    ...(startedAt !== undefined ? { startedAt } : {}),
    ...(finishedAt !== undefined ? { finishedAt } : {}),
    ...(typeof startedAt === "number" && typeof finishedAt === "number" && finishedAt >= startedAt
      ? { durationMs: finishedAt - startedAt }
      : {}),
    ...(typeof run.sessionId === "string" && run.sessionId ? { sessionId: run.sessionId } : {}),
    ...(typeof run.error === "string" && run.error ? { error: run.error } : {}),
    ...(typeof run.trigger === "string" ? { trigger: run.trigger } : {}),
    ...(typeof run.dispatchStatus === "string" ? { dispatchStatus: run.dispatchStatus } : {}),
    ...(typeof run.outcome === "string" ? { outcome: run.outcome } : {}),
    ...(typeof run.attempts === "number" ? { attempts: run.attempts } : {}),
    ...(typeof run.createdAt === "number" ? { createdAt: run.createdAt } : {}),
    ...(typeof run.updatedAt === "number" ? { updatedAt: run.updatedAt } : {}),
  };
}

function normalizeAutomationRuleInput(input, existingRule) {
  if (!isPlainObject(input)) return undefined;
  const existing = isPlainObject(existingRule) ? existingRule : {};
  const unitRaw = typeof input.unit === "string" ? input.unit : existing.unit;
  const unit = ["minute", "hourly", "daily", "weekly", "monthly", "yearly"].includes(unitRaw)
    ? unitRaw
    : "daily";
  const interval =
    typeof input.interval === "number" && Number.isInteger(input.interval) && input.interval > 0
      ? input.interval
      : typeof existing.interval === "number" && existing.interval > 0
        ? existing.interval
        : 1;
  const hour =
    typeof input.hour === "number" && input.hour >= 0 && input.hour <= 23
      ? input.hour
      : typeof existing.hour === "number"
        ? existing.hour
        : 9;
  const minute =
    typeof input.minute === "number" && input.minute >= 0 && input.minute <= 59
      ? input.minute
      : typeof existing.minute === "number"
        ? existing.minute
        : 0;
  const weekdaysSource = Array.isArray(input.weekdays)
    ? input.weekdays
    : Array.isArray(input.daysOfWeek)
      ? input.daysOfWeek
      : Array.isArray(existing.weekdays)
        ? existing.weekdays
        : undefined;
  const weekdays = Array.isArray(weekdaysSource)
    ? weekdaysSource.filter((v) => typeof v === "number" && v >= 0 && v <= 6)
    : undefined;
  const monthDaysSource = Array.isArray(input.monthDays)
    ? input.monthDays
    : typeof input.dayOfMonth === "number"
      ? [input.dayOfMonth]
      : Array.isArray(existing.monthDays)
        ? existing.monthDays
        : undefined;
  const monthDays = Array.isArray(monthDaysSource)
    ? monthDaysSource.filter((v) => typeof v === "number" && v >= 1 && v <= 31)
    : undefined;
  const monthsSource = Array.isArray(input.months)
    ? input.months
    : typeof input.month === "number"
      ? [input.month]
      : Array.isArray(existing.months)
        ? existing.months
        : undefined;
  const months = Array.isArray(monthsSource)
    ? monthsSource.filter((v) => typeof v === "number" && v >= 1 && v <= 12)
    : undefined;
  const anchorAt =
    typeof input.anchorAt === "number" && Number.isInteger(input.anchorAt)
      ? input.anchorAt
      : typeof existing.anchorAt === "number"
        ? existing.anchorAt
        : Date.now();
  const monthlyMode =
    input.monthlyMode === "weekday" || input.monthlyMode === "date"
      ? input.monthlyMode
      : existing.monthlyMode === "weekday" || existing.monthlyMode === "date"
        ? existing.monthlyMode
        : undefined;
  return {
    unit,
    interval,
    hour,
    minute,
    anchorAt,
    ...(weekdays && weekdays.length > 0 ? { weekdays } : {}),
    ...(monthDays && monthDays.length > 0 ? { monthDays } : {}),
    ...(months && months.length > 0 ? { months } : {}),
    ...(monthlyMode ? { monthlyMode } : {}),
  };
}

function cronExprFromScheduleRule(rule) {
  if (!isPlainObject(rule)) return undefined;
  const minute = typeof rule.minute === "number" ? rule.minute : 0;
  const hour = typeof rule.hour === "number" ? rule.hour : 9;
  const interval = typeof rule.interval === "number" && rule.interval > 0 ? rule.interval : 1;
  const weekdays = Array.isArray(rule.weekdays) && rule.weekdays.length > 0 ? rule.weekdays.join(",") : "1";
  const monthDays = Array.isArray(rule.monthDays) && rule.monthDays.length > 0 ? rule.monthDays.join(",") : "1";
  const month = Array.isArray(rule.months) && rule.months[0] ? rule.months[0] : 1;
  switch (rule.unit) {
    case "minute":
      return interval <= 59 ? `*/${interval} * * * *` : "* * * * *";
    case "hourly":
      return interval > 1 && interval <= 24 ? `${minute} */${interval} * * *` : `${minute} * * * *`;
    case "daily":
      return interval > 1 && interval <= 31 ? `${minute} ${hour} */${interval} * *` : `${minute} ${hour} * * *`;
    case "weekly":
      return `${minute} ${hour} * * ${weekdays}`;
    case "monthly":
      return rule.monthlyMode === "weekday"
        ? `${minute} ${hour} * * ${weekdays.split(",")[0] || 1}#1`
        : `${minute} ${hour} ${monthDays} * *`;
    case "yearly":
      return `${minute} ${hour} ${monthDays} ${month} *`;
    default:
      return `${minute} ${hour} * * *`;
  }
}

function mapOffPeakTask(task) {
  if (!isPlainObject(task)) return undefined;
  return {
    id: String(task.offPeakTaskId ?? task.id ?? ""),
    title: String(task.title ?? ""),
    ...(typeof task.prompt === "string" ? { prompt: task.prompt } : {}),
    status: typeof task.status === "string" ? task.status : "queued",
    ...(typeof task.queuePosition === "number" ? { queuePosition: task.queuePosition } : {}),
    ...(typeof task.createdAt === "number"
      ? { createdAt: task.createdAt }
      : typeof task.queuedAt === "number"
        ? { createdAt: task.queuedAt }
        : {}),
    ...(typeof task.workspacePath === "string" ? { workspacePath: task.workspacePath } : {}),
    ...(typeof task.sessionId === "string" ? { sessionId: task.sessionId } : {}),
    ...(typeof task.sessionTitle === "string" ? { sessionTitle: task.sessionTitle } : {}),
    ...(typeof task.failureReason === "string" ? { failureReason: task.failureReason } : {}),
    ...(isPlainObject(task.modelSelectionIssue) ? { modelSelectionIssue: clone(task.modelSelectionIssue) } : {}),
    ...(isPlainObject(task.modelSelection) ? { modelSelection: clone(task.modelSelection) } : {}),
    ...(typeof task.permissionMode === "string" ? { permissionMode: task.permissionMode } : {}),
    ...(typeof task.startedAt === "number" ? { startedAt: task.startedAt } : {}),
    ...(typeof task.endedAt === "number" ? { endedAt: task.endedAt } : {}),
    ...(typeof task.updatedAt === "number" ? { updatedAt: task.updatedAt } : {}),
  };
}

function mapPluginComponentItem(item) {
  if (!isPlainObject(item)) return undefined;
  const name = typeof item.name === "string" ? item.name : "";
  if (!name) return undefined;
  return {
    name,
    ...(typeof item.description === "string" && item.description.length > 0
      ? { description: item.description }
      : {}),
  };
}

function mapPluginComponents(groups, componentTypes) {
  const components = { commands: [], skills: [], mcp: [], hooks: [], agents: [] };
  if (Array.isArray(groups)) {
    for (const group of groups) {
      if (!isPlainObject(group)) continue;
      const items = Array.isArray(group.items)
        ? group.items.map(mapPluginComponentItem).filter(Boolean)
        : [];
      const kind = String(group.kind ?? "");
      if (kind === "command") components.commands.push(...items);
      else if (kind === "skill") components.skills.push(...items);
      else if (kind === "mcp") components.mcp.push(...items);
      else if (kind === "hook") components.hooks.push(...items);
      else if (kind === "agent") components.agents.push(...items);
    }
  } else if (Array.isArray(componentTypes)) {
    for (const rawType of componentTypes) {
      const type = String(rawType ?? "").toLowerCase();
      if (type === "command" || type === "commands") components.commands.push({ name: "command" });
      else if (type === "skill" || type === "skills") components.skills.push({ name: "skill" });
      else if (type === "mcp") components.mcp.push({ name: "mcp" });
      else if (type === "hook" || type === "hooks") components.hooks.push({ name: "hook" });
      else if (type === "agent" || type === "agents") components.agents.push({ name: "agent" });
    }
  }
  return components;
}

function pluginComponentCounts(components) {
  return {
    commands: Array.isArray(components.commands) ? components.commands.length : 0,
    skills: Array.isArray(components.skills) ? components.skills.length : 0,
    mcp: Array.isArray(components.mcp) ? components.mcp.length : 0,
    hooks: Array.isArray(components.hooks) ? components.hooks.length : 0,
    agents: Array.isArray(components.agents) ? components.agents.length : 0,
  };
}

function sanitizePluginUserConfigSchema(input) {
  if (!isPlainObject(input)) return {};
  const out = {};
  for (const [key, option] of Object.entries(input)) {
    if (!isPlainObject(option)) continue;
    const sanitized = {};
    for (const field of ["type", "description", "required", "sensitive", "title", "label"]) {
      if (option[field] !== undefined) sanitized[field] = option[field];
    }
    if (option.default !== undefined && option.sensitive !== true) sanitized.default = option.default;
    if (sanitized.label === undefined && typeof sanitized.title === "string") {
      sanitized.label = sanitized.title;
    }
    out[key] = sanitized;
  }
  return out;
}

function sanitizePluginUserConfigValues(values, schema) {
  const out = {};
  if (isPlainObject(schema)) {
    for (const [key, option] of Object.entries(schema)) {
      if (!isPlainObject(option)) continue;
      if (option.sensitive === true) continue;
      if (option.default !== undefined) out[key] = clone(option.default);
    }
  }
  if (!isPlainObject(values)) return out;
  for (const [key, value] of Object.entries(values)) {
    if (isPlainObject(schema?.[key]) && schema[key].sensitive === true && value !== null && value !== undefined && value !== "") {
      out[key] = typeof value === "string" ? MASK : value;
    } else if (isPlainObject(schema?.[key]) && schema[key].sensitive === true) {
      out[key] = value;
    } else {
      out[key] = value;
    }
  }
  return out;
}

function extractPluginSourceUrl(source) {
  if (typeof source === "string") return source;
  if (!isPlainObject(source)) return "";
  if (typeof source.url === "string" && source.url) return source.url;
  if (typeof source.repo === "string" && source.repo) return `https://github.com/${source.repo}`;
  return "";
}

function mapPluginSource(marketplace) {
  const source = isPlainObject(marketplace?.source) ? marketplace.source : marketplace?.source;
  return {
    id: String(marketplace?.id ?? ""),
    name: String(marketplace?.name ?? marketplace?.id ?? ""),
    url: extractPluginSourceUrl(source),
    enabled: true,
    official: marketplace?.isOfficial === true,
    removable:
      marketplace?.isOfficial !== true &&
      marketplace?.id !== "claude-plugins-official" &&
      marketplace?.id !== "zcode-plugins-official",
    ...(typeof marketplace?.description === "string" && marketplace.description
      ? { description: marketplace.description }
      : {}),
    ...(typeof marketplace?.lastUpdated === "string" && marketplace.lastUpdated
      ? { lastUpdated: marketplace.lastUpdated }
      : {}),
    ...(typeof marketplace?.pluginCount === "number" ? { pluginCount: marketplace.pluginCount } : {}),
    ...(Array.isArray(marketplace?.featured) ? { featured: marketplace.featured.map(String) } : {}),
    ...(isPlainObject(marketplace?.refreshFailure)
      ? { refreshFailure: clone(marketplace.refreshFailure) }
      : {}),
    ...(isPlainObject(source) ? { source: clone(source) } : {}),
  };
}

function mapPluginDiagnostics(list, pluginId, pluginName) {
  if (!Array.isArray(list)) return [];
  return [
    ...new Set(
      list
        .filter((diag) => {
          if (!isPlainObject(diag)) return false;
          if (typeof diag.pluginId === "string" && diag.pluginId) {
            return diag.pluginId === pluginId || diag.pluginId === pluginName;
          }
          return false;
        })
        .map((diag) => String(diag.message ?? diag.code ?? ""))
        .filter((line) => line.length > 0),
    ),
  ];
}

function buildPluginProjection(input) {
  const {
    id,
    info,
    summary,
    marketplaceMap,
    diagnosticsAll,
    restorable,
    forcedInstalled,
  } = input;
  const listing = isPlainObject(summary?.listing)
    ? summary.listing
    : isPlainObject(info?.listing)
      ? info.listing
      : {};
  const marketplaceId = String(summary?.marketplace ?? info?.marketplace ?? "");
  const name = String(info?.name ?? summary?.name ?? id);
  const marketplace = marketplaceMap.get(marketplaceId);
  const featuredList = Array.isArray(marketplace?.featured) ? marketplace.featured.map(String) : [];
  const categoryRaw = typeof listing.category === "string" && listing.category.trim() ? listing.category.trim() : "other";
  const categories = [categoryRaw];
  const components = mapPluginComponents(info?.components, info ? undefined : summary?.componentTypes);
  const counts = pluginComponentCounts(components);
  const uiSurfaces = Array.isArray(info?.uiSurfaces) ? info.uiSurfaces : [];
  const componentTypes = Array.isArray(summary?.componentTypes) ? summary.componentTypes : [];
  const isUiApp = info ? uiSurfaces.length > 0 : componentTypes.includes("ui");
  const featured =
    featuredList.includes(name) ||
    featuredList.includes(id) ||
    (id.includes("@") && featuredList.includes(id.slice(0, id.lastIndexOf("@"))));
  const publisherType = typeof listing.publisherType === "string" ? listing.publisherType : undefined;
  const source =
    marketplaceId === "zcode-plugins-official"
      ? publisherType === "community"
        ? "community"
        : "official"
      : marketplaceId === "claude-plugins-official" || marketplaceId
        ? "personal"
        : info?.source === "builtin" || info?.source === "official"
          ? "official"
          : "personal";
  const permissions = Array.isArray(listing.extensionSummary?.grants)
    ? listing.extensionSummary.grants.map(String)
    : [];
  const userConfigSchema = sanitizePluginUserConfigSchema(info?.userConfig);
  const userConfig = sanitizePluginUserConfigValues(info?.configuredOptions, info?.userConfig);
  const examplePrompts = Array.isArray(listing.examplePrompts)
    ? listing.examplePrompts.map(String)
    : (() => {
        if (isPlainObject(listing.examplePromptsI18n)) {
          for (const locale of ["en-US", "zh-CN"]) {
            if (Array.isArray(listing.examplePromptsI18n[locale])) {
              return listing.examplePromptsI18n[locale].map(String);
            }
          }
          const first = Object.values(listing.examplePromptsI18n).find((v) => Array.isArray(v));
          if (Array.isArray(first)) return first.map(String);
        }
        return [];
      })();
  const displayName =
    (isPlainObject(listing.displayNameI18n) && typeof listing.displayNameI18n["en-US"] === "string" && listing.displayNameI18n["en-US"]) ||
    (typeof listing.displayName === "string" && listing.displayName) ||
    (typeof info?.displayName === "string" && info.displayName) ||
    name;
  const normalizedId = String(id);
  const installed = forcedInstalled === true || summary?.installed === true || info !== undefined && forcedInstalled !== false;
  const orphaned =
    Boolean(info) &&
    info.source === "cache" &&
    marketplaceMap.size > 0 &&
    !marketplaceMap.has(marketplaceId);
  return {
    id: normalizedId,
    name,
    displayName,
    ...(typeof info?.version === "string" && info.version
      ? { version: info.version }
      : typeof summary?.version === "string" && summary.version
        ? { version: summary.version }
        : {}),
    description: String(summary?.description ?? info?.description ?? ""),
    category: categoryRaw,
    categories,
    source,
    marketplaceId,
    ...(publisherType ? { publisherType } : {}),
    installed,
    updateAvailable:
      summary?.updateStatus === "update-available" || summary?.updateStatus === "version-changed",
    enabled: info ? info.enabled === true : summary?.enabled === true,
    ...(typeof summary?.scope === "string" && summary.scope
      ? { scope: summary.scope }
      : info?.rootSource || info?.enabledSource
        ? { scope: String(info.enabledSource ?? info.rootSource) }
        : {}),
    builtIn: info?.source === "builtin" || summary?.builtIn === true,
    trusted: info?.workspaceTrust ? info.workspaceTrust.state !== "pending" : true,
    isUiApp,
    featured,
    ...(typeof listing.icon === "string" && listing.icon
      ? { iconUrl: listing.icon }
      : typeof summary?.iconUrl === "string" && summary.iconUrl
        ? { iconUrl: summary.iconUrl }
        : {}),
    ...(typeof listing.heroImage === "string" && listing.heroImage ? { heroUrl: listing.heroImage } : {}),
    examplePrompts,
    components,
    componentCounts: counts,
    permissions,
    restorable: restorable === true,
    orphaned,
    ...(typeof info?.rootPath === "string" && info.rootPath ? { rootPath: info.rootPath } : {}),
    userConfig,
    userConfigSchema,
    diagnostics: mapPluginDiagnostics(diagnosticsAll, normalizedId, name),
    ...(typeof listing.author === "string" && listing.author
      ? { author: listing.author }
      : typeof info?.author === "string" && info.author
        ? { author: info.author }
        : {}),
    ...(typeof summary?.latestVersion === "string" && summary.latestVersion
      ? { latestVersion: summary.latestVersion }
      : {}),
    ...(typeof summary?.installedAt === "string" && summary.installedAt
      ? { installedAt: summary.installedAt }
      : {}),
    ...(typeof summary?.installPath === "string" && summary.installPath
      ? { installPath: summary.installPath }
      : {}),
    ...(typeof summary?.scope === "string" && summary.scope ? { scope: summary.scope } : {}),
    ...(typeof marketplace?.lastUpdated === "string" && marketplace.lastUpdated
      ? { lastUpdated: marketplace.lastUpdated }
      : typeof summary?.lastUpdated === "string" && summary.lastUpdated
        ? { lastUpdated: summary.lastUpdated }
        : {}),
    ...(Array.isArray(info?.hookDetails) ? { hookDetails: clone(info.hookDetails) } : {}),
    ...(uiSurfaces.length > 0 ? { uiSurfaces: clone(uiSurfaces) } : {}),
    ...(info?.packageStatus ? { packageStatus: info.packageStatus } : {}),
    ...(isPlainObject(info?.workspaceTrust) ? { workspaceTrust: clone(info.workspaceTrust) } : {}),
    ...(isPlainObject(info?.optionSources) ? { optionSources: clone(info.optionSources) } : {}),
  };
}

function mapPluginProjectionList({
  pluginInfos,
  overview,
  diagnosticsAll,
}) {
  const marketplaceMap = new Map(
    (Array.isArray(overview?.marketplaces) ? overview.marketplaces : [])
      .filter((item) => isPlainObject(item) && typeof item.id === "string")
      .map((item) => [item.id, item]),
  );
  const infoById = new Map(pluginInfos.map((info) => [String(info.id), info]));
  const restorableIds = new Set(
    (Array.isArray(overview?.restorableBuiltins) ? overview.restorableBuiltins : [])
      .map((item) => String(item?.id ?? ""))
      .filter(Boolean),
  );
  const installedSummaries = Array.isArray(overview?.installedPlugins) ? overview.installedPlugins : [];
  const installedMap = new Map(installedSummaries.map((item) => [String(item.id), item]));
  const installed = [];
  const seenInstalled = new Set();
  if (installedSummaries.length > 0) {
    for (const summary of installedSummaries) {
      const id = String(summary.id);
      const info = infoById.get(id);
      installed.push(
        buildPluginProjection({
          id,
          info,
          summary,
          marketplaceMap,
          diagnosticsAll,
          restorable: restorableIds.has(id),
          forcedInstalled: true,
        }),
      );
      seenInstalled.add(id);
    }
  }
  for (const info of pluginInfos) {
    const id = String(info.id);
    if (seenInstalled.has(id)) continue;
    if (info.packageStatus === "missing") continue;
    const summary = installedMap.get(id) ?? {
      id,
      name: info.name,
      marketplace: info.marketplace,
      description: info.description,
      version: info.version,
      installed: true,
      enabled: info.enabled === true,
      scope: info.rootSource ?? info.enabledSource ?? "user",
      listing: undefined,
    };
    installed.push(
      buildPluginProjection({
        id,
        info,
        summary,
        marketplaceMap,
        diagnosticsAll,
        restorable: restorableIds.has(id),
        forcedInstalled: true,
      }),
    );
    seenInstalled.add(id);
  }
  const catalog = [];
  for (const summary of Array.isArray(overview?.availablePlugins) ? overview.availablePlugins : []) {
    const id = String(summary.id);
    const info = infoById.get(id);
    catalog.push(
      buildPluginProjection({
        id,
        info,
        summary,
        marketplaceMap,
        diagnosticsAll,
        restorable: restorableIds.has(id),
        forcedInstalled: summary.installed === true || (info !== undefined && info.packageStatus !== "missing"),
      }),
    );
  }
  for (const summary of Array.isArray(overview?.restorableBuiltins) ? overview.restorableBuiltins : []) {
    const id = String(summary.id);
    if (catalog.some((item) => item.id === id) || installed.some((item) => item.id === id)) continue;
    const info = infoById.get(id);
    catalog.push(
      buildPluginProjection({
        id,
        info,
        summary,
        marketplaceMap,
        diagnosticsAll,
        restorable: true,
        forcedInstalled: false,
      }),
    );
  }
  const sources = Array.isArray(overview?.marketplaces)
    ? overview.marketplaces.map(mapPluginSource)
    : [];
  return { installed, catalog, sources, marketplaceMap };
}

function mapShareItem(item) {
  const now = Date.now();
  const status =
    item.status === "active" && typeof item.expires_at === "number" && item.expires_at > 0 && item.expires_at < now
      ? "expired"
      : item.status === "revoked"
        ? "revoked"
        : item.status === "expired"
          ? "expired"
          : "active";
  const createdAt = toIsoTime(item.created_at);
  const expiresAt = toIsoTime(item.expires_at);
  return {
    id: String(item.share_id),
    title: String(item.title ?? ""),
    status,
    visibility: typeof item.access_mode === "string" ? item.access_mode : undefined,
    importable: item.access_mode === "public_importable",
    ...(typeof item.share_code === "string" && item.share_code ? { code: item.share_code } : {}),
    ...(typeof item.share_url === "string" && item.share_url ? { url: item.share_url } : {}),
    ...(typeof item.access_mode === "string" ? { accessMode: item.access_mode } : {}),
    ...(typeof item.source_session_id === "string" && item.source_session_id
      ? { sourceSessionId: item.source_session_id }
      : {}),
    ...(typeof item.artifact_url_max_ttl_seconds === "number"
      ? { artifactUrlMaxTtlSeconds: item.artifact_url_max_ttl_seconds }
      : {}),
    ...(createdAt ? { createdAt } : {}),
    ...(expiresAt ? { expiresAt } : {}),
  };
}

function looksLikeUriScheme(value) {
  if (typeof value !== "string") return false;
  const colon = value.indexOf(":");
  if (colon <= 0) return false;
  const scheme = value.slice(0, colon);
  for (let i = 0; i < scheme.length; i += 1) {
    const ch = scheme[i];
    const code = ch.codePointAt(0);
    const alpha = (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
    if (i === 0) {
      if (!alpha) return false;
      continue;
    }
    const digit = code >= 48 && code <= 57;
    if (!alpha && !digit && ch !== "+" && ch !== "-" && ch !== ".") return false;
  }
  return true;
}

function parseShareCodeInput(raw) {
  if (typeof raw !== "string") invalidParams("urlOrCode", "urlOrCode must be a string");
  let value = raw.trim();
  if (!value) invalidParams("urlOrCode", "urlOrCode must be non-empty");
  if (value.startsWith("http://") || value.startsWith("https://")) {
    let parsed;
    try {
      parsed = new URL(value);
    } catch {
      invalidParams("urlOrCode", "urlOrCode is not a valid URL");
    }
    const segments = parsed.pathname.split("/").filter(Boolean);
    const shareIndex = segments.lastIndexOf("share");
    if (shareIndex >= 0 && segments[shareIndex + 1]) {
      try {
        value = decodeURIComponent(segments[shareIndex + 1]);
      } catch {
        invalidParams("urlOrCode", "urlOrCode contains an invalid share code");
      }
    } else {
      invalidParams("urlOrCode", "urlOrCode does not contain a share code");
    }
  } else if (value.startsWith("zcode://")) {
    let parsed;
    try {
      parsed = new URL(value);
    } catch {
      invalidParams("urlOrCode", "urlOrCode is not a valid URL");
    }
    const code = parsed.searchParams.get("code");
    if (!code) invalidParams("urlOrCode", "urlOrCode does not contain a share code");
    value = code;
  } else if (value.startsWith("/")) {
    const segments = value.split("/").filter(Boolean);
    const shareIndex = segments.lastIndexOf("share");
    if (shareIndex >= 0 && segments[shareIndex + 1]) {
      try {
        value = decodeURIComponent(segments[shareIndex + 1]);
      } catch {
        invalidParams("urlOrCode", "urlOrCode contains an invalid share code");
      }
    }
  } else if (looksLikeUriScheme(value)) {
    invalidParams("urlOrCode", "unsupported share link scheme");
  }
  value = value.trim();
  if (!value || value.length > 256) invalidParams("urlOrCode", "share code is invalid");
  if (looksLikeUriScheme(value)) invalidParams("urlOrCode", "share code is invalid");
  for (const ch of value) {
    const code = ch.codePointAt(0);
    if (code <= 32 || code === 127 || ch === "/" || ch === "\\" || value.includes("..")) {
      invalidParams("urlOrCode", "share code is invalid");
    }
  }
  if (value.includes("/") || value.includes("\\") || value.includes("..")) {
    invalidParams("urlOrCode", "share code is invalid");
  }
  return value;
}

function describeShareIssue(issue) {
  if (!isPlainObject(issue)) return "Share issue";
  if (typeof issue.message === "string" && issue.message.length > 0) return issue.message;
  const code = String(issue.code ?? "unknown");
  const parts = [];
  if (typeof issue.artifactDisplayName === "string" && issue.artifactDisplayName) {
    parts.push(issue.artifactDisplayName);
  }
  if (typeof issue.productTurnId === "string" && issue.productTurnId) {
    parts.push(issue.productTurnId);
  }
  if (typeof issue.turnOrdinal === "number") parts.push(`turn ${issue.turnOrdinal}`);
  return parts.length > 0 ? `${code}: ${parts.join(" ")}` : code;
}

function mapShareIssues(result) {
  const issues = [];
  const add = (list, severity) => {
    for (const issue of Array.isArray(list) ? list : []) {
      if (!isPlainObject(issue)) continue;
      issues.push({
        severity,
        code: String(issue.code ?? "unknown"),
        message: describeShareIssue(issue),
      });
    }
  };
  add(result?.blockingIssues, "error");
  add(result?.skippableWarnings, "warning");
  add(result?.deferredIssues, "warning");
  if (issues.length === 0) {
    for (const turn of Array.isArray(result?.turnResults) ? result.turnResults : []) {
      add(turn?.blockingIssues, "error");
      add(turn?.skippableWarnings, "warning");
      add(turn?.deferredIssues, "warning");
    }
  }
  return issues;
}

function mapSharePublishProgress(raw) {
  const phase = typeof raw?.phase === "string" && raw.phase ? raw.phase : "collecting";
  const total = typeof raw?.totalArtifacts === "number" ? raw.totalArtifacts : 0;
  const completed = typeof raw?.completedArtifacts === "number" ? raw.completedArtifacts : 0;
  let pct = 20;
  if (phase === "uploading") pct = 58;
  else if (phase === "checking") pct = 82;
  else if (phase === "complete") pct = 100;
  else pct = 20;
  return {
    pct: Math.max(0, Math.min(100, pct)),
    stage: phase,
    ...(phase === "uploading" && total > 0 ? { message: `${completed}/${total}` } : {}),
  };
}

function mapShareImportProgress(raw) {
  const phase = typeof raw?.phase === "string" && raw.phase ? raw.phase : "downloading";
  const total = typeof raw?.totalArtifacts === "number" ? raw.totalArtifacts : 0;
  const completed = typeof raw?.completedArtifacts === "number" ? raw.completedArtifacts : 0;
  let pct = 20;
  if (phase === "downloading") pct = 20;
  else if (phase === "installing") pct = 58;
  else if (phase === "committing") pct = 82;
  else if (phase === "complete") pct = 100;
  return {
    pct: Math.max(0, Math.min(100, pct)),
    stage: phase,
    ...(phase === "downloading" && total > 0 ? { message: `${completed}/${total}` } : {}),
  };
}

function encodeSettingsSyncCandidateId(candidate) {
  return `ss:${Buffer.from(JSON.stringify(candidate), "utf8").toString("base64url")}`;
}

function decodeSettingsSyncCandidateId(id) {
  if (typeof id !== "string" || !id.startsWith("ss:")) {
    invalidParams("ids", "invalid settings sync candidate id");
  }
  let parsed;
  try {
    parsed = JSON.parse(Buffer.from(id.slice(3), "base64url").toString("utf8"));
  } catch {
    invalidParams("ids", "invalid settings sync candidate id");
  }
  if (
    !isPlainObject(parsed) ||
    typeof parsed.agent !== "string" ||
    typeof parsed.category !== "string" ||
    typeof parsed.resourcePath !== "string"
  ) {
    invalidParams("ids", "invalid settings sync candidate id");
  }
  if (!["skills", "commands", "plugins", "mcpServers", "agents"].includes(parsed.category)) {
    invalidParams("ids", "unsupported settings sync candidate category");
  }
  return parsed;
}

function mapWorkflowArgs(args) {
  if (Array.isArray(args)) {
    return args
      .map((item) => {
        if (!isPlainObject(item)) return undefined;
        const name = typeof item.name === "string" ? item.name.trim() : "";
        if (!name) return undefined;
        const defaultValue = hasOwn(item, "defaultValue")
          ? item.defaultValue
          : hasOwn(item, "default")
            ? item.default
            : undefined;
        return {
          name,
          ...(typeof item.label === "string" && item.label ? { label: item.label } : {}),
          ...(typeof item.description === "string" && item.description
            ? { description: item.description }
            : {}),
          ...(typeof item.required === "boolean" ? { required: item.required } : {}),
          ...(defaultValue !== undefined ? { defaultValue } : {}),
        };
      })
      .filter(Boolean);
  }
  if (!isPlainObject(args)) return [];
  return Object.entries(args).map(([name, declaration]) => {
    const decl = isPlainObject(declaration) ? declaration : {};
    const defaultValue = hasOwn(decl, "default") ? decl.default : decl.defaultValue;
    return {
      name,
      ...(typeof decl.label === "string" && decl.label ? { label: decl.label } : {}),
      ...(typeof decl.description === "string" && decl.description
        ? { description: decl.description }
        : {}),
      ...(typeof decl.required === "boolean" ? { required: decl.required } : {}),
      ...(defaultValue !== undefined ? { defaultValue } : {}),
    };
  });
}

function mapWorkflowMetaArgs(args) {
  const out = {};
  if (Array.isArray(args)) {
    for (const item of args) {
      if (!isPlainObject(item)) continue;
      const name = typeof item.name === "string" ? item.name.trim() : "";
      if (!name) continue;
      const declaration = {};
      const defaultValue = hasOwn(item, "defaultValue")
        ? item.defaultValue
        : hasOwn(item, "default")
          ? item.default
          : undefined;
      let type = ["string", "number", "boolean", "json"].includes(item.type)
        ? item.type
        : undefined;
      if (!type) {
        if (typeof defaultValue === "number") type = "number";
        else if (typeof defaultValue === "boolean") type = "boolean";
        else if (defaultValue !== null && typeof defaultValue === "object") type = "json";
        else type = "string";
      }
      declaration.type = type;
      if (typeof item.description === "string" && item.description) declaration.description = item.description;
      if (typeof item.required === "boolean") declaration.required = item.required;
      if (defaultValue !== undefined) declaration.default = defaultValue;
      out[name] = declaration;
    }
    return Object.keys(out).length > 0 ? out : undefined;
  }
  if (!isPlainObject(args)) return undefined;
  for (const [rawName, value] of Object.entries(args)) {
    const name = rawName.trim();
    if (!name) continue;
    if (!isPlainObject(value)) continue;
    const declaration = {};
    let type = ["string", "number", "boolean", "json"].includes(value.type)
      ? value.type
      : undefined;
    const defaultValue = hasOwn(value, "default") ? value.default : value.defaultValue;
    if (!type) {
      if (typeof defaultValue === "number") type = "number";
      else if (typeof defaultValue === "boolean") type = "boolean";
      else if (defaultValue !== null && typeof defaultValue === "object") type = "json";
      else type = "string";
    }
    declaration.type = type;
    if (typeof value.description === "string" && value.description) declaration.description = value.description;
    if (typeof value.required === "boolean") declaration.required = value.required;
    if (defaultValue !== undefined) declaration.default = defaultValue;
    out[name] = declaration;
  }
  return Object.keys(out).length > 0 ? out : undefined;
}

function normalizeWorkflowMetaInput(input, fallback = {}) {
  const raw = isPlainObject(input?.meta) ? input.meta : isPlainObject(input) ? input : {};
  const descriptionRaw =
    typeof raw.description === "string"
      ? raw.description.trim()
      : typeof fallback.description === "string"
        ? fallback.description.trim()
        : "";
  if (!descriptionRaw) invalidParams("payload.description", "workflow description is required");
  const whenRaw = raw.whenToUse !== undefined ? raw.whenToUse : raw.when_to_use;
  const whenToUse =
    typeof whenRaw === "string"
      ? whenRaw.trim()
      : typeof fallback.whenToUse === "string"
        ? fallback.whenToUse.trim()
        : undefined;
  const argsInput = raw.args !== undefined ? raw.args : fallback.args;
  const args = mapWorkflowMetaArgs(argsInput);
  return {
    description: descriptionRaw,
    ...(whenToUse ? { whenToUse } : {}),
    ...(args ? { args } : {}),
  };
}

function makeWorkflowId(scope, workspacePath, name) {
  return scope === "global"
    ? `global:${name}`
    : workspacePath
      ? `project:${workspacePath}:${name}`
      : `project:${name}`;
}

function mapWorkflowEntry(entry, script, workspacePath, updatedAt) {
  const scope = entry.scope === "global" ? "global" : "project";
  const args = mapWorkflowArgs(entry.args);
  const id = makeWorkflowId(scope, scope === "project" ? workspacePath : undefined, entry.name);
  return {
    id,
    name: String(entry.name),
    description: typeof entry.description === "string" ? entry.description : "",
    ...(typeof entry.whenToUse === "string" && entry.whenToUse ? { whenToUse: entry.whenToUse } : {}),
    scope,
    ...(scope === "project" && workspacePath ? { workspacePath } : {}),
    ...(typeof updatedAt === "number" ? { updatedAt } : {}),
    ...(typeof script === "string" && script.length > 0 ? { script } : {}),
    args,
  };
}

function mapWorkflowRun(run) {
  const id = String(run.runId ?? run.id ?? "");
  return {
    id,
    ...(typeof run.runId === "string" ? { runId: run.runId } : {}),
    ...(typeof run.name === "string" ? { name: run.name } : {}),
    status: typeof run.status === "string" ? run.status : "pending",
    ...(typeof run.stopReason === "string" ? { stopReason: run.stopReason } : {}),
    ...(typeof run.createdAt === "number" ? { createdAt: run.createdAt } : {}),
    ...(typeof run.updatedAt === "number" ? { updatedAt: run.updatedAt } : {}),
    ...(typeof run.spentTokens === "number" ? { spentTokens: run.spentTokens } : {}),
    ...(typeof run.parentSessionId === "string" && run.parentSessionId
      ? { parentSessionId: run.parentSessionId, sessionId: run.parentSessionId }
      : {}),
    ...(typeof run.toolCallId === "string" && run.toolCallId ? { toolCallId: run.toolCallId } : {}),
    ...(isPlainObject(run.args) ? { args: clone(run.args) } : {}),
    ...(typeof run.cwd === "string" && run.cwd ? { cwd: run.cwd } : {}),
    ...(Array.isArray(run.artifacts) ? { artifacts: clone(run.artifacts) } : {}),
  };
}

function toIsoTime(value) {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) return undefined;
  const ms = value < 1e12 ? value * 1000 : value;
  const date = new Date(ms);
  return Number.isNaN(date.getTime()) ? undefined : date.toISOString();
}

function automationCronExpr(payload) {
  const explicit = optString(payload, "cronExpr", { nonEmpty: true });
  if (explicit) return explicit;
  const rawInput =
    optString(payload, "scheduleText", { nonEmpty: true }) ?? optString(payload, "cron", { nonEmpty: true });
  if (!rawInput) return undefined;
  const raw = rawInput.trim();
  const fields = raw.split(/\s+/);
  if (fields.length === 5 && fields.every((field) => field.length > 0)) return fields.join(" ");
  if (raw.includes("*")) return raw;
  let hour = 9;
  let minute = 0;
  let hasTime = false;
  for (const token of fields) {
    if (!token.includes(":")) continue;
    const [hourText, minuteText] = token.split(":");
    const h = Number.parseInt(hourText, 10);
    const m = Number.parseInt(minuteText, 10);
    if (Number.isInteger(h) && h >= 0 && h <= 23 && Number.isInteger(m) && m >= 0 && m <= 59) {
      hour = h;
      minute = m;
      hasTime = true;
    }
  }
  const lower = raw.toLowerCase();
  if (lower.includes("every minute") || raw.includes("每分钟")) return "* * * * *";
  if (lower.includes("hourly") || raw.includes("每小时")) return `${minute} * * * *`;
  if (lower.includes("weekday") || raw.includes("工作日")) return `${minute} ${hour} * * 1-5`;
  if (lower.includes("weekly") || raw.includes("每周")) return `${minute} ${hour} * * 0`;
  if (lower.includes("monthly") || raw.includes("每月")) return `${minute} ${hour} 1 * *`;
  if (lower.includes("daily") || raw.includes("每天") || raw.includes("每日") || hasTime) {
    return `${minute} ${hour} * * *`;
  }
  return raw;
}

function mapWorkflowSummary(entry) {
  return {
    id: `${entry.scope === "global" ? "global" : "project"}:${entry.name}`,
    name: String(entry.name),
    ...(typeof entry.description === "string" && entry.description ? { description: entry.description } : {}),
    ...(entry.scope === "global" || entry.scope === "project" ? { scope: entry.scope } : {}),
    ...(entry.args !== undefined ? { args: mapWorkflowArgs(entry.args) } : { args: [] }),
  };
}

export async function handleM3Request(method, rawParams, ctx) {
  if (!M3_METHODS.has(method)) {
    throw new M3BridgeError("bridge.method_not_found", `Unknown method: ${method}`, { method });
  }
  const params = isPlainObject(rawParams) ? rawParams : {};
  const services = ctx?.services;
  const svcMod = ctx?.svcMod;
  const nodeMod = ctx?.nodeMod;

  const optional = (name) => {
    try {
      const descriptor = svcMod?.[name];
      if (!descriptor || !services) return null;
      if (typeof services.getOptional === "function") return services.getOptional(descriptor) ?? null;
      return typeof services.get === "function" ? services.get(descriptor) ?? null : null;
    } catch {
      return null;
    }
  };

  const unavailable = (reason = "service_unavailable") => ({ available: false, reason });

  const assertWorkspace = async (workspacePath, { allowMissing = false } = {}) => {
    const checked = await ctx.assertPathAllowed(workspacePath, { allowMissing });
    return checked.path;
  };

  const defaultWorkspace = async () => {
    try {
      if (typeof ctx.collectAllowedRoots === "function") {
        const roots = await ctx.collectAllowedRoots();
        if (Array.isArray(roots) && roots.length > 0) return roots[0];
      }
    } catch {
      /* fall through */
    }
    return resolve(process.env.HOME || process.cwd());
  };

  const normalizeAllowedWorkspacesForBot = async (botsSvc, values) => {
    let refs = [];
    if (botsSvc && typeof botsSvc.listWorkspaceRefs === "function") {
      const listed = await botsSvc.listWorkspaceRefs();
      refs = Array.isArray(listed) ? listed : [];
    }
    return normalizeAllowedWorkspacesWithRefs(values, refs);
  };

  const resolveCodingPlanTarget = async (p, { requireIndividual = false } = {}) => {
    const providerSvc = optional("IProviderSettingsService");
    const preferred = optString(p, "preferredProviderId", { nonEmpty: true });
    if (!providerSvc) {
      const providerId = preferred ?? "account:zai-individual-coding-plan";
      const accountAccess = builtinCodingPlanAccountAccess(providerId);
      if (!accountAccess) {
        return { unavailable: true, error: "coding_plan_account_required" };
      }
      if (requireIndividual && accountAccess.planKind !== "individual-coding-plan") {
        return {
          provider: { providerId },
          view: null,
          accountAccess,
          unavailable: true,
          error: "coding_plan_credits_personal_account_required",
        };
      }
      return { provider: { providerId }, view: null, accountAccess, access: null };
    }
    const view = await providerSvc.getView();
    const providers = Array.isArray(view?.providers) ? view.providers : [];
    let provider;
    if (preferred !== undefined) {
      provider = providers.find((item) => item?.providerId === preferred);
      if (!provider) invalidParams("preferredProviderId", "provider not found");
    } else {
      const settingSvc = optional("ISettingService");
      const settings = settingSvc && typeof settingSvc.get === "function" ? await settingSvc.get() : null;
      const domain = resolveProviderDomain(settings, null);
      const other = domain === "zai" ? "bigmodel" : "zai";
      const orderedIds = [
        `account:${domain}-individual-coding-plan`,
        `account:${other}-individual-coding-plan`,
        `account:${domain}-team-coding-plan`,
        `account:${other}-team-coding-plan`,
        `account:${domain}-start-plan`,
        `account:${other}-start-plan`,
      ];
      for (const id of orderedIds) {
        const candidate = providers.find((item) => item?.providerId === id);
        if (candidate && resolveProviderInspectionAccess(candidate)) {
          provider = candidate;
          break;
        }
      }
    }
    if (!provider) return { unavailable: true };
    const access = resolveProviderInspectionAccess(provider);
    if (!access) return { provider, view, unavailable: true };
    let accountAccess;
    if (access.mode === "team-coding-plan") {
      const settingSvc = optional("ISettingService");
      const settings = settingSvc && typeof settingSvc.get === "function" ? await settingSvc.get() : null;
      const selection = settings?.providerFamilyConnectionSelections?.[access.accountType];
      if (
        isPlainObject(selection) &&
        selection.kind === "team-coding-plan" &&
        typeof selection.productId === "string" &&
        selection.productId.trim() &&
        typeof selection.organizationId === "string" &&
        selection.organizationId.trim() &&
        typeof selection.projectId === "string" &&
        selection.projectId.trim()
      ) {
        accountAccess = {
          type: "zhipu-account",
          family: access.accountType,
          planKind: "team-coding-plan",
          productId: selection.productId.trim(),
          organizationId: selection.organizationId.trim(),
          projectId: selection.projectId.trim(),
        };
      } else {
        accountAccess = {
          type: "zhipu-account",
          accountType: access.accountType,
          mode: access.mode,
          entitled: access.entitled,
        };
      }
    } else {
      accountAccess = {
        type: "zhipu-account",
        family: access.accountType,
        planKind: access.mode,
      };
    }
    if (requireIndividual && access.mode !== "individual-coding-plan") {
      return { provider, view, accountAccess, access, unavailable: true, error: "coding_plan_credits_personal_account_required" };
    }
    return { provider, view, accountAccess, access };
  };

  const resolveWorkspace = async (p, { field = "workspacePath", useDefault = true } = {}) => {
    const raw = optString(p, field, { nonEmpty: true });
    if (raw !== undefined) return assertWorkspace(raw, { allowMissing: false });
    if (useDefault) return defaultWorkspace();
    return undefined;
  };

  const resolveWorkspaceAllowMissing = async (p, { field = "workspacePath", useDefault = false } = {}) => {
    const raw = optString(p, field, { nonEmpty: true });
    if (raw !== undefined) return assertWorkspace(raw, { allowMissing: true });
    if (useDefault) return defaultWorkspace();
    return undefined;
  };

  const resolveIdentity = (p) => optString(p, "workspaceIdentity", { nonEmpty: false });

  const withIdentity = (workspacePath, workspaceIdentity, extra = {}) => ({
    workspacePath,
    ...(workspaceIdentity ? { workspaceIdentity } : {}),
    ...extra,
  });

  const registerActiveShareSecret = (value) => {
    if (typeof ctx?.registerShareSecret !== "function") return;
    if (typeof value !== "string" || value.length === 0) return;
    try {
      ctx.registerShareSecret(value);
    } catch {
      /* redaction registration must not break RPC handling */
    }
  };

  const subscribeShareProgress = (shareSvc, methodName, operationId, mapper) => {
    let dispose = null;
    let saw = false;
    let complete = false;
    let lastKey = null;
    const emitFn = ctx?.emit;
    const emitProgress = (mapped) => {
      if (!emitFn || !mapped) return;
      const key = `${mapped.pct}|${mapped.stage}`;
      if (key === lastKey) return;
      lastKey = key;
      if (mapped.stage === "complete" && mapped.pct >= 100) complete = true;
      try {
        emitFn("share.progress", mapped);
      } catch {
        /* event transport failure must not break the RPC */
      }
    };
    if (emitFn && shareSvc && typeof shareSvc[methodName] === "function") {
      try {
        const event = shareSvc[methodName](operationId);
        if (typeof event === "function") {
          const disposable = event((raw) => {
            const mapped = mapper(raw);
            saw = true;
            emitProgress(mapped);
          });
          if (disposable && typeof disposable.dispose === "function") {
            dispose = () => disposable.dispose();
          }
        }
      } catch {
        /* subscription unavailable; fallback progress still fires */
      }
    }
    return {
      saw: () => saw,
      emitStart: (stage) => {
        if (saw) return;
        emitProgress({ pct: 20, stage });
      },
      emitComplete: () => {
        if (complete) return;
        emitProgress({ pct: 100, stage: "complete" });
      },
      dispose: () => {
        if (!dispose) return;
        try {
          dispose();
        } catch {
          /* ignore */
        }
      },
    };
  };

  try {
    switch (method) {
      // ── A. System / Personalization / Workspace Ignore ─────────────────────
      case "system.info": {
        const systemSvc = optional("ISystemService");
        if (!systemSvc) return unavailable();
        const info = await systemSvc.info();
        let shells = [];
        if (typeof systemSvc.listIntegratedTerminalShells === "function") {
          try {
            const rawShells = await systemSvc.listIntegratedTerminalShells();
            if (Array.isArray(rawShells)) {
              shells = rawShells.map((shell) => ({
                id: String(shell.id ?? shell.path ?? shell.label ?? ""),
                label: String(shell.label ?? shell.id ?? shell.path ?? ""),
                path: String(shell.path ?? ""),
              }));
            }
          } catch {
            shells = [];
          }
        }
        let dataBaseDir;
        try {
          if (typeof nodeMod?.getDataBaseDir === "function") dataBaseDir = nodeMod.getDataBaseDir();
        } catch {
          /* optional */
        }
        let userAgentsDir;
        const subagentsSvc = optional("ISubagentsService");
        if (subagentsSvc && typeof subagentsSvc.getPrimaryUserAgentsDirectory === "function") {
          try {
            userAgentsDir = (await subagentsSvc.getPrimaryUserAgentsDirectory({ provider: "zai-api" }))?.path;
          } catch {
            /* optional */
          }
        }
        let userCommandsDir;
        const commandsSvc = optional("ICommandsService");
        if (commandsSvc && typeof commandsSvc.getPrimaryUserCommandsDirectory === "function") {
          try {
            userCommandsDir = (
              await commandsSvc.getPrimaryUserCommandsDirectory({ agentSource: "zcodeAgent" })
            )?.path;
          } catch {
            /* optional */
          }
        }
        let userMemoryDir;
        const memorySvc = optional("IMemoryService");
        if (memorySvc && typeof memorySvc.getUserMemoryDirectory === "function") {
          try {
            userMemoryDir = (await memorySvc.getUserMemoryDirectory())?.path;
          } catch {
            /* optional */
          }
        }
        return {
          available: true,
          platform: typeof info?.platform === "string" && info.platform ? info.platform : process.platform,
          arch: process.arch,
          hostname: hostname(),
          ...(typeof dataBaseDir === "string" ? { dataBaseDir } : {}),
          shells,
          ...(typeof userAgentsDir === "string" ? { userAgentsDir } : {}),
          ...(typeof userCommandsDir === "string" ? { userCommandsDir } : {}),
          ...(typeof userMemoryDir === "string" ? { userMemoryDir } : {}),
        };
      }
      case "system.updateDataBaseDir": {
        if (typeof params.path !== "string") invalidParams("path", "path must be a string");
        const rawPath = params.path.trim();
        if (!rawPath) return { ok: false, message: "Data directory path is required" };
        if (rawPath.includes("\u0000")) return { ok: false, message: "Data directory path is invalid" };
        if (!isAbsolute(rawPath)) return { ok: false, message: "Data directory must be an absolute path" };
        const pathSegments = rawPath.split("\\").join("/").split("/");
        if (pathSegments.some((segment) => segment === "..")) {
          return { ok: false, message: "Data directory path must not contain '..' segments" };
        }
        const settingSvc = optional("ISettingService");
        if (!settingSvc || typeof settingSvc.updateDataBaseDir !== "function") {
          return { ok: false, message: "Setting service is unavailable" };
        }
        try {
          await settingSvc.updateDataBaseDir(rawPath);
          return { ok: true };
        } catch (error) {
          return { ok: false, message: sanitizeMessage(error?.message ?? String(error)) };
        }
      }
      case "instructions.get": {
        const settingSvc = optional("ISettingService");
        if (!settingSvc) return unavailable();
        const result = await settingSvc.getUserInstructions();
        const maxBytes =
          typeof svcMod?.USER_INSTRUCTIONS_MAX_BYTES === "number"
            ? svcMod.USER_INSTRUCTIONS_MAX_BYTES
            : 102400;
        return {
          available: true,
          content: typeof result?.content === "string" ? result.content : "",
          maxBytes,
          ...(typeof result?.filePath === "string" ? { path: result.filePath } : {}),
        };
      }
      case "instructions.save": {
        const settingSvc = optional("ISettingService");
        if (!settingSvc) return unavailable();
        const content = reqString(params, "content", { nonEmpty: false });
        await settingSvc.saveUserInstructions(content);
        return { ok: true, bytes: Buffer.byteLength(content, "utf8") };
      }
      case "ignore.read": {
        const fileSvc = optional("IFileService");
        if (!fileSvc) return unavailable();
        const rawWorkspacePath = optString(params, "workspacePath", { nonEmpty: true });
        if (rawWorkspacePath === undefined) invalidParams("workspacePath", "workspacePath is required");
        const checked = await ctx.assertPathAllowed(rawWorkspacePath, { allowMissing: false });
        const workspacePath = checked.path;
        const realRoot =
          typeof checked.realPath === "string" && checked.realPath
            ? checked.realPath
            : await realpath(workspacePath);
        await assertWorkspaceIgnoreFilesSafe(realRoot);
        const result = await fileSvc.readWorkspaceFileSearchIgnore({ rootPath: workspacePath });
        return {
          available: true,
          content: typeof result?.content === "string" ? result.content : "",
          exists: result?.source === "file",
          path: join(workspacePath, ".zcodeignore"),
        };
      }
      case "ignore.write": {
        const fileSvc = optional("IFileService");
        if (!fileSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params, { useDefault: false });
        if (!workspacePath) invalidParams("workspacePath", "workspacePath is required");
        const content = reqString(params, "content", { nonEmpty: false });
        await fileSvc.writeWorkspaceFileSearchIgnore({ rootPath: workspacePath, content });
        return { ok: true };
      }
      case "ignore.transform": {
        const fileSvc = optional("IFileService");
        if (!fileSvc) return unavailable();
        const rawWorkspacePath = optString(params, "workspacePath", { nonEmpty: true });
        if (rawWorkspacePath === undefined) invalidParams("workspacePath", "workspacePath is required");
        const checked = await ctx.assertPathAllowed(rawWorkspacePath, { allowMissing: false });
        const workspacePath = checked.path;
        const realRoot =
          typeof checked.realPath === "string" && checked.realPath
            ? checked.realPath
            : await realpath(workspacePath);
        await assertWorkspaceIgnoreFilesSafe(realRoot);
        const action = reqEnum(params, "action", ["syncGitignore", "resetDefaults"]);
        const content = optString(params, "content", { nonEmpty: false });
        if (content !== undefined) {
          await fileSvc.writeWorkspaceFileSearchIgnore({ rootPath: workspacePath, content });
        }
        const transform = action === "syncGitignore" ? "sync-gitignore" : "reset-defaults";
        const result = await fileSvc.applyWorkspaceFileSearchIgnoreTransform({
          rootPath: workspacePath,
          transform,
        });
        return { ok: true, content: typeof result?.content === "string" ? result.content : "" };
      }
      case "cua.status": {
        const cuaSvc = optional("ICuaPermissionService");
        if (!cuaSvc || typeof cuaSvc.getStatus !== "function") return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const status = await cuaSvc.getStatus(workspacePath, workspaceIdentity);
        if (status && status.available === false) {
          return {
            available: false,
            supported: false,
            ...(typeof status.reason === "string" ? { error: status.reason } : {}),
          };
        }
        return {
          available: true,
          supported: true,
          ...(typeof status?.accessibility === "string" ? { accessibility: status.accessibility } : {}),
          ...(typeof status?.screenRecording === "string" ? { screenRecording: status.screenRecording } : {}),
          ...(typeof status?.reason === "string" && status.reason ? { error: status.reason } : {}),
          raw: redactDeep(status ?? {}),
        };
      }
      case "cua.restartHelper": {
        const cuaSvc = optional("ICuaPermissionService");
        if (!cuaSvc || typeof cuaSvc.restartHelper !== "function") {
          return { ok: false, message: "service_unavailable" };
        }
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const reason = optString(params, "reason", { nonEmpty: false });
        try {
          const result = await cuaSvc.restartHelper(
            workspacePath,
            workspaceIdentity,
            reason ? { reason } : undefined,
          );
          return {
            ok: result?.ok === true,
            ...(typeof result?.reason === "string" && result.reason ? { message: result.reason } : {}),
          };
        } catch (error) {
          return { ok: false, message: sanitizeMessage(error?.message ?? String(error)) };
        }
      }

      // ── B. Model Providers / BYOK ─────────────────────────────────────────
      case "providers.get": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const view = await providerSvc.getView();
        const settingSvc = optional("ISettingService");
        const settings =
          settingSvc && typeof settingSvc.get === "function" ? await settingSvc.get() : null;
        const oauthSvc = optional("IOAuthService");
        const availability =
          oauthSvc && typeof oauthSvc.getAccountAvailability === "function"
            ? await oauthSvc.getAccountAvailability()
            : null;
        return {
          available: true,
          domain: resolveProviderDomain(settings, availability),
          families: buildProviderFamilies(view, settings, availability),
          providers: (Array.isArray(view?.providers) ? view.providers : []).map(mapProvider),
          templates: (Array.isArray(view?.providerTemplates) ? view.providerTemplates : []).map(
            mapProviderTemplate,
          ),
          codingPlan: deriveCodingPlan(view),
        };
      }
      case "providers.createFromTemplate": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const templateId = reqString(params, "templateId", { nonEmpty: true });
        const locale = optString(params, "locale", { nonEmpty: false });
        try {
          const created = await providerSvc.createPersonalProvider({
            templateId,
            ...(locale ? { locale } : {}),
          });
          const providerId = String(created?.providerId ?? "");
          let view = created?.view;
          if (!view && typeof providerSvc.getView === "function") view = await providerSvc.getView();
          const providerRaw = (Array.isArray(view?.providers) ? view.providers : []).find(
            (item) => item?.providerId === providerId,
          );
          return {
            ok: true,
            ...(providerRaw ? { provider: mapProvider(providerRaw) } : {}),
          };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "providers.reorder": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const orderedIds = optStringArray(params, "orderedIds");
        if (orderedIds === undefined) invalidParams("orderedIds", "orderedIds must be an array of strings");
        if (orderedIds.some((id) => id.length === 0)) {
          invalidParams("orderedIds", "orderedIds must contain non-empty provider ids");
        }
        try {
          await providerSvc.reorderPersonalProviders(orderedIds);
          return { ok: true };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "providers.addModel": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const providerId = reqString(params, "providerId", { nonEmpty: true });
        const modelInput = optObject(params, "model");
        if (!modelInput) invalidParams("model", "model is required");
        const rawId = hasOwnField(modelInput, "id") ? modelInput.id : modelInput.modelId;
        if (typeof rawId !== "string" || rawId.trim().length === 0) {
          invalidParams("model.id", "model.id must be a non-empty string");
        }
        const modelId = rawId.trim();
        const requestedName =
          typeof modelInput.name === "string" && modelInput.name.trim().length > 0
            ? modelInput.name.trim()
            : undefined;
        try {
          const personalConfig = applyModelFormFields({}, modelInput);
          const view = await providerSvc.addPersonalModel(providerId, modelId, personalConfig, true);
          setModelDisplayName(providerId, modelId, requestedName);
          const providerRaw = (Array.isArray(view?.providers) ? view.providers : []).find(
            (item) => item?.providerId === providerId,
          );
          const modelRaw = (Array.isArray(providerRaw?.models) ? providerRaw.models : []).find(
            (item) => item?.modelId === modelId,
          );
          return {
            ok: true,
            ...(modelRaw ? { model: mapProviderModel(modelRaw, providerId) } : {}),
          };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "providers.updateModel": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const providerId = reqString(params, "providerId", { nonEmpty: true });
        const modelId = reqString(params, "modelId", { nonEmpty: true });
        const modelInput = optObject(params, "model");
        if (!modelInput) invalidParams("model", "model is required");
        try {
          const view = await providerSvc.getView();
          const providerRaw = (Array.isArray(view?.providers) ? view.providers : []).find(
            (item) => item?.providerId === providerId,
          );
          if (!providerRaw) invalidParams("providerId", "provider not found");
          const modelRaw = (Array.isArray(providerRaw.models) ? providerRaw.models : []).find(
            (item) => item?.modelId === modelId,
          );
          if (!modelRaw) invalidParams("modelId", "model not found");
          const baseConfig = isPlainObject(modelRaw.personalExactConfig)
            ? clone(modelRaw.personalExactConfig)
            : {};
          const personalConfig = applyModelFormFields(baseConfig, modelInput);
          const nextIdRaw = hasOwnField(modelInput, "id")
            ? modelInput.id
            : hasOwnField(modelInput, "modelId")
              ? modelInput.modelId
              : modelId;
          if (nextIdRaw === null || nextIdRaw === undefined) {
            invalidParams("model.id", "model.id must be a non-empty string");
          }
          if (typeof nextIdRaw !== "string" || nextIdRaw.trim().length === 0) {
            invalidParams("model.id", "model.id must be a non-empty string");
          }
          const nextModelId = nextIdRaw.trim();
          const previousName = getModelDisplayName(providerId, modelId);
          const hasNameField = hasOwnField(modelInput, "name");
          const requestedName = hasNameField
            ? typeof modelInput.name === "string" && modelInput.name.trim().length > 0
              ? modelInput.name.trim()
              : undefined
            : previousName;
          await providerSvc.savePersonalModelDraft({
            providerId,
            originalModelId: modelId,
            nextModelId,
            personalConfig,
            useRecommendedConfig: true,
            basedOnRevision: Number(view?.revision ?? 0),
          });
          if (nextModelId !== modelId) forgetModelDisplayName(providerId, modelId);
          setModelDisplayName(providerId, nextModelId, requestedName);
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "providers.deleteModel": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const providerId = reqString(params, "providerId", { nonEmpty: true });
        const modelId = reqString(params, "modelId", { nonEmpty: true });
        try {
          await providerSvc.deletePersonalModel(providerId, modelId);
          forgetModelDisplayName(providerId, modelId);
          return { ok: true };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "providers.setFamilySelection": {
        const settingSvc = optional("ISettingService");
        if (!settingSvc || typeof settingSvc.update !== "function") return unavailable();
        const familyIdRaw = reqString(params, "familyId", { nonEmpty: true });
        let familyId = familyIdRaw.trim();
        if (familyId === "zai-family") familyId = "zai";
        if (familyId === "bigmodel-family") familyId = "bigmodel";
        if (familyId !== "zai" && familyId !== "bigmodel") {
          invalidParams("familyId", "familyId must be zai or bigmodel");
        }
        const modeRaw = reqString(params, "mode", { nonEmpty: true });
        const normalizedMode = modeRaw.trim().toLowerCase();
        let selection;
        if (
          normalizedMode === "coding-plan" ||
          normalizedMode === "coding" ||
          normalizedMode === "coding_plan" ||
          normalizedMode === "individual" ||
          normalizedMode === "personal" ||
          normalizedMode === "individual-coding-plan"
        ) {
          selection = { kind: "individual-coding-plan" };
        } else if (
          normalizedMode === "start" ||
          normalizedMode === "start-plan" ||
          normalizedMode === "start_plan" ||
          normalizedMode === "trial"
        ) {
          selection = { kind: "start-plan" };
        } else if (
          normalizedMode === "team" ||
          normalizedMode === "team-plan" ||
          normalizedMode === "team_plan" ||
          normalizedMode === "team-coding-plan" ||
          normalizedMode === "enterprise" ||
          normalizedMode === "enterprise-plan"
        ) {
          const current = await settingSvc.get();
          const existingSelection = current?.providerFamilyConnectionSelections?.[familyId];
          const existingTeam =
            isPlainObject(existingSelection) && existingSelection.kind === "team-coding-plan"
              ? existingSelection
              : null;
          const productId =
            optString(params, "productId", { nonEmpty: true }) ??
            optString(params, "planId", { nonEmpty: true }) ??
            (typeof existingTeam?.productId === "string" && existingTeam.productId.trim()
              ? existingTeam.productId.trim()
              : "team-plan");
          const organizationId =
            optString(params, "organizationId", { nonEmpty: true }) ??
            (typeof existingTeam?.organizationId === "string" && existingTeam.organizationId.trim()
              ? existingTeam.organizationId.trim()
              : "default-organization");
          const projectId =
            optString(params, "projectId", { nonEmpty: true }) ??
            (typeof existingTeam?.projectId === "string" && existingTeam.projectId.trim()
              ? existingTeam.projectId.trim()
              : "default-project");
          selection = {
            kind: "team-coding-plan",
            productId: productId.trim(),
            organizationId: organizationId.trim(),
            projectId: projectId.trim(),
          };
        } else {
          invalidParams(
            "mode",
            "mode must be coding-plan, start-plan or team-plan",
          );
        }
        try {
          const current = await settingSvc.get();
          let expectedAccountSettings;
          if (params.expectedAccountSettings !== undefined) {
            if (!isPlainObject(params.expectedAccountSettings)) {
              invalidParams("expectedAccountSettings", "expectedAccountSettings must be an object");
            }
            expectedAccountSettings = params.expectedAccountSettings;
          } else {
            expectedAccountSettings = {
              providerFamilyDomain: current?.providerFamilyDomain,
              providerFamilyConnectionSelections: current?.providerFamilyConnectionSelections,
              providerFamilyDomainUpdatedAt: current?.providerFamilyDomainUpdatedAt ?? 0,
            };
          }
          const nextSelections = {
            ...(isPlainObject(current?.providerFamilyConnectionSelections)
              ? current.providerFamilyConnectionSelections
              : {}),
            [familyId]: selection,
          };
          const patch = {
            providerFamilyDomain: familyId,
            providerFamilyDomainUpdatedAt: Date.now(),
            providerFamilyDomainMigrated: true,
            providerFamilyConnectionSelections: nextSelections,
          };
          await settingSvc.update(patch, expectedAccountSettings);
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "providers.getCodingPlanCredits": {
        const usageSvc = optional("IUsageStatsService");
        if (!usageSvc || typeof usageSvc.getCodingPlanCredits !== "function") {
          return { available: false, error: "service_unavailable" };
        }
        const target = await resolveCodingPlanTarget(params, { requireIndividual: true });
        if (target.serviceUnavailable) {
          return { available: false, error: "service_unavailable" };
        }
        if (!target.provider || target.unavailable) {
          return {
            available: false,
            error: target.error ?? "coding_plan_credits_personal_account_required",
          };
        }
        try {
          const snapshot = await usageSvc.getCodingPlanCredits({
            preferredProviderId: String(target.provider.providerId),
            accountAccess: target.accountAccess,
          });
          return mapCodingPlanCreditsSnapshot(snapshot);
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "providers.saveCustom": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const id = optString(params, "id", { nonEmpty: true });
        const label = reqString(params, "label");
        const baseUrl = reqString(params, "baseUrl");
        const apiFormat = normalizeApiFormat(reqString(params, "apiFormat"));
        const apiKeyInput = optString(params, "apiKey", { nonEmpty: false });
        const enabled = optBool(params, "enabled");
        const modelsInput = optStringArray(params, "models");
        const headersInput = optObject(params, "headers");
        const view = await providerSvc.getView();
        const existing = id ? (view?.providers ?? []).find((p) => p.providerId === id) : undefined;
        if (id && !existing) invalidParams("id", "provider not found");
        if (existing && String(existing.providerId).startsWith("account:")) {
          invalidParams("id", "built-in account providers cannot be edited as custom providers");
        }
        const existingConfig = existing?.personalConfig ?? existing?.effectiveConfig ?? {};
        const existingAccess = existingConfig.access && isPlainObject(existingConfig.access) ? existingConfig.access : {};
        const existingKey =
          typeof existingAccess.apiKey === "string" && existingAccess.apiKey.length > 0
            ? existingAccess.apiKey
            : typeof existing?.personalConfig?.access?.apiKey === "string"
              ? existing.personalConfig.access.apiKey
              : typeof existing?.effectiveConfig?.access?.apiKey === "string"
                ? existing.effectiveConfig.access.apiKey
                : "";
        const hasNewApiKey = typeof apiKeyInput === "string" && !isMaskedSecret(apiKeyInput);
        const effectiveKey = hasNewApiKey ? apiKeyInput : existingKey;
        const access = { ...existingAccess, type: "api-key" };
        if (effectiveKey) access.apiKey = effectiveKey;
        else delete access.apiKey;
        const existingApi = existingConfig.api && isPlainObject(existingConfig.api) ? existingConfig.api : {};
        const effectiveHeaders = isPlainObject(existing?.effectiveConfig?.api?.headers)
          ? existing.effectiveConfig.api.headers
          : {};
        const personalHeaders = isPlainObject(existing?.personalConfig?.api?.headers)
          ? existing.personalConfig.api.headers
          : {};
        const existingHeaders = { ...effectiveHeaders, ...personalHeaders };
        const headerSecretValues = [];
        const api = { ...existingApi, type: apiFormat, baseUrl };
        if (headersInput !== undefined) {
          const nextHeaders = { ...existingHeaders };
          for (const [rawKey, rawValue] of Object.entries(headersInput)) {
            const key = rawKey.trim();
            if (!key) invalidParams("headers", "header names must be non-empty");
            if (typeof rawValue !== "string") {
              invalidParams("headers", `header ${key} value must be a string`);
            }
            if (rawValue.length > 0 && !isMaskedSecret(rawValue)) {
              nextHeaders[key] = rawValue;
              headerSecretValues.push(rawValue);
            } else if (
              typeof existingHeaders[key] === "string" &&
              existingHeaders[key].length > 0 &&
              !isMaskedSecret(existingHeaders[key])
            ) {
              nextHeaders[key] = existingHeaders[key];
            }
          }
          for (const value of Object.values(existingHeaders)) {
            if (typeof value === "string" && value.length > 0) headerSecretValues.push(value);
          }
          if (Object.keys(nextHeaders).length > 0) api.headers = nextHeaders;
          else delete api.headers;
        }
        const requestedModelsRaw =
          modelsInput !== undefined
            ? Array.from(new Set(modelsInput.map((m) => m.trim()).filter(Boolean)))
            : Array.isArray(existingConfig.personalModelIds)
              ? existingConfig.personalModelIds.map(String)
              : [];
        const builtinModelIds = new Set(
          (existing?.models ?? []).filter((model) => model.builtin === true).map((model) => model.modelId),
        );
        const requestedModels = requestedModelsRaw.filter((modelId) => !builtinModelIds.has(modelId));
        const existingPersonalIds = existing
          ? Array.isArray(existing.personalConfig?.personalModelIds)
            ? existing.personalConfig.personalModelIds.map(String)
            : (existing.models ?? []).filter((model) => model.builtin !== true).map((model) => model.modelId)
          : [];
        const secrets = [
          hasNewApiKey ? apiKeyInput : undefined,
          existingKey,
          ...headerSecretValues,
          ...(existing ? providerSecretValues(existing) : []),
        ].filter((v) => typeof v === "string" && v.length > 0);
        try {
          let providerId;
          let updatedView;
          if (!existing) {
            const initialConfig = {
              access,
              api,
              personalModelIds: [],
              modelOrder: [],
            };
            const created = await providerSvc.createPersonalProvider({
              providerName: label,
              initialConfig,
            });
            providerId = String(created.providerId);
            updatedView = created.view;
            for (const modelId of requestedModels) {
              updatedView = await providerSvc.addPersonalModel(providerId, modelId, { enabled: true }, true);
            }
            if (enabled === false) {
              updatedView = await providerSvc.savePersonalProviderOverlay(
                providerId,
                { group: "standard-personal", ...initialConfig },
                { providerName: label, enabled: false },
              );
            }
          } else {
            providerId = String(existing.providerId);
            const nextConfig = {
              ...clone(existingConfig),
              group: existingConfig.group ?? existing?.effectiveConfig?.group ?? "standard-personal",
              access,
              api,
              personalModelIds: requestedModels,
              modelOrder: requestedModels,
            };
            updatedView = await providerSvc.savePersonalProviderOverlay(providerId, nextConfig, {
              providerName: label,
              ...(existing.templateId ? { templateId: existing.templateId } : {}),
              ...(enabled !== undefined ? { enabled } : {}),
            });
            const desired = new Set(requestedModels);
            for (const modelId of existingPersonalIds) {
              if (!desired.has(modelId)) {
                updatedView = await providerSvc.deletePersonalModel(providerId, modelId);
              }
            }
            const existingSet = new Set(existingPersonalIds);
            for (const modelId of requestedModels) {
              if (!existingSet.has(modelId)) {
                updatedView = await providerSvc.addPersonalModel(providerId, modelId, { enabled: true }, true);
              }
            }
          }
          const finalView = updatedView ?? (await providerSvc.getView());
          const providerRaw = (finalView?.providers ?? []).find((p) => p.providerId === providerId);
          return { ok: true, ...(providerRaw ? { provider: mapProvider(providerRaw) } : {}) };
        } catch (error) {
          throw upstreamError(error, secrets);
        }
      }
      case "providers.setEnabled": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const providerId = reqString(params, "providerId");
        const enabled = reqBool(params, "enabled");
        const view = await providerSvc.getView();
        const provider = (view?.providers ?? []).find((p) => p.providerId === providerId);
        if (!provider) invalidParams("providerId", "provider not found");
        const metadata = {
          providerName: provider.providerName,
          ...(provider.templateId ? { templateId: provider.templateId } : {}),
          enabled,
        };
        if (String(provider.providerId).startsWith("account:")) {
          await providerSvc.savePersonalProviderOverlay(providerId, {}, metadata);
        } else {
          const config = provider.personalConfig ? clone(provider.personalConfig) : {};
          await providerSvc.savePersonalProviderOverlay(providerId, config, metadata);
        }
        return { ok: true };
      }
      case "providers.deleteCustom": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const providerId = reqString(params, "providerId");
        if (providerId.startsWith("account:")) {
          invalidParams("providerId", "built-in account providers cannot be deleted");
        }
        await providerSvc.deletePersonalProvider(providerId);
        return { ok: true };
      }
      case "providers.test": {
        const providerSvc = optional("IProviderSettingsService");
        if (!providerSvc) return unavailable();
        const providerId = reqString(params, "providerId");
        const modelIdInput = optString(params, "modelId", { nonEmpty: true });
        const baseUrlInput = optString(params, "baseUrl", { nonEmpty: true });
        if (baseUrlInput !== undefined && !isHttpOrHttpsUrl(baseUrlInput)) {
          invalidParams("baseUrl", "baseUrl must use an http:// or https:// URL");
        }
        const apiFormatInput = optString(params, "apiFormat", { nonEmpty: true });
        const apiKeyInput = optString(params, "apiKey", { nonEmpty: false });
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const hasNewApiKey = typeof apiKeyInput === "string" && !isMaskedSecret(apiKeyInput);
        const secrets = hasNewApiKey ? [apiKeyInput] : [];
        try {
          let view = await providerSvc.getView();
          let provider = (view?.providers ?? []).find((p) => p.providerId === providerId);
          if (!provider) return { ok: false, message: "provider not found" };
          const storedBaseUrl =
            (typeof provider.effectiveConfig?.api?.baseUrl === "string" &&
              provider.effectiveConfig.api.baseUrl) ||
            (typeof provider.personalConfig?.api?.baseUrl === "string" &&
              provider.personalConfig.api.baseUrl) ||
            "";
          if (baseUrlInput === undefined && storedBaseUrl && !isHttpOrHttpsUrl(storedBaseUrl)) {
            return { ok: false, message: "Provider baseUrl must use an http:// or https:// URL" };
          }
          secrets.push(...providerSecretValues(provider));
          if (
            (baseUrlInput !== undefined || apiFormatInput !== undefined || hasNewApiKey) &&
            !providerId.startsWith("account:")
          ) {
            const existingConfig = provider.personalConfig ?? provider.effectiveConfig ?? {};
            const existingKey =
              typeof existingConfig.access?.apiKey === "string" && existingConfig.access.apiKey
                ? existingConfig.access.apiKey
                : typeof provider.effectiveConfig?.access?.apiKey === "string"
                  ? provider.effectiveConfig.access.apiKey
                  : "";
            if (existingKey) secrets.push(existingKey);
            const effectiveKey = hasNewApiKey ? apiKeyInput : existingKey;
            const access = { ...(existingConfig.access ?? {}), type: "api-key" };
            if (effectiveKey) access.apiKey = effectiveKey;
            else delete access.apiKey;
            const api = {
              ...(existingConfig.api ?? {}),
              ...(apiFormatInput !== undefined ? { type: normalizeApiFormat(apiFormatInput) } : {}),
              ...(baseUrlInput !== undefined ? { baseUrl: baseUrlInput } : {}),
            };
            const nextConfig = {
              ...clone(existingConfig),
              group: existingConfig.group ?? provider.effectiveConfig?.group ?? "standard-personal",
              access,
              api,
            };
            view = await providerSvc.savePersonalProviderOverlay(providerId, nextConfig, {
              providerName: provider.providerName,
              ...(provider.templateId ? { templateId: provider.templateId } : {}),
            });
            provider = (view?.providers ?? []).find((p) => p.providerId === providerId) ?? provider;
          }
          const modelId = modelIdInput ?? provider.models?.[0]?.modelId;
          if (!modelId) return { ok: false, message: "no model available for testing" };
          const started = Date.now();
          const result = await Promise.race([
            providerSvc.testModelConnectivity({
              workspacePath,
              ...(workspaceIdentity ? { workspaceIdentity } : {}),
              providerId,
              modelId,
            }),
            new Promise((_, reject) => setTimeout(() => reject(new Error("connectivity test timed out")), 30000)),
          ]);
          const latencyMs = Math.max(0, Date.now() - started);
          if (result?.success === true) return { ok: true, latencyMs };
          return {
            ok: false,
            latencyMs,
            message: sanitizeMessage(result?.error?.message ?? "connectivity test failed", secrets),
          };
        } catch (error) {
          return { ok: false, message: sanitizeMessage(error?.message ?? String(error), secrets) };
        }
      }

      // ── C. Memory ─────────────────────────────────────────────────────────
      case "memory.load": {
        const memorySvc = optional("IMemoryService");
        if (!memorySvc) return unavailable();
        const directoryResult = await memorySvc.getUserMemoryDirectory();
        const loaded = await memorySvc.loadMemory({ workspacePath: "", agentId: "rune" });
        return {
          available: true,
          content: mapMemory(loaded?.memory).content,
          ...(typeof directoryResult?.path === "string" ? { directory: directoryResult.path } : {}),
        };
      }
      case "memory.save": {
        const memorySvc = optional("IMemoryService");
        if (!memorySvc) return unavailable();
        const content = reqString(params, "content", { nonEmpty: false });
        await memorySvc.saveMemory({
          workspacePath: "",
          agentId: "rune",
          config: { content, enabled: true },
        });
        return { ok: true };
      }
      case "memory.clear": {
        const memorySvc = optional("IMemoryService");
        if (!memorySvc) return unavailable();
        await memorySvc.clearMemory({ workspacePath: "", agentId: "rune" });
        return { ok: true };
      }
      case "memory.listProject": {
        const memorySvc = optional("IMemoryService");
        if (!memorySvc) return unavailable();
        const workspacePath = await resolveWorkspaceAllowMissing(params);
        void workspacePath;
        const workspaces = await memorySvc.listProjectMemories();
        const items = [];
        for (const workspace of Array.isArray(workspaces) ? workspaces : []) {
          for (const file of workspace.files ?? []) {
            items.push({
              path: `${workspace.id}/${file.name}`,
              name: String(file.name),
              scope: String(workspace.label ?? workspace.id),
              ...(typeof file.size === "number" ? { sizeBytes: file.size } : {}),
              ...(typeof file.updatedAt === "number" ? { updatedAt: file.updatedAt } : {}),
            });
          }
        }
        return { available: true, items };
      }
      case "memory.readProject": {
        const memorySvc = optional("IMemoryService");
        if (!memorySvc) return unavailable();
        const workspacePath = await resolveWorkspaceAllowMissing(params);
        void workspacePath;
        const path = reqString(params, "path");
        let workspaceId = optString(params, "workspaceId", { nonEmpty: true });
        let fileName = optString(params, "fileName", { nonEmpty: true });
        if (!workspaceId || !fileName) {
          const workspaces = await memorySvc.listProjectMemories();
          let matched = null;
          for (const workspace of Array.isArray(workspaces) ? workspaces : []) {
            for (const file of workspace.files ?? []) {
              if (file.path === path || `${workspace.id}/${file.name}` === path) {
                matched = { workspaceId: workspace.id, fileName: file.name };
                break;
              }
            }
            if (matched) break;
          }
          if (matched) {
            workspaceId = matched.workspaceId;
            fileName = matched.fileName;
          } else {
            const slash = path.indexOf("/");
            if (slash <= 0 || slash === path.length - 1) invalidParams("path", "invalid project memory path");
            workspaceId = path.slice(0, slash);
            fileName = path.slice(slash + 1);
          }
        }
        const result = await memorySvc.readProjectMemoryFile({ workspaceId, fileName });
        return {
          ok: true,
          content: typeof result?.content === "string" ? result.content : "",
          ...(typeof result?.updatedAt === "number" ? { updatedAt: result.updatedAt } : {}),
        };
      }

      // ── D. Subagents ──────────────────────────────────────────────────────
      case "subagents.list": {
        const subagentsSvc = optional("ISubagentsService");
        if (!subagentsSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const result = await subagentsSvc.list(
          withIdentity(workspacePath, workspaceIdentity, { provider: "zai-api" }),
        );
        const primary = Array.isArray(result?.agents) ? result.agents : [];
        const pluginAgents = Array.isArray(result?.pluginAgents) ? result.pluginAgents : [];
        const pluginList =
          pluginAgents.length > 0
            ? pluginAgents
            : primary.filter((agent) => agent?.source === "plugin");
        const seen = new Set();
        const combined = [];
        for (const agent of [...primary.filter((a) => a?.source !== "plugin"), ...pluginList]) {
          const id = String(agent?.id ?? "");
          if (!id || seen.has(id)) continue;
          seen.add(id);
          combined.push(agent);
        }
        return {
          available: true,
          agents: combined.map(mapSubagent),
          ...(isPlainObject(result?.capability) ? { capability: clone(result.capability) } : {}),
          ...(Array.isArray(result?.diagnostics) ? { diagnostics: clone(result.diagnostics) } : {}),
        };
      }
      case "subagents.setEnabled": {
        const subagentsSvc = optional("ISubagentsService");
        if (!subagentsSvc) return unavailable();
        const id = reqString(params, "id");
        const enabled = reqBool(params, "enabled");
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        if (rawWorkspace !== undefined) await assertWorkspace(rawWorkspace);
        await subagentsSvc.setEnabled({ agentId: id, enabled });
        return { ok: true };
      }
      case "subagents.save": {
        const subagentsSvc = optional("ISubagentsService");
        if (!subagentsSvc) return unavailable();
        const id = optString(params, "id", { nonEmpty: true });
        const name = reqString(params, "name");
        const description = optString(params, "description", { nonEmpty: false });
        const instructions = reqString(params, "instructions");
        const modelInput = optString(params, "model", { nonEmpty: false });
        const permissionMode = optEnum(params, "permissionMode", [
          "acceptEdits",
          "auto",
          "bypassPermissions",
          "default",
          "dontAsk",
          "plan",
        ]);
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        const workspacePath = rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : await defaultWorkspace();
        const workspaceIdentity = resolveIdentity(params);
        let existing = null;
        if (id) {
          const listed = await subagentsSvc.list(
            withIdentity(workspacePath, workspaceIdentity, { provider: "zai-api" }),
          );
          existing = (listed?.agents ?? []).find((agent) => agent.id === id);
          if (!existing) invalidParams("id", "subagent not found");
          if (existing.readOnly === true || existing.source !== "user") {
            invalidParams("id", "only user subagents can be edited");
          }
        }
        const providerSvc = optional("IProviderSettingsService");
        let providerView = null;
        if (modelInput !== undefined && modelInput.length > 0) {
          try {
            providerView = await providerSvc?.getView?.();
          } catch {
            providerView = null;
          }
        }
        const resolveSelection = (value, fallback) => {
          if (value === undefined) return fallback;
          if (value === null) return undefined;
          const text = String(value).trim();
          if (!text) return undefined;
          const slash = text.indexOf("/");
          if (slash > 0) {
            return { providerId: text.slice(0, slash), modelId: text.slice(slash + 1) };
          }
          const matched = (providerView?.providers ?? []).find((provider) =>
            (provider.models ?? []).some((model) => model.modelId === text),
          );
          return {
            providerId: matched?.providerId ?? fallback?.providerId ?? "zai-api",
            modelId: text,
          };
        };
        const parsedSelection =
          typeof modelInput === "string" && (modelInput.trim() === "follow-main" || modelInput.trim() === "followMain")
            ? undefined
            : parseSubagentModelSelectionInput(modelInput, providerView, existing?.modelSelection?.providerId ?? "zai-api") ??
              resolveSelection(modelInput, existing?.modelSelection);
        const modelSelection =
          parsedSelection === "follow-main" ? existing?.modelSelection : parsedSelection ?? existing?.modelSelection;
        const config = {
          name,
          description: description !== undefined && description.length > 0 ? description : existing?.description ?? name,
          systemPrompt: instructions,
          ...(modelSelection ? { modelSelection } : {}),
          ...(permissionMode !== undefined
            ? { permissionMode }
            : existing?.permissionMode
              ? { permissionMode: existing.permissionMode }
              : {}),
          ...(typeof params.color === "string" ? { color: params.color } : existing?.color ? { color: existing.color } : {}),
          ...(Array.isArray(params.tools)
            ? { tools: params.tools.map(String) }
            : Array.isArray(existing?.tools)
              ? { tools: existing.tools }
              : {}),
          ...(Array.isArray(params.disallowedTools)
            ? { disallowedTools: params.disallowedTools.map(String) }
            : Array.isArray(existing?.disallowedTools)
              ? { disallowedTools: existing.disallowedTools }
              : {}),
          ...(Array.isArray(params.skills)
            ? { skills: params.skills.map(String) }
            : Array.isArray(existing?.skills)
              ? { skills: existing.skills }
              : {}),
          ...(typeof params.injectAgentsMd === "boolean"
            ? { injectAgentsMd: params.injectAgentsMd }
            : typeof existing?.injectAgentsMd === "boolean"
              ? { injectAgentsMd: existing.injectAgentsMd }
              : {}),
          ...(typeof params.maxTurns === "number" ? { maxTurns: params.maxTurns } : typeof existing?.maxTurns === "number" ? { maxTurns: existing.maxTurns } : {}),
          ...(typeof params.background === "boolean" ? { background: params.background } : typeof existing?.background === "boolean" ? { background: existing.background } : {}),
          ...(Array.isArray(params.mcpServers) ? { mcpServers: clone(params.mcpServers) } : Array.isArray(existing?.mcpServers) ? { mcpServers: existing.mcpServers } : {}),
        };
        try {
          if (existing) {
            const scope = existing.scope === "workspace" ? "workspace" : "user";
            const result = await subagentsSvc.updateAgent({
              agentId: id,
              config,
              oldFilePath: existing.path,
              provider: "zai-api",
              scope,
              ...(scope === "workspace"
                ? withIdentity(workspacePath, workspaceIdentity)
                : {}),
            });
            return { ok: true, ...(result?.agent ? { agent: mapSubagent(result.agent) } : {}) };
          }
          const createScope = optEnum(params, "scope", ["user", "workspace"]) ?? "user";
          const result = await subagentsSvc.createAgent({
            config,
            provider: "zai-api",
            scope: createScope,
            ...(rawWorkspace !== undefined ? { workspacePath } : {}),
            ...(createScope === "workspace" ? withIdentity(workspacePath, workspaceIdentity) : {}),
          });
          return { ok: true, ...(result?.agent ? { agent: mapSubagent(result.agent) } : {}) };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "subagents.delete": {
        const subagentsSvc = optional("ISubagentsService");
        if (!subagentsSvc) return unavailable();
        const id = reqString(params, "id");
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const listed = await subagentsSvc.list(
          withIdentity(workspacePath, workspaceIdentity, { provider: "zai-api" }),
        );
        const existing = (listed?.agents ?? []).find((agent) => agent.id === id);
        if (!existing) invalidParams("id", "subagent not found");
        if (existing.readOnly === true || existing.source !== "user") {
          invalidParams("id", "only user subagents can be deleted");
        }
        await subagentsSvc.deleteAgent({ agentId: id, filePath: existing.path });
        return { ok: true };
      }
      case "subagents.setModelOverride": {
        const subagentsSvc = optional("ISubagentsService");
        if (!subagentsSvc) return unavailable();
        const idRaw = reqString(params, "id", { nonEmpty: true });
        const id = assertSafeIdValue(idRaw, "id");
        const source = reqEnum(params, "source", ["builtin", "plugin"]);
        const modelInput =
          params.model === undefined || params.model === null
            ? undefined
            : typeof params.model === "string" || isPlainObject(params.model)
              ? params.model
              : invalidParams("model", "model must be a string or object");
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        const workspacePath = rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : await defaultWorkspace();
        const workspaceIdentity = resolveIdentity(params);
        const providerSvc = optional("IProviderSettingsService");
        let providerView = null;
        if (modelInput !== undefined) {
          try {
            providerView = await providerSvc?.getView?.();
          } catch {
            providerView = null;
          }
        }
        let agent = null;
        try {
          const listed = await subagentsSvc.list(
            withIdentity(workspacePath, workspaceIdentity, { provider: "zai-api" }),
          );
          agent =
            (listed?.agents ?? []).find((item) => String(item.id) === id) ??
            (listed?.pluginAgents ?? []).find((item) => String(item.id) === id) ??
            (listed?.agents ?? []).find((item) => String(item.name).toLowerCase() === id.toLowerCase()) ??
            null;
        } catch {
          agent = null;
        }
        const parsedModel =
          modelInput === undefined
            ? undefined
            : parseSubagentModelSelectionInput(modelInput, providerView, agent?.modelSelection?.providerId ?? "zai-api");
        try {
          if (source === "builtin") {
            const agentName =
              agent?.name ??
              (id.toLowerCase() === "explore" || id.toLowerCase() === "explorer"
                ? "Explore"
                : id.toLowerCase() === "general-purpose"
                  ? "general-purpose"
                  : id.includes(":")
                    ? id.slice(id.lastIndexOf(":") + 1)
                    : id);
            if (parsedModel === "follow-main") {
              await subagentsSvc.setBuiltInModelOverride({ agentName, inheritParentModel: true });
            } else {
              await subagentsSvc.setBuiltInModelOverride({
                agentName,
                ...(parsedModel && isPlainObject(parsedModel) ? { modelSelection: parsedModel } : {}),
              });
            }
            return { ok: true };
          }
          const agentId = agent?.id ? String(agent.id) : id;
          if (parsedModel === "follow-main") {
            await subagentsSvc.setPluginAgentModelOverride({ agentId });
          } else {
            await subagentsSvc.setPluginAgentModelOverride({
              agentId,
              ...(parsedModel && isPlainObject(parsedModel) ? { modelSelection: parsedModel } : {}),
            });
          }
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }

      // ── E. Plugins & Plugin Store ─────────────────────────────────────────
      case "plugins.list": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const includeStore = optBool(params, "includeStore");
        const target = withIdentity(workspacePath, workspaceIdentity);
        try {
          const listResult = await pluginSvc.listPlugins(target);
          const pluginInfos = Array.isArray(listResult?.plugins) ? listResult.plugins : [];
          let overview = null;
          if (includeStore !== false) {
            overview = await pluginSvc.getPluginsOverview(target);
          }
          const diagnosticsAll = [
            ...(Array.isArray(listResult?.diagnostics) ? listResult.diagnostics : []),
            ...(Array.isArray(overview?.diagnostics) ? overview.diagnostics : []),
          ];
          const projected = mapPluginProjectionList({ pluginInfos, overview, diagnosticsAll });
          return {
            available: true,
            installed: projected.installed,
            catalog: includeStore === false ? [] : projected.catalog,
            sources: includeStore === false ? [] : projected.sources,
            diagnostics: diagnosticsAll.map((diag) => ({
              code: String(diag?.code ?? ""),
              message: String(diag?.message ?? ""),
              ...(diag?.severity ? { severity: diag.severity } : {}),
              ...(typeof diag?.pluginId === "string" ? { pluginId: diag.pluginId } : {}),
            })),
            ...(isPlainObject(overview?.capability) ? { capability: clone(overview.capability) } : {}),
          };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "plugins.describe": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const rawId = reqString(params, "pluginId", { nonEmpty: true });
        const pluginId = assertSafeIdValue(rawId, "pluginId");
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const target = withIdentity(workspacePath, workspaceIdentity);
        let listResult = null;
        let overview = null;
        try {
          listResult = await pluginSvc.listPlugins(target);
        } catch {
          listResult = null;
        }
        try {
          overview = await pluginSvc.getPluginsOverview(target);
        } catch {
          overview = null;
        }
        const pluginInfos = Array.isArray(listResult?.plugins) ? listResult.plugins : [];
        const diagnosticsAll = [
          ...(Array.isArray(listResult?.diagnostics) ? listResult.diagnostics : []),
          ...(Array.isArray(overview?.diagnostics) ? overview.diagnostics : []),
        ];
        const projected = mapPluginProjectionList({ pluginInfos, overview, diagnosticsAll });
        const allItems = [...projected.installed, ...projected.catalog];
        const findItem = () => {
          const exact = allItems.find((item) => item.id === pluginId);
          if (exact) return exact;
          const byName = pluginInfos.find((info) => String(info.name) === pluginId);
          if (byName) return allItems.find((item) => item.id === String(byName.id));
          return allItems.find((item) => item.name === pluginId);
        };
        let base = findItem();
        let pluginName;
        let marketplace;
        const at = pluginId.lastIndexOf("@");
        if (at > 0 && at < pluginId.length - 1) {
          pluginName = pluginId.slice(0, at);
          marketplace = pluginId.slice(at + 1);
        } else if (base) {
          pluginName = base.name;
          marketplace = base.marketplaceId;
        }
        if (!pluginName || !marketplace) invalidParams("pluginId", "plugin not found");
        assertSafeIdValue(pluginName, "pluginName");
        assertSafeIdValue(marketplace, "marketplace");
        try {
          const described = await pluginSvc.describePlugin(
            withIdentity(workspacePath, workspaceIdentity, { pluginName, marketplace }),
          );
          const components = Array.isArray(described?.components)
            ? mapPluginComponents(described.components)
            : clone(
                base?.components ?? {
                  commands: [],
                  skills: [],
                  mcp: [],
                  hooks: [],
                  agents: [],
                },
              );
          const counts = pluginComponentCounts(components);
          const metadata = isPlainObject(described?.metadata) ? described.metadata : {};
          const describedDiagnostics = Array.isArray(described?.diagnostics)
            ? described.diagnostics.map((diag) => String(diag?.message ?? diag?.code ?? "")).filter(Boolean)
            : [];
          const plugin = {
            ...(base ?? {
              id: pluginId,
              name: pluginName,
              displayName: pluginName,
              description: "",
              category: "other",
              categories: ["other"],
              source: marketplace === "zcode-plugins-official" ? "official" : "personal",
              marketplaceId: marketplace,
              installed: false,
              updateAvailable: false,
              builtIn: false,
              trusted: true,
              isUiApp: false,
              featured: false,
              examplePrompts: [],
              permissions: [],
              restorable: false,
              orphaned: false,
              userConfig: {},
              userConfigSchema: {},
              diagnostics: [],
            }),
            id: pluginId,
            name: base?.name ?? pluginName,
            marketplaceId: marketplace,
            ...(typeof metadata.version === "string" && metadata.version ? { version: metadata.version } : {}),
            ...(typeof metadata.author === "string" && metadata.author ? { author: metadata.author } : {}),
            ...(typeof metadata.authorUrl === "string" && metadata.authorUrl ? { authorUrl: metadata.authorUrl } : {}),
            ...(typeof metadata.homepage === "string" && metadata.homepage ? { homepage: metadata.homepage } : {}),
            components,
            componentCounts: counts,
            diagnostics: [...new Set([...(base?.diagnostics ?? []), ...describedDiagnostics])],
          };
          return { ok: true, plugin };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "plugins.sources": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const action = reqEnum(params, "action", ["list", "add", "remove", "refresh", "validate"]);
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const target = withIdentity(workspacePath, workspaceIdentity);
        const sourceId = optString(params, "sourceId", { nonEmpty: true });
        if (sourceId !== undefined) assertSafeIdValue(sourceId, "sourceId");
        const urlInput = optString(params, "url", { nonEmpty: true });
        const sourceInput = optString(params, "source", { nonEmpty: true });
        const nameInput = optString(params, "name", { nonEmpty: false });
        const overviewSources = async () => {
          try {
            const overview = await pluginSvc.getPluginsOverview(target);
            return Array.isArray(overview?.marketplaces)
              ? overview.marketplaces.map(mapPluginSource)
              : [];
          } catch {
            return undefined;
          }
        };
        const assertNoDiagnosticError = (result, fallbackMessage) => {
          const diagnostics = Array.isArray(result?.diagnostics) ? result.diagnostics : [];
          const failed = diagnostics.find((diag) => diag?.severity === "error");
          if (failed) throw upstreamError(new Error(String(failed.message ?? failed.code ?? fallbackMessage)));
          return diagnostics;
        };
        try {
          if (action === "list") {
            const overview = await pluginSvc.getPluginsOverview(target);
            const sources = Array.isArray(overview?.marketplaces)
              ? overview.marketplaces.map(mapPluginSource)
              : [];
            return { ok: true, sources };
          }
          if (action === "add") {
            if (urlInput === undefined && sourceInput === undefined) {
              invalidParams("url", "url is required");
            }
            const source = (urlInput ?? sourceInput).trim();
            if (!isHttpOrHttpsUrl(source)) {
              invalidParams("url", "marketplace source must use an http:// or https:// URL");
            }
            const result = await pluginSvc.addPluginMarketplace(
              withIdentity(workspacePath, workspaceIdentity, {
                source,
                operationId: randomUUID(),
              }),
            );
            const diagnostics = assertNoDiagnosticError(result, "marketplace add failed");
            let sources = Array.isArray(result?.marketplaces)
              ? result.marketplaces.map(mapPluginSource)
              : undefined;
            if (!sources) sources = await overviewSources();
            const message = diagnostics
              .map((diag) => String(diag?.message ?? diag?.code ?? ""))
              .filter(Boolean)
              .join("\n");
            return {
              ok: true,
              ...(sources !== undefined ? { sources } : {}),
              ...(message ? { message } : {}),
            };
          }
          if (action === "remove") {
            if (!sourceId) invalidParams("sourceId", "sourceId is required");
            const result = await pluginSvc.removePluginMarketplace(
              withIdentity(workspacePath, workspaceIdentity, { marketplace: sourceId }),
            );
            const diagnostics = assertNoDiagnosticError(result, "marketplace remove failed");
            let sources = Array.isArray(result?.marketplaces)
              ? result.marketplaces.map(mapPluginSource)
              : undefined;
            if (!sources) sources = await overviewSources();
            const message = diagnostics
              .map((diag) => String(diag?.message ?? diag?.code ?? ""))
              .filter(Boolean)
              .join("\n");
            return {
              ok: true,
              ...(sources !== undefined ? { sources } : {}),
              ...(message ? { message } : {}),
            };
          }
          if (action === "refresh") {
            const result = await pluginSvc.updatePluginMarketplace(
              withIdentity(workspacePath, workspaceIdentity, {
                ...(sourceId ? { marketplace: sourceId } : {}),
                operationId: randomUUID(),
              }),
            );
            const diagnostics = assertNoDiagnosticError(result, "marketplace refresh failed");
            let sources = Array.isArray(result?.marketplaces)
              ? result.marketplaces.map(mapPluginSource)
              : undefined;
            if (!sources) sources = await overviewSources();
            const message = diagnostics
              .map((diag) => String(diag?.message ?? diag?.code ?? ""))
              .filter(Boolean)
              .join("\n");
            return {
              ok: true,
              ...(sources !== undefined ? { sources } : {}),
              ...(message ? { message } : {}),
            };
          }
          const candidate = urlInput ?? sourceInput ?? sourceId ?? nameInput ?? "";
          if (!candidate.trim()) {
            return { ok: true, valid: false, message: "Marketplace source is empty" };
          }
          if (!isHttpOrHttpsUrl(candidate)) {
            return {
              ok: true,
              valid: false,
              message: "Marketplace source must use an http:// or https:// URL",
            };
          }
          const result = await pluginSvc.validatePlugin(
            withIdentity(workspacePath, workspaceIdentity, { source: candidate.trim() }),
          );
          const diagnostics = Array.isArray(result?.diagnostics) ? result.diagnostics : [];
          const message = diagnostics
            .map((diag) => String(diag?.message ?? diag?.code ?? ""))
            .filter(Boolean)
            .join("\n");
          return {
            ok: true,
            valid: result?.ok === true,
            ...(message
              ? { message }
              : { message: result?.ok === true ? "Marketplace source is valid" : "Marketplace source is not valid" }),
          };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "plugins.configure": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const rawId = reqString(params, "pluginId", { nonEmpty: true });
        const pluginId = assertSafeIdValue(rawId, "pluginId");
        const configInput = optObject(params, "config");
        const reset = optBool(params, "reset") === true;
        const scope = optEnum(params, "scope", ["user", "workspace"]);
        const clearKeys = optStringArray(params, "clearOptionKeys");
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const target = withIdentity(workspacePath, workspaceIdentity);
        const assertNoDiagnosticError = (result, fallbackMessage) => {
          const diagnostics = Array.isArray(result?.diagnostics) ? result.diagnostics : [];
          const failed = diagnostics.find((diag) => diag?.severity === "error");
          if (failed) throw upstreamError(new Error(String(failed.message ?? failed.code ?? fallbackMessage)));
          return diagnostics;
        };
        try {
          let info = null;
          try {
            const listResult = await pluginSvc.listPlugins(target);
            const infos = Array.isArray(listResult?.plugins) ? listResult.plugins : [];
            info = infos.find((item) => String(item.id) === pluginId || String(item.name) === pluginId) ?? null;
          } catch {
            info = null;
          }
          const schema = isPlainObject(info?.userConfig) ? info.userConfig : {};
          const secrets = [];
          if (reset) {
            const result = await pluginSvc.resetPluginConfig(
              withIdentity(workspacePath, workspaceIdentity, {
                pluginId,
                ...(scope ? { scope } : {}),
              }),
            );
            assertNoDiagnosticError(result, "plugin reset config failed");
            return { ok: true };
          }
          if (configInput !== undefined && !isPlainObject(configInput)) {
            invalidParams("config", "config must be an object");
          }
          const options = {};
          for (const [key, value] of Object.entries(configInput ?? {})) {
            const optionSchema = isPlainObject(schema[key]) ? schema[key] : undefined;
            const maskedValue =
              typeof value === "string" && value.length > 0 && isMaskedSecret(value);
            const emptyOrMissing = value === null || value === undefined || value === "";
            const maskedOrEmptySecret =
              (optionSchema?.sensitive === true && emptyOrMissing) || maskedValue;
            if (maskedOrEmptySecret) continue;
            if (value === undefined) continue;
            options[key] = value;
            if (
              typeof value === "string" &&
              value.length > 0 &&
              (optionSchema?.sensitive === true ||
                isSecretKey(key))
            ) {
              secrets.push(value);
            }
          }
          const clearOptionKeys = Array.isArray(clearKeys)
            ? clearKeys.filter((key) => typeof key === "string" && key.length > 0)
            : undefined;
          const result = await pluginSvc.configurePlugin(
            withIdentity(workspacePath, workspaceIdentity, {
              pluginId,
              options,
              ...(clearOptionKeys && clearOptionKeys.length > 0 ? { clearOptionKeys } : {}),
              ...(scope ? { scope } : {}),
            }),
          );
          assertNoDiagnosticError(result, "plugin configure failed");
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          const secretList = isPlainObject(configInput)
            ? Object.values(configInput).filter((v) => typeof v === "string" && v.length > 0)
            : [];
          throw upstreamError(error, secretList);
        }
      }
      case "plugins.setTrust": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const rawId = reqString(params, "pluginId", { nonEmpty: true });
        const pluginId = assertSafeIdValue(rawId, "pluginId");
        const workspacePath = await resolveWorkspace(params, { useDefault: false });
        if (!workspacePath) invalidParams("workspacePath", "workspacePath is required");
        const workspaceIdentity = resolveIdentity(params);
        const trusted = reqBool(params, "trusted");
        try {
          const listResult = await pluginSvc.listPlugins(
            withIdentity(workspacePath, workspaceIdentity),
          );
          const infos = Array.isArray(listResult?.plugins) ? listResult.plugins : [];
          const info = infos.find((item) => String(item.id) === pluginId || String(item.name) === pluginId);
          if (!info) invalidParams("pluginId", "plugin not found");
          const trust = isPlainObject(info.workspaceTrust) ? info.workspaceTrust : null;
          if (!trust || typeof trust.pluginRoot !== "string" || typeof trust.declarationDigest !== "string") {
            invalidParams("pluginId", "plugin has no workspace trust declaration");
          }
          const result = await pluginSvc.setWorkspacePluginTrust(
            withIdentity(workspacePath, workspaceIdentity, {
              pluginRoot: trust.pluginRoot,
              declarationDigest: trust.declarationDigest,
              trusted,
            }),
          );
          if (result && result.accepted === false) {
            throw upstreamError(new Error(result.reasonCode ?? "workspace plugin trust rejected"));
          }
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "plugins.setEnabled": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const pluginId = assertSafePluginId(reqString(params, "pluginId"), "pluginId");
        const enabled = reqBool(params, "enabled");
        const scope = optEnum(params, "scope", ["user", "workspace"]);
        try {
          await pluginSvc.setPluginEnabled(
            withIdentity(workspacePath, workspaceIdentity, {
              pluginId,
              enabled,
              ...(scope ? { scope } : {}),
            }),
          );
          return { ok: true };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "plugins.install": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const pluginId = assertSafePluginId(reqString(params, "pluginId"), "pluginId");
        const sourceId =
          optString(params, "sourceId", { nonEmpty: true }) ??
          optString(params, "marketplace", { nonEmpty: true });
        if (sourceId !== undefined) assertSafePluginId(sourceId, "sourceId");
        const scope = optEnum(params, "scope", ["user", "workspace"]);
        const identity = parsePluginIdentity(pluginId, sourceId);
        if (!identity.marketplace) {
          invalidParams("sourceId", "sourceId is required when pluginId has no marketplace");
        }
        assertSafePluginId(identity.pluginName, "pluginId");
        assertSafePluginId(
          identity.marketplace,
          sourceId !== undefined ? "sourceId" : "pluginId",
        );
        try {
          const result = await pluginSvc.installPlugin(
            withIdentity(workspacePath, workspaceIdentity, {
              pluginName: identity.pluginName,
              marketplace: identity.marketplace,
              ...(scope ? { scope } : {}),
            }),
          );
          const diagnostics = collectPluginMutationDiagnostics(result, "plugin install failed");
          return { ok: true, ...(diagnostics.length > 0 ? { diagnostics } : {}) };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "plugins.uninstall": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const pluginId = assertSafePluginId(reqString(params, "pluginId"), "pluginId");
        try {
          const result = await pluginSvc.uninstallPlugin(
            withIdentity(workspacePath, workspaceIdentity, { pluginId }),
          );
          const diagnostics = collectPluginMutationDiagnostics(result, "plugin uninstall failed");
          return { ok: true, ...(diagnostics.length > 0 ? { diagnostics } : {}) };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "plugins.update": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const pluginIdRaw = optString(params, "pluginId", { nonEmpty: true });
        const pluginId = pluginIdRaw !== undefined ? assertSafePluginId(pluginIdRaw, "pluginId") : undefined;
        const all = optBool(params, "all");
        if (!pluginId && all !== true) invalidParams("pluginId", "pluginId or all=true is required");
        const ids = [];
        if (pluginId) ids.push(pluginId);
        else {
          const target = withIdentity(workspacePath, workspaceIdentity);
          const overview = await pluginSvc.getPluginsOverview(target);
          for (const plugin of overview?.installedPlugins ?? []) {
            ids.push(assertSafePluginId(String(plugin.id), "pluginId"));
          }
        }
        try {
          const diagnostics = [];
          for (const id of ids) {
            const result = await pluginSvc.updatePlugin(
              withIdentity(workspacePath, workspaceIdentity, { pluginId: id }),
            );
            diagnostics.push(
              ...collectPluginMutationDiagnostics(result, `plugin update failed: ${id}`),
            );
          }
          return { ok: true, ...(diagnostics.length > 0 ? { diagnostics } : {}) };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "plugins.restoreBuiltin": {
        const pluginSvc = optional("IPluginManagementService");
        if (!pluginSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const pluginId = assertSafePluginId(reqString(params, "pluginId"), "pluginId");
        try {
          await pluginSvc.restoreBuiltinPlugin(
            withIdentity(workspacePath, workspaceIdentity, { pluginId }),
          );
          return { ok: true };
        } catch (error) {
          throw upstreamError(error);
        }
      }

      // ── F. MCP / Skills / Commands / Hooks ────────────────────────────────
      case "mcp.list": {
        const mcpSvc = optional("IMcpSyncService");
        if (!mcpSvc) return unavailable();
        const workspacePath = await resolveWorkspaceAllowMissing(params);
        const workspaceIdentity = resolveIdentity(params);
        const loaded = await mcpSvc.loadMcpFromUserDirectory(
          workspacePath ? { workspacePath } : undefined,
        );
        let statuses = {};
        if (workspacePath) {
          try {
            const statusResult = await mcpSvc.listWorkspaceMcpServerStatuses(
              withIdentity(workspacePath, workspaceIdentity, { mode: "status" }),
            );
            statuses = isPlainObject(statusResult?.statuses) ? statusResult.statuses : {};
          } catch {
            statuses = {};
          }
        }
        const findStatus = (name) => {
          if (isPlainObject(statuses[name])) return statuses[name];
          for (const [key, value] of Object.entries(statuses)) {
            if (key === name || key.endsWith(`:${name}`)) return value;
          }
          return undefined;
        };
        const servers = [];
        const seenNames = new Set();
        for (const record of loaded?.servers ?? []) {
          seenNames.add(record.name);
          servers.push(mapMcpServer(record, findStatus(record.name)));
        }
        for (const [key, entry] of Object.entries(statuses)) {
          if (!key.startsWith("plugin:")) continue;
          if (seenNames.has(key)) continue;
          const parts = key.split(":");
          const name = parts[parts.length - 1] || key;
          if (parts.some((part) => seenNames.has(part))) continue;
          servers.push({
            id: key,
            name,
            scope: "plugin",
            transport: entry?.transport === "http" ? "http" : entry?.transport === "sse" ? "sse" : "stdio",
            enabled: entry?.status !== "disabled",
            ...(typeof entry?.status === "string" ? { status: entry.status } : {}),
            trusted: entry?.workspaceTrust?.trusted !== false,
            hasSecrets: false,
          });
        }
        return { available: true, servers };
      }
      case "mcp.save": {
        const mcpSvc = optional("IMcpSyncService");
        if (!mcpSvc) return unavailable();
        const name = reqString(params, "name");
        const transport = reqEnum(params, "transport", ["stdio", "http", "sse"]);
        const scope = optEnum(params, "scope", ["user", "workspace"]) ?? "user";
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        const workspacePath = rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : undefined;
        if (scope === "workspace" && !workspacePath) invalidParams("workspacePath", "workspacePath is required for workspace scope");
        const existingLoaded = await mcpSvc.loadMcpFromUserDirectory(
          workspacePath ? { workspacePath } : undefined,
        );
        const existing = (existingLoaded?.servers ?? []).find(
          (record) => record.name === name && (record.scope === "workspace" ? "workspace" : "user") === scope,
        );
        const existingConfig = isPlainObject(existing?.config) ? clone(existing.config) : {};
        const next = { ...existingConfig };
        if (transport === "stdio") {
          const command =
            optString(params, "command", { nonEmpty: true }) ??
            (typeof next.command === "string" && next.command.length > 0 ? next.command : undefined);
          if (!command) invalidParams("command", "command is required for stdio transport");
          const args = optStringArray(params, "args") ?? (Array.isArray(next.args) ? next.args : []);
          const envInput = optObject(params, "env");
          const env = mergeSecretMap(extractMcpMap(next, ["env", "environment"]), envInput, "env");
          delete next.type;
          delete next.url;
          delete next.headers;
          delete next.http_headers;
          delete next.environment;
          next.command = command;
          next.args = args;
          if (env) next.env = env;
          else delete next.env;
        } else {
          const url =
            optString(params, "url", { nonEmpty: true }) ??
            (typeof next.url === "string" && next.url.length > 0 ? next.url : undefined);
          if (!url) invalidParams("url", "url is required for HTTP/SSE transport");
          const headersInput = optObject(params, "headers");
          const headers = mergeSecretMap(extractMcpMap(next, ["headers", "http_headers"]), headersInput, "headers");
          delete next.command;
          delete next.args;
          delete next.env;
          delete next.environment;
          delete next.http_headers;
          next.type = transport;
          next.url = url;
          if (headers) next.headers = headers;
          else delete next.headers;
        }
        const enabled = optBool(params, "enabled");
        if (enabled !== undefined) next.enabled = enabled;
        if (params.timeoutMs === null) delete next.timeoutMs;
        else {
          const timeoutMs = optNumber(params, "timeoutMs");
          if (timeoutMs !== undefined) {
            if (!Number.isInteger(timeoutMs) || timeoutMs <= 0) {
              invalidParams("timeoutMs", "timeoutMs must be a positive integer");
            }
            next.timeoutMs = timeoutMs;
          }
        }
        if (params.protocolVersion === null) delete next.protocolVersion;
        else {
          const protocolVersion = optEnum(params, "protocolVersion", ["legacy", "auto", "2026-07-28"]);
          if (protocolVersion !== undefined) next.protocolVersion = protocolVersion;
        }
        if (params.isolation === null) delete next.isolation;
        else {
          const isolation = optEnum(params, "isolation", ["session", "workspace"]);
          if (isolation !== undefined) next.isolation = isolation;
        }
        if (params.oauth === null) delete next.oauth;
        else if (isPlainObject(params.oauth)) next.oauth = clone(params.oauth);
        const secrets = [];
        const pushSecretValues = (obj) => {
          if (!isPlainObject(obj)) return;
          for (const value of Object.values(obj)) {
            if (typeof value === "string" && value.length > 0) secrets.push(value);
          }
        };
        pushSecretValues(params.env);
        pushSecretValues(params.headers);
        pushSecretValues(params.oauth);
        pushSecretValues(extractMcpMap(next, ["env", "environment"]));
        pushSecretValues(extractMcpMap(next, ["headers", "http_headers"]));
        pushSecretValues(next.oauth);
        try {
          await mcpSvc.saveMcpToUserDirectory({
            action: "upsert",
            source: "zcodeagentmcp",
            name,
            config: next,
            ...(scope === "workspace" && workspacePath ? { projectPath: workspacePath } : {}),
          });
          return { ok: true };
        } catch (error) {
          throw upstreamError(error, secrets);
        }
      }
      case "mcp.delete": {
        const mcpSvc = optional("IMcpSyncService");
        if (!mcpSvc) return unavailable();
        const name = reqString(params, "name");
        const scope = optEnum(params, "scope", ["user", "workspace"]) ?? "user";
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        const workspacePath = rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : undefined;
        if (scope === "workspace" && !workspacePath) invalidParams("workspacePath", "workspacePath is required for workspace scope");
        await mcpSvc.saveMcpToUserDirectory({
          action: "delete",
          source: "zcodeagentmcp",
          name,
          ...(scope === "workspace" && workspacePath ? { projectPath: workspacePath } : {}),
        });
        return { ok: true };
      }
      case "mcp.setTrust": {
        const workspacePath = await resolveWorkspace(params, { useDefault: false });
        if (!workspacePath) invalidParams("workspacePath", "workspacePath is required");
        const workspaceIdentity = resolveIdentity(params);
        const serverName = reqString(params, "serverName");
        const trusted = reqBool(params, "trusted");
        const mcpSvc = optional("IMcpSyncService");
        const agentSvc = ctx.rawAgent ?? ctx.agent;
        let statusResult = null;
        try {
          if (mcpSvc && typeof mcpSvc.listWorkspaceMcpServerStatuses === "function") {
            statusResult = await mcpSvc.listWorkspaceMcpServerStatuses(
              withIdentity(workspacePath, workspaceIdentity, { mode: "status" }),
            );
          } else if (agentSvc && typeof agentSvc.listMcpServerStatuses === "function") {
            statusResult = await agentSvc.listMcpServerStatuses(
              withIdentity(workspacePath, workspaceIdentity, { mode: "status" }),
            );
          }
        } catch (error) {
          throw upstreamError(error);
        }
        const statuses = isPlainObject(statusResult?.statuses) ? statusResult.statuses : {};
        let entry = statuses[serverName];
        if (!entry) {
          for (const [key, value] of Object.entries(statuses)) {
            if (key === serverName || key.endsWith(`:${serverName}`)) {
              entry = value;
              break;
            }
          }
        }
        const digest = entry?.workspaceTrust?.declarationDigest;
        if (typeof digest !== "string" || digest.length === 0) {
          let recordScope = null;
          try {
            if (mcpSvc && typeof mcpSvc.loadMcpFromUserDirectory === "function") {
              const loaded = await mcpSvc.loadMcpFromUserDirectory({ workspacePath });
              const record = (loaded?.servers ?? []).find((item) => item.name === serverName);
              if (record) recordScope = record.scope === "workspace" ? "workspace" : "user";
            }
          } catch {
            recordScope = null;
          }
          if (recordScope !== "workspace") return { ok: true };
          invalidParams("serverName", "workspace MCP trust declaration not found");
        }
        const trustFn =
          (mcpSvc && typeof mcpSvc.setWorkspaceMcpTrust === "function" ? mcpSvc.setWorkspaceMcpTrust.bind(mcpSvc) : null) ??
          (agentSvc && typeof agentSvc.setWorkspaceMcpTrust === "function" ? agentSvc.setWorkspaceMcpTrust.bind(agentSvc) : null);
        if (!trustFn) return { available: false, reason: "service_unavailable" };
        try {
          const result = await trustFn(
            withIdentity(workspacePath, workspaceIdentity, {
              serverName,
              declarationDigest: digest,
              trusted,
            }),
          );
          if (result && result.accepted === false) {
            throw upstreamError(new Error(result.reasonCode ?? "workspace MCP trust rejected"));
          }
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "mcp.oauth": {
        const mcpSvc = optional("IMcpSyncService");
        if (!mcpSvc) return unavailable();
        const action = reqEnum(params, "action", ["status", "start"]);
        const rawName = reqString(params, "serverName", { nonEmpty: true });
        const serverName = assertSafeIdValue(rawName, "serverName");
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const findEntry = (statuses) => {
          if (!isPlainObject(statuses)) return undefined;
          if (isPlainObject(statuses[serverName])) return statuses[serverName];
          for (const [key, value] of Object.entries(statuses)) {
            if (key === serverName || key.endsWith(`:${serverName}`) || key.endsWith(`/${serverName}`)) {
              return value;
            }
          }
          return undefined;
        };
        const mapOAuthStatus = (entry) => {
          const authorizationUrl = entry?.authorization?.authorizationUrl;
          const status = authorizationUrl
            ? "pending"
            : entry?.status === "connected"
              ? "authorized"
              : entry?.status === "connecting"
                ? "pending"
                : entry?.status === "failed"
                  ? "failed"
                  : entry?.status === "untrusted"
                    ? "untrusted"
                    : "not_authorized";
          return {
            status,
            ...(typeof authorizationUrl === "string" && authorizationUrl ? { authorizeUrl: authorizationUrl } : {}),
            ...(typeof entry?.failureKind === "string" ? { failureKind: entry.failureKind } : {}),
            ...(typeof entry?.error === "string"
              ? { error: redactSensitiveText(entry.error) }
              : {}),
          };
        };
        try {
          if (action === "status") {
            const result = await mcpSvc.listWorkspaceMcpServerStatuses(
              withIdentity(workspacePath, workspaceIdentity, { mode: "status" }),
            );
            const entry = findEntry(result?.statuses);
            if (!entry) {
              return { ok: true, status: "not_authorized" };
            }
            return { ok: true, ...mapOAuthStatus(entry) };
          }
          if (typeof mcpSvc.listWorkspaceMcpServerStatuses !== "function") {
            return { ok: false, message: "MCP status listing is unavailable" };
          }
          let protocolServer;
          if (typeof mcpSvc.loadMcpFromUserDirectory === "function") {
            const loaded = await mcpSvc.loadMcpFromUserDirectory(
              workspacePath ? { workspacePath } : undefined,
            );
            const record = (loaded?.servers ?? []).find(
              (item) => String(item.name) === serverName || String(item.id) === serverName,
            );
            if (!record) invalidParams("serverName", "MCP server not found");
            protocolServer = toMcpProtocolServer(record);
            if (!protocolServer) invalidParams("serverName", "MCP server configuration is unsupported");
          }
          const result = await mcpSvc.listWorkspaceMcpServerStatuses(
            withIdentity(workspacePath, workspaceIdentity, {
              mode: "connect",
              ...(protocolServer ? { mcpServers: [protocolServer] } : {}),
            }),
          );
          const entry = findEntry(result?.statuses);
          if (!entry) {
            return { ok: false, message: "MCP OAuth authorization did not start" };
          }
          return { ok: true, ...mapOAuthStatus(entry) };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "skills.list": {
        const skillsSvc = optional("ISkillsService");
        if (!skillsSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const result = await skillsSvc.list(
          withIdentity(workspacePath, workspaceIdentity),
        );
        const skills = (result?.skills ?? []).map((skill) => {
          const normalizedPath = String(skill.path ?? "").replaceAll("\\", "/");
          return {
            id: String(skill.id),
            name: String(skill.name ?? skill.id),
            description: typeof skill.description === "string" ? skill.description : "",
            source: typeof skill.scope === "string" ? skill.scope : undefined,
            scope: typeof skill.scope === "string" ? skill.scope : undefined,
            ...(typeof skill.pluginName === "string" ? { pluginName: skill.pluginName } : {}),
            enabled: skill.enabled === true,
            isCommon: normalizedPath.includes("/.zcode/skills/"),
            ...(typeof skill.path === "string" ? { path: skill.path } : {}),
          };
        });
        return { available: true, skills };
      }
      case "skills.setEnabled": {
        const skillsSvc = optional("ISkillsService");
        if (!skillsSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const id = reqString(params, "id");
        const enabled = reqBool(params, "enabled");
        const scope = optEnum(params, "scope", ["workspace", "user", "plugin"]);
        await skillsSvc.setEnabled(
          withIdentity(workspacePath, workspaceIdentity, {
            skillId: id,
            enabled,
            ...(scope ? { scope } : {}),
          }),
        );
        return { ok: true };
      }
      case "skills.delete": {
        const skillsSvc = optional("ISkillsService");
        if (!skillsSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const id = reqString(params, "id");
        await skillsSvc.deleteSkill(
          withIdentity(workspacePath, workspaceIdentity, { skillId: id }),
        );
        return { ok: true };
      }
      case "skills.setCommon": {
        const skillsSvc = optional("ISkillsService");
        if (!skillsSvc) return unavailable();
        const idRaw = reqString(params, "id", { nonEmpty: true });
        const id = assertSafeIdValue(idRaw, "id");
        const common = reqBool(params, "common");
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        try {
          if (common) {
            if (typeof skillsSvc.copyToCommon !== "function") return unavailable();
            await skillsSvc.copyToCommon(
              withIdentity(workspacePath, workspaceIdentity, { skillId: id }),
            );
          } else {
            if (typeof skillsSvc.removeFromCommon !== "function") return unavailable();
            await skillsSvc.removeFromCommon(
              withIdentity(workspacePath, workspaceIdentity, { skillId: id }),
            );
          }
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "commands.save": {
        const commandsSvc = optional("ICommandsService");
        if (!commandsSvc) return unavailable();
        const nameInput = reqString(params, "name");
        const bareName = validateCommandName(nameInput);
        if (!bareName) {
          invalidParams(
            "name",
            "name must be 1-64 ASCII letters, digits, '-' or '_' with an optional single leading '/'",
          );
        }
        const description = optString(params, "description", { nonEmpty: false });
        const argumentHint = optString(params, "argumentHint", { nonEmpty: false });
        const body = reqString(params, "body", { nonEmpty: false });
        const isUpdate = optBool(params, "isUpdate") === true;
        const dirInfo = await resolvePrimaryCommandsDir(commandsSvc);
        const listed = await commandsSvc.list({ agentSource: "zcodeAgent" });
        const userCommands = Array.isArray(listed?.userCommands)
          ? listed.userCommands
          : (listed?.commands ?? []).filter((command) => command.source === "user");
        const matches = userCommands.filter(
          (command) => normalizedCommandName(command?.name) === bareName,
        );
        let existing = null;
        for (const candidate of matches) {
          if (!candidate || typeof candidate.filePath !== "string") continue;
          try {
            await assertCommandTargetConfined(dirInfo, candidate.filePath);
            existing = candidate;
            break;
          } catch (error) {
            if (!(error && error.code === "zcode.path_outside_workspace")) throw error;
          }
        }
        const failBuiltin = () =>
          fail("bridge.invalid_params", "Built-in command cannot be modified", {
            issues: [{ path: "name", message: "Built-in command cannot be modified" }],
          });
        const isPresentationCommand = async () => {
          const sessionSvc = ctx.sessionSvc;
          if (!sessionSvc || typeof sessionSvc.readWorkspacePresentation !== "function") return false;
          try {
            const workspacePath = await defaultWorkspace();
            const presentation = await sessionSvc.readWorkspacePresentation({ workspacePath });
            return (presentation?.slashCommands ?? []).some(
              (command) => normalizedCommandName(command?.name) === bareName,
            );
          } catch {
            return false;
          }
        };
        if (BUILTIN_COMMAND_NAMES.has(bareName)) failBuiltin();
        if (isUpdate && !existing && matches.length > 0) {
          fail("zcode.path_outside_workspace", "Command target escapes user commands directory", {
            path: matches[0].filePath,
          });
        }
        if (isUpdate && !existing && (await isPresentationCommand())) failBuiltin();
        const config = {
          name: bareName,
          prompt: body,
          ...(description !== undefined ? { description } : {}),
          ...(argumentHint !== undefined ? { argumentHint } : {}),
        };
        try {
          let result;
          if (isUpdate && existing) {
            await assertCommandTargetConfined(dirInfo, existing.filePath);
            await assertCommandTargetConfined(dirInfo, join(dirInfo.dirPath, `${bareName}.md`));
            result = await commandsSvc.updateCommandFile({
              commandId: existing.id,
              config,
              oldFilePath: existing.filePath,
              agentSource: "zcodeAgent",
              storageLevel: "user",
            });
          } else {
            await assertCommandTargetConfined(dirInfo, join(dirInfo.dirPath, `${bareName}.md`));
            result = await commandsSvc.writeCommandFile({
              config,
              agentSource: "zcodeAgent",
              storageLevel: "user",
            });
          }
          if (result?.command?.filePath !== undefined) {
            await assertCommandTargetConfined(dirInfo, result.command.filePath);
          }
          return { ok: true, ...(result?.command ? { result: redactDeep(result.command) } : {}) };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "commands.delete": {
        const commandsSvc = optional("ICommandsService");
        if (!commandsSvc) return unavailable();
        const name = reqString(params, "name");
        const bareName = validateCommandName(name);
        if (!bareName) invalidParams("name", "invalid command name");
        const dirInfo = await resolvePrimaryCommandsDir(commandsSvc);
        const listed = await commandsSvc.list({ agentSource: "zcodeAgent" });
        const userCommands = Array.isArray(listed?.userCommands)
          ? listed.userCommands
          : (listed?.commands ?? []).filter((command) => command.source === "user");
        const matches = userCommands.filter(
          (command) => normalizedCommandName(command?.name) === bareName,
        );
        let existing = null;
        for (const candidate of matches) {
          if (!candidate || typeof candidate.filePath !== "string") continue;
          try {
            await assertCommandTargetConfined(dirInfo, candidate.filePath);
            existing = candidate;
            break;
          } catch (error) {
            if (!(error && error.code === "zcode.path_outside_workspace")) throw error;
          }
        }
        const failBuiltin = () =>
          fail("bridge.invalid_params", "Built-in command cannot be modified", {
            issues: [{ path: "name", message: "Built-in command cannot be modified" }],
          });
        if (BUILTIN_COMMAND_NAMES.has(bareName)) failBuiltin();
        if (!existing) {
          if (matches.length > 0) {
            fail("zcode.path_outside_workspace", "Command target escapes user commands directory", {
              path: matches[0].filePath,
            });
          }
          const sessionSvc = ctx.sessionSvc;
          if (sessionSvc && typeof sessionSvc.readWorkspacePresentation === "function") {
            let presentationFound = false;
            try {
              const workspacePath = await defaultWorkspace();
              const presentation = await sessionSvc.readWorkspacePresentation({ workspacePath });
              presentationFound = (presentation?.slashCommands ?? []).some(
                (command) => normalizedCommandName(command?.name) === bareName,
              );
            } catch {
              presentationFound = false;
            }
            if (presentationFound) failBuiltin();
          }
          invalidParams("name", "command not found");
        }
        await assertCommandTargetConfined(dirInfo, existing.filePath);
        try {
          await commandsSvc.deleteCommandFile({
            commandId: existing.id,
            filePath: existing.filePath,
            agentSource: "zcodeAgent",
          });
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "commands.setEnabled": {
        const commandsSvc = optional("ICommandsService");
        if (!commandsSvc) return unavailable();
        const name = reqString(params, "name");
        const enabled = reqBool(params, "enabled");
        const bareName = validateCommandName(name);
        if (!bareName) invalidParams("name", "invalid command name");
        const dirInfo = await resolvePrimaryCommandsDir(commandsSvc);
        const listed = await commandsSvc.list({ agentSource: "zcodeAgent" });
        const userCommands = Array.isArray(listed?.userCommands)
          ? listed.userCommands
          : (listed?.commands ?? []).filter((command) => command.source === "user");
        const matches = userCommands.filter(
          (command) => normalizedCommandName(command?.name) === bareName,
        );
        let existing = null;
        for (const candidate of matches) {
          if (!candidate || typeof candidate.filePath !== "string") continue;
          try {
            await assertCommandTargetConfined(dirInfo, candidate.filePath);
            existing = candidate;
            break;
          } catch (error) {
            if (!(error && error.code === "zcode.path_outside_workspace")) throw error;
          }
        }
        const failBuiltin = () =>
          fail("bridge.invalid_params", "Built-in command cannot be modified", {
            issues: [{ path: "name", message: "Built-in command cannot be modified" }],
          });
        if (BUILTIN_COMMAND_NAMES.has(bareName)) failBuiltin();
        if (!existing) {
          if (matches.length > 0) {
            fail("zcode.path_outside_workspace", "Command target escapes user commands directory", {
              path: matches[0].filePath,
            });
          }
          const sessionSvc = ctx.sessionSvc;
          if (sessionSvc && typeof sessionSvc.readWorkspacePresentation === "function") {
            let presentationFound = false;
            try {
              const workspacePath = await defaultWorkspace();
              const presentation = await sessionSvc.readWorkspacePresentation({ workspacePath });
              presentationFound = (presentation?.slashCommands ?? []).some(
                (command) => normalizedCommandName(command?.name) === bareName,
              );
            } catch {
              presentationFound = false;
            }
            if (presentationFound) failBuiltin();
          }
          invalidParams("name", "command not found");
        }
        await assertCommandTargetConfined(dirInfo, existing.filePath);
        try {
          await commandsSvc.setCommandEnabled({
            commandId: existing.id,
            filePath: existing.filePath,
            enabled,
            agentSource: "zcodeAgent",
          });
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "hooks.list": {
        const hooksSvc = optional("IHooksService");
        if (!hooksSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const result = await hooksSvc.loadHooks(
          withIdentity(workspacePath, workspaceIdentity, { scope: "all" }),
        );
        const hooks = (result?.hooks ?? []).map((hook) => {
          const scope =
            hook.location?.scope === "project"
              ? "workspace"
              : hook.location?.scope === "user"
                ? "user"
                : hook.workspaceHook
                  ? "workspace"
                  : undefined;
          const workspaceHook = hook.workspaceHook;
          return {
            id: String(hook.id),
            event: String(hook.event),
            ...(typeof hook.matcher === "string" && hook.matcher ? { matcher: hook.matcher } : {}),
            command: String(hook.command ?? ""),
            ...(scope ? { scope } : {}),
            enabled: hook.enabled === true,
            ...(workspaceHook
              ? { trusted: workspaceHook.trustState === "trusted_persistent" }
              : { trusted: true }),
            type: hook.type === "process" ? "process" : "command",
            ...(Array.isArray(hook.args) ? { args: hook.args.map(String) } : {}),
            ...(typeof hook.async === "boolean" ? { async: hook.async } : {}),
            ...(hook.shell === true || typeof hook.shell === "string" ? { shell: hook.shell } : {}),
            ...(typeof hook.statusMessage === "string" && hook.statusMessage
              ? { statusMessage: hook.statusMessage }
              : {}),
            ...(typeof hook.timeout === "number" ? { timeout: hook.timeout } : {}),
            ...(isPlainObject(hook.custom) ? { custom: clone(hook.custom) } : {}),
            ...(typeof hook.editable === "boolean" ? { editable: hook.editable } : {}),
            ...(isPlainObject(hook.configuredState) ? { configuredState: clone(hook.configuredState) } : {}),
            ...(isPlainObject(workspaceHook) ? { workspaceHook: clone(workspaceHook) } : {}),
          };
        });
        return { available: true, hooks };
      }
      case "hooks.save": {
        const hooksSvc = optional("IHooksService");
        if (!hooksSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params);
        const workspaceIdentity = resolveIdentity(params);
        const rawHooks = params.hooks;
        if (!Array.isArray(rawHooks)) invalidParams("hooks", "hooks must be an array");
        let existingHooks = [];
        try {
          const loaded = await hooksSvc.loadHooks(
            withIdentity(workspacePath, workspaceIdentity, { scope: "all" }),
          );
          existingHooks = Array.isArray(loaded?.hooks) ? loaded.hooks : [];
        } catch {
          existingHooks = [];
        }
        const existingById = new Map(existingHooks.map((hook) => [hook.id, hook]));
        const hooks = rawHooks.map((item, index) => {
          if (!isPlainObject(item)) invalidParams(`hooks[${index}]`, "hook must be an object");
          const event = reqString(item, "event");
          if (!VALID_HOOK_EVENTS.has(event)) {
            invalidParams(
              `hooks[${index}].event`,
              "event must be one of SessionStart, UserPromptSubmit, PreToolUse, PermissionRequest, PostToolUse, PostToolUseFailure, Stop",
            );
          }
          const command = reqString(item, "command");
          const id =
            typeof item.id === "string" && item.id.length > 0
              ? item.id
              : `hook-rune-${randomUUID().slice(0, 8)}-${index}`;
          const matcher = typeof item.matcher === "string" && item.matcher.length > 0 ? item.matcher : undefined;
          const existing = existingById.get(id);
          // 保留已有（尤其项目/工作区级）hook 的 location/configuredState/workspaceHook 等
          // 归属字段，同时允许本次保存更新全部可编辑字段，不能因归属不同丢字段。
          const type =
            item.type === "process"
              ? "process"
              : item.type === "command"
                ? "command"
                : existing?.type === "process"
                  ? "process"
                  : "command";
          const enabled =
            typeof item.enabled === "boolean"
              ? item.enabled
              : typeof existing?.enabled === "boolean"
                ? existing.enabled
                : true;
          const base = existing && isPlainObject(existing) ? clone(existing) : { id };
          const nextHook = {
            ...base,
            id,
            event,
            ...(matcher ? { matcher } : {}),
            type,
            command,
            enabled,
            editable: typeof base.editable === "boolean" ? base.editable : true,
          };
          if (!matcher) delete nextHook.matcher;
          if (hasOwn(item, "args") || !hasOwn(base, "args")) {
            if (Array.isArray(item.args)) {
              if (item.args.length > 0) nextHook.args = item.args.map(String);
              else delete nextHook.args;
            }
          }
          if (hasOwn(item, "async") || item.async === null) {
            if (typeof item.async === "boolean") nextHook.async = item.async;
            else delete nextHook.async;
          }
          if (hasOwn(item, "shell") || item.shell === null) {
            if (item.shell === true || (typeof item.shell === "string" && item.shell.length > 0)) {
              nextHook.shell = item.shell;
            } else {
              delete nextHook.shell;
            }
          }
          if (hasOwn(item, "statusMessage") || item.statusMessage === null) {
            if (typeof item.statusMessage === "string" && item.statusMessage.length > 0) {
              nextHook.statusMessage = item.statusMessage;
            } else {
              delete nextHook.statusMessage;
            }
          }
          if (hasOwn(item, "timeout") || item.timeout === null) {
            if (typeof item.timeout === "number" && Number.isFinite(item.timeout) && item.timeout > 0) {
              nextHook.timeout = item.timeout;
            } else {
              delete nextHook.timeout;
            }
          }
          if (hasOwn(item, "custom") || item.custom === null) {
            if (isPlainObject(item.custom)) nextHook.custom = clone(item.custom);
            else delete nextHook.custom;
          }
          return nextHook;
        });
        const scope = optEnum(params, "scope", ["all", "user"]);
        try {
          await hooksSvc.saveHooks(
            withIdentity(workspacePath, workspaceIdentity, {
              hooks,
              ...(scope ? { scope } : {}),
            }),
          );
          return { ok: true };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "hooks.setTrust": {
        const hooksSvc = optional("IHooksService");
        if (!hooksSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params, { useDefault: false });
        if (!workspacePath) invalidParams("workspacePath", "workspacePath is required");
        const workspaceIdentity = resolveIdentity(params);
        const hookId = optString(params, "hookId", { nonEmpty: true });
        const trusted = reqBool(params, "trusted");
        const loaded = await hooksSvc.loadHooks(
          withIdentity(workspacePath, workspaceIdentity, { scope: "all" }),
        );
        const matchedHooks = (loaded?.hooks ?? []).filter((hook) =>
          hookId ? hook.id === hookId : Boolean(hook.workspaceHook),
        );
        const workspaceHooks = matchedHooks.filter((hook) => Boolean(hook.workspaceHook));
        if (matchedHooks.length > 0 && workspaceHooks.length === 0) return { ok: true };
        if (!trusted) {
          return { ok: false, message: "revoking hook trust requires an active workspace session" };
        }
        const candidates = workspaceHooks;
        const grantFn =
          (typeof hooksSvc.grantWorkspaceHookTrust === "function" ? hooksSvc.grantWorkspaceHookTrust.bind(hooksSvc) : null) ??
          (ctx.rawAgent && typeof ctx.rawAgent.grantWorkspaceHookTrust === "function"
            ? ctx.rawAgent.grantWorkspaceHookTrust.bind(ctx.rawAgent)
            : null);
        if (!grantFn) return { available: false, reason: "service_unavailable" };
        let granted = 0;
        for (const hook of candidates) {
          const snapshot = hook.workspaceHook;
          if (!snapshot) continue;
          const result = await grantFn(
            withIdentity(workspacePath, workspaceIdentity, {
              bundleDigest: snapshot.bundleDigest,
              hookDeclarationDigest: snapshot.hookDeclarationDigest,
            }),
          );
          if (result && result.accepted === false) {
            throw upstreamError(new Error(result.reasonCode ?? "hook trust rejected"));
          }
          granted += 1;
        }
        if (granted === 0) invalidParams("hookId", "workspace hook trust declaration not found");
        return { ok: true };
      }

      // ── G. Usage / Projects / Worktrees / Sync / Remote / Shares ──────────
      case "usage.get": {
        const usageSvc = optional("IUsageStatsService");
        if (!usageSvc || typeof usageSvc.getAppUsageSnapshot !== "function") return unavailable();
        const rawRange = optString(params, "range", { nonEmpty: true });
        let range;
        if (rawRange !== undefined) {
          if (rawRange !== "7d" && rawRange !== "30d" && rawRange !== "all") {
            invalidParams("range", "range must be one of 7d, 30d, all");
          }
          range = rawRange;
        } else {
          const rangeDays = optNumber(params, "rangeDays");
          range = rangeDays === undefined ? "7d" : rangeDays <= 7 ? "7d" : rangeDays <= 30 ? "30d" : "all";
        }
        const timeZone = optString(params, "timeZone", { nonEmpty: true });
        const collectSources = async () => {
          try {
            let sources = [];
            const providerSvc = optional("IProviderSettingsService");
            if (providerSvc && typeof providerSvc.getView === "function") {
              const view = await providerSvc.getView();
              const settingSvc = optional("ISettingService");
              const settings =
                settingSvc && typeof settingSvc.get === "function" ? await settingSvc.get() : null;
              sources = buildUsageSources(view, settings);
            }
            return sources;
          } catch {
            return [];
          }
        };
        try {
          const snapshot = await usageSvc.getAppUsageSnapshot({
            range,
            ...(timeZone ? { timeZone } : {}),
          });
          const app = mapAppUsageSnapshot(snapshot, range, timeZone);
          return { available: true, app, sources: await collectSources() };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          if (isNoActiveWorkspaceError(error)) {
            return { available: true, app: null, sources: await collectSources() };
          }
          throw upstreamError(error);
        }
      }
      case "usage.codingPlan": {
        const usageSvc = optional("IUsageStatsService");
        if (!usageSvc || typeof usageSvc.getCodingPlanUsageSnapshot !== "function") {
          return { available: false, error: "service_unavailable" };
        }
        const range = optEnum(params, "range", ["7d", "30d", "today"]) ?? "7d";
        const timeZone = optString(params, "timeZone", { nonEmpty: true });
        const target = await resolveCodingPlanTarget(params);
        if (target.serviceUnavailable) {
          return { available: false, error: "service_unavailable" };
        }
        if (!target.provider || target.unavailable) {
          return { available: false, error: target.error ?? "coding_plan_account_required" };
        }
        try {
          const snapshot = await usageSvc.getCodingPlanUsageSnapshot({
            range,
            preferredProviderId: String(target.provider.providerId),
            accountAccess: target.accountAccess,
            ...(timeZone ? { timeZone } : {}),
          });
          return mapCodingPlanUsageSnapshot(snapshot);
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "usage.reset": {
        const action = reqEnum(params, "action", ["status", "request", "use", "markRead"]);
        const usageSvc = optional("IUsageStatsService");
        if (!usageSvc) {
          return { ok: true, available: false, message: "Coding plan reset service unavailable" };
        }
        const target = await resolveCodingPlanTarget(params);
        if (target.serviceUnavailable) {
          return { ok: true, available: false, message: "Coding plan reset service unavailable" };
        }
        if (!target.provider || target.unavailable) {
          return {
            ok: true,
            available: false,
            message: target.error ?? "Coding plan account unavailable",
          };
        }
        const scope = {
          preferredProviderId: String(target.provider.providerId),
          accountAccess: target.accountAccess,
        };
        try {
          if (action === "status") {
            if (typeof usageSvc.getCodingPlanResetStatus !== "function") {
              return { ok: true, available: false, message: "Coding plan reset status unavailable" };
            }
            const status = await usageSvc.getCodingPlanResetStatus(scope);
            return mapCodingPlanResetStatusSnapshot(status);
          }
          if (action === "request") {
            if (typeof usageSvc.requestCodingPlanResetOpportunity !== "function") {
              return {
                ok: true,
                available: false,
                message: "Coding plan reset opportunity service unavailable",
              };
            }
            const requestOpportunityId = optString(params, "opportunityId", { nonEmpty: true });
            const idempotencyKey =
              optString(params, "idempotencyKey", { nonEmpty: true }) ??
              (requestOpportunityId &&
              !normalizeResetType(requestOpportunityId) &&
              requestOpportunityId.length <= 64
                ? requestOpportunityId
                : undefined) ??
              randomUUID();
            const result = await usageSvc.requestCodingPlanResetOpportunity({
              ...scope,
              idempotencyKey,
            });
            const granted = result?.granted === true;
            const nextTryAt =
              typeof result?.nextTryAt === "number" && Number.isFinite(result.nextTryAt)
                ? result.nextTryAt
                : undefined;
            return {
              ok: true,
              available: true,
              eligible: granted,
              remainingOpportunities: granted ? 1 : 0,
              canRequest: !granted && (nextTryAt === undefined || nextTryAt <= Date.now()),
              unreadCount: 0,
              history: [],
              ...(nextTryAt !== undefined ? { cooldownUntil: nextTryAt } : {}),
              message: granted ? "Reset opportunity granted" : "Reset opportunity unavailable",
            };
          }
          if (action === "use") {
            if (typeof usageSvc.useCodingPlanReset !== "function") {
              return { ok: true, available: false, message: "Coding plan reset service unavailable" };
            }
            const opportunityId = optString(params, "opportunityId", { nonEmpty: true });
            let resetType =
              normalizeResetType(optString(params, "resetType", { nonEmpty: false }) ?? "") ??
              normalizeResetType(opportunityId ?? "");
            let idempotencyKey = optString(params, "idempotencyKey", { nonEmpty: true });
            if (!idempotencyKey && opportunityId && !normalizeResetType(opportunityId)) {
              if (opportunityId.length > 64) {
                invalidParams("opportunityId", "opportunityId is too long");
              }
              idempotencyKey = opportunityId;
            }
            if (!idempotencyKey) idempotencyKey = randomUUID();
            if (!resetType) {
              if (typeof usageSvc.getCodingPlanResetStatus !== "function") {
                resetType = "FIVE_HOUR";
              } else {
                const status = await usageSvc.getCodingPlanResetStatus(scope);
                const fiveCount = Array.isArray(status?.availableFiveHourResets)
                  ? status.availableFiveHourResets.length
                  : 0;
                const weekCount = Array.isArray(status?.availableWeekResets)
                  ? status.availableWeekResets.length
                  : 0;
                if (fiveCount > 0) resetType = "FIVE_HOUR";
                else if (weekCount > 0) resetType = "WEEK";
                else {
                  return {
                    ok: true,
                    available: true,
                    eligible: false,
                    remainingOpportunities: 0,
                    message: "No reset opportunity available",
                  };
                }
              }
            }
            const result = await usageSvc.useCodingPlanReset({
              ...scope,
              idempotencyKey,
              resetType,
            });
            return {
              ok: true,
              available: true,
              eligible: result?.used === true,
              remainingOpportunities: 0,
              canRequest: false,
              unreadCount: result?.used === true ? 1 : 0,
              history: [],
              message: "Reset applied",
            };
          }
          if (action === "markRead") {
            if (typeof usageSvc.markCodingPlanResetHistoryRead !== "function") {
              return { ok: true, available: false, message: "Coding plan reset history unavailable" };
            }
            await usageSvc.markCodingPlanResetHistoryRead(scope);
            return {
              ok: true,
              available: true,
              eligible: false,
              remainingOpportunities: 0,
              canRequest: false,
              unreadCount: 0,
              history: [],
              message: "Reset history marked read",
            };
          }
          return { ok: false, message: "Unsupported reset action" };
        } catch (error) {
          throw upstreamError(error);
        }
      }
      case "projects.manage": {
        const projectSvc = optional("IProjectService");
        if (!projectSvc) return unavailable();
        const action = reqEnum(params, "action", ["measure", "restore", "reorder"]);
        if (action === "measure") {
          const projectId = optString(params, "projectId", { nonEmpty: true });
          const tree = await projectSvc.readTree({ includeDeleted: false, includeDeletedTasks: false, includeTasks: false });
          const ids = projectId ? [projectId] : (tree?.projects ?? []).map((project) => project.id);
          if (ids.length === 0) return { ok: true, sizeBytes: 0 };
          const measured = await projectSvc.measureProjectData(ids);
          const projects = measured?.projects ?? [];
          const sizeBytes = projects.reduce(
            (sum, item) =>
              sum +
              (typeof item.sessionBytes === "number" ? item.sessionBytes : 0) +
              (typeof item.checkpointBytes === "number" ? item.checkpointBytes : 0) +
              (typeof item.memoryBytes === "number" ? item.memoryBytes : 0),
            0,
          );
          return { ok: true, sizeBytes, result: { projects: redactDeep(projects) } };
        }
        if (action === "restore") {
          const projectId = reqString(params, "projectId");
          const restored = await projectSvc.restoreProject(projectId);
          return { ok: true, result: redactDeep(restored) };
        }
        const orderedIds = optStringArray(params, "orderedIds");
        if (!orderedIds) invalidParams("orderedIds", "orderedIds is required");
        await projectSvc.reorderProjects(orderedIds);
        return { ok: true };
      }
      case "worktrees.list": {
        const worktreeSvc = optional("IManagedWorktreeInventoryService");
        if (!worktreeSvc) return unavailable();
        const entries = await worktreeSvc.listWorktrees();
        const worktrees = [];
        for (const entry of Array.isArray(entries) ? entries : []) {
          let sizeBytes;
          if (typeof worktreeSvc.measureWorktree === "function") {
            try {
              const usage = await worktreeSvc.measureWorktree({ path: entry.path });
              if (usage && typeof usage.bytes === "number") sizeBytes = usage.bytes;
            } catch {
              /* optional measurement */
            }
          }
          worktrees.push({
            id: String(entry.path),
            path: String(entry.path),
            ...(typeof entry.branchName === "string" && entry.branchName ? { branch: entry.branchName } : {}),
            ...(entry.project?.name ? { projectName: String(entry.project.name) } : {}),
            ...(typeof sizeBytes === "number" ? { sizeBytes } : {}),
            ...(entry.tasks?.[0]?.title ? { taskTitle: String(entry.tasks[0].title) } : {}),
            ...(entry.removal?.status ? { status: String(entry.removal.status) } : entry.state ? { status: String(entry.state) } : {}),
          });
        }
        return { available: true, worktrees };
      }
      case "worktrees.remove": {
        const worktreeSvc = optional("IManagedWorktreeInventoryService");
        if (!worktreeSvc) return unavailable();
        const path = reqString(params, "path");
        const force = optBool(params, "force");
        const result = await worktreeSvc.removeWorktree({
          path,
          ...(force !== undefined ? { force } : {}),
        });
        if (result && result.ok === false) {
          throw upstreamError(new Error(result.error?.code ?? result.error?.message ?? "worktree removal rejected"));
        }
        return { ok: true };
      }
      case "worktrees.prune": {
        const worktreeSvc = optional("IManagedWorktreeInventoryService");
        if (!worktreeSvc) return unavailable();
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        let roots = [];
        if (rawWorkspace !== undefined) {
          roots = [await assertWorkspace(rawWorkspace)];
        } else {
          const entries = await worktreeSvc.listWorktrees();
          const seen = new Set();
          for (const entry of Array.isArray(entries) ? entries : []) {
            if (typeof entry.sourceRoot === "string" && entry.sourceRoot) seen.add(entry.sourceRoot);
          }
          roots = [...seen];
        }
        for (const sourceRoot of roots) {
          await worktreeSvc.pruneWorktrees({ sourceRoot });
        }
        return { ok: true, pruned: roots.length };
      }
      case "sync.status": {
        const deviceSvc = optional("IDeviceSyncStateService");
        const provisioningSvc = optional("IProviderProvisioningStatusService");
        if (!deviceSvc && !provisioningSvc) {
          return { available: false, reason: "desktop_host_only", devices: [], categories: [], provisioning: [] };
        }
        let devices = [];
        if (deviceSvc && typeof deviceSvc.getDeviceSyncStates === "function") {
          const states = await deviceSvc.getDeviceSyncStates();
          devices = Object.entries(isPlainObject(states) ? states : {}).map(([id, state]) => ({
            id,
            name: typeof state?.name === "string" && state.name ? state.name : id,
            status: String(state?.lastResult ?? state?.status ?? state?.state ?? "unknown"),
            ...(typeof state?.lastSyncAt === "number" ? { lastSyncAt: state.lastSyncAt } : {}),
            ...(typeof state?.lastResult === "string" ? { result: state.lastResult } : {}),
          }));
        }
        const provisioning = [];
        if (provisioningSvc && typeof provisioningSvc.getStatus === "function") {
          try {
            const sourceIds = [];
            const sourceSvc = optional("ISourceServerManagementService");
            if (sourceSvc && typeof sourceSvc.getSnapshot === "function") {
              const snapshot = await sourceSvc.getSnapshot();
              const sources = Array.isArray(snapshot?.sources) ? snapshot.sources : Array.isArray(snapshot?.sourceServers) ? snapshot.sourceServers : [];
              for (const source of sources) {
                const sourceId = source?.sourceServerId ?? source?.id;
                if (typeof sourceId === "string" && sourceId) sourceIds.push(sourceId);
              }
            } else {
              const settingSvc = optional("ISettingService");
              if (settingSvc && typeof settingSvc.get === "function") {
                try {
                  const settings = await settingSvc.get();
                  const sourceServers = Array.isArray(settings?.sourceServers) ? settings.sourceServers : [];
                  for (const item of sourceServers) {
                    const sourceId = item?.sourceServerId ?? item?.id;
                    if (typeof sourceId === "string" && sourceId && !sourceIds.includes(sourceId)) sourceIds.push(sourceId);
                  }
                } catch {
                  /* optional */
                }
              }
            }
            for (const sourceId of sourceIds) {
              try {
                const status = await provisioningSvc.getStatus({ sourceServerId: sourceId });
                if (status && status.lane === "present") {
                  const last = status.lastResult;
                  provisioning.push({
                    providerId: sourceId,
                    status: status.running ? "running" : typeof last?.outcome === "string" ? last.outcome : "idle",
                    ...(typeof last?.errorCode === "string" && last.errorCode ? { error: last.errorCode } : {}),
                    ...(typeof last?.at === "number" ? { lastSyncAt: last.at } : {}),
                  });
                } else {
                  provisioning.push({ providerId: sourceId, status: "none" });
                }
              } catch (error) {
                provisioning.push({
                  providerId: sourceId,
                  status: "error",
                  error: sanitizeMessage(error?.message ?? String(error)),
                });
              }
            }
          } catch {
            /* optional */
          }
        }
        return { available: true, devices, categories: [], provisioning };
      }
      case "remoteDevices.snapshot": {
        const sourceSvc = optional("ISourceServerManagementService");
        if (!sourceSvc || typeof sourceSvc.getSnapshot !== "function") {
          return { available: false, reason: "desktop_host_only", servers: [] };
        }
        const snapshot = await sourceSvc.getSnapshot();
        const rawSources = Array.isArray(snapshot?.sources)
          ? snapshot.sources
          : Array.isArray(snapshot?.sourceServers)
            ? snapshot.sourceServers
            : Array.isArray(snapshot?.servers)
              ? snapshot.servers
              : [];
        const servers = rawSources.map((source) => ({
          id: String(source?.sourceServerId ?? source?.id ?? source?.profileId ?? ""),
          name: String(source?.displayName ?? source?.name ?? source?.sourceDisplayName ?? source?.id ?? ""),
          status: String(source?.status ?? source?.connectionState ?? source?.state ?? "unknown"),
          ...(typeof source?.host === "string" ? { host: source.host } : typeof source?.target?.host === "string" ? { host: source.target.host } : {}),
          ...(Array.isArray(source?.profiles) ? { profiles: source.profiles.map((profile) => ({ id: String(profile?.profileId ?? profile?.id ?? ""), name: String(profile?.profileDisplayName ?? profile?.displayName ?? profile?.name ?? ""), ...(profile?.preferred ? { preferred: true } : {}) })) } : {}),
        }));
        return { available: true, servers };
      }
      case "shares.list": {
        const shareSvc = optional("IConversationShareService");
        if (!shareSvc) return { available: false, reason: "service_unavailable", shares: [] };
        const cursor = optString(params, "cursor", { nonEmpty: true });
        try {
          const result = await shareSvc.listManagedShares({ ...(cursor ? { cursor } : {}) });
          const shares = (result?.items ?? []).map(mapShareItem);
          return {
            available: true,
            shares,
            ...(typeof result?.next_cursor === "string" && result.next_cursor ? { nextCursor: result.next_cursor } : {}),
          };
        } catch (error) {
          return {
            available: false,
            reason: error?.kind === "authentication_required" || error?.status === 401 ? "not_authenticated" : "request_failed",
            shares: [],
            message: sanitizeMessage(error?.message ?? String(error)),
          };
        }
      }
      case "shares.capabilities": {
        const shareSvc = optional("IConversationShareService");
        if (!shareSvc || typeof shareSvc.getCapabilities !== "function") {
          return { available: false, authenticated: false, reason: "service_unavailable" };
        }
        try {
          await shareSvc.getCapabilities();
          return { available: true, authenticated: true };
        } catch (error) {
          const kind = typeof error?.kind === "string" ? error.kind : "";
          const message = sanitizeMessage(error?.message ?? String(error));
          if (kind === "authentication_required" || error?.status === 401) {
            return { available: true, authenticated: false, reason: "authentication_required" };
          }
          return {
            available: false,
            authenticated: false,
            reason: kind || message || "service_unavailable",
          };
        }
      }
      case "shares.preflight": {
        const shareSvc = optional("IConversationShareService");
        if (!shareSvc) return unavailable();
        const workspacePath = await resolveWorkspace(params, { useDefault: false });
        if (!workspacePath) invalidParams("workspacePath", "workspacePath is required");
        const workspaceIdentity = resolveIdentity(params);
        const sessionId = assertSafeIdValue(reqString(params, "sessionId", { nonEmpty: true }), "sessionId");
        const turnIdsInput = optStringArray(params, "turnIds");
        let selection = { kind: "all" };
        if (turnIdsInput !== undefined) {
          const turnIds = [...new Set(turnIdsInput.map((raw) => assertSafeIdValue(raw, "turnIds")))];
          selection = { kind: "productTurns", productTurnIds: turnIds };
        }
        try {
          const result = await shareSvc.preflight(
            withIdentity(workspacePath, workspaceIdentity, { sessionId, selection }),
          );
          const issues = mapShareIssues(result);
          const turnCount = Array.isArray(result?.turnResults)
            ? result.turnResults.length
            : turnIdsInput?.length ?? 0;
          return {
            ok: true,
            issues,
            requiresDisclosure: true,
            turnCount,
          };
        } catch (error) {
          throw shareUpstreamError(error);
        }
      }
      case "shares.publish": {
        const shareSvc = optional("IConversationShareService");
        if (!shareSvc) return { available: false, reason: "service_unavailable" };
        const workspacePath = await resolveWorkspace(params, { useDefault: false });
        if (!workspacePath) invalidParams("workspacePath", "workspacePath is required");
        const workspaceIdentity = resolveIdentity(params);
        const sessionId = assertSafeIdValue(reqString(params, "sessionId", { nonEmpty: true }), "sessionId");
        const visibility = optEnum(params, "visibility", ["link", "private", "public_readonly", "public_importable"]);
        const accessModeInput = optEnum(params, "accessMode", ["private", "public_readonly", "public_importable"]);
        const expiresInDays = optNumber(params, "expiresInDays");
        const ttlMsInput = optNumber(params, "ttlMs");
        const importable = optBool(params, "importable");
        const title = optString(params, "title", { nonEmpty: false });
        let accessMode;
        if (accessModeInput) accessMode = accessModeInput;
        else if (visibility === "private") accessMode = "private";
        else if (visibility === "public_importable" || visibility === "public_readonly") accessMode = visibility;
        else if (importable === true) accessMode = "public_importable";
        else accessMode = "public_readonly";
        let ttlMs;
        if (ttlMsInput !== undefined) {
          if (!Number.isFinite(ttlMsInput) || ttlMsInput <= 0) {
            invalidParams("ttlMs", "ttlMs must be a positive number");
          }
          ttlMs = Math.round(ttlMsInput);
        } else if (typeof expiresInDays === "number" && expiresInDays > 0) {
          ttlMs = Math.max(1000, Math.round(expiresInDays * 86400000));
        } else if (typeof expiresInDays === "number" && expiresInDays <= 0) {
          invalidParams("expiresInDays", "expiresInDays must be positive");
        }
        const turnIdsInput = optStringArray(params, "turnIds");
        let selection = { kind: "all" };
        if (turnIdsInput !== undefined && turnIdsInput.length > 0) {
          const turnIds = [...new Set(turnIdsInput.map((raw) => assertSafeIdValue(raw, "turnIds")))];
          selection = { kind: "productTurns", productTurnIds: turnIds };
        } else if (isPlainObject(params.selection)) {
          if (params.selection.kind === "productTurns" && Array.isArray(params.selection.productTurnIds)) {
            selection = {
              kind: "productTurns",
              productTurnIds: [...new Set(params.selection.productTurnIds.map((raw) => assertSafeIdValue(raw, "selection.productTurnIds")))],
            };
          } else if (params.selection.kind === "rowAnchors" && Array.isArray(params.selection.rowIds)) {
            selection = {
              kind: "rowAnchors",
              rowIds: params.selection.rowIds.filter((n) => typeof n === "number" && Number.isFinite(n)),
            };
          } else if (params.selection.kind === "all") {
            selection = { kind: "all" };
          }
        }
        const operationId = optString(params, "operationId", { nonEmpty: true }) ?? randomUUID();
        const clientRequestId = optString(params, "clientRequestId", { nonEmpty: true }) ?? randomUUID();
        const disclosureAcceptedAt =
          typeof params.disclosureAcceptedAt === "number" && Number.isFinite(params.disclosureAcceptedAt)
            ? params.disclosureAcceptedAt
            : Date.now();
        const locale =
          optEnum(params, "locale", [
            "zh-CN",
            "en-US",
            "ja-JP",
            "ko-KR",
            "es-ES",
            "pt-BR",
            "ru-RU",
            "id-ID",
            "hi-IN",
            "tr-TR",
          ]) ?? "en-US";
        const progress = subscribeShareProgress(
          shareSvc,
          "onDynamicPublishProgress",
          operationId,
          mapSharePublishProgress,
        );
        progress.emitStart("collecting");
        try {
          const record = await shareSvc.publish(
            {
              ...withIdentity(workspacePath, workspaceIdentity),
              sessionId,
              title: typeof title === "string" && title.trim() ? title.trim() : "Shared conversation",
              accessMode,
              ...(ttlMs !== undefined ? { ttlMs } : {}),
              selection,
              clientRequestId,
              disclosureAcceptedAt,
              locale,
            },
            operationId,
          );
          progress.emitComplete();
          registerActiveShareSecret(record?.share_code);
          registerActiveShareSecret(record?.share_url);
          const createdAt = toIsoTime(Date.now());
          const expiresAt = toIsoTime(record.expires_at);
          const share = {
            id: String(record.share_code),
            ...(typeof record.share_id === "string" && record.share_id ? { shareId: record.share_id } : {}),
            title: typeof title === "string" && title.trim() ? title.trim() : "Shared conversation",
            status: "active",
            visibility: record.access_mode,
            importable: record.access_mode === "public_importable",
            url: record.share_url,
            ...(createdAt ? { createdAt } : {}),
            ...(expiresAt ? { expiresAt } : {}),
          };
          return { ok: true, share, url: record.share_url };
        } catch (error) {
          throw shareUpstreamError(error);
        } finally {
          progress.dispose();
        }
      }
      case "shares.getPreview": {
        const shareSvc = optional("IConversationShareService");
        if (!shareSvc) return unavailable();
        const rawInput = reqString(params, "urlOrCode", { nonEmpty: true });
        const code = parseShareCodeInput(rawInput);
        registerActiveShareSecret(code);
        registerActiveShareSecret(rawInput);
        try {
          const result = await shareSvc.getPreview(code);
          const shareInfo = isPlainObject(result?.share) ? result.share : {};
          const rows = Array.isArray(result?.rows) ? result.rows : [];
          const countedTurns = rows.filter((row) => row?.kind === "turnHeader").length;
          const turnCount =
            typeof result?.turnCount === "number"
              ? result.turnCount
              : typeof shareInfo.turnCount === "number"
                ? shareInfo.turnCount
                : countedTurns;
          const preview = {
            title: String(shareInfo.title ?? result?.title ?? ""),
            turnCount,
            ...(typeof shareInfo.created_at === "number"
              ? { createdAt: shareInfo.created_at }
              : typeof result?.createdAt === "number"
                ? { createdAt: result.createdAt }
                : typeof result?.createdAt === "string"
                  ? { createdAt: result.createdAt }
                  : {}),
            ...(typeof result?.author === "string" && result.author
              ? { author: result.author }
              : typeof shareInfo.author === "string" && shareInfo.author
                ? { author: shareInfo.author }
                : {}),
            importable:
              shareInfo.access_mode === "public_importable" ||
              result?.importable === true,
          };
          return { ok: true, preview };
        } catch (error) {
          throw shareUpstreamError(error, [code, rawInput]);
        }
      }
      case "shares.import": {
        const shareSvc = optional("IConversationShareService");
        if (!shareSvc) return unavailable();
        const rawInput = reqString(params, "urlOrCode", { nonEmpty: true });
        const code = parseShareCodeInput(rawInput);
        registerActiveShareSecret(code);
        registerActiveShareSecret(rawInput);
        const workspacePath = await resolveWorkspace(params, { useDefault: false });
        if (!workspacePath) invalidParams("workspacePath", "workspacePath is required");
        const workspaceIdentity = resolveIdentity(params);
        const operationId = optString(params, "operationId", { nonEmpty: true }) ?? randomUUID();
        const clientRequestId = optString(params, "clientRequestId", { nonEmpty: true }) ?? randomUUID();
        const locale =
          optEnum(params, "locale", [
            "zh-CN",
            "en-US",
            "ja-JP",
            "ko-KR",
            "es-ES",
            "pt-BR",
            "ru-RU",
            "id-ID",
            "hi-IN",
            "tr-TR",
          ]) ?? "en-US";
        const progress = subscribeShareProgress(
          shareSvc,
          "onDynamicImportProgress",
          operationId,
          mapShareImportProgress,
        );
        progress.emitStart("downloading");
        try {
          const result = await shareSvc.importShare(
            {
              shareCode: code,
              clientRequestId,
              targetWorkspacePath: workspacePath,
              ...(workspaceIdentity ? { targetWorkspaceIdentity: workspaceIdentity } : {}),
              targetWorkspaceKind: "local",
              locale,
            },
            operationId,
          );
          progress.emitComplete();
          registerActiveShareSecret(result?.shareUrl);
          const shareId =
            typeof result?.shareId === "string" && result.shareId
              ? result.shareId
              : typeof result?.contextId === "string" && result.contextId
                ? result.contextId
                : code;
          return {
            ok: true,
            ...(typeof result?.sessionId === "string" && result.sessionId
              ? { sessionId: result.sessionId }
              : {}),
            shareId,
            ...(typeof result?.contextId === "string" && result.contextId
              ? { contextId: result.contextId }
              : {}),
            ...(typeof result?.title === "string" && result.title ? { title: result.title } : {}),
            ...(typeof result?.shareUrl === "string" && result.shareUrl ? { shareUrl: result.shareUrl } : {}),
            ...(typeof result?.reused === "boolean" ? { reused: result.reused } : {}),
          };
        } catch (error) {
          throw shareUpstreamError(error, [code, rawInput]);
        } finally {
          progress.dispose();
        }
      }
      case "shares.mutate": {
        const shareSvc = optional("IConversationShareService");
        if (!shareSvc) return { available: false, reason: "service_unavailable" };
        const shareId = assertSafeIdValue(reqString(params, "shareId", { nonEmpty: true }), "shareId");
        const action = reqEnum(params, "action", ["revoke", "restore", "delete"]);
        registerActiveShareSecret(shareId);
        try {
          if (action === "revoke") {
            const item = await shareSvc.revokeManagedShare(shareId);
            return { ok: true, ...(item ? { result: mapShareItem(item) } : {}) };
          }
          if (action === "restore") {
            const item = await shareSvc.restoreManagedShare(shareId);
            return { ok: true, ...(item ? { result: mapShareItem(item) } : {}) };
          }
          await shareSvc.deleteManagedShare(shareId);
          return { ok: true };
        } catch (error) {
          throw shareUpstreamError(error, [shareId]);
        }
      }

      // ── G2. External agent settings sync ─────────────────────────────────
      case "settingsSync.detect": {
        const syncSvc = optional("ISettingsSyncService");
        if (!syncSvc || typeof syncSvc.detect !== "function") {
          return { available: false, candidates: [], claudeAgentsAvailable: false };
        }
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        const workspacePath = rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : undefined;
        const workspaceIdentity = resolveIdentity(params);
        try {
          // 服务 detect 每次只扫描传入的第一个匹配类别（shouldScanSkills/Commands/... 顺序
          // 提前 return），因此必须按类别分别调用再合并，否则只能拿到 skills。
          const baseRequest = {
            ...(workspacePath ? { workspacePath } : {}),
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            intent: "manualImport",
          };
          const detectedCategories = await Promise.all(
            ["skills", "commands", "plugins", "mcpServers"].map((category) =>
              syncSvc.detect({ ...baseRequest, categories: [category] }),
            ),
          );
          const candidates = [];
          const seenCandidateIds = new Set();
          const categoryKindMap = {
            skills: "skill",
            commands: "command",
            plugins: "plugin",
            mcpServers: "mcp",
          };
          const categoryFieldMap = {
            skills: "skills",
            commands: "commands",
            plugins: "plugins",
            mcpServers: "mcpServers",
          };
          for (const detected of detectedCategories) {
          for (const agentSummary of Array.isArray(detected?.agents) ? detected.agents : []) {
            if (!isPlainObject(agentSummary)) continue;
            const agent = String(agentSummary.agent ?? "");
            if (!agent) continue;
            for (const categorySummary of Array.isArray(agentSummary.categories)
              ? agentSummary.categories
              : []) {
              if (!isPlainObject(categorySummary)) continue;
              const category = String(categorySummary.category ?? "");
              const kind = categoryKindMap[category];
              const field = categoryFieldMap[category];
              if (!kind || !field) continue;
              for (const root of Array.isArray(categorySummary.sourceRoots)
                ? categorySummary.sourceRoots
                : []) {
                if (!isPlainObject(root)) continue;
                const sourceScope = root.scope === "project" ? "project" : "global";
                const items = Array.isArray(root[field]) ? root[field] : [];
                for (const item of items) {
                  if (!isPlainObject(item)) continue;
                  const name = String(item.name ?? "");
                  const resourcePath = String(item.path ?? "");
                  if (!name || !resourcePath) continue;
                  const importable = item.importable === true;
                  const skipReason = typeof item.skipReason === "string" ? item.skipReason : undefined;
                  const alreadyExists = !importable || Boolean(skipReason);
                  const candidatePayload = {
                    agent,
                    category,
                    sourceScope,
                    resourcePath,
                    name,
                  };
                  const candidateId = encodeSettingsSyncCandidateId(candidatePayload);
                  if (seenCandidateIds.has(candidateId)) continue;
                  seenCandidateIds.add(candidateId);
                  candidates.push({
                    id: candidateId,
                    source: agent,
                    kind,
                    name,
                    ...(typeof item.description === "string" && item.description
                      ? { description: item.description }
                      : skipReason
                        ? { description: `Already exists (${skipReason})` }
                        : {}),
                    ...(alreadyExists ? { alreadyExists: true } : {}),
                  });
                }
              }
            }
          }
          }
          let claudeAgentsAvailable = false;
          if (typeof syncSvc.getClaudeAgentsFileMigrationStatus === "function") {
            try {
              const status = await syncSvc.getClaudeAgentsFileMigrationStatus({
                ...(workspacePath ? { workspacePath } : {}),
                ...(workspaceIdentity ? { workspaceIdentity } : {}),
              });
              claudeAgentsAvailable = status?.supported === true;
              if (claudeAgentsAvailable) {
                candidates.push({
                  id: encodeSettingsSyncCandidateId({
                    agent: "claudeCode",
                    category: "agents",
                    sourceScope: "global",
                    resourcePath: String(status.sourcePath ?? "~/.claude/CLAUDE.md"),
                    name: "CLAUDE.md",
                  }),
                  source: "claudeCode",
                  kind: "agents",
                  name: "CLAUDE.md",
                  description: "User-level Claude Code instructions file",
                  ...(status.targetExists === true ? { alreadyExists: true } : {}),
                });
              }
            } catch {
              claudeAgentsAvailable = false;
            }
          }
          return { available: true, candidates, claudeAgentsAvailable };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "settingsSync.importSelected": {
        const syncSvc = optional("ISettingsSyncService");
        if (!syncSvc || typeof syncSvc.importSelected !== "function") return unavailable();
        const rawIds = optStringArray(params, "ids");
        if (rawIds === undefined) invalidParams("ids", "ids must be an array of strings");
        if (rawIds.length > 500) invalidParams("ids", "too many ids");
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        const workspacePath = rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : undefined;
        const workspaceIdentity = resolveIdentity(params);
        const grouped = new Map();
        let wantsClaudeAgents = false;
        for (const rawId of rawIds) {
          const decoded = decodeSettingsSyncCandidateId(rawId);
          if (decoded.category === "agents") {
            wantsClaudeAgents = true;
            continue;
          }
          if (!["skills", "commands", "plugins", "mcpServers"].includes(decoded.category)) {
            invalidParams("ids", "unsupported settings sync candidate category");
          }
          if (typeof decoded.agent !== "string" || !decoded.agent) invalidParams("ids", "invalid candidate agent");
          if (typeof decoded.resourcePath !== "string" || !decoded.resourcePath) {
            invalidParams("ids", "invalid candidate path");
          }
          const sourceScope = decoded.sourceScope === "project" ? "project" : "global";
          const key = JSON.stringify([decoded.agent, decoded.category, sourceScope]);
          let entry = grouped.get(key);
          if (!entry) {
            const field =
              decoded.category === "skills"
                ? "skillPaths"
                : decoded.category === "commands"
                  ? "commandPaths"
                  : decoded.category === "plugins"
                    ? "pluginPaths"
                    : "mcpServerPaths";
            entry = {
              agent: decoded.agent,
              category: decoded.category,
              sourceScope,
              targetScope: sourceScope,
              importMode: "symlink",
              [field]: [],
            };
            grouped.set(key, entry);
          }
          const field =
            decoded.category === "skills"
              ? "skillPaths"
              : decoded.category === "commands"
                ? "commandPaths"
                : decoded.category === "plugins"
                  ? "pluginPaths"
                  : "mcpServerPaths";
          if (!entry[field].includes(decoded.resourcePath)) entry[field].push(decoded.resourcePath);
        }
        const selections = [...grouped.values()];
        let imported = 0;
        let skipped = 0;
        try {
          if (selections.length > 0) {
            const result = await syncSvc.importSelected({
              ...(workspacePath ? { workspacePath } : {}),
              ...(workspaceIdentity ? { workspaceIdentity } : {}),
              selections,
            });
            imported += typeof result?.successCount === "number" ? result.successCount : 0;
            skipped += typeof result?.skippedCount === "number" ? result.skippedCount : 0;
          }
          if (wantsClaudeAgents) {
            if (typeof syncSvc.copyClaudeAgentsFileToZcodeAgentsFile === "function") {
              const copied = await syncSvc.copyClaudeAgentsFileToZcodeAgentsFile({
                ...(workspacePath ? { workspacePath } : {}),
                ...(workspaceIdentity ? { workspaceIdentity } : {}),
                overwrite: true,
              });
              if (copied?.status === "copied") imported += 1;
              else skipped += 1;
            } else {
              skipped += 1;
            }
          }
          return { ok: true, imported, skipped };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "settingsSync.copyClaudeAgents": {
        const syncSvc = optional("ISettingsSyncService");
        if (!syncSvc || typeof syncSvc.copyClaudeAgentsFileToZcodeAgentsFile !== "function") {
          return unavailable();
        }
        const rawWorkspace = optString(params, "workspacePath", { nonEmpty: true });
        const workspacePath = rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : undefined;
        const workspaceIdentity = resolveIdentity(params);
        try {
          const result = await syncSvc.copyClaudeAgentsFileToZcodeAgentsFile({
            ...(workspacePath ? { workspacePath } : {}),
            ...(workspaceIdentity ? { workspaceIdentity } : {}),
            overwrite: true,
          });
          return { ok: true, ...(typeof result?.status === "string" ? { status: result.status } : {}) };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }

      case "automations.list": {
        const agentSvc = ctx.rawAgent ?? ctx.agent;
        if (!agentSvc) return unavailable();
        let automations = [];
        if (typeof agentSvc.listAllAutomations === "function") {
          try {
            const raw = await agentSvc.listAllAutomations();
            automations = (Array.isArray(raw) ? raw : []).map(mapAutomation);
          } catch (error) {
            throw upstreamError(error);
          }
        }
        const workflows = [];
        const workflowKeys = new Set();
        const collectWorkflows = async (target, workspacePath) => {
          if (typeof agentSvc.listSavedWorkflows !== "function") return;
          try {
            const result = await agentSvc.listSavedWorkflows(target);
            for (const entry of Array.isArray(result?.workflows) ? result.workflows : []) {
              if (!isPlainObject(entry) || typeof entry.name !== "string" || !entry.name) continue;
              const scope = entry.scope === "global" ? "global" : "project";
              const id = makeWorkflowId(scope, scope === "project" ? workspacePath : undefined, entry.name);
              if (workflowKeys.has(id)) continue;
              workflowKeys.add(id);
              let script;
              let effectiveEntry = entry;
              try {
                if (typeof agentSvc.getSavedWorkflow === "function") {
                  const detail = await agentSvc.getSavedWorkflow({ ...target, name: entry.name });
                  if (detail && detail.ok === true) {
                    if (typeof detail.script === "string") script = detail.script;
                    if (isPlainObject(detail.meta)) {
                      effectiveEntry = {
                        ...entry,
                        ...(entry.args === undefined && detail.meta.args !== undefined
                          ? { args: detail.meta.args }
                          : {}),
                        ...(typeof entry.whenToUse !== "string" &&
                        typeof detail.meta.whenToUse === "string"
                          ? { whenToUse: detail.meta.whenToUse }
                          : {}),
                        ...(typeof detail.meta.description === "string"
                          ? { description: detail.meta.description }
                          : {}),
                        ...(typeof detail.scope === "string" ? { scope: detail.scope } : {}),
                      };
                    }
                  }
                }
              } catch {
                /* script is optional */
              }
              let updatedAt;
              if (typeof entry.path === "string" && entry.path) {
                try {
                  const info = await stat(entry.path);
                  if (Number.isFinite(info.mtimeMs)) updatedAt = info.mtimeMs;
                } catch {
                  /* optional */
                }
              }
              workflows.push(mapWorkflowEntry(effectiveEntry, script, workspacePath, updatedAt));
            }
          } catch {
            /* runtime unavailable for this target */
          }
        };
        await collectWorkflows({ scope: "global" });
        const workspaceTargets = [];
        const projectSvc = optional("IProjectService");
        if (projectSvc && typeof projectSvc.readProjects === "function") {
          try {
            const projects = await projectSvc.readProjects({ includeDeleted: false });
            for (const project of Array.isArray(projects) ? projects : []) {
              if (!isPlainObject(project) || project.deleted === true) continue;
              const roots = Array.isArray(project.roots) ? project.roots : [];
              const primary =
                roots.find((root) => root?.isPrimary === true)?.rootPath ??
                roots[0]?.rootPath;
              if (typeof primary === "string" && primary) workspaceTargets.push(primary);
            }
          } catch {
            /* project catalog may be unavailable */
          }
        }
        if (workspaceTargets.length === 0) {
          try {
            const ws = await defaultWorkspace();
            if (ws) workspaceTargets.push(ws);
          } catch {
            /* ignore */
          }
        }
        for (const workspacePath of [...new Set(workspaceTargets)]) {
          await collectWorkflows({ workspacePath, scope: "project" }, workspacePath);
        }
        let offPeak = [];
        const offPeakSvc = optional("IOffPeakTaskService");
        if (offPeakSvc && typeof offPeakSvc.list === "function") {
          try {
            const raw = await offPeakSvc.list();
            offPeak = (Array.isArray(raw) ? raw : []).map(mapOffPeakTask).filter(Boolean);
          } catch (error) {
            throw upstreamError(error);
          }
        }
        let gateEnabled = false;
        let gateCodingPlanActive;
        const subSvc = optional("ICodingPlanSubscriptionService");
        if (subSvc && typeof subSvc.getOffPeakClientConfig === "function") {
          try {
            const config = await subSvc.getOffPeakClientConfig({ forceRefresh: false });
            gateEnabled = config?.enabled === true;
            if (typeof config?.codingPlanActive === "boolean") {
              gateCodingPlanActive = config.codingPlanActive;
            }
          } catch {
            gateEnabled = false;
          }
        }
        let support = null;
        if (offPeakSvc && typeof offPeakSvc.getCodingPlanSupport === "function") {
          try {
            support = await offPeakSvc.getCodingPlanSupport();
          } catch {
            support = null;
          }
        }
        let availability = null;
        if (
          offPeakSvc &&
          typeof offPeakSvc.getTakeNumberAvailability === "function" &&
          gateEnabled &&
          (support?.supported === true || gateCodingPlanActive === true)
        ) {
          try {
            availability = await offPeakSvc.getTakeNumberAvailability();
          } catch {
            availability = null;
          }
        }
        const gateEligible =
          gateEnabled && support?.supported === true && availability?.canTakeNumber === true;
        const quotaRemaining =
          typeof availability?.quotaRemaining === "number"
            ? availability.quotaRemaining
            : typeof availability?.remaining === "number"
              ? availability.remaining
              : typeof availability?.remainingCount === "number"
                ? availability.remainingCount
                : undefined;
        let gateMessage;
        if (!gateEnabled) gateMessage = "off_peak_disabled";
        else if (support?.supported === false) gateMessage = String(support.reason ?? "coding_plan_required");
        else if (!availability) gateMessage = "availability_unavailable";
        else if (availability.canTakeNumber !== true) gateMessage = "quota_unavailable";
        const offPeakGate = {
          enabled: gateEnabled,
          eligible: gateEligible,
          ...(quotaRemaining !== undefined ? { quotaRemaining } : {}),
          ...(gateMessage ? { message: gateMessage } : {}),
          ...(typeof availability?.nextTakeAt === "number" ? { nextTakeAt: availability.nextTakeAt } : {}),
        };
        return {
          available: true,
          automations,
          workflows,
          offPeak,
          offPeakGate,
          dynamicWorkflowEnabled: true,
        };
      }
      case "automations.runs": {
        const agentSvc = ctx.rawAgent ?? ctx.agent;
        if (!agentSvc) return unavailable();
        const action = reqEnum(params, "action", ["list", "delete"]);
        const automationId = assertSafeIdValue(
          reqString(params, "automationId", { nonEmpty: true }),
          "automationId",
        );
        const findAutomation = async () => {
          if (typeof agentSvc.listAllAutomations !== "function") invalidParams("automationId", "automation not found");
          const all = await agentSvc.listAllAutomations();
          const automation = (Array.isArray(all) ? all : []).find(
            (item) => String(item?.automationId) === automationId,
          );
          if (!automation) invalidParams("automationId", "automation not found");
          return automation;
        };
        try {
          const automation = await findAutomation();
          const rawWorkspace = typeof automation.workspacePath === "string" && automation.workspacePath
            ? automation.workspacePath
            : await defaultWorkspace();
          const workspacePath = await assertWorkspace(rawWorkspace);
          const workspaceIdentity =
            typeof automation.workspaceIdentity === "string" && automation.workspaceIdentity
              ? automation.workspaceIdentity
              : undefined;
          const target = withIdentity(workspacePath, workspaceIdentity, { automationId });
          if (action === "list") {
            if (typeof agentSvc.listAutomationRuns !== "function") return unavailable();
            const rawRuns = await agentSvc.listAutomationRuns(target);
            const runs = (Array.isArray(rawRuns) ? rawRuns : []).map(mapAutomationRun);
            return { ok: true, runs };
          }
          if (typeof agentSvc.deleteAutomationRun !== "function") return unavailable();
          const runId = assertSafeIdValue(reqString(params, "runId", { nonEmpty: true }), "runId");
          await agentSvc.deleteAutomationRun({ ...target, runId });
          return { ok: true };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "automations.offPeak": {
        const offSvc = optional("IOffPeakTaskService");
        if (!offSvc) return unavailable();
        const action = reqEnum(params, "action", [
          "create",
          "update",
          "pause",
          "resume",
          "cancel",
          "delete",
          "history",
        ]);
        const payload = optObject(params, "payload") ?? {};
        const idInput = optString(params, "id", { nonEmpty: true }) ?? optString(payload, "id", { nonEmpty: true });
        const id = idInput !== undefined ? assertSafeIdValue(idInput, "id") : undefined;
        const requireId = () => {
          if (!id) invalidParams("id", "id is required");
          return id;
        };
        const resolveDefaultModelSelection = async () => {
          if (isPlainObject(payload.modelSelection)) return clone(payload.modelSelection);
          const modelSvc = optional("IModelSelectionService");
          if (modelSvc && typeof modelSvc.getView === "function") {
            try {
              const view = await modelSvc.getView({ selection: null });
              const preferred = view?.preferredSelection ?? view?.effectiveSelection;
              if (isPlainObject(preferred) && preferred.providerId && preferred.modelId) {
                return clone(preferred);
              }
              const providers = Array.isArray(view?.providers) ? view.providers : [];
              for (const provider of providers) {
                const model = Array.isArray(provider?.models) ? provider.models[0] : undefined;
                if (provider?.providerId && model?.modelId) {
                  return { providerId: String(provider.providerId), modelId: String(model.modelId) };
                }
              }
            } catch {
              /* fall through */
            }
          }
          const providerSvc = optional("IProviderSettingsService");
          if (providerSvc && typeof providerSvc.getView === "function") {
            try {
              const view = await providerSvc.getView();
              const providers = Array.isArray(view?.providers) ? view.providers : [];
              const ordered = [
                ...providers.filter((p) => p.executable === true),
                ...providers.filter((p) => p.executable !== true),
              ];
              for (const provider of ordered) {
                const model = Array.isArray(provider?.models) ? provider.models[0] : undefined;
                if (provider?.providerId && model?.modelId) {
                  return { providerId: String(provider.providerId), modelId: String(model.modelId) };
                }
              }
            } catch {
              /* fall through */
            }
          }
          return { providerId: "zai-api", modelId: "GLM-4.7" };
        };
        const mapHistoryTask = (task) => {
          const base = mapOffPeakTask(task);
          if (!base) return undefined;
          const startedAt = typeof task.startedAt === "number" ? task.startedAt : undefined;
          const endedAt = typeof task.endedAt === "number" ? task.endedAt : undefined;
          const terminal =
            task.status === "completed" || task.status === "failed" || task.status === "cancelled";
          const end = terminal ? endedAt ?? Date.now() : Date.now();
          const durationMinutes =
            typeof startedAt === "number" ? Math.max(1, Math.round((end - startedAt) / 60000)) : undefined;
          return {
            ...base,
            taskId: base.id,
            ...(startedAt !== undefined ? { startedAt } : {}),
            ...(endedAt !== undefined ? { endedAt } : {}),
            ...(durationMinutes !== undefined ? { durationMinutes } : {}),
          };
        };
        try {
          if (action === "create") {
            if (typeof offSvc.createTask !== "function") return unavailable();
            const title = reqString(payload, "title", { nonEmpty: true }).trim();
            const prompt = reqString(payload, "prompt", { nonEmpty: true });
            if (!title) invalidParams("payload.title", "title is required");
            if (!prompt.trim()) invalidParams("payload.prompt", "prompt is required");
            const rawWorkspace =
              optString(payload, "workspacePath", { nonEmpty: true }) ??
              optString(params, "workspacePath", { nonEmpty: true });
            const workspacePath =
              rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : await defaultWorkspace();
            const workspaceIdentity =
              optString(payload, "workspaceIdentity", { nonEmpty: true }) ?? resolveIdentity(params);
            const permissionMode =
              optString(payload, "permissionMode", { nonEmpty: true }) ??
              optString(payload, "mode", { nonEmpty: true }) ??
              "default";
            const modelSelection = await resolveDefaultModelSelection();
            const paramsOut = {
              ...withIdentity(workspacePath, workspaceIdentity),
              title,
              prompt,
              permissionMode,
              modelSelection,
              ...(typeof payload.projectId === "string" || payload.projectId === null
                ? { projectId: payload.projectId }
                : {}),
              ...(typeof payload.hostId === "string" ? { hostId: payload.hostId } : {}),
              ...(Array.isArray(payload.additionalDirectories)
                ? { additionalDirectories: payload.additionalDirectories.map(String) }
                : {}),
              ...(typeof payload.boundSessionId === "string" && payload.boundSessionId
                ? { boundSessionId: payload.boundSessionId }
                : {}),
            };
            const result = await offSvc.createTask(paramsOut);
            if (result && result.ok === false) {
              const category = String(result.errorCategory ?? "unknown");
              const code = String(result.errorCode ?? "");
              throw upstreamError(new Error(`off-peak create failed: ${category}${code ? ` (${code})` : ""}`));
            }
            const rawTask =
              result && isPlainObject(result.task)
                ? result.task
                : result && typeof result.offPeakTaskId === "string"
                  ? result
                  : result && typeof result.id === "string"
                    ? result
                    : undefined;
            const task = mapOffPeakTask(rawTask);
            return {
              ok: true,
              ...(task ? { task } : {}),
              ...(result && typeof result.queuePosition === "number"
                ? { queuePosition: result.queuePosition }
                : {}),
              ...(typeof result?.ticketInitialState === "string"
                ? { ticketInitialState: result.ticketInitialState }
                : {}),
              ...(typeof result?.providerName === "string" ? { providerName: result.providerName } : {}),
            };
          }
          if (action === "update") {
            if (typeof offSvc.updateTask !== "function") return unavailable();
            const taskId = requireId();
            const patch = {};
            if (typeof payload.title === "string") patch.title = payload.title;
            if (typeof payload.prompt === "string") patch.prompt = payload.prompt;
            if (typeof payload.permissionMode === "string") patch.permissionMode = payload.permissionMode;
            else if (typeof payload.mode === "string") patch.permissionMode = payload.mode;
            if (payload.modelSelection === null) patch.modelSelection = null;
            else if (isPlainObject(payload.modelSelection)) patch.modelSelection = clone(payload.modelSelection);
            const task = await offSvc.updateTask(taskId, patch);
            const mapped = mapOffPeakTask(task);
            return { ok: true, ...(mapped ? { task: mapped } : {}) };
          }
          if (action === "pause") {
            if (typeof offSvc.pauseTask !== "function") return unavailable();
            const task = await offSvc.pauseTask(requireId());
            const mapped = mapOffPeakTask(task);
            return { ok: true, ...(mapped ? { task: mapped } : {}) };
          }
          if (action === "resume") {
            if (typeof offSvc.continueTask !== "function") return unavailable();
            const task = await offSvc.continueTask(requireId());
            const mapped = mapOffPeakTask(task);
            return { ok: true, ...(mapped ? { task: mapped } : {}) };
          }
          if (action === "cancel") {
            if (typeof offSvc.cancelTask !== "function") return unavailable();
            const task = await offSvc.cancelTask(requireId());
            const mapped = mapOffPeakTask(task);
            return { ok: true, ...(mapped ? { task: mapped } : {}) };
          }
          if (action === "delete") {
            if (typeof offSvc.deleteTask !== "function") return unavailable();
            await offSvc.deleteTask(requireId());
            return { ok: true };
          }
          if (id) {
            let task = null;
            if (typeof offSvc.get === "function") {
              task = await offSvc.get(id);
            } else if (typeof offSvc.list === "function") {
              const all = await offSvc.list();
              task = (Array.isArray(all) ? all : []).find((item) => String(item.offPeakTaskId) === id) ?? null;
            }
            if (!task) invalidParams("id", "off-peak task not found");
            const entry =
              typeof task.startedAt === "number" && task.historyDeletedAt === undefined
                ? mapHistoryTask(task)
                : undefined;
            return { ok: true, history: entry ? [entry] : [] };
          }
          if (typeof offSvc.list !== "function") return unavailable();
          const all = await offSvc.list();
          const history = (Array.isArray(all) ? all : [])
            .filter((task) => typeof task.startedAt === "number" && task.historyDeletedAt === undefined)
            .map(mapHistoryTask)
            .filter(Boolean);
          return { ok: true, history };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "automations.workflow": {
        const agentSvc = ctx.rawAgent ?? ctx.agent;
        if (!agentSvc) return unavailable();
        const action = reqEnum(params, "action", [
          "get",
          "updateMeta",
          "move",
          "listRuns",
          "saveFromRun",
          "findForRun",
          "launch",
        ]);
        const payload = optObject(params, "payload") ?? {};
        const rawId = optString(params, "id", { nonEmpty: true });
        const resolveWorkflowTarget = async ({ allowMissingWorkspace = false, preferOldName = false } = {}) => {
          let scope = optEnum(payload, "scope", ["project", "global"]) ??
            optEnum(params, "scope", ["project", "global"]);
          const primaryName = optString(payload, "name", { nonEmpty: true });
          const oldName = optString(payload, "oldName", { nonEmpty: true });
          let name = preferOldName
            ? oldName ??
              primaryName ??
              optString(payload, "workflowName", { nonEmpty: true }) ??
              optString(params, "name", { nonEmpty: true })
            : primaryName ??
              optString(payload, "workflowName", { nonEmpty: true }) ??
              optString(params, "name", { nonEmpty: true });
          let rawWorkspace =
            optString(payload, "workspacePath", { nonEmpty: true }) ??
            optString(params, "workspacePath", { nonEmpty: true });
          if (rawId) {
            if (rawId.startsWith("global:")) {
              scope = scope ?? "global";
              if (!name) name = rawId.slice("global:".length);
            } else if (rawId.startsWith("project:")) {
              scope = scope ?? "project";
              const rest = rawId.slice("project:".length);
              if (rawWorkspace && rest.startsWith(`${rawWorkspace}:`)) {
                if (!name) name = rest.slice(rawWorkspace.length + 1);
              } else if (rest.startsWith("/")) {
                const idx = rest.lastIndexOf(":");
                if (idx > 0) {
                  if (!rawWorkspace) rawWorkspace = rest.slice(0, idx);
                  if (!name) name = rest.slice(idx + 1);
                } else if (!name) {
                  name = rest;
                }
              } else if (!name) {
                name = rest;
              }
            } else if (!name) {
              name = rawId;
            }
          }
          if (!name) invalidParams("id", "workflow name is required");
          name = assertSafeIdValue(name, "name");
          scope = scope ?? "project";
          const identity =
            optString(payload, "workspaceIdentity", { nonEmpty: true }) ?? resolveIdentity(params);
          let workspacePath;
          if (rawWorkspace) workspacePath = await assertWorkspace(rawWorkspace);
          else if (scope === "project" && !allowMissingWorkspace) workspacePath = await defaultWorkspace();
          return { name, scope, workspacePath, workspaceIdentity: identity };
        };
        const workflowTargetFor = (ctxTarget, scope) => {
          if (scope === "global") {
            return {
              scope: "global",
              ...(ctxTarget.workspacePath ? { workspacePath: ctxTarget.workspacePath } : {}),
              ...(ctxTarget.workspaceIdentity ? { workspaceIdentity: ctxTarget.workspaceIdentity } : {}),
            };
          }
          return withIdentity(ctxTarget.workspacePath, ctxTarget.workspaceIdentity, { scope: "project" });
        };
        const mapWorkflowFromGet = async (result, fallbackName, scope, workspacePath) => {
          let updatedAt;
          if (typeof result?.path === "string" && result.path) {
            try {
              const info = await stat(result.path);
              if (Number.isFinite(info.mtimeMs)) updatedAt = info.mtimeMs;
            } catch {
              /* optional */
            }
          }
          const entry = {
            name: result?.name ?? fallbackName,
            description: result?.meta?.description ?? "",
            ...(typeof result?.meta?.whenToUse === "string" ? { whenToUse: result.meta.whenToUse } : {}),
            ...(result?.meta?.args ? { args: result.meta.args } : {}),
            scope: result?.scope ?? scope,
          };
          return mapWorkflowEntry(
            entry,
            typeof result?.script === "string" ? result.script : undefined,
            scope === "project" ? workspacePath : undefined,
            updatedAt,
          );
        };
        const cleanupCreatedSession = async (workspacePath, workspaceIdentity, sessionId) => {
          try {
            if (typeof ctx.dispatchAgentCommand === "function") {
              await ctx.dispatchAgentCommand(
                withIdentity(workspacePath, workspaceIdentity),
                { sessionId, type: "deleteSession", payload: {} },
              );
            }
          } catch {
            /* best-effort cleanup */
          }
          try {
            if (ctx.sessionSvc && typeof ctx.sessionSvc.closeSession === "function") {
              await ctx.sessionSvc.closeSession(
                withIdentity(workspacePath, workspaceIdentity, { sessionId }),
              );
            }
          } catch {
            /* best-effort cleanup */
          }
        };
        try {
          if (action === "get") {
            if (typeof agentSvc.getSavedWorkflow !== "function") return unavailable();
            const target = await resolveWorkflowTarget();
            const result = await agentSvc.getSavedWorkflow({
              ...workflowTargetFor(target, target.scope),
              name: target.name,
            });
            if (!result || result.ok !== true) {
              throw upstreamError(new Error(result?.reason ?? "workflow not found"));
            }
            const workflow = await mapWorkflowFromGet(
              result,
              target.name,
              result.scope ?? target.scope,
              target.workspacePath,
            );
            return { ok: true, workflow };
          }
          if (action === "updateMeta") {
            if (typeof agentSvc.updateSavedWorkflowMeta !== "function") return unavailable();
            const target = await resolveWorkflowTarget({ preferOldName: true });
            const destinationRaw =
              optString(payload, "name", { nonEmpty: true }) ??
              optString(params, "name", { nonEmpty: true }) ??
              target.name;
            const destinationName = assertSafeIdValue(destinationRaw, "name");
            const metaInput = isPlainObject(payload.meta) ? payload.meta : payload;
            const needsExisting =
              typeof metaInput.description !== "string" || destinationName !== target.name;
            let existing = null;
            if (needsExisting && typeof agentSvc.getSavedWorkflow === "function") {
              try {
                existing = await agentSvc.getSavedWorkflow({
                  ...workflowTargetFor(target, target.scope),
                  name: target.name,
                });
              } catch {
                existing = null;
              }
            }
            const fallbackMeta =
              existing?.ok === true && isPlainObject(existing.meta) ? existing.meta : {};
            const meta = normalizeWorkflowMetaInput(metaInput, fallbackMeta);
            const buildWorkflowResult = (name, extra = {}) => ({
              id: makeWorkflowId(
                target.scope,
                target.scope === "project" ? target.workspacePath : undefined,
                name,
              ),
              name,
              description: meta.description,
              ...(meta.whenToUse ? { whenToUse: meta.whenToUse } : {}),
              scope: target.scope,
              ...(target.scope === "project" && target.workspacePath
                ? { workspacePath: target.workspacePath }
                : {}),
              args: mapWorkflowArgs(meta.args),
              ...extra,
            });
            if (destinationName !== target.name) {
              if (
                !existing ||
                existing.ok !== true ||
                typeof existing.path !== "string" ||
                !existing.path
              ) {
                throw upstreamError(new Error("workflow not found for rename"));
              }
              let fileInfo = null;
              try {
                fileInfo = await lstat(existing.path);
              } catch {
                fileInfo = null;
              }
              if (!fileInfo) {
                throw upstreamError(new Error("workflow file is not accessible for rename"));
              }
              const base = basename(existing.path);
              const suffix = base.startsWith(`${target.name}.`)
                ? base.slice(target.name.length)
                : ".dwf.ts";
              const newPath = join(dirname(existing.path), `${destinationName}${suffix}`);
              let targetExists = true;
              try {
                await lstat(newPath);
              } catch (error) {
                if (error && error.code === "ENOENT") targetExists = false;
              }
              if (targetExists) {
                throw upstreamError(new Error(`workflow already exists: ${destinationName}`));
              }
              try {
                await rename(existing.path, newPath);
              } catch (error) {
                throw upstreamError(error);
              }
              let result;
              try {
                result = await agentSvc.updateSavedWorkflowMeta({
                  ...workflowTargetFor(target, target.scope),
                  name: destinationName,
                  meta,
                });
              } catch (error) {
                try {
                  await rename(newPath, existing.path);
                } catch {
                  /* best-effort rollback */
                }
                throw upstreamError(error);
              }
              if (!result || result.ok !== true) {
                try {
                  await rename(newPath, existing.path);
                } catch {
                  /* best-effort rollback */
                }
                throw upstreamError(new Error(result?.reason ?? "workflow update failed"));
              }
              return {
                ok: true,
                workflow: buildWorkflowResult(destinationName, { path: newPath }),
              };
            }
            const result = await agentSvc.updateSavedWorkflowMeta({
              ...workflowTargetFor(target, target.scope),
              name: target.name,
              meta,
            });
            if (!result || result.ok !== true) {
              throw upstreamError(new Error(result?.reason ?? "workflow update failed"));
            }
            return {
              ok: true,
              workflow: buildWorkflowResult(
                target.name,
                typeof result.path === "string" ? { path: result.path } : {},
              ),
            };
          }
          if (action === "move") {
            if (typeof agentSvc.moveSavedWorkflow !== "function") return unavailable();
            const target = await resolveWorkflowTarget({ allowMissingWorkspace: false });
            const result = await agentSvc.moveSavedWorkflow(
              withIdentity(target.workspacePath, target.workspaceIdentity, { name: target.name }),
            );
            if (!result || result.ok !== true) {
              throw upstreamError(new Error(result?.reason ?? "workflow move failed"));
            }
            return {
              ok: true,
              workflow: {
                id: makeWorkflowId("project", target.workspacePath, target.name),
                name: target.name,
                description: "",
                scope: "project",
                workspacePath: target.workspacePath,
                args: [],
              },
              ...(typeof result.from === "string" ? { from: result.from } : {}),
              ...(typeof result.to === "string" ? { to: result.to } : {}),
            };
          }
          if (action === "listRuns") {
            if (typeof agentSvc.listSavedWorkflowRuns !== "function") return unavailable();
            const target = await resolveWorkflowTarget({ allowMissingWorkspace: true });
            const rawLimit = optNumber(payload, "limit") ?? optNumber(params, "limit") ?? 50;
            const limit = Math.max(1, Math.min(50, Math.trunc(rawLimit)));
            const result = await agentSvc.listSavedWorkflowRuns({
              ...workflowTargetFor(target, target.scope),
              ...(target.name ? { name: target.name } : {}),
              limit,
            });
            const runs = (Array.isArray(result?.runs) ? result.runs : []).map(mapWorkflowRun);
            return {
              ok: true,
              runs,
              ...(result?.truncated === true ? { truncated: true } : {}),
            };
          }
          if (action === "saveFromRun") {
            if (typeof agentSvc.saveSavedWorkflowFromRun !== "function") return unavailable();
            const rawWorkspace =
              optString(payload, "workspacePath", { nonEmpty: true }) ??
              optString(params, "workspacePath", { nonEmpty: true });
            const workspacePath =
              rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : await defaultWorkspace();
            const workspaceIdentity =
              optString(payload, "workspaceIdentity", { nonEmpty: true }) ?? resolveIdentity(params);
            const runId = assertSafeIdValue(
              optString(payload, "runId", { nonEmpty: true }) ??
                optString(params, "runId", { nonEmpty: true }) ??
                "",
              "runId",
            );
            const nameRaw =
              optString(payload, "name", { nonEmpty: true }) ??
              optString(params, "name", { nonEmpty: true });
            if (!nameRaw) invalidParams("payload.name", "workflow name is required");
            const name = assertSafeIdValue(nameRaw, "name");
            const metaInput = isPlainObject(payload.meta) ? payload.meta : payload;
            const meta = normalizeWorkflowMetaInput(metaInput);
            const scope = optEnum(payload, "scope", ["project", "global"]) ?? "project";
            const overwrite = optBool(payload, "overwrite") === true;
            const result = await agentSvc.saveSavedWorkflowFromRun(
              withIdentity(workspacePath, workspaceIdentity, {
                runId,
                name,
                meta,
                scope,
                overwrite,
              }),
            );
            if (!result || result.ok !== true) {
              throw upstreamError(new Error(result?.reason ?? "workflow save failed"));
            }
            return {
              ok: true,
              workflow: {
                id: makeWorkflowId(scope, scope === "project" ? workspacePath : undefined, name),
                name: result.name ?? name,
                description: meta.description,
                ...(meta.whenToUse ? { whenToUse: meta.whenToUse } : {}),
                scope: result.scope === "global" ? "global" : scope,
                ...(scope === "project" ? { workspacePath } : {}),
                args: mapWorkflowArgs(meta.args),
              },
              ...(typeof result.path === "string" ? { path: result.path } : {}),
              ...(typeof result.overwritten === "boolean" ? { overwritten: result.overwritten } : {}),
              ...(typeof result.shadowing === "string" ? { shadowing: result.shadowing } : {}),
            };
          }
          if (action === "findForRun") {
            if (typeof agentSvc.findSavedWorkflowForRun !== "function") return unavailable();
            const rawWorkspace =
              optString(payload, "workspacePath", { nonEmpty: true }) ??
              optString(params, "workspacePath", { nonEmpty: true });
            const workspacePath =
              rawWorkspace !== undefined ? await assertWorkspace(rawWorkspace) : await defaultWorkspace();
            const workspaceIdentity =
              optString(payload, "workspaceIdentity", { nonEmpty: true }) ?? resolveIdentity(params);
            const runId = assertSafeIdValue(
              optString(payload, "runId", { nonEmpty: true }) ??
                optString(params, "runId", { nonEmpty: true }) ??
                "",
              "runId",
            );
            let candidates;
            if (Array.isArray(payload.candidates)) {
              candidates = payload.candidates.slice(0, 8).map((item, index) => {
                if (!isPlainObject(item) || typeof item.name !== "string" || !item.name.trim()) {
                  invalidParams(`payload.candidates[${index}]`, "candidate name is required");
                }
                const scope = item.scope === "global" ? "global" : item.scope === "project" ? "project" : undefined;
                return { name: assertSafeIdValue(item.name, "name"), ...(scope ? { scope } : {}) };
              });
            }
            const result = await agentSvc.findSavedWorkflowForRun(
              withIdentity(workspacePath, workspaceIdentity, {
                runId,
                ...(candidates ? { candidates } : {}),
              }),
            );
            let workflow;
            if (isPlainObject(result?.entry)) {
              const entryScope = result.entry.scope === "global" ? "global" : "project";
              workflow = mapWorkflowEntry(
                { ...result.entry, scope: entryScope },
                undefined,
                entryScope === "project" ? workspacePath : undefined,
              );
            }
            return {
              ok: true,
              ...(workflow ? { workflow } : {}),
              ...(typeof result?.match === "string" ? { match: result.match } : {}),
              ...(isPlainObject(result?.runArgs) ? { runArgs: clone(result.runArgs) } : {}),
            };
          }
          if (action === "launch") {
            const target = await resolveWorkflowTarget({ allowMissingWorkspace: false });
            if (typeof ctx.dispatchAgentCommand !== "function") {
              throw upstreamError(new Error("agent command dispatch is unavailable"));
            }
            const workspacePath = target.workspacePath ?? (await defaultWorkspace());
            const workspaceIdentity = target.workspaceIdentity;
            const workspaceId = workspaceIdentity?.trim() || workspacePath;
            const baseTarget = withIdentity(workspacePath, workspaceIdentity);
            let createAck;
            try {
              createAck = await ctx.dispatchAgentCommand(baseTarget, {
                sessionId: undefined,
                type: "createSession",
                payload: { workspaceId },
              });
            } catch (error) {
              throw upstreamError(error);
            }
            const createdSessionId =
              createAck && typeof createAck.result?.sessionId === "string"
                ? createAck.result.sessionId
                : undefined;
            if (
              !(createAck?.status === "accepted" || createAck?.status === "duplicate") ||
              createAck?.result?.type !== "createSession" ||
              !createdSessionId
            ) {
              throw upstreamError(
                new Error(createAck?.message ?? createAck?.reasonCode ?? "createSession rejected"),
              );
            }
            const args = isPlainObject(payload.args) ? clone(payload.args) : undefined;
            let startAck;
            try {
              startAck = await ctx.dispatchAgentCommand(baseTarget, {
                sessionId: createdSessionId,
                type: "startSavedWorkflow",
                payload: {
                  name: target.name,
                  scope: target.scope,
                  ...(args && Object.keys(args).length > 0 ? { args } : {}),
                },
              });
            } catch (error) {
              await cleanupCreatedSession(workspacePath, workspaceIdentity, createdSessionId);
              throw upstreamError(error);
            }
            if (
              startAck?.status !== "accepted" ||
              startAck?.result?.type !== "startSavedWorkflow"
            ) {
              await cleanupCreatedSession(workspacePath, workspaceIdentity, createdSessionId);
              throw upstreamError(
                new Error(startAck?.message ?? startAck?.reasonCode ?? "startSavedWorkflow rejected"),
              );
            }
            return {
              ok: true,
              sessionId: createdSessionId,
              workflow: {
                id: makeWorkflowId(target.scope, target.scope === "project" ? workspacePath : undefined, target.name),
                name: target.name,
                description: "",
                scope: target.scope,
                ...(target.scope === "project" ? { workspacePath } : {}),
                args: [],
              },
              ...(typeof startAck.result.runId === "string" ? { runId: startAck.result.runId } : {}),
              ...(typeof startAck.result.toolCallId === "string"
                ? { toolCallId: startAck.result.toolCallId }
                : {}),
            };
          }
          return { ok: false, message: "unsupported workflow action" };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error);
        }
      }
      case "automations.mutate": {
        const agentSvc = ctx.rawAgent ?? ctx.agent;
        if (!agentSvc) return unavailable();
        const action = reqEnum(params, "action", [
          "create",
          "update",
          "delete",
          "toggle",
          "runNow",
          "deleteWorkflow",
          "runWorkflow",
        ]);
        const id = optString(params, "id", { nonEmpty: true });
        const payload = optObject(params, "payload") ?? {};
        const findAutomation = async (automationId) => {
          const all = typeof agentSvc.listAllAutomations === "function" ? await agentSvc.listAllAutomations() : [];
          return (Array.isArray(all) ? all : []).find((item) => item.automationId === automationId);
        };
        const automationTarget = async (automationId) => {
          const automation = await findAutomation(automationId);
          if (!automation) invalidParams("id", "automation not found");
          const rawPath = typeof payload.workspacePath === "string" && payload.workspacePath ? payload.workspacePath : automation.workspacePath;
          const workspacePath = rawPath ? await assertWorkspace(rawPath) : await defaultWorkspace();
          const workspaceIdentity =
            typeof payload.workspaceIdentity === "string" && payload.workspaceIdentity
              ? payload.workspaceIdentity
              : automation.workspaceIdentity;
          return { automation, target: withIdentity(workspacePath, workspaceIdentity) };
        };
        const secrets = [];
        try {
          if (action === "create") {
            const workspacePath =
              typeof payload.workspacePath === "string" && payload.workspacePath
                ? await assertWorkspace(payload.workspacePath)
                : await defaultWorkspace();
            const workspaceIdentity =
              typeof payload.workspaceIdentity === "string" && payload.workspaceIdentity ? payload.workspaceIdentity : undefined;
            const title = reqString(payload, "title");
            const prompt = reqString(payload, "prompt");
            const ruleInput = isPlainObject(payload.scheduleRule) ? payload.scheduleRule : undefined;
            const scheduleRule = ruleInput ? normalizeAutomationRuleInput(ruleInput) : undefined;
            let cronExpr = automationCronExpr(payload);
            if (!cronExpr && scheduleRule) cronExpr = cronExprFromScheduleRule(scheduleRule);
            if (!cronExpr) invalidParams("payload.cronExpr", "schedule is required");
            const recurring =
              optBool(payload, "recurring") ??
              (typeof ruleInput?.recurring === "boolean" ? ruleInput.recurring : true);
            const maxRunsInput =
              payload.maxRuns !== undefined && payload.maxRuns !== null
                ? optNumber(payload, "maxRuns")
                : typeof ruleInput?.maxRuns === "number"
                  ? ruleInput.maxRuns
                  : undefined;
            const endAtInput =
              payload.endAt !== undefined && payload.endAt !== null
                ? optNumber(payload, "endAt")
                : typeof ruleInput?.endDate === "number"
                  ? ruleInput.endDate
                  : undefined;
            const mode =
              optString(payload, "mode", { nonEmpty: true }) ??
              optString(payload, "permissionMode", { nonEmpty: true });
            const created = await agentSvc.createAutomation(
              withIdentity(workspacePath, workspaceIdentity, {
                title,
                prompt,
                cronExpr,
                recurring,
                ...(optNumber(payload, "relativeDelayMinutes") !== undefined
                  ? { relativeDelayMinutes: optNumber(payload, "relativeDelayMinutes") }
                  : {}),
                ...(maxRunsInput !== undefined ? { maxRuns: maxRunsInput } : {}),
                ...(endAtInput !== undefined ? { endAt: endAtInput } : {}),
                ...(mode ? { mode } : {}),
                ...(isPlainObject(payload.modelSelection) ? { modelSelection: payload.modelSelection } : {}),
                ...(payload.projectId !== undefined ? { projectId: payload.projectId } : {}),
                ...(scheduleRule ? { scheduleRule } : {}),
              }),
            );
            if (created && payload.enabled === false) {
              await agentSvc.setAutomationEnabled({
                ...withIdentity(workspacePath, workspaceIdentity),
                automationId: created.automationId,
                enabled: false,
              });
            }
            return {
              ok: true,
              result: created
                ? mapAutomation(
                    payload.enabled === false
                      ? { ...created, enabled: false, lifecycleStatus: "paused" }
                      : created,
                  )
                : undefined,
            };
          }
          if (action === "deleteWorkflow") {
            const scope = optEnum(payload, "scope", ["project", "global"]) ??
              (typeof id === "string" && id.startsWith("global:") ? "global" : "project");
            const name =
              optString(payload, "name", { nonEmpty: true }) ??
              (typeof id === "string" ? (id.includes(":") ? id.slice(id.indexOf(":") + 1) : id) : undefined);
            if (!name) invalidParams("id", "workflow name is required");
            const rawWorkspace =
              typeof payload.workspacePath === "string" && payload.workspacePath
                ? payload.workspacePath
                : typeof params.workspacePath === "string" && params.workspacePath
                  ? params.workspacePath
                  : undefined;
            let target;
            if (scope === "global") {
              target = { scope: "global" };
            } else {
              const workspacePath = rawWorkspace ? await assertWorkspace(rawWorkspace) : await defaultWorkspace();
              const workspaceIdentity =
                typeof payload.workspaceIdentity === "string" && payload.workspaceIdentity
                  ? payload.workspaceIdentity
                  : undefined;
              target = withIdentity(workspacePath, workspaceIdentity, { scope: "project" });
            }
            const result = await agentSvc.deleteSavedWorkflow({ ...target, name });
            if (result && result.ok === false) {
              throw upstreamError(new Error(result.reason ?? "delete workflow failed"));
            }
            return { ok: true, result: redactDeep(result ?? {}) };
          }
          if (action === "runWorkflow") {
            const name =
              optString(payload, "name", { nonEmpty: true }) ??
              (typeof id === "string" ? (id.includes(":") ? id.slice(id.indexOf(":") + 1) : id) : undefined);
            if (!name) invalidParams("id", "workflow name is required");
            const rawWorkspace =
              typeof payload.workspacePath === "string" && payload.workspacePath
                ? payload.workspacePath
                : typeof params.workspacePath === "string" && params.workspacePath
                  ? params.workspacePath
                  : undefined;
            const workspacePath = rawWorkspace ? await assertWorkspace(rawWorkspace) : await defaultWorkspace();
            const sessionId =
              optString(payload, "sessionId", { nonEmpty: true }) ??
              optString(params, "sessionId", { nonEmpty: true });
            if (!sessionId) invalidParams("payload.sessionId", "sessionId is required to run a saved workflow");
            if (typeof ctx.dispatchAgentCommand !== "function") {
              return { ok: false, message: "workflow runner unavailable" };
            }
            const scope = optEnum(payload, "scope", ["project", "global"]);
            const args = isPlainObject(payload.args) ? payload.args : undefined;
            const workspaceIdentity =
              typeof payload.workspaceIdentity === "string" && payload.workspaceIdentity
                ? payload.workspaceIdentity
                : undefined;
            const ack = await ctx.dispatchAgentCommand(
              withIdentity(workspacePath, workspaceIdentity, { sessionId }),
              {
                sessionId,
                type: "startSavedWorkflow",
                payload: { name, ...(scope ? { scope } : {}), ...(args ? { args } : {}) },
              },
            );
            return { ok: true, result: { ack: redactDeep(ack) } };
          }
          if (action === "update") {
            const automationId = id ?? optString(payload, "automationId", { nonEmpty: true });
            if (!automationId) invalidParams("id", "id is required");
            const { automation, target } = await automationTarget(automationId);
            const patch = {};
            if (typeof payload.title === "string") patch.title = payload.title;
            if (typeof payload.prompt === "string") patch.prompt = payload.prompt;
            const ruleInput = isPlainObject(payload.scheduleRule) ? payload.scheduleRule : undefined;
            if (typeof payload.cronExpr === "string") patch.cronExpr = payload.cronExpr;
            else if (typeof payload.scheduleText === "string") {
              const cronExpr = automationCronExpr(payload);
              if (cronExpr) patch.cronExpr = cronExpr;
            }
            if (typeof payload.mode === "string" || payload.mode === null) patch.mode = payload.mode;
            else if (typeof payload.permissionMode === "string" || payload.permissionMode === null) {
              patch.mode = payload.permissionMode;
            }
            if (typeof payload.recurring === "boolean") patch.recurring = payload.recurring;
            else if (typeof ruleInput?.recurring === "boolean") patch.recurring = ruleInput.recurring;
            if (typeof payload.maxRuns === "number" || payload.maxRuns === null) patch.maxRuns = payload.maxRuns;
            else if (typeof ruleInput?.maxRuns === "number" || ruleInput?.maxRuns === null) {
              patch.maxRuns = ruleInput.maxRuns;
            }
            if (typeof payload.endAt === "number" || payload.endAt === null) patch.endAt = payload.endAt;
            else if (typeof ruleInput?.endDate === "number" || ruleInput?.endDate === null) {
              patch.endAt = ruleInput.endDate;
            }
            if (payload.modelSelection !== undefined) patch.modelSelection = payload.modelSelection;
            if (payload.scheduleRule !== undefined) {
              if (payload.scheduleRule === null) {
                patch.scheduleRule = null;
              } else if (isPlainObject(payload.scheduleRule)) {
                const normalizedRule = normalizeAutomationRuleInput(payload.scheduleRule, automation.scheduleRule);
                patch.scheduleRule = normalizedRule;
                if (typeof payload.cronExpr !== "string" && typeof payload.scheduleText !== "string") {
                  const derivedCron = cronExprFromScheduleRule(normalizedRule);
                  if (derivedCron) patch.cronExpr = derivedCron;
                }
              } else {
                invalidParams("payload.scheduleRule", "scheduleRule must be an object or null");
              }
            }
            if (typeof payload.scheduleEditedByUser === "boolean") {
              patch.scheduleEditedByUser = payload.scheduleEditedByUser;
            } else if (payload.scheduleRule !== undefined || typeof payload.cronExpr === "string" || typeof payload.scheduleText === "string") {
              patch.scheduleEditedByUser = true;
            }
            const updated = await agentSvc.updateAutomation({
              ...target,
              automationId,
              ...patch,
            });
            if (typeof payload.enabled === "boolean" && payload.enabled !== automation.enabled) {
              await agentSvc.setAutomationEnabled({
                ...target,
                automationId,
                enabled: payload.enabled,
              });
            }
            return { ok: true, result: updated ? mapAutomation(updated) : undefined };
          }
          if (action === "delete") {
            const automationId = id ?? optString(payload, "automationId", { nonEmpty: true });
            if (!automationId) invalidParams("id", "id is required");
            const { target } = await automationTarget(automationId);
            await agentSvc.deleteAutomation({ ...target, automationId });
            return { ok: true };
          }
          if (action === "toggle") {
            const automationId = id ?? optString(payload, "automationId", { nonEmpty: true });
            if (!automationId) invalidParams("id", "id is required");
            const { automation, target } = await automationTarget(automationId);
            const enabled =
              typeof payload.enabled === "boolean" ? payload.enabled : !automation.enabled;
            await agentSvc.setAutomationEnabled({ ...target, automationId, enabled });
            return { ok: true, result: { id: automationId, enabled } };
          }
          if (action === "runNow") {
            const automationId = id ?? optString(payload, "automationId", { nonEmpty: true });
            if (!automationId) invalidParams("id", "id is required");
            const { target } = await automationTarget(automationId);
            const result = await agentSvc.runAutomationNow({ ...target, automationId });
            return { ok: true, result: redactDeep(result ?? {}) };
          }
          return { ok: false, message: "unsupported automation action" };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error, secrets);
        }
      }
      case "bots.list": {
        const botsSvc = optional("IBotsService");
        if (!botsSvc) return unavailable();
        let storageIssues = [];
        if (typeof botsSvc.getStorageIssues === "function") {
          const rawIssues = await botsSvc.getStorageIssues();
          storageIssues = Array.isArray(rawIssues)
            ? rawIssues.map((issue) => ({
                kind: issue?.kind,
                filename: issue?.filename,
                fingerprint: issue?.fingerprint,
              }))
            : [];
        }
        const readOrFallback = async (read, fallback) => {
          try {
            return await read();
          } catch (error) {
            if (storageIssues.length > 0) return fallback;
            throw error;
          }
        };
        const statusResult = await readOrFallback(
          () => (typeof botsSvc.getStatus === "function" ? botsSvc.getStatus() : Promise.resolve(null)),
          null,
        );
        const botsResult = await readOrFallback(
          () => (typeof botsSvc.listBots === "function" ? botsSvc.listBots() : Promise.resolve([])),
          [],
        );
        const workspaceRefsRaw = await readOrFallback(
          () =>
            typeof botsSvc.listWorkspaceRefs === "function"
              ? botsSvc.listWorkspaceRefs()
              : Promise.resolve([]),
          [],
        );
        const botStatesRaw = await readOrFallback(
          () => (typeof botsSvc.getBotStates === "function" ? botsSvc.getBotStates() : Promise.resolve([])),
          [],
        );
        const botsRaw = Array.isArray(botsResult) ? botsResult : [];
        let runtime = Array.isArray(statusResult?.botRuntime)
          ? statusResult.botRuntime.map(mapBotRuntime).filter((entry) => entry.botId)
          : [];
        if (runtime.length === 0 && botsRaw.length > 0) {
          runtime = botsRaw.map((bot) => ({
            botId: String(bot.id),
            provider: String(bot.provider ?? ""),
            status: bot.enabled === false ? "disabled" : "idle",
          }));
        }
        const runtimeById = new Map(runtime.map((entry) => [entry.botId, entry]));
        const workspaceRefs = (Array.isArray(workspaceRefsRaw) ? workspaceRefsRaw : []).map(
          mapBotWorkspaceRef,
        );
        const bots = botsRaw.map((bot) => {
          const mapped = mapBot(bot, runtimeById.get(bot.id));
          mapped.allowedWorkspaces = normalizeAllowedWorkspacesWithRefs(
            bot.allowedWorkspaces,
            workspaceRefsRaw,
          );
          return mapped;
        });
        const botStates = (Array.isArray(botStatesRaw) ? botStatesRaw : []).map(mapBotState);
        return {
          available: true,
          running: true,
          bots,
          runtime,
          workspaceRefs,
          botStates,
          storageIssues,
        };
      }
      case "bots.mutate": {
        const botsSvc = optional("IBotsService");
        if (!botsSvc) return unavailable();
        const action = reqEnum(params, "action", [
          "save",
          "delete",
          "removeSecret",
          "unbind",
          "createBindCode",
          "beginFeishu",
          "pollFeishu",
          "beginWeixin",
          "pollWeixin",
          "recoverStorage",
          "setGroupEnabled",
          "retryPrivateDelivery",
          "reconcileGroupResult",
          "resendGroupResult",
          "getGroupMemberNames",
          "status",
          "test",
          "toggle",
          "resetState",
        ]);
        const id = optString(params, "id", { nonEmpty: true });
        const payload = optObject(params, "payload") ?? {};
        const listBots = async () => {
          const list = typeof botsSvc.listBots === "function" ? await botsSvc.listBots() : [];
          return Array.isArray(list) ? list : [];
        };
        const pickSecret = (value) =>
          typeof value === "string" && !isMaskedSecret(value) ? value : undefined;
        const secrets = [
          payload.secret,
          payload.token,
          payload.botToken,
          payload.appSecret,
          payload.credentialValue,
          payload.webhookSecret,
          payload.webhookSecretValue,
          params.secret,
          params.token,
          params.botToken,
          params.appSecret,
          params.credentialValue,
          params.webhookSecret,
          params.webhookSecretValue,
          isPlainObject(payload.bot) ? payload.bot.credentialValue : undefined,
          isPlainObject(payload.bot) ? payload.bot.webhookSecretValue : undefined,
        ].filter((value) => typeof value === "string" && !isMaskedSecret(value));
        const botIdFrom = (source = payload) =>
          id ??
          optString(source, "botId", { nonEmpty: true }) ??
          optString(source, "id", { nonEmpty: true }) ??
          optString(params, "botId", { nonEmpty: true });
        const getRuntimeFor = async (botId) => {
          try {
            if (typeof botsSvc.getStatus !== "function") return undefined;
            const statuses = await botsSvc.getStatus();
            const entry = (statuses?.botRuntime ?? []).find((item) => item?.botId === botId);
            return entry ? mapBotRuntime(entry) : undefined;
          } catch {
            return undefined;
          }
        };
        const mappedResult = async (bot) => mapBot(bot, await getRuntimeFor(bot.id));
        const resolvePollingBot = async (requestedId, predicate) => {
          const bots = await listBots();
          if (requestedId) {
            const found = bots.find((bot) => bot.id === requestedId);
            if (!found) invalidParams("botId", "bot not found");
            return found;
          }
          const candidates = bots.filter(predicate);
          if (candidates.length === 1) return candidates[0];
          invalidParams("botId", "botId is required");
        };
        try {
          if (action === "save") {
            const bots = await listBots();
            const rawBotInput = isPlainObject(payload.bot) ? payload.bot : payload;
            const requestedId =
              id ??
              optString(rawBotInput, "id", { nonEmpty: true }) ??
              optString(payload, "id", { nonEmpty: true });
            const existing = requestedId ? bots.find((bot) => bot.id === requestedId) : undefined;
            const botId =
              existing?.id ??
              (requestedId && requestedId.trim()
                ? requestedId.trim()
                : `bot-${randomUUID()}`);
            const provider =
              optString(rawBotInput, "provider", { nonEmpty: true }) ?? existing?.provider;
            if (!provider) invalidParams("payload.provider", "provider is required");
            if (!["telegram", "webhook", "feishu", "lark", "weixin", "discord", "wecom"].includes(provider)) {
              invalidParams("payload.provider", "unsupported provider");
            }
            const name =
              typeof rawBotInput.name === "string"
                ? rawBotInput.name
                : existing?.name ?? "";
            const enabled =
              typeof rawBotInput.enabled === "boolean"
                ? rawBotInput.enabled
                : existing
                  ? existing.enabled !== false
                  : true;
            const defaultAllowedCommands = {
              status: true,
              new: true,
              workspace: true,
              model: true,
              mode: true,
              thoughtLevel: true,
              reply: true,
            };
            const requestedAllowedWorkspaces = Array.isArray(rawBotInput.allowedWorkspaces)
              ? rawBotInput.allowedWorkspaces
              : existing?.allowedWorkspaces
                ? existing.allowedWorkspaces
                : ["*"];
            const allowedWorkspaces = await normalizeAllowedWorkspacesForBot(
              botsSvc,
              requestedAllowedWorkspaces,
            );
            const botConfig = {
              ...(existing ?? {}),
              id: botId,
              name,
              provider,
              enabled,
              allowedWorkspaces,
              allowedCommands: isPlainObject(rawBotInput.allowedCommands)
                ? clone(rawBotInput.allowedCommands)
                : existing?.allowedCommands ?? defaultAllowedCommands,
              currentOptions: isPlainObject(rawBotInput.currentOptions)
                ? clone(rawBotInput.currentOptions)
                : existing?.currentOptions ?? {},
              replyMode:
                typeof rawBotInput.replyMode === "string" && rawBotInput.replyMode
                  ? rawBotInput.replyMode
                  : existing?.replyMode ??
                    (provider === "feishu" || provider === "lark"
                      ? "streaming_card"
                      : "assistant_changes"),
            };
            for (const key of [
              "webhookUrl",
              "webhookAuthHeaderName",
              "feishuAppId",
              "providerUserId",
              "displayName",
            ]) {
              if (!Object.prototype.hasOwnProperty.call(rawBotInput, key)) continue;
              if (rawBotInput[key] === null) delete botConfig[key];
              else if (typeof rawBotInput[key] === "string") botConfig[key] = rawBotInput[key];
            }
            const explicitCredential =
              pickSecret(rawBotInput.credentialValue) ??
              pickSecret(payload.credentialValue) ??
              pickSecret(params.credentialValue);
            const explicitWebhookSecret =
              pickSecret(rawBotInput.webhookSecretValue) ??
              pickSecret(payload.webhookSecretValue) ??
              pickSecret(params.webhookSecretValue);
            const legacySecret =
              pickSecret(payload.secret) ??
              pickSecret(rawBotInput.secret) ??
              pickSecret(params.secret);
            const credentialValue =
              explicitCredential ?? (provider === "telegram" ? legacySecret : undefined);
            const webhookSecretValue =
              explicitWebhookSecret ?? (provider === "webhook" ? legacySecret : undefined);
            if (credentialValue) secrets.push(credentialValue);
            if (webhookSecretValue) secrets.push(webhookSecretValue);
            const saved = await botsSvc.saveBot({
              bot: botConfig,
              ...(credentialValue ? { credentialValue } : {}),
              ...(webhookSecretValue ? { webhookSecretValue } : {}),
            });
            const mapped = await mappedResult(saved);
            return { ok: true, result: mapped, bot: mapped };
          }
          if (action === "delete") {
            const botId = botIdFrom();
            if (!botId) invalidParams("id", "id is required");
            await botsSvc.deleteBot(botId);
            return { ok: true };
          }
          if (action === "removeSecret") {
            const botId = botIdFrom();
            if (!botId) invalidParams("id", "id is required");
            const updated = await botsSvc.removeBotSecret(botId);
            const mapped = await mappedResult(updated);
            return { ok: true, result: mapped, bot: mapped };
          }
          if (action === "unbind") {
            const botId = botIdFrom();
            if (!botId) invalidParams("id", "id is required");
            const bots = await listBots();
            const existing = bots.find((bot) => bot.id === botId);
            if (!existing) invalidParams("id", "bot not found");
            if (existing.provider === "weixin") {
              const updated = await botsSvc.removeBotSecret(botId);
              const mapped = await mappedResult(updated);
              return { ok: true, result: mapped, bot: mapped };
            }
            const nextBot = { ...existing };
            delete nextBot.providerUserId;
            delete nextBot.displayName;
            const saved = await botsSvc.saveBot({ bot: nextBot });
            await botsSvc.resetBotState(botId);
            const mapped = await mappedResult(saved);
            return { ok: true, result: mapped, bot: mapped };
          }
          if (action === "createBindCode") {
            const botId = botIdFrom();
            if (!botId) invalidParams("botId", "botId is required");
            const ttlMs = optNumber(payload, "ttlMs") ?? optNumber(params, "ttlMs");
            const rawAllowedWorkspaces = Array.isArray(payload.allowedWorkspaces)
              ? payload.allowedWorkspaces
              : Array.isArray(params.allowedWorkspaces)
                ? params.allowedWorkspaces
                : undefined;
            const allowedWorkspaces =
              rawAllowedWorkspaces !== undefined
                ? await normalizeAllowedWorkspacesForBot(botsSvc, rawAllowedWorkspaces)
                : undefined;
            const result = await botsSvc.createBindCode({
              botId,
              ...(ttlMs !== undefined ? { ttlMs } : {}),
              ...(allowedWorkspaces ? { allowedWorkspaces } : {}),
            });
            const bind = {
              botId,
              code: String(result?.code ?? ""),
              expiresAt: Number(result?.expiresAt ?? 0),
              ...(ttlMs !== undefined ? { ttlMs } : {}),
            };
            return { ok: true, result: bind, ...bind };
          }
          if (action === "beginFeishu") {
            const domain =
              optEnum(payload, "domain", ["feishu", "lark"]) ??
              optEnum(params, "domain", ["feishu", "lark"]);
            const botId = botIdFrom();
            const result = await botsSvc.beginFeishuRegistration(
              domain ? { domain } : undefined,
            );
            const begin = {
              ...(botId ? { botId } : {}),
              deviceCode: String(result?.deviceCode ?? ""),
              qrUrl: String(result?.qrUrl ?? ""),
              userCode: String(result?.userCode ?? ""),
              interval: Number(result?.interval ?? 5),
              expiresAt: Number(result?.expiresAt ?? 0),
              domain: result?.domain === "lark" ? "lark" : "feishu",
              ...(result?.pollDomain ? { pollDomain: result.pollDomain } : {}),
            };
            return { ok: true, result: begin, ...begin };
          }
          if (action === "pollFeishu") {
            const deviceCode =
              optString(payload, "deviceCode", { nonEmpty: true }) ??
              optString(params, "deviceCode", { nonEmpty: true });
            if (!deviceCode) invalidParams("payload.deviceCode", "deviceCode is required");
            const domain =
              optEnum(payload, "domain", ["feishu", "lark"]) ??
              optEnum(params, "domain", ["feishu", "lark"]);
            const pollDomain =
              optEnum(payload, "pollDomain", ["feishu", "lark"]) ??
              optEnum(params, "pollDomain", ["feishu", "lark"]);
            const botId = botIdFrom();
            const result = await botsSvc.pollFeishuRegistration({
              deviceCode,
              ...(domain ? { domain } : {}),
              ...(pollDomain ? { pollDomain } : {}),
            });
            if (result?.status === "success") {
              const appSecret = typeof result.appSecret === "string" ? result.appSecret : "";
              if (!appSecret) throw new Error("Feishu registration succeeded without app secret");
              secrets.push(appSecret);
              const existing = await resolvePollingBot(
                botId,
                (bot) =>
                  (bot.provider === "feishu" || bot.provider === "lark") && !bot.credentialRef,
              );
              const nextName =
                typeof result.appName === "string" && result.appName.trim()
                  ? result.appName.trim()
                  : existing.name;
              const saved = await botsSvc.saveBot({
                bot: { ...existing, name: nextName, feishuAppId: result.appId },
                credentialValue: appSecret,
              });
              const mapped = await mappedResult(saved);
              const success = {
                status: "success",
                appId: result.appId,
                domain: result.domain,
                ...(result.appName ? { appName: result.appName } : {}),
                ...(result.openId ? { openId: result.openId } : {}),
                botId: saved.id,
                bot: mapped,
              };
              return { ok: true, result: success, ...success };
            }
            if (result?.status === "pending") {
              const pending = {
                status: "pending",
                interval: Number(result.interval ?? 5),
                domain: result.domain,
                ...(result.pollDomain ? { pollDomain: result.pollDomain } : {}),
                ...(botId ? { botId } : {}),
              };
              return { ok: true, result: pending, ...pending };
            }
            const terminal = {
              status: String(result?.status ?? "error"),
              domain: result?.domain,
              ...(typeof result?.message === "string" && result.message
                ? { message: result.message }
                : {}),
              ...(botId ? { botId } : {}),
            };
            return { ok: true, result: terminal, ...terminal };
          }
          if (action === "beginWeixin") {
            const botId = botIdFrom();
            const result = await botsSvc.beginWeixinRegistration();
            const begin = {
              ...(botId ? { botId } : {}),
              qrCode: String(result?.qrCode ?? ""),
              qrUrl: String(result?.qrUrl ?? ""),
              interval: Number(result?.interval ?? 3),
              expiresAt: Number(result?.expiresAt ?? 0),
            };
            return { ok: true, result: begin, ...begin };
          }
          if (action === "pollWeixin") {
            const qrCode =
              optString(payload, "qrCode", { nonEmpty: true }) ??
              optString(params, "qrCode", { nonEmpty: true });
            if (!qrCode) invalidParams("payload.qrCode", "qrCode is required");
            const botId = botIdFrom();
            const result = await botsSvc.pollWeixinRegistration({ qrCode });
            if (result?.status === "success") {
              const botToken = typeof result.botToken === "string" ? result.botToken : "";
              if (!botToken) throw new Error("Weixin registration succeeded without bot token");
              secrets.push(botToken);
              const existing = await resolvePollingBot(
                botId,
                (bot) => bot.provider === "weixin" && !bot.credentialRef,
              );
              const nextBot = { ...existing };
              if (typeof result.botId === "string" && result.botId) {
                nextBot.providerUserId = result.botId;
                nextBot.displayName = result.botId;
              }
              if (Object.prototype.hasOwnProperty.call(nextBot, "webhookUrl")) {
                delete nextBot.webhookUrl;
              }
              const saved = await botsSvc.saveBot({
                bot: nextBot,
                credentialValue: botToken,
              });
              const mapped = await mappedResult(saved);
              const success = {
                status: "success",
                ...(typeof result.botId === "string" && result.botId
                  ? { botId: result.botId }
                  : {}),
                bot: mapped,
              };
              return { ok: true, result: success, ...success };
            }
            if (result?.status === "pending" || result?.status === "scanned") {
              const pending = {
                status: result.status,
                interval: Number(result.interval ?? 3),
                ...(botId ? { botId } : {}),
              };
              return { ok: true, result: pending, ...pending };
            }
            const terminal = {
              status: String(result?.status ?? "error"),
              ...(typeof result?.message === "string" && result.message
                ? { message: result.message }
                : {}),
              ...(botId ? { botId } : {}),
            };
            return { ok: true, result: terminal, ...terminal };
          }
          if (action === "recoverStorage") {
            const rawIssues = Array.isArray(params.issues)
              ? params.issues
              : Array.isArray(payload.issues)
                ? payload.issues
                : null;
            if (!rawIssues) invalidParams("issues", "issues must be an array");
            if (rawIssues.length === 0 || rawIssues.length > 2) {
              invalidParams("issues", "issues must contain 1 or 2 storage issues");
            }
            const seenKinds = new Set();
            const issues = rawIssues.map((issue, index) => {
              if (!isPlainObject(issue)) {
                invalidParams(`issues[${index}]`, "storage issue must be an object");
              }
              if (issue.kind !== "config" && issue.kind !== "state") {
                invalidParams(`issues[${index}].kind`, "storage issue kind must be config or state");
              }
              if (typeof issue.filename !== "string" || issue.filename.length === 0) {
                invalidParams(`issues[${index}].filename`, "storage issue filename must be a non-empty string");
              }
              if (typeof issue.fingerprint !== "string" || issue.fingerprint.length === 0) {
                invalidParams(`issues[${index}].fingerprint`, "storage issue fingerprint must be a non-empty string");
              }
              if (seenKinds.has(issue.kind)) {
                invalidParams("issues", "storage issues must not contain duplicate kinds");
              }
              seenKinds.add(issue.kind);
              return {
                kind: issue.kind,
                filename: issue.filename,
                fingerprint: issue.fingerprint,
              };
            });
            await botsSvc.recoverStorage(issues);
            return { ok: true };
          }
          if (action === "setGroupEnabled") {
            const botId = botIdFrom();
            const chatId = reqString(payload, "chatId");
            const enabled = reqBool(payload, "enabled");
            if (!botId) invalidParams("botId", "botId is required");
            await botsSvc.setGroupEnabled({ botId, chatId, enabled });
            return { ok: true };
          }
          if (action === "retryPrivateDelivery") {
            const botId = botIdFrom();
            const deliveryId = reqString(payload, "deliveryId");
            if (!botId) invalidParams("botId", "botId is required");
            await botsSvc.retryPrivateDelivery({ botId, deliveryId });
            return { ok: true };
          }
          if (action === "reconcileGroupResult") {
            const botId = botIdFrom();
            const chatId = reqString(payload, "chatId");
            const deliveryId = reqString(payload, "deliveryId");
            const received = reqBool(payload, "received");
            const threadId = optString(payload, "threadId", { nonEmpty: true });
            if (!botId) invalidParams("botId", "botId is required");
            if (typeof botsSvc.reconcileGroupResult !== "function") {
              return { available: false, reason: "service_unavailable" };
            }
            const result = await botsSvc.reconcileGroupResult({
              botId,
              chatId,
              deliveryId,
              ...(threadId ? { threadId } : {}),
              received,
            });
            return { ok: true, result: result ? redactDeep(result) : undefined };
          }
          if (action === "resendGroupResult") {
            const botId = botIdFrom();
            const chatId = reqString(payload, "chatId");
            const deliveryId = reqString(payload, "deliveryId");
            const threadId = optString(payload, "threadId", { nonEmpty: true });
            if (!botId) invalidParams("botId", "botId is required");
            if (typeof botsSvc.resendGroupResult !== "function") {
              return { available: false, reason: "service_unavailable" };
            }
            const result = await botsSvc.resendGroupResult({
              botId,
              chatId,
              deliveryId,
              ...(threadId ? { threadId } : {}),
            });
            return { ok: true, result: result ? redactDeep(result) : undefined };
          }
          if (action === "getGroupMemberNames") {
            const botId = botIdFrom();
            const chatId = reqString(payload, "chatId");
            if (!botId) invalidParams("botId", "botId is required");
            if (typeof botsSvc.getGroupMemberNames !== "function") {
              return { available: false, reason: "service_unavailable" };
            }
            const names = await botsSvc.getGroupMemberNames({ botId, chatId });
            return { ok: true, result: isPlainObject(names) ? names : {} };
          }
          if (action === "status") {
            const statusResult =
              typeof botsSvc.getStatus === "function" ? await botsSvc.getStatus() : null;
            const runtime = Array.isArray(statusResult?.botRuntime)
              ? statusResult.botRuntime.map(mapBotRuntime).filter((entry) => entry.botId)
              : [];
            const status = {
              botsCount: Number(statusResult?.botsCount ?? 0),
              enabledBotsCount: Number(statusResult?.enabledBotsCount ?? 0),
              contextsCount: Number(statusResult?.contextsCount ?? 0),
              runtime,
            };
            return { ok: true, result: status, runtime };
          }
          if (action === "test") {
            const botId = botIdFrom();
            if (!botId) invalidParams("id", "id is required");
            const result = await botsSvc.testBot(botId);
            const message = sanitizeMessage(result?.message ?? "", secrets);
            const testResult = {
              ok: result?.ok === true,
              message,
              ...(typeof result?.name === "string" ? { name: result.name } : {}),
              ...(typeof result?.provider === "string" ? { provider: result.provider } : {}),
            };
            return { ok: true, result: testResult, message };
          }
          if (action === "toggle") {
            const botId = botIdFrom();
            if (!botId) invalidParams("id", "id is required");
            const bots = await listBots();
            const existing = bots.find((bot) => bot.id === botId);
            if (!existing) invalidParams("id", "bot not found");
            const enabled =
              typeof payload.enabled === "boolean" ? payload.enabled : !existing.enabled;
            const saved = await botsSvc.saveBot({ bot: { ...existing, enabled } });
            const mapped = await mappedResult(saved ?? { ...existing, enabled });
            return { ok: true, result: mapped, bot: mapped };
          }
          if (action === "resetState") {
            const contextKey =
              optString(payload, "contextKey", { nonEmpty: true }) ??
              id ??
              optString(payload, "id", { nonEmpty: true }) ??
              optString(payload, "botId", { nonEmpty: true });
            if (!contextKey) invalidParams("id", "id is required");
            await botsSvc.resetBotState(contextKey);
            return { ok: true };
          }
          return { ok: false, message: "unsupported bot action" };
        } catch (error) {
          if (error && error.isBridgeError) throw error;
          throw upstreamError(error, secrets);
        }
      }
      default:
        throw new M3BridgeError("bridge.method_not_found", `Unknown method: ${method}`, { method });
    }
  } catch (error) {
    if (error && error.isBridgeError) throw error;
    const safeMessage = sanitizeMessage(
      error && typeof error.message === "string" ? error.message : String(error ?? "upstream error"),
    );
    throw upstreamError(new Error(safeMessage));
  }
}

export default { handleM3Request, M3_METHODS };
