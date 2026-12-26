//! Módulos de PipeWire. El servidor escucha solo en 127.0.0.1; lo remoto llega
//! por el túnel SSH.

use crate::config::{Config, Role};
use crate::system;

const PULSE_PORT: u16 = 4713;
const FWD_AUDIO: u16 = 24713;
const FWD_MIC: u16 = 24714;
pub const SINK: &str = "pc_parlantes";
pub const SOURCE: &str = "mic_notebook";
/// Túnel real detrás de `pc_parlantes`, siempre al 100%.
const TUNNEL: &str = "stations_tunel";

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

/// En la notebook: `pc_parlantes` es una salida virtual cuyo volumen solo es el
/// número sincronizado; su sonido pasa sin atenuar al túnel.
fn speakers(list: &str, wanted: bool) {
    let front = format!("sink_name={SINK}");
    let tunnel = format!("sink_name={TUNNEL}");
    let loopback = format!("sink={TUNNEL}");
    // Versiones anteriores llamaban pc_parlantes al propio túnel.
    unload(list, "module-tunnel-sink", &front);
    if !wanted || !alive(FWD_AUDIO) {
        unload(list, "module-loopback", &loopback);
        unload(list, "module-tunnel-sink", &tunnel);
        unload(list, "module-null-sink", &front);
        return;
    }
    let created = load(
        list,
        "module-null-sink",
        &front,
        &["sink_properties=monitor.channel-volumes=false"],
    );
    let server = format!("server=tcp:127.0.0.1:{FWD_AUDIO}");
    if load(list, "module-tunnel-sink", &tunnel, &[&server]) {
        std::thread::sleep(std::time::Duration::from_secs(1));
        system::succeeds("pactl", &["set-sink-volume", TUNNEL, "100%"]);
        system::succeeds("pactl", &["set-sink-mute", TUNNEL, "0"]);
        // Un enlace viejo apuntaría a un túnel que ya no existe.
        unload(list, "module-loopback", &loopback);
    }
    let Some(list) = modules() else { return };
    let source = format!("source={SINK}.monitor");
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
        system::succeeds("pactl", &["set-default-sink", SINK]);
    }
}

pub fn reconcile(config: &Config) {
    let Some(list) = modules() else { return };
    match config.role {
        Role::Pc => {
            server(&list, config.audio);
            microphone(&list, config.mic);
        }
        Role::Notebook => {
            server(&list, config.mic);
            speakers(&list, config.audio);
        }
    }
}

/// (audio, micrófono) funcionando según lo que está cargado.
pub fn status(role: Role) -> (bool, bool) {
    let list = modules().unwrap_or_default();
    let loaded = |module: &str, argument: String| !module_ids(&list, module, &argument).is_empty();
    let server = loaded("module-native-protocol-tcp", format!("port={PULSE_PORT}"));
    match role {
        Role::Pc => (
            server,
            loaded("module-tunnel-source", format!("source_name={SOURCE}")),
        ),
        Role::Notebook => {
            let speakers = loaded("module-tunnel-sink", format!("sink_name={TUNNEL}"))
                && loaded("module-loopback", format!("sink={TUNNEL}"));
            (speakers, server)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
