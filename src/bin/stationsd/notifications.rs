//! La notebook escucha las notificaciones en D-Bus y la PC las muestra.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::link::{Link, Msg};
use crate::system;

const MATCH: &str = "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";

/// Interpreta una línea de `busctl monitor --json=short`.
pub fn parse(line: &str) -> Option<Msg> {
    let value: Value = serde_json::from_str(line).ok()?;
    if value["member"] != "Notify" {
        return None;
    }
    let data = &value["payload"]["data"];
    let text = |i: usize| {
        data[i]
            .as_str()
            .map(|s| s.chars().take(2000).collect::<String>())
    };
    let (app, summary, body) = (text(0)?, text(3)?, text(4)?);
    // Los avisos propios no se reenvían.
    if app == "stations" {
        return None;
    }
    let urgency = data[6]["urgency"]["data"].as_u64().unwrap_or(1).min(2) as u8;
    Some(Msg::Notify {
        app,
        summary,
        body,
        urgency,
    })
}

pub fn show(app: &str, summary: &str, body: &str, urgency: u8) {
    let urgency = ["low", "normal", "critical"][usize::from(urgency.min(2))];
    system::notify(&format!("notebook · {app}"), urgency, summary, body);
}

pub fn forward(link: &Link) {
    loop {
        let child = Command::new("busctl")
            .args(["--user", "monitor", "--json=short", "--match", MATCH])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(stdout) = child.stdout.take() {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if let Some(msg) = parse(&line)
                        && link.config().notify
                        && link.peer().is_some_and(|p| p.notify)
                    {
                        link.send(&msg);
                    }
                }
            }
            let _ = child.wait();
        }
        thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(app: &str) -> String {
        format!(
            r#"{{"type":"method_call","member":"Notify","payload":{{"type":"susssasa{{sv}}i","data":["{app}",0,"","Título","Cuerpo",[],{{"urgency":{{"type":"y","data":2}}}},-1]}}}}"#
        )
    }

    #[test]
    fn reads_busctl_output() {
        let msg = Msg::Notify {
            app: "Chat".into(),
            summary: "Título".into(),
            body: "Cuerpo".into(),
            urgency: 2,
        };
        assert_eq!(parse(&line("Chat")), Some(msg));
        assert_eq!(parse(&line("stations")), None);
        assert_eq!(parse("basura"), None);
    }
}
