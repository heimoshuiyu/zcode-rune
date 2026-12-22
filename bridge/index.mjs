#!/usr/bin/env node
import process from 'node:process';
import { format } from 'node:util';
import {
  BridgeError,
  attachLineReader,
  createNdjsonTransport,
  isPlainObject,
} from './src/ndjson.mjs';

const BRIDGE_VERSION = '0.1.0';

const USAGE = `Usage: node bridge/index.mjs <--demo|--live> [options]

Modes:
  --demo                      Offline in-memory demo backend (no @zcode/* imports)
  --live                      Live ZCode Local Host backend (dynamically imports src/live.mjs)

Options:
  --zcode-root <path>         ZCode repository root (live)
  --zcode-cli <path>          Path to built zcode CLI bundle (live)
  --provider-config <path>    Provider config JSON path (live)
  --data-dir <path>           Isolated data directory (live)
  --demo-rate <N>             Demo replay chunks/second, default 50, range 1..2000
  --demo-chunk-chars <N>      Demo delta chunk length, default 160
  --demo-auto-approve-ms <N>  Auto-resolve demo permissions after N ms
  --demo-loop                 Loop mega replay after completion
  --demo-seed <N>             Deterministic demo content seed, default 1
  --demo-deterministic-clock  Use a deterministic demo clock
  --demo-data <dir>           Optional demo fixture directory (reserved)
`;

function parseNumber(raw, flag, { integer = false, min = -Infinity, max = Infinity } = {}) {
  const value = Number(raw);
  if (raw === '' || raw === undefined || raw === null || !Number.isFinite(value)) {
    throw new Error(`${flag} expects a number, got ${JSON.stringify(raw)}`);
  }
  if (integer && !Number.isInteger(value)) {
    throw new Error(`${flag} expects an integer, got ${JSON.stringify(raw)}`);
  }
  if (value < min || value > max) {
    throw new Error(`${flag} must be between ${min} and ${max}, got ${raw}`);
  }
  return value;
}

function parseArgs(argv) {
  const opts = {
    mode: null,
    demo: false,
    live: false,
    zcodeRoot: null,
    zcodeCli: null,
    providerConfig: null,
    dataDir: null,
    demoData: null,
    demoRate: 50,
    demoChunkChars: 160,
    demoAutoApproveMs: null,
    demoLoop: false,
    demoSeed: 1,
    demoDeterministicClock: false,
  };

  const takesValue = new Set([
    '--zcode-root',
    '--zcode-cli',
    '--provider-config',
    '--data-dir',
    '--demo-rate',
    '--demo-chunk-chars',
    '--demo-auto-approve-ms',
    '--demo-seed',
    '--demo-data',
  ]);

  for (let i = 0; i < argv.length; i += 1) {
    let arg = argv[i];
    let inlineValue;
    const eq = arg.indexOf('=');
    if (arg.startsWith('--') && eq !== -1) {
      inlineValue = arg.slice(eq + 1);
      arg = arg.slice(0, eq);
    }
    const nextValue = () => {
      if (inlineValue !== undefined) return inlineValue;
      if (i + 1 >= argv.length) throw new Error(`${arg} requires a value`);
      i += 1;
      return argv[i];
    };
    const rejectInline = () => {
      if (inlineValue !== undefined) throw new Error(`${arg} does not take a value`);
    };

    switch (arg) {
      case '--demo':
        rejectInline();
        opts.demo = true;
        break;
      case '--live':
        rejectInline();
        opts.live = true;
        break;
      case '--demo-loop':
        rejectInline();
        opts.demoLoop = true;
        break;
      case '--demo-deterministic-clock':
        rejectInline();
        opts.demoDeterministicClock = true;
        break;
      case '--help':
      case '-h':
        return { help: true, opts };
      case '--zcode-root':
        opts.zcodeRoot = nextValue();
        break;
      case '--zcode-cli':
        opts.zcodeCli = nextValue();
        break;
      case '--provider-config':
        opts.providerConfig = nextValue();
        break;
      case '--data-dir':
        opts.dataDir = nextValue();
        break;
      case '--demo-data':
        opts.demoData = nextValue();
        break;
      case '--demo-rate':
        opts.demoRate = parseNumber(nextValue(), '--demo-rate', { min: 1, max: 2000 });
        break;
      case '--demo-chunk-chars':
        opts.demoChunkChars = parseNumber(nextValue(), '--demo-chunk-chars', {
          integer: true,
          min: 1,
          max: 65536,
        });
        break;
      case '--demo-auto-approve-ms':
        opts.demoAutoApproveMs = parseNumber(nextValue(), '--demo-auto-approve-ms', {
          integer: true,
          min: 0,
          max: 3600000,
        });
        break;
      case '--demo-seed':
        opts.demoSeed = parseNumber(nextValue(), '--demo-seed', { integer: true });
        break;
      default: {
        if (takesValue.has(arg)) {
          throw new Error(`unknown option ${arg}`);
        }
        throw new Error(`unknown argument: ${argv[i]}`);
      }
    }
  }

  if (opts.demo && opts.live) throw new Error('--demo and --live are mutually exclusive');
  const bundledStandalone = Boolean(
    globalThis.__ZCODE_BUNDLED_ROOT__ || globalThis.__ZCODE_BUNDLED_MODULES__,
  );
  if (opts.live) opts.mode = 'live';
  else if (opts.demo) opts.mode = 'demo';
  else opts.mode = bundledStandalone ? 'live' : 'demo';
  return { help: false, opts };
}

function normalizeError(err) {
  if (err && typeof err === 'object') {
    const code = typeof err.code === 'string' ? err.code : null;
    if (code && (code.startsWith('bridge.') || code.startsWith('zcode.'))) {
      const out = { code, message: err.message || code };
      if (err.details !== undefined) out.details = err.details;
      if (err.retryable !== undefined) out.retryable = err.retryable;
      return out;
    }
  }
  const message = err && typeof err.message === 'string' ? err.message : String(err);
  const out = { code: 'bridge.internal_error', message };
  const stack = err && typeof err.stack === 'string' ? err.stack : undefined;
  out.details = stack ? { stack } : {};
  return out;
}

async function main() {
  let parsed;
  try {
    parsed = parseArgs(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`${USAGE}\nerror: ${err.message}\n`);
    process.exitCode = 2;
    return;
  }
  if (parsed.help) {
    process.stderr.write(USAGE);
    process.exitCode = 0;
    return;
  }
  const opts = parsed.opts;

  const transport = createNdjsonTransport({
    input: process.stdin,
    output: process.stdout,
    error: process.stderr,
  });
  const io = transport.io;

  // Redirect console output to stderr so stdout only ever carries NDJSON frames.
  for (const method of ['log', 'info', 'debug', 'warn', 'error', 'trace', 'dir']) {
    console[method] = (...args) => {
      transport.log(format(...args));
    };
  }

  // Live mode isolation: let the ZCode data dir honor --data-dir for in-process reads.
  if (opts.mode === 'live' && opts.dataDir) {
    process.env.ZCODE_DATA_BASE_DIR = opts.dataDir;
  }

  let backend = null;
  let readyInfo = null;
  let ready = false;
  let shuttingDown = false;
  const queue = [];
  const inFlightIds = new Set();
  const inFlightPromises = new Set();

  const sendFatalError = (code, message, details) => {
    try {
      io.emit('bridge.error', {
        code,
        message,
        requestId: null,
        fatal: true,
        ...(details !== undefined ? { details } : {}),
      });
    } catch {
      // ignore
    }
  };

  async function shutdown(code = 0) {
    if (shuttingDown) return;
    shuttingDown = true;
    try {
      if (backend && typeof backend.close === 'function') {
        await backend.close();
      }
    } catch (err) {
      io.log(`close failed: ${err?.stack || err}`);
    }
    if (inFlightPromises.size > 0) {
      await Promise.allSettled([...inFlightPromises]);
    }
    await transport.flush();
    transport.markClosed();
    process.exit(code);
  }

  const respondError = (id, error) => {
    transport.writeError(id, error);
  };

  async function dispatch(req) {
    const { id, method, params } = req;
    inFlightIds.add(id);
    const task = (async () => {
      try {
        let result;
        if (method === 'hello') {
          result = { info: readyInfo, now: Date.now() };
        } else if (method === 'ping') {
          result = { pong: true, now: Date.now() };
          if (params && params.nonce !== undefined) result.nonce = params.nonce;
        } else if (opts.mode === 'live' && method.startsWith('demo.')) {
          throw new BridgeError('bridge.method_not_found', `Unknown method: ${method}`, {
            method,
          });
        } else if (!backend || typeof backend.handle !== 'function') {
          throw new BridgeError('bridge.internal_error', 'Backend is not initialized');
        } else {
          result = await backend.handle(method, params ?? {});
        }
        transport.writeResult(id, result);
      } catch (err) {
        transport.writeError(id, normalizeError(err));
      } finally {
        inFlightIds.delete(id);
      }
    })();
    inFlightPromises.add(task);
    task.finally(() => inFlightPromises.delete(task));
  }

  function acceptLine(rawLine, lineNumber) {
    if (typeof rawLine !== 'string') return;
    if (rawLine.trim() === '') return;

    let parsedLine;
    try {
      parsedLine = JSON.parse(rawLine);
    } catch (err) {
      queuedOrSend(null, {
        code: 'bridge.invalid_json',
        message: `Invalid JSON on line ${lineNumber}: ${err.message}`,
        details: { line: lineNumber, cause: err.message },
      });
      return;
    }

    if (!isPlainObject(parsedLine)) {
      queuedOrSend(null, {
        code: 'bridge.invalid_request',
        message: 'Request must be a JSON object',
        details: { reason: 'request must be a JSON object' },
      });
      return;
    }

    const { id, method, params } = parsedLine;
    if (!Number.isSafeInteger(id) || id < 0) {
      queuedOrSend(null, {
        code: 'bridge.invalid_request',
        message: 'Request id must be a non-negative safe integer',
        details: { reason: 'id must be a non-negative safe integer' },
      });
      return;
    }
    if (typeof method !== 'string' || method.length === 0) {
      queuedOrSend(id, {
        code: 'bridge.invalid_request',
        message: 'Request method must be a non-empty string',
        details: { reason: 'method must be a non-empty string' },
      });
      return;
    }

    let requestParams = params;
    if (requestParams === undefined) requestParams = {};
    if (!isPlainObject(requestParams)) {
      queuedOrSend(id, {
        code: 'bridge.invalid_params',
        message: 'params must be a JSON object',
        details: { issues: [{ path: 'params', message: 'must be an object' }] },
      });
      return;
    }

    if (inFlightIds.has(id)) {
      queuedOrSend(id, {
        code: 'bridge.invalid_request',
        message: `Duplicate in-flight request id: ${id}`,
        details: { reason: 'duplicate in-flight id' },
      });
      return;
    }

    if (!ready) {
      queue.push({ kind: 'request', id, method, params: requestParams });
      return;
    }
    void dispatch({ id, method, params: requestParams });
  }

  function queuedOrSend(id, error) {
    if (!ready) {
      queue.push({ kind: 'error', id, error });
      return;
    }
    respondError(id, error);
  }

  async function flushQueue() {
    const items = queue.splice(0, queue.length);
    for (const item of items) {
      if (item.kind === 'error') respondError(item.id, item.error);
      else void dispatch(item);
    }
  }

  let ending = false;
  attachLineReader(process.stdin, {
    onLine: acceptLine,
    onEnd: () => {
      if (ending) return;
      ending = true;
      queueMicrotask(() => {
        void shutdown(0);
      });
    },
    onError: (err) => {
      io.log(`stdin error: ${err?.message || err}`);
    },
  });

  process.on('SIGINT', () => {
    void shutdown(0);
  });
  process.on('SIGTERM', () => {
    void shutdown(0);
  });
  process.on('uncaughtException', (err) => {
    sendFatalError('bridge.internal_uncaught', err?.message || String(err), {
      stack: err?.stack,
    });
    void shutdown(1);
  });
  process.on('unhandledRejection', (reason) => {
    io.log(`unhandled rejection: ${reason?.stack || reason}`);
  });

  try {
    if (opts.mode === 'live') {
      const liveMod = await import('./src/live.mjs');
      if (typeof liveMod.createLiveBackend !== 'function') {
        throw new BridgeError(
          'bridge.internal_error',
          'src/live.mjs does not export createLiveBackend(opts, io)',
        );
      }
      backend = await liveMod.createLiveBackend(opts, io);
    } else {
      const demoMod = await import('./src/demo.mjs');
      backend = await demoMod.createDemoBackend(opts, io);
    }
    if (!backend || typeof backend.init !== 'function' || typeof backend.handle !== 'function') {
      throw new BridgeError('bridge.internal_error', 'Backend must provide init() and handle()');
    }
    const info = await backend.init();
    if (!info || typeof info !== 'object') {
      throw new BridgeError('bridge.internal_error', 'Backend init() did not return BridgeInfo');
    }
    readyInfo = info;
    ready = true;
    io.emit('bridge.ready', readyInfo);
    await flushQueue();
  } catch (err) {
    const normalized = normalizeError(err);
    sendFatalError(normalized.code, normalized.message, normalized.details);
    await transport.flush();
    transport.markClosed();
    process.exit(1);
  }
}

main().catch((err) => {
  try {
    process.stderr.write(`fatal: ${err?.stack || err}\n`);
  } catch {
    // ignore
  }
  process.exit(1);
});