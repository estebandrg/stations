mod backend;
mod ui;

use std::process::ChildStdin;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use backend::{Event, Health, State};
use ratatui::crossterm::event::{self, KeyCode, KeyEventKind, KeyModifiers};

pub const ROLES: [&str; 2] = ["pc", "notebook"];
pub const SIDES: [&str; 4] = ["right", "left", "top", "bottom"];

pub struct Setup {
    pub field: usize,
    pub role: usize,
    pub peer: String,
    pub side: usize,
}

pub enum Screen {
    Main,
    Setup(Setup),
    Pair {
        id: u64,
        group: u32,
        code: Option<(String, Option<ChildStdin>)>,
    },
    Message {
        title: String,
        text: String,
        scroll: u16,
    },
    ConfirmUninstall,
}

pub struct App {
    pub state: Option<State>,
    pub screen: Screen,
    pub selected: usize,
    pub busy: Option<String>,
    pub tick: usize,
    quit: bool,
    pairs: u64,
    tx: Sender<Event>,
}

impl App {
    fn new(tx: Sender<Event>) -> Self {
        App {
            state: None,
            screen: Screen::Main,
            selected: 0,
            busy: None,
            tick: 0,
            quit: false,
            pairs: 0,
            tx,
        }
    }

    fn open_setup(&mut self) {
        let s = self.state.clone().unwrap_or_default();
        self.screen = Screen::Setup(Setup {
            field: 0,
            role: ROLES.iter().position(|r| *r == s.role).unwrap_or(0),
            peer: s.peer,
            side: SIDES.iter().position(|x| *x == s.side).unwrap_or(0),
        });
    }

    fn run(&mut self, title: &str, args: &[&str]) {
        // Una acción a la vez, para que no se pisen.
        if self.busy.is_none() {
            self.busy = Some(title.to_string());
            backend::action(
                self.tx.clone(),
                title,
                args.iter().map(|a| a.to_string()).collect(),
            );
        }
    }

    fn toggle(&mut self) {
        let Some(s) = self.state.as_ref().filter(|s| s.configured) else {
            return;
        };
        let (name, _, health) = s.features()[self.selected];
        let verb = if health == Health::Off { "on" } else { "off" };
        self.run("Aplicando", &[verb, name]);
    }

    fn start_pair(&mut self) {
        if !self.state.as_ref().is_some_and(|s| s.configured) {
            return self.open_setup();
        }
        self.pairs += 1;
        match backend::pair(self.tx.clone(), self.pairs) {
            Ok(group) => {
                self.screen = Screen::Pair {
                    id: self.pairs,
                    group,
                    code: None,
                }
            }
            Err(e) => self.message("Vincular", e),
        }
    }

    fn message(&mut self, title: &str, text: String) {
        self.screen = Screen::Message {
            title: title.into(),
            text,
            scroll: 0,
        };
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::State(state) => {
                let first = self.state.is_none();
                let configured = state.configured;
                self.state = Some(state);
                if first && !configured {
                    self.open_setup();
                }
            }
            Event::Done(title, result) => {
                self.busy = None;
                match result {
                    Err(e) => self.message(&title, e),
                    Ok(text) if title == "Diagnóstico" => self.message(&title, text),
                    Ok(_) => {}
                }
            }
            Event::PairCode(id, text, pipe) => {
                if let Screen::Pair {
                    id: current, code, ..
                } = &mut self.screen
                    && *current == id
                {
                    *code = Some((text, Some(pipe)));
                }
            }
            Event::PairEnd(id, result) => {
                if matches!(self.screen, Screen::Pair { id: current, .. } if current == id) {
                    match result {
                        Ok(()) => self.message("Vincular", "Máquinas vinculadas.".into()),
                        Err(e) => self.message("Vincular", e),
                    }
                }
            }
        }
    }

    fn on_key(&mut self, key: KeyCode) {
        match &mut self.screen {
            Screen::Main => match key {
                KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
                KeyCode::Up | KeyCode::Char('k') => self.selected = (self.selected + 4) % 5,
                KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1) % 5,
                KeyCode::Enter | KeyCode::Char(' ') => self.toggle(),
                KeyCode::Char('v') => self.start_pair(),
                KeyCode::Char('c') => self.open_setup(),
                KeyCode::Char('d') => self.run("Diagnóstico", &["doctor"]),
                KeyCode::Char('u') => self.screen = Screen::ConfirmUninstall,
                _ => {}
            },
            Screen::Setup(form) => match key {
                KeyCode::Esc => self.screen = Screen::Main,
                KeyCode::Up => form.field = (form.field + 2) % 3,
                KeyCode::Down | KeyCode::Tab => form.field = (form.field + 1) % 3,
                KeyCode::Left | KeyCode::Right => {
                    let step = if key == KeyCode::Right { 1 } else { -1i32 };
                    let cycle =
                        |v: usize, n: usize| (v as i32 + step).rem_euclid(n as i32) as usize;
                    match form.field {
                        0 => form.role = cycle(form.role, ROLES.len()),
                        2 => form.side = cycle(form.side, SIDES.len()),
                        _ => {}
                    }
                }
                KeyCode::Char(c) if form.field == 1 && (c.is_ascii_digit() || c == '.') => {
                    if form.peer.len() < 15 {
                        form.peer.push(c);
                    }
                }
                KeyCode::Backspace if form.field == 1 => {
                    form.peer.pop();
                }
                KeyCode::Enter if form.peer.parse::<std::net::Ipv4Addr>().is_ok() => {
                    let args = [
                        "setup",
                        ROLES[form.role],
                        &form.peer.clone(),
                        SIDES[form.side],
                    ]
                    .map(String::from);
                    self.screen = Screen::Main;
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    self.run("Configurando", &args);
                }
                KeyCode::Enter => form.field = 1,
                _ => {}
            },
            Screen::Pair { group, code, .. } => match (key, code) {
                (KeyCode::Char('s'), Some((_, pipe))) => {
                    if let Some(pipe) = pipe.take() {
                        backend::confirm(pipe);
                    }
                }
                (KeyCode::Esc | KeyCode::Char('n'), _) => {
                    backend::cancel(*group);
                    self.screen = Screen::Main;
                }
                _ => {}
            },
            Screen::Message { scroll, .. } => match key {
                KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => *scroll = scroll.saturating_add(1),
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.screen = Screen::Main,
                _ => {}
            },
            Screen::ConfirmUninstall => {
                self.screen = Screen::Main;
                if key == KeyCode::Char('s') {
                    self.run("Desinstalando", &["uninstall", "--yes"]);
                }
            }
        }
    }
}

fn main() -> std::io::Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut app = App::new(tx.clone());
    backend::poll_state(tx);
    let mut terminal = ratatui::init();
    let result = (|| {
        while !app.quit {
            while let Ok(e) = rx.try_recv() {
                app.on_event(e);
            }
            terminal.draw(|f| ui::draw(f, &app))?;
            if event::poll(Duration::from_millis(100))?
                && let event::Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    break;
                }
                app.on_key(key.code);
            }
            app.tick = app.tick.wrapping_add(1);
        }
        Ok(())
    })();
    if let Screen::Pair { group, .. } = app.screen {
        backend::cancel(group);
    }
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests;
