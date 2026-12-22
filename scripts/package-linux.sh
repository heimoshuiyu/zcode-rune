#!/usr/bin/env bash
# Build Linux x64 release artifacts: .tar.gz, .deb and .AppImage.
# Prerequisites:
#   - zcode-rune binary built with --features embedded-runtime (ZCODE_RUNE_BIN overrides)
#   - Node 24 cache populated by scripts/fetch-node.mjs
#   - target/runtime-pack-linux-x64.zst (generated automatically from ZCode when missing)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${VERSION:-0.1.0}"
DIST_DIR="${DIST_DIR:-$ROOT/dist/v$VERSION}"
NODE_CACHE_DIR="${NODE_CACHE_DIR:-/tmp/opencode/zcode-rune-release/node-cache}"
TARGET="linux-x64"
PACK="${RUNTIME_PACK:-$ROOT/target/runtime-pack-linux-x64.zst}"
NODE_BIN="$NODE_CACHE_DIR/linux-x64/node"
NODE_LICENSE="$NODE_CACHE_DIR/linux-x64/LICENSE"
ICONS="$ROOT/packaging/icons"
OFFICE_ENGINE_BIN="${OFFICE_ENGINE_BIN:-/tmp/opencode/zcode-rune-release/office-bins/linux-x64/zcode-office-engine}"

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
  for candidate in "$ROOT/target/release-thin/zcode-rune" "$ROOT/target/release/zcode-rune"; do
    if [[ -x "$candidate" ]]; then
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
    echo "package-linux: missing project LICENSE for licenses directory" >&2
    exit 1
  fi
}

populate_share() {
  local share_root="$1"
  local size
  mkdir -p "$share_root/applications" "$share_root/metainfo"
  cp -f "$ROOT/packaging/ai.zcode.rune.desktop" "$share_root/applications/ai.zcode.rune.desktop"
  cp -f "$ROOT/packaging/ai.zcode.rune.metainfo.xml" "$share_root/metainfo/ai.zcode.rune.metainfo.xml"
  for size in 16 32 48 128 256 512 1024; do
    mkdir -p "$share_root/icons/hicolor/${size}x${size}/apps"
    cp -f "$ICONS/icon-$size.png" "$share_root/icons/hicolor/${size}x${size}/apps/ai.zcode.rune.png"
  done
  if [[ -f "$ICONS/icon.svg" ]]; then
    mkdir -p "$share_root/icons/hicolor/scalable/apps"
    cp -f "$ICONS/icon.svg" "$share_root/icons/hicolor/scalable/apps/ai.zcode.rune.svg"
  fi
}

BIN="$(find_bin || true)"
if [[ -z "$BIN" || ! -x "$BIN" ]]; then
  cat >&2 <<EOF
package-linux: zcode-rune binary not found.
Build it with:
  ZCODE_RUNE_RUNTIME_PACK="$PACK" cargo build --profile release-thin --features embedded-runtime --locked
or set ZCODE_RUNE_BIN=/path/to/zcode-rune.
EOF
  exit 1
fi
if [[ "${SKIP_OFFICE_ENGINE:-0}" != "1" ]]; then
  if [[ ! -f "$OFFICE_ENGINE_BIN" ]]; then
    echo "package-linux: zcode-office-engine binary not found: $OFFICE_ENGINE_BIN (set OFFICE_ENGINE_BIN or SKIP_OFFICE_ENGINE=1)" >&2
    exit 1
  fi
else
  echo "package-linux: SKIP_OFFICE_ENGINE=1, omitting zcode-office-engine" >&2
fi

if [[ ! -f "$NODE_BIN" || ! -f "$NODE_LICENSE" ]]; then
  echo "package-linux: Node 24 cache missing under $NODE_CACHE_DIR; running scripts/fetch-node.mjs" >&2
  node "$ROOT/scripts/fetch-node.mjs"
fi
if [[ ! -f "$NODE_BIN" || ! -f "$NODE_LICENSE" ]]; then
  echo "package-linux: missing Node 24 runtime files: $NODE_BIN / $NODE_LICENSE" >&2
  exit 1
fi
if [[ ! -f "$ICONS/icon-1024.png" || ! -f "$ICONS/icon-256.png" ]]; then
  echo "package-linux: missing packaging icons; running scripts/gen-icons.py" >&2
  python3 "$ROOT/scripts/gen-icons.py"
fi

if [[ "${SKIP_PACK:-0}" != "1" && ( "${REBUILD_PACK:-0}" == "1" || ! -f "$PACK" ) ]]; then
  echo "package-linux: building runtime pack $PACK" >&2
  extra=()
  if [[ -n "${ZCODE_RUNE_NODE_PTY_BIN:-}" ]]; then
    extra+=(--node-pty-bin "$ZCODE_RUNE_NODE_PTY_BIN")
  fi
  node "$ROOT/scripts/bundle-runtime.mjs" --target "$TARGET" --out "$PACK" "${extra[@]}" >/dev/null
fi

if command -v objdump >/dev/null 2>&1; then
  max_glibc="$(objdump -T "$BIN" 2>/dev/null | grep -oE 'GLIBC_[0-9.]+' | sed 's/GLIBC_//' | sort -Vu | tail -n 1 || true)"
  if [[ -n "$max_glibc" ]]; then
    echo "package-linux: binary max GLIBC symbol version: $max_glibc (release target: Ubuntu 22.04 glibc 2.35 or Debian 12 glibc 2.36)" >&2
    if [[ "$(printf '%s\n2.36\n' "$max_glibc" | sort -V | tail -n 1)" != "2.36" ]]; then
      echo "package-linux: WARNING: binary requires glibc $max_glibc > 2.36; build it in Ubuntu 22.04/Debian 12 for release packages" >&2
    fi
  fi
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/zcode-pkg-linux.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$DIST_DIR" "$WORK/share"
populate_share "$WORK/share"

# Common payload used by tar.gz/AppImage.
PAYLOAD="$WORK/payload"
mkdir -p "$PAYLOAD"
install -m 755 "$BIN" "$PAYLOAD/zcode-rune"
install -m 755 "$NODE_BIN" "$PAYLOAD/node"
if [[ "${SKIP_OFFICE_ENGINE:-0}" != "1" ]]; then
  install -m 755 "$OFFICE_ENGINE_BIN" "$PAYLOAD/zcode-office-engine"
fi
stage_licenses "$PAYLOAD/licenses"

# ---------- tar.gz ----------
TAR_NAME="zcode-rune-${VERSION}-linux-x64"
TAR_ROOT="$WORK/tar/$TAR_NAME"
mkdir -p "$TAR_ROOT"
cp -a "$PAYLOAD/." "$TAR_ROOT/"
cp -a "$WORK/share" "$TAR_ROOT/share"
OUT_TAR="$DIST_DIR/zcode-rune-${VERSION}-linux-x64.tar.gz"
tar --owner=0 --group=0 --numeric-owner -czf "$OUT_TAR" -C "$WORK/tar" "$TAR_NAME"

# ---------- .deb ----------
DEB_DATA="$WORK/deb/data"
mkdir -p "$DEB_DATA/usr/bin" "$DEB_DATA/usr/lib/zcode-rune" "$DEB_DATA/usr/share"
install -m 755 "$BIN" "$DEB_DATA/usr/bin/zcode-rune"
install -m 755 "$NODE_BIN" "$DEB_DATA/usr/lib/zcode-rune/node"
if [[ "${SKIP_OFFICE_ENGINE:-0}" != "1" ]]; then
  install -m 755 "$OFFICE_ENGINE_BIN" "$DEB_DATA/usr/lib/zcode-rune/zcode-office-engine"
fi
stage_licenses "$DEB_DATA/usr/lib/zcode-rune/licenses"
cp -a "$WORK/share/." "$DEB_DATA/usr/share/"
mkdir -p "$DEB_DATA/usr/share/doc/zcode-rune"
cp -f "$ROOT/LICENSE" "$DEB_DATA/usr/share/doc/zcode-rune/copyright"
CONTROL="$WORK/deb/control"
mkdir -p "$CONTROL"
INSTALLED_SIZE="$(du -sk "$DEB_DATA" | awk '{print $1}')"
cat > "$CONTROL/control" <<EOF
Package: zcode-rune
Version: $VERSION
Section: devel
Priority: optional
Architecture: amd64
Maintainer: zcode-rune contributors <zcode-rune@users.noreply.github.com>
Depends: libc6 (>= 2.35), libgcc-s1, libstdc++6, libvulkan1, libxkbcommon0
Recommends: libwayland-client0 | libx11-6, mesa-vulkan-drivers, fonts-noto-cjk
Installed-Size: $INSTALLED_SIZE
Homepage: https://github.com/heimoshuiyu/zcode-rune
Description: Unofficial native desktop client for ZCode built on Rune
 ZCode Rune is an unofficial native desktop client for ZCode built with
 Rust and the Rune UI framework. Includes an embedded ZCode local-services
 runtime pack and a bundled Node.js 24 LTS runtime.
EOF
printf '2.0\n' > "$WORK/deb/debian-binary"
tar --owner=0 --group=0 --numeric-owner -C "$CONTROL" -cJf "$WORK/deb/control.tar.xz" .
tar --owner=0 --group=0 --numeric-owner -C "$DEB_DATA" -cJf "$WORK/deb/data.tar.xz" .
OUT_DEB="$DIST_DIR/zcode-rune_${VERSION}_amd64.deb"
rm -f "$OUT_DEB"
( cd "$WORK/deb" && ar rcs "$OUT_DEB" debian-binary control.tar.xz data.tar.xz )

# ---------- .AppImage ----------
APP_DIR="$WORK/AppDir"
mkdir -p "$APP_DIR"
cp -a "$PAYLOAD/." "$APP_DIR/"
cat > "$APP_DIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
PATH="$HERE:$PATH"
export PATH
exec "$HERE/zcode-rune" "$@"
EOF
chmod 755 "$APP_DIR/AppRun"
cp -f "$ROOT/packaging/ai.zcode.rune.desktop" "$APP_DIR/ai.zcode.rune.desktop"
cp -f "$ICONS/icon-256.png" "$APP_DIR/ai.zcode.rune.png"
cp -f "$ICONS/icon-256.png" "$APP_DIR/.DirIcon"
cp -f "$ROOT/packaging/ai.zcode.rune.metainfo.xml" "$APP_DIR/ai.zcode.rune.metainfo.xml"
mkdir -p "$APP_DIR/usr/share"
cp -a "$WORK/share/." "$APP_DIR/usr/share/"

APPIMAGETOOL="${APPIMAGETOOL:-}"
if [[ -z "$APPIMAGETOOL" ]]; then
  for candidate in \
    /tmp/opencode/zcode-rune-release/tools/appimagetool-x86_64.AppImage \
    /tmp/opencode/zcode-rune-release/tools/appimagetool \
    "$(command -v appimagetool 2>/dev/null || true)"; do
    if [[ -n "$candidate" && -x "$candidate" ]]; then
      APPIMAGETOOL="$candidate"
      break
    fi
  done
fi
if [[ -z "$APPIMAGETOOL" || ! -x "$APPIMAGETOOL" ]]; then
  echo "package-linux: appimagetool not found; set APPIMAGETOOL=/path/to/appimagetool (tested: /tmp/opencode/zcode-rune-release/tools/appimagetool-x86_64.AppImage)" >&2
  exit 1
fi
OUT_APPIMAGE="$DIST_DIR/ZCode-Rune-${VERSION}-x86_64.AppImage"
if "$APPIMAGETOOL" --appimage-extract-and-run --version >/dev/null 2>&1; then
  ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run "$APP_DIR" "$OUT_APPIMAGE"
else
  ARCH=x86_64 "$APPIMAGETOOL" "$APP_DIR" "$OUT_APPIMAGE"
fi

echo "Linux packages written to $DIST_DIR:"
for artifact in "$OUT_TAR" "$OUT_DEB" "$OUT_APPIMAGE"; do
  printf '  %s  %s  %s bytes\n' "$(hash_file "$artifact")" "$artifact" "$(wc -c < "$artifact")"
done