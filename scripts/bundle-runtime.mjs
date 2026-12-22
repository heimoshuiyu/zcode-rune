#!/usr/bin/env node
// Build the standalone ZCRPACK1 runtime pack (docs/runtime-pack.md).
// - Bundles bridge/bundle-entry.ts (bridge CLI + --demo + --live + ZCode services
//   + ChromeExtensionBridgeServer) into bridge.cjs with ZCode's esbuild.
// - Stages zcode.cjs, builtin provider config, target-specific node-pty/keyring
//   runtime, Chrome extension assets, playwright script, licenses and package.json.
// - Writes a deterministic ZCRPACK1 archive and compresses it with zstd -19.
//   Default target linux-x64 -> target/runtime-pack.zst.
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { parseEnv } from "node:util";

const REPO_ROOT = resolve(import.meta.dirname, "..");
const ZCODE_ROOT = process.env.ZCODE_ROOT
  ? resolve(process.env.ZCODE_ROOT)
  : resolve(REPO_ROOT, "..", "ZCode");
const TARGET_DIR = join(REPO_ROOT, "target");
const TMP_ROOT = join(tmpdir(), "zcode-rune");

// Keep these paths in sync with ZCode/node_modules/node-pty/lib/utils.js:
// loadNativeModule checks build/Release, build/Debug, prebuilds/<platform>-<arch>
// relative to the package root (and relative to lib/), never bin/.
const TARGETS = {
  "linux-x64": {
    keyringPackage: "@napi-rs/keyring-linux-x64-gnu",
    nodePtyMode: "linux-build-release",
  },
  "darwin-arm64": {
    keyringPackage: "@napi-rs/keyring-darwin-arm64",
    nodePtyMode: "prebuilds",
    prebuildsSubdir: "prebuilds/darwin-arm64",
    requiredNodePtyFiles: ["pty.node", "spawn-helper"],
    chmodExec: ["spawn-helper"],
  },
  "win32-x64": {
    keyringPackage: "@napi-rs/keyring-win32-x64-msvc",
    nodePtyMode: "prebuilds",
    prebuildsSubdir: "prebuilds/win32-x64",
    requiredNodePtyFiles: [
      "conpty.node",
      "pty.node",
      "conpty_console_list.node",
      "winpty.dll",
      "winpty-agent.exe",
      "conpty/conpty.dll",
      "conpty/OpenConsole.exe",
    ],
    skipPdb: true,
  },
};

function usage() {
  process.stdout.write(`Usage: node scripts/bundle-runtime.mjs [options]

Options:
  --target <target>      linux-x64 | darwin-arm64 | win32-x64 (default: linux-x64)
  --out <file>           output zst path (default: target/runtime-pack.zst for linux-x64,
                         target/runtime-pack-<target>.zst for other targets)
  --node-pty-bin <file>  custom Linux x64 node-pty pty.node (linux-x64 only)
  --keyring-dir <dir>           extracted @napi-rs/keyring-<platform> package directory
  --windows-runtime-host <file> zcode-runtime-host.exe for win32-x64 (required on Windows)
  -h, --help                    show this help
`);
}

function parseArgs(argv) {
  const opts = {
    target: "linux-x64",
    out: null,
    nodePtyBin: null,
    keyringDir: null,
    windowsRuntimeHost: null,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const needValue = () => {
      if (i + 1 >= argv.length) fail(`${arg} requires a value`);
      i += 1;
      return argv[i];
    };
    let key = arg;
    let inlineValue = null;
    if (arg.startsWith("--") && arg.includes("=")) {
      const eq = arg.indexOf("=");
      key = arg.slice(0, eq);
      inlineValue = arg.slice(eq + 1);
    }
    const value = () => (inlineValue !== null ? inlineValue : needValue());
    switch (key) {
      case "--target":
        opts.target = value();
        break;
      case "--out":
        opts.out = value();
        break;
      case "--node-pty-bin":
        opts.nodePtyBin = value();
        break;
      case "--keyring-dir":
        opts.keyringDir = value();
        break;
      case "--windows-runtime-host":
        opts.windowsRuntimeHost = value();
        break;
      case "-h":
      case "--help":
        usage();
        process.exit(0);
        break;
      default:
        fail(`unknown option: ${arg} (try --help)`);
    }
  }
  if (!Object.hasOwn(TARGETS, opts.target)) {
    fail(`unsupported --target: ${opts.target} (supported: ${Object.keys(TARGETS).join(", ")})`);
  }
  if (opts.nodePtyBin && opts.target !== "linux-x64") {
    fail("--node-pty-bin is only supported for --target linux-x64");
  }
  const defaultOut =
    opts.target === "linux-x64"
      ? join(TARGET_DIR, "runtime-pack.zst")
      : join(TARGET_DIR, `runtime-pack-${opts.target}.zst`);
  const out = opts.out ? resolve(process.cwd(), opts.out) : defaultOut;
  return {
    target: opts.target,
    out,
    nodePtyBin: opts.nodePtyBin ? resolve(process.cwd(), opts.nodePtyBin) : null,
    keyringDir: opts.keyringDir ? resolve(process.cwd(), opts.keyringDir) : null,
    windowsRuntimeHost: opts.windowsRuntimeHost
      ? resolve(process.cwd(), opts.windowsRuntimeHost)
      : null,
  };
}

function fail(message) {
  throw new Error(message);
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    encoding: options.encoding ?? "utf8",
    env: options.env ?? process.env,
    cwd: options.cwd ?? REPO_ROOT,
    maxBuffer: options.maxBuffer ?? 512 * 1024 * 1024,
    input: options.input,
  });
  if (result.error) {
    fail(`${command} failed to start: ${result.error.message}`);
  }
  if (result.status !== 0) {
    const stderr = typeof result.stderr === "string" ? result.stderr : result.stderr?.toString("utf8") ?? "";
    const stdout = typeof result.stdout === "string" ? result.stdout : "";
    fail(`${command} exited with ${result.status}: ${(stderr || stdout).slice(-4000)}`);
  }
  return result;
}

function loadZcodeProductionEnv() {
  const file = join(ZCODE_ROOT, ".env.production");
  if (!existsSync(file)) return {};
  try {
    return parseEnv(readFileSync(file, "utf8"));
  } catch (error) {
    process.stderr.write(`warning: failed to parse ${file}: ${error.message}\n`);
    return {};
  }
}

function readZcodeVersion() {
  try {
    const pkg = JSON.parse(readFileSync(join(ZCODE_ROOT, "package.json"), "utf8"));
    if (typeof pkg.version === "string" && pkg.version) return pkg.version;
  } catch {
    /* default below */
  }
  return "4.2.0";
}

function readZcodeCommit() {
  try {
    const result = spawnSync("git", ["-C", ZCODE_ROOT, "rev-parse", "HEAD"], {
      encoding: "utf8",
    });
    const commit = result.status === 0 ? result.stdout.trim() : "";
    if (commit) return commit;
  } catch {
    /* fall through */
  }
  return process.env.ZCODE_COMMIT || "unknown";
}

function copyFileIfPresent(stageDir, relativePath, candidates) {
  for (const source of candidates) {
    if (existsSync(source)) {
      copyFileInto(stageDir, relativePath, source, 0o644);
      return true;
    }
  }
  return false;
}

function copyRequiredFile(stageDir, relativePath, candidates) {
  if (!copyFileIfPresent(stageDir, relativePath, candidates)) {
    fail(
      `required runtime license missing: ${relativePath} (checked: ${candidates.join(", ")})`,
    );
  }
}

function copyFileInto(stageDir, relativePath, sourcePath, modeOverride) {
  if (!existsSync(sourcePath)) {
    fail(`required runtime file missing: ${sourcePath}`);
  }
  const dest = join(stageDir, ...relativePath.split("/"));
  mkdirSync(dirname(dest), { recursive: true });
  copyFileSync(sourcePath, dest);
  const sourceMode = statSync(sourcePath).mode & 0o777;
  const mode = modeOverride ?? sourceMode ?? 0o644;
  chmodSync(dest, mode === 0 ? 0o644 : mode);
}

function copyDirectoryInto(stageDir, relativePath, sourceDir, filter) {
  if (!existsSync(sourceDir)) {
    fail(`required runtime directory missing: ${sourceDir}`);
  }
  const destRoot = join(stageDir, ...relativePath.split("/"));
  mkdirSync(dirname(destRoot), { recursive: true });
  cpSync(sourceDir, destRoot, {
    recursive: true,
    dereference: true,
    filter: filter ?? (() => true),
  });
}

function collectFiles(root) {
  const files = [];
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (entry.isFile()) {
        files.push(full);
      } else if (entry.isSymbolicLink()) {
        const target = statSync(full);
        if (target.isFile()) files.push(full);
      }
    }
  };
  walk(root);
  const relPaths = files.map((full) => {
    const rel = relative(root, full).split(sep).join("/");
    if (!rel || rel.startsWith("/") || rel.includes("\\") || rel.split("/").includes("..")) {
      fail(`invalid staged path: ${rel}`);
    }
    return rel;
  });
  relPaths.sort();
  return relPaths.map((rel) => ({ rel, full: join(root, ...rel.split("/")) }));
}

function buildPackBuffer(root) {
  const files = collectFiles(root);
  const rawParts = [];
  const header = Buffer.alloc(12);
  header.write("ZCRPACK1", 0, "ascii");
  header.writeUInt32LE(files.length, 8);
  rawParts.push(header);
  for (const { rel, full } of files) {
    const pathBytes = Buffer.from(rel, "utf8");
    const mode = lstatSync(full).mode & 0o777;
    const data = readFileSync(full);
    const pathLen = Buffer.alloc(4);
    pathLen.writeUInt32LE(pathBytes.length, 0);
    const meta = Buffer.alloc(4 + 8);
    meta.writeUInt32LE(mode || 0o644, 0);
    meta.writeBigUInt64LE(BigInt(data.length), 4);
    rawParts.push(pathLen, pathBytes, meta, data);
  }
  const raw = Buffer.concat(rawParts);
  return { raw, fileCount: files.length, files: files.map((f) => f.rel) };
}

function readPackageIdentity(dir, expectedName) {
  const manifestPath = join(dir, "package.json");
  if (!existsSync(manifestPath)) {
    fail(`keyring package missing package.json: ${dir}`);
  }
  let pkg;
  try {
    pkg = JSON.parse(readFileSync(manifestPath, "utf8"));
  } catch (error) {
    fail(`invalid keyring package.json at ${manifestPath}: ${error.message}`);
  }
  if (pkg.name !== expectedName) {
    fail(`keyring package mismatch: expected ${expectedName}, got ${pkg.name || "<missing>"} in ${dir}`);
  }
  return pkg;
}

function stageNodePty(stageDir, targetName, args) {
  const targetCfg = TARGETS[targetName];
  const nodePtyRoot = join(ZCODE_ROOT, "node_modules/node-pty");
  // Common JS files used by every target. utils.js resolves ../<native dir>/.node relative to lib/.
  copyFileInto(stageDir, "node_modules/node-pty/package.json", join(nodePtyRoot, "package.json"), 0o644);
  copyDirectoryInto(stageDir, "node_modules/node-pty/lib", join(nodePtyRoot, "lib"));
  copyFileIfPresent(stageDir, "node_modules/node-pty/LICENSE", [
    join(nodePtyRoot, "LICENSE"),
    join(nodePtyRoot, "LICENSE.md"),
  ]);

  if (targetCfg.nodePtyMode === "linux-build-release") {
    const candidates = args.nodePtyBin
      ? [args.nodePtyBin]
      : [
          join(nodePtyRoot, "build/Release/pty.node"),
          join(ZCODE_ROOT, "node_modules/@lydell/node-pty-linux-x64/prebuilds/linux-x64/pty.node"),
          join(nodePtyRoot, "prebuilds/linux-x64/pty.node"),
        ];
    const source = candidates.find((candidate) => existsSync(candidate));
    if (!source) {
      fail(
        `linux-x64 node-pty pty.node not found (checked: ${candidates.join(", ")}); pass --node-pty-bin`,
      );
    }
    copyFileInto(stageDir, "node_modules/node-pty/build/Release/pty.node", source, 0o755);
    return;
  }

  const subdir = targetCfg.prebuildsSubdir;
  const sourceDir = join(nodePtyRoot, subdir);
  const skipPdb = targetCfg.skipPdb === true;
  copyDirectoryInto(stageDir, `node_modules/node-pty/${subdir}`, sourceDir, (src) => {
    if (!skipPdb) return true;
    try {
      if (statSync(src).isDirectory()) return true;
    } catch {
      return true;
    }
    return !/\.pdb$/i.test(src);
  });
  for (const file of targetCfg.requiredNodePtyFiles) {
    const dest = join(stageDir, "node_modules/node-pty", subdir, ...file.split("/"));
    if (!existsSync(dest)) {
      fail(`required node-pty prebuilt file missing in ${sourceDir}: ${file}`);
    }
  }
  for (const executable of targetCfg.chmodExec ?? []) {
    chmodSync(join(stageDir, "node_modules/node-pty", subdir, executable), 0o755);
  }
}

function stageKeyring(stageDir, targetName, args) {
  const targetCfg = TARGETS[targetName];
  const baseRoot = join(ZCODE_ROOT, "node_modules/@napi-rs/keyring");
  const platformRoot = args.keyringDir
    ? args.keyringDir
    : join(ZCODE_ROOT, "node_modules", ...targetCfg.keyringPackage.split("/"));
  readPackageIdentity(platformRoot, targetCfg.keyringPackage);
  copyDirectoryInto(stageDir, "node_modules/@napi-rs/keyring", baseRoot);
  copyDirectoryInto(
    stageDir,
    `node_modules/${targetCfg.keyringPackage}`,
    platformRoot,
  );
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  const targetName = args.target;
  const targetCfg = TARGETS[targetName];

  const requiredInputs = [
    join(ZCODE_ROOT, "packages/services/src/node.ts"),
    join(ZCODE_ROOT, "packages/services/src/index.ts"),
    join(ZCODE_ROOT, "packages/shared/src/credential-security/module.ts"),
    join(ZCODE_ROOT, "packages/shared/src/zcode-protocol-v4/index.ts"),
    join(ZCODE_ROOT, "packages/desktop/src/main/browserView/chromeExtension/chromeExtensionBridgeServer.ts"),
    join(ZCODE_ROOT, "packages/desktop/src/main/browserView/chromeExtension/chromeExtensionBrowserBackend.ts"),
    join(ZCODE_ROOT, "apps/zcode-cli/packages/cli/dist/zcode.cjs"),
    join(ZCODE_ROOT, "config/provider/zcode-builtin.json"),
    join(ZCODE_ROOT, "node_modules/.bin/esbuild"),
    join(ZCODE_ROOT, "node_modules/node-pty"),
    join(ZCODE_ROOT, "node_modules/@napi-rs/keyring"),
    join(ZCODE_ROOT, "node_modules/playwright-core/package.json"),
    join(ZCODE_ROOT, "node_modules/playwright-core/lib/generated/injectedScriptSource.js"),
    join(ZCODE_ROOT, "packages/desktop/resources/chrome-extension"),
  ];
  for (const required of requiredInputs) {
    if (!existsSync(required)) fail(`missing required ZCode input: ${required}`);
  }
  if (!existsSync(join(REPO_ROOT, "bridge", "bundle-entry.ts"))) {
    fail("bridge/bundle-entry.ts is missing");
  }
  mkdirSync(dirname(args.out), { recursive: true });
  mkdirSync(TMP_ROOT, { recursive: true });
  const workDir = mkdtempSync(join(TMP_ROOT, "zcode-runtime-build-"));
  const stageDir = join(workDir, "stage");
  mkdirSync(stageDir, { recursive: true });
  try {
    const zcodeEnv = loadZcodeProductionEnv();
    const version = readZcodeVersion();
    const commit = readZcodeCommit();
    const builtinPath = join(ZCODE_ROOT, "config/provider/zcode-builtin.json");
    const builtinContent = readFileSync(builtinPath, "utf8");
    let parsedBuiltin;
    try {
      parsedBuiltin = JSON.parse(builtinContent);
    } catch (error) {
      fail(`invalid builtin provider config ${builtinPath}: ${error.message}`);
    }
    if (!parsedBuiltin || typeof parsedBuiltin !== "object") {
      fail(`invalid builtin provider config ${builtinPath}`);
    }

    const bridgeOut = join(stageDir, "bridge.cjs");
    const defineVersion = JSON.stringify(version);
    const defineEnv = JSON.stringify("production");
    const banner =
      'globalThis.__ZCODE_RUNE_IMPORT_META__={url:require("node:url").pathToFileURL(__filename).href,dirname:__dirname,filename:__filename};' +
      'globalThis.__ZCODE_RUNE_BUILTIN_PROVIDER_CONFIG_JSON__=(function(){try{return require("node:fs").readFileSync(require("node:path").join(__dirname,"config","provider","zcode-builtin.json"),"utf8");}catch{return undefined;}})();';
    const esbuildArgs = [
      join(REPO_ROOT, "bridge", "bundle-entry.ts"),
      "--bundle",
      "--platform=node",
      "--format=cjs",
      "--target=node24",
      "--minify",
      `--outfile=${bridgeOut}`,
      "--external:node-pty",
      "--external:@napi-rs/keyring",
      "--external:ssh2",
      "--external:electron",
      `--alias:@/logger.js=${join(REPO_ROOT, "bridge", "src", "ui-logger-shim.mjs")}`,
      `--alias:@/logger=${join(REPO_ROOT, "bridge", "src", "ui-logger-shim.mjs")}`,
      `--alias:@=${join(ZCODE_ROOT, "packages", "ui", "src")}`,
      `--alias:@zcode-root=${ZCODE_ROOT}`,
      `--define:__ZCODE_VERSION__=${defineVersion}`,
      `--define:__ZCODE_ENV__=${defineEnv}`,
      "--define:__ZCODE_BUILTIN_PROVIDER_CONFIG_JSON__=globalThis.__ZCODE_RUNE_BUILTIN_PROVIDER_CONFIG_JSON__",
      `--define:__ZCODE_MIN_COMPATIBLE_VERSION__=${defineVersion}`,
      `--define:__ZCODE_COMMIT__=${JSON.stringify(commit)}`,
      `--define:import.meta=globalThis.__ZCODE_RUNE_IMPORT_META__`,
      `--banner:js=${banner}`,
    ];
    const esbuild = run(join(ZCODE_ROOT, "node_modules/.bin/esbuild"), esbuildArgs, {
      env: { ...process.env, ...zcodeEnv, ZCODE_ENV: "production" },
      cwd: REPO_ROOT,
    });
    if (esbuild.stderr && esbuild.stderr.trim()) {
      process.stderr.write(esbuild.stderr);
    }
    chmodSync(bridgeOut, 0o755);

    // Agent CLI runtime.
    copyFileInto(
      stageDir,
      "zcode.cjs",
      join(ZCODE_ROOT, "apps/zcode-cli/packages/cli/dist/zcode.cjs"),
      0o755,
    );
    // Production builtin provider catalog.
    copyFileInto(stageDir, "config/provider/zcode-builtin.json", builtinPath, 0o644);

    // Target-specific node-pty + @napi-rs/keyring runtime.
    stageNodePty(stageDir, targetName, args);
    stageKeyring(stageDir, targetName, args);

    // Windows 必须携带 ZCode 官方 Job Object 宿主 zcode-runtime-host.exe，否则 Windows 下
    // ZCodeAgentProcessManager 无法拉起 zcode.cjs（会报 "Windows runtime host is missing"）。
    if (targetName === "win32-x64") {
      const rhCandidates = [
        args.windowsRuntimeHost,
        process.env.ZCODE_RUNTIME_HOST_PATH || null,
        "/tmp/opencode/zcode-rune-release/win-runtime-host/zcode-runtime-host.exe",
        join(ZCODE_ROOT, "packages/desktop/bundled-tools/win32-x64/runtime-host/zcode-runtime-host.exe"),
      ].filter(Boolean);
      const rhSrc = rhCandidates.find((p) => existsSync(p));
      if (!rhSrc) {
        fail(
          `win32-x64 requires zcode-runtime-host.exe (checked: ${rhCandidates.join(", ")}); build ZCode/scripts/windows-runtime-host/main.cpp and pass --windows-runtime-host`,
        );
      }
      copyFileInto(stageDir, "tools/runtime-host/zcode-runtime-host.exe", rhSrc, 0o755);
    }

    // Chrome MV3 extension assets.
    copyDirectoryInto(
      stageDir,
      "packages/desktop/resources/chrome-extension",
      join(ZCODE_ROOT, "packages/desktop/resources/chrome-extension"),
    );
    // Playwright injected-script source loaded from disk at runtime for DOM snapshot.
    const playwrightCoreRoot = join(ZCODE_ROOT, "node_modules/playwright-core");
    copyFileInto(
      stageDir,
      "node_modules/playwright-core/package.json",
      join(playwrightCoreRoot, "package.json"),
      0o644,
    );
    copyFileInto(
      stageDir,
      "node_modules/playwright-core/lib/generated/injectedScriptSource.js",
      join(playwrightCoreRoot, "lib/generated/injectedScriptSource.js"),
      0o644,
    );
    // Upstream license/notice files for the redistributed embedded runtime pack.
    copyRequiredFile(stageDir, "licenses/ZCODE-LICENSE-Apache-2.0.txt", [
      join(ZCODE_ROOT, "LICENSE"),
      join(REPO_ROOT, "assets", "ZCODE-LICENSE-Apache-2.0.txt"),
    ]);
    copyRequiredFile(stageDir, "licenses/ZCODE-NOTICE.md", [
      join(ZCODE_ROOT, "NOTICE.md"),
      join(REPO_ROOT, "assets", "ZCODE-NOTICE.md"),
    ]);
    copyRequiredFile(stageDir, "licenses/ZCODE-THIRD-PARTY-NOTICES.md", [
      join(ZCODE_ROOT, "THIRD-PARTY-NOTICES.md"),
    ]);
    copyRequiredFile(stageDir, "licenses/ZCODE-third-party-inventory.json", [
      join(ZCODE_ROOT, "third-party/inventory.json"),
    ]);
    copyRequiredFile(stageDir, "licenses/node-pty-LICENSE", [
      join(ZCODE_ROOT, "node_modules/node-pty/LICENSE"),
      join(ZCODE_ROOT, "node_modules/node-pty/LICENSE.md"),
    ]);
    copyRequiredFile(stageDir, "licenses/keyring-LICENSE", [
      join(ZCODE_ROOT, "node_modules/@napi-rs/keyring/LICENSE"),
    ]);
    copyRequiredFile(stageDir, "licenses/playwright-core-LICENSE", [
      join(ZCODE_ROOT, "node_modules/playwright-core/LICENSE"),
      join(ZCODE_ROOT, "node_modules/playwright-core/LICENSE.txt"),
    ]);

    // Version marker for the bundled runtime.
    writeFileSync(join(stageDir, "package.json"), `${JSON.stringify({ version })}\n`, "utf8");
    chmodSync(join(stageDir, "package.json"), 0o644);

    const { raw, fileCount, files } = buildPackBuffer(stageDir);
    run("zstd", ["-19", "-q", "-f", "-o", args.out], {
      input: raw,
      maxBuffer: 64 * 1024 * 1024,
    });
    const compressed = statSync(args.out).size;
    const bundleSize = statSync(bridgeOut).size;
    const summary = {
      target: targetName,
      output: args.out,
      fileCount,
      bundleBytes: bundleSize,
      rawPackBytes: raw.length,
      compressedBytes: compressed,
      ratio: Number((compressed / raw.length).toFixed(4)),
      zcodeVersion: version,
      files,
    };
    process.stdout.write(`${JSON.stringify(summary)}\n`);
  } finally {
    rmSync(workDir, { recursive: true, force: true });
  }
}

try {
  main();
} catch (error) {
  process.stderr.write(`[bundle-runtime] ${error.stack || error.message}\n`);
  process.exitCode = 1;
}