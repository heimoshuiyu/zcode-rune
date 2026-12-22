#!/usr/bin/env bash
# 以离线 demo 模式启动 zcode-rune；额外参数原样透传（例如 --demo-rate 50）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_ROOT="${TMPDIR:-/tmp}/zcode-rune"

find_bin() {
  local candidates=()
  if [[ -n "${ZCODE_RUNE_BIN:-}" ]]; then
    candidates+=("${ZCODE_RUNE_BIN}")
  fi
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    candidates+=(
      "${CARGO_TARGET_DIR}/release-thin/zcode-rune"
      "${CARGO_TARGET_DIR}/release/zcode-rune"
      "${CARGO_TARGET_DIR}/debug/zcode-rune"
    )
  fi
  candidates+=(
    "${ROOT}/target/release-thin/zcode-rune"
    "${ROOT}/target/release/zcode-rune"
    "${ROOT}/target/debug/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/release-thin/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/release/zcode-rune"
    "${TMP_ROOT}/zcode-rune-target/debug/zcode-rune"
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
exec "${BIN}" --demo "$@"
