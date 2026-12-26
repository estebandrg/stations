# shellcheck shell=bash
# Funciones de stations. Se carga con source desde bin/stations.

CONFIG_HOME=${XDG_CONFIG_HOME:-$HOME/.config}
DIR=$CONFIG_HOME/stations
CONF=$DIR/config
LM_DIR=$CONFIG_HOME/lan-mouse
LM_CONF=$LM_DIR/config.toml
LM_CERT=$LM_DIR/lan-mouse.pem
UNIT_DIR=$CONFIG_HOME/systemd/user

PULSE_PORT=4713      # audio, solo en 127.0.0.1
FWD_AUDIO=24713      # notebook -> audio de la PC
FWD_MIC=24714        # PC -> micrófono de la notebook
SSH_PORT=4714        # sshd propio de la PC
LINK_PORT=4715       # daemon de la PC, solo en 127.0.0.1
FWD_LINK=24715       # notebook -> daemon de la PC
BEACON_PORT=4716     # anuncio si cambia la IP
PAIR_PORT=4243
KVM_PORT=4242

SINK=pc_parlantes            # salida virtual en la notebook
PC_SINK=notebook_parlantes   # salida virtual en la PC
TUNNEL=stations_tunel
SOURCE=mic_notebook

die() { echo "Error: $*" >&2; exit 1; }
ok() { echo "  ✔ $*"; }
bad() { echo "  ✘ $*"; }

valid_ip() {
  local IFS=. p
  [[ $1 =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]] || return 1
  for p in $1; do ((10#$p <= 255)) || return 1; done
}

# --- configuración ---------------------------------------------------------

load_config() {
  [[ -f $CONF ]] || return 1
  ROLE="" PEER="" SIDE=right KVM=on AUDIO=on MIC=on CLIP=on NOTIFY=on OUTPUT=pc
  local k v
  while IFS='=' read -r k v; do
    case $k in
      ROLE | PEER | SIDE | KVM | AUDIO | MIC | CLIP | NOTIFY | OUTPUT) printf -v "$k" '%s' "$v" ;;
    esac
  done <"$CONF"
  # PEER queda vacío hasta vincular.
  [[ $ROLE == pc || $ROLE == notebook ]] && { [[ -z $PEER ]] || valid_ip "$PEER"; }
}

save_config() {
  mkdir -p "$DIR"
  printf '%s=%s\n' ROLE "$ROLE" PEER "$PEER" SIDE "$SIDE" \
    KVM "$KVM" AUDIO "$AUDIO" MIC "$MIC" CLIP "$CLIP" NOTIFY "$NOTIFY" \
    OUTPUT "${OUTPUT:-pc}" >"$CONF"
}

opposite() {
  case $1 in
    left) echo right ;;
    right) echo left ;;
    top) echo bottom ;;
    bottom) echo top ;;
  esac
}

cmd_setup() { # rol, lado, IP de la otra (opcional: al vincular se busca sola)
  [[ ${1:-} == pc || ${1:-} == notebook ]] || die "rol: pc o notebook"
  [[ ${2:-} =~ ^(left|right|top|bottom)$ ]] || die "lado: left, right, top o bottom"
  [[ -z ${3:-} ]] || valid_ip "$3" || die "IP no válida"
  load_config || { PEER="" KVM=on AUDIO=on MIC=on CLIP=on NOTIFY=on OUTPUT=pc; }
  ROLE=$1 SIDE=$2 PEER=${3:-$PEER}
  save_config
  write_lan_mouse_config
  write_units
  # Sin vincular no hay nada que levantar todavía.
  if [[ -f $DIR/peer_fingerprint ]]; then apply_services; fi
}

cmd_output() { # pc|notebook: por dónde suenan las dos
  [[ ${1:-} == pc || ${1:-} == notebook ]] || die "salida: pc o notebook"
  load_config || die "Primero configurá: stations setup"
  OUTPUT=$1
  save_config
}

set_peer() { # la IP cambió; lo llama el daemon, que no se reinicia a sí mismo
  valid_ip "${1:-}" || die "IP no válida"
  load_config || die "sin configuración"
  PEER=$1
  save_config
  write_lan_mouse_config
  write_units
  systemctl --user daemon-reload
  if [[ $KVM == on ]]; then systemctl --user restart stations-kvm.service; fi
  systemctl --user restart stations-link.service
}

# --- lan-mouse y systemd ---------------------------------------------------

write_lan_mouse_config() {
  mkdir -p "$LM_DIR"
  if [[ -f $LM_CONF ]] && ! grep -q '^# generado por stations' "$LM_CONF"; then
    cp "$LM_CONF" "$LM_CONF.antes-de-stations"
  fi
  {
    echo "# generado por stations; se sobrescribe"
    echo "port = $KVM_PORT"
    if [[ -f $DIR/peer_fingerprint ]]; then
      printf '\n[authorized_fingerprints]\n"%s" = "stations"\n' "$(<"$DIR/peer_fingerprint")"
    fi
    [[ -z $PEER ]] ||
      printf '\n[[clients]]\nposition = "%s"\nips = ["%s"]\nactivate_on_startup = true\n' "$SIDE" "$PEER"
  } >"$LM_CONF"
}

unit() { # nombre, descripción, comando
  cat >"$UNIT_DIR/$1.service" <<UNIT
[Unit]
Description=$2
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=$3
Restart=always
RestartSec=3

[Install]
WantedBy=graphical-session.target
UNIT
}

write_units() {
  mkdir -p "$UNIT_DIR"
  local self="\"$ROOT/bin/stations\""
  unit stations-kvm "stations: teclado y mouse (lan-mouse)" "/usr/bin/lan-mouse daemon"
  unit stations-daemon "stations: daemon" "\"$ROOT/target/release/stationsd\""
  sed -i "/^ExecStart=/a Environment=\"STATIONS_BACKEND=$ROOT/bin/stations\"\nExecStopPost=$self audio-cleanup" \
    "$UNIT_DIR/stations-daemon.service"
  if [[ $ROLE == pc ]]; then
    write_sshd_config
    unit stations-link "stations: sshd del túnel" "/usr/bin/sshd -D -e -f \"$DIR/sshd_config\""
  else
    unit stations-link "stations: túnel a la PC" "$self tunnel"
  fi
}

make_keys() {
  mkdir -p "$DIR"
  chmod 700 "$DIR"
  [[ -f $DIR/key ]] || ssh-keygen -q -t ed25519 -N '' -C stations -f "$DIR/key"
}

write_sshd_config() {
  make_keys
  touch "$DIR/authorized_keys"
  chmod 600 "$DIR/authorized_keys"
  cat >"$DIR/sshd_config" <<CFG
Port $SSH_PORT
HostKey "$DIR/key"
AuthorizedKeysFile "$DIR/authorized_keys"
AllowUsers $(id -un)
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
PidFile none
AllowTcpForwarding yes
PermitOpen 127.0.0.1:$PULSE_PORT 127.0.0.1:$LINK_PORT
PermitListen 127.0.0.1:$FWD_MIC
AllowStreamLocalForwarding no
AllowAgentForwarding no
X11Forwarding no
PermitTTY no
ForceCommand /usr/bin/false
ClientAliveInterval 5
ClientAliveCountMax 3
CFG
}

cmd_tunnel() {
  load_config || die "sin configuración"
  [[ -f $DIR/peer_user && -f $DIR/known_hosts ]] || die "sin vincular"
  exec ssh -F none -N -p "$SSH_PORT" -i "$DIR/key" \
    -o IdentitiesOnly=yes -o BatchMode=yes -o ExitOnForwardFailure=yes \
    -o StrictHostKeyChecking=yes -o HostKeyAlias=stations-pc \
    -o "UserKnownHostsFile=\"$DIR/known_hosts\"" \
    -o ServerAliveInterval=5 -o ServerAliveCountMax=3 \
    -L "127.0.0.1:$FWD_AUDIO:127.0.0.1:$PULSE_PORT" \
    -L "127.0.0.1:$FWD_LINK:127.0.0.1:$LINK_PORT" \
    -R "127.0.0.1:$FWD_MIC:127.0.0.1:$PULSE_PORT" \
    "$(<"$DIR/peer_user")@$PEER"
}

apply_services() {
  systemctl --user daemon-reload
  if [[ $KVM == on ]]; then
    systemctl --user enable stations-kvm.service
    systemctl --user restart stations-kvm.service
  else
    systemctl --user disable --now stations-kvm.service
  fi
  systemctl --user enable stations-daemon.service stations-link.service
  systemctl --user restart stations-daemon.service stations-link.service
}

# --- audio -----------------------------------------------------------------

module_ids() { # módulo, texto que deben contener sus argumentos
  pactl list short modules | awk -F'\t' -v m="$1" -v a="$2" '$2 == m && index($3, a) { print $1 }'
}

unload() {
  local id
  for id in $(module_ids "$1" "$2"); do pactl unload-module "$id" || true; done
}

server_off() { unload module-native-protocol-tcp "port=$PULSE_PORT"; }

tunnel_off() { unload "module-tunnel-$1" "$1_name=$2"; }

audio_cleanup() {
  server_off
  tunnel_off source "$SOURCE"
  unload module-loopback "sink=$TUNNEL"
  tunnel_off sink "$TUNNEL"
  tunnel_off sink "$SINK"
  unload module-null-sink "sink_name=$SINK"
  unload module-null-sink "sink_name=$PC_SINK"
}

# --- acciones --------------------------------------------------------------

set_feature() { # kvm|audio|mic, on|off
  case $1 in
    kvm) KVM=$2 ;;
    audio) AUDIO=$2 ;;
    mic) MIC=$2 ;;
    clip) CLIP=$2 ;;
    notify) NOTIFY=$2 ;;
    *) die "elegí kvm, audio, mic, clip o notify" ;;
  esac
  save_config
  if [[ $1 == kvm ]]; then
    if [[ $2 == on ]]; then
      systemctl --user enable --now stations-kvm.service
    else
      systemctl --user disable --now stations-kvm.service
    fi
  fi
  echo "$1: $2"
}

active() { systemctl --user is-active --quiet "$1" 2>/dev/null; }

# El estado lo publica el daemon; si no corre, se informa lo que se sabe.
cmd_state() {
  load_config || { echo "configured=no"; return 0; }
  local file=${XDG_RUNTIME_DIR:-/tmp}/stations/state
  if [[ -f $file ]] && (($(date +%s) - $(stat -c %Y "$file") < 20)); then
    cat "$file"
    return 0
  fi
  local paired=no flag
  echo "output=$OUTPUT"
  [[ -f $DIR/peer_fingerprint ]] && paired=yes
  printf '%s\n' configured=yes "role=$ROLE" "peer=$PEER" "side=$SIDE" "paired=$paired" \
    peer_up=down link=down daemon=down
  for flag in KVM AUDIO MIC CLIP NOTIFY; do
    if [[ ${!flag} == off ]]; then echo "${flag,,}=off"; else echo "${flag,,}=down"; fi
  done
}

cmd_status() {
  local k v
  while IFS='=' read -r k v; do printf '  %-11s %s\n' "$k" "$v"; done < <(cmd_state)
}

cmd_doctor() {
  load_config || die "Primero corré: stations setup"
  local c s
  for c in lan-mouse pactl ssh sshd openssl python3 wl-copy busctl notify-send; do
    if command -v "$c" >/dev/null; then ok "$c instalado"; else bad "falta $c"; fi
  done
  if [[ -f $DIR/peer_fingerprint ]]; then ok "vinculado"; else bad "sin vincular"; fi
  for s in stations-kvm stations-daemon stations-link; do
    if active "$s"; then
      ok "$s activo"
    else
      bad "$s inactivo"
      journalctl --user -u "$s" -n 5 --no-pager 2>/dev/null || true
    fi
  done
  if systemctl is-active --quiet ufw firewalld; then
    echo "  ! Hay un firewall activo: permití UDP $KVM_PORT y $BEACON_PORT y, en la PC, TCP $SSH_PORT y TCP+UDP $PAIR_PORT."
  fi
}

own_fingerprint() {
  local i
  if [[ ! -f $LM_CERT ]]; then
    # lan-mouse crea el certificado al arrancar.
    systemctl --user start stations-kvm.service
    for i in {1..20}; do [[ -s $LM_CERT ]] && break; sleep 0.5; done
    if [[ $KVM == off ]]; then systemctl --user stop stations-kvm.service; fi
  fi
  [[ -s $LM_CERT ]] || die "lan-mouse no generó su certificado ($LM_CERT)"
  openssl x509 -in "$LM_CERT" -noout -fingerprint -sha256 | cut -d= -f2 | tr 'A-F' 'a-f'
}

cmd_pair() {
  load_config || die "Primero corré: stations setup"
  make_keys
  local mode=connect out ip fp key user side code answer=""
  [[ $ROLE != pc ]] || mode=listen
  write_lan_mouse_config
  write_units
  systemctl --user daemon-reload
  fp=$(own_fingerprint)
  out=$(python3 "$ROOT/lib/pair.py" "$mode" "$PAIR_PORT" "$SIDE" "$fp" \
    "$(cut -d' ' -f1,2 "$DIR/key.pub")" "$(id -un)" "$PEER") || return 1
  { read -r ip; read -r fp; read -r key; read -r user; read -r side; read -r code; } <<<"$out"

  echo "code $code"
  echo "¿La otra máquina muestra el mismo código? Escribí «si»." >&2
  read -r answer || true
  [[ $answer == si ]] || { echo "Vinculación cancelada." >&2; return 1; }

  PEER=$ip
  # El lado lo decide la PC; la notebook usa el opuesto.
  [[ $ROLE == pc ]] || SIDE=$(opposite "$side")
  save_config
  echo "$fp" >"$DIR/peer_fingerprint"
  if [[ $ROLE == pc ]]; then
    echo "restrict,port-forwarding $key" >"$DIR/authorized_keys"
  else
    echo "stations-pc $key" >"$DIR/known_hosts"
    echo "$user" >"$DIR/peer_user"
  fi
  write_lan_mouse_config
  apply_services
  echo "ok"
}

cmd_uninstall() {
  if [[ ${1:-} != --yes ]]; then
    local answer=""
    read -rp "¿Quitar los servicios y la configuración de stations? [si/N] " answer || true
    [[ $answer == si ]] || return 1
  fi
  load_config || true
  local s
  for s in stations-daemon stations-kvm stations-link; do
    systemctl --user disable --now "$s.service" 2>/dev/null || true
    rm -f "$UNIT_DIR/$s.service"
  done
  systemctl --user daemon-reload
  audio_cleanup
  if grep -q '^# generado por stations' "$LM_CONF" 2>/dev/null; then
    rm -f "$LM_CONF"
    [[ ! -f $LM_CONF.antes-de-stations ]] || mv "$LM_CONF.antes-de-stations" "$LM_CONF"
  fi
  rm -rf "$DIR"
  rm -f "$HOME/.local/bin/stations"
  if command -v ryoku >/dev/null; then ryoku plugin remove stations >/dev/null 2>&1 || true; fi
  echo "Listo. Los paquetes instalados quedan."
}
