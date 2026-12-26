# stations

Dos máquinas, un escritorio. Manejá una notebook con el teclado y mouse de tu PC,
y compartí audio, micrófono, portapapeles y notificaciones entre las dos.

```
 ◆ stations  dos máquinas, un escritorio             ● 192.168.1.20
╭───────────────╮                                  ╭───────────────╮
│               │  ●───── teclado y mouse ───────▶ │               │
│       ▣       │ ◀─────────── audio ───────────●  │       ▤       │
│      PC       │ ◀───────── micrófono ─────────●  │   Notebook    │
│ esta máquina  │ ◀●─────── portapapeles ────────▶ │               │
│               │ ◀─────── notificaciones ──────●  │               │
╰───────────────╯                                  ╰───────────────╯
╭ Controles ───────────────────────────────────────────────────────╮
│  ▌ Teclado y mouse     ━━●   funcionando                         │
│    Audio               ━━●   funcionando                         │
│    Micrófono           ━━●   funcionando                         │
│    Portapapeles        ━━●   funcionando                         │
│    Notificaciones      ━━●   funcionando                         │
│    Salida de audio     ‹ PC ›                                    │
╰──────────────────────────────────────────────────────────────────╯
␣ on/off  s salida  v vincular  c config  d diag  u quitar  q salir
```

## Qué comparte

| Qué | Cómo |
| --- | --- |
| Teclado y mouse | la PC controla la notebook |
| Audio | las dos suenan por la PC o por la notebook, a elección |
| Volumen y silencio | uno solo, el de la máquina que suena |
| Micrófono | la PC usa el de la notebook |
| Portapapeles | texto e imágenes PNG, en los dos sentidos |
| Notificaciones | las de la notebook aparecen en la PC |

## Requisitos

- Dos equipos con Arch Linux, Hyprland y PipeWire, en la misma red local.
- El teclado y el mouse conectados a la **PC**.
- [Ryoku](https://ryoku.dev) es opcional: sin él no se instala el widget.

## Instalación

En las **dos** máquinas, desde una terminal de la sesión gráfica y sin `sudo`:

```bash
git clone https://github.com/estebandrg/stations.git
cd stations
./install.sh
```

El script instala las dependencias con `pacman` (pide la contraseña), compila,
deja el comando en `~/.local/bin/stations` e instala el widget de Ryoku.

No muevas ni borres la carpeta: los servicios se ejecutan desde ahí.

## Primera vez: vincular

1. Abrí `stations` en las dos. El rol se propone solo (con batería, `notebook`);
   en la PC elegí de qué lado está la notebook. Enter.
2. Se buscan solas en la red. No hace falta saber las IP.
3. Si el código coincide en las dos pantallas, apretá `s` en ambas.

Listo: los servicios arrancan solos en cada inicio de sesión.

## Uso diario

No hace falta tener `stations` abierto. Para ver el estado o cambiar algo:

| Tecla | Acción |
| --- | --- |
| `↑` `↓` | elegir |
| `espacio` | activar o desactivar |
| `s` | cambiar la salida de audio |
| `v` | vincular de nuevo |
| `c` | cambiar rol o lado |
| `d` | diagnóstico |
| `u` | desinstalar |
| `q` | salir |

Desde la terminal:

```bash
stations status
stations output notebook     # pc | notebook
stations off clip            # on|off  kvm | audio | mic | clip | notify
stations doctor
```

El widget de Ryoku muestra el estado, cambia la salida y activa o desactiva cada
función con un clic. Se instala como widget de escritorio; también admite popout
y barra (QS Bar o Karuma).

### Cosas para saber

- **Para que algo funcione, tiene que estar activado en las dos máquinas.**
- **Mouse trabado en la otra pantalla:** Ctrl+Shift+Super+Alt (lado izquierdo).
- **Salida de audio:** se cambia desde cualquiera y vale para las dos. Si al
  reconectar no coinciden, manda la PC.
- **Auriculares:** suena todo por la salida por defecto de la máquina elegida;
  al conectarlos o desconectarlos se ajusta en unos segundos.
- **Salidas virtuales:** la máquina que no suena muestra `pc_parlantes` o
  `notebook_parlantes`. No elijas ni toques `stations_tunel`.
- **Eco:** si las máquinas están cerca y suena por la PC, usá auriculares.

## Actualizar

En las dos, para que tengan la misma versión:

```bash
cd stations && git pull && ./install.sh
```

No hace falta volver a vincular.

## Problemas

Empezá por `stations doctor` en las dos máquinas.

| Síntoma | Qué revisar |
| --- | --- |
| No se encuentran al vincular | misma red; que el router no bloquee la difusión. Alternativa: `stations setup notebook left IP_DE_LA_PC` y vincular |
| `sin conexión` | la otra máquina encendida y con sesión iniciada |
| El mouse no pasa a la otra pantalla | el lado elegido en la PC; `journalctl --user -u stations-kvm` |
| Sin audio | salida elegida (`s`), volumen compartido; `journalctl --user -u stations-daemon` |
| Hay un firewall | abrir los puertos de la tabla de abajo |

## Cómo funciona

- `stationsd` (en las dos) maneja el audio, levanta los servicios caídos, avisa
  los cortes y comparte volumen, portapapeles y notificaciones.
- [lan-mouse](https://github.com/feschber/lan-mouse) lleva teclado y mouse,
  cifrado.
- Lo demás viaja por un túnel SSH con un `sshd` propio del usuario, solo con
  clave. No usa ni modifica el SSH del sistema.
- Si cambia una IP, las máquinas se reencuentran con un anuncio firmado (tienen
  que tener la hora en orden).

| Puerto | Uso | Abierto en |
| --- | --- | --- |
| UDP 4242 | teclado y mouse | las dos |
| UDP 4716 | reencuentro si cambia la IP | las dos |
| TCP 4714 | túnel SSH | PC |
| TCP y UDP 4243 | vinculación (solo mientras dura) | PC |
| TCP 4713, 4715 | audio y daemon | solo `127.0.0.1` |

Archivos en cada máquina: `~/.config/stations/`, `~/.config/lan-mouse/config.toml`
(si ya tenías uno, queda como `.antes-de-stations`) y las unidades
`stations-*.service` en `~/.config/systemd/user/`.

## Privacidad y límites

- El portapapeles omite lo que un gestor de contraseñas marca como secreto. Lo
  que no venga marcado viaja y queda en el historial de la otra máquina.
- Las notificaciones de la notebook se ven en la pantalla de la PC, sin botones
  de acción.
- Los puertos de `127.0.0.1` son accesibles para otros usuarios del mismo equipo:
  está pensado para equipos de un solo usuario.
- El estado de teclado y mouse indica que lan-mouse está corriendo, no que la
  otra máquina lo reciba.

## Desinstalar

Tecla `u`, o `stations uninstall`, en cada máquina. Quita servicios, claves,
configuración y widget; los paquetes instalados quedan.

## Desarrollo

```bash
cargo test                                     # interfaz y daemon
tests/test.sh                                  # scripts y vinculación
cargo build --release && tests/daemons.sh      # dos daemons, escritorio simulado
```

| Carpeta | Contenido |
| --- | --- |
| `src/` | interfaz (ratatui) y `src/bin/stationsd/`, el daemon |
| `bin/`, `lib/` | comando `stations`, servicios y vinculación |
| `ryoku/stations/` | plugin de Ryoku |

## Licencia

[MIT](LICENSE)
