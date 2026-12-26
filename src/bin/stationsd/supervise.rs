//! Mantiene vivos los servicios, avisa de los cortes y publica el estado.

use std::fs;
use std::io;
use std::time::{Duration, Instant};

use crate::config::{Config, Paths};
use crate::link::Link;
use crate::{audio, discovery, system};

/// Cuánto tiene que durar un cambio para avisarlo.
const SETTLE: Duration = Duration::from_secs(10);

/// Avisa solo de cambios estables, no de parpadeos.
#[derive(Default)]
pub struct Debounce {
    announced: Option<bool>,
    changed: Option<Instant>,
}

impl Debounce {
    pub fn update(&mut self, value: bool, now: Instant) -> Option<bool> {
        match self.announced {
            // Al arrancar no se avisa nada.
            None => self.announced = Some(value),
            Some(previous) if previous == value => self.changed = None,
            Some(_) => {
                let since = *self.changed.get_or_insert(now);
                if now.duration_since(since) >= SETTLE {
                    self.announced = Some(value);
                    self.changed = None;
                    return Some(value);
                }
            }
        }
        None
    }
}

#[derive(Default)]
pub struct Supervisor {
    link: Debounce,
    kvm: Debounce,
    down_since: Option<Instant>,
    last_beacon: Option<Instant>,
}

fn active(unit: &str) -> bool {
    system::succeeds("systemctl", &["--user", "is-active", "--quiet", unit])
}

/// Vuelve a levantar un servicio, aunque systemd se haya rendido con él.
fn ensure(unit: &str) -> bool {
    if active(unit) {
        return true;
    }
    system::succeeds("systemctl", &["--user", "reset-failed", unit]);
    system::succeeds("systemctl", &["--user", "start", unit]);
    false
}

impl Supervisor {
    pub fn tick(&mut self, paths: &Paths, config: &Config, connected: bool) {
        let now = Instant::now();
        let paired = paths.config.join("peer_fingerprint").exists();
        if config.kvm {
            let up = ensure("stations-kvm.service");
            if let Some(up) = self.kvm.update(up, now) {
                let text = if up {
                    "Teclado y mouse recuperados"
                } else {
                    "Teclado y mouse caídos"
                };
                system::notify("stations", "normal", text, "Detalle en: stations doctor");
            }
        }
        if !paired {
            return;
        }
        ensure("stations-link.service");
        if let Some(up) = self.link.update(connected, now) {
            let text = if up {
                "Conexión recuperada"
            } else {
                "Se perdió la conexión"
            };
            system::notify("stations", "normal", text, &config.peer);
        }

        // Sin conexión un rato: puede que alguna IP haya cambiado.
        if connected {
            self.down_since = None;
        } else if now.duration_since(*self.down_since.get_or_insert(now)) > Duration::from_secs(15)
            && self
                .last_beacon
                .is_none_or(|t| now.duration_since(t) > Duration::from_secs(10))
        {
            self.last_beacon = Some(now);
            discovery::announce(paths, config);
        }
    }
}

fn health(enabled: bool, working: bool) -> &'static str {
    match (enabled, working) {
        (false, _) => "off",
        (true, true) => "ok",
        (true, false) => "down",
    }
}

pub fn write_state(paths: &Paths, config: &Config, link: &Link) -> io::Result<()> {
    let connected = link.connected();
    let peer = link.peer();
    let peer_clip = peer.is_some_and(|p| p.clip);
    let peer_notify = peer.is_some_and(|p| p.notify);
    let (audio_up, mic_up) = audio::status(config);
    let peer_up = connected || system::succeeds("ping", &["-c1", "-W1", &config.peer]);
    let paired = paths.config.join("peer_fingerprint").exists();
    let text = format!(
        "configured=yes\nrole={}\npeer={}\nside={}\noutput={}\npaired={}\npeer_up={}\nlink={}\ndaemon=ok\n\
         kvm={}\naudio={}\nmic={}\nclip={}\nnotify={}\n",
        config.role.name(),
        config.peer,
        config.side,
        config.output.name(),
        if paired { "yes" } else { "no" },
        health(true, peer_up),
        health(true, connected),
        health(config.kvm, config.kvm && active("stations-kvm.service")),
        health(config.audio, audio_up),
        health(config.mic, mic_up),
        health(config.clip, connected && peer_clip),
        health(config.notify, connected && peer_notify),
    );
    fs::create_dir_all(&paths.runtime)?;
    let partial = paths.runtime.join("state.tmp");
    fs::write(&partial, text)?;
    fs::rename(partial, paths.runtime.join("state"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_stable_changes_are_announced() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut d = Debounce::default();
        assert_eq!(d.update(false, at(0)), None);
        assert_eq!(d.update(true, at(1)), None);
        assert_eq!(d.update(false, at(5)), None);
        assert_eq!(d.update(true, at(6)), None);
        assert_eq!(d.update(true, at(17)), Some(true));
        assert_eq!(d.update(true, at(18)), None);
    }
}
