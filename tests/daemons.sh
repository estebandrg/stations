#!/usr/bin/env bash
# Dos daemons (PC y notebook) conectados entre sí en esta máquina, con los
# programas del escritorio simulados: no toca portapapeles, audio ni servicios.
set -euo pipefail

ROOT=$(dirname "$(dirname "$(readlink -f "$0")")")
daemon=$ROOT/target/release/stationsd
[[ -x $daemon ]] || { echo "compilá primero: cargo build --release" >&2; exit 1; }
tmp=$(mktemp -d)
pids=()
cleanup() {
  local p
  for p in "${pids[@]}"; do kill -- "-$p" 2>/dev/null || true; done
  rm -rf "$tmp"
}
trap cleanup EXIT
fail() { echo "FALLA: $*" >&2; cat "$tmp"/*/log >&2; exit 1; }

fake() { # máquina, programa, cuerpo
  printf '#!/usr/bin/env bash\nD=%q\n%s\n' "$tmp/$1" "$3" >"$tmp/$1/bin/$2"
  chmod +x "$tmp/$1/bin/$2"
}

for m in pc notebook; do
  mkdir -p "$tmp/$m/bin" "$tmp/$m/config/stations" "$tmp/$m/run"
  printf 'ROLE=%s\nPEER=127.0.0.1\n' "$m" >"$tmp/$m/config/stations/config"
  echo inicial >"$tmp/$m/clip"
  : >"$tmp/$m/dbus" >"$tmp/$m/shown"
  fake $m wl-paste 'case $1 in
  --watch) last=; while sleep 0.2; do now=$(cksum <"$D/clip"); [[ $now == "$last" ]] || echo data; last=$now; done ;;
  --list-types) echo "text/plain;charset=utf-8"; [[ ! -f $D/secret ]] || echo x-kde-passwordManagerHint ;;
  *) cat "$D/clip" ;;
esac'
  fake $m wl-copy 'cat >"$D/clip"'
  fake $m busctl 'exec tail -n +1 -f "$D/dbus"'
  fake $m notify-send 'printf "%s|" "$@" >>"$D/shown"; echo >>"$D/shown"'
  fake $m pactl 'true'
  fake $m systemctl 'true'
done

for m in pc notebook; do
  PATH="$tmp/$m/bin:$PATH" XDG_CONFIG_HOME="$tmp/$m/config" XDG_RUNTIME_DIR="$tmp/$m/run" \
    STATIONS_LINK_PORT=47150 STATIONS_FORWARD_PORT=47150 setsid "$daemon" >"$tmp/$m/log" 2>&1 &
  pids+=($!)
done

wait_for() { # descripción, comando
  local what=$1 i
  shift
  for i in {1..60}; do "$@" && return 0; sleep 0.25; done
  fail "$what"
}
is() { [[ $(cat "$1" 2>/dev/null) == "$2" ]]; }
state() { grep -qx "$2" "$tmp/$1/run/stations/state" 2>/dev/null; }

wait_for "no se conectaron" state pc link=ok
wait_for "no se conectaron" state notebook link=ok
sleep 1
is "$tmp/pc/clip" inicial || fail "envió lo que ya había al arrancar"

echo "desde la notebook ñ" >"$tmp/notebook/clip"
wait_for "portapapeles notebook -> pc" is "$tmp/pc/clip" "desde la notebook ñ"
echo "desde la pc" >"$tmp/pc/clip"
wait_for "portapapeles pc -> notebook" is "$tmp/notebook/clip" "desde la pc"

touch "$tmp/pc/secret"
echo "clave-secreta" >"$tmp/pc/clip"
sleep 1.5
is "$tmp/notebook/clip" "desde la pc" || fail "compartió una contraseña"

echo '{"member":"Notify","payload":{"data":["Chat",0,"","-hola","mundo",[],{},-1]}}' >>"$tmp/notebook/dbus"
wait_for "notificación" grep -qF -- 'notebook · Chat|--urgency|normal|--|-hola|mundo|' "$tmp/pc/shown"

# Si se cae la notebook, la PC lo refleja.
kill -- "-${pids[1]}"
wait_for "no detectó el corte" state pc link=down

echo "OK"
