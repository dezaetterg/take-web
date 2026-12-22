#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
VERSION="$(grep -m1 '^version = ' "${ROOT_DIR}/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
if [ -z "${VERSION}" ]; then
    echo "Error: could not read version from ${ROOT_DIR}/Cargo.toml." >&2
    exit 1
fi

BIN_SRC="${ROOT_DIR}/target/release/takeweb"
EXT_SRC="${ROOT_DIR}/target/release/libtakeweb_web_extension.so"

if [ ! -f "${BIN_SRC}" ] || [ ! -f "${EXT_SRC}" ]; then
    echo "Error: missing release artifacts (${BIN_SRC} or ${EXT_SRC})." >&2
    echo "Run 'cargo build --release --workspace' first." >&2
    exit 1
fi

echo "=== Packaging TakeWeb v${VERSION} for Linux distributions ==="
rm -rf "${DIST_DIR}"
mkdir -p "${DIST_DIR}"

# ---------------------------------------------------------------------------
# 1. Debian / Ubuntu package (.deb)
# ---------------------------------------------------------------------------
if command -v dpkg-deb >/dev/null 2>&1; then
    echo "-> Building Debian package (.deb)..."
    DEB_DIR=$(mktemp -d /tmp/takeweb-deb-XXXXXX)
    mkdir -p "${DEB_DIR}/DEBIAN"
    mkdir -p "${DEB_DIR}/usr/bin"
    mkdir -p "${DEB_DIR}/usr/lib/takeweb/extensions"
    mkdir -p "${DEB_DIR}/usr/share/applications"
    mkdir -p "${DEB_DIR}/usr/share/pixmaps"
    mkdir -p "${DEB_DIR}/usr/share/icons/hicolor/scalable/apps"

    cat <<EOF > "${DEB_DIR}/DEBIAN/control"
Package: takeweb
Version: ${VERSION}
Section: web
Priority: optional
Architecture: amd64
Depends: libgtk-4-1 (>= 4.12.0), libadwaita-1-0 (>= 1.5.0), libwebkitgtk-6.0-4 (>= 2.52.0), libsoup-3.0-0, libsqlite3-0, bubblewrap
Maintainer: TakeWeb <dezaetterg@users.noreply.github.com>
Description: TakeWeb - Privacy-first, zero-cloud lightweight web browser
 TakeWeb is a modern Linux browser built with Rust, GTK4, Libadwaita, and WebKitGTK.
 Features local offline translations via Bergamot WASM, built-in tracker shield,
 customizable search & start page, and tab management.
EOF

    install -m 755 "${BIN_SRC}" "${DEB_DIR}/usr/bin/takeweb"
    install -m 755 "${EXT_SRC}" "${DEB_DIR}/usr/lib/takeweb/extensions/libtakeweb_web_extension.so"
    install -m 644 "${ROOT_DIR}/takeweb.desktop" "${DEB_DIR}/usr/share/applications/io.github.dezaetterg.TakeWeb.desktop"

    for size in 16 22 24 32 48 64 96 128 256 512; do
        icon_src="${ROOT_DIR}/resources/icons/takeweb_${size}.png"
        if [ -f "${icon_src}" ]; then
            icon_dest="${DEB_DIR}/usr/share/icons/hicolor/${size}x${size}/apps"
            mkdir -p "${icon_dest}"
            install -m 644 "${icon_src}" "${icon_dest}/takeweb.png"
        fi
    done
    install -m 644 "${ROOT_DIR}/resources/icons/takeweb.svg" "${DEB_DIR}/usr/share/icons/hicolor/scalable/apps/takeweb.svg"
    install -m 644 "${ROOT_DIR}/resources/icons/takeweb_128.png" "${DEB_DIR}/usr/share/pixmaps/takeweb.png"

    dpkg-deb --build --root-owner-group "${DEB_DIR}" "${DIST_DIR}/takeweb_${VERSION}_amd64.deb"
    rm -rf "${DEB_DIR}"
    echo "   Created: dist/takeweb_${VERSION}_amd64.deb"
else
    echo "   Warning: dpkg-deb not found, skipping .deb package."
fi

# ---------------------------------------------------------------------------
# 2. Universal Portable tar.gz Bundle
# ---------------------------------------------------------------------------
echo "-> Building Portable tar.gz bundle..."
PORTABLE_DIR=$(mktemp -d /tmp/takeweb-portable-XXXXXX)
PKG_NAME="takeweb-${VERSION}-linux-x86_64"
TARGET_DIR="${PORTABLE_DIR}/${PKG_NAME}"
mkdir -p "${TARGET_DIR}/bin/extensions"
mkdir -p "${TARGET_DIR}/share/applications"
mkdir -p "${TARGET_DIR}/share/icons/hicolor/scalable/apps"

install -m 755 "${BIN_SRC}" "${TARGET_DIR}/bin/takeweb"
install -m 755 "${EXT_SRC}" "${TARGET_DIR}/bin/extensions/libtakeweb_web_extension.so"
install -m 644 "${ROOT_DIR}/takeweb.desktop" "${TARGET_DIR}/share/applications/takeweb.desktop"
install -m 755 "${ROOT_DIR}/uninstall.sh" "${TARGET_DIR}/uninstall.sh"

for size in 16 22 24 32 48 64 96 128 256 512; do
    icon_src="${ROOT_DIR}/resources/icons/takeweb_${size}.png"
    if [ -f "${icon_src}" ]; then
        dest="${TARGET_DIR}/share/icons/hicolor/${size}x${size}/apps"
        mkdir -p "${dest}"
        install -m 644 "${icon_src}" "${dest}/takeweb.png"
    fi
done
install -m 644 "${ROOT_DIR}/resources/icons/takeweb.svg" "${TARGET_DIR}/share/icons/hicolor/scalable/apps/takeweb.svg"

cat <<'EOF' > "${TARGET_DIR}/install.sh"
#!/usr/bin/env bash
set -euo pipefail

BUNDLE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
INSTALL_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
DESKTOP_DIR="${DATA_DIR}/applications"
ICON_DIR="${DATA_DIR}/icons/hicolor"
EXT_DIR="${DATA_DIR}/takeweb/extensions"

mkdir -p "${INSTALL_DIR}" "${DESKTOP_DIR}" "${EXT_DIR}" "${ICON_DIR}/scalable/apps"

install -m 755 "${BUNDLE_DIR}/bin/takeweb" "${INSTALL_DIR}/takeweb"
install -m 755 "${BUNDLE_DIR}/bin/extensions/libtakeweb_web_extension.so" "${EXT_DIR}/libtakeweb_web_extension.so"

for size in 16 22 24 32 48 64 96 128 256 512; do
    icon_src="${BUNDLE_DIR}/share/icons/hicolor/${size}x${size}/apps/takeweb.png"
    if [ -f "${icon_src}" ]; then
        mkdir -p "${ICON_DIR}/${size}x${size}/apps"
        install -m 644 "${icon_src}" "${ICON_DIR}/${size}x${size}/apps/takeweb.png"
        install -m 644 "${icon_src}" "${ICON_DIR}/${size}x${size}/apps/io.github.dezaetterg.TakeWeb.png"
    fi
done
install -m 644 "${BUNDLE_DIR}/share/icons/hicolor/scalable/apps/takeweb.svg" "${ICON_DIR}/scalable/apps/takeweb.svg"
install -m 644 "${BUNDLE_DIR}/share/icons/hicolor/scalable/apps/takeweb.svg" "${ICON_DIR}/scalable/apps/io.github.dezaetterg.TakeWeb.svg"

rm -f "${DESKTOP_DIR}/takeweb.desktop"
sed "s|^Exec=takeweb|Exec=${INSTALL_DIR}/takeweb|g" "${BUNDLE_DIR}/share/applications/takeweb.desktop" > "${DESKTOP_DIR}/io.github.dezaetterg.TakeWeb.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${DESKTOP_DIR}" 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "${ICON_DIR}" 2>/dev/null || true
fi

echo "TakeWeb installed to ${INSTALL_DIR}/takeweb"
EOF
chmod +x "${TARGET_DIR}/install.sh"

cat <<EOF > "${TARGET_DIR}/README.txt"
TakeWeb v${VERSION} Portable Linux Bundle
========================================

How to run directly without installation:
  ./bin/takeweb

How to install for the current user (~/.local/bin):
  ./install.sh

How to uninstall:
  ./uninstall.sh

System Requirements:
  - Linux x86_64
  - GTK4 (>= 4.12)
  - Libadwaita (>= 1.5)
  - WebKitGTK (webkitgtk-6.0, >= 2.52)
  - libsoup3, sqlite, bubblewrap
EOF

tar -czf "${DIST_DIR}/${PKG_NAME}.tar.gz" -C "${PORTABLE_DIR}" "${PKG_NAME}"
rm -rf "${PORTABLE_DIR}"
echo "   Created: dist/${PKG_NAME}.tar.gz"

# ---------------------------------------------------------------------------
# 3. Arch Linux PKGBUILD & Package
# ---------------------------------------------------------------------------
echo "-> Creating Arch Linux PKGBUILD..."
mkdir -p "${DIST_DIR}/arch"
cat <<EOF > "${DIST_DIR}/arch/PKGBUILD"
# Maintainer: TakeWeb Contributors <dezaetterg@users.noreply.github.com>
pkgname=takeweb-bin
pkgver=${VERSION}
pkgrel=1
pkgdesc="Privacy-first, zero-cloud lightweight web browser"
arch=('x86_64')
url="https://github.com/dezaetterg/take-web"
license=('GPL3')
depends=('gtk4' 'libadwaita' 'webkitgtk-6.0' 'libsoup3' 'sqlite' 'bubblewrap')
provides=('takeweb')
conflicts=('takeweb')
source=("${PKG_NAME}.tar.gz::file://\${startdir}/../${PKG_NAME}.tar.gz")
sha256sums=('SKIP')

package() {
    cd "\${srcdir}/${PKG_NAME}"
    install -Dm755 "bin/takeweb" "\${pkgdir}/usr/bin/takeweb"
    install -Dm755 "bin/extensions/libtakeweb_web_extension.so" "\${pkgdir}/usr/lib/takeweb/extensions/libtakeweb_web_extension.so"
    install -Dm644 "share/applications/takeweb.desktop" "\${pkgdir}/usr/share/applications/io.github.dezaetterg.TakeWeb.desktop"

    for size in 16 22 24 32 48 64 96 128 256 512; do
        if [ -f "share/icons/hicolor/\${size}x\${size}/apps/takeweb.png" ]; then
            install -Dm644 "share/icons/hicolor/\${size}x\${size}/apps/takeweb.png" \\
                "\${pkgdir}/usr/share/icons/hicolor/\${size}x\${size}/apps/takeweb.png"
        fi
    done
    install -Dm644 "share/icons/hicolor/scalable/apps/takeweb.svg" \\
        "\${pkgdir}/usr/share/icons/hicolor/scalable/apps/takeweb.svg"
}
EOF
echo "   Created: dist/arch/PKGBUILD"

# ---------------------------------------------------------------------------
# 4. RPM Spec (Fedora / RHEL / openSUSE)
# ---------------------------------------------------------------------------
echo "-> Creating RPM spec..."
mkdir -p "${DIST_DIR}/rpm"
cat <<EOF > "${DIST_DIR}/rpm/takeweb.spec"
%global debug_package %{nil}

Name:           takeweb
Version:        ${VERSION}
Release:        1%{?dist}
Summary:        Privacy-first, zero-cloud lightweight web browser
License:        GPL-3.0-or-later
URL:            https://github.com/dezaetterg/take-web
Source0:        ${PKG_NAME}.tar.gz
BuildArch:      x86_64

Requires:       gtk4 >= 4.12
Requires:       libadwaita >= 1.5
Requires:       webkitgtk6.0 >= 2.52
Requires:       libsoup3
Requires:       sqlite
Requires:       bubblewrap

%description
TakeWeb is a modern Linux browser built with Rust, GTK4, Libadwaita, and WebKitGTK.
Features local offline translations via Bergamot WASM, built-in tracker shield,
customizable search & start page, and vertical tab management.

%prep
%setup -q -n ${PKG_NAME}

%install
mkdir -p %{buildroot}%{_bindir}
mkdir -p %{buildroot}/usr/lib/takeweb/extensions
mkdir -p %{buildroot}%{_datadir}/applications
mkdir -p %{buildroot}%{_datadir}/icons/hicolor/scalable/apps

install -m 755 bin/takeweb %{buildroot}%{_bindir}/takeweb
install -m 755 bin/extensions/libtakeweb_web_extension.so %{buildroot}/usr/lib/takeweb/extensions/libtakeweb_web_extension.so
install -m 644 share/applications/takeweb.desktop %{buildroot}%{_datadir}/applications/io.github.dezaetterg.TakeWeb.desktop
for size in 16 22 24 32 48 64 96 128 256 512; do
    if [ -f "share/icons/hicolor/\${size}x\${size}/apps/takeweb.png" ]; then
        mkdir -p "%{buildroot}%{_datadir}/icons/hicolor/\${size}x\${size}/apps"
        install -m 644 "share/icons/hicolor/\${size}x\${size}/apps/takeweb.png" "%{buildroot}%{_datadir}/icons/hicolor/\${size}x\${size}/apps/takeweb.png"
    fi
done
install -m 644 share/icons/hicolor/scalable/apps/takeweb.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/takeweb.svg

%files
%{_bindir}/takeweb
/usr/lib/takeweb/extensions/libtakeweb_web_extension.so
%{_datadir}/applications/io.github.dezaetterg.TakeWeb.desktop
%{_datadir}/icons/hicolor/*/apps/takeweb.*

%changelog
* Tue Dec 22 2026 TakeWeb <dezaetterg@users.noreply.github.com> - 0.2.1-1
- Release 0.2.1: native GTK4 settings dialog, first-run onboarding, proxy/no-JIT hardening, safe-mode backup restore, Clear Cookies & Site Data, PNA-only UserContentFilter with full tracker stats, standard TLS 1.2+ priority, and stability/anti-fingerprinting fixes
* Tue Dec 08 2026 TakeWeb <dezaetterg@users.noreply.github.com> - 0.2.0-1
- Release 0.2.0: split adblock-rust engine + WebProcess extension, offline Bergamot translation, PrivateSessionGuard, WebProcessCache idle reclaim, native NVIDIA Wayland default, drag-and-drop reordering, and coherent Linux WebKitGTK anti-fingerprinting
* Thu Nov 05 2026 TakeWeb <dezaetterg@users.noreply.github.com> - 0.1.1-1
- Release 0.1.1: memory optimizations, mimalloc, lazy tab loading, true tab discarding
* Wed Nov 04 2026 TakeWeb <dezaetterg@users.noreply.github.com> - 0.1.0-1
- Release 0.1.0
EOF
echo "   Created: dist/rpm/takeweb.spec"

# ---------------------------------------------------------------------------
# 5. SHA256 Checksums & Documentation
# ---------------------------------------------------------------------------
cd "${DIST_DIR}"
shopt -s nullglob
archives=( *.deb *.tar.gz )
shopt -u nullglob
if [ ${#archives[@]} -gt 0 ]; then
    sha256sum "${archives[@]}" > SHA256SUMS
fi

cat <<EOF > "${DIST_DIR}/README.md"
# TakeWeb Release Packages (v${VERSION})

Ready-to-use packages for Linux distributions:

### 1. Debian / Ubuntu / Mint / Pop!_OS (.deb)
- **File**: \`takeweb_${VERSION}_amd64.deb\`
- **Install**:
  \`\`\`bash
  sudo apt install ./takeweb_${VERSION}_amd64.deb
  \`\`\`
  Or:
  \`\`\`bash
  sudo dpkg -i takeweb_${VERSION}_amd64.deb
  sudo apt-get install -f
  \`\`\`

### 2. Portable Tarball (Any Linux distro with GTK4 + WebKitGTK 6.0, no root required)
- **File**: \`${PKG_NAME}.tar.gz\`
- **Usage**:
  \`\`\`bash
  tar -xzf ${PKG_NAME}.tar.gz
  cd ${PKG_NAME}
  # Run directly:
  ./bin/takeweb
  # Or install to ~/.local/bin with desktop shortcut:
  ./install.sh
  \`\`\`

### 3. Arch Linux / Manjaro / EndeavourOS
- **Directory**: \`dist/arch/\`
- **Install**:
  \`\`\`bash
  cd dist/arch
  makepkg -si
  \`\`\`

### 4. Fedora / RHEL / openSUSE
- **Directory**: \`dist/rpm/\`
- **Spec file**: \`takeweb.spec\`

### Verification
Check archive integrity using SHA256 checksums:
\`\`\`bash
sha256sum -c SHA256SUMS
\`\`\`
EOF

echo "=== Packages generated in dist/ ==="
ls -lh "${DIST_DIR}"
