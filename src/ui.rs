//! Dibujo. Usa los colores ANSI de la terminal, así sigue el tema que tenga puesto.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};

use crate::backend::{Health, State};
use crate::{App, ROLES, SIDES, Screen, Setup};

const ACCENT: Color = Color::Magenta;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn draw(f: &mut Frame, app: &App) {
    let [area] = Layout::horizontal([Constraint::Max(68)])
        .flex(Flex::Center)
        .areas(f.area());
    let [area] = Layout::vertical([Constraint::Max(21)])
        .flex(Flex::Center)
        .areas(area);
    let [header, link, list, footer] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(9),
        Constraint::Min(8),
        Constraint::Length(2),
    ])
    .areas(area);

    let state = app.state.clone().unwrap_or_default();
    draw_header(f, header, app, &state);
    draw_link(f, link, app.tick, &state);
    draw_list(f, list, app.selected, &state);
    draw_footer(f, footer, app);

    match &app.screen {
        Screen::Main => {}
        Screen::Setup(form) => draw_setup(f, form),
        Screen::Pair { code, .. } => draw_pair(f, app.tick, &state, code.as_ref()),
        Screen::Message {
            title,
            text,
            scroll,
        } => {
            let inner = modal(f, title, 64, 18, "↑↓ desplazar · esc cerrar");
            f.render_widget(
                Paragraph::new(text.as_str())
                    .wrap(Wrap { trim: false })
                    .scroll((*scroll, 0)),
                inner,
            );
        }
        Screen::ConfirmUninstall => {
            let inner = modal(f, "Desinstalar", 50, 6, "s confirmar · otra tecla cancela");
            f.render_widget(
                Paragraph::new("¿Quitar los servicios y la configuración?").centered(),
                inner,
            );
        }
    }
}

fn panel(title: &str) -> Block<'_> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().dark_gray())
        .title(Span::from(format!(" {title} ")).bold())
        .padding(Padding::horizontal(2))
}

fn draw_header(f: &mut Frame, area: Rect, app: &App, state: &State) {
    let title = Line::from(vec![
        Span::from(" ◆ stations").fg(ACCENT).bold(),
        Span::from("  dos máquinas, un escritorio").dark_gray(),
    ]);
    f.render_widget(title, area);
    let right = if let Some(busy) = &app.busy {
        Line::from(format!("{} {busy}… ", SPINNER[app.tick % SPINNER.len()])).fg(Color::Yellow)
    } else if !state.configured {
        Line::from("sin configurar ").yellow()
    } else if !state.paired {
        Line::from("sin vincular · v ").yellow()
    } else if !state.daemon {
        Line::from("daemon detenido · d ").red()
    } else if state.peer_up {
        Line::from(format!("● {} ", state.peer)).green()
    } else {
        Line::from(format!("○ {} sin respuesta ", state.peer)).red()
    };
    f.render_widget(right.alignment(Alignment::Right), area);
}

fn color(health: Health) -> Color {
    match health {
        Health::Ok => Color::Green,
        Health::Down => Color::Red,
        Health::Off => Color::DarkGray,
    }
}

/// Las dos máquinas y hacia dónde va cada cosa. La PC siempre a la izquierda.
fn draw_link(f: &mut Frame, area: Rect, tick: usize, state: &State) {
    let [pc, wires, notebook] = Layout::horizontal([
        Constraint::Length(17),
        Constraint::Min(20),
        Constraint::Length(17),
    ])
    .areas(area);

    for (rect, name, role, icon) in [
        (pc, "PC", "pc", "▣"),
        (notebook, "Notebook", "notebook", "▤"),
    ] {
        let here = state.role == role;
        let border = if here { ACCENT } else { Color::DarkGray };
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(border));
        let text = vec![
            Line::from(""),
            Line::from(icon).fg(border),
            Line::from(name).bold(),
            Line::from(if here { "esta máquina" } else { "" }).dark_gray(),
        ];
        f.render_widget(Paragraph::new(text).centered().block(block), rect);
    }

    let width = wires.width.saturating_sub(4) as usize;
    let mut lines = vec![Line::from("")];
    // Sentido de cada dato: hacia la notebook, hacia la PC o ambos.
    for (label, health, flow) in [
        ("teclado y mouse", state.kvm, Flow::Right),
        (
            "audio",
            state.audio,
            if state.plays_on_notebook() {
                Flow::Right
            } else {
                Flow::Left
            },
        ),
        ("micrófono", state.mic, Flow::Left),
        ("portapapeles", state.clip, Flow::Both),
        ("notificaciones", state.notify, Flow::Left),
    ] {
        lines.push(Line::from(wire(label, health, flow, width, tick)).fg(color(health)));
    }
    f.render_widget(Paragraph::new(lines).centered(), wires);
}

#[derive(Clone, Copy, PartialEq)]
enum Flow {
    Right,
    Left,
    Both,
}

/// Una línea con la etiqueta al medio y, si funciona, un punto que avanza.
fn wire(label: &str, health: Health, flow: Flow, width: usize, tick: usize) -> String {
    let mut wire: Vec<char> = vec![if health == Health::Ok { '─' } else { '╌' }; width];
    if health == Health::Ok && width > 0 {
        let pos = (tick / 2) % width;
        wire[if flow == Flow::Left {
            width - 1 - pos
        } else {
            pos
        }] = '●';
    }
    let text: Vec<char> = format!(" {label} ").chars().collect();
    if text.len() < width {
        let start = (width - text.len()) / 2;
        wire[start..start + text.len()].copy_from_slice(&text);
    }
    let wire: String = wire.into_iter().collect();
    let (left, right) = match flow {
        Flow::Right => (' ', '▶'),
        Flow::Left => ('◀', ' '),
        Flow::Both => ('◀', '▶'),
    };
    format!("{left}{wire}{right}")
}

fn draw_list(f: &mut Frame, area: Rect, selected: usize, state: &State) {
    let mut lines: Vec<Line> = state
        .features()
        .iter()
        .enumerate()
        .map(|(i, (_, label, health))| {
            let active = i == selected;
            let switch = if *health == Health::Off {
                "○━━ "
            } else {
                "━━● "
            };
            let status = match health {
                _ if !state.configured => "—",
                Health::Ok => "funcionando",
                Health::Down => "sin conexión",
                Health::Off => "desactivado",
            };
            let mut name = Span::from(format!("{label:<20}"));
            if active {
                name = name.add_modifier(Modifier::BOLD);
            }
            Line::from(vec![
                Span::from(if active { "▌ " } else { "  " }).fg(ACCENT),
                name,
                Span::from(switch).fg(color(*health)),
                Span::from(format!("  {status}")).fg(color(*health)),
            ])
        })
        .collect();
    let active = selected == 5;
    let device = if state.plays_on_notebook() {
        "‹ Notebook ›"
    } else {
        "‹ PC ›"
    };
    let mut name = Span::from(format!("{:<20}", "Salida de audio"));
    if active {
        name = name.add_modifier(Modifier::BOLD);
    }
    lines.push(Line::from(vec![
        Span::from(if active { "▌ " } else { "  " }).fg(ACCENT),
        name,
        Span::from(device).fg(ACCENT),
    ]));
    f.render_widget(Paragraph::new(lines).block(panel("Controles")), area);
}

fn draw_footer(f: &mut Frame, area: Rect, app: &App) {
    if !matches!(app.screen, Screen::Main) {
        return;
    }
    let mut spans = Vec::new();
    for (key, label) in [
        ("␣", "on/off"),
        ("s", "salida"),
        ("v", "vincular"),
        ("c", "config"),
        ("d", "diag"),
        ("u", "quitar"),
        ("q", "salir"),
    ] {
        spans.push(Span::from(key).fg(ACCENT).bold());
        spans.push(Span::from(format!(" {label}  ")).dark_gray());
    }
    f.render_widget(Paragraph::new(Line::from(spans)).centered(), area);
}

fn modal(f: &mut Frame, title: &str, width: u16, height: u16, hint: &str) -> Rect {
    let [area] = Layout::horizontal([Constraint::Max(width)])
        .flex(Flex::Center)
        .areas(f.area());
    let [area] = Layout::vertical([Constraint::Max(height)])
        .flex(Flex::Center)
        .areas(area);
    let block = panel(title)
        .border_style(Style::new().fg(ACCENT))
        .title_bottom(Line::from(format!(" {hint} ")).dark_gray().right_aligned())
        .padding(Padding::new(2, 2, 1, 0));
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    inner
}

fn draw_setup(f: &mut Frame, form: &Setup) {
    let inner = modal(
        f,
        "Configurar",
        60,
        8,
        "←→ cambiar · ↑↓ campo · enter buscar · esc",
    );
    let side = match SIDES[form.side] {
        "left" => "a la izquierda",
        "right" => "a la derecha",
        "top" => "arriba",
        _ => "abajo",
    };
    let fields = [
        ("Esta máquina es", format!("‹ {} ›", ROLES[form.role])),
        ("La notebook está", format!("‹ {side} ›")),
    ];
    let lines: Vec<Line> = fields
        .into_iter()
        .take(form.fields())
        .enumerate()
        .map(|(i, (label, value))| {
            let active = i == form.field;
            Line::from(vec![
                Span::from(if active { "▌ " } else { "  " }).fg(ACCENT),
                Span::from(format!("{label:<18}")).dark_gray(),
                if active {
                    Span::from(value).bold()
                } else {
                    Span::from(value)
                },
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_pair(
    f: &mut Frame,
    tick: usize,
    state: &State,
    code: Option<&(String, Option<std::process::ChildStdin>)>,
) {
    let spin = SPINNER[tick % SPINNER.len()];
    let (hint, lines) = match code {
        None => {
            let other = if state.role == "pc" {
                "la notebook"
            } else {
                "la PC"
            };
            (
                "esc cancelar",
                vec![
                    Line::from(format!("{spin} Buscando {other} en la red…")).yellow(),
                    Line::from(""),
                    Line::from("Abrí stations allá.").dark_gray(),
                ],
            )
        }
        Some((code, Some(_))) => (
            "s coincide · n cancelar",
            vec![
                Line::from("¿La otra máquina muestra este código?"),
                Line::from(""),
                Line::from(code.chars().map(|c| format!("{c} ")).collect::<String>())
                    .fg(ACCENT)
                    .bold(),
            ],
        ),
        Some(_) => (
            "esc cancelar",
            vec![Line::from(format!("{spin} Aplicando…")).yellow()],
        ),
    };
    let inner = modal(f, "Vincular", 50, 8, hint);
    f.render_widget(Paragraph::new(lines).centered(), inner);
}
