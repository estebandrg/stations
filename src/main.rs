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
    pub side: usize,
}

impl Setup {
    /// La notebook no elige lado: lo decide la PC al vincular.
    pub fn fields(&self) -> usize {
        if ROLES[self.role] == "pc" { 2 } else { 1 }
    }
}

/// Con batería es, casi siempre, la notebook.
fn has_battery() -> bool {
    std::fs::read_dir("/sys/class/power_supply").is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("BAT"))
    })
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
    pair_after_setup: bool,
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
            pair_after_setup: false,
            tx,
        }
    }

    fn open_setup(&mut self) {
        let s = self.state.clone().unwrap_or_default();
        let guess = usize::from(has_battery());
        self.screen = Screen::Setup(Setup {
            field: 0,
            role: ROLES.iter().position(|r| *r == s.role).unwrap_or(guess),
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

    fn switch_output(&mut self) {
        if let Some(s) = self.state.as_ref().filter(|s| s.configured) {
            let other = s.other_output();
            self.run("Cambiando salida", &["output", other]);
        }
    }

    fn start_pair(&mut self) {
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
                let (configured, paired) = (state.configured, state.paired);
                self.state = Some(state);
                // Al abrir sin vincular, se pone a buscar a la otra máquina.
                if first && !configured {
                    self.open_setup();
                } else if first && !paired {
                    self.start_pair();
                }
            }
            Event::Done(title, result) => {
                self.busy = None;
                // Solo vale para esta acción, haya salido bien o mal.
                let pair = std::mem::take(&mut self.pair_after_setup);
                match result {
                    Err(e) => self.message(&title, e),
                    Ok(text) if title == "Diagnóstico" => self.message(&title, text),
                    Ok(_) if pair => self.start_pair(),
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
                KeyCode::Up | KeyCode::Char('k') => self.selected = (self.selected + 5) % 6,
                KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1) % 6,
                KeyCode::Enter | KeyCode::Char(' ') if self.selected == 5 => self.switch_output(),
                KeyCode::Enter | KeyCode::Char(' ') => self.toggle(),
                KeyCode::Char('s') => self.switch_output(),
                KeyCode::Char('v') if self.state.as_ref().is_some_and(|s| s.configured) => {
                    self.start_pair()
                }
                KeyCode::Char('v') => self.open_setup(),
                KeyCode::Char('c') => self.open_setup(),
                KeyCode::Char('d') => self.run("Diagnóstico", &["doctor"]),
                KeyCode::Char('u') => self.screen = Screen::ConfirmUninstall,
                _ => {}
            },
            Screen::Setup(form) => match key {
                KeyCode::Esc => self.screen = Screen::Main,
                KeyCode::Up | KeyCode::Down | KeyCode::Tab => {
                    form.field = (form.field + 1) % form.fields()
                }
                KeyCode::Left | KeyCode::Right => {
                    let step = if key == KeyCode::Right { 1 } else { -1i32 };
                    let cycle =
                        |v: usize, n: usize| (v as i32 + step).rem_euclid(n as i32) as usize;
                    if form.field == 0 {
                        form.role = cycle(form.role, ROLES.len());
                    } else {
                        form.side = cycle(form.side, SIDES.len());
                    }
                }
                KeyCode::Enter => {
                    let (role, side) = (ROLES[form.role], SIDES[form.side]);
                    self.screen = Screen::Main;
                    self.pair_after_setup = true;
                    self.run("Configurando", &["setup", role, side]);
                }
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
