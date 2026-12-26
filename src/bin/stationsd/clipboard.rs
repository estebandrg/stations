//! Portapapeles compartido con wl-clipboard: texto e imágenes PNG.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine};

use crate::link::{Link, Msg};
use crate::system;

const LIMIT: u64 = 4 * 1024 * 1024;
const PNG: &str = "image/png";

/// Huella de lo último visto o recibido, para no devolverlo en bucle.
#[derive(Default)]
pub struct Memory(Mutex<u64>);

impl Memory {
    /// Guarda el contenido y dice si es distinto del anterior.
    pub fn is_new(&self, data: &[u8]) -> bool {
        let mut hasher = DefaultHasher::new();
        data.hash(&mut hasher);
        let hash = hasher.finish();
        std::mem::replace(&mut *self.0.lock().unwrap(), hash) != hash
    }
}

/// Qué tipo pedir. `None` si es una contraseña o algo que no se comparte.
pub fn pick_type(types: &str) -> Option<&str> {
    let types: Vec<&str> = types.lines().collect();
    if types.contains(&"x-kde-passwordManagerHint") {
        return None;
    }
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", PNG]
        .iter()
        .find_map(|wanted| types.iter().copied().find(|t| t == wanted))
}

fn read_current() -> Option<(String, Vec<u8>)> {
    let types = system::output("wl-paste", &["--list-types"])?;
    let kind = pick_type(&types)?;
    let mut child = Command::new("wl-paste")
        .args(["--no-newline", "--type", kind])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut data = Vec::new();
    let read = child.stdout.take()?.take(LIMIT + 1).read_to_end(&mut data);
    if data.len() as u64 > LIMIT {
        let _ = child.kill();
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    let mime = if kind == PNG {
        PNG
    } else {
        "text/plain;charset=utf-8"
    };
    (read.is_ok() && ok && !data.is_empty() && data.len() as u64 <= LIMIT)
        .then(|| (mime.to_string(), data))
}

pub fn apply(memory: &Memory, mime: &str, data: &str) {
    if mime != PNG && mime != "text/plain;charset=utf-8" {
        return;
    }
    let Ok(data) = BASE64_STANDARD.decode(data) else {
        return;
    };
    memory.is_new(&data);
    let child = Command::new("wl-copy")
        .args(["--type", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = child {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&data);
        }
        let _ = child.wait();
    }
}

pub fn watch(link: &Link) {
    loop {
        let child = Command::new("wl-paste")
            .args([
                "--watch",
                "sh",
                "-c",
                "cat >/dev/null; echo \"${CLIPBOARD_STATE:-data}\"",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(stdout) = child.stdout.take() {
                // El primer aviso es lo que ya había: se recuerda pero no se envía.
                let mut first = true;
                for state in BufReader::new(stdout).lines().map_while(Result::ok) {
                    let startup = std::mem::take(&mut first);
                    if state != "data" {
                        continue;
                    }
                    let Some((mime, data)) = read_current() else {
                        continue;
                    };
                    let new = link.clipboard.is_new(&data);
                    if new && !startup && link.config().clip && link.peer().is_some_and(|p| p.clip)
                    {
                        link.send(&Msg::Clip {
                            mime,
                            data: BASE64_STANDARD.encode(data),
                        });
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
    fn skips_passwords_and_prefers_text() {
        assert_eq!(pick_type("text/plain\nx-kde-passwordManagerHint\n"), None);
        assert_eq!(pick_type("image/png\ntext/plain\n"), Some("text/plain"));
        assert_eq!(pick_type("image/png\n"), Some(PNG));
        assert_eq!(pick_type("application/x-thing\n"), None);
    }

    #[test]
    fn does_not_echo_the_same_content() {
        let memory = Memory::default();
        assert!(memory.is_new(b"hola"));
        assert!(!memory.is_new(b"hola"));
        assert!(memory.is_new(b"chau"));
    }
}
