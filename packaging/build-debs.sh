#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="${VNKEY_PKG_VERSION:-0.1.0-1}"
ARCH="$(dpkg --print-architecture)"
OUT_DIR="$ROOT_DIR/target/debian"
STAGE_DIR="$OUT_DIR/staging"
if [[ -z "${VNKEY_GTK4_UI:-}" ]]; then
    if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists gtk4 libadwaita-1; then
        GTK4_UI=1
    else
        GTK4_UI=0
    fi
else
    GTK4_UI="$VNKEY_GTK4_UI"
fi

rm -rf "$STAGE_DIR"
mkdir -p "$OUT_DIR"

echo "==> Building release binaries (offline)..."
cargo build --release --offline --bin vnkey-daemon --bin vnkey-status
if [[ "$GTK4_UI" == "1" ]]; then
    if grep -q '^# gtk4-ui = ' crates/vnkey-desktop/Cargo.toml; then
        sed -i 's/^# gtk4-ui = \["dep:gtk4", "dep:libadwaita"\]/gtk4-ui = ["dep:gtk4", "dep:libadwaita"]/; s/^gtk4-ui = \[\]/# gtk4-ui = []/; s/^# gtk4 = /gtk4 = /; s/^# libadwaita = /libadwaita = /' crates/vnkey-desktop/Cargo.toml
    fi
    if grep -q 'name = "gtk4"' Cargo.lock; then
        cargo build --release --offline -p vnkey-desktop --features gtk4-ui
    else
        cargo build --release -p vnkey-desktop --features gtk4-ui
    fi
else
    cargo build --release --offline -p vnkey-desktop
fi

build_deb() {
    local pkg="$1"
    local root="$STAGE_DIR/$pkg"
    mkdir -p "$root/DEBIAN"
    install -Dm644 "$ROOT_DIR/debian/copyright" "$root/usr/share/doc/$pkg/copyright"
    install -Dm644 "$ROOT_DIR/debian/changelog" "$root/usr/share/doc/$pkg/changelog.Debian"
    gzip -9 -n -f "$root/usr/share/doc/$pkg/changelog.Debian"
    local installed_size
    installed_size="$(du -sk "$root" | cut -f1)"
    sed -i "s/^Installed-Size:.*/Installed-Size: $installed_size/" "$root/DEBIAN/control" || true
    dpkg-deb --root-owner-group --build "$root" "$OUT_DIR/${pkg}_${VERSION}_${ARCH}.deb"
}

# 1. vnkey-daemon
DAEMON_ROOT="$STAGE_DIR/vnkey-daemon"
install -Dm755 target/release/vnkey-daemon "$DAEMON_ROOT/usr/bin/vnkey-daemon"
install -Dm644 systemd/vnkey-daemon.service "$DAEMON_ROOT/usr/lib/systemd/user/vnkey-daemon.service"
install -Dm644 dbus/org.vnkey.Daemon1.service "$DAEMON_ROOT/usr/share/dbus-1/services/org.vnkey.Daemon1.service"
install -Dm644 config/default.toml "$DAEMON_ROOT/usr/share/doc/vnkey-daemon/examples/default.toml"
mkdir -p "$DAEMON_ROOT/DEBIAN"
cat > "$DAEMON_ROOT/DEBIAN/control" <<EOF
Package: vnkey-daemon
Version: $VERSION
Architecture: $ARCH
Maintainer: VNKey Contributors <maintainers@vnkey.org>
Section: utils
Priority: optional
Installed-Size: 0
Depends: libc6 (>= 2.34), dbus-user-session | dbus-x11
Recommends: fcitx5-vnkey, vnkey-status
Description: VNKey multilingual input method runtime daemon
 Authoritative D-Bus runtime state and configuration persistence daemon
 (org.vnkey.Daemon1) for VNKey, running as a systemd user service.
EOF
build_deb "vnkey-daemon"

# 2. vnkey-status
STATUS_ROOT="$STAGE_DIR/vnkey-status"
install -Dm755 target/release/vnkey-status "$STATUS_ROOT/usr/bin/vnkey-status"
install -Dm644 systemd/vnkey-status.service "$STATUS_ROOT/usr/lib/systemd/user/vnkey-status.service"
for icon in vn en jp kr cn disabled symbolic; do
    install -Dm644 "packaging/icons/vnkey-${icon}.svg" \
        "$STATUS_ROOT/usr/share/icons/hicolor/scalable/apps/vnkey-${icon}.svg"
done
mkdir -p "$STATUS_ROOT/DEBIAN"
cat > "$STATUS_ROOT/DEBIAN/control" <<EOF
Package: vnkey-status
Version: $VERSION
Architecture: $ARCH
Maintainer: VNKey Contributors <maintainers@vnkey.org>
Section: utils
Priority: optional
Installed-Size: 0
Depends: libc6 (>= 2.34), vnkey-daemon (= $VERSION)
Description: VNKey system tray indicator (StatusNotifierItem)
 Lightweight D-Bus StatusNotifierItem and DBusMenu tray indicator for VNKey.
EOF
build_deb "vnkey-status"

# 3. vnkey-desktop
DESKTOP_ROOT="$STAGE_DIR/vnkey-desktop"
install -Dm755 target/release/vnkey-desktop "$DESKTOP_ROOT/usr/bin/vnkey-desktop"
install -Dm644 debian/org.vnkey.Desktop.desktop "$DESKTOP_ROOT/usr/share/applications/org.vnkey.Desktop.desktop"
install -Dm644 packaging/icons/vnkey.png "$DESKTOP_ROOT/usr/share/icons/hicolor/256x256/apps/vnkey.png"
install -Dm644 packaging/icons/vnkey.png "$DESKTOP_ROOT/usr/share/pixmaps/vnkey.png"
mkdir -p "$DESKTOP_ROOT/DEBIAN"
if [[ "$GTK4_UI" == "1" ]]; then
    cat > "$DESKTOP_ROOT/DEBIAN/control" <<EOF
Package: vnkey-desktop
Version: $VERSION
Architecture: $ARCH
Maintainer: VNKey Contributors <maintainers@vnkey.org>
Section: utils
Priority: optional
Installed-Size: 0
Depends: libc6 (>= 2.34), vnkey-daemon (= $VERSION), libgtk-4-1, libadwaita-1-0
Description: VNKey desktop settings application (org.vnkey.Desktop)
 GTK4 + Libadwaita settings application and controller for VNKey.
EOF
else
    cat > "$DESKTOP_ROOT/DEBIAN/control" <<EOF
Package: vnkey-desktop
Version: $VERSION
Architecture: $ARCH
Maintainer: VNKey Contributors <maintainers@vnkey.org>
Section: utils
Priority: optional
Installed-Size: 0
Depends: libc6 (>= 2.34), vnkey-daemon (= $VERSION)
Suggests: libgtk-4-1, libadwaita-1-0
Description: VNKey desktop settings application (org.vnkey.Desktop)
 Settings controller and CLI entry point for VNKey (built with VNKEY_GTK4_UI=0).
EOF
fi
build_deb "vnkey-desktop"

# 4. fcitx5-vnkey (only when Fcitx5Core dev headers & CMake are available)
if command -v cmake >/dev/null 2>&1 && [[ -d /usr/include/Fcitx5/Core || -d /usr/local/include/Fcitx5/Core ]]; then
    echo "==> Building fcitx5-vnkey..."
    cargo build --release --offline -p vnkey-ffi
    FCITX_BUILD="$STAGE_DIR/build-fcitx5"
    cmake -S fcitx5-vnkey -B "$FCITX_BUILD" -DCMAKE_INSTALL_PREFIX=/usr
    cmake --build "$FCITX_BUILD" -j"$(nproc)"
    FCITX_ROOT="$STAGE_DIR/fcitx5-vnkey"
    DESTDIR="$FCITX_ROOT" cmake --install "$FCITX_BUILD"
    mkdir -p "$FCITX_ROOT/DEBIAN"
    cat > "$FCITX_ROOT/DEBIAN/control" <<EOF
Package: fcitx5-vnkey
Version: $VERSION
Architecture: $ARCH
Maintainer: VNKey Contributors <maintainers@vnkey.org>
Section: utils
Priority: optional
Installed-Size: 0
Depends: libc6 (>= 2.34), fcitx5 (>= 5.0)
Recommends: vnkey-daemon (= $VERSION)
Description: Fcitx5 input method engine plugin for VNKey
 Thin C++20 Fcitx5 adapter linked against the Rust vnkey-ffi engine.
EOF
    build_deb "fcitx5-vnkey"
else
    echo "==> Skipping fcitx5-vnkey .deb (cmake or libfcitx5core-dev not installed on this host)."
fi

echo "==> Built .deb packages in $OUT_DIR:"
ls -lh "$OUT_DIR"/*.deb
