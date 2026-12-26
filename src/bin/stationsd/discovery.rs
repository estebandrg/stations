//! Si cambia la IP, las máquinas se vuelven a encontrar con un anuncio en la red
//! local firmado con la clave SSH intercambiada al vincular.

use std::fs;
use std::io::Write;
use std::net::{IpAddr, UdpSocket};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::{Config, Paths, Role};
use crate::link::Link;
use crate::system;

const PORT: u16 = 4716;
const NAMESPACE: &str = "stations";
const MAX_AGE: u64 = 300;

#[derive(Serialize, Deserialize)]
struct Beacon {
    ip: String,
    ts: u64,
    sig: String,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn signed_text(ip: &str, ts: u64) -> String {
    format!("stations {ip} {ts}")
}

fn pipe(command: &mut Command, input: &str) -> Option<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(input.as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn sign(paths: &Paths, text: &str) -> Option<String> {
    let mut command = Command::new("ssh-keygen");
    command
        .args(["-Y", "sign", "-n", NAMESPACE, "-f"])
        .arg(paths.config.join("key"));
    String::from_utf8(pipe(&mut command, text)?).ok()
}

/// Clave pública de la otra máquina, guardada al vincular.
fn peer_key(paths: &Paths, role: Role) -> Option<String> {
    let file = match role {
        Role::Pc => "authorized_keys",
        Role::Notebook => "known_hosts",
    };
    let text = fs::read_to_string(paths.config.join(file)).ok()?;
    let mut words = text.split_whitespace().skip_while(|w| *w != "ssh-ed25519");
    Some(format!("{} {}", words.next()?, words.next()?))
}

fn verify(paths: &Paths, role: Role, text: &str, signature: &str) -> bool {
    let Some(key) = peer_key(paths, role) else {
        return false;
    };
    let allowed = paths.runtime.join("allowed_signers");
    let signature_file = paths.runtime.join("beacon.sig");
    if fs::create_dir_all(&paths.runtime).is_err()
        || fs::write(&allowed, format!("peer {key}\n")).is_err()
        || fs::write(&signature_file, signature).is_err()
    {
        return false;
    }
    let mut command = Command::new("ssh-keygen");
    command
        .args(["-Y", "verify", "-I", "peer", "-n", NAMESPACE, "-f"])
        .arg(allowed)
        .arg("-s")
        .arg(signature_file);
    pipe(&mut command, text).is_some()
}

fn own_ip(peer: &str) -> Option<String> {
    let route = system::output("ip", &["-4", "route", "get", peer])?;
    let mut words = route.split_whitespace();
    words.find(|w| *w == "src")?;
    words.next().map(String::from)
}

pub fn announce(paths: &Paths, config: &Config) {
    let Some(ip) = own_ip(&config.peer) else {
        return;
    };
    let ts = now();
    let Some(sig) = sign(paths, &signed_text(&ip, ts)) else {
        return;
    };
    let Ok(packet) = serde_json::to_vec(&Beacon { ip, ts, sig }) else {
        return;
    };
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0")
        && socket.set_broadcast(true).is_ok()
    {
        let _ = socket.send_to(&packet, ("255.255.255.255", PORT));
    }
}

/// La nueva IP de la otra máquina, si el anuncio es auténtico y reciente.
fn accept(
    paths: &Paths,
    config: &Config,
    packet: &[u8],
    from: IpAddr,
    last: u64,
) -> Option<Beacon> {
    let beacon: Beacon = serde_json::from_slice(packet).ok()?;
    let fresh = beacon.ts > last && now().abs_diff(beacon.ts) <= MAX_AGE;
    // La IP firmada tiene que ser la de origen: reenviar el anuncio no sirve.
    (fresh
        && beacon.ip == from.to_string()
        && beacon.ip != config.peer
        && verify(
            paths,
            config.role,
            &signed_text(&beacon.ip, beacon.ts),
            &beacon.sig,
        ))
    .then_some(beacon)
}

pub fn listen(paths: &Paths, link: &Link) {
    let Ok(socket) = UdpSocket::bind(("0.0.0.0", PORT)) else {
        eprintln!("no pude abrir UDP {PORT}: sin redescubrimiento");
        return;
    };
    let mut buffer = [0u8; 2048];
    let mut last = 0;
    while let Ok((size, from)) = socket.recv_from(&mut buffer) {
        if link.connected() {
            continue;
        }
        if let Some(beacon) = accept(paths, &link.config(), &buffer[..size], from.ip(), last) {
            last = beacon.ts;
            let stations = std::env::var("STATIONS_BACKEND").unwrap_or_else(|_| "stations".into());
            if system::succeeds(&stations, &["set-peer", &beacon.ip]) {
                system::notify(
                    "stations",
                    "low",
                    "La otra máquina cambió de IP",
                    &beacon.ip,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_paired_key_from_the_signed_address() {
        let dir = std::env::temp_dir().join(format!("stations-beacon-{}", std::process::id()));
        let paths = Paths {
            config: dir.join("config"),
            runtime: dir.join("run"),
        };
        fs::create_dir_all(&paths.config).unwrap();
        let key = paths.config.join("key");
        assert!(
            Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(&key)
                .status()
                .unwrap()
                .success()
        );
        let public = fs::read_to_string(key.with_extension("pub")).unwrap();
        fs::write(
            paths.config.join("authorized_keys"),
            format!("restrict {public}"),
        )
        .unwrap();
        let config = Config::parse("ROLE=pc\nPEER=10.0.0.2\n").unwrap();

        let ts = now();
        let ip = "10.0.0.9".to_string();
        let sig = sign(&paths, &signed_text(&ip, ts)).unwrap();
        let packet = serde_json::to_vec(&Beacon { ip, ts, sig }).unwrap();
        let from: IpAddr = "10.0.0.9".parse().unwrap();

        assert!(accept(&paths, &config, &packet, from, 0).is_some());
        assert!(
            accept(&paths, &config, &packet, from, ts).is_none(),
            "repetido"
        );
        assert!(accept(&paths, &config, &packet, "10.0.0.66".parse().unwrap(), 0).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
