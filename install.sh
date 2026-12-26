#!/usr/bin/env bash
# Instala stations en esta máquina. Correr sin sudo; pide la contraseña para pacman.
set -euo pipefail

((EUID != 0)) || { echo "No lo corras con sudo." >&2; exit 1; }
ROOT=$(dirname "$(readlink -f "$0")")

pkgs=(lan-mouse openssh openssl python libpulse wl-clipboard libnotify)
command -v cargo >/dev/null || pkgs+=(rust)
sudo pacman -S --needed "${pkgs[@]}"

cargo build --release --locked --manifest-path "$ROOT/Cargo.toml" --target-dir "$ROOT/target"

mkdir -p "$HOME/.local/bin"
ln -sfn "$ROOT/bin/stations" "$HOME/.local/bin/stations"

if command -v ryoku >/dev/null; then
  ryoku plugin remove stations >/dev/null 2>&1 || true
  ryoku plugin add "$ROOT/ryoku/stations" --yes || echo "No se pudo instalar el widget de Ryoku."
fi

# Si ya estaba configurado, regenera los servicios con la versión nueva.
if [[ -f ${XDG_CONFIG_HOME:-$HOME/.config}/stations/config ]]; then
  (
    source "$ROOT/lib/common.sh"
    load_config
    cmd_setup "$ROLE" "$SIDE" "$PEER"
  )
fi
echo "Listo. Abrí la interfaz con: stations  (o $HOME/.local/bin/stations)"
