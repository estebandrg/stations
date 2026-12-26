#!/usr/bin/env bash
# Pruebas sin efectos en el sistema: configuración, sshd_config y vinculación.
set -euo pipefail

ROOT=$(dirname "$(dirname "$(readlink -f "$0")")")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config
source "$ROOT/lib/common.sh"
fail() { echo "FALLA: $*" >&2; exit 1; }

valid_ip 192.168.1.20 || fail "IP válida rechazada"
for ip in 1.2.3 300.1.1.1 a.b.c.d '1.1.1.1;x'; do
  ! valid_ip "$ip" || fail "IP inválida aceptada: $ip"
done

ROLE=pc PEER=192.168.1.20 SIDE=left KVM=on AUDIO=off MIC=on CLIP=on NOTIFY=off
save_config
ROLE="" PEER="" AUDIO=""
load_config || fail "no lee la configuración"
[[ $ROLE/$PEER/$SIDE/$AUDIO/$NOTIFY == pc/192.168.1.20/left/off/off ]] || fail "configuración distinta"

fp=$(printf 'ab:%.0s' {1..31})ab
mkdir -p "$DIR"
echo "$fp" >"$DIR/peer_fingerprint"
write_lan_mouse_config
python3 - "$LM_CONF" "$fp" <<'PY'
import sys, tomllib
c = tomllib.load(open(sys.argv[1], "rb"))
assert c["authorized_fingerprints"] == {sys.argv[2]: "stations"}
assert c["clients"] == [{"position": "left", "ips": ["192.168.1.20"], "activate_on_startup": True}]
PY

write_sshd_config
/usr/bin/sshd -t -f "$DIR/sshd_config" || fail "sshd_config inválido"

key="ssh-ed25519 AAAAC3Nz"
# Sin IP: la notebook la descubre (aquí, difundiendo en loopback).
export STATIONS_BROADCAST=127.255.255.255
python3 "$ROOT/lib/pair.py" listen 45243 left "$fp" "$key" alice >"$tmp/a" &
timeout 20 python3 "$ROOT/lib/pair.py" connect 45243 right "$fp" "$key" bob >"$tmp/b" || fail "no se encontraron"
wait $!
[[ $(sed -n 4p "$tmp/a") == bob && $(sed -n 4p "$tmp/b") == alice ]] || fail "usuarios cruzados"
[[ $(sed -n 5p "$tmp/b") == left && $(head -1 "$tmp/b") == 127.* ]] || fail "lado o IP"
[[ $(tail -1 "$tmp/a") == "$(tail -1 "$tmp/b")" ]] || fail "códigos distintos"

# Antes de vincular la configuración no tiene IP y sigue siendo válida.
ROLE=notebook PEER="" SIDE=left
save_config
load_config || fail "no acepta configuración sin IP"
write_lan_mouse_config
! grep -q clients "$LM_CONF" || fail "cliente sin IP"

# Unidades de systemd: se generan y systemd las acepta.
mkdir -p "$UNIT_DIR"
write_units
grep -q '^ExecStopPost=.*audio-cleanup' "$UNIT_DIR/stations-daemon.service" || fail "falta la limpieza"
if [[ -x $ROOT/target/release/stationsd ]]; then
  systemd-analyze --user verify "$UNIT_DIR"/stations-{daemon,link}.service || fail "unidades inválidas"
fi

# La salida de audio se guarda y por defecto es la PC.
ROLE=pc PEER="" SIDE=left
save_config
load_config && [[ $OUTPUT == pc ]] || fail "salida por defecto"
cmd_output notebook
load_config && [[ $OUTPUT == notebook ]] || fail "no guarda la salida"

# Estado sin daemon.
XDG_RUNTIME_DIR=$tmp/run cmd_state | grep -qx 'daemon=down' || fail "estado sin daemon"

echo "OK"
