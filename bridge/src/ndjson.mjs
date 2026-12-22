import { format } from 'node:util';

export class BridgeError extends Error {
  constructor(code, message, details, retryable) {
    super(message || code);
    this.name = 'BridgeError';
    this.code = code;
    if (details !== undefined) this.details = details;
    if (retryable !== undefined) this.retryable = retryable;
  }
}

export function isPlainObject(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/**
 * NDJSON transport for the bridge:
 *  - stdout is reserved for one-line JSON frames (events + responses)
 *  - every log line goes to stderr
 *  - io = { emit(event, params), log(message) } is handed to the backend
 */
export function createNdjsonTransport({
  input = process.stdin,
  output = process.stdout,
  error = process.stderr,
  logPrefix = '[bridge]',
} = {}) {
  let backpressured = false;
  const drainWaiters = [];
  let closed = false;

  output.on('drain', () => {
    backpressured = false;
    while (drainWaiters.length) drainWaiters.shift()();
  });
  output.on('error', (err) => {
    backpressured = false;
    while (drainWaiters.length) drainWaiters.shift()();
    if (err && err.code === 'EPIPE') return;
    try {
      error.write(`${logPrefix} stdout error: ${err?.message || err}\n`);
    } catch {
      // stderr may be closed too; nothing else to do
    }
  });

  function writeJsonLine(obj) {
    if (closed) return false;
    let line;
    try {
      line = `${JSON.stringify(obj)}\n`;
    } catch (err) {
      log(`failed to serialize frame: ${err?.message || err}`);
      return false;
    }
    let ok = true;
    try {
      ok = output.write(line);
    } catch (err) {
      try {
        error.write(`${logPrefix} write failed: ${err?.message || err}\n`);
      } catch {
        // ignore
      }
      ok = false;
    }
    if (!ok) backpressured = true;
    return ok;
  }

  function log(message) {
    let text;
    if (typeof message === 'string') text = message;
    else text = format(message);
    if (!text.endsWith('\n')) text += '\n';
    for (const line of text.replace(/\n$/, '').split('\n')) {
      try {
        error.write(line.length ? `${logPrefix} ${line}\n` : '\n');
      } catch {
        // ignore
      }
    }
  }

  const io = {
    emit(event, params) {
      return writeJsonLine({ event, params: params === undefined ? {} : params });
    },
    log(message) {
      log(message);
    },
    isBackpressured() {
      return backpressured;
    },
    isWritable() {
      return !backpressured;
    },
    waitForDrain() {
      if (!backpressured) return Promise.resolve();
      return new Promise((resolve) => drainWaiters.push(resolve));
    },
  };

  return {
    io,
    log,
    writeResult(id, result) {
      return writeJsonLine({ id, result: result === undefined ? null : result });
    },
    writeError(id, err) {
      const payload = { code: err.code, message: err.message };
      if (err.details !== undefined) payload.details = err.details;
      if (err.retryable !== undefined) payload.retryable = err.retryable;
      return writeJsonLine({ id, error: payload });
    },
    writeRaw(obj) {
      return writeJsonLine(obj);
    },
    waitForDrain() {
      return io.waitForDrain();
    },
    flush() {
      return new Promise((resolve) => {
        if (closed || output.writableLength === 0) {
          resolve();
          return;
        }
        let done = false;
        const finish = () => {
          if (done) return;
          done = true;
          clearTimeout(timer);
          resolve();
        };
        const timer = setTimeout(finish, 250);
        try {
          output.write('', finish);
        } catch {
          finish();
        }
      });
    },
    markClosed() {
      closed = true;
      backpressured = false;
      while (drainWaiters.length) drainWaiters.shift()();
    },
  };
}

/**
 * Read stdin line by line without assuming complete lines arrive per chunk.
 * Calls onLine(rawLine, lineNumber) for every line (including blank ones; caller decides).
 */
export function attachLineReader(input, { onLine, onEnd, onError } = {}) {
  let buffer = '';
  let lineNumber = 0;
  let ended = false;

  const emitLine = (raw) => {
    let line = raw;
    if (line.endsWith('\r')) line = line.slice(0, -1);
    lineNumber += 1;
    onLine?.(line, lineNumber);
  };
  const finish = () => {
    if (ended) return;
    ended = true;
    if (buffer.length > 0) {
      emitLine(buffer);
      buffer = '';
    }
    onEnd?.();
  };

  input.setEncoding?.('utf8');
  input.on('data', (chunk) => {
    if (ended) return;
    buffer += typeof chunk === 'string' ? chunk : chunk.toString('utf8');
    let idx;
    while ((idx = buffer.indexOf('\n')) !== -1) {
      const raw = buffer.slice(0, idx);
      buffer = buffer.slice(idx + 1);
      emitLine(raw);
    }
  });
  input.on('end', finish);
  input.on('close', finish);
  input.on('error', (err) => {
    onError?.(err);
    finish();
  });
}