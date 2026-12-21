use crate::app::{App, PickerTarget};
use crate::keys::Mode;
use gkv::artifacts::ImageLink;
use gkv::artifacts::{classify_links, image_links, version_usage, ImageEvidence};
use gkv::model::LoadState;
use gkv::relations::relations_for;
use gkv::sources::gcloud::ArtifactVersion;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, List, ListItem, Padding, Paragraph, Wrap};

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
    // Dos líneas de cabecera: la identidad del clúster no cabe en una
    // sola en un terminal normal y quedaba cortada fuera de pantalla.
    let vertical = Layout::vertical([
        Constraint::Length(2),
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
    if app.mode == Mode::Artifacts {
        draw_artifacts(frame, vertical[1], app);
        draw_art_usage(frame, area, app);
    }
    if app.mode == Mode::Help {
        draw_help(frame, area);
    }
    if app.mode == Mode::Picker {
        draw_picker(frame, area, app);
    }
}

fn draw_header(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let context = app.context.as_deref().unwrap_or("-");
    let namespace = app.ns_filter.as_deref().unwrap_or("todos");
    let gke = app.context_identity.as_ref().and_then(|i| i.gke_parts());
    let cluster = match (&gke, app.context_identity.as_ref()) {
        (Some((_, _, cluster)), _) => format!("{cluster} (inferido)"),
        (None, Some(identity)) => identity.cluster.clone(),
        (None, None) => "-".to_string(),
    };
    // Línea 1: dónde estás mirando ahora mismo.
    let mut first = format!(
        " GKV · contexto: {context} · clúster: {cluster} · namespace: {namespace} · snapshot: {}",
        app.snapshot_time.as_deref().unwrap_or("-")
    );
    if let Some(f) = app.filter.as_deref() {
        first.push_str(&format!(" · filtro: {f}"));
    }
    // Línea 2: los proyectos. El de gcloud y el del clúster pueden no
    // coincidir; el plan exige avisarlo en lugar de suponer que son uno.
    let gcloud_project = app.current_project.as_deref().unwrap_or("-");
    let mut second = format!(" proyecto gcloud: {gcloud_project}");
    if let Some((cluster_project, location, _)) = &gke {
        second.push_str(&format!(
            " · proyecto del clúster: {cluster_project} (inferido) · ubicación: {location}"
        ));
        if app.current_project.as_deref() != Some(cluster_project.as_str()) {
            second.push_str(" · aviso: no son el mismo proyecto");
        }
    }
    if app.projects_partial {
        second.push_str(" · proyectos: parcial (limit)");
    }
    frame.render_widget(
        Paragraph::new(vec![Line::from(first), Line::from(second)])
            .style(Style::default().add_modifier(Modifier::BOLD)),
        area,
    );
}

fn draw_types(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    // Conteo por kind sobre el snapshot cargado: la columna deja de ser
    // adorno y pasa a interactuar con filtrado y conteo.
    let counts: std::collections::HashMap<&str, usize> = app
        .resources
        .iter()
        .filter(|r| app.ns_filter.as_deref().is_none_or(|ns| r.namespace == ns))
        .fold(std::collections::HashMap::new(), |mut acc, r| {
            let display = match r.raw_kind.as_str() {
                "HorizontalPodAutoscaler" => "HPA",
                other => other,
            };
            *acc.entry(display).or_insert(0) += 1;
            acc
        });
    let items: Vec<ListItem> = crate::app::KINDS
        .iter()
        .enumerate()
        .map(|(i, (label, target))| {
            let marker = if i == app.types_sel { "> " } else { "  " };
            let count = match target {
                Some(kind) => match counts.get(*kind) {
                    Some(n) => format!("{:4}", n),
                    None => format!("{:4}", 0),
                },
                None => format!("{:4}", app.resources.len()),
            };
            ListItem::new(Line::from(format!("{marker}{label} · {count}")))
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
                // 12 primeros caracteres (no bytes: un índice de char
                // como índice de bytes partiría a mitad de acento).
                {
                    let shown: String = r.name.chars().take(12).collect();
                    shown
                },
                r.namespace,
                r.state
            )))
        })
        .collect();
    let scope = app.ns_filter.as_deref().unwrap_or("todos los namespaces");
    let block = Block::default()
        .title(format!("Recursos · {scope}"))
        .borders(Borders::ALL)
        .border_style(border_style(app.focus == crate::app::Panel::Resources))
        .padding(Padding::horizontal(1));
    // Una tabla vacía tiene que decir por qué: cargando, error o vacío
    // de verdad. Nunca una lista en blanco que no explica nada.
    if items.is_empty() {
        let state = &app.resources_state;
        let text = match state.state {
            LoadState::Idle => "elige un contexto con c".to_string(),
            LoadState::Loading => format!("cargando workloads de {scope}…"),
            LoadState::Empty => format!("sin recursos en {scope}"),
            LoadState::Ready => "ningún recurso coincide con el filtro".to_string(),
            LoadState::Error | LoadState::Stale => format!(
                "error: {}",
                state.error.as_deref().unwrap_or("fuente sin respuesta")
            ),
        };
        frame.render_widget(
            Paragraph::new(text).wrap(Wrap { trim: false }).block(block),
            area,
        );
        return;
    }
    frame.render_widget(List::new(items).block(block), area);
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
            gkv::model::LoadState::Idle => vec![Line::from("pulsa e para cargar los eventos")],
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
        // Sin recurso elegido el detalle no queda vacío: muestra lo que ya
        // se sabe del contexto (kubeconfig, sin red) y sus clusters.
        (None, _) => {
            let mut l = context_lines(app);
            l.extend(clusters_block(app));
            l
        }
    };
    let para = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .title(detail_title(app))
            .borders(Borders::ALL)
            .border_style(border_style(app.focus == crate::app::Panel::Detail))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(para, area);
}

fn context_lines(app: &App) -> Vec<Line<'_>> {
    let Some(identity) = app.context_identity.as_ref() else {
        return vec![Line::from("sin contexto: pulsa c para elegir uno")];
    };
    let mut lines = vec![
        Line::from(format!("contexto: {}", identity.name)),
        Line::from(format!("clúster: {}", identity.cluster)),
        Line::from(format!(
            "namespace del kubeconfig: {}",
            identity
                .namespace
                .as_deref()
                .unwrap_or("(ninguno, kubectl usa default)")
        )),
    ];
    if let Some((project, location, cluster)) = identity.gke_parts() {
        lines.push(Line::from(format!(
            "GKE inferido: proyecto {project} · {location} · {cluster}"
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(format!(
        "workloads: {} · nodos: {} · namespaces: {}",
        app.resources_state.state, app.nodes_state.state, app.namespaces_state.state
    )));
    lines
}

fn detail_title(app: &App) -> &'static str {
    match app.detail_mode {
        crate::app::DetailMode::Summary => "Detalle",
        crate::app::DetailMode::Tree => "Detalle · árbol [t para volver]",
        crate::app::DetailMode::Events => "Detalle · eventos [e para volver]",
    }
}

fn draw_artifacts(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    use crate::app::ArtLevel;
    let rows: Vec<String> = match app.art_level {
        ArtLevel::Repos => app
            .art_repos
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let marker = if i == app.art_repo_sel { ">" } else { " " };
                let drill = if r.drillable() { "docker" } else { "listado" };
                format!(
                    "{marker} {:12} {:22} {:8} {:10} {}",
                    r.location(),
                    r.repo_name(),
                    r.format,
                    r.mode,
                    drill
                )
            })
            .collect(),
        ArtLevel::Packages => app
            .art_packages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let marker = if i == app.art_package_sel { ">" } else { " " };
                format!("{marker} {}", p.package_name())
            })
            .collect(),
        ArtLevel::Versions => {
            let counts = version_usage(&app.art_versions, &usage_links(app));
            app.art_versions
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let marker = if i == app.art_version_sel { ">" } else { " " };
                    let tags = v.tags.join(", ");
                    let usage = counts[i];
                    format!("{marker} {:18} {:2} Pods {}", digest_short(v), usage, tags)
                })
                .collect()
        }
    };
    let lines: Vec<Line> = rows.into_iter().map(Line::from).collect();
    let level = level_title(app);
    let title = format!(
        "Artifact Registry · {} · {}",
        level,
        app.current_project.as_deref().unwrap_or("-")
    );
    let list = List::new(lines).block(
        Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(list, area);
}

/// Bloque de uso de la versión elegida: qué Pods conectan y con qué
/// evidencia, según lo cargado en el snapshot.
fn draw_art_usage(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    use crate::app::ArtLevel;
    if app.art_level != ArtLevel::Versions || !app.art_usage_visible {
        return;
    }
    let Some(version) = app.art_versions.get(app.art_version_sel) else {
        return;
    };
    let mut lines: Vec<Line> = vec![Line::from(format!(
        "Usos de {} (evidencia sobre el snapshot):",
        digest_short(version)
    ))];
    // Evidencia por digest observado y por tag movido.
    let pods: Vec<_> = app
        .resources
        .iter()
        .filter(|r| r.raw_kind == "Pod")
        .cloned()
        .collect();
    let mut links = image_links(&pods);
    classify_links(&mut links, &app.art_versions);
    let target_digest = version.digest();
    let mut shown = 0;
    for l in links.iter() {
        let wanted = match (&l.observed_digest, &target_digest) {
            (Some(obs), Some(d)) if obs == d => Some(ImageEvidence::DigestMatch.label()),
            _ => None,
        };
        if wanted.is_none() {
            continue;
        }
        let pod_name = app
            .resources
            .iter()
            .find(|r| r.uid == l.pod_uid)
            .map(|r| r.name.as_str())
            .unwrap_or("?");
        lines.push(Line::from(format!(
            "  Pod/{} · {} · {}",
            pod_name,
            l.container,
            wanted.unwrap_or("")
        )));
        shown += 1;
        if shown >= 6 {
            break;
        }
    }
    if shown == 0 {
        lines.push(Line::from(
            "  (ningún Pod del snapshot observa este digest)",
        ));
    }
    lines.push(Line::from(""));
    lines.push(Line::from("[u] ocultar esta lista"));
    let block = Paragraph::new(lines).block(
        Block::default()
            .title("Uso de la versión")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray))
            .padding(Padding::horizontal(1)),
    );
    frame.render_widget(block, area);
}

fn level_title(app: &App) -> String {
    use crate::app::ArtLevel;
    let repo = app
        .art_repos
        .get(app.art_repo_sel)
        .map(|r| r.repo_name().to_string())
        .unwrap_or_default();
    let pkg = app
        .art_packages
        .get(app.art_package_sel)
        .map(|p| p.package_name().to_string())
        .unwrap_or_default();
    match app.art_level {
        ArtLevel::Repos => "repositorios".to_string(),
        ArtLevel::Packages => format!("repositorio {repo} · packages"),
        ArtLevel::Versions => {
            format!("repositorio {repo} · package {pkg} · versiones")
        }
    }
}

fn digest_short(v: &ArtifactVersion) -> String {
    match v.digest() {
        Some(d) => format!("sha256:{}…", &d[..d.len().min(8)]),
        None => "(sin digest)".to_string(),
    }
}

fn usage_links(app: &App) -> Vec<ImageLink> {
    let pods: Vec<_> = app
        .resources
        .iter()
        .filter(|r| r.raw_kind == "Pod")
        .cloned()
        .collect();
    image_links(&pods)
}

fn clusters_block(app: &App) -> Vec<Line<'_>> {
    let mut lines: Vec<Line> = vec![Line::from("")];
    let project = app.clusters_project.as_deref().unwrap_or("-");
    // El clúster del contexto actual, para marcarlo en la lista.
    let current = app
        .context_identity
        .as_ref()
        .and_then(|i| i.gke_parts())
        .map(|(_, _, cluster)| cluster);
    match app.clusters_state.state {
        LoadState::Idle => lines.push(Line::from("clusters: sin pedir (p elige proyecto)")),
        LoadState::Loading => lines.push(Line::from(format!("clusters de {project}: cargando…"))),
        LoadState::Ready => {
            lines.push(Line::from(format!("clusters GKE de {project}:")));
            for c in app.clusters.iter().take(5) {
                let here = current
                    .as_deref()
                    .is_some_and(|name| c.split(" · ").next() == Some(name));
                let mark = if here { "  ← el de tu contexto" } else { "" };
                lines.push(Line::from(format!("  {c}{mark}")));
            }
            let more = app.clusters.len().saturating_sub(5);
            if more > 0 {
                lines.push(Line::from(format!("  … y {more} más")));
            }
        }
        LoadState::Empty => lines.push(Line::from(format!("clusters de {project}: ninguno"))),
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
        Mode::Artifacts => {
            "[j/k] navegar · [Enter] abrir · [r] refrescar nivel · [Esc/q] subir o salir"
        }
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
                let detail = if target == PickerTarget::Context {
                    app.identities()
                        .iter()
                        .find(|c| &c.name == item)
                        .map(|c| match &c.namespace {
                            Some(ns) => format!(" · clúster {} · ns {}", c.cluster, ns),
                            None => format!(" · clúster {}", c.cluster),
                        })
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                lines.push(Line::from(format!("{marker}{}{}", item, detail)));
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
