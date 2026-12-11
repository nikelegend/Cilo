#!/usr/bin/env bash
set -euo pipefail

# Build Linux release packages (.rpm, .deb, .AppImage) for Cilo into dist/
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="$(awk -F'"' '/^version *=/{print $2; exit}' Cargo.toml)"
ARCH="$(uname -m)"
DEB_ARCH="amd64"
[[ "$ARCH" == "aarch64" ]] && DEB_ARCH="arm64"
DIST_DIR="$ROOT_DIR/dist"
mkdir -p "$DIST_DIR"

FORMATS="${*:-rpm deb appimage}"

echo "[cilo-pkg] Building release binary (v${VERSION}, ${ARCH})..."
cargo build --release --bin cilo
BIN="$ROOT_DIR/target/release/cilo"

build_deb() {
  echo "[cilo-pkg] Packaging .deb (${DEB_ARCH})..."
  if command -v cargo-deb >/dev/null 2>&1; then
    cargo deb --no-build --output "$DIST_DIR/cilo_${VERSION}_${DEB_ARCH}.deb"
  elif command -v dpkg-deb >/dev/null 2>&1; then
    local stage="$DIST_DIR/.stage-deb"
    rm -rf "$stage"
    mkdir -p "$stage/DEBIAN" \
      "$stage/usr/bin" \
      "$stage/usr/share/applications" \
      "$stage/usr/share/metainfo" \
      "$stage/usr/share/icons/hicolor/256x256/apps"
    install -Dm755 "$BIN" "$stage/usr/bin/cilo"
    install -Dm644 packaging/linux/cilo.desktop "$stage/usr/share/applications/cilo.desktop"
    install -Dm644 packaging/linux/io.cilo.Cilo.metainfo.xml "$stage/usr/share/metainfo/io.cilo.Cilo.metainfo.xml"
    install -Dm644 assets/cilo.png "$stage/usr/share/icons/hicolor/256x256/apps/cilo.png"
    cat > "$stage/DEBIAN/control" <<EOF
Package: cilo
Version: ${VERSION}
Section: net
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: Cilo Contributors
Depends: libvulkan1, libwayland-client0, libxkbcommon0
Recommends: ffmpeg
Description: Native GPU-accelerated Rust desktop client for Zalo (GPUI)
EOF
    dpkg-deb --build --root-owner-group "$stage" "$DIST_DIR/cilo_${VERSION}_${DEB_ARCH}.deb"
    rm -rf "$stage"
  else
    echo "[cilo-pkg] SKIP .deb: install cargo-deb or dpkg-deb"
  fi
}

build_rpm() {
  echo "[cilo-pkg] Packaging .rpm (${ARCH})..."
  if command -v cargo-generate-rpm >/dev/null 2>&1; then
    cargo generate-rpm --output "$DIST_DIR"
  elif command -v rpmbuild >/dev/null 2>&1; then
    local top="$DIST_DIR/.rpmbuild"
    rm -rf "$top"
    mkdir -p "$top"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
    cat > "$top/SPECS/cilo.spec" <<EOF
Name:           cilo
Version:        ${VERSION}
Release:        1%{?dist}
Summary:        Lightweight native Rust desktop client for Zalo
License:        GPL-3.0-only
Requires:       vulkan-loader, libxkbcommon
Recommends:     ffmpeg-free
%global debug_package %{nil}

%description
Cilo is a native GPU-accelerated Rust desktop client for Zalo built with GPUI.

%install
install -Dm755 "$BIN" %{buildroot}/usr/bin/cilo
install -Dm644 "$ROOT_DIR/packaging/linux/cilo.desktop" %{buildroot}/usr/share/applications/cilo.desktop
install -Dm644 "$ROOT_DIR/packaging/linux/io.cilo.Cilo.metainfo.xml" %{buildroot}/usr/share/metainfo/io.cilo.Cilo.metainfo.xml
install -Dm644 "$ROOT_DIR/assets/cilo.png" %{buildroot}/usr/share/icons/hicolor/256x256/apps/cilo.png

%files
/usr/bin/cilo
/usr/share/applications/cilo.desktop
/usr/share/metainfo/io.cilo.Cilo.metainfo.xml
/usr/share/icons/hicolor/256x256/apps/cilo.png
EOF
    rpmbuild --define "_topdir $top" -bb "$top/SPECS/cilo.spec"
    find "$top/RPMS" -name '*.rpm' -exec cp -f {} "$DIST_DIR/" \;
    rm -rf "$top"
  else
    echo "[cilo-pkg] SKIP .rpm: install cargo-generate-rpm or rpm-build"
  fi
}

build_appimage() {
  echo "[cilo-pkg] Packaging .AppImage (${ARCH})..."
  local appdir="$DIST_DIR/Cilo.AppDir"
  rm -rf "$appdir"
  mkdir -p "$appdir/usr/bin" \
    "$appdir/usr/share/applications" \
    "$appdir/usr/share/metainfo" \
    "$appdir/usr/share/icons/hicolor/256x256/apps"
  install -Dm755 "$BIN" "$appdir/usr/bin/cilo"
  install -Dm644 packaging/linux/cilo.desktop "$appdir/cilo.desktop"
  install -Dm644 packaging/linux/cilo.desktop "$appdir/usr/share/applications/cilo.desktop"
  install -Dm644 packaging/linux/io.cilo.Cilo.metainfo.xml "$appdir/usr/share/metainfo/io.cilo.Cilo.metainfo.xml"
  install -Dm644 assets/cilo.png "$appdir/cilo.png"
  install -Dm644 assets/cilo.png "$appdir/usr/share/icons/hicolor/256x256/apps/cilo.png"
  cat > "$appdir/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/cilo" "$@"
EOF
  chmod +x "$appdir/AppRun"

  if command -v appimagetool >/dev/null 2>&1; then
    ARCH="$ARCH" appimagetool "$appdir" "$DIST_DIR/Cilo-${VERSION}-${ARCH}.AppImage"
    rm -rf "$appdir"
  else
    echo "[cilo-pkg] AppDir staged at $appdir (install appimagetool to finalize .AppImage)"
  fi
}

for fmt in $FORMATS; do
  case "$fmt" in
    deb) build_deb ;;
    rpm) build_rpm ;;
    appimage) build_appimage ;;
    *) echo "[cilo-pkg] Unknown format: $fmt" >&2; exit 1 ;;
  esac
done

echo "[cilo-pkg] Output artifacts in $DIST_DIR:"
ls -lh "$DIST_DIR"
