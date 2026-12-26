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
  echo "100 no" >"$tmp/$m/volume"
  : >"$tmp/$m/dbus" >"$tmp/$m/shown"
  fake $m wl-paste 'case $1 in
  --watch) last=; while sleep 0.2; do now=$(cksum <"$D/clip"); [[ $now == "$last" ]] || echo data; last=$now; done ;;
  --list-types) echo "text/plain;charset=utf-8"; [[ ! -f $D/secret ]] || echo x-kde-passwordManagerHint ;;
  *) cat "$D/clip" ;;
esac'
  fake $m wl-copy 'cat >"$D/clip"'
  fake $m busctl 'exec tail -n +1 -f "$D/dbus"'
  fake $m notify-send 'printf "%s|" "$@" >>"$D/shown"; echo >>"$D/shown"'
  : >"$tmp/$m/modules" >"$tmp/$m/events"
  fake $m pactl 'read -r vol mute <"$D/volume"
changed() { echo "$1 $2" >"$D/volume"; echo "Event '"'"'change'"'"' on sink #1" >>"$D/events"; }
case $1 in
  get-default-sink) echo auriculares ;;
  list) case "$2 $3" in
    "sink-inputs ") printf "Sink Input #7\n\tSink: %s\n\t\tmedia.name = \"Tunnel for x\"\n" "$(cat "$D/stream" 2>/dev/null || echo 52)" ;;
    "short sinks") printf "52\tparlantes\n90\tauriculares\n" ;;
    *) cat "$D/modules" ;;
    esac ;;
  move-sink-input) echo "$3" >"$D/stream" ;;
  load-module) shift; name=$1; shift; printf "%s\t%s\t%s\t\n" "$RANDOM" "$name" "$*" >>"$D/modules" ;;
  unload-module) sed -i "/^$2\t/d" "$D/modules" ;;
  get-sink-volume) echo "Volume: front-left: 0 / $vol% / 0 dB" ;;
  get-sink-mute) echo "Mute: $mute" ;;
  set-sink-volume) [[ $2 == stations_tunel ]] || changed "${3%\%}" "$mute" ;;
  set-sink-mute) [[ $2 == stations_tunel ]] || changed "$vol" "$([[ $3 == 1 ]] && echo yes || echo no)" ;;
  subscribe) exec tail -n0 -f "$D/events" ;;
esac'
  fake $m systemctl 'true'
done

echo "40 no" >"$tmp/pc/volume"

# Lo que el daemon llama para guardar la salida que le pide la otra máquina.
for m in pc notebook; do
  fake $m stations '[[ $1 == output ]] && sed -i "/^OUTPUT=/d" "$D/config/stations/config" && echo "OUTPUT=$2" >>"$D/config/stations/config"'
done

for m in pc notebook; do
  PATH="$tmp/$m/bin:$PATH" XDG_CONFIG_HOME="$tmp/$m/config" XDG_RUNTIME_DIR="$tmp/$m/run" \
    STATIONS_BACKEND="$tmp/$m/bin/stations" STATIONS_LINK_PORT=47150 STATIONS_FORWARD_PORT=47150 setsid "$daemon" >"$tmp/$m/log" 2>&1 &
  pids+=($!)
done

wait_for() { # descripción, comando
  local what=$1 i
  shift
  for i in {1..80}; do "$@" && return 0; sleep 0.25; done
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

# Volumen: al conectar manda la PC y después se sigue en los dos sentidos.
turn() { # máquina, volumen, silencio
  echo "$2 $3" >"$tmp/$1/volume"
  echo "Event 'change' on sink #1" >>"$tmp/$1/events"
}
wait_for "no creó la salida virtual" grep -q module-null-sink "$tmp/notebook/modules"
wait_for "no la conectó al túnel" grep -q module-loopback "$tmp/notebook/modules"
wait_for "volumen inicial" is "$tmp/notebook/volume" "40 no"
is "$tmp/pc/volume" "40 no" || fail "la notebook pisó el volumen de la PC"
turn notebook 65 no
wait_for "volumen notebook -> pc" is "$tmp/pc/volume" "65 no"
turn pc 20 yes
wait_for "silencio pc -> notebook" is "$tmp/notebook/volume" "20 yes"
sleep 1
is "$tmp/pc/volume" "20 yes" || fail "el volumen rebotó"

wait_for "el audio remoto no siguió a la salida por defecto" is "$tmp/pc/stream" 90

# Cambiar la salida desde la notebook la cambia en las dos y da vuelta el audio.
has() { grep -q -- "$2" "$tmp/$1/modules"; }
hasnt() { ! has "$@"; }
echo "OUTPUT=notebook" >>"$tmp/notebook/config/stations/config"
wait_for "la PC no se enteró" grep -qx OUTPUT=notebook "$tmp/pc/config/stations/config"
wait_for "la PC no envía" has pc sink_name=notebook_parlantes
wait_for "la notebook sigue enviando" hasnt notebook module-loopback
wait_for "la notebook no recibe" has notebook module-native-protocol-tcp
wait_for "la PC sigue recibiendo" hasnt pc module-native-protocol-tcp
wait_for "volumen de la nueva salida" is "$tmp/pc/volume" "20 yes"
turn pc 55 no
wait_for "volumen pc -> notebook" is "$tmp/notebook/volume" "55 no"

# Y de vuelta desde la PC.
sed -i 's/^OUTPUT=.*/OUTPUT=pc/' "$tmp/pc/config/stations/config"
wait_for "no volvió la salida" grep -qx OUTPUT=pc "$tmp/notebook/config/stations/config"
wait_for "la notebook no retomó" has notebook module-loopback
wait_for "la PC no dejó de enviar" hasnt pc module-loopback

# Si se cae la notebook, la PC lo refleja.
kill -- "-${pids[1]}"
wait_for "no detectó el corte" state pc link=down

echo "OK"
