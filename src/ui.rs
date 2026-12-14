use crate::app::{App, PickerTarget};
use crate::keys::Mode;
use gkv::model::LoadState;
use gkv::relations::relations_for;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, List, ListItem, Padding, Paragraph};

fn border_style(focused: bool) -> Style {
    if focused {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

pub fn draw(frame: &mut ratatui::Frame, app: &mut App) {
    // Alinear selección y filas antes de dibujar: UID sobrevive refresh.
    app.sync_selection();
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

    draw_types(frame, columns[0], app);
    draw_resources(frame, columns[1], app);
    draw_detail(frame, columns[2], app);
    draw_footer(frame, vertical[2], app);
    if app.mode == Mode::Help {
        draw_help(frame, area);
    }
    if app.mode == Mode::Picker {
        draw_picker(frame, area, app);
    }
}

fn draw_header(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let project = app.current_project.as_deref().unwrap_or("-");
    let context = app.context.as_deref().unwrap_or("-");
    let namespace = app.ns_filter.as_deref().unwrap_or("todos");
    let mut head = format!(
        " GKV · proyecto: {} · contexto: {} · namespace: {} · snapshot: {}",
        project,
        context,
        namespace,
        app.snapshot_time.as_deref().unwrap_or("-")
    );
    if app.projects_partial {
        head.push_str(" · proyectos: parcial (limit)");
    }
    let applied = app.filter.as_deref().map(|f| format!(" · filtro: {}", f));
    if let Some(extra) = applied {
        head.push_str(&extra);
    }
    frame.render_widget(
        Paragraph::new(head).style(Style::default().add_modifier(Modifier::BOLD)),
        area,
    );
}

fn draw_types(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let items: Vec<ListItem> = crate::app::KINDS
        .iter()
        .enumerate()
        .map(|(i, (label, _))| {
            let marker = if i == app.types_sel { "> " } else { "  " };
            ListItem::new(Line::from(format!("{marker}{label}")))
        })
        .collect();
    let list = List::new(items).block(
        Block::default()
            .title("Tipos")
            .borders(Borders::ALL)
            .border_style(border_style(app.focus == crate::app::Panel::Types))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(list, area);
}

fn draw_resources(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let rows = app.visible_resources();
    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let marker = if i == app.selected { "> " } else { "  " };
            ListItem::new(Line::from(format!(
                "{marker}{:<7} {:9} {:12} {:16} {}",
                gkv::model::severity(r).label(),
                r.kind,
                // Corte seguro en caracteres: los nombres K8s son ASCII,
                // pero el corte por bytes rompería en UTF-8 ajeno.
                {
                    let mut cut = r.name.chars().count().min(12);
                    while !r.name.is_char_boundary(r.name[..cut].len()) {
                        cut -= 1;
                    }
                    &r.name[..cut]
                },
                r.namespace,
                r.state
            )))
        })
        .collect();
    let list = List::new(items).block(
        Block::default()
            .title("Recursos")
            .borders(Borders::ALL)
            .border_style(border_style(app.focus == crate::app::Panel::Resources))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(list, area);
}

fn draw_detail(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let rows = app.visible_resources();
    let lines: Vec<Line> = match (rows.get(app.selected), app.detail_mode) {
        (Some(r), crate::app::DetailMode::Tree) => {
            let mut l = Vec::new();
            l.push(Line::from(format!("Árbol de {}/{}", r.kind, r.name)));
            let rels = relations_for(r, &app.resources, &app.nodes);
            if rels.is_empty() {
                l.push(Line::from("(sin relaciones declaradas en el snapshot)"));
            }
            for rel in rels {
                let mark = if rel.unresolved { "⇢" } else { "→" };
                l.push(Line::from(format!(
                    "{} {} · {} {}",
                    mark,
                    rel.to,
                    rel.evidence.label(),
                    if rel.unresolved { "[no resuelto]" } else { "" }
                )));
            }
            l.push(Line::from(""));
            l.push(Line::from("(resuelto por UID; ⇢ = referencia no resuelta)"));
            l
        }
        (Some(_r), crate::app::DetailMode::Events) => match app.events_state.state {
            gkv::model::LoadState::Loading => vec![Line::from("eventos: cargando…")],
            gkv::model::LoadState::Empty => vec![Line::from("sin eventos para este objeto")],
            gkv::model::LoadState::Error | gkv::model::LoadState::Stale => vec![
                Line::from("eventos: error de lectura"),
                Line::from(
                    app.events_state
                        .error
                        .as_deref()
                        .unwrap_or("")
                        .chars()
                        .take(160)
                        .collect::<String>(),
                ),
            ],
            gkv::model::LoadState::Ready => app
                .events
                .iter()
                .map(|e| {
                    let t = if e.kind == "Warning" { "!" } else { "·" };
                    Line::from(format!(
                        "{} {} ×{} {} {}",
                        t, e.reason, e.count, e.last, e.message
                    ))
                })
                .collect(),
        },
        (Some(r), crate::app::DetailMode::Summary) => {
            let mut l = detail_lines(r);
            l.extend(clusters_block(app));
            l
        }
        (None, _) => vec![Line::from("(sin recursos para el filtro actual)")],
    };
    let para = Paragraph::new(lines).block(
        Block::default()
            .title(detail_title(app))
            .borders(Borders::ALL)
            .border_style(border_style(app.focus == crate::app::Panel::Detail))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(para, area);
}

fn detail_title(app: &App) -> &'static str {
    match app.detail_mode {
        crate::app::DetailMode::Summary => "Detalle",
        crate::app::DetailMode::Tree => "Detalle · árbol [t para volver]",
        crate::app::DetailMode::Events => "Detalle · eventos [e para volver]",
    }
}

fn clusters_block(app: &App) -> Vec<Line<'_>> {
    let mut lines: Vec<Line> = vec![Line::from("")];
    match app.clusters_state.state {
        LoadState::Loading => lines.push(Line::from("clusters: cargando…")),
        LoadState::Ready => {
            let shown = app.clusters.iter().take(3);
            lines.push(Line::from(format!(
                "clusters de {}:",
                app.current_project.as_deref().unwrap_or("-")
            )));
            for c in shown {
                lines.push(Line::from(format!("  {}", c)));
            }
            let more = app.clusters.len().saturating_sub(3);
            if more > 0 {
                lines.push(Line::from(format!("  … y {} más", more)));
            }
        }
        LoadState::Empty => lines.push(Line::from("clusters: vacío")),
        LoadState::Error | LoadState::Stale => lines.push(Line::from(format!(
            "clusters: {} ({})",
            app.clusters_state.state,
            app.clusters_state.error.as_deref().unwrap_or("")
        ))),
    }
    lines
}

fn detail_lines<'a>(r: &'a gkv::model::ResourceView) -> Vec<Line<'a>> {
    let mut lines = vec![
        Line::from(format!("{} · {}", r.kind, r.name)),
        Line::from(format!("namespace: {}", r.namespace)),
        Line::from(format!("uid: {}", r.uid)),
        Line::from(format!("estado bruto: {}", r.state)),
    ];
    if let Some((k, n, _)) = r.owner.as_ref() {
        lines.push(Line::from(format!("owner: {}/{}", k, n)));
        lines.push(Line::from(n.clone()));
    }
    if r.kind == "Pod" {
        // Imágenes de los contenedores con nombre: base para las
        // relaciones de versión que llega con M5.
        if let Some(conts) = r.raw.pointer("/spec/containers").and_then(|c| c.as_array()) {
            for c in conts {
                let name = c.get("name").and_then(|n| n.as_str()).unwrap_or("?");
                let image = c.get("image").and_then(|i| i.as_str()).unwrap_or("?");
                lines.push(Line::from(format!("imagen {}: {}", name, image)));
            }
        }
        if let Some(pod_ip) = r.raw.pointer("/status/podIP").and_then(|p| p.as_str()) {
            lines.push(Line::from(format!("podIP: {}", pod_ip)));
        }
        if let Some(node) = r.raw.pointer("/spec/nodeName").and_then(|n| n.as_str()) {
            lines.push(Line::from(format!("node: {}", node)));
        }
    }
    lines
}

fn footer_hints(app: &App) -> &'static str {
    match app.mode {
        Mode::Filter => "[Texto] [Enter] aplicar · [Esc] cancelar",
        Mode::Picker => "[j/k] navegar · [Enter] elegir · [q/Esc] cerrar",
        Mode::Help => "[q/Esc/?] cerrar ayuda",
        Mode::Normal => {
            "[r] refrescar · [/] filtrar · [?] ayuda · [p] proyecto · [c] contexto · [n] ns"
        }
    }
}

fn draw_footer(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    // La regla del plan: el pie nunca ofrece q=salir mientras q escribe
    // en el filtro.
    use gkv::model::LoadState;
    let mut sources = Vec::new();
    for (name, state) in [
        ("gcloud", &app.projects_state),
        ("contexts", &app.contexts_state),
        ("workloads", &app.resources_state),
        ("nodes", &app.nodes_state),
    ] {
        let detail = if state.state == LoadState::Error || state.state == LoadState::Stale {
            state
                .error
                .clone()
                .unwrap_or_else(|| state.state.to_string())
        } else {
            state.state.to_string()
        };
        let short = if detail.chars().count() > 60 {
            format!("{}…", detail.chars().take(57).collect::<String>())
        } else {
            detail
        };
        sources.push(format!("{}: {}", name, short));
    }
    let footer = format!(" {} · {}", sources.join(" | "), footer_hints(app));
    frame.render_widget(Paragraph::new(footer), area);
}

fn draw_help(frame: &mut ratatui::Frame, area: Rect) {
    let text = vec![
        "GKV (M3) — sólo acciones disponibles en el modo normal:",
        "  j/k, flechas    mover selección        PgUp/PgDn, Home/End   saltos",
        "  Tab/Shift-Tab   cambiar panel          Enter                 abrir/filtrar tipo",
        "  p/c/n           elegir proyecto/contexto/namespace",
        "  /               abrir filtro           r                     refrescar",
        "  ?  o F1         esta ayuda             Esc                   quitar filtro de tipo",
        "  q  o Ctrl-C     salir (en otros modos q se escribe o cierra)",
    ];
    let lines: Vec<Line> = text.into_iter().map(Line::from).collect();
    frame.render_widget(Paragraph::new(lines), centered_frame(area, 7, 64));
}

fn draw_picker(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let target = app.picker.unwrap_or(PickerTarget::Project);
    let mut lines: Vec<Line> = Vec::new();
    match (
        app.picker_items.is_empty(),
        app.pending_projects || app.pending_contexts || app.pending_snapshot,
    ) {
        (true, true) => lines.push(Line::from("cargando…")),
        (true, false) => lines.push(Line::from(
            "sin datos (la fuente falló o el listado es vacío)",
        )),
        _ => {
            for (i, item) in app.picker_items.iter().enumerate() {
                let marker = if i == app.picker_sel { "> " } else { "  " };
                lines.push(Line::from(format!("{marker}{}", item)));
            }
        }
    }
    if target == PickerTarget::Project && app.projects_partial {
        lines.push(Line::from("(listado parcial: limit aplicado)"));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(
        "[j/k] navegar · [Enter] elegir · [q/Esc] cerrar",
    ));
    frame.render_widget(Paragraph::new(lines), centered_frame(area, 12, 70));
}

fn centered_frame(area: Rect, height: usize, width: usize) -> Rect {
    let x = (area.width.saturating_sub(width as u16)) / 2;
    let y = (area.height.saturating_sub(height as u16)) / 2;
    Rect::new(
        x,
        y,
        width.min(usize::from(area.width)) as u16,
        height.min(usize::from(area.height)) as u16,
    )
}
