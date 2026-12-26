//! Llamadas a `bin/stations`. Nada de esto bloquea la interfaz: corre en hilos.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Health {
    Ok,
    #[default]
    Down,
    Off,
}

#[derive(Clone, Default, Debug)]
pub struct State {
    pub configured: bool,
    pub role: String,
    pub peer: String,
    pub side: String,
    pub output: String,
    pub peer_up: bool,
    pub daemon: bool,
    pub paired: bool,
    pub kvm: Health,
    pub audio: Health,
    pub mic: Health,
    pub clip: Health,
    pub notify: Health,
}

impl State {
    pub fn plays_on_notebook(&self) -> bool {
        self.output == "notebook"
    }

    /// La otra opción de salida de audio.
    pub fn other_output(&self) -> &'static str {
        if self.plays_on_notebook() {
            "pc"
        } else {
            "notebook"
        }
    }

    /// Los controles, en el orden en que se muestran: nombre, etiqueta y estado.
    pub fn features(&self) -> [(&'static str, &'static str, Health); 5] {
        [
            ("kvm", "Teclado y mouse", self.kvm),
            ("audio", "Audio", self.audio),
            ("mic", "Micrófono", self.mic),
            ("clip", "Portapapeles", self.clip),
            ("notify", "Notificaciones", self.notify),
        ]
    }

    pub fn parse(text: &str) -> Self {
        let map: HashMap<_, _> = text.lines().filter_map(|l| l.split_once('=')).collect();
        let get = |k: &str| map.get(k).copied().unwrap_or_default();
        let health = |k: &str| match get(k) {
            "ok" => Health::Ok,
            "off" => Health::Off,
            _ => Health::Down,
        };
        State {
            configured: get("configured") == "yes",
            role: get("role").into(),
            peer: get("peer").into(),
            side: get("side").into(),
            output: get("output").into(),
            peer_up: get("peer_up") == "ok",
            daemon: get("daemon") == "ok",
            paired: get("paired") == "yes",
            kvm: health("kvm"),
            audio: health("audio"),
            mic: health("mic"),
            clip: health("clip"),
            notify: health("notify"),
        }
    }
}

pub enum Event {
    State(State),
    /// Resultado de una acción: título y texto.
    Done(String, Result<String, String>),
    PairCode(u64, String, ChildStdin),
    PairEnd(u64, Result<(), String>),
}

fn backend() -> String {
    std::env::var("STATIONS_BACKEND").unwrap_or_else(|_| "stations".into())
}

fn run(args: &[&str]) -> Result<String, String> {
    let out = Command::new(backend())
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if out.status.success() {
        Ok(text(&out.stdout))
    } else {
        Err(format!("{}\n{}", text(&out.stdout), text(&out.stderr))
            .trim()
            .to_string())
    }
}

pub fn poll_state(tx: Sender<Event>) {
    thread::spawn(move || {
        loop {
            let state = State::parse(&run(&["state"]).unwrap_or_default());
            if tx.send(Event::State(state)).is_err() {
                return;
            }
            thread::sleep(Duration::from_secs(2));
        }
    });
}

pub fn action(tx: Sender<Event>, title: &str, args: Vec<String>) {
    let title = title.to_string();
    thread::spawn(move || {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let result = run(&args);
        let _ = tx.send(Event::Done(title, result));
    });
}

/// Arranca la vinculación y devuelve su grupo de procesos, para poder cancelarla.
pub fn pair(tx: Sender<Event>, id: u64) -> Result<u32, String> {
    let mut child = Command::new(backend())
        .arg("pair")
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let pid = child.id();
    let (Some(stdin), Some(stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err("sin tuberías hacia el proceso".into());
    };
    thread::spawn(move || {
        let errors = thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        let mut stdin = Some(stdin);
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(code) = line.strip_prefix("code ")
                && let Some(pipe) = stdin.take()
            {
                let _ = tx.send(Event::PairCode(id, code.to_string(), pipe));
            }
        }
        let ok = child.wait().is_ok_and(|s| s.success());
        let text = errors.join().unwrap_or_default();
        let _ = tx.send(Event::PairEnd(id, if ok { Ok(()) } else { Err(text) }));
    });
    Ok(pid)
}

pub fn confirm(mut pipe: ChildStdin) {
    let _ = writeln!(pipe, "si");
}

pub fn cancel(group: u32) {
    let _ = Command::new("kill")
        .args(["-TERM", "--", &format!("-{group}")])
        .stderr(Stdio::null())
        .status();
}
