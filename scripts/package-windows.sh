#!/usr/bin/env bash
# Build Windows x64 release artifacts: portable .zip and NSIS per-user setup.exe.
# Can run on Linux (cross-staged + makensis) or Windows Git Bash. No admin required to install.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${VERSION:-0.1.0}"
DIST_DIR="${DIST_DIR:-$ROOT/dist/v$VERSION}"
NODE_CACHE_DIR="${NODE_CACHE_DIR:-/tmp/opencode/zcode-rune-release/node-cache}"
KEYRING_CACHE_DIR="${KEYRING_CACHE_DIR:-/tmp/opencode/zcode-rune-release/keyring-cache}"
TARGET="win32-x64"
PACK="${RUNTIME_PACK:-$ROOT/target/runtime-pack-win32-x64.zst}"
NODE_BIN="$NODE_CACHE_DIR/win32-x64/node.exe"
NODE_LICENSE="$NODE_CACHE_DIR/win32-x64/LICENSE"
KEYRING_DIR="$KEYRING_CACHE_DIR/@napi-rs/keyring-win32-x64-msvc"
ICONS="$ROOT/packaging/icons"
OFFICE_ENGINE_BIN="${OFFICE_ENGINE_BIN:-/tmp/opencode/zcode-rune-release/office-bins/win32-x64/zcode-office-engine.exe}"

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

find_bin() {
  if [[ -n "${ZCODE_RUNE_BIN:-}" ]]; then
    printf '%s\n' "$ZCODE_RUNE_BIN"
    return 0
  fi
  local candidate
  for candidate in \
    "$ROOT/target/x86_64-pc-windows-msvc/release-thin/zcode-rune.exe" \
    "$ROOT/target/x86_64-pc-windows-msvc/release/zcode-rune.exe" \
    "$ROOT/target/release-thin/zcode-rune.exe" \
    "$ROOT/target/release/zcode-rune.exe"; do
    if [[ -f "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

stage_licenses() {
  local dest="$1"
  local file
  mkdir -p "$dest"
  for file in LICENSE NOTICE THIRD-PARTY-NOTICES.md; do
    if [[ -f "$ROOT/$file" ]]; then
      cp -f "$ROOT/$file" "$dest/$file"
    fi
  done
  for file in assets/ZCODE-LICENSE-Apache-2.0.txt assets/ZCODE-NOTICE.md; do
    if [[ -f "$ROOT/$file" ]]; then
      cp -f "$ROOT/$file" "$dest/$(basename "$file")"
    fi
  done
  if [[ -d "$ROOT/packaging/licenses" ]]; then
    cp -a "$ROOT/packaging/licenses/." "$dest/"
  fi
  if [[ -f "$NODE_LICENSE" ]]; then
    cp -f "$NODE_LICENSE" "$dest/NODE-LICENSE.txt"
  fi
  local znotices="${ZCODE_NOTICES_DIR:-${ZCODE_ROOT:-$ROOT/../ZCode}}"
  if [[ -f "$znotices/THIRD-PARTY-NOTICES.md" ]]; then
    cp -f "$znotices/THIRD-PARTY-NOTICES.md" "$dest/ZCODE-THIRD-PARTY-NOTICES.md"
  elif [[ -f "$znotices/ZCODE-THIRD-PARTY-NOTICES.md" ]]; then
    cp -f "$znotices/ZCODE-THIRD-PARTY-NOTICES.md" "$dest/ZCODE-THIRD-PARTY-NOTICES.md"
  fi
  if [[ -f "$znotices/third-party/inventory.json" ]]; then
    cp -f "$znotices/third-party/inventory.json" "$dest/ZCODE-third-party-inventory.json"
  elif [[ -f "$znotices/ZCODE-third-party-inventory.json" ]]; then
    cp -f "$znotices/ZCODE-third-party-inventory.json" "$dest/ZCODE-third-party-inventory.json"
  fi
  if [[ ! -f "$dest/LICENSE" ]]; then
    echo "package-windows: missing project LICENSE for licenses directory" >&2
    exit 1
  fi
}

BIN="$(find_bin || true)"
if [[ -z "$BIN" || ! -f "$BIN" ]]; then
  cat >&2 <<EOF
package-windows: zcode-rune.exe not found.
Build it for x86_64-pc-windows-msvc with --profile release-thin --features embedded-runtime
(ZCODE_RUNE_RUNTIME_PACK="$PACK") or set ZCODE_RUNE_BIN=/path/to/zcode-rune.exe.
EOF
  exit 1
fi
if ! command -v zip >/dev/null 2>&1; then
  echo "package-windows: required tool 'zip' not found" >&2
  exit 1
fi
if [[ "${SKIP_OFFICE_ENGINE:-0}" != "1" ]]; then
  if [[ ! -f "$OFFICE_ENGINE_BIN" ]]; then
    echo "package-windows: zcode-office-engine.exe not found: $OFFICE_ENGINE_BIN (set OFFICE_ENGINE_BIN or SKIP_OFFICE_ENGINE=1)" >&2
    exit 1
  fi
else
  echo "package-windows: SKIP_OFFICE_ENGINE=1, omitting zcode-office-engine.exe" >&2
fi

if [[ ! -f "$NODE_BIN" || ! -f "$NODE_LICENSE" ]]; then
  echo "package-windows: Node 24 cache missing; running scripts/fetch-node.mjs" >&2
  node "$ROOT/scripts/fetch-node.mjs"
fi
if [[ ! -f "$NODE_BIN" || ! -f "$NODE_LICENSE" ]]; then
  echo "package-windows: missing Node 24 runtime files: $NODE_BIN / $NODE_LICENSE" >&2
  exit 1
fi
if [[ ! -f "$ICONS/zcode-rune.ico" ]]; then
  echo "package-windows: running scripts/gen-icons.py" >&2
  python3 "$ROOT/scripts/gen-icons.py"
fi
if [[ "${SKIP_PACK:-0}" != "1" && ( "${REBUILD_PACK:-0}" == "1" || ! -f "$PACK" ) ]]; then
  if [[ ! -d "$KEYRING_DIR" ]]; then
    node "$ROOT/scripts/fetch-node.mjs"
  fi
  echo "package-windows: building runtime pack $PACK" >&2
  node "$ROOT/scripts/bundle-runtime.mjs" \
    --target "$TARGET" --out "$PACK" --keyring-dir "$KEYRING_DIR" >/dev/null
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/zcode-pkg-win.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$DIST_DIR"
STAGE="$WORK/stage"
mkdir -p "$STAGE"
cp -f "$BIN" "$STAGE/zcode-rune.exe"
cp -f "$NODE_BIN" "$STAGE/node.exe"
if [[ "${SKIP_OFFICE_ENGINE:-0}" != "1" ]]; then
  cp -f "$OFFICE_ENGINE_BIN" "$STAGE/zcode-office-engine.exe"
fi
stage_licenses "$STAGE/licenses"

# ---------- portable zip ----------
ZIP_ROOT="$WORK/zip"
ZIP_NAME="zcode-rune-${VERSION}-win-x64"
mkdir -p "$ZIP_ROOT/$ZIP_NAME"
cp -a "$STAGE/." "$ZIP_ROOT/$ZIP_NAME/"
OUT_ZIP="$DIST_DIR/$ZIP_NAME.zip"
rm -f "$OUT_ZIP"
( cd "$ZIP_ROOT" && zip -qr "$OUT_ZIP" "$ZIP_NAME" )

# ---------- NSIS setup.exe ----------
OUT_SETUP="$DIST_DIR/ZCode-Rune-${VERSION}-x64-setup.exe"
if [[ "${SKIP_NSIS:-0}" == "1" ]]; then
  echo "package-windows: SKIP_NSIS=1, setup.exe not built" >&2
else
  MAKENSIS="${MAKENSIS:-}"
  if [[ -z "$MAKENSIS" ]]; then
    for candidate in \
      /tmp/opencode/zcode-rune-release/tools/makensis \
      /tmp/opencode/zcode-rune-release/tools/nsis/makensis \
      "$(command -v makensis 2>/dev/null || true)" \
      "$(command -v makensis.exe 2>/dev/null || true)"; do
      if [[ -n "$candidate" && -x "$candidate" ]]; then
        MAKENSIS="$candidate"
        break
      fi
    done
  fi
  if [[ -z "$MAKENSIS" || ! -x "$MAKENSIS" ]]; then
    echo "package-windows: makensis not found; install NSIS or set MAKENSIS=/path/to/makensis (SKIP_NSIS=1 skips setup.exe)" >&2
    exit 1
  fi
  cp -f "$ROOT/packaging/installer.nsi" "$WORK/installer.nsi"
  cp -f "$ICONS/zcode-rune.ico" "$WORK/zcode-rune.ico"
  LOCAL_SETUP="zcode-rune-setup.exe"
  nsis_skip_args=()
  if [[ "${SKIP_OFFICE_ENGINE:-0}" == "1" ]]; then
    nsis_skip_args=(-DSKIP_OFFICE_ENGINE=1)
  fi
  (
    cd "$WORK"
    "$MAKENSIS" -V2 \
      -DAPP_VERSION="$VERSION" \
      -DSOURCE_DIR="stage" \
      -DOUT_FILE="$LOCAL_SETUP" \
      -DICON_ICO="zcode-rune.ico" \
      ${nsis_skip_args[@]+"${nsis_skip_args[@]}"} \
      "installer.nsi"
  )
  if [[ ! -f "$WORK/$LOCAL_SETUP" ]]; then
    echo "package-windows: makensis did not produce $LOCAL_SETUP" >&2
    exit 1
  fi
  mv -f "$WORK/$LOCAL_SETUP" "$OUT_SETUP"
fi

echo "Windows packages written to $DIST_DIR:"
printf '  %s  %s  %s bytes\n' "$(hash_file "$OUT_ZIP")" "$OUT_ZIP" "$(wc -c < "$OUT_ZIP")"
if [[ -f "$OUT_SETUP" ]]; then
  printf '  %s  %s  %s bytes\n' "$(hash_file "$OUT_SETUP")" "$OUT_SETUP" "$(wc -c < "$OUT_SETUP")"
fi
