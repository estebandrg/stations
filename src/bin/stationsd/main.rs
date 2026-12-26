//! Daemon de stations: mantiene audio, servicios y el canal con la otra máquina,
//! y comparte portapapeles y notificaciones. Corre en las dos.

mod audio;
mod clipboard;
mod config;
mod discovery;
mod link;
mod notifications;
mod output;
mod supervise;
mod system;
mod volume;

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use config::{Config, Paths, Role};
use link::{Link, Msg};

const TICK: Duration = Duration::from_secs(3);

fn main() {
    let paths = Paths::from_env();
    let Some(config) = Config::load(&paths) else {
        eprintln!("sin configuración: corré «stations setup»");
        std::process::exit(1);
    };
    let link = Arc::new(Link::new(config));

    {
        let link = link.clone();
        thread::spawn(move || link::run(&link));
    }
    {
        let link = link.clone();
        thread::spawn(move || clipboard::watch(&link));
    }
    {
        let link = link.clone();
        thread::spawn(move || volume::watch(&link));
    }
    if link.config().role == Role::Notebook {
        let link = link.clone();
        thread::spawn(move || notifications::forward(&link));
    }
    {
        let link = link.clone();
        let paths = paths.clone();
        thread::spawn(move || discovery::listen(&paths, &link));
    }

    let mut supervisor = supervise::Supervisor::default();
    loop {
        // Se relee en cada vuelta para aplicar lo que cambie el menú o el widget.
        output::tick(&link, &paths);
        let config = link.config();
        audio::reconcile(&config, link.peer());
        volume::tick(&link);
        // Después de ajustar el audio: el Ping confirma a la otra que ya puede enviar.
        link.send(&Msg::Ping {
            clip: config.clip,
            notify: config.notify,
            mic: config.mic,
            output: config.output,
        });
        supervisor.tick(&paths, &config, link.connected());
        if let Err(error) = supervise::write_state(&paths, &config, &link) {
            eprintln!("no pude escribir el estado: {error}");
        }
        thread::sleep(TICK);
    }
}
