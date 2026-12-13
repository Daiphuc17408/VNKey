Name:           vnkey
Version:        0.1.0
Release:        1%{?dist}
Summary:        Modular Vietnamese and multilingual input method for Linux (Rust + Fcitx5)

License:        MIT OR Apache-2.0
URL:            https://github.com/vnkey/vnkey
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  cmake
BuildRequires:  gcc-c++
BuildRequires:  fcitx5-devel
BuildRequires:  gtk4-devel
BuildRequires:  libadwaita-devel
BuildRequires:  pkgconfig

Requires:       fcitx5 >= 5.0
Requires:       gtk4
Requires:       libadwaita

%description
VNKey is a low-latency Vietnamese input method framework written in Rust with a
C++20 Fcitx5 adapter, systemd user daemon, StatusNotifierItem tray indicator,
and GTK4/Libadwaita settings application.

%prep
%autosetup

%build
cargo build --release --bin vnkey-daemon --bin vnkey-status
cargo build --release -p vnkey-desktop --features gtk4-ui
cargo build --release -p vnkey-ffi
cmake -S fcitx5-vnkey -B build-fcitx5 -DCMAKE_INSTALL_PREFIX=%{_prefix}
cmake --build build-fcitx5 %{?_smp_mflags}

%install
install -Dm755 target/release/vnkey-daemon %{buildroot}%{_bindir}/vnkey-daemon
install -Dm755 target/release/vnkey-status %{buildroot}%{_bindir}/vnkey-status
install -Dm755 target/release/vnkey-desktop %{buildroot}%{_bindir}/vnkey-desktop
install -Dm644 systemd/vnkey-daemon.service %{buildroot}%{_userunitdir}/vnkey-daemon.service
install -Dm644 systemd/vnkey-status.service %{buildroot}%{_userunitdir}/vnkey-status.service
install -Dm644 dbus/org.vnkey.Daemon1.service %{buildroot}%{_datadir}/dbus-1/services/org.vnkey.Daemon1.service
install -Dm644 debian/org.vnkey.Desktop.desktop %{buildroot}%{_datadir}/applications/org.vnkey.Desktop.desktop
install -Dm644 packaging/icons/vnkey.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/vnkey.png
for icon in vn en jp kr cn disabled symbolic; do
    install -Dm644 packaging/icons/vnkey-${icon}.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/vnkey-${icon}.svg
done
DESTDIR=%{buildroot} cmake --install build-fcitx5

%files
%license LICENSE
%doc README.md
%{_bindir}/vnkey-daemon
%{_bindir}/vnkey-status
%{_bindir}/vnkey-desktop
%{_userunitdir}/vnkey-daemon.service
%{_userunitdir}/vnkey-status.service
%{_datadir}/dbus-1/services/org.vnkey.Daemon1.service
%{_datadir}/applications/org.vnkey.Desktop.desktop
%{_datadir}/icons/hicolor/256x256/apps/vnkey.png
%{_datadir}/icons/hicolor/scalable/apps/vnkey-*.svg
%{_libdir}/fcitx5/fcitx5-vnkey.so
%{_datadir}/fcitx5/addon/vnkey.conf
%{_datadir}/fcitx5/inputmethod/vnkey.conf
%{_datadir}/metainfo/org.fcitx.Fcitx5.Addon.Vnkey.metainfo.xml
