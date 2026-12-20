#!/bin/bash
# Take Web Browser Installer
# Standalone installer with system detection and dependency auto-resolution.
set -euo pipefail

# --- Paths ---
INSTALL_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
DESKTOP_DIR="$DATA_DIR/applications"
ICON_DIR="$DATA_DIR/icons/hicolor"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/takeweb"
CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/takeweb"
USER_DATA_DIR="$DATA_DIR/takeweb"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# --- Color Definitions (ANSI 256 + truecolor) ---
C_PURPLE='\033[38;5;141m'
C_VIOLET='\033[38;5;135m'
C_SKY='\033[38;5;75m'
C_CYAN='\033[38;5;51m'
C_WHITE='\033[1;37m'
C_GREEN='\033[38;5;48m'
C_RED='\033[38;5;196m'
C_YELLOW='\033[38;5;226m'
C_DIM='\033[38;5;245m'
C_BOLD='\033[1m'
C_RESET='\033[0m'

# --- Helpers ---
info()    { echo -e "  ${C_GREEN}[✓]${C_RESET} $*"; }
warn()    { echo -e "  ${C_YELLOW}[!]${C_RESET} $*"; }
err()     { echo -e "  ${C_RED}[✗]${C_RESET} $*" >&2; }
item()    { echo -e "  ${C_PURPLE}•${C_RESET} $*"; }
section() { echo -e "\n${C_BOLD}${C_VIOLET}$*${C_RESET}"; }

# --- Check CLI arguments ---
AUTO_CONFIRM=false
GRAPHICS_BACKEND_CHOICE=""
for arg in "$@"; do
    case "$arg" in
        -y|--yes)
            AUTO_CONFIRM=true
            ;;
        --wayland)
            GRAPHICS_BACKEND_CHOICE="wayland"
            ;;
        --x11)
            GRAPHICS_BACKEND_CHOICE="x11"
            ;;
        -h|--help)
            echo "Usage: ./install.sh [OPTIONS]"
            echo
            echo "Options:"
            echo "  -y, --yes     Non-interactive installation (auto-confirm prompts)"
            echo "  --wayland     Configure TakeWeb to use native Wayland backend"
            echo "  --x11         Configure TakeWeb to use X11/XWayland compatibility backend"
            echo "  -h, --help    Show this help message"
            exit 0
            ;;
        *)
            err "Unknown option: $arg (use --help for usage)"
            exit 1
            ;;
    esac
done

# --- Print CLI Header ---
print_banner() {
    echo
    echo -e "   ${C_BOLD}${C_WHITE}TakeWeb${C_RESET} ${C_DIM}(Rust + GTK4 + WebKitGTK 6.0)${C_RESET}"
    echo
}

# --- System Detection ---
detect_system() {
    DISTRO_NAME="Linux"
    DISTRO_ID="unknown"
    if [ -f /etc/os-release ]; then
        # shellcheck disable=SC1091
        . /etc/os-release
        DISTRO_NAME="${PRETTY_NAME:-$NAME}"
        DISTRO_ID="${ID:-unknown}"
    fi

    DESKTOP_ENV="${XDG_CURRENT_DESKTOP:-${DESKTOP_SESSION:-Unknown}}"
    ARCH_NAME="$(uname -m)"

    PKG_MGR="unknown"
    if command -v pacman > /dev/null 2>&1; then
        PKG_MGR="pacman"
    elif command -v apt-get > /dev/null 2>&1; then
        PKG_MGR="apt"
    elif command -v dnf > /dev/null 2>&1; then
        PKG_MGR="dnf"
    elif command -v zypper > /dev/null 2>&1; then
        PKG_MGR="zypper"
    fi
}

print_system_info() {
    section "Host Environment:"
    item "Distribution : ${C_WHITE}${DISTRO_NAME}${C_RESET} (${ARCH_NAME})"
    item "Desktop Env  : ${C_WHITE}${DESKTOP_ENV}${C_RESET}"
    item "Pkg Manager  : ${C_WHITE}${PKG_MGR}${C_RESET}"
    item "Supported DE : ${C_GREEN}All Environments${C_RESET} (GNOME, COSMIC, KDE, Sway, Hyprland, XFCE, Cinnamon)"
}

# --- Dependencies Verification & Auto-Resolve ---
rustc_version_ok() {
    if ! command -v rustc > /dev/null 2>&1 || ! command -v cargo > /dev/null 2>&1; then
        return 1
    fi
    local ver major minor
    ver="$(rustc --version 2>/dev/null | awk '{print $2}')"
    major="$(echo "$ver" | cut -d. -f1)"
    minor="$(echo "$ver" | cut -d. -f2)"
    if [[ "$major" =~ ^[0-9]+$ ]] && [[ "$minor" =~ ^[0-9]+$ ]]; then
        if [ "$major" -gt 1 ] || { [ "$major" -eq 1 ] && [ "$minor" -ge 92 ]; }; then
            return 0
        fi
    fi
    return 1
}

ensure_rustup_toolchain() {
    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1091
        source "$HOME/.cargo/env"
    fi
    if rustc_version_ok; then
        return 0
    fi
    if ! command -v curl > /dev/null 2>&1; then
        err "curl is required to install rustup."
        exit 1
    fi
    echo -e "  ${C_SKY}Installing Rust toolchain (>= 1.92) via rustup...${C_RESET}"
    local rustup_tmp
    rustup_tmp="$(mktemp)"
    trap 'rm -f "${rustup_tmp:-}"' EXIT
    if ! curl --proto '=https' --tlsv1.2 -sSf -o "$rustup_tmp" https://sh.rustup.rs || [ ! -s "$rustup_tmp" ]; then
        rm -f "$rustup_tmp"
        trap - EXIT
        err "Failed to download rustup installer."
        exit 1
    fi
    sh "$rustup_tmp" -y
    rm -f "$rustup_tmp"
    trap - EXIT
    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1091
        source "$HOME/.cargo/env"
    fi
    export PATH="$HOME/.cargo/bin:$PATH"
    if command -v rustup > /dev/null 2>&1; then
        rustup default stable
    fi
}

check_and_resolve_dependencies() {
    section "Checking Build & Runtime Dependencies:"

    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1091
        source "$HOME/.cargo/env"
    fi

    MISSING_REQUIRED=()
    NEEDS_RUSTUP=false

    # 1. Rust / Cargo (>= 1.92)
    if rustc_version_ok; then
        RUSTC_VER="$(rustc --version 2>&1 | awk '{print $2}')"
        info "Rust / Cargo (${RUSTC_VER}) found."
    else
        if command -v rustc > /dev/null 2>&1; then
            RUSTC_VER="$(rustc --version 2>&1 | awk '{print $2}')"
            warn "Rust (${RUSTC_VER}) is older than 1.92; will install via rustup."
        else
            warn "Rust / Cargo compiler not found; will install via rustup."
        fi
        NEEDS_RUSTUP=true
        if ! command -v curl > /dev/null 2>&1; then
            MISSING_REQUIRED+=("curl")
        fi
    fi

    # 2. C compiler (needed by rusqlite / mimalloc C build scripts)
    if command -v cc > /dev/null 2>&1 || command -v gcc > /dev/null 2>&1; then
        info "C compiler found."
    else
        err "C compiler (gcc/cc) not found."
        MISSING_REQUIRED+=("cc")
    fi

    # 3. pkg-config
    if command -v pkg-config > /dev/null 2>&1; then
        info "pkg-config found."
    else
        err "pkg-config not found."
        MISSING_REQUIRED+=("pkg-config")
    fi

    # 4. GTK4 (>= 4.12)
    if pkg-config --exists gtk4 2>/dev/null; then
        GTK_VER="$(pkg-config --modversion gtk4 2>/dev/null || echo '4.x')"
        if pkg-config --atleast-version=4.12 gtk4 2>/dev/null; then
            info "GTK4 development headers (${GTK_VER}) found."
        else
            err "GTK4 ${GTK_VER} is too old (>= 4.12 required by Cargo features)."
            MISSING_REQUIRED+=("gtk4")
        fi
    else
        err "GTK4 development headers not found."
        MISSING_REQUIRED+=("gtk4")
    fi

    # 5. Libadwaita (>= 1.5)
    if pkg-config --exists libadwaita-1 2>/dev/null; then
        ADW_VER="$(pkg-config --modversion libadwaita-1 2>/dev/null || echo '1.x')"
        if pkg-config --atleast-version=1.5 libadwaita-1 2>/dev/null; then
            info "Libadwaita headers (${ADW_VER}) found."
        else
            err "Libadwaita ${ADW_VER} is too old (>= 1.5 required by Cargo features)."
            MISSING_REQUIRED+=("adw")
        fi
    else
        err "Libadwaita headers (libadwaita-1) not found."
        MISSING_REQUIRED+=("adw")
    fi

    # 6. WebKitGTK 6.0 (>= 2.52)
    if pkg-config --exists webkitgtk-6.0 2>/dev/null; then
        WEBKIT_VER="$(pkg-config --modversion webkitgtk-6.0 2>/dev/null || echo '6.0')"
        if pkg-config --atleast-version=2.52 webkitgtk-6.0 2>/dev/null; then
            info "WebKitGTK 6.0 development headers (${WEBKIT_VER}) found."
        else
            err "WebKitGTK 6.0 ${WEBKIT_VER} is too old (>= 2.52 required; older LTS distros such as Ubuntu 24.04 need a newer repo/Flatpak/backport)."
            MISSING_REQUIRED+=("webkit6")
        fi
    elif pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
        warn "WebKitGTK 6.0 not found, but webkit2gtk-4.1 detected."
        MISSING_REQUIRED+=("webkit6")
    else
        err "WebKitGTK 6.0 development headers not found."
        MISSING_REQUIRED+=("webkit6")
    fi

    # 7. SQLite3
    if pkg-config --exists sqlite3 2>/dev/null; then
        SQLITE_VER="$(pkg-config --modversion sqlite3 2>/dev/null || echo '3.x')"
        info "SQLite3 headers (${SQLITE_VER}) found."
    else
        warn "SQLite3 development headers not found via pkg-config."
        MISSING_REQUIRED+=("sqlite3")
    fi

    # 8. OpenSSL (optional / runtime check)
    if pkg-config --exists openssl 2>/dev/null; then
        SSL_VER="$(pkg-config --modversion openssl 2>/dev/null || echo '3.x')"
        info "OpenSSL headers (${SSL_VER}) found."
    fi

    # 9. Bubblewrap (WebKitGTK sandbox)
    if command -v bwrap > /dev/null 2>&1; then
        info "bubblewrap (bwrap) found."
    else
        err "bubblewrap (bwrap) not found."
        MISSING_REQUIRED+=("bubblewrap")
    fi

    if [ ${#MISSING_REQUIRED[@]} -gt 0 ]; then
        echo
        err "Required system packages are missing."
        suggest_and_install_packages "${MISSING_REQUIRED[@]}"
    fi

    if [ "$NEEDS_RUSTUP" = true ]; then
        ensure_rustup_toolchain
    fi
}

get_distro_packages() {
    local target_pkg="$1"
    case "$PKG_MGR" in
        pacman)
            case "$target_pkg" in
                cargo)      echo "rust cargo" ;;
                curl)       echo "curl" ;;
                pkg-config) echo "pkgconf" ;;
                cc)         echo "gcc" ;;
                gtk4)       echo "gtk4" ;;
                adw)        echo "libadwaita" ;;
                webkit6)    echo "webkitgtk-6.0" ;;
                sqlite3)    echo "sqlite" ;;
                openssl)    echo "openssl" ;;
                bubblewrap) echo "bubblewrap" ;;
            esac
            ;;
        apt)
            case "$target_pkg" in
                curl)       echo "curl" ;;
                pkg-config) echo "pkg-config" ;;
                cc)         echo "build-essential" ;;
                gtk4)       echo "libgtk-4-dev" ;;
                adw)        echo "libadwaita-1-dev" ;;
                webkit6)    echo "libwebkitgtk-6.0-dev" ;;
                sqlite3)    echo "libsqlite3-dev" ;;
                openssl)    echo "libssl-dev" ;;
                bubblewrap) echo "bubblewrap" ;;
            esac
            ;;
        dnf)
            case "$target_pkg" in
                cargo)      echo "cargo rust" ;;
                curl)       echo "curl" ;;
                pkg-config) echo "pkgconf-pkg-config" ;;
                cc)         echo "gcc" ;;
                gtk4)       echo "gtk4-devel" ;;
                adw)        echo "libadwaita-devel" ;;
                webkit6)    echo "webkitgtk6.0-devel" ;;
                sqlite3)    echo "sqlite-devel" ;;
                openssl)    echo "openssl-devel" ;;
                bubblewrap) echo "bubblewrap" ;;
            esac
            ;;
        zypper)
            case "$target_pkg" in
                cargo)      echo "rust cargo" ;;
                curl)       echo "curl" ;;
                pkg-config) echo "pkg-config" ;;
                cc)         echo "gcc" ;;
                gtk4)       echo "gtk4-devel" ;;
                adw)        echo "libadwaita-devel" ;;
                webkit6)    echo "webkitgtk6-devel" ;;
                sqlite3)    echo "sqlite3-devel" ;;
                openssl)    echo "libopenssl-devel" ;;
                bubblewrap) echo "bubblewrap" ;;
            esac
            ;;
        *)
            echo "$target_pkg"
            ;;
    esac
}

suggest_and_install_packages() {
    local missing_items=("$@")
    local install_list=""
    for m in "${missing_items[@]}"; do
        pkgs="$(get_distro_packages "$m")"
        install_list="$install_list $pkgs"
    done
    install_list="$(echo "$install_list" | xargs)"

    echo -e "\n  ${C_BOLD}Required package command:${C_RESET}"
    case "$PKG_MGR" in
        pacman) echo "    sudo pacman -S --needed $install_list" ;;
        apt)    echo "    sudo apt install -y $install_list" ;;
        dnf)    echo "    sudo dnf install -y $install_list" ;;
        zypper) echo "    sudo zypper install -y $install_list" ;;
        *)      echo "    Install: $install_list" ;;
    esac
    echo

    if [ "$PKG_MGR" != "unknown" ]; then
        if [ "$AUTO_CONFIRM" = true ]; then
            answer="y"
        else
            read -rp "  Install missing dependencies automatically via sudo? [y/N]: " answer
        fi
        case "$answer" in
            [yY][eE][sS]|[yY])
                echo -e "  ${C_SKY}Running package manager...${C_RESET}"
                case "$PKG_MGR" in
                    pacman) sudo pacman -S --needed --noconfirm $install_list ;;
                    apt)    sudo apt-get update && sudo apt-get install -y $install_list ;;
                    dnf)    sudo dnf install -y $install_list ;;
                    zypper) sudo zypper install -y $install_list ;;
                esac
                echo -e "  ${C_GREEN}Dependencies installed. Continuing installation...${C_RESET}"
                return
                ;;
        esac
    fi

    err "Required dependencies are not satisfied. Please install them and re-run install.sh."
    exit 1
}

# --- Show Target Paths ---
show_target_plan() {
    section "Installation Target Layout:"
    echo -e "  ${C_DIM}┌───────────────────────────────────────────────────────────────────────────┐${C_RESET}"
    echo -e "  ${C_DIM}│${C_RESET}  ${C_BOLD}Binary Executable${C_RESET} : ${C_WHITE}$INSTALL_DIR/takeweb${C_RESET}"
    echo -e "  ${C_DIM}│${C_RESET}  ${C_BOLD}Desktop Entry${C_RESET}    : ${C_WHITE}$DESKTOP_DIR/io.github.dezaetterg.TakeWeb.desktop${C_RESET}"
    echo -e "  ${C_DIM}│${C_RESET}  ${C_BOLD}Application Icons${C_RESET}: ${C_WHITE}$ICON_DIR/scalable/apps/takeweb.svg${C_RESET}"
    echo -e "  ${C_DIM}│${C_RESET}  ${C_BOLD}Configuration${C_RESET}    : ${C_WHITE}$CONFIG_DIR${C_RESET}"
    echo -e "  ${C_DIM}│${C_RESET}  ${C_BOLD}SQLite Storage${C_RESET}   : ${C_WHITE}$USER_DATA_DIR/browser.db${C_RESET}"
    if [ -n "$GRAPHICS_BACKEND_CHOICE" ]; then
        echo -e "  ${C_DIM}│${C_RESET}  ${C_BOLD}Graphics Backend${C_RESET} : ${C_WHITE}$GRAPHICS_BACKEND_CHOICE${C_RESET}"
    fi
    echo -e "  ${C_DIM}└───────────────────────────────────────────────────────────────────────────┘${C_RESET}"
    echo

    if [ "$AUTO_CONFIRM" = false ]; then
        read -rp "  Proceed with installation? [Y/n]: " answer
        case "$answer" in
            [nN][oO]|[nN])
                echo "Installation cancelled by user."
                exit 0
                ;;
        esac
    fi
}

# --- Installation Steps ---
perform_installation() {
    section "Building and Installing Take Web:"

    mkdir -p "$INSTALL_DIR" "$DESKTOP_DIR" "$CONFIG_DIR" "$CACHE_DIR" "$USER_DATA_DIR"
    info "Target directories initialized."

    # 2. Release compilation
    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1091
        source "$HOME/.cargo/env"
    fi
    if [ -d "$HOME/.cargo/bin" ]; then
        export PATH="$HOME/.cargo/bin:$PATH"
    fi
    if ! rustc_version_ok; then
        ensure_rustup_toolchain
    fi
    RELEASE_BIN="$SCRIPT_DIR/target/release/takeweb"
    RELEASE_EXT="$SCRIPT_DIR/target/release/libtakeweb_web_extension.so"
    echo -e "  ${C_SKY}Compiling release binary and WebProcess extension (cargo build --release --locked --workspace)...${C_RESET}"
    cargo build --release --locked --workspace --manifest-path "$SCRIPT_DIR/Cargo.toml"

    if [ ! -f "$RELEASE_BIN" ]; then
        err "Compilation failed: $RELEASE_BIN not found."
        exit 1
    fi
    info "Release binary built successfully."

    # 3. Deploy binary and WebKit WebProcess extension
    install -m 755 "$RELEASE_BIN" "$INSTALL_DIR/takeweb"
    info "Binary installed to $INSTALL_DIR/takeweb"

    if [ -f "$RELEASE_EXT" ]; then
        mkdir -p "$USER_DATA_DIR/extensions"
        install -m 755 "$RELEASE_EXT" "$USER_DATA_DIR/extensions/libtakeweb_web_extension.so"
        info "WebProcess extension installed to $USER_DATA_DIR/extensions/libtakeweb_web_extension.so"
    fi

    # 4. Deploy icons (raster resolutions 16..512 + scalable SVG)
    for size in 16 22 24 32 48 64 96 128 256 512; do
        s_dir="$ICON_DIR/${size}x${size}/apps"
        mkdir -p "$s_dir"
        if [ -f "$SCRIPT_DIR/resources/icons/takeweb_${size}.png" ]; then
            cp -f "$SCRIPT_DIR/resources/icons/takeweb_${size}.png" "$s_dir/takeweb.png"
            cp -f "$SCRIPT_DIR/resources/icons/takeweb_${size}.png" "$s_dir/io.github.dezaetterg.TakeWeb.png"
        elif [ -f "$SCRIPT_DIR/resources/icons/takeweb.png" ]; then
            cp -f "$SCRIPT_DIR/resources/icons/takeweb.png" "$s_dir/takeweb.png"
            cp -f "$SCRIPT_DIR/resources/icons/takeweb.png" "$s_dir/io.github.dezaetterg.TakeWeb.png"
        fi
    done

    mkdir -p "$ICON_DIR/scalable/apps"
    if [ -f "$SCRIPT_DIR/resources/icons/takeweb.svg" ]; then
        cp -f "$SCRIPT_DIR/resources/icons/takeweb.svg" "$ICON_DIR/scalable/apps/takeweb.svg"
        cp -f "$SCRIPT_DIR/resources/icons/takeweb.svg" "$ICON_DIR/scalable/apps/io.github.dezaetterg.TakeWeb.svg"
    fi
    info "Application icons registered across all sizes."

    # 4b. Deploy TakeWeb built-in icon theme (guarantees crisp GNOME-style icons on any DE/WM)
    mkdir -p "$USER_DATA_DIR/icons"
    cp -rf "$SCRIPT_DIR/resources/icons/TakeWeb" "$USER_DATA_DIR/icons/"
    info "TakeWeb built-in symbolic icon theme deployed."

    # 5. Desktop entry (single canonical app-id desktop file to avoid duplicate launcher entries)
    if [ -f "$SCRIPT_DIR/takeweb.desktop" ]; then
        rm -f "$DESKTOP_DIR/takeweb.desktop"
        sed "s|^Exec=takeweb|Exec=$INSTALL_DIR/takeweb|g" "$SCRIPT_DIR/takeweb.desktop" > "$DESKTOP_DIR/io.github.dezaetterg.TakeWeb.desktop"
        info "Desktop application shortcut registered."
    fi

    USER_DESKTOP="$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Рабочий стол")"
    if [ ! -d "$USER_DESKTOP" ] && [ -d "$HOME/Desktop" ]; then
        USER_DESKTOP="$HOME/Desktop"
    fi

    if [ -d "$USER_DESKTOP" ] && [ -f "$DESKTOP_DIR/io.github.dezaetterg.TakeWeb.desktop" ]; then
        cp -f "$DESKTOP_DIR/io.github.dezaetterg.TakeWeb.desktop" "$USER_DESKTOP/takeweb.desktop"
        chmod +x "$USER_DESKTOP/takeweb.desktop"
        if command -v gio > /dev/null 2>&1; then
            gio set "$USER_DESKTOP/takeweb.desktop" metadata::trusted true 2>/dev/null || true
        fi
        info "Desktop shortcut placed on $USER_DESKTOP"
    fi

    # 6. Update system caches
    if command -v update-desktop-database > /dev/null 2>&1; then
        update-desktop-database "$DESKTOP_DIR" 2>/dev/null && info "Desktop database updated." || true
    fi
    if command -v gtk-update-icon-cache > /dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$ICON_DIR" 2>/dev/null && info "Icon cache updated." || true
    fi

    # 7. Persist explicit installer graphics backend preference (if --wayland / --x11 passed)
    if [ -n "$GRAPHICS_BACKEND_CHOICE" ]; then
        if XDG_DATA_HOME="$DATA_DIR" "$INSTALL_DIR/takeweb" --set-graphics-backend="$GRAPHICS_BACKEND_CHOICE"; then
            info "Default graphics backend set to '${GRAPHICS_BACKEND_CHOICE}' in $USER_DATA_DIR/browser.db"
        else
            warn "Could not persist graphics backend '${GRAPHICS_BACKEND_CHOICE}' into browser.db"
        fi
    fi
}

# --- Summary Card ---
print_summary() {
    echo
    echo -e "  ${C_PURPLE}${C_BOLD}========================================================================${C_RESET}"
    echo -e "  ${C_WHITE}${C_BOLD}                    Take Web successfully installed!                    ${C_RESET}"
    echo -e "  ${C_PURPLE}------------------------------------------------------------------------${C_RESET}"
    echo -e "  ${C_BOLD}Terminal Command${C_RESET} : ${C_SKY}takeweb${C_RESET}"
    echo -e "  ${C_BOLD}Application Menu${C_RESET} : Search for ${C_WHITE}\"Take Web\"${C_RESET} in your application launcher"
    echo -e "  ${C_BOLD}Active Runtime  ${C_RESET} : Rust 64-bit | GTK 4 | Libadwaita 1.5+ | WebKitGTK 6.0"
    echo -e "  ${C_BOLD}Storage Engine  ${C_RESET} : SQLite 3 with WAL & FTS5 full-text omnibox index"
    echo -e "  ${C_BOLD}Sandboxing      ${C_RESET} : ${C_GREEN}Bubblewrap Hardware Isolation Enabled${C_RESET}"
    if [ -n "$GRAPHICS_BACKEND_CHOICE" ]; then
        echo -e "  ${C_BOLD}Graphics Backend${C_RESET} : ${C_CYAN}${GRAPHICS_BACKEND_CHOICE}${C_RESET}"
    fi
    echo -e "  ${C_PURPLE}========================================================================${C_RESET}"

    case ":$PATH:" in
        *":$INSTALL_DIR:"*) ;;
        *)
            echo
            warn "'$INSTALL_DIR' is not in your current PATH."
            echo -e "      To run '${C_WHITE}takeweb${C_RESET}' directly from any terminal, add this to ${C_WHITE}~/.bashrc${C_RESET} or ${C_WHITE}~/.zshrc${C_RESET}:"
            echo -e "      ${C_SKY}export PATH=\"\$HOME/.local/bin:\$PATH\"${C_RESET}"
            ;;
    esac
    echo
}

main() {
    print_banner
    detect_system
    print_system_info
    check_and_resolve_dependencies
    show_target_plan
    perform_installation
    print_summary
}

main "$@"
