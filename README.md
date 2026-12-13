# VNKey

**VNKey** is a modular, low-latency Vietnamese and multilingual input method for Linux written in Rust (`edition = "2024"`) with a C++20 Fcitx5 addon adapter. It targets Ubuntu GNOME and KDE Plasma across both Wayland and X11.

## Features (v1.1)

- **Zero-I/O Hot Path**: Keystroke processing runs purely in memory inside `vnkey-core` and `vnkey-ffi` with lock-free/pinned composition snapshots and no disk or D-Bus calls on key events.
- **Vietnamese Input Methods**: Telex, VNI, VIQR, and Custom typing rules.
- **Tone Placement Styles**: Switchable between **New** (`hoà`, `khoẻ`, `thuỷ`) and **Old/Traditional** (`hòa`, `khỏe`, `thủy`), with live repositioning during composition.
- **Smart English Auto-Restore**: Automatically restores English words to raw ASCII on word boundaries (`Space`, `Enter`, `Tab`) when Telex/VNI transforms a non-Vietnamese syllable, while preserving valid Vietnamese words.
- **Unicode & Clipboard Tools**: Live `NFC` / `NFD` output normalization, grapheme-aware backspace, and one-click `NFC ↔ NFD` clipboard conversion in `vnkey-desktop`.
- **Macros & App Profiles**: Word-boundary macro expansion (`trigger -> expansion`) and per-application language profiles (`app_id -> EN/VN`).
- **System Tray & Settings UI**: `vnkey-status` (StatusNotifierItem / AppIndicator with dynamic language icons and visibility toggles) and `vnkey-desktop` (GTK4 / libadwaita settings & editable shortcuts).

## Architecture

| Component | Role |
|---|---|
| `crates/vnkey-core` | Pure-Rust input engine (`Telex`, `VNI`, `VIQR`, `Custom`, `English`), tone placement, English auto-restore, macros, NFC/NFD |
| `crates/vnkey-config` | `config.toml` schema, migration, validation, and atomic persistence |
| `crates/vnkey-shortcuts` | Shortcut parsing, canonicalization, and conflict detection |
| `crates/vnkey-language-manager` | Per-context language/method state machine and app profile resolution |
| `crates/vnkey-dbus` | Pure-Rust D-Bus session client/server (`org.vnkey.Daemon1` and SNI tray protocol) |
| `crates/vnkey-daemon` | Background configuration & runtime state daemon |
| `crates/vnkey-ffi` | Stable C ABI (`include/vnkey_ffi.h`) and atomic D-Bus snapshot sync for Fcitx5 |
| `crates/vnkey-status` | System tray indicator (`vnkey-status`) |
| `crates/vnkey-desktop` | GTK4 / libadwaita settings app (`vnkey-desktop`) |
| `fcitx5-vnkey/` | C++20 Fcitx5 addon bridging Fcitx5 events to `libvnkey_ffi` |

## Building & Installing `.deb` Packages on Ubuntu

Prerequisites (Ubuntu 22.04 / 24.04+):

```bash
sudo apt update
sudo apt install -y build-essential cmake pkg-config libfcitx5core-dev libfcitx5utils-dev \
  libgtk-4-dev libadwaita-1-dev debhelper devscripts
```

Build and install all 4 packages (`vnkey-daemon`, `vnkey-desktop`, `vnkey-status`, `fcitx5-vnkey`):

```bash
chmod +x packaging/build-debs.sh
./packaging/build-debs.sh
sudo dpkg -i target/debian/*.deb
sudo gtk-update-icon-cache -f -t /usr/share/icons/hicolor
```

### GNOME Wayland Setup

1. Ensure Fcitx5 is selected as your input method (`im-config -n fcitx5` or in **Settings -> Keyboard -> Input Sources**, add **VNKey** via Fcitx5).
2. For tray icon support on GNOME, enable the **Ubuntu AppIndicators** extension (`gnome-extensions enable ubuntu-appindicators@ubuntu.com`).
3. Enable and start the user services:

```bash
systemctl --user daemon-reload
systemctl --user enable --now vnkey-daemon.service vnkey-status.service
```

## Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Run the C++20 Fcitx5 adapter ASan/UBSan tests:

```bash
cargo build -p vnkey-ffi
g++ -std=c++20 -fsanitize=address,undefined -Ifcitx5-vnkey/src -Icrates/vnkey-ffi/include \
  fcitx5-vnkey/tests/cpp_adapter_tests.cpp fcitx5-vnkey/src/vnkey_input_context.cpp \
  target/debug/libvnkey_ffi.a -lpthread -ldl -lm -o /tmp/cpp_adapter_tests
/tmp/cpp_adapter_tests
```
