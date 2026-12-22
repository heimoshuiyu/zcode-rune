#!/usr/bin/env node
// Headless demo benchmark for zcode-rune: runs --demo with Rune's --trace,
// polls /proc/<pid>/status VmRSS, then prints a Markdown table and writes JSON.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const TMP_ROOT = path.join(os.tmpdir(), 'zcode-rune');
const DEFAULT_TRACE = path.join(TMP_ROOT, 'zcode-rune-trace.jsonl');
const DEFAULT_OUT = path.join(TMP_ROOT, 'zcode-rune-bench.json');

function usage() {
  console.log(`Usage: node scripts/bench-stream.mjs [options]

Runs zcode-rune --demo --trace <jsonl> --duration <sec> --fps 60, samples
/proc/<pid>/status VmRSS, prints a Markdown table and writes JSON.

Options:
  --duration SEC       trace length in seconds (default 10)
  --fps N              trace/video fps (default 60)
  --size WxH           viewport size forwarded to zcode-rune
  --scale N            device scale factor forwarded to zcode-rune
  --bin PATH           zcode-rune binary (default: auto-detect, or ZCODE_RUNE_BIN)
  --trace PATH         trace JSONL path (default ${DEFAULT_TRACE})
  --out PATH           JSON report path (default ${DEFAULT_OUT})
  --timeout SEC        wall-clock safety timeout in seconds (default 300)
  --label NAME         label shown in the report (default "zcode-rune --demo")
  --extra ARG          extra arg passed to zcode-rune (repeatable)
  --demo-rate N        forwarded shorthand for --extra --demo-rate --extra N
  --demo-chunk-chars N forwarded shorthand
  --demo-auto-approve-ms N forwarded shorthand
  -h, --help           show this help`);
}

function fail(message, code = 2) {
  console.error(`bench-stream: ${message}`);
  process.exit(code);
}

function positiveNumber(name, raw, { integer = false } = {}) {
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0 || (integer && !Number.isInteger(value))) {
    fail(`${name} must be a positive ${integer ? 'integer' : 'number'}, got: ${raw}`);
  }
  return value;
}

const opts = {
  duration: 10,
  fps: 60,
  bin: null,
  trace: DEFAULT_TRACE,
  out: DEFAULT_OUT,
  timeoutMs: 300_000,
  label: 'zcode-rune --demo',
  extra: [],
  size: null,
  scale: null,
};

const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i += 1) {
  const arg = argv[i];
  const need = () => {
    if (i + 1 >= argv.length) fail(`${arg} needs a value`);
    i += 1;
    return argv[i];
  };
  switch (arg) {
    case '--duration': opts.duration = positiveNumber('--duration', need()); break;
    case '--fps': opts.fps = positiveNumber('--fps', need(), { integer: true }); break;
    case '--bin': opts.bin = need(); break;
    case '--trace': opts.trace = path.resolve(need()); break;
    case '--out': opts.out = path.resolve(need()); break;
    case '--timeout': opts.timeoutMs = positiveNumber('--timeout', need()) * 1000; break;
    case '--label': opts.label = need(); break;
    case '--size': opts.size = need(); break;
    case '--scale': opts.scale = positiveNumber('--scale', need()); break;
    case '--extra': opts.extra.push(need()); break;
    case '--demo-rate':
      opts.extra.push('--demo-rate', need()); break;
    case '--demo-chunk-chars':
      opts.extra.push('--demo-chunk-chars', need()); break;
    case '--demo-auto-approve-ms':
      opts.extra.push('--demo-auto-approve-ms', need()); break;
    case '-h':
    case '--help':
      usage();
      process.exit(0);
      break;
    default:
      fail(`unknown option: ${arg} (try --help)`);
  }
}

function isExecutable(file) {
  try {
    fs.accessSync(file, fs.constants.X_OK);
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
}

function resolveBinary(explicit) {
  if (explicit) {
    const candidate = path.isAbsolute(explicit) ? explicit : path.resolve(process.cwd(), explicit);
    if (!isExecutable(candidate)) fail(`--bin is not executable: ${candidate}`, 127);
    return candidate;
  }
  const candidates = [];
  if (process.env.ZCODE_RUNE_BIN) candidates.push(path.resolve(process.env.ZCODE_RUNE_BIN));
  if (process.env.CARGO_TARGET_DIR) {
    candidates.push(path.join(process.env.CARGO_TARGET_DIR, 'debug', 'zcode-rune'));
    candidates.push(path.join(process.env.CARGO_TARGET_DIR, 'release', 'zcode-rune'));
  }
  candidates.push(
    path.join(ROOT, 'target', 'debug', 'zcode-rune'),
    path.join(ROOT, 'target', 'release', 'zcode-rune'),
    path.join(TMP_ROOT, 'zcode-rune-target', 'debug', 'zcode-rune'),
    path.join(TMP_ROOT, 'zcode-rune-target', 'release', 'zcode-rune'),
  );
  for (const candidate of candidates) {
    if (isExecutable(candidate)) return candidate;
  }
  fail(`zcode-rune binary not found; build it first (cd ${ROOT} && cargo build) or set ZCODE_RUNE_BIN / --bin`, 127);
}

function round(value, digits = 3) {
  if (value == null || !Number.isFinite(value)) return null;
  const factor = 10 ** digits;
  return Math.round(value * factor) / factor;
}

function percentile(sorted, p) {
  if (sorted.length === 0) return null;
  if (sorted.length === 1) return sorted[0];
  const pos = (sorted.length - 1) * p;
  const lo = Math.floor(pos);
  const hi = Math.ceil(pos);
  const frac = pos - lo;
  return sorted[lo] + (sorted[hi] - sorted[lo]) * frac;
}

function stats(values, digits = 3) {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const sum = sorted.reduce((a, b) => a + b, 0);
  return {
    count: sorted.length,
    min: round(sorted[0], digits),
    p50: round(percentile(sorted, 0.50), digits),
    p95: round(percentile(sorted, 0.95), digits),
    p99: round(percentile(sorted, 0.99), digits),
    max: round(sorted[sorted.length - 1], digits),
    mean: round(sum / sorted.length, digits),
  };
}

function fmt(value, digits = 2) {
  return value == null || !Number.isFinite(value) ? 'n/a' : value.toFixed(digits);
}

async function main() {
  const bin = resolveBinary(opts.bin);
  const tracePath = path.resolve(opts.trace);
  const outPath = path.resolve(opts.out);
  const logPath = outPath.replace(/\.json$/i, '') + '.log';
  fs.mkdirSync(TMP_ROOT, { recursive: true });
  fs.mkdirSync(path.dirname(tracePath), { recursive: true });
  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.rmSync(tracePath, { force: true });

  const tmpHome = fs.mkdtempSync(path.join(TMP_ROOT, 'zcode-rune-bench-home-'));
  const realHome = process.env.HOME || os.homedir();
  const env = {
    ...process.env,
    HOME: tmpHome,
    XDG_CONFIG_HOME: path.join(tmpHome, '.config'),
    XDG_CACHE_HOME: path.join(tmpHome, '.cache'),
    XDG_DATA_HOME: path.join(tmpHome, '.local', 'share'),
    VK_ICD_FILENAMES: process.env.VK_ICD_FILENAMES || '/usr/share/vulkan/icd.d/lvp_icd.json',
    WGPU_BACKEND: process.env.WGPU_BACKEND || 'vulkan',
    WGPU_ADAPTER_NAME: process.env.WGPU_ADAPTER_NAME || 'llvmpipe',
    RUNE_A11Y_WARN: '0',
  };
  fs.mkdirSync(env.XDG_CONFIG_HOME, { recursive: true });
  fs.mkdirSync(env.XDG_CACHE_HOME, { recursive: true });
  fs.mkdirSync(env.XDG_DATA_HOME, { recursive: true });
  const realFonts = path.join(realHome, '.local', 'share', 'fonts');
  if (fs.existsSync(realFonts) && !fs.existsSync(path.join(env.XDG_DATA_HOME, 'fonts'))) {
    fs.symlinkSync(realFonts, path.join(env.XDG_DATA_HOME, 'fonts'));
  }

  const binArgs = ['--demo', ...opts.extra];
  binArgs.push('--trace', tracePath, '--duration', String(opts.duration), '--fps', String(opts.fps));
  if (opts.size) binArgs.push('--size', opts.size);
  if (opts.scale != null) binArgs.push('--scale', String(opts.scale));
  const command = [bin, ...binArgs];

  console.error(`[bench] ${command.join(' ')}`);
  console.error(`[bench] trace=${tracePath} rss poll=50ms`);

  const startedAt = new Date().toISOString();
  const wallStart = process.hrtime.bigint();
  let stdout = '';
  let stderr = '';
  let peakRssKb = 0;
  let rssSamples = 0;
  let timedOut = false;
  let exited = false;

  let child;
  try {
    child = spawn(bin, binArgs, { cwd: ROOT, env, stdio: ['ignore', 'pipe', 'pipe'] });
  } catch (error) {
    fs.rmSync(tmpHome, { recursive: true, force: true });
    fail(`failed to spawn ${bin}: ${error.message}`, 1);
  }

  child.stdout.setEncoding('utf8');
  child.stderr.setEncoding('utf8');
  child.stdout.on('data', (chunk) => {
    stdout += chunk;
    if (stdout.length > 65_536) stdout = stdout.slice(-65_536);
  });
  child.stderr.on('data', (chunk) => {
    stderr += chunk;
    if (stderr.length > 65_536) stderr = stderr.slice(-65_536);
    process.stderr.write(chunk);
  });

  const statusPath = `/proc/${child.pid}/status`;
  const sampleRss = () => {
    if (exited || !child.pid) return;
    try {
      const status = fs.readFileSync(statusPath, 'utf8');
      const match = status.match(/^VmRSS:\s+(\d+)\s+kB$/m);
      if (match) {
        const kb = Number(match[1]);
        if (Number.isFinite(kb) && kb > 0) {
          rssSamples += 1;
          if (kb > peakRssKb) peakRssKb = kb;
        }
      }
    } catch {
      // Process may have exited between the timer tick and the read.
    }
  };
  const rssTimer = setInterval(sampleRss, 50);
  sampleRss();

  const killTimer = setTimeout(() => {
    timedOut = true;
    console.error(`[bench] timeout after ${Math.round(opts.timeoutMs / 1000)}s; terminating pid ${child.pid}`);
    try { child.kill('SIGTERM'); } catch {}
    const force = setTimeout(() => {
      try { child.kill('SIGKILL'); } catch {}
    }, 5000);
    force.unref();
  }, opts.timeoutMs);
  killTimer.unref();

  const forwardSignal = () => {
    try { child.kill('SIGTERM'); } catch {}
  };
  process.once('SIGINT', forwardSignal);
  process.once('SIGTERM', forwardSignal);

  const exit = await new Promise((resolve) => {
    child.once('error', (error) => resolve({ code: null, signal: null, error }));
    child.once('close', (code, signal) => resolve({ code, signal, error: null }));
  });

  exited = true;
  clearInterval(rssTimer);
  clearTimeout(killTimer);
  process.removeListener('SIGINT', forwardSignal);
  process.removeListener('SIGTERM', forwardSignal);
  const wallMs = Number(process.hrtime.bigint() - wallStart) / 1e6;
  const finishedAt = new Date().toISOString();
  fs.rmSync(tmpHome, { recursive: true, force: true });

  const logText = [
    `# command: ${command.map((part) => JSON.stringify(part)).join(' ')}`,
    `# startedAt: ${startedAt}`,
    `# finishedAt: ${finishedAt}`,
    `# exitCode: ${exit.code} signal: ${exit.signal} timedOut: ${timedOut}`,
    '## stdout',
    stdout,
    '## stderr',
    stderr,
  ].join('\n');
  try { fs.writeFileSync(logPath, logText); } catch {}

  if (exit.error) {
    stderr += `\n${exit.error.message}`;
  }

  const baseReport = {
    schemaVersion: 1,
    label: opts.label,
    generatedAt: finishedAt,
    command,
    binary: bin,
    args: binArgs,
    tracePath,
    logPath,
    durationSec: opts.duration,
    fps: opts.fps,
    exitCode: exit.code,
    signal: exit.signal,
    timedOut,
    wallMs: round(wallMs, 1),
    peakRssKb: peakRssKb || null,
    peakRssMiB: peakRssKb ? round(peakRssKb / 1024, 2) : null,
    rssSamples,
    stdoutTail: stdout.slice(-2000),
    stderrTail: stderr.slice(-4000),
  };

  const writeAndExit = (report, markdown, code) => {
    try {
      fs.writeFileSync(outPath, JSON.stringify(report, null, 2) + '\n');
    } catch (error) {
      console.error(`bench-stream: failed to write ${outPath}: ${error.message}`);
    }
    if (markdown) console.log(markdown);
    if (code !== 0) {
      if (stderr.trim()) console.error(`[bench] stderr tail:\n${stderr.trim().split('\n').slice(-30).join('\n')}`);
      console.error(`[bench] failed: exit=${exit.code} signal=${exit.signal} timedOut=${timedOut} report=${outPath}`);
    }
    process.exitCode = code;
  };

  if (!fs.existsSync(tracePath)) {
    const report = { ...baseReport, ok: false, error: 'trace JSONL not produced' };
    writeAndExit(report, null, 1);
    return;
  }

  const raw = fs.readFileSync(tracePath, 'utf8');
  let traceHeader = null;
  const frames = [];
  let malformed = 0;
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    let obj;
    try {
      obj = JSON.parse(trimmed);
    } catch {
      malformed += 1;
      continue;
    }
    if (obj && obj.type === 'header') traceHeader = obj;
    else if (obj && typeof obj.t === 'number' && Number.isFinite(obj.t)) frames.push(obj);
  }

  const frameMsCpu = [];
  for (const frame of frames) {
    const cpu = frame.quality && frame.quality.cpu_ms;
    if (typeof cpu === 'number' && Number.isFinite(cpu)) frameMsCpu.push(cpu);
  }
  const tValues = frames.map((frame) => frame.t);
  const frameIntervals = [];
  for (let i = 1; i < tValues.length; i += 1) {
    const dt = tValues[i] - tValues[i - 1];
    if (Number.isFinite(dt) && dt >= 0) frameIntervals.push(dt);
  }
  const cpuStats = stats(frameMsCpu, 3);
  const intervalStats = stats(frameIntervals, 3);
  const frameMs = cpuStats || intervalStats;
  const frameMsSource = cpuStats ? 'trace.quality.cpu_ms' : 'trace.t delta';
  const traceClockMs = tValues.length >= 2
    ? round(tValues[tValues.length - 1] - tValues[0], 3)
    : (tValues.length === 1 ? 0 : null);

  const ok = exit.code === 0 && !timedOut && !exit.error && frames.length > 0;
  const report = {
    ...baseReport,
    ok,
    traceHeader,
    traceLines: raw.split(/\r?\n/).filter((line) => line.trim()).length,
    traceMalformedLines: malformed,
    frameCount: frames.length,
    frameMsSamples: cpuStats ? cpuStats.count : intervalStats?.count ?? 0,
    frameMsSource,
    frameMs,
    frameCpuMs: cpuStats,
    frameIntervalMs: intervalStats,
    traceClockMs,
    effectiveTraceFps: traceClockMs && traceClockMs > 0 && frames.length > 1
      ? round(((frames.length - 1) * 1000) / traceClockMs, 2)
      : null,
    peakRssKb: peakRssKb || null,
    peakRssMiB: peakRssKb ? round(peakRssKb / 1024, 2) : null,
    rssSamples,
  };

  const labelFrameMs = cpuStats
    ? '帧时间 p50/p95/p99 (ms, trace.quality.cpu_ms)'
    : '帧时间 p50/p95/p99 (ms, trace.t 差值)';
  const markdown = [
    '| 指标 | 数值 |',
    '| --- | --- |',
    `| 场景 | \`${opts.label}\` |`,
    `| 帧数 | ${frames.length} |`,
    `| ${labelFrameMs} | ${fmt(frameMs?.p50)} / ${fmt(frameMs?.p95)} / ${fmt(frameMs?.p99)} |`,
    `| 帧间隔 p50/p95/p99 (ms, trace.t) | ${fmt(intervalStats?.p50)} / ${fmt(intervalStats?.p95)} / ${fmt(intervalStats?.p99)} |`,
    `| 峰值 RSS (MiB) | ${fmt(report.peakRssMiB)} |`,
    `| RSS 采样次数 | ${rssSamples} |`,
    `| 墙钟耗时 (s) | ${fmt(wallMs / 1000)} |`,
    `| 退出码 | ${exit.code ?? 'null'}${timedOut ? ' (timeout)' : ''} |`,
    `| Trace | \`${tracePath}\` |`,
    `| JSON | \`${outPath}\` |`,
    `| 日志 | \`${logPath}\` |`,
  ].join('\n');

  if (!ok) {
    report.error = exit.error
      ? exit.error.message
      : timedOut
        ? 'benchmark timed out'
        : exit.code !== 0
          ? `zcode-rune exited with code ${exit.code}`
          : 'trace contained no frames';
    writeAndExit(report, markdown, 1);
  } else {
    writeAndExit(report, markdown, 0);
  }
}

main().catch((error) => {
  console.error(`bench-stream: ${error?.stack || error}`);
  process.exit(1);
});
