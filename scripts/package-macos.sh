#!/usr/bin/env bash
# Build macOS arm64 release artifact: ZCode Rune.app inside a .dmg.
# Must run on macOS (uses iconutil, sips and hdiutil). Unsigned v0.1.0 (no codesign/notarization).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${VERSION:-0.1.0}"
DIST_DIR="${DIST_DIR:-$ROOT/dist/v$VERSION}"
NODE_CACHE_DIR="${NODE_CACHE_DIR:-/tmp/opencode/zcode-rune-release/node-cache}"
KEYRING_CACHE_DIR="${KEYRING_CACHE_DIR:-/tmp/opencode/zcode-rune-release/keyring-cache}"
TARGET="darwin-arm64"
PACK="${RUNTIME_PACK:-$ROOT/target/runtime-pack-darwin-arm64.zst}"
NODE_BIN="$NODE_CACHE_DIR/darwin-arm64/node"
NODE_LICENSE="$NODE_CACHE_DIR/darwin-arm64/LICENSE"
KEYRING_DIR="$KEYRING_CACHE_DIR/@napi-rs/keyring-darwin-arm64"
ICONS="$ROOT/packaging/icons"
OFFICE_ENGINE_BIN="${OFFICE_ENGINE_BIN:-/tmp/opencode/zcode-rune-release/office-bins/darwin-arm64/zcode-office-engine}"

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
    "$ROOT/target/release-thin/zcode-rune" \
    "$ROOT/target/release/zcode-rune" \
    "$ROOT/target/aarch64-apple-darwin/release-thin/zcode-rune" \
    "$ROOT/target/aarch64-apple-darwin/release/zcode-rune"; do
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
    echo "package-macos: missing project LICENSE for licenses directory" >&2
    exit 1
  fi
}

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "package-macos: must run on macOS (requires iconutil, sips, hdiutil)" >&2
  exit 1
fi
for tool in iconutil sips hdiutil; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "package-macos: required macOS tool missing: $tool" >&2
    exit 1
  fi
done

BIN="$(find_bin || true)"
if [[ -z "$BIN" || ! -f "$BIN" ]]; then
  cat >&2 <<EOF
package-macos: zcode-rune macOS arm64 binary not found.
Build it with:
  ZCODE_RUNE_RUNTIME_PACK="$PACK" cargo build --profile release-thin --features embedded-runtime --locked
or set ZCODE_RUNE_BIN=/path/to/zcode-rune.
EOF
  exit 1
fi
if [[ "${SKIP_OFFICE_ENGINE:-0}" != "1" ]]; then
  if [[ ! -f "$OFFICE_ENGINE_BIN" ]]; then
    echo "package-macos: zcode-office-engine binary not found: $OFFICE_ENGINE_BIN (set OFFICE_ENGINE_BIN or SKIP_OFFICE_ENGINE=1)" >&2
    exit 1
  fi
else
  echo "package-macos: SKIP_OFFICE_ENGINE=1, omitting zcode-office-engine" >&2
fi

if [[ ! -f "$NODE_BIN" || ! -f "$NODE_LICENSE" ]]; then
  echo "package-macos: Node 24 cache missing; running scripts/fetch-node.mjs" >&2
  node "$ROOT/scripts/fetch-node.mjs"
fi
if [[ ! -f "$NODE_BIN" || ! -f "$NODE_LICENSE" ]]; then
  echo "package-macos: missing Node 24 runtime files: $NODE_BIN / $NODE_LICENSE" >&2
  exit 1
fi
if [[ ! -f "$ICONS/icon-1024.png" ]]; then
  echo "package-macos: running scripts/gen-icons.py" >&2
  python3 "$ROOT/scripts/gen-icons.py"
fi
if [[ "${SKIP_PACK:-0}" != "1" && ( "${REBUILD_PACK:-0}" == "1" || ! -f "$PACK" ) ]]; then
  if [[ ! -d "$KEYRING_DIR" ]]; then
    node "$ROOT/scripts/fetch-node.mjs"
  fi
  echo "package-macos: building runtime pack $PACK" >&2
  node "$ROOT/scripts/bundle-runtime.mjs" \
    --target "$TARGET" --out "$PACK" --keyring-dir "$KEYRING_DIR" >/dev/null
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/zcode-pkg-macos.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$DIST_DIR"
APP="$WORK/ZCode Rune.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m 755 "$BIN" "$APP/Contents/MacOS/zcode-rune"
install -m 755 "$NODE_BIN" "$APP/Contents/Resources/node"
if [[ "${SKIP_OFFICE_ENGINE:-0}" != "1" ]]; then
  install -m 755 "$OFFICE_ENGINE_BIN" "$APP/Contents/Resources/zcode-office-engine"
fi
stage_licenses "$APP/Contents/Resources/licenses"
cp -f "$ROOT/packaging/Info.plist" "$APP/Contents/Info.plist"
if [[ -x /usr/libexec/PlistBuddy ]]; then
  /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$APP/Contents/Info.plist" >/dev/null || true
  /usr/libexec/PlistBuddy -c "Set :CFBundleVersion $VERSION" "$APP/Contents/Info.plist" >/dev/null || true
fi
printf 'APPL????' > "$APP/Contents/PkgInfo"

ICONSET="$WORK/icon.iconset"
mkdir -p "$ICONSET"
cp -f "$ICONS/icon-16.png" "$ICONSET/icon_16x16.png"
cp -f "$ICONS/icon-32.png" "$ICONSET/icon_16x16@2x.png"
cp -f "$ICONS/icon-32.png" "$ICONSET/icon_32x32.png"
sips -z 64 64 "$ICONS/icon-128.png" --out "$ICONSET/icon_32x32@2x.png" >/dev/null
cp -f "$ICONS/icon-128.png" "$ICONSET/icon_128x128.png"
cp -f "$ICONS/icon-256.png" "$ICONSET/icon_128x128@2x.png"
cp -f "$ICONS/icon-256.png" "$ICONSET/icon_256x256.png"
cp -f "$ICONS/icon-512.png" "$ICONSET/icon_256x256@2x.png"
cp -f "$ICONS/icon-512.png" "$ICONSET/icon_512x512.png"
cp -f "$ICONS/icon-1024.png" "$ICONSET/icon_512x512@2x.png"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/icon.icns"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

DMG_STAGE="$WORK/dmg"
mkdir -p "$DMG_STAGE"
cp -a "$APP" "$DMG_STAGE/"
ln -s /Applications "$DMG_STAGE/Applications"
OUT_DMG="$DIST_DIR/ZCode-Rune-${VERSION}-arm64.dmg"
hdiutil create -volname "ZCode Rune" -srcfolder "$DMG_STAGE" -ov -format UDZO "$OUT_DMG"

echo "macOS package written to $DIST_DIR:"
printf '  %s  %s  %s bytes\n' "$(hash_file "$OUT_DMG")" "$OUT_DMG" "$(wc -c < "$OUT_DMG")"
