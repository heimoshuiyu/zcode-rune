#!/usr/bin/env bash
# 无头批量截图：默认 1440x900，输出到 ${TMPDIR:-/tmp}/zcode-rune/zcode-rune-snaps/<scene>.png。
# 用法：
#   scripts/snap.sh                        # 默认 10 场景：dark light empty mega permission preview workflow terminal diff settings
#   scripts/snap.sh dark empty             # 指定场景
#   RUNE_CPU_FIRST=only scripts/snap.sh    # 或 scripts/snap.sh --cpu-first
#   scripts/snap.sh --out DIR --scene mega
# 额外 Rune 参数可放在 -- 之后（追加到每次调用）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_ROOT="${TMPDIR:-/tmp}/zcode-rune"
REAL_HOME="${HOME:-}"
OUT_DIR="${RUNE_SNAP_DIR:-${TMP_ROOT}/zcode-rune-snaps}"
SIZE="1440x900"
SCALE="1"
CPU_FIRST="${RUNE_CPU_FIRST:-}"
SCENES=()
EXTRA=()

usage() {
  cat <<'EOF'
Usage: scripts/snap.sh [options] [scene ...] [-- extra-rune-args...]

Options:
  --out DIR        output directory (default: $TMPDIR/zcode-rune/zcode-rune-snaps)
  --size WxH       viewport size (default 1440x900)
  --scale N        output scale (default 1)
  --scene NAME     add a scene (repeatable; default: dark light empty mega
                   permission preview workflow terminal diff settings)
  --cpu-first      set RUNE_CPU_FIRST=only (pure CPU painter)
  -h, --help       show this help
EOF
}

while (( $# )); do
  case "$1" in
    --out)
      [[ $# -ge 2 ]] || { echo "snap: --out needs a directory" >&2; exit 2; }
      OUT_DIR="$2"; shift 2 ;;
    --out=*)
      OUT_DIR="${1#*=}"; shift ;;
    --size)
      [[ $# -ge 2 ]] || { echo "snap: --size needs WxH" >&2; exit 2; }
      SIZE="$2"; shift 2 ;;
    --size=*)
      SIZE="${1#*=}"; shift ;;
    --scale)
      [[ $# -ge 2 ]] || { echo "snap: --scale needs a number" >&2; exit 2; }
      SCALE="$2"; shift 2 ;;
    --scale=*)
      SCALE="${1#*=}"; shift ;;
    --scene)
      [[ $# -ge 2 ]] || { echo "snap: --scene needs a name" >&2; exit 2; }
      SCENES+=("$2"); shift 2 ;;
    --scene=*)
      SCENES+=("${1#*=}"); shift ;;
    --cpu-first)
      CPU_FIRST="only"; shift ;;
    -h|--help)
      usage; exit 0 ;;
    --)
      shift
      EXTRA=("$@")
      break ;;
    -*)
      echo "snap: unknown option $1" >&2
      usage >&2
      exit 2 ;;
    *)
      SCENES+=("$1"); shift ;;
  esac
done

if (( ${#SCENES[@]} == 0 )); then
  SCENES=(dark light empty mega permission preview workflow terminal diff settings)
fi

find_bin() {
  local candidates=()
  if [[ -n "${ZCODE_RUNE_BIN:-}" ]]; then
    candidates+=("${ZCODE_RUNE_BIN}")
  fi
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    candidates+=("${CARGO_TARGET_DIR}/debug/zcode-rune" "${CARGO_TARGET_DIR}/release/zcode-rune" "${CARGO_TARGET_DIR}/release-thin/zcode-rune")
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
  echo "snap: Lavapipe ICD not found at /usr/share/vulkan/icd.d/lvp_icd.json" >&2
  exit 1
fi

mkdir -p "${TMP_ROOT}" "${OUT_DIR}"
TMP_HOME="$(mktemp -d "${TMP_ROOT}/zcode-rune-snap-home.XXXXXX")"
cleanup() {
  rm -rf "${TMP_HOME}"
}
trap cleanup EXIT

export HOME="${TMP_HOME}"
export XDG_CONFIG_HOME="${HOME}/.config"
export XDG_CACHE_HOME="${HOME}/.cache"
export XDG_DATA_HOME="${HOME}/.local/share"
mkdir -p "${XDG_CONFIG_HOME}" "${XDG_CACHE_HOME}" "${XDG_DATA_HOME}"
# 临时 HOME 下仍让 fontconfig 读取宿主已有的用户字体（Noto Sans CJK 等）。
if [[ -d "${REAL_HOME}/.local/share/fonts" && ! -e "${XDG_DATA_HOME}/fonts" ]]; then
  ln -s "${REAL_HOME}/.local/share/fonts" "${XDG_DATA_HOME}/fonts"
fi

# 无头软件渲染：Lavapipe Vulkan ICD；RUNE_CPU_FIRST=only 时走纯 CPU painter。
export VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/lvp_icd.json"
export WGPU_BACKEND="${WGPU_BACKEND:-vulkan}"
export WGPU_ADAPTER_NAME="${WGPU_ADAPTER_NAME:-llvmpipe}"
export RUNE_A11Y_WARN="0"
if [[ -n "${CPU_FIRST}" ]]; then
  export RUNE_CPU_FIRST="${CPU_FIRST}"
fi

echo "[snap] bin=${BIN}" >&2
echo "[snap] size=${SIZE} scale=${SCALE} out=${OUT_DIR} scenes=${SCENES[*]} renderer=${RUNE_CPU_FIRST:-lavapipe}" >&2

cd "${ROOT}"
declare -a OK=()
declare -a FAILED=()
for scene in "${SCENES[@]}"; do
  if [[ -z "${scene}" ]]; then
    FAILED+=("(empty scene name)")
    continue
  fi
  out="${OUT_DIR}/${scene}.png"
  rm -f "${out}"
  echo "[snap] -> ${out}" >&2
  # Rune 确切参数见 docs/rune-api.md §6：--snap OUT --scene NAME --size WxH --scale N --settle。
  if "${BIN}" --snap "${out}" --scene "${scene}" --size "${SIZE}" --scale "${SCALE}" --settle ${EXTRA[@]+"${EXTRA[@]}"}; then
    if [[ -s "${out}" ]]; then
      OK+=("${scene}")
    else
      FAILED+=("${scene} (missing/empty output)")
    fi
  else
    FAILED+=("${scene} (exit $?)")
  fi
done

if (( ${#OK[@]} > 0 )); then
  echo "[snap] generated ${#OK[@]} PNG(s) in ${OUT_DIR}:" >&2
  (cd "${OUT_DIR}" && ls -lh -- "${OK[@]/%/.png}") >&2
fi
if (( ${#FAILED[@]} > 0 )); then
  echo "[snap] failed scenes: ${FAILED[*]}" >&2
  exit 1
fi
