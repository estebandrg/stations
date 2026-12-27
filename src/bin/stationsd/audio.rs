//! Módulos de PipeWire. El servidor escucha solo en 127.0.0.1; lo remoto llega
//! por el túnel SSH.

use crate::config::{Config, Role};
use crate::link::Peer;
use crate::system;

const PULSE_PORT: u16 = 4713;
const FWD_AUDIO: u16 = 24713;
const FWD_MIC: u16 = 24714;
pub const SOURCE: &str = "mic_notebook";
/// Túnel real detrás de la salida virtual, siempre al 100%.
const TUNNEL: &str = "stations_tunel";
/// Colchón del túnel de salida. Con los 200 ms por defecto, los saltos de la
/// Wi-Fi lo vacían y el sonido se entrecorta.
const TUNNEL_LATENCY: &str = "latency_msec=500";

/// Salida virtual de la máquina que envía: representa a los parlantes de la otra.
pub fn front(role: Role) -> &'static str {
    match role {
        Role::Pc => "notebook_parlantes",
        Role::Notebook => "pc_parlantes",
    }
}

/// Ids de los módulos cargados con ese nombre y ese argumento.
pub fn module_ids(list: &str, module: &str, argument: &str) -> Vec<String> {
    list.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let (id, name, args) = (fields.next()?, fields.next()?, fields.next()?);
            (name == module && args.split_whitespace().any(|a| a == argument))
                .then(|| id.to_string())
        })
        .collect()
}

fn modules() -> Option<String> {
    system::output("pactl", &["list", "short", "modules"])
}

fn unload(list: &str, module: &str, argument: &str) {
    for id in module_ids(list, module, argument) {
        system::succeeds("pactl", &["unload-module", &id]);
    }
}

fn server(list: &str, wanted: bool) {
    let port = format!("port={PULSE_PORT}");
    if !wanted {
        unload(list, "module-native-protocol-tcp", &port);
    } else if module_ids(list, "module-native-protocol-tcp", &port).is_empty() {
        let args = [
            "load-module",
            "module-native-protocol-tcp",
            "listen=127.0.0.1",
            &port,
        ];
        system::succeeds("pactl", &args);
    }
}

fn load(list: &str, module: &str, argument: &str, others: &[&str]) -> bool {
    if !module_ids(list, module, argument).is_empty() {
        return false;
    }
    let mut args = vec!["load-module", module, argument];
    args.extend(others);
    system::succeeds("pactl", &args)
}

/// Por el túnel SSH el puerto puede estar abierto sin nadie detrás.
fn alive(port: u16) -> bool {
    let server = format!("--server=tcp:127.0.0.1:{port}");
    system::succeeds("timeout", &["3", "pactl", &server, "info"])
}

fn microphone(list: &str, wanted: bool) {
    let argument = format!("source_name={SOURCE}");
    if !wanted || !alive(FWD_MIC) {
        unload(list, "module-tunnel-source", &argument);
        return;
    }
    let server = format!("server=tcp:127.0.0.1:{FWD_MIC}");
    if load(list, "module-tunnel-source", &argument, &[&server]) {
        std::thread::sleep(std::time::Duration::from_secs(1));
        system::succeeds("pactl", &["set-default-source", SOURCE]);
    }
}

/// En la máquina que no suena: una salida virtual cuyo volumen solo es el número
/// sincronizado, y su sonido pasa sin atenuar al túnel hacia la otra.
fn speakers(list: &str, role: Role, wanted: bool) {
    let sink = front(role);
    let port = match role {
        Role::Pc => FWD_MIC, // el mismo reenvío que usa el micrófono
        Role::Notebook => FWD_AUDIO,
    };
    let virtual_sink = format!("sink_name={sink}");
    let tunnel = format!("sink_name={TUNNEL}");
    let loopback = format!("sink={TUNNEL}");
    // Versiones anteriores llamaban pc_parlantes al propio túnel.
    unload(list, "module-tunnel-sink", &virtual_sink);
    if !wanted || !alive(port) {
        unload(list, "module-loopback", &loopback);
        unload(list, "module-tunnel-sink", &tunnel);
        unload(list, "module-null-sink", &virtual_sink);
        return;
    }
    let created = load(
        list,
        "module-null-sink",
        &virtual_sink,
        &["sink_properties=monitor.channel-volumes=false"],
    );
    let server = format!("server=tcp:127.0.0.1:{port}");
    if load(list, "module-tunnel-sink", &tunnel, &[&server, TUNNEL_LATENCY]) {
        std::thread::sleep(std::time::Duration::from_secs(1));
        system::succeeds("pactl", &["set-sink-volume", TUNNEL, "100%"]);
        system::succeeds("pactl", &["set-sink-mute", TUNNEL, "0"]);
        // Un enlace viejo apuntaría a un túnel que ya no existe.
        unload(list, "module-loopback", &loopback);
    }
    let Some(list) = modules() else { return };
    let source = format!("source={sink}.monitor");
    load(
        &list,
        "module-loopback",
        &loopback,
        &[
            &source,
            "source_dont_move=true",
            "sink_dont_move=true",
            "latency_msec=30",
        ],
    );
    if created {
        system::succeeds("pactl", &["set-default-sink", sink]);
    }
}

#[derive(Debug, PartialEq)]
pub struct Stray {
    /// Id de `pactl`, para moverlo.
    pub input: String,
    /// Id del nodo de PipeWire, para destruirlo si no se deja mover.
    pub node: Option<String>,
}

/// Sonido que llega de la otra máquina y no está en la salida `default`, según
/// `pactl list sink-inputs`.
pub fn strays(inputs: &str, default: &str) -> Vec<Stray> {
    inputs
        .split("Sink Input #")
        .filter_map(|block| {
            let mut lines = block.lines();
            let id = lines.next()?.trim();
            let sink = block
                .lines()
                .find_map(|l| l.trim().strip_prefix("Sink: "))?;
            let remote = block.contains("media.name = \"Tunnel for ");
            (remote && sink != default).then(|| Stray {
                input: id.to_string(),
                node: block.lines().find_map(|l| {
                    let value = l.trim().strip_prefix("object.id = ")?;
                    Some(value.trim_matches('"').to_string())
                }),
            })
        })
        .collect()
}

/// El canal que llega de la otra máquina no sigue solo a la salida por defecto
/// (por ejemplo, al conectar auriculares): hay que moverlo. PipeWire suele
/// crearlo con `node.dont-reconnect` y rechaza moverlo; entonces se destruye y la
/// otra máquina lo recrea, ya en la salida por defecto.
fn follow_default() {
    let Some(name) = system::output("pactl", &["get-default-sink"]) else {
        return;
    };
    let Some(sinks) = system::output("pactl", &["list", "short", "sinks"]) else {
        return;
    };
    let index = sinks.lines().find_map(|line| {
        let mut fields = line.split('\t');
        let index = fields.next()?;
        (fields.next()? == name.trim()).then_some(index)
    });
    let (Some(index), Some(inputs)) = (index, system::output("pactl", &["list", "sink-inputs"]))
    else {
        return;
    };
    for stray in strays(&inputs, index) {
        if system::succeeds("pactl", &["move-sink-input", &stray.input, index]) {
            continue;
        }
        if let Some(node) = stray.node {
            system::succeeds("pw-cli", &["destroy", &node]);
        }
    }
}

pub fn reconcile(config: &Config, peer: Option<Peer>) {
    let Some(list) = modules() else { return };
    let plays_here = config.output == config.role;
    // Solo se envía cuando la otra confirmó que ella es la salida: si las dos se
    // enviaran a la vez, el sonido daría vueltas.
    let send = config.audio && !plays_here && peer.is_some_and(|p| p.output == config.output);
    if config.audio && plays_here {
        follow_default();
    }
    match config.role {
        Role::Pc => {
            speakers(&list, config.role, send);
            server(&list, config.audio && plays_here);
            microphone(&list, config.mic && peer.is_some_and(|p| p.mic));
        }
        Role::Notebook => {
            speakers(&list, config.role, send);
            server(&list, config.mic || (config.audio && plays_here));
        }
    }
}

/// (audio, micrófono) funcionando según lo que está cargado.
pub fn status(config: &Config) -> (bool, bool) {
    let list = modules().unwrap_or_default();
    let loaded = |module: &str, argument: String| !module_ids(&list, module, &argument).is_empty();
    let server = loaded("module-native-protocol-tcp", format!("port={PULSE_PORT}"));
    let audio = if config.output == config.role {
        server
    } else {
        loaded("module-tunnel-sink", format!("sink_name={TUNNEL}"))
            && loaded("module-loopback", format!("sink={TUNNEL}"))
    };
    let mic = match config.role {
        Role::Pc => loaded("module-tunnel-source", format!("source_name={SOURCE}")),
        Role::Notebook => config.mic && server,
    };
    (audio, mic)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_only_the_remote_stream_that_is_elsewhere() {
        let inputs = "Sink Input #2396\n\tSink: 52\n\t\tmedia.name = \"Tunnel for admin@archlinux\"\n\
                      \t\tobject.id = \"104\"\n\
                      \nSink Input #3354\n\tSink: 52\n\t\tmedia.name = \"YouTube\"\n\
                      \t\tobject.id = \"90\"\n";
        assert_eq!(
            strays(inputs, "3219"),
            [Stray {
                input: "2396".into(),
                node: Some("104".into())
            }]
        );
        assert!(strays(inputs, "52").is_empty());
    }

    #[test]
    fn finds_modules_by_exact_argument() {
        let list = "7\tmodule-native-protocol-tcp\tlisten=127.0.0.1 port=4713\t\n\
                    8\tmodule-tunnel-sink\tserver=tcp:127.0.0.1:24713 sink_name=pc_parlantes\t\n";
        assert_eq!(
            module_ids(list, "module-native-protocol-tcp", "port=4713"),
            ["7"]
        );
        assert_eq!(
            module_ids(list, "module-tunnel-sink", "sink_name=pc_parlantes"),
            ["8"]
        );
        assert!(module_ids(list, "module-native-protocol-tcp", "port=47").is_empty());
    }
}
