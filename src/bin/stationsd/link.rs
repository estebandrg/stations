//! Canal entre los dos daemons: líneas JSON por TCP local. La notebook llega a la
//! PC a través del túnel SSH; nada escucha fuera de 127.0.0.1.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::{Config, Role};
use crate::{clipboard, notifications, output, volume};

const PC_PORT: u16 = 4715;
const FORWARD_PORT: u16 = 24715;
const MAX_LINE: u64 = 8 * 1024 * 1024;
/// Primera línea exacta. Cualquier otra cosa (p. ej. una petición HTTP de un
/// navegador contra localhost) se corta sin procesar.
const HELLO: &str = r#"{"type":"Hello","v":1}"#;

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "type")]
pub enum Msg {
    Hello {
        v: u32,
    },
    Ping {
        clip: bool,
        notify: bool,
        mic: bool,
        output: Role,
    },
    Output {
        output: Role,
    },
    Volume {
        percent: u32,
        mute: bool,
    },
    VolumeRequest,
    Clip {
        mime: String,
        data: String,
    },
    Notify {
        app: String,
        summary: String,
        body: String,
        urgency: u8,
    },
}

/// Lo último que dijo la otra máquina.
#[derive(Clone, Copy)]
pub struct Peer {
    pub clip: bool,
    pub notify: bool,
    pub mic: bool,
    /// La salida con la que ya ajustó su audio.
    pub output: Role,
}

pub struct Link {
    config: RwLock<Config>,
    writer: Mutex<Option<(u64, TcpStream)>>,
    peer: Mutex<Option<Peer>>,
    sessions: AtomicU64,
    pub clipboard: clipboard::Memory,
    pub volume: volume::Memory,
    pub output: output::Memory,
}

impl Link {
    pub fn new(config: Config) -> Self {
        Link {
            config: RwLock::new(config),
            writer: Mutex::new(None),
            peer: Mutex::new(None),
            sessions: AtomicU64::new(0),
            clipboard: clipboard::Memory::default(),
            volume: volume::Memory::default(),
            output: output::Memory::default(),
        }
    }

    pub fn config(&self) -> Config {
        self.config.read().unwrap().clone()
    }

    pub fn set_config(&self, config: Config) {
        *self.config.write().unwrap() = config;
    }

    pub fn connected(&self) -> bool {
        self.writer.lock().unwrap().is_some()
    }

    pub fn peer(&self) -> Option<Peer> {
        *self.peer.lock().unwrap()
    }

    pub fn send(&self, msg: &Msg) {
        let Ok(mut line) = serde_json::to_string(msg) else {
            return;
        };
        line.push('\n');
        let mut writer = self.writer.lock().unwrap();
        if let Some((_, stream)) = writer.as_mut()
            && stream.write_all(line.as_bytes()).is_err()
        {
            let _ = stream.shutdown(Shutdown::Both);
            *writer = None;
        }
    }

    fn receive(&self, msg: Msg) {
        let config = self.config();
        match msg {
            Msg::Hello { .. } => {}
            Msg::Volume { percent, mute } => volume::apply(self, percent, mute),
            Msg::VolumeRequest => volume::answer(self),
            Msg::Ping {
                clip,
                notify,
                mic,
                output,
            } => {
                *self.peer.lock().unwrap() = Some(Peer {
                    clip,
                    notify,
                    mic,
                    output,
                })
            }
            Msg::Output { output } => output::receive(self, output),
            Msg::Clip { mime, data } if config.clip => {
                clipboard::apply(&self.clipboard, &mime, &data)
            }
            // Solo la PC muestra notificaciones ajenas: así no hay rebote.
            Msg::Notify {
                app,
                summary,
                body,
                urgency,
            } if config.notify && config.role == Role::Pc => {
                notifications::show(&app, &summary, &body, urgency)
            }
            Msg::Clip { .. } | Msg::Notify { .. } => {}
        }
    }
}

fn read_line(reader: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    reader.take(MAX_LINE).read_line(&mut line)?;
    if !line.ends_with('\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "línea cortada o demasiado larga",
        ));
    }
    line.pop();
    Ok(line)
}

/// Atiende una conexión hasta que se corte.
fn session(link: &Link, stream: TcpStream, initiator: bool) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    if initiator {
        writeln!(writer, "{HELLO}")?;
    }
    if read_line(&mut reader)? != HELLO {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "saludo desconocido",
        ));
    }
    if !initiator {
        writeln!(writer, "{HELLO}")?;
    }

    let id = link.sessions.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some((_, old)) = link.writer.lock().unwrap().replace((id, writer)) {
        let _ = old.shutdown(Shutdown::Both);
    }

    let result = loop {
        match read_line(&mut reader) {
            Ok(line) => {
                if let Ok(msg) = serde_json::from_str(&line) {
                    link.receive(msg);
                }
            }
            Err(error) => break Err(error),
        }
    };
    let mut current = link.writer.lock().unwrap();
    if current.as_ref().is_some_and(|(n, _)| *n == id) {
        *current = None;
        *link.peer.lock().unwrap() = None;
    }
    result
}

fn port(var: &str, default: u16) -> u16 {
    std::env::var(var)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

pub fn run(link: &Arc<Link>) {
    match link.config().role {
        Role::Pc => loop {
            match TcpListener::bind(("127.0.0.1", port("STATIONS_LINK_PORT", PC_PORT))) {
                Ok(listener) => {
                    for stream in listener.incoming().flatten() {
                        let link = link.clone();
                        thread::spawn(move || session(&link, stream, false));
                    }
                }
                Err(error) => eprintln!("no pude escuchar: {error}"),
            }
            thread::sleep(Duration::from_secs(5));
        },
        Role::Notebook => loop {
            let port = port("STATIONS_FORWARD_PORT", FORWARD_PORT);
            if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) {
                let _ = session(link, stream, true);
            }
            thread::sleep(Duration::from_secs(2));
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_and_hello_is_stable() {
        assert_eq!(serde_json::to_string(&Msg::Hello { v: 1 }).unwrap(), HELLO);
        let msg = Msg::Clip {
            mime: "text".into(),
            data: "aG9sYQ==".into(),
        };
        let line = serde_json::to_string(&msg).unwrap();
        assert_eq!(serde_json::from_str::<Msg>(&line).unwrap(), msg);
    }

    #[test]
    fn rejects_an_http_request() {
        let config = Config::parse("ROLE=pc\nPEER=10.0.0.2\n").unwrap();
        let link = Link::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        write!(client, "POST / HTTP/1.1\r\n\r\n").unwrap();
        let (server, _) = listener.accept().unwrap();
        assert!(session(&link, server, false).is_err());
        assert!(!link.connected());
    }
}
