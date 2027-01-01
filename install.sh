#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
SHARE_DIR="${HOME}/.local/share/earshot"
APPS_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/256x256/apps"

if [[ ! -x "${ROOT_DIR}/target/release/earshot" ]]; then
    echo "Building Earshot (release)..."
    (cd "${ROOT_DIR}" && cargo build --release)
fi

mkdir -p "${BIN_DIR}" "${SHARE_DIR}" "${APPS_DIR}" "${ICON_DIR}"

rm -f "${SHARE_DIR}/earshot"
cp "${ROOT_DIR}/target/release/earshot" "${SHARE_DIR}/earshot"
chmod +x "${SHARE_DIR}/earshot"
rm -rf "${SHARE_DIR}/ui" "${SHARE_DIR}/models"
cp -r "${ROOT_DIR}/ui" "${SHARE_DIR}/ui"
cp -r "${ROOT_DIR}/models" "${SHARE_DIR}/models"

ln -sf "${SHARE_DIR}/earshot" "${BIN_DIR}/earshot"
cp "${ROOT_DIR}/app_logo.png" "${ICON_DIR}/earshot.png"
rm -f "${APPS_DIR}/earshot.desktop"
sed "s|^Exec=.*|Exec=${BIN_DIR}/earshot|" "${ROOT_DIR}/earshot.desktop" > "${APPS_DIR}/io.github.fluxonide.Earshot.desktop"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${APPS_DIR}" || true
fi

echo "Installed Earshot to ${BIN_DIR}/earshot and ${APPS_DIR}/io.github.fluxonide.Earshot.desktop"
