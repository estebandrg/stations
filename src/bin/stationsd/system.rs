//! Ejecutar programas del sistema, siempre con argumentos separados (sin shell).

use std::process::{Command, Stdio};

/// Salida estándar si el programa termina bien.
pub fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    // pactl traduce su salida: se pide siempre en inglés para poder leerla.
    if program == "pactl" {
        command.env("LC_ALL", "C");
    }
    let out = command
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn succeeds(program: &str, args: &[&str]) -> bool {
    output(program, args).is_some()
}

pub fn notify(app: &str, urgency: &str, summary: &str, body: &str) {
    succeeds(
        "notify-send",
        &["--app-name", app, "--urgency", urgency, "--", summary, body],
    );
}
