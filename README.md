# stations

Dos máquinas, un escritorio. Desde una PC y una notebook con Arch, Hyprland,
PipeWire y Ryoku:

| Qué | Sentido |
| --- | --- |
| Teclado y mouse | la PC controla la notebook |
| Audio | las dos suenan por la PC o por la notebook, a elección |
| Volumen y silencio | uno solo, el de la máquina que suena, desde cualquiera |
| Micrófono | la PC usa el de la notebook |
| Portapapeles (texto e imágenes PNG) | en los dos |
| Notificaciones | las de la notebook aparecen en la PC |

## Instalación

En las dos máquinas, dentro de la sesión gráfica:

    git clone <este repo> && cd stations
    ./install.sh

Dejá la carpeta donde la clonaste: los servicios se ejecutan desde ahí. Para
actualizar, `git pull && ./install.sh` en las dos.

## Vincular (una sola vez)

1. Abrí `stations` en las dos. El rol se propone solo (con batería, `notebook`);
   en la PC elegí de qué lado está la notebook. Enter.
2. Se buscan en la red local. No hace falta saber las IP.
3. Confirmá en las dos (`s`) que el código coincide.

Para repetirlo, tecla `v` en las dos. Si la red bloquea la difusión:
`stations setup notebook left IP_DE_LA_PC`.

## Uso

    stations                      # interfaz
    stations status
    stations off clip             # kvm | audio | mic | clip | notify
    stations doctor

- Cada función necesita estar activada en las dos máquinas.
- El volumen se sincroniza junto con el audio, mientras la notebook use la salida
  virtual (`pc_parlantes` o `notebook_parlantes`). No toques `stations_tunel`.
- Salida de audio: tecla `s`, el widget o `stations output pc|notebook`. Cambia en
  las dos; al reconectar manda lo que diga la PC.
- Widget de Ryoku: `install.sh` instala el plugin `stations`, como widget de
  escritorio. También sirve de popout y en la barra (QS Bar o Karuma).
- Si el mouse queda trabado: Ctrl+Shift+Super+Alt (lado izquierdo).
- Si la notebook está cerca, usá auriculares en la PC para evitar eco.

## Cómo funciona

- `stationsd` (en las dos) mantiene el audio, levanta los servicios caídos, avisa
  cortes y comparte portapapeles y notificaciones.
- [lan-mouse](https://github.com/feschber/lan-mouse) lleva teclado y mouse
  (cifrado, UDP 4242).
- Todo lo demás viaja por un túnel SSH (TCP 4714) con un `sshd` propio del
  usuario, solo con clave. Audio (4713) y daemon (4715) escuchan en `127.0.0.1`.
- Si cambia una IP, se reencuentran con un anuncio firmado (UDP 4716). Ambas
  tienen que estar en la misma red local y con la hora en orden.

## Tener en cuenta

- El portapapeles omite lo que un gestor de contraseñas marca como secreto. Lo
  que no venga marcado viaja y queda en el historial de la otra máquina.
- Las notificaciones de la notebook se ven en la pantalla de la PC, sin botones.
- Los puertos en `127.0.0.1` son accesibles para otros usuarios de la misma
  máquina: pensado para equipos de un solo usuario.
- El estado de teclado y mouse indica que lan-mouse está corriendo, no que la
  otra máquina lo reciba.

## Desarrollo

    cargo test
    tests/test.sh
    cargo build --release && tests/daemons.sh
