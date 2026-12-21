#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
VERSION="${1:-$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version = "\([^"]*\)"/\1/p;}' "$ROOT/Cargo.toml" | head -1)}"
if [ -z "$VERSION" ]; then
  echo "error: could not determine version" >&2
  exit 1
fi

STD_DIR="$ROOT/dist/Dori-standard.AppDir"
PORT_DIR="$ROOT/dist/Dori-portable.AppDir"
STD_IMG="$ROOT/dist/Dori-${VERSION}-x86_64.AppImage"
PORT_IMG="$ROOT/dist/Dori-${VERSION}-portable-x86_64.AppImage"

populate_appdir() {
  local app_dir="$1"
  rm -rf "$app_dir"
  mkdir -p "$app_dir/usr/bin"
  mkdir -p "$app_dir/usr/share/applications"
  mkdir -p "$app_dir/usr/share/icons/hicolor/512x512/apps"
  mkdir -p "$app_dir/usr/share/mime/packages"

  cp "$ROOT/target/release/douri" "$app_dir/usr/bin/douri"
  chmod +x "$app_dir/usr/bin/douri"

  cp "$ROOT/dist/linux/io.github.triadwoozie.douri.desktop" "$app_dir/usr/share/applications/io.github.triadwoozie.douri.desktop"
  cp "$ROOT/dist/linux/io.github.triadwoozie.douri.png" "$app_dir/usr/share/icons/hicolor/512x512/apps/io.github.triadwoozie.douri.png"
  cp "$ROOT/dist/linux/douri-mime.xml" "$app_dir/usr/share/mime/packages/douri.xml"

  cp "$ROOT/dist/linux/io.github.triadwoozie.douri.desktop" "$app_dir/io.github.triadwoozie.douri.desktop"
  cp "$ROOT/dist/linux/io.github.triadwoozie.douri.png" "$app_dir/io.github.triadwoozie.douri.png"
  ln -sf io.github.triadwoozie.douri.png "$app_dir/.DirIcon"
}

echo "==> Building Dori Standard AppImage v${VERSION}..."
rm -f "$STD_IMG" "$PORT_IMG"
populate_appdir "$STD_DIR"
cat <<'RUN' > "$STD_DIR/AppRun"
#!/bin/sh
SELF=$(readlink -f "$0")
HERE=${SELF%/*}
export PATH="${HERE}/usr/bin:${PATH}"
export XDG_DATA_DIRS="${HERE}/usr/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
exec "${HERE}/usr/bin/douri" "$@"
RUN
chmod +x "$STD_DIR/AppRun"
ARCH=x86_64 VERSION="$VERSION" APPIMAGE_EXTRACT_AND_RUN=1 appimagetool "$STD_DIR" "$STD_IMG"
chmod +x "$STD_IMG"

echo "==> Building Dori Portable AppImage v${VERSION}..."
populate_appdir "$PORT_DIR"
touch "$PORT_DIR/.portable"
cat <<'RUN' > "$PORT_DIR/AppRun"
#!/bin/sh
SELF=$(readlink -f "$0")
HERE=${SELF%/*}
export DOURI_PORTABLE=1
export PATH="${HERE}/usr/bin:${PATH}"
export XDG_DATA_DIRS="${HERE}/usr/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
exec "${HERE}/usr/bin/douri" "$@"
RUN
chmod +x "$PORT_DIR/AppRun"
ARCH=x86_64 VERSION="$VERSION" APPIMAGE_EXTRACT_AND_RUN=1 appimagetool "$PORT_DIR" "$PORT_IMG"
chmod +x "$PORT_IMG"

echo "==> Created:"
ls -lh "$STD_IMG" "$PORT_IMG"
