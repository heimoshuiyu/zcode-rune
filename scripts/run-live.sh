#!/usr/bin/env bash
# 以 --live 启动 zcode-rune（真实 ZCode Local Host 桥）。
# 默认 ZCODE_ROOT 为仓库同级的 ../ZCode；--isolated 会把 HOME 与 ZCODE_DATA_BASE_DIR 指向临时目录。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_ROOT="${TMPDIR:-/tmp}/zcode-rune"
export ZCODE_ROOT="${ZCODE_ROOT:-$(cd "$(dirname "$0")/../.." && pwd)/ZCode}"
REAL_HOME="${HOME:-}"

ISOLATED=0
PASSTHROUGH=()
for arg in "$@"; do
  if [[ "${arg}" == "--isolated" ]]; then
    ISOLATED=1
  else
    PASSTHROUGH+=("${arg}")
  fi
done

ISO_DIR=""
cleanup() {
  if [[ -n "${ISO_DIR}" && "${ZCODE_RUNE_KEEP_ISOLATED:-0}" != "1" ]]; then
    rm -rf "${ISO_DIR}"
  fi
}
trap cleanup EXIT

if (( ISOLATED )); then
  mkdir -p "${TMP_ROOT}"
  ISO_DIR="$(mktemp -d "${TMP_ROOT}/zcode-rune-live.XXXXXX")"
  export HOME="${ISO_DIR}/home"
  export ZCODE_DATA_BASE_DIR="${ISO_DIR}/zcode-data"
  mkdir -p "${HOME}" "${ZCODE_DATA_BASE_DIR}" "${HOME}/.config" "${HOME}/.cache" "${HOME}/.local/share"
  export XDG_CONFIG_HOME="${HOME}/.config"
  export XDG_CACHE_HOME="${HOME}/.cache"
  export XDG_DATA_HOME="${HOME}/.local/share"
  # 保持临时 HOME 可写隔离，同时让 fontconfig 能看到宿主已有的用户字体（CJK 渲染）。
  if [[ -d "${REAL_HOME}/.local/share/fonts" && ! -e "${XDG_DATA_HOME}/fonts" ]]; then
    ln -s "${REAL_HOME}/.local/share/fonts" "${XDG_DATA_HOME}/fonts"
  fi
  echo "[run-live] isolated HOME=${HOME}" >&2
  echo "[run-live] isolated ZCODE_DATA_BASE_DIR=${ZCODE_DATA_BASE_DIR}" >&2
  if [[ "${ZCODE_RUNE_KEEP_ISOLATED:-0}" == "1" ]]; then
    echo "[run-live] ZCODE_RUNE_KEEP_ISOLATED=1，退出后保留隔离目录 ${ISO_DIR}" >&2
  fi
fi

echo "[run-live] ZCODE_ROOT=${ZCODE_ROOT}" >&2

find_bin() {
  local candidates=()
  if [[ -n "${ZCODE_RUNE_BIN:-}" ]]; then
    candidates+=("${ZCODE_RUNE_BIN}")
  fi
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    candidates+=("${CARGO_TARGET_DIR}/debug/zcode-rune" "${CARGO_TARGET_DIR}/release/zcode-rune")
  fi
  candidates+=(
    "${ROOT}/target/debug/zcode-rune"
    "${ROOT}/target/release/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/debug/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/release/zcode-rune"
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

cd "${ROOT}"
set +e
"${BIN}" --live ${PASSTHROUGH[@]+"${PASSTHROUGH[@]}"}
status=$?
set -e
exit "${status}"
