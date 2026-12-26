#!/bin/sh
# Installs Vitals for the current user, or updates it. Never needs sudo.
#   curl -fsSL https://kumarroushan9234.github.io/Vitals/install.sh | sh
# To remove it:
#   curl -fsSL https://kumarroushan9234.github.io/Vitals/install.sh | sh -s -- --uninstall
set -eu

release=https://github.com/KumarRoushan9234/Vitals/releases/latest/download
app=vitals-hwbar
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}
program=$HOME/.local/bin/$app
menu=$data/applications/$app.desktop
icon=$data/icons/hicolor/256x256/apps/$app.png
autostart=$config/autostart/$app.desktop

fail() { echo "vitals: $1" >&2; exit 1; }

entry() {
    cat <<DESKTOP
[Desktop Entry]
Type=Application
Name=Vitals HWBar
Comment=CPU, GPU and RAM at a glance
Exec="$program"
Icon=$app
Terminal=false
Categories=System;Monitor;
DESKTOP
}

uninstall() {
    [ ! -x "$program" ] || "$program" --quit 2>/dev/null || true
    rm -f "$program" "$menu" "$icon" "$autostart"
    rm -rf "${config:?}/$app"
    echo 'Vitals has been removed.'
}

install_app() {
    [ "$(uname -s)" = Linux ] || fail 'this script is for Linux. On Windows use install.ps1.'
    case $(uname -m) in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) fail "there is no build for $(uname -m) yet." ;;
    esac
    file=$app-linux-$arch.tar.gz
    folder=$(mktemp -d)
    trap 'rm -rf "$folder"' EXIT
    trap 'exit 1' HUP INT TERM

    echo 'Downloading Vitals...'
    curl -fsSL --proto '=https' "$release/$file" -o "$folder/$file" || fail 'the download failed.'
    curl -fsSL --proto '=https' "$release/SHA256SUMS" -o "$folder/SHA256SUMS" || fail 'the download failed.'
    (cd "$folder" && grep " [ *]$file\$" SHA256SUMS | sha256sum -c - >/dev/null 2>&1) ||
        fail 'the download does not match its fingerprint, so nothing was installed.'
    tar -xzf "$folder/$file" -C "$folder"

    [ ! -x "$program" ] || "$program" --quit 2>/dev/null || true
    mkdir -p "$(dirname "$program")" "$(dirname "$menu")" "$(dirname "$icon")" "$(dirname "$autostart")"
    install -m 755 "$folder/$app" "$program"
    install -m 644 "$folder/$app.png" "$icon"
    entry > "$menu"
    # Starts with the desktop unless that was turned off in Settings.
    if ! grep -qs '^startup=0' "$config/$app/settings.txt"; then entry > "$autostart"; fi

    if [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
        nohup "$program" >/dev/null 2>&1 &
        echo 'Vitals is in the bottom right corner of your screen.'
    else
        echo "Vitals is installed. Start it from your apps menu, or run $program"
    fi
}

# Everything is in functions and starts on the last line, so a download cut short runs nothing.
main() {
    case ${1:-} in
        '') install_app ;;
        --uninstall) uninstall ;;
        *) fail "unknown option $1" ;;
    esac
}
main "$@"
