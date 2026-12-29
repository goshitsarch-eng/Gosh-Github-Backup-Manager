Name:           gosh-github-backup-manager
Version:        3.0.0
Release:        1%{?dist}
Summary:        Local backups of your GitHub repositories

License:        AGPL-3.0-only
URL:            https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  perl
BuildRequires:  python3
BuildRequires:  clang
BuildRequires:  cmake
BuildRequires:  pkgconf
BuildRequires:  fontconfig-devel
BuildRequires:  wayland-devel
BuildRequires:  libxkbcommon-devel
BuildRequires:  libxkbcommon-x11-devel
BuildRequires:  libxcb-devel
BuildRequires:  vulkan-loader-devel
BuildRequires:  mesa-libEGL-devel
BuildRequires:  libX11-devel
BuildRequires:  openssl-devel
BuildRequires:  libzstd-devel

Requires:       git >= 2.31
Requires:       libwayland-client
Requires:       fontconfig
Requires:       libxkbcommon
Requires:       libxcb
Requires:       vulkan-loader
Requires:       xdg-desktop-portal

%description
Gosh GitHub Backup Manager is a native desktop application that helps you backup your GitHub repositories to your local machine.
It provides an intuitive interface for managing your repository backups with
support for multiple backup modes including clone and mirror.

Features:
- GitHub authentication via Personal Access Token or device code
- Browse, search, filter and sort your repositories
- Working copies or mirrors, several at the same time
- Optional ZIP archive creation with configurable compression
- Verification of every copy, and restoring to another folder
- Backups on a schedule while the application is open
- Light, dark and high-contrast themes

%prep
%autosetup

%build
./scripts/export.sh

%install
rm -rf %{buildroot}

# Install binary
install -Dm755 target/release/%{name} %{buildroot}%{_bindir}/%{name}

# Install desktop file
install -Dm644 packaging/com.goshitsarch-eng.gosh-github-backup-manager.desktop \
    %{buildroot}%{_datadir}/applications/com.goshitsarch-eng.gosh-github-backup-manager.desktop

# Install metainfo
install -Dm644 packaging/com.goshitsarch-eng.gosh-github-backup-manager.metainfo.xml \
    %{buildroot}%{_metainfodir}/com.goshitsarch-eng.gosh-github-backup-manager.metainfo.xml

# The licenses of everything in the program
python3 scripts/licenses.py licenses-all

# Install icons
install -Dm644 assets/32x32.png \
    %{buildroot}%{_datadir}/icons/hicolor/32x32/apps/com.goshitsarch-eng.gosh-github-backup-manager.png
install -Dm644 assets/128x128.png \
    %{buildroot}%{_datadir}/icons/hicolor/128x128/apps/com.goshitsarch-eng.gosh-github-backup-manager.png
install -Dm644 assets/128x128@2x.png \
    %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/com.goshitsarch-eng.gosh-github-backup-manager.png

%files
%license LICENSE
%license licenses-all/*
%doc README.md
%{_bindir}/%{name}
%{_datadir}/applications/com.goshitsarch-eng.gosh-github-backup-manager.desktop
%{_metainfodir}/com.goshitsarch-eng.gosh-github-backup-manager.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/com.goshitsarch-eng.gosh-github-backup-manager.png

%post
/usr/bin/update-desktop-database &> /dev/null || :
/usr/bin/gtk-update-icon-cache %{_datadir}/icons/hicolor &> /dev/null || :

%postun
/usr/bin/update-desktop-database &> /dev/null || :
/usr/bin/gtk-update-icon-cache %{_datadir}/icons/hicolor &> /dev/null || :

%changelog
* Tue Dec 29 2026 Gosh-Its-Arch <goshitsarch-eng@users.noreply.github.com> - 3.0.0-1
- New interface on GoshUI-GPUI, same profile format
- The ZIP archive has only the repositories of the backup, also files over 4 GiB

* Sat Dec 27 2026 Gosh-Its-Arch <goshitsarch-eng@users.noreply.github.com> - 2.1.0-1
- Migrated from Godot/GDScript to Rust with GPUI (Zed) native UI
- Same profile format, features and workflows; see docs/migration/

* Mon Mar 16 2026 Gosh-Its-Arch <goshitsarch-eng@users.noreply.github.com> - 2.0.0-1
- Migrated from Tauri/React to native Rust with iced GUI framework
- Removed all JavaScript/Node.js dependencies
- Pure Rust application with no web runtime overhead

* Sun Dec 29 2024 Gosh-Its-Arch <goshitsarch-eng@users.noreply.github.com> - 1.0.0-1
- Initial release
