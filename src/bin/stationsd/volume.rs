//! Un solo volumen: el de la salida por defecto de la PC, que la notebook ve y
//! controla en `pc_parlantes`. La PC manda al conectar.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use crate::audio::SINK;
use crate::config::Role;
use crate::link::{Link, Msg};
use crate::system;

const MAX_PERCENT: u32 = 150;

#[derive(Default)]
pub struct Memory(Mutex<State>);

#[derive(Default)]
struct State {
    /// Último valor visto o aplicado: (porcentaje, silenciado).
    last: Option<(u32, bool)>,
    /// La notebook no envía nada hasta haber copiado el volumen de la PC, para
    /// que una salida recién creada (al 100%) no lo pise.
    synced: bool,
}

fn target(role: Role) -> &'static str {
    match role {
        Role::Pc => "@DEFAULT_SINK@",
        Role::Notebook => SINK,
    }
}

/// Primer porcentaje de `pactl get-sink-volume`.
pub fn percent(text: &str) -> Option<u32> {
    text.split_whitespace()
        .find_map(|w| w.strip_suffix('%')?.parse().ok())
}

fn read(role: Role) -> Option<(u32, bool)> {
    let volume = percent(&system::output(
        "pactl",
        &["get-sink-volume", target(role)],
    )?)?;
    let mute = system::output("pactl", &["get-sink-mute", target(role)])?;
    Some((volume, mute.trim().ends_with("yes")))
}

/// Envía el volumen local si cambió (o siempre, si `force`).
fn publish(link: &Link, force: bool) {
    let config = link.config();
    if !config.audio || !link.connected() {
        return;
    }
    // El candado se mantiene al leer para no cruzarse con `apply`.
    let mut state = link.volume.0.lock().unwrap();
    if config.role == Role::Notebook && !state.synced {
        return;
    }
    let Some(now) = read(config.role) else { return };
    if force || state.last != Some(now) {
        state.last = Some(now);
        link.send(&Msg::Volume {
            percent: now.0,
            mute: now.1,
        });
    }
}

/// La PC responde a la notebook con su volumen actual.
pub fn answer(link: &Link) {
    if link.config().role == Role::Pc {
        publish(link, true);
    }
}

pub fn apply(link: &Link, percent: u32, mute: bool) {
    let config = link.config();
    if !config.audio {
        return;
    }
    let percent = percent.min(MAX_PERCENT);
    let sink = target(config.role);
    let mut state = link.volume.0.lock().unwrap();
    state.last = Some((percent, mute));
    let volume = format!("{percent}%");
    let done = system::succeeds("pactl", &["set-sink-volume", sink, &volume])
        && system::succeeds(
            "pactl",
            &["set-sink-mute", sink, if mute { "1" } else { "0" }],
        );
    state.synced |= done;
}

/// En cada vuelta: la notebook pide el volumen hasta tenerlo.
pub fn tick(link: &Link) {
    let config = link.config();
    if config.role != Role::Notebook {
        return;
    }
    let ready = config.audio && link.connected() && read(config.role).is_some();
    let mut state = link.volume.0.lock().unwrap();
    if !ready {
        state.synced = false;
    } else if !state.synced {
        link.send(&Msg::VolumeRequest);
    }
}

pub fn watch(link: &Link) {
    loop {
        let child = Command::new("pactl")
            .arg("subscribe")
            .env("LC_ALL", "C")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(stdout) = child.stdout.take() {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    // "server": cambió la salida por defecto.
                    if line.contains("'change' on sink #") || line.contains("'change' on server") {
                        publish(link, false);
                    }
                }
            }
            let _ = child.wait();
        }
        thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_percentage() {
        let text = "Volume: front-left: 27525 /  42% / -22,60 dB,   front-right: 27525 /  42%";
        assert_eq!(percent(text), Some(42));
        assert_eq!(percent("Volume: nada"), None);
    }
}
