use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(72, 24)).unwrap();
    terminal.draw(|f| ui::draw(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    buffer
        .content()
        .chunks(72)
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n")
        .collect()
}

fn app(state: &str) -> App {
    let mut app = App::new(mpsc::channel().0);
    app.on_event(Event::State(State::parse(state)));
    app
}

const READY: &str = "configured=yes\nrole=pc\npeer=192.168.1.20\nside=right\n\
                     peer_up=ok\ndaemon=ok\npaired=yes\nkvm=ok\n\
                     audio=down\nmic=off\nclip=ok\nnotify=ok\n";

#[test]
fn shows_each_state() {
    let text = screen(&app(READY));
    println!("{text}");
    for word in ["funcionando", "sin conexión", "desactivado", "192.168.1.20"] {
        assert!(text.contains(word), "falta {word}");
    }
}

#[test]
fn unconfigured_opens_setup_and_rejects_bad_ip() {
    let mut app = app("configured=no");
    println!("{}", screen(&app));
    app.on_key(KeyCode::Down);
    for c in "1.2.x3".chars() {
        app.on_key(KeyCode::Char(c));
    }
    app.on_key(KeyCode::Enter);
    assert!(matches!(&app.screen, Screen::Setup(f) if f.peer == "1.2.3"));
    assert!(app.busy.is_none());
}

#[test]
fn small_terminal_does_not_panic() {
    let mut terminal = Terminal::new(TestBackend::new(20, 8)).unwrap();
    terminal.draw(|f| ui::draw(f, &app(READY))).unwrap();
}
