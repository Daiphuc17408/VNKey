# VNKey v1.0 Deployment, systemd & Desktop Activation Guide

## 1. systemd User Service (`vnkey-daemon`)

`vnkey-daemon` runs strictly as the logged-in user (never as `root`) and owns the session D-Bus name `org.vnkey.Daemon1`. The Fcitx5 plugin never spawns another daemon instance.

- Unit file: `/usr/lib/systemd/user/vnkey-daemon.service`
- D-Bus activation: `/usr/share/dbus-1/services/org.vnkey.Daemon1.service`
- User configuration: `$XDG_CONFIG_HOME/vnkey/config.toml` (defaults to `~/.config/vnkey/config.toml`)

```bash
# Enable and start for the current user session
systemctl --user daemon-reload
systemctl --user enable --now vnkey-daemon.service

# Optional system tray indicator
systemctl --user enable --now vnkey-status.service

# Control & inspection
systemctl --user status vnkey-daemon.service
systemctl --user restart vnkey-daemon.service
systemctl --user stop vnkey-daemon.service
systemctl --user disable vnkey-daemon.service

# Inspect logs
journalctl --user -u vnkey-daemon.service -f
```

## 2. Desktop Activation by Environment

### Ubuntu GNOME (Wayland)
1. Install `fcitx5`, `fcitx5-configtool`, `fcitx5-frontend-gtk3`, `fcitx5-frontend-gtk4`, and `fcitx5-vnkey`.
2. GNOME Wayland uses `gnome-shell` / `xdg-desktop-portal` and **must not** rely on X11 `XIM` (`XMODIFIERS` alone) or `im-config` X11-only hooks.
3. Open **GNOME Settings → Keyboard** or run `im-config -n fcitx5` (on Ubuntu) and ensure GNOME Wayland input-method integration is active (`GTK_IM_MODULE` unset on pure Wayland when using GNOME text-input-v3, or `fcitx5` configured via `gnome-settings` / `fcitx5 -d --replace`).
4. Log out and log back in, then launch `fcitx5-configtool` and add **VNKey**.

### Ubuntu GNOME (X11)
1. Run `im-config -n fcitx5` or set in `~/.pam_environment` / `~/.xprofile`:
   ```sh
   export GTK_IM_MODULE=fcitx
   export QT_IM_MODULE=fcitx
   export XMODIFIERS=@im=fcitx
   ```
2. Log out and log back in.
3. Run `fcitx5-configtool` and add **VNKey** to your Current Input Method list.

### KDE Plasma (Wayland)
1. Open **System Settings → Keyboard → Virtual Keyboard** and select **Fcitx 5** (Plasma Wayland launches Fcitx5 directly via KWin's `input-method-v1`/`text-input-v3` protocol; do **not** set `GTK_IM_MODULE=fcitx` globally unless needed by legacy XWayland apps).
2. Log out and log back in (or restart the Plasma session).
3. Open **System Settings → Regional Settings / Input Method** (or `fcitx5-configtool`) and add **VNKey**.

### KDE Plasma (X11)
1. Run `im-config -n fcitx5` (Ubuntu/Debian) or export `GTK_IM_MODULE=fcitx`, `QT_IM_MODULE=fcitx`, `XMODIFIERS=@im=fcitx` in `~/.config/plasma-workspace/env/fcitx5.sh`.
2. Start Fcitx5 autostart (`fcitx5-autostart.desktop`) and log out / log back in.
3. Add **VNKey** in `fcitx5-configtool`.

## 3. Switching, Recovery & Uninstallation

- **Switch input methods**: Press your configured Fcitx5 trigger key (default `Ctrl+Space` or `Super+Space`).
- **Recover previous input method**: Open `fcitx5-configtool`, remove **VNKey** from Current Input Method, or run `im-config -n ibus` (Ubuntu GNOME default) and log out/in.
- **Safe uninstallation (preserves user configuration)**:
  ```bash
  systemctl --user disable --now vnkey-status.service vnkey-daemon.service
  sudo apt remove vnkey-desktop vnkey-status vnkey-daemon fcitx5-vnkey
  ```
  User configuration in `~/.config/vnkey/config.toml` is never modified or deleted by package upgrades or removal.
