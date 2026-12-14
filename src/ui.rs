use crate::app::{App, Panel};
use crate::keys::Mode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, List, ListItem, Padding, Paragraph};

/// Datos estáticos marcados por el plan para M1: sin fuente de datos todavía.
pub const SAMPLE_PROJECT: &str = "project-demo";
pub const SAMPLE_CONTEXT: &str = "context-demo";

/// (kind, name, state) de ejemplo. Sustituidos por el snapshot real en M3.
pub const SAMPLE_KINDS: [&str; 3] = ["Deployments", "Pods", "Services"];
pub const SAMPLE_ROWS: [(&str, &str, &str); 5] = [
    ("Deployment", "api", "WARN"),
    ("Pod", "api-7d9f8c", "ERROR"),
    ("Service", "api", "OK"),
    ("ReplicaSet", "api-7d9f8", "OK"),
    ("Node", "node-b", "UNKNOWN"),
];

fn border_color(focus: Panel, this: Panel) -> ratatui::style::Style {
    if focus == this {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

pub fn draw(frame: &mut ratatui::Frame, app: &App) {
    let area = frame.area();
    let vertical = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(1),
    ])
    .split(area);

    draw_header(frame, vertical[0], app);
    let columns = Layout::horizontal([
        Constraint::Percentage(24),
        Constraint::Percentage(42),
        Constraint::Percentage(34),
    ])
    .split(vertical[1]);

    draw_types_list(frame, columns[0], app);
    draw_resources_list(frame, columns[1], app);
    draw_detail_panel(frame, columns[2], app);
    draw_footer(frame, vertical[2], app);
    if app.mode == Mode::Help {
        draw_help(frame, area);
    }
}

fn draw_header(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let header = match &app.filter {
        Some(f) => format!(
            " GKV · proyecto: {} · contexto: {} · snapshot: estático (M1) · filtro: {}",
            SAMPLE_PROJECT, SAMPLE_CONTEXT, f
        ),
        None => format!(
            " GKV · proyecto: {} · contexto: {} · snapshot: estático (M1)",
            SAMPLE_PROJECT, SAMPLE_CONTEXT
        ),
    };
    frame.render_widget(
        Paragraph::new(header).style(Style::default().add_modifier(Modifier::BOLD)),
        area,
    );
}

fn draw_types_list(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let items: Vec<ListItem> = SAMPLE_KINDS
        .iter()
        .map(|k| ListItem::new(k.to_string()))
        .collect();
    let list = List::new(items).block(
        Block::default()
            .title("Tipos")
            .borders(Borders::ALL)
            .border_style(border_color(app.focus, Panel::Types))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(list, area);
}

pub fn visible_rows(filter: Option<&str>) -> usize {
    filtered_rows(filter).len()
}
fn filtered_rows(filter: Option<&str>) -> Vec<&'static (&'static str, &'static str, &'static str)> {
    SAMPLE_ROWS
        .iter()
        .filter(|(kind, name, _)| match filter {
            None => true,
            Some(f) => kind.contains(&f.to_lowercase()) || name.contains(&f.to_lowercase()),
        })
        .collect()
}

fn draw_resources_list(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let rows = filtered_rows(app.filter.as_deref());
    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, (kind, name, state))| {
            let marker = if i == app.selected { "> " } else { "  " };
            ListItem::new(Line::from(format!("{marker}{kind:11} {name:12} {state}")))
        })
        .collect();
    let list = List::new(items).block(
        Block::default()
            .title("Recursos")
            .borders(Borders::ALL)
            .border_style(border_color(app.focus, Panel::Resources))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(list, area);
}

fn draw_detail_panel(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let rows = filtered_rows(app.filter.as_deref());
    let lines: Vec<Line> = match rows.get(app.selected) {
        Some((kind, name, state)) => vec![
            Line::from(format!("{} · {}", kind, name)),
            Line::from(format!("estado bruto: {}", state)),
            Line::from("severidad: derivada en M4"),
            Line::from("(detalle completo llega con M3)"),
        ],
        None => vec![Line::from("(sin recursos con este filtro)")],
    };
    let para = Paragraph::new(lines).block(
        Block::default()
            .title("Detalle")
            .borders(Borders::ALL)
            .border_style(border_color(app.focus, Panel::Detail))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(para, area);
}

fn footer_hints(app: &App) -> &'static str {
    match app.mode {
        Mode::Filter => "[Texto] [Enter] aplicar · [Esc] cancelar",
        Mode::Picker => "[j/k] navegar · [Enter] elegir · [q/Esc] cerrar",
        Mode::Help => "[q/Esc/?] cerrar ayuda",
        Mode::Normal => "[r] refrescar · [/] filtrar · [?] ayuda · [j/k] · [Tab] panel",
    }
}

fn draw_footer(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    // La regla del plan: el pie nunca ofrece q=salir mientras q escribe en el filtro.
    let footer = format!(
        " fuente: (sin conectar, M2) · {} · [q] salir",
        footer_hints(app)
    );
    frame.render_widget(
        Paragraph::new(footer).style(Style::default().fg(Color::Gray)),
        area,
    );
}

fn draw_help(frame: &mut ratatui::Frame, area: Rect) {
    let text = vec![
        "GKV (M1) — sólo comandos disponibles en el modo normal:",
        "  j/k, flechas    mover selección        PgUp/PgDn, Home/End   saltos",
        "  Tab/Shift-Tab   cambiar panel          Enter                 abrir",
        "  p/c/n           elegir proyecto/contexto/namespace",
        "  /               abrir filtro           r                     refrescar",
        "  ?  o F1         esta ayuda             q  o Ctrl-C           salir",
    ];
    let lines: Vec<Line> = text.into_iter().map(Line::from).collect();
    frame.render_widget(Paragraph::new(lines), centered_frame(area, 6, 62));
}

fn centered_frame(area: Rect, lines: usize, width: usize) -> Rect {
    let x = (area.width.saturating_sub(width as u16)) / 2;
    let y = (area.height.saturating_sub(lines as u16)) / 2;
    Rect::new(
        x,
        y,
        width.min(usize::from(area.width)) as u16,
        lines.min(usize::from(area.height)) as u16,
    )
}
