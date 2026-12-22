#!/usr/bin/env node
// Fetch reproducible auxiliary runtime inputs for zcode-rune packaging:
// 1) Official Node 24 LTS binaries + LICENSE for linux-x64, darwin-arm64, win32-x64
//    (SHASUMS256-verified; only node / node.exe + LICENSE kept in node-cache/).
// 2) Exact @napi-rs/keyring platform packages matching ZCode into keyring-cache/
//    (read-only version lookup from ZCODE_ROOT; ZCode is never modified).
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

const REPO_ROOT = resolve(import.meta.dirname, "..");
const RELEASE_DIR = resolve(process.env.ZCODE_RUNE_RELEASE_DIR || "/tmp/opencode/zcode-rune-release");
const NODE_CACHE = join(RELEASE_DIR, "node-cache");
const KEYRING_CACHE = join(RELEASE_DIR, "keyring-cache");
const ZCODE_ROOT = process.env.ZCODE_ROOT
  ? resolve(process.env.ZCODE_ROOT)
  : resolve(REPO_ROOT, "..", "ZCode");

const NODE_DIST_LATEST = "https://nodejs.org/dist/latest-v24.x";
const KEYRING_PACKAGES = [
  { name: "@napi-rs/keyring-darwin-arm64", short: "keyring-darwin-arm64" },
  { name: "@napi-rs/keyring-win32-x64-msvc", short: "keyring-win32-x64-msvc" },
];
const NODE_TARGETS = [
  { name: "linux-x64", archiveSuffix: "linux-x64.tar.xz", kind: "tar", binary: "bin/node", output: "node", mode: 0o755 },
  { name: "darwin-arm64", archiveSuffix: "darwin-arm64.tar.gz", kind: "tar", binary: "bin/node", output: "node", mode: 0o755 },
  { name: "win32-x64", archiveSuffix: "win-x64.zip", kind: "zip", binary: "node.exe", output: "node.exe", mode: 0o644 },
];

function fail(message) {
  throw new Error(message);
}

function sha256(data) {
  return createHash("sha256").update(data).digest("hex");
}

function sha512Base64(data) {
  return createHash("sha512").update(data).digest("base64");
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    encoding: options.encoding ?? "utf8",
    cwd: options.cwd ?? REPO_ROOT,
    maxBuffer: 64 * 1024 * 1024,
  });
  if (result.error) fail(`${command} failed to start: ${result.error.message}`);
  if (result.status !== 0) {
    const detail = (result.stderr || result.stdout || "").toString().slice(-2000);
    fail(`${command} exited with ${result.status}: ${detail}`);
  }
  return result;
}

async function fetchBytes(url, label) {
  let response;
  try {
    response = await fetch(url, { signal: AbortSignal.timeout(180_000) });
  } catch (error) {
    fail(`failed to fetch ${label} (${url}): ${error?.message || error}`);
  }
  if (!response.ok) fail(`failed to fetch ${label} (${url}): HTTP ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}

function parseShasums(text) {
  const map = new Map();
  for (const line of text.split(/\r?\n/)) {
    const match = /^([0-9a-f]{64})\s+\*?(.+)$/i.exec(line.trim());
    if (match) map.set(match[2].trim(), match[1].toLowerCase());
  }
  return map;
}

function findNodeVersion(shasums) {
  for (const name of shasums.keys()) {
    const match = /^node-(v24\.\d+\.\d+)-linux-x64\.tar\.xz$/.exec(name);
    if (match) return match[1];
  }
  fail("could not find a Node 24 linux-x64 release in SHASUMS256.txt");
}

async function fetchNodeTargets({ force }) {
  const shasumsText = (await fetchBytes(`${NODE_DIST_LATEST}/SHASUMS256.txt`, "Node SHASUMS256.txt")).toString("utf8");
  const shasums = parseShasums(shasumsText);
  const version = findNodeVersion(shasums);
  const summary = [];
  for (const target of NODE_TARGETS) {
    const archiveName = `node-${version}-${target.archiveSuffix}`;
    const expectedSha = shasums.get(archiveName);
    if (!expectedSha) fail(`SHASUMS256.txt has no entry for ${archiveName}`);
    const targetDir = join(NODE_CACHE, target.name);
    const outBinary = join(targetDir, target.output);
    const outLicense = join(targetDir, "LICENSE");
    if (!force && existsSync(outBinary) && existsSync(outLicense) && statSync(outBinary).size > 1_000_000) {
      summary.push({ target: target.name, cached: true, binary: outBinary, license: outLicense, bytes: statSync(outBinary).size });
      continue;
    }
    const archiveBuffer = await fetchBytes(`${NODE_DIST_LATEST}/${archiveName}`, archiveName);
    const actualSha = sha256(archiveBuffer);
    if (actualSha !== expectedSha) {
      fail(`checksum mismatch for ${archiveName}: expected ${expectedSha}, got ${actualSha}`);
    }
    const work = mkdtempSync(join(tmpdir(), "zcode-node-fetch-"));
    try {
      const archivePath = join(work, archiveName);
      writeFileSync(archivePath, archiveBuffer);
      const extractDir = join(work, "extract");
      mkdirSync(extractDir, { recursive: true });
      if (target.kind === "tar") {
        run("tar", ["-xf", archivePath, "-C", extractDir]);
      } else {
        run("unzip", ["-q", archivePath, "-d", extractDir]);
      }
      const rootDir = readdirSync(extractDir).map((name) => join(extractDir, name)).find((p) => existsSync(p));
      if (!rootDir) fail(`no extracted root directory for ${archiveName}`);
      const srcBinary = join(rootDir, target.binary);
      const srcLicense = join(rootDir, "LICENSE");
      if (!existsSync(srcBinary)) fail(`missing ${target.binary} in ${archiveName}`);
      if (!existsSync(srcLicense)) fail(`missing LICENSE in ${archiveName}`);
      rmSync(targetDir, { recursive: true, force: true });
      mkdirSync(targetDir, { recursive: true });
      copyFileSync(srcBinary, outBinary);
      copyFileSync(srcLicense, outLicense);
      chmodSync(outBinary, target.mode);
      chmodSync(outLicense, 0o644);
      summary.push({
        target: target.name,
        cached: false,
        archive: archiveName,
        archiveSha256: actualSha,
        binary: outBinary,
        binaryBytes: statSync(outBinary).size,
        license: outLicense,
        licenseBytes: statSync(outLicense).size,
      });
    } finally {
      rmSync(work, { recursive: true, force: true });
    }
  }
  return { version, targets: summary };
}

function readZcodeKeyringVersion() {
  const candidates = [
    join(ZCODE_ROOT, "node_modules/@napi-rs/keyring/package.json"),
  ];
  for (const manifestPath of candidates) {
    if (!existsSync(manifestPath)) continue;
    try {
      const pkg = JSON.parse(readFileSync(manifestPath, "utf8"));
      if (pkg.name === "@napi-rs/keyring" && typeof pkg.version === "string" && pkg.version) {
        return pkg.version;
      }
    } catch {
      /* try next */
    }
  }
  fail(`cannot read @napi-rs/keyring version from ${ZCODE_ROOT} (read-only); set ZCODE_ROOT to a ZCode checkout`);
}

async function fetchKeyringPackages({ force }) {
  const version = readZcodeKeyringVersion();
  const summary = [];
  for (const pkg of KEYRING_PACKAGES) {
    const outDir = join(KEYRING_CACHE, ...pkg.name.split("/"));
    const manifestFile = join(outDir, "package.json");
    const hasNodeFile = existsSync(outDir) && readdirSync(outDir).some((name) => name.endsWith(".node"));
    if (!force && existsSync(manifestFile) && hasNodeFile) {
      try {
        const existing = JSON.parse(readFileSync(manifestFile, "utf8"));
        if (existing.name === pkg.name && existing.version === version) {
          summary.push({ package: pkg.name, version, cached: true, dir: outDir });
          continue;
        }
      } catch {
        /* refetch */
      }
    }
    const metaUrl = `https://registry.npmjs.org/${encodeURIComponent(pkg.name)}/${encodeURIComponent(version)}`;
    const meta = JSON.parse((await fetchBytes(metaUrl, `${pkg.name}@${version} metadata`)).toString("utf8"));
    if (meta.name !== pkg.name || meta.version !== version) {
      fail(`npm metadata mismatch for ${pkg.name}@${version}`);
    }
    const tarballUrl = meta.dist?.tarball;
    if (!tarballUrl) fail(`missing tarball URL for ${pkg.name}@${version}`);
    const tarball = await fetchBytes(tarballUrl, `${pkg.name}@${version} tarball`);
    const integrity = meta.dist?.integrity || "";
    if (integrity.startsWith("sha512-")) {
      const actual = "sha512-" + sha512Base64(tarball);
      if (actual !== integrity) {
        fail(`integrity mismatch for ${pkg.name}@${version}: expected ${integrity}, got ${actual}`);
      }
    } else if (meta.dist?.shasum) {
      const actual = createHash("sha1").update(tarball).digest("hex");
      if (actual !== meta.dist.shasum) {
        fail(`shasum mismatch for ${pkg.name}@${version}: expected ${meta.dist.shasum}, got ${actual}`);
      }
    }
    const work = mkdtempSync(join(tmpdir(), "zcode-keyring-fetch-"));
    try {
      const archivePath = join(work, "package.tgz");
      writeFileSync(archivePath, tarball);
      const extractDir = join(work, "extract");
      mkdirSync(extractDir, { recursive: true });
      run("tar", ["-xzf", archivePath, "-C", extractDir]);
      const packageRoot = join(extractDir, "package");
      if (!existsSync(join(packageRoot, "package.json"))) {
        fail(`extracted keyring package has no package.json: ${pkg.name}`);
      }
      const extractedPkg = JSON.parse(readFileSync(join(packageRoot, "package.json"), "utf8"));
      if (extractedPkg.name !== pkg.name || extractedPkg.version !== version) {
        fail(`extracted keyring package mismatch: expected ${pkg.name}@${version}, got ${extractedPkg.name}@${extractedPkg.version}`);
      }
      rmSync(outDir, { recursive: true, force: true });
      mkdirSync(dirname(outDir), { recursive: true });
      cpSync(packageRoot, outDir, { recursive: true, dereference: true });
      if (!readdirSync(outDir).some((name) => name.endsWith(".node"))) {
        fail(`keyring package ${pkg.name}@${version} has no .node binary`);
      }
      summary.push({
        package: pkg.name,
        version,
        cached: false,
        dir: outDir,
        tarballSha256: sha256(tarball),
        tarballBytes: tarball.length,
        integrityVerified: integrity.startsWith("sha512-"),
      });
    } finally {
      rmSync(work, { recursive: true, force: true });
    }
  }
  return { version, packages: summary };
}

async function main() {
  const force = process.argv.includes("--force");
  if (process.argv.includes("-h") || process.argv.includes("--help")) {
    process.stdout.write("Usage: node scripts/fetch-node.mjs [--force]\n");
    return;
  }
  mkdirSync(NODE_CACHE, { recursive: true });
  mkdirSync(KEYRING_CACHE, { recursive: true });
  const node = await fetchNodeTargets({ force });
  const keyring = await fetchKeyringPackages({ force });
  process.stdout.write(`${JSON.stringify({ releaseDir: RELEASE_DIR, node, keyring }, null, 2)}\n`);
}

main().catch((error) => {
  process.stderr.write(`[fetch-node] ${error?.stack || error}\n`);
  process.exitCode = 1;
});