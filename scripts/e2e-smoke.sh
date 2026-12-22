#!/usr/bin/env bash
# 可复现的无头 E2E smoke：
#   1) Lavapipe + 临时 HOME 跑 4 个场景（dark/terminal/diff/settings）并导出 --tree，
#      断言关键节点存在、viewport 1440x900 且 warnings: []；
#   2) --script 无头交互（composer 输入 + Ctrl+K 命令面板）；
#   3) node bridge/test-demo.mjs 与 cargo test（可用 CARGO_TEST_FLAGS 追加参数）。
# 用法：
#   scripts/e2e-smoke.sh [--out DIR] [--skip-bridge] [--skip-cargo] [--keep-tmp]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_ROOT="${TMPDIR:-/tmp}/zcode-rune"
REAL_HOME="${HOME:-}"
OUT_DIR="${RUNE_E2E_OUT:-${TMP_ROOT}/zcode-rune-e2e}"
SKIP_BRIDGE=0
SKIP_CARGO=0
KEEP_TMP=0

usage() {
  cat <<'EOF'
Usage: scripts/e2e-smoke.sh [options]

Options:
  --out DIR        output directory for trees/logs (default: $TMPDIR/zcode-rune/zcode-rune-e2e)
  --skip-bridge    skip node bridge/test-demo.mjs
  --skip-cargo     skip cargo test
  --keep-tmp       keep the temporary HOME directory for inspection
  -h, --help       show this help

Environment:
  ZCODE_RUNE_BIN   explicit zcode-rune binary (default auto-detect)
  RUNE_E2E_TIMEOUT per-command timeout in seconds (default 180)
  RUNE_CPU_FIRST   passed through (e.g. only for CpuPainter)
EOF
}

while (( $# )); do
  case "$1" in
    --out)
      [[ $# -ge 2 ]] || { echo "e2e: --out needs a directory" >&2; exit 2; }
      OUT_DIR="$2"; shift 2 ;;
    --out=*)
      OUT_DIR="${1#*=}"; shift ;;
    --skip-bridge)
      SKIP_BRIDGE=1; shift ;;
    --skip-cargo)
      SKIP_CARGO=1; shift ;;
    --keep-tmp)
      KEEP_TMP=1; shift ;;
    -h|--help)
      usage; exit 0 ;;
    *)
      echo "e2e: unknown option $1" >&2
      usage >&2
      exit 2 ;;
  esac
done

find_bin() {
  local candidates=()
  if [[ -n "${ZCODE_RUNE_BIN:-}" ]]; then
    candidates+=("${ZCODE_RUNE_BIN}")
  fi
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    candidates+=(
      "${CARGO_TARGET_DIR}/debug/zcode-rune"
      "${CARGO_TARGET_DIR}/release/zcode-rune"
      "${CARGO_TARGET_DIR}/release-thin/zcode-rune"
    )
  fi
  candidates+=(
    "${ROOT}/target/debug/zcode-rune"
    "${ROOT}/target/release/zcode-rune"
    "${ROOT}/target/release-thin/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/debug/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/release/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/release-thin/zcode-rune"
  )
  local candidate
  for candidate in "${candidates[@]}"; do
    if [[ -x "${candidate}" ]]; then
      if [[ "${candidate}" != /* ]]; then
        candidate="${PWD}/${candidate}"
      fi
      printf '%s\n' "${candidate}"
      return 0
    fi
  done
  return 1
}

BIN="$(find_bin || true)"
if [[ -z "${BIN}" ]]; then
  cat >&2 <<EOF
zcode-rune binary not found.
Build it first: (cd "${ROOT}" && cargo build)
Or set ZCODE_RUNE_BIN=/path/to/zcode-rune
EOF
  exit 127
fi

if [[ ! -f /usr/share/vulkan/icd.d/lvp_icd.json ]]; then
  echo "e2e: Lavapipe ICD not found at /usr/share/vulkan/icd.d/lvp_icd.json" >&2
  exit 1
fi

mkdir -p "${TMP_ROOT}" "${OUT_DIR}"
TMP_HOME="$(mktemp -d "${TMP_ROOT}/zcode-rune-e2e-home.XXXXXX")"
cleanup() {
  if (( KEEP_TMP )); then
    echo "[e2e] kept temp HOME: ${TMP_HOME}" >&2
  else
    rm -rf "${TMP_HOME}"
  fi
}
trap cleanup EXIT

export XDG_CONFIG_HOME="${TMP_HOME}/.config"
export XDG_CACHE_HOME="${TMP_HOME}/.cache"
export XDG_DATA_HOME="${TMP_HOME}/.local/share"
mkdir -p "${XDG_CONFIG_HOME}" "${XDG_CACHE_HOME}" "${XDG_DATA_HOME}"
# 临时 HOME 下仍让 fontconfig 读取宿主已有的用户字体（Noto Sans CJK 等）。
if [[ -d "${REAL_HOME}/.local/share/fonts" && ! -e "${XDG_DATA_HOME}/fonts" ]]; then
  ln -s "${REAL_HOME}/.local/share/fonts" "${XDG_DATA_HOME}/fonts"
fi

RUNE_ENV=(
  env
  HOME="${TMP_HOME}"
  XDG_CONFIG_HOME="${XDG_CONFIG_HOME}"
  XDG_CACHE_HOME="${XDG_CACHE_HOME}"
  XDG_DATA_HOME="${XDG_DATA_HOME}"
  VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
  WGPU_BACKEND="${WGPU_BACKEND:-vulkan}"
  WGPU_ADAPTER_NAME="${WGPU_ADAPTER_NAME:-llvmpipe}"
  RUNE_A11Y_WARN=0
)
TIMEOUT="${RUNE_E2E_TIMEOUT:-180}"

cat > "${OUT_DIR}/assert-tree.mjs" <<'NODE'
import fs from 'node:fs';

const [, , treePath, scene] = process.argv;
if (!treePath || !scene) {
  console.error('usage: assert-tree.mjs TREE.json SCENE');
  process.exit(2);
}

const specs = {
  dark: {
    required: [
      'zcode-workspace-shell',
      'workspace-sidebar',
      'workspace-header',
      'conversation-panel',
      'timeline-root',
      'composer-shell',
      'composer-input',
      'composer-send',
      'sidebar-new-task',
      'header-session-title',
    ],
    prefixes: ['tl-code-comments-', 'tl-code-comment-'],
  },
  terminal: {
    required: [
      'side-pane-preview',
      'side-pane-tabbar',
      'preview-tab-preview',
      'preview-tab-file',
      'preview-tab-diff',
      'preview-tab-terminal',
      'terminal-panel',
      'terminal-tabbar',
      'terminal-tabs',
      'terminal-tab-select-term_bash',
      'terminal-tab-select-term_cargo',
      'terminal-output',
      'terminal-input-row',
      'terminal-input',
      'composer-shell',
      'composer-input',
      'composer-attachments',
    ],
    prefixes: ['composer-attachment-'],
  },
  diff: {
    required: [
      'side-pane-preview',
      'side-pane-tabbar',
      'preview-tab-diff',
      'preview-diff-tab',
      'diff-branch-trigger',
      'diff-changes',
      'diff-changes-list',
      'git-commit-box',
      'git-commit-input',
      'git-commit-submit',
      'diff-view-body',
      'diff-mode-unified',
      'diff-mode-split',
    ],
    prefixes: ['diff-file-unified-', 'git-change-'],
  },
  settings: {
    required: [
      'zcode-workspace-shell',
      'workspace-header',
      'header-browser-ext',
      'settings-modal',
      'settings-header',
      'settings-body',
      'settings-sections',
      'settings-appearance',
      'settings-browser',
      'settings-auth',
      'settings-behavior',
      'settings-demo',
      'settings-connection',
    ],
    prefixes: ['settings-browser-tab-'],
  },
  'script-typed': {
    required: ['zcode-workspace-shell', 'composer-shell', 'composer-input'],
    textIncludes: ['e2e-script-ok'],
  },
  'script-palette': {
    required: ['command-palette', 'palette-header', 'palette-search', 'palette-list'],
    prefixes: ['palette-item-'],
  },
};

const spec = specs[scene];
if (!spec) {
  console.error(`assert-tree: unknown scene ${scene}`);
  process.exit(2);
}

let tree;
try {
  tree = JSON.parse(fs.readFileSync(treePath, 'utf8'));
} catch (error) {
  console.error(`assert-tree[${scene}]: cannot parse ${treePath}: ${error.message}`);
  process.exit(1);
}

const errors = [];
if (!Array.isArray(tree.elements)) {
  errors.push('elements is not an array');
}
const elements = Array.isArray(tree.elements) ? tree.elements : [];
if (!Array.isArray(tree.warnings)) {
  errors.push('warnings is not an array');
} else if (tree.warnings.length > 0) {
  errors.push(`warnings is not empty: ${JSON.stringify(tree.warnings)}`);
}
if (Array.isArray(tree.viewport)) {
  const [w, h] = tree.viewport;
  if (Number(w) !== 1440 || Number(h) !== 900) {
    errors.push(`unexpected viewport ${JSON.stringify(tree.viewport)} (expected [1440,900])`);
  }
} else {
  errors.push('viewport missing');
}

const keyed = elements.filter((e) => typeof e.key === 'string').map((e) => e.key);
const keySet = new Set(keyed);
for (const key of spec.required ?? []) {
  if (!keySet.has(key)) errors.push(`missing key: ${key}`);
}
for (const prefix of spec.prefixes ?? []) {
  if (!keyed.some((key) => key.startsWith(prefix))) errors.push(`missing key prefix: ${prefix}*`);
}
for (const needle of spec.textIncludes ?? []) {
  if (!elements.some((e) => typeof e.text === 'string' && e.text.includes(needle))) {
    errors.push(`missing text containing: ${needle}`);
  }
}
if (elements.length < 40) errors.push(`too few elements: ${elements.length}`);

if (errors.length > 0) {
  console.error(`[assert-tree] ${scene}: FAILED (${errors.length} issue(s))`);
  for (const message of errors) console.error(`  - ${message}`);
  process.exit(1);
}
console.log(
  `[assert-tree] ${scene}: ok (${elements.length} elements, ${keySet.size} keys, warnings: [])`,
);
NODE

run_rune() {
  local log="$1"
  shift
  "${RUNE_ENV[@]}" timeout "${TIMEOUT}" "${BIN}" "$@" >"${log}" 2>&1
}

run_scene() {
  local scene="$1"
  local tree="${OUT_DIR}/tree-${scene}.json"
  local log="${OUT_DIR}/${scene}.log"
  echo "[e2e] scene ${scene} -> ${tree}"
  rm -f "${tree}"
  if ! run_rune "${log}" --scene "${scene}" --tree "${tree}" --size 1440x900 --scale 1; then
    echo "[e2e] FAIL scene ${scene} (log: ${log})" >&2
    tail -n 40 "${log}" >&2 || true
    exit 1
  fi
  node "${OUT_DIR}/assert-tree.mjs" "${tree}" "${scene}"
}

run_script_case() {
  local scene="$1"
  local case_name="$2"
  local script_file="${OUT_DIR}/${case_name}.json"
  local tree="${OUT_DIR}/tree-${case_name}.json"
  local log="${OUT_DIR}/${case_name}.log"
  echo "[e2e] script case ${case_name} (scene ${scene})"
  rm -f "${tree}"
  if ! run_rune "${log}" --scene "${scene}" --script "${script_file}" --tree "${tree}" --size 1440x900 --scale 1; then
    echo "[e2e] FAIL script case ${case_name} (log: ${log})" >&2
    tail -n 40 "${log}" >&2 || true
    exit 1
  fi
  node "${OUT_DIR}/assert-tree.mjs" "${tree}" "${case_name}"
}

echo "[e2e] bin=${BIN}"
echo "[e2e] out=${OUT_DIR}"
echo "[e2e] HOME=${TMP_HOME}"

cd "${ROOT}"
for scene in dark terminal diff settings; do
  run_scene "${scene}"
done

# docs/rune-api.md §6: --script FILE.json steps use {"t":..., "type":"tap"|"type"|"key", ...}.
# "type" requires prior focus; {"focus_key":"composer-input"} focuses directly.
cat > "${OUT_DIR}/script-typed.json" <<'JSON'
[
  {"t": 0.10, "focus_key": "composer-input"},
  {"t": 0.25, "type": "type", "text": "e2e-script-ok", "every": 0.01}
]
JSON
run_script_case dark script-typed

# Ctrl+K (portable "cmd": true maps to Control on Linux) opens the command palette.
cat > "${OUT_DIR}/script-palette.json" <<'JSON'
[
  {"t": 0.05, "type": "key", "name": "k", "cmd": true}
]
JSON
run_script_case dark script-palette

if (( SKIP_BRIDGE == 0 )); then
  echo "[e2e] node bridge/test-demo.mjs"
  bridge_log="${OUT_DIR}/bridge-test-demo.log"
  if (cd "${ROOT}" && env HOME="${TMP_HOME}" XDG_CONFIG_HOME="${XDG_CONFIG_HOME}" XDG_CACHE_HOME="${XDG_CACHE_HOME}" node bridge/test-demo.mjs) >"${bridge_log}" 2>&1; then
    tail -n 2 "${bridge_log}" | sed 's/^/    /'
    echo "[e2e] PASS bridge/test-demo.mjs"
  else
    echo "[e2e] FAIL bridge/test-demo.mjs (log: ${bridge_log})" >&2
    tail -n 60 "${bridge_log}" >&2 || true
    exit 1
  fi
else
  echo "[e2e] skipped bridge/test-demo.mjs (--skip-bridge)"
fi

if (( SKIP_CARGO == 0 )); then
  echo "[e2e] cargo test ${CARGO_TEST_FLAGS:-}"
  cargo_log="${OUT_DIR}/cargo-test.log"
  if (cd "${ROOT}" && cargo test ${CARGO_TEST_FLAGS:-}) >"${cargo_log}" 2>&1; then
    grep -E '^test result:' "${cargo_log}" | tail -n 3 | sed 's/^/    /' || true
    echo "[e2e] PASS cargo test"
  else
    echo "[e2e] FAIL cargo test (log: ${cargo_log})" >&2
    tail -n 80 "${cargo_log}" >&2 || true
    exit 1
  fi
else
  echo "[e2e] skipped cargo test (--skip-cargo)"
fi

echo "[e2e] ALL CHECKS PASSED (artifacts: ${OUT_DIR})"
