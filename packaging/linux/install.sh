#!/usr/bin/env bash
# Clean Linux installer for Exalted-UI: stops any running instance, removes previous binaries
# and stale update artifacts, installs the new release cleanly, and refreshes desktop entries.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC_BIN="${SCRIPT_DIR}/exalted-ui"
SRC_ICON="${SCRIPT_DIR}/exalted-icon-64.png"
BIN_DIR="${HOME}/.local/bin"
ICON_DIR="${HOME}/.local/share/icons/hicolor/64x64/apps"
APP_DIR="${HOME}/.local/share/applications"
CACHE_UPDATES="${XDG_CACHE_HOME:-${HOME}/.cache}/exalted-ui/updates"

if [ ! -f "${SRC_BIN}" ]; then
  echo "Error: exalted-ui binary not found next to install.sh" >&2
  exit 1
fi

echo "Cleaning up any previous Exalted-UI installation..."

# 1. Stop systemd user service (if installed) and any running process cleanly.
SERVICE_WAS_ACTIVE=0
if command -v systemctl >/dev/null 2>&1; then
  if systemctl --user is-active --quiet exalted-ui.service 2>/dev/null; then
    SERVICE_WAS_ACTIVE=1
    systemctl --user stop exalted-ui.service || true
  fi
fi
pkill -x exalted-ui 2>/dev/null || true
sleep 0.3

# 2. Remove previous binary & any leftover staged/temp update artifacts (user config/notes stay intact).
rm -f "${BIN_DIR}/exalted-ui" "${BIN_DIR}/exalted-ui.new" "${BIN_DIR}/exalted-ui.old"
rm -rf "${CACHE_UPDATES}"

# 3. Install fresh binary cleanly.
mkdir -p "${BIN_DIR}" "${ICON_DIR}" "${APP_DIR}"
install -m 0755 "${SRC_BIN}" "${BIN_DIR}/exalted-ui"

if [ -f "${SRC_ICON}" ]; then
  install -m 0644 "${SRC_ICON}" "${ICON_DIR}/exalted-ui.png"
fi

cat > "${APP_DIR}/exalted-ui.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Exalted-UI
Comment=Lightweight Path of Exile 2 Overlay
Exec=${BIN_DIR}/exalted-ui run
Icon=exalted-ui
Terminal=false
Categories=Game;Utility;
StartupWMClass=exalted-ui
EOF

if [ "${SERVICE_WAS_ACTIVE}" -eq 1 ]; then
  echo "Restarting exalted-ui.service..."
  systemctl --user start exalted-ui.service
fi

echo "Exalted-UI installed cleanly to ${BIN_DIR}/exalted-ui"
