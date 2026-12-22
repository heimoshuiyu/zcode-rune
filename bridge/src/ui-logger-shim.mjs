// Logging shim for UI helper modules bundled into the Node bridge.
// The real renderer logger touches window/import.meta.env; bundled helpers only
// need stderr diagnostics without pulling React/DOM code into the bundle.
function formatArg(value) {
  if (typeof value === "string") return value;
  if (value instanceof Error) return `${value.name}: ${value.message}`;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

function write(level, args) {
  try {
    const line = args.map(formatArg).join(" ");
    process.stderr.write(`[ui:${level}] ${line}\n`);
  } catch {
    /* logging must never break the bridge */
  }
}

export const logger = {
  debug: (...args) => write("debug", args),
  info: (...args) => write("info", args),
  warn: (...args) => write("warn", args),
  error: (...args) => write("error", args),
  lifecycle: {
    info: (...args) => write("info", args),
    warn: (...args) => write("warn", args),
    error: (...args) => write("error", args),
  },
  trace: (traceId, level, ...args) => write(level, [`[trace:${traceId}]`, ...args]),
};

export function isLoggerLevelEnabled() {
  return true;
}

export function logMemoryDiagnostics(line) {
  write("info", [line]);
}

export default logger;
