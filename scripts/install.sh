#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
EXT_UUID="agy-usage@nithin.local"
EXT_DIR="${HOME}/.local/share/gnome-shell/extensions/${EXT_UUID}"
SYSTEMD_DIR="${HOME}/.config/systemd/user"

echo "[1/4] Building release daemon..."
cargo build --release --manifest-path "${REPO_DIR}/Cargo.toml"

echo "[2/4] Compiling GSettings schema..."
glib-compile-schemas --strict "${REPO_DIR}/gnome-extension/schemas/"

echo "[3/4] Symlinking GNOME Shell 42 extension..."
mkdir -p "${HOME}/.local/share/gnome-shell/extensions"
ln -sfn "${REPO_DIR}/gnome-extension" "${EXT_DIR}"

echo "[4/4] Installing systemd --user unit..."
mkdir -p "${SYSTEMD_DIR}"
cp "${REPO_DIR}/packaging/agy-usage-d.service" "${SYSTEMD_DIR}/agy-usage-d.service"

echo ""
echo "Installed!"
echo "Start daemon:     systemctl --user daemon-reload && systemctl --user enable --now agy-usage-d"
echo "Enable extension: gnome-extensions enable ${EXT_UUID}"
echo "(On Wayland, log out and log back in once so GNOME Shell discovers the new extension.)"
