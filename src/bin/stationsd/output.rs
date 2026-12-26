//! Qué máquina suena, compartido entre las dos. Los cambios viajan en cualquier
//! sentido; al reconectar manda la PC.

use std::sync::Mutex;

use crate::config::{Config, Paths, Role};
use crate::link::{Link, Msg};
use crate::system;

/// Último valor acordado con la otra máquina.
#[derive(Default)]
pub struct Memory(Mutex<Option<Role>>);

/// Relee la configuración y, si la salida cambió aquí, lo cuenta.
pub fn tick(link: &Link, paths: &Paths) {
    // El candado evita cruzarse con `receive` mientras se reescribe el archivo.
    let mut shared = link.output.0.lock().unwrap();
    if let Some(config) = Config::load(paths) {
        link.set_config(config);
    }
    let config = link.config();
    if !link.connected() {
        *shared = None;
        return;
    }
    let changed = match *shared {
        Some(previous) => previous != config.output,
        // Al conectar solo habla la PC.
        None => config.role == Role::Pc,
    };
    if changed {
        *shared = Some(config.output);
        link.send(&Msg::Output {
            output: config.output,
        });
    }
}

pub fn receive(link: &Link, output: Role) {
    let mut shared = link.output.0.lock().unwrap();
    *shared = Some(output);
    let mut config = link.config();
    if config.output != output {
        let stations = std::env::var("STATIONS_BACKEND").unwrap_or_else(|_| "stations".into());
        if system::succeeds(&stations, &["output", output.name()]) {
            config.output = output;
            link.set_config(config);
        }
    }
}
