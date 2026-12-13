# Fcitx5 Plugin Build & Packaging Audit

## 1. Required System Packages (Debian 12 / Ubuntu 22.04 / Ubuntu 24.04)

| Purpose | Debian / Ubuntu Package |
| :--- | :--- |
| Fcitx5 core headers & CMake config | `libfcitx5core-dev` (>= 5.0) |
| Fcitx5 runtime & configuration tool | `fcitx5`, `fcitx5-configtool` |
| Wayland / X11 Fcitx5 frontends | `fcitx5-frontend-gtk3`, `fcitx5-frontend-gtk4`, `fcitx5-frontend-qt5`, `fcitx5-frontend-qt6` |
| C++20 compiler & build tools | `g++` (>= 11) or `clang++` (>= 14), `cmake` (>= 3.20), `pkg-config`, `ninja-build` |
| Debian packaging (optional full build) | `debhelper`, `dpkg-dev`, `lintian` |

- **Minimum supported Fcitx5 version**: `5.0.0` (`find_package(Fcitx5Core 5.0 REQUIRED)`).
- **Supported CPU architectures**: `amd64` (`x86_64-unknown-linux-gnu`), `arm64` (`aarch64-unknown-linux-gnu`).

## 2. Installation Paths & Metadata Files

- Shared plugin module: `${CMAKE_INSTALL_LIBDIR}/fcitx5/fcitx5-vnkey.so` (e.g. `/usr/lib/x86_64-linux-gnu/fcitx5/fcitx5-vnkey.so` on Debian/Ubuntu multiarch).
- Addon descriptor: `/usr/share/fcitx5/addon/vnkey.conf` (generated from `fcitx5-vnkey/data/vnkey-addon.conf.in`).
- Input method registration: `/usr/share/fcitx5/inputmethod/vnkey.conf` (generated from `fcitx5-vnkey/data/vnkey.conf.in`).
- AppStream metainfo: `/usr/share/metainfo/org.fcitx.Fcitx5.Addon.Vnkey.metainfo.xml`.
- Runtime shared-library dependencies: `libFcitx5Core.so`, `libc.so.6`, `libstdc++.so.6`, `libpthread.so.0`, `libdl.so.2`, `libm.so.6` (Rust `libvnkey_ffi.a` is statically linked into `fcitx5-vnkey.so`).

## 3. Reproducible Build Commands (Target Host)

```bash
# 1. Build Rust FFI static library in release mode
cargo build --release --offline -p vnkey-ffi

# 2. Configure and build the Fcitx5 C++20 plugin
cmake -S fcitx5-vnkey -B build-fcitx5 -DCMAKE_INSTALL_PREFIX=/usr
cmake --build build-fcitx5 -j"$(nproc)"

# 3. Stage or install
DESTDIR=/tmp/fcitx5-stage cmake --install build-fcitx5
```
