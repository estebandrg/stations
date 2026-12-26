//! Módulos de PipeWire. El servidor escucha solo en 127.0.0.1; lo remoto llega
//! por el túnel SSH.

use crate::config::{Config, Role};
use crate::system;

const PULSE_PORT: u16 = 4713;
const FWD_AUDIO: u16 = 24713;
const FWD_MIC: u16 = 24714;
pub const SINK: &str = "pc_parlantes";
pub const SOURCE: &str = "mic_notebook";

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

/// `kind` es "sink" (salida) o "source" (micrófono).
fn tunnel(list: &str, wanted: bool, kind: &str, port: u16, name: &str) {
    let module = format!("module-tunnel-{kind}");
    let argument = format!("{kind}_name={name}");
    let address = format!("tcp:127.0.0.1:{port}");
    // Por el túnel SSH el puerto puede estar abierto sin nadie detrás.
    let server_arg = format!("--server={address}");
    if !wanted || !system::succeeds("timeout", &["3", "pactl", &server_arg, "info"]) {
        unload(list, &module, &argument);
    } else if module_ids(list, &module, &argument).is_empty() {
        let server = format!("server={address}");
        if system::succeeds("pactl", &["load-module", &module, &server, &argument]) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            system::succeeds("pactl", &[&format!("set-default-{kind}"), name]);
        }
    }
}

pub fn reconcile(config: &Config) {
    let Some(list) = modules() else { return };
    match config.role {
        Role::Pc => {
            server(&list, config.audio);
            tunnel(&list, config.mic, "source", FWD_MIC, SOURCE);
        }
        Role::Notebook => {
            server(&list, config.mic);
            tunnel(&list, config.audio, "sink", FWD_AUDIO, SINK);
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
        Role::Notebook => (
            loaded("module-tunnel-sink", format!("sink_name={SINK}")),
            server,
        ),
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
