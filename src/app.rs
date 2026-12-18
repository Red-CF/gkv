use gkv::loader::{Msg, Request, SnapshotPart};
use gkv::model::{EventView, LoadState, ResourceView};
use gkv::sources::gcloud::{ArtifactPackage, ArtifactRepository, ArtifactVersion};
use gkv::sources::kubectl::ContextIdentity;
use tokio::sync::mpsc::UnboundedSender;

use crate::keys::{Action, Mode};

/// Número de filas visibles que salta PageUp/PageDown.
const PAGE: usize = 10;

/// Fila fija del panel de tipos: "All" más los kinds del MVP.
pub const KINDS: [(&str, Option<&str>); 8] = [
    ("All", None),
    ("Deployments", Some("Deployment")),
    ("Pods", Some("Pod")),
    ("Services", Some("Service")),
    ("ReplicaSets", Some("ReplicaSet")),
    ("Ingresses", Some("Ingress")),
    ("HPAs", Some("HPA")),
    ("Nodes", Some("Node")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Types,
    Resources,
    Detail,
}

/// Contenido del panel de detalle: resumen, árbol de relaciones o
/// eventos bajo demanda del recurso elegido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailMode {
    #[default]
    Summary,
    Tree,
    Events,
}

/// Estado de la pantalla Artifact Registry: tres niveles y el detalle
/// de uso de una versión. Las listas se cargan bajo selección.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ArtLevel {
    #[default]
    Repos,
    Packages,
    Versions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerTarget {
    Project,
    Context,
    Namespace,
}

#[derive(Default, Clone)]
pub struct SourceState {
    pub state: LoadState,
    pub error: Option<String>,
}

pub struct App {
    pub mode: Mode,
    pub should_quit: bool,
    /// panel with keyboard focus
    pub focus: Panel,
    /// applied filter, shown in header/footer
    pub filter: Option<String>,
    /// editable filter draft while mode == Filter
    pub draft: String,
    /// selected row in the resources table
    pub selected: usize,
    pub rows: usize,
    /// UID of the selection kept across refreshes
    pub selected_uid: Option<String>,

    pub types_sel: usize,
    pub kind_filter: Option<&'static str>,
    pub ns_filter: Option<String>,

    pub picker: Option<PickerTarget>,
    pub picker_items: Vec<String>,
    pub picker_sel: usize,

    pub gen: u64,
    pub pending_active: bool,
    pub pending_projects: bool,
    pub pending_clusters: bool,
    pub pending_contexts: bool,
    pub pending_snapshot: bool,
    pub pending_events: bool,
    pub art_mode: bool,
    pub art_level: ArtLevel,
    pub art_repos: Vec<ArtifactRepository>,
    pub art_repos_state: SourceState,
    pub art_repo_sel: usize,
    pub art_packages: Vec<ArtifactPackage>,
    pub art_packages_state: SourceState,
    pub art_package_sel: usize,
    pub art_versions: Vec<ArtifactVersion>,
    pub art_versions_state: SourceState,
    pub art_version_sel: usize,
    pub art_pending: bool,
    pub art_tag_time: Option<String>,
    pub art_usage_visible: bool,

    pub active_project: Option<String>,
    pub current_project: Option<String>,
    pub projects: Vec<String>,
    pub projects_partial: bool,
    pub projects_state: SourceState,
    pub clusters: Vec<String>,
    pub clusters_state: SourceState,

    pub context: Option<String>,
    pub contexts: Vec<ContextIdentity>,
    pub contexts_state: SourceState,
    /// Identidad del contexto activo, inferida del kubeconfig SIN red:
    /// proyecto/ubicación/clúster de la forma gke_* más el namespace
    /// por defecto. Visible incluso con el control plane inalcanzable.
    pub context_identity: Option<ContextIdentity>,
    pub namespaces: Vec<String>,
    pub namespaces_state: SourceState,

    pub resources: Vec<ResourceView>,
    pub resources_state: SourceState,
    pub nodes: Vec<ResourceView>,
    pub nodes_state: SourceState,
    pub snapshot_time: Option<String>,
    pub last_ok: bool,
    pub detail_mode: DetailMode,
    /// UID para el que ya se pidieron (o tienen) eventos.
    pub events: Vec<EventView>,
    pub events_state: SourceState,
    pub events_for_uid: Option<String>,

    pub requests: UnboundedSender<Request>,
}

impl App {
    pub fn new(requests: UnboundedSender<Request>) -> Self {
        let mut app = Self {
            mode: Mode::Normal,
            should_quit: false,
            focus: Panel::Resources,
            filter: None,
            draft: String::new(),
            selected: 0,
            rows: 0,
            selected_uid: None,
            types_sel: 0,
            kind_filter: None,
            ns_filter: None,
            picker: None,
            picker_items: Vec::new(),
            picker_sel: 0,
            gen: 0,
            pending_active: false,
            pending_projects: false,
            pending_clusters: false,
            pending_contexts: false,
            pending_snapshot: false,
            pending_events: false,
            art_mode: false,
            art_level: ArtLevel::Repos,
            art_repos: Vec::new(),
            art_repos_state: SourceState::default(),
            art_repo_sel: 0,
            art_packages: Vec::new(),
            art_packages_state: SourceState::default(),
            art_package_sel: 0,
            art_versions: Vec::new(),
            art_versions_state: SourceState::default(),
            art_version_sel: 0,
            art_pending: false,
            art_tag_time: None,
            art_usage_visible: false,
            active_project: None,
            current_project: None,
            projects: Vec::new(),
            projects_partial: false,
            projects_state: SourceState::default(),
            clusters: Vec::new(),
            clusters_state: SourceState::default(),
            context: None,
            contexts: Vec::new(),
            contexts_state: SourceState::default(),
            context_identity: None,
            namespaces: Vec::new(),
            namespaces_state: SourceState::default(),
            resources: Vec::new(),
            resources_state: SourceState::default(),
            nodes: Vec::new(),
            nodes_state: SourceState::default(),
            snapshot_time: None,
            last_ok: false,
            detail_mode: DetailMode::Summary,
            events: Vec::new(),
            events_state: SourceState::default(),
            events_for_uid: None,
            requests,
        };
        app.on_mount();
        app
    }

    fn on_mount(&mut self) {
        // Detección al abrir: proyecto activo y contextos existentes.
        self.gen += 1;
        self.pending_active = true;
        self.pending_contexts = true;
        let gen = self.gen;
        let _ = self.requests.send(Request::ActiveProject { gen });
        let _ = self.requests.send(Request::Contexts { gen });
        self.focus_contexts();
    }

    pub fn visible_resources(&self) -> Vec<&ResourceView> {
        let text = self.filter.as_deref().map(str::to_lowercase);
        self.resources
            .iter()
            .filter(|r| {
                self.kind_filter
                    .is_none_or(|k| match_kind_label(k, &r.kind))
                    && self.ns_filter.as_deref().is_none_or(|ns| r.namespace == ns)
                    && text.as_deref().is_none_or(|t| {
                        r.name.to_lowercase().contains(t)
                            || r.kind.to_lowercase().contains(t)
                            || r.namespace.to_lowercase().contains(t)
                    })
            })
            .collect()
    }

    pub fn sync_selection(&mut self) {
        let rows: Vec<String> = self
            .visible_resources()
            .iter()
            .map(|r| r.uid.clone())
            .collect();
        let count = rows.len();
        let new_selected = self
            .selected_uid
            .as_ref()
            .and_then(|uid| rows.iter().position(|u| u == uid))
            .unwrap_or_else(|| self.selected.min(count.saturating_sub(1)));
        self.selected = new_selected;
        self.rows = count;
        self.selected_uid = rows.get(self.selected).cloned();
    }

    pub fn dispatch(&mut self, action: Action) {
        use Action as A;
        match self.mode {
            Mode::Normal => self.dispatch_normal(action),
            Mode::Artifacts => self.dispatch_artifacts(action),
            Mode::Filter => match action {
                A::Input(c) => self.draft.push(c),
                A::Erase => {
                    self.draft.pop();
                }
                A::ApplyFilter => {
                    let trimmed = self.draft.trim().to_string();
                    self.filter = (!trimmed.is_empty()).then_some(trimmed);
                    self.mode = Mode::Normal;
                    self.selected_uid = None;
                    self.sync_selection();
                }
                A::Back => {
                    self.draft.clear();
                    self.mode = Mode::Normal;
                }
                A::Quit => self.should_quit = true,
                _ => {}
            },
            Mode::Picker => match action {
                A::Activate => {
                    if let Some(target) = self.picker {
                        self.confirm_picker(target);
                    }
                }
                A::Up => {
                    self.picker_sel = self.picker_sel.saturating_sub(1);
                }
                A::Down => {
                    if !self.picker_items.is_empty() {
                        self.picker_sel = (self.picker_sel + 1).min(self.picker_items.len() - 1);
                    }
                }
                A::Back => self.mode = Mode::Normal,
                A::Quit => self.should_quit = true,
                _ => {}
            },
            Mode::Help => match action {
                A::Back => self.mode = Mode::Normal,
                A::Quit => self.should_quit = true,
                _ => {}
            },
        }
    }

    /// Selección de proyecto → clusters, contexto → snapshot, namespace → filtro.
    fn confirm_picker(&mut self, target: PickerTarget) {
        let chosen = self
            .picker_items
            .get(self.picker_sel)
            .cloned()
            .unwrap_or_default();
        self.mode = Mode::Normal;
        if chosen.is_empty() {
            return;
        }
        match target {
            PickerTarget::Project => {
                self.current_project = Some(chosen);
                self.clusters.clear();
                self.clusters_state = loading();
                self.gen += 1;
                self.pending_clusters = true;
                let _ = self.requests.send(Request::Clusters {
                    gen: self.gen,
                    project: self.current_project.clone().unwrap_or_default(),
                });
            }
            PickerTarget::Context => {
                self.context_identity = self.identities().into_iter().find(|i| i.name == chosen);
                self.apply_context(chosen);
            }
            PickerTarget::Namespace => {
                // Elegir de nuevo el mismo namespace lo vuelve a quitar.
                self.ns_filter = if chosen == self.ns_filter.clone().unwrap_or_default() {
                    None
                } else {
                    Some(chosen)
                };
                self.selected_uid = None;
                self.sync_selection();
            }
        }
        self.picker = None;
    }

    fn apply_context(&mut self, context: String) {
        self.context = Some(context);
        self.ns_filter = None;
        self.selected_uid = None;
        self.namespaces.clear();
        self.namespaces_state = loading();
        self.resources.clear();
        self.resources_state = loading();
        self.nodes.clear();
        self.nodes_state = loading();
        // Los eventos pertenecen al snapshot del recurso elegido.
        self.events.clear();
        self.events_state = SourceState::default();
        self.events_for_uid = None;
        self.pending_events = false;
        self.gen += 1;
        self.pending_snapshot = true;
        let _ = self.requests.send(Request::Snapshot {
            gen: self.gen,
            context: self.context.clone().unwrap_or_default(),
        });
    }

    pub fn refresh_snapshot(&mut self) {
        let Some(context) = self.context.clone() else {
            return;
        };
        if self.pending_snapshot || self.art_mode {
            return; // mantener r pulsada no encola procesos duplicados
        }
        self.gen += 1;
        self.pending_snapshot = true;
        // Un refresco invalida cualquier carga de eventos en vuelo: sin
        // esto su respuesta tardía se descarta y el guard bloquea la
        // siguiente carga para siempre.
        self.pending_events = false;
        let _ = self.requests.send(Request::Snapshot {
            gen: self.gen,
            context,
        });
    }

    fn open_picker(&mut self, target: PickerTarget) {
        self.picker = Some(target);
        self.mode = Mode::Picker;
        self.picker_sel = 0;
        self.picker_items = self.picker_list(target);
        match (target, self.picker_items.is_empty()) {
            (PickerTarget::Project, true) if !self.pending_projects => {
                self.gen += 1;
                self.pending_projects = true;
                self.projects_state = loading();
                let _ = self.requests.send(Request::Projects { gen: self.gen });
            }
            (PickerTarget::Context, true) if !self.pending_contexts => {
                self.gen += 1;
                self.pending_contexts = true;
                self.contexts_state = loading();
                let _ = self.requests.send(Request::Contexts { gen: self.gen });
            }
            (PickerTarget::Namespace, true) if self.context.is_some() && !self.pending_snapshot => {
                // Namespaces llegan con el snapshot; si no están en memoria,
                // repetir el snapshot es la vía de carga.
                self.refresh_snapshot();
            }
            _ => {}
        }
    }

    pub fn picker_list(&self, target: PickerTarget) -> Vec<String> {
        match target {
            PickerTarget::Project => self.projects.clone(),
            PickerTarget::Context => self
                .identities()
                .into_iter()
                .map(|i| i.name.clone())
                .collect(),
            PickerTarget::Namespace => self.namespaces.clone(),
        }
    }

    pub fn identities(&self) -> Vec<ContextIdentity> {
        self.contexts.clone()
    }

    fn dispatch_normal(&mut self, action: Action) {
        use Action as A;
        match action {
            A::Quit => self.should_quit = true,
            // Esc retrocede un nivel: sale del filtro activo de kind.
            A::Back => {
                self.kind_filter = None;
                self.selected_uid = None;
                self.sync_selection();
            }
            // Panel con foco: Tipos mueve su propio cursor; el resto de
            // paneles comparten la fila de recursos.
            A::Up => {
                if self.focus == Panel::Types {
                    self.types_sel = self.types_sel.saturating_sub(1);
                } else {
                    self.move_up();
                }
            }
            A::Down => {
                if self.focus == Panel::Types {
                    self.types_sel = (self.types_sel + 1).min(crate::app::KINDS.len() - 1);
                } else {
                    self.move_down();
                }
            }
            A::PageUp => {
                self.selected = self.selected.saturating_sub(PAGE);
                self.sync_selection();
            }
            A::PageDown => {
                if self.rows > 0 {
                    self.selected = (self.selected + PAGE).min(self.rows - 1);
                    self.sync_selection();
                }
            }
            A::Home => {
                self.selected = 0;
                self.sync_selection();
            }
            A::End => {
                self.selected = self.rows.saturating_sub(1);
                self.sync_selection();
            }
            A::FocusNext => {
                self.focus = match self.focus {
                    Panel::Types => Panel::Resources,
                    Panel::Resources => Panel::Detail,
                    Panel::Detail => Panel::Types,
                }
            }
            A::FocusPrev => {
                self.focus = match self.focus {
                    Panel::Types => Panel::Detail,
                    Panel::Resources => Panel::Types,
                    Panel::Detail => Panel::Resources,
                }
            }
            A::Activate => match self.focus {
                Panel::Types => {
                    self.types_sel = self.types_sel.min(KINDS.len() - 1);
                    let (_, kind) = KINDS[self.types_sel];
                    self.kind_filter = kind;
                    self.selected_uid = None;
                    self.sync_selection();
                }
                Panel::Resources => self.focus = Panel::Detail,
                Panel::Detail => {}
            },
            A::OpenFilter => {
                self.draft = self.filter.clone().unwrap_or_default();
                self.mode = Mode::Filter;
            }
            A::ShowHelp => self.mode = Mode::Help,
            A::PickProject => self.open_picker(PickerTarget::Project),
            A::PickContext => self.open_picker(PickerTarget::Context),
            A::PickNamespace => self.open_picker(PickerTarget::Namespace),
            A::Refresh => self.refresh_snapshot(),
            A::ShowTree => self.set_detail(DetailMode::Tree),
            A::ShowEvents => self.set_detail(DetailMode::Events),
            A::OpenArtifacts => self.open_artifacts(),
            A::Input(_) | A::Erase | A::ApplyFilter | A::ShowUsage => {}
        }
    }

    fn move_up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
        self.sync_selection();
    }

    fn move_down(&mut self) {
        if self.rows > 0 {
            self.selected = (self.selected + 1).min(self.rows - 1);
            self.sync_selection();
        }
    }

    /// Abre la pantalla de Artifact Registry y pide los repositorios una
    /// sola vez por generación.
    fn open_artifacts(&mut self) {
        self.art_mode = true;
        self.mode = Mode::Artifacts;
        self.art_level = ArtLevel::Repos;
        if !self.art_pending && self.art_repos.is_empty() {
            self.art_pending = true;
            self.gen += 1;
            self.art_repos_state = loading();
            let _ = self.requests.send(Request::ArtRepos { gen: self.gen });
        }
    }

    /// Navegación de la pantalla Artifact Registry: bajar y subir niveles,
    /// refrescar el nivel visible y salir con Esc o q.
    fn dispatch_artifacts(&mut self, action: Action) {
        use Action as A;
        match action {
            A::Quit => self.should_quit = true,
            A::Back => self.art_back(),
            A::Up => match self.art_level {
                ArtLevel::Repos => self.art_repo_sel = self.art_repo_sel.saturating_sub(1),
                ArtLevel::Packages => self.art_package_sel = self.art_package_sel.saturating_sub(1),
                ArtLevel::Versions => self.art_version_sel = self.art_version_sel.saturating_sub(1),
            },
            A::Down => match self.art_level {
                ArtLevel::Repos => {
                    if !self.art_repos.is_empty() {
                        self.art_repo_sel = (self.art_repo_sel + 1).min(self.art_repos.len() - 1);
                    }
                }
                ArtLevel::Packages => {
                    if !self.art_packages.is_empty() {
                        self.art_package_sel =
                            (self.art_package_sel + 1).min(self.art_packages.len() - 1);
                    }
                }
                ArtLevel::Versions => {
                    if !self.art_versions.is_empty() {
                        self.art_version_sel =
                            (self.art_version_sel + 1).min(self.art_versions.len() - 1);
                    }
                }
            },
            A::Activate => match self.art_level {
                ArtLevel::Repos => self.open_art_packages_for_selection(),
                ArtLevel::Packages => self.open_art_versions_for_selection(),
                ArtLevel::Versions => {} // el detalle de versión vive en la misma pantalla
            },
            A::Refresh => self.art_refresh_level(),
            A::ShowUsage => {
                if self.art_level == ArtLevel::Versions {
                    self.art_usage_visible = !self.art_usage_visible;
                }
            }
            A::Input(_) | A::Erase | A::ApplyFilter => {}
            _ => {}
        }
    }

    fn art_back(&mut self) {
        match self.art_level {
            ArtLevel::Repos => {
                self.art_mode = false;
                self.mode = Mode::Normal;
            }
            ArtLevel::Packages => self.art_level = ArtLevel::Repos,
            ArtLevel::Versions => self.art_level = ArtLevel::Packages,
        }
    }

    fn art_refresh_level(&mut self) {
        if self.art_pending {
            return;
        }
        self.gen += 1;
        match self.art_level {
            ArtLevel::Repos => {
                self.art_repos_state = loading();
                self.art_pending = true;
                let _ = self.requests.send(Request::ArtRepos { gen: self.gen });
            }
            ArtLevel::Packages => self.open_art_packages_for_selection(),
            ArtLevel::Versions => self.open_art_versions_for_selection(),
        }
    }

    fn open_art_packages_for_selection(&mut self) {
        let Some(repo) = self.art_repos.get(self.art_repo_sel) else {
            return;
        };
        if !repo.drillable() {
            // Solo Docker standard abre packages: el resto se lista con
            // su modo y una cobertura explícita.
            return;
        }
        self.art_level = ArtLevel::Packages;
        self.art_packages.clear();
        self.art_packages_state = loading();
        self.art_pending = true;
        self.gen += 1;
        let _ = self.requests.send(Request::ArtPackages {
            gen: self.gen,
            location: repo.location().to_string(),
            repository: repo.repo_name().to_string(),
        });
    }

    fn open_art_versions_for_selection(&mut self) {
        let Some(pkg) = self.art_packages.get(self.art_package_sel) else {
            return;
        };
        self.art_level = ArtLevel::Versions;
        self.art_versions.clear();
        self.art_versions_state = loading();
        self.art_pending = true;
        self.gen += 1;
        let _ = self.requests.send(Request::ArtVersions {
            gen: self.gen,
            location: self.art_repos[self.art_repo_sel].location().to_string(),
            repository: self.art_repos[self.art_repo_sel].repo_name().to_string(),
            package: pkg.package_name().to_string(),
        });
    }

    /// Cambia el panel de detalle y carga eventos solo la primera vez
    /// para el UID elegido.
    fn set_detail(&mut self, mode: DetailMode) {
        self.detail_mode = mode;
        if mode == DetailMode::Events {
            self.load_events_if_needed();
        }
    }

    pub fn load_events_if_needed(&mut self) {
        let Some(selected) = self
            .visible_resources()
            .get(self.selected)
            .cloned()
            .map(|r| (r.uid.clone(), r.namespace.clone()))
        else {
            return;
        };
        let (uid, namespace) = selected;
        if self.events_for_uid.as_deref() == Some(uid.as_str())
            && matches!(
                self.events_state.state,
                LoadState::Ready | LoadState::Empty | LoadState::Loading
            )
        {
            return; // ya cargados (o en vuelo): no duplicar procesos.
                    // En Error o Stale un nuevo e reintenta en vez de bloquearse.
        }
        if self.pending_events {
            return;
        }
        self.gen += 1;
        self.pending_events = true;
        self.events_for_uid = Some(uid.clone());
        self.events.clear();
        self.events_state = loading();
        let _ = self.requests.send(Request::Events {
            gen: self.gen,
            context: self.context.clone().unwrap_or_default(),
            namespace,
            uid,
        });
    }

    fn focus_contexts(&mut self) {
        // tras la detección inicial el foco vuelve a Recursos
        self.focus = Panel::Resources;
    }

    /// Respuestas del worker. Cada una se descarta si su generación
    /// quedó obsoleta por un cambio posterior de proyecto o contexto.
    pub fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::ActiveProject { gen, result } => {
                if gen != self.gen {
                    return;
                }
                self.pending_active = false;
                if self.active_project.is_none() {
                    self.active_project = result.ok().filter(|s| !s.is_empty());
                    if self.current_project.is_none() {
                        self.current_project = self.active_project.clone();
                    }
                }
            }
            Msg::Projects { gen, result } => {
                if gen != self.gen {
                    return;
                }
                self.pending_projects = false;
                match result {
                    Ok((list, partial)) => {
                        self.projects = list.iter().map(|p| p.id.clone()).collect();
                        self.projects_partial = partial;
                        self.projects_state = ready_or_empty(&self.projects);
                    }
                    Err(e) => {
                        self.projects_state = error_state(e.to_string());
                    }
                }
                if self.picker == Some(PickerTarget::Project) {
                    self.picker_items = self.projects.clone();
                }
            }
            Msg::Clusters { gen, result, .. } => {
                if gen != self.gen {
                    return;
                }
                self.pending_clusters = false;
                match result {
                    Ok(list) => {
                        self.clusters = list;
                        self.clusters_state = ready_or_empty(&self.clusters);
                    }
                    Err(e) => {
                        self.clusters_state = error_state(e.to_string());
                    }
                }
            }
            Msg::Contexts { gen, result } => {
                if gen != self.gen {
                    return;
                }
                self.pending_contexts = false;
                match result {
                    Ok(load) => {
                        self.contexts = load.identities;
                        self.contexts_state = ready_or_empty(&self.contexts);
                        if self.context.is_none() {
                            let initial = load
                                .current
                                .filter(|c| !c.is_empty())
                                .or_else(|| self.contexts.first().map(|c| c.name.clone()));
                            if let Some(c) = initial {
                                let gen = self.gen;
                                self.context = Some(c.clone());
                                self.context_identity =
                                    self.identities().into_iter().find(|i| i.name == c);
                                self.pending_snapshot = true;
                                let _ = self.requests.send(Request::Snapshot { gen, context: c });
                            }
                        }
                        if self.picker == Some(PickerTarget::Context) {
                            self.picker_items = self
                                .identities()
                                .into_iter()
                                .map(|c| c.name.clone())
                                .collect();
                        }
                    }
                    Err(e) => {
                        self.contexts_state = error_state(e.to_string());
                    }
                }
            }
            Msg::Events { gen, result } => {
                if gen != self.gen {
                    return;
                }
                self.pending_events = false;
                match result {
                    Ok(events) => {
                        self.events = events;
                        self.events_state = if self.events.is_empty() {
                            // Sin eventos es un resultado normal, no un
                            // error de permiso.
                            SourceState {
                                state: LoadState::Empty,
                                error: None,
                            }
                        } else {
                            SourceState {
                                state: LoadState::Ready,
                                error: None,
                            }
                        };
                    }
                    Err(e) => {
                        self.events_state = error_state(e.to_string());
                    }
                }
            }
            Msg::ArtRepos { gen, result } => {
                if gen != self.gen || !self.art_mode {
                    return;
                }
                self.art_pending = false;
                match result {
                    Ok(repos) => {
                        self.art_repos = repos;
                        self.art_repo_sel = self
                            .art_repo_sel
                            .min(self.art_repos.len().saturating_sub(1));
                        self.art_repos_state = ready_or_empty(&self.art_repos);
                    }
                    Err(e) => {
                        self.art_repos_state = error_state(e.to_string());
                    }
                }
            }
            Msg::ArtPackages {
                gen,
                location,
                repository,
                result,
            } => {
                if gen != self.gen || !self.art_mode {
                    return;
                }
                self.art_pending = false;
                match result {
                    Ok(packages) => {
                        self.art_packages = packages;
                        self.art_package_sel = self
                            .art_package_sel
                            .min(self.art_packages.len().saturating_sub(1));
                        self.art_packages_state = ready_or_empty(&self.art_packages);
                    }
                    Err(e) => {
                        self.art_packages_state = error_state(e.to_string());
                    }
                }
                let _ = (location, repository);
            }
            Msg::ArtVersions {
                gen,
                result,
                location,
                repository,
                package,
            } => {
                if gen != self.gen || !self.art_mode {
                    return;
                }
                self.art_pending = false;
                match result {
                    Ok(load) => {
                        self.art_versions = load.versions;
                        self.art_version_sel = self
                            .art_version_sel
                            .min(self.art_versions.len().saturating_sub(1));
                        self.art_versions_state = ready_or_empty(&self.art_versions);
                        self.art_tag_time = Some(hhmmss(load.tag_time));
                    }
                    Err(e) => {
                        self.art_versions_state = error_state(e.to_string());
                    }
                }
                let _ = (location, repository, package);
            }
            Msg::Snapshot { gen, context, part } => {
                if gen != self.gen || Some(context.as_str()) != self.context.as_deref() {
                    return; // respuesta tardía de un contexto anterior
                }
                match part {
                    SnapshotPart::Namespaces(result) => match result {
                        Ok(ns) => {
                            self.namespaces = ns;
                            self.namespaces_state = ready_or_empty(&self.namespaces);
                        }
                        Err(e) => self.namespaces_state = error_state(e.to_string()),
                    },
                    // La parte principal libera el guard: la siguiente
                    // petición de snapshot ya no espera a nodos ni namespaces.
                    SnapshotPart::Resources { items, time } => {
                        self.pending_snapshot = false;
                        self.snapshot_time = Some(hhmmss(time));
                        match items {
                            Ok(new) => {
                                self.resources = new;
                                self.resources_state = ready_or_empty(&self.resources);
                                self.last_ok = true;
                            }
                            Err(e) => {
                                self.last_ok = false;
                                if self.resources.is_empty() {
                                    self.resources_state = error_state(e.to_string());
                                } else {
                                    self.resources_state = stale_state(e.to_string());
                                }
                            }
                        }
                        if self.picker == Some(PickerTarget::Namespace) {
                            self.picker_items = self.namespaces.clone();
                        }
                        self.sync_selection();
                    }
                    SnapshotPart::Nodes(result) => match result {
                        Ok(new) => {
                            self.nodes = new;
                            self.nodes_state = ready_or_empty(&self.nodes);
                        }
                        Err(e) => {
                            if self.nodes.is_empty() {
                                self.nodes_state = error_state(e.to_string());
                            } else {
                                self.nodes_state = stale_state(e.to_string());
                            }
                        }
                    },
                }
            }
        }
    }
}

fn match_kind_label(label: &str, kind: &str) -> bool {
    KINDS
        .iter()
        .any(|(label_iter, target)| *label_iter == label && *target == Some(kind))
}

fn ready_or_empty(list: &[impl Sized]) -> SourceState {
    if list.is_empty() {
        SourceState {
            state: LoadState::Empty,
            error: None,
        }
    } else {
        SourceState {
            state: LoadState::Ready,
            error: None,
        }
    }
}

fn error_state(detail: String) -> SourceState {
    SourceState {
        state: LoadState::Error,
        error: Some(detail),
    }
}

fn stale_state(detail: String) -> SourceState {
    SourceState {
        state: LoadState::Stale,
        error: Some(detail),
    }
}

fn loading() -> SourceState {
    SourceState {
        state: LoadState::Loading,
        error: None,
    }
}

fn hhmmss(t: std::time::SystemTime) -> String {
    let secs = t
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day_secs = secs % 86_400;
    format!(
        "{:02}:{:02}:{:02} UTC",
        day_secs / 3_600,
        (day_secs / 60) % 60,
        day_secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn test_app() -> App {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(tx);
        app.gen = 1; // sin respuestas automáticas en el test
        app.pending_snapshot = false;
        app.pending_contexts = false;
        app.pending_active = false;
        app
    }

    #[test]
    fn filtro_enter_aplica_y_esc_restaura() {
        let mut app = test_app();
        app.draft.push_str("api");
        app.dispatch(Action::OpenFilter);
        app.dispatch(Action::Input('a'));
        app.draft = "api".to_string();
        app.dispatch(Action::ApplyFilter);
        assert_eq!(app.filter.as_deref(), Some("api"));
        assert_eq!(app.mode, Mode::Normal);

        // Esc restaura el filtro previo sin aplicarlo.
        app.dispatch(Action::OpenFilter);
        app.draft = "otra".to_string();
        app.dispatch(Action::Back);
        assert_eq!(app.filter.as_deref(), Some("api"));
        assert_eq!(app.draft, "");
    }

    #[test]
    fn confirm_namespace_segunda_vez_quita_el_filtro() {
        let mut app = test_app();
        app.namespaces = vec!["default".to_string(), "app".to_string()];
        app.open_picker(PickerTarget::Namespace);
        app.picker_items = app.namespaces.clone();
        app.picker_sel = 1; // "app"
        app.confirm_picker(PickerTarget::Namespace);
        assert_eq!(app.ns_filter.as_deref(), Some("app"));
        app.open_picker(PickerTarget::Namespace);
        app.picker_items = app.namespaces.clone();
        app.picker_sel = 1;
        app.confirm_picker(PickerTarget::Namespace);
        assert_eq!(app.ns_filter, None);
    }

    #[test]
    fn refresh_con_carga_en_curso_no_encola_duplicados() {
        let mut app = test_app();
        app.context = Some("ctx".to_string());
        app.pending_snapshot = true;
        app.refresh_snapshot();
        assert!(app.pending_snapshot);
        assert_eq!(app.gen, 1); // sin cambio de generación: nada encolado

        app.pending_snapshot = false;
        app.refresh_snapshot();
        assert!(app.pending_snapshot);
        assert_eq!(app.gen, 2);
    }

    #[test]
    fn snapshot_tardio_de_otro_contexto_se_descarta() {
        use gkv::loader::SnapshotPart;
        let mut app = test_app();
        app.context = Some("nuevo-ctx".to_string());
        let time = std::time::SystemTime::now();
        // respuesta con el contexto anterior
        let prev = gkv::loader::Msg::Snapshot {
            gen: app.gen,
            context: "ctx-anterior".to_string(),
            part: SnapshotPart::Resources {
                items: Ok(vec![]),
                time,
            },
        };
        app.handle_msg(prev);
        // La respuesta tardía no se aplica: la espera sigue pendiente y
        // los datos siguen vacíos o intactos.
        assert_eq!(app.context.as_deref(), Some("nuevo-ctx"));
        assert!(app.snapshot_time.is_none());
        assert!(app.resources.is_empty());
    }
}

#[cfg(test)]
mod msg_tests {
    use super::*;
    use gkv::loader::{ContextsLoad, Msg, SnapshotPart};
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn contexts_response_fija_contexto_lanza_snapshot() {
        let (tx, mut rx) = mpsc::unbounded_channel::<Request>();
        let mut app = App::new(tx);
        // descartar los requests de arranque
        while rx.try_recv().is_ok() {}

        let gen = app.gen;
        app.handle_msg(Msg::Contexts {
            gen,
            result: Ok(ContextsLoad {
                current: Some("ctx-demo".to_string()),
                identities: vec![ContextIdentity {
                    name: "ctx-demo".to_string(),
                    cluster: "gke_p1_europa_c1".to_string(),
                    namespace: Some("default".to_string()),
                }],
            }),
        });
        assert_eq!(app.context.as_deref(), Some("ctx-demo"));
        assert_eq!(app.contexts_state.state, LoadState::Ready);
        assert!(app.pending_snapshot, "un contexto implica snapshot");
        let req = rx.recv().await.expect("snapshot request");
        assert!(matches!(req, Request::Snapshot { context, .. } if context == "ctx-demo"));
    }

    #[tokio::test]
    async fn snapshot_response_aplica_datos() {
        let (tx, _rx) = mpsc::unbounded_channel::<Request>();
        let mut app = App::new(tx);
        app.context = Some("ctx".to_string());
        let gen = app.gen;
        app.handle_msg(Msg::Snapshot {
            gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Namespaces(Ok(vec!["default".to_string()])),
        });
        app.handle_msg(Msg::Snapshot {
            gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Resources {
                items: Ok(vec![view("Pod", "p1")]),
                time: std::time::SystemTime::now(),
            },
        });
        app.handle_msg(Msg::Snapshot {
            gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Nodes(Ok(vec![view("Node", "n1")])),
        });
        assert_eq!(app.resources.len(), 1);
        assert_eq!(app.namespaces, vec!["default"]);
        assert_eq!(app.nodes.len(), 1);
        assert_eq!(app.resources_state.state, LoadState::Ready);
        assert!(app.snapshot_time.is_some());
    }

    fn view(kind: &str, name: &str) -> gkv::model::ResourceView {
        gkv::model::ResourceView {
            raw_kind: kind.to_string(),
            kind: kind.to_string(),
            name: name.to_string(),
            namespace: "app".to_string(),
            uid: format!("uid-{name}"),
            owner: None,
            state: "?".into(),
            raw: serde_json::json!({}),
        }
    }
}

#[cfg(test)]
mod stale_tests {
    use super::*;
    use gkv::loader::{Msg, SnapshotPart};
    use gkv::sources::SourceError;
    use tokio::sync::mpsc;

    fn pod(name: &str) -> gkv::model::ResourceView {
        let raw = serde_json::json!({
            "kind": "Pod",
            "metadata": {"name": name, "namespace": "app", "uid": format!("u-{name}")},
            "status": {"phase": "Running"}
        });
        gkv::model::ResourceView::from_value(&raw).unwrap()
    }

    #[tokio::test]
    async fn snapshot_error_con_datos_previos_deja_el_ultimo_valido() {
        let (tx, _rx) = mpsc::unbounded_channel::<Request>();
        let mut app = App::new(tx);
        app.context = Some("ctx".to_string());
        let gen = app.gen;
        // primero un snapshot válido
        app.handle_msg(Msg::Snapshot {
            gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Namespaces(Ok(vec!["default".to_string()])),
        });
        app.handle_msg(Msg::Snapshot {
            gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Resources {
                items: Ok(vec![pod("a")]),
                time: std::time::SystemTime::UNIX_EPOCH,
            },
        });
        app.handle_msg(Msg::Snapshot {
            gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Nodes(Ok(vec![])),
        });
        // los errores de snapshot llegan tras un refresh (nueva generación)
        app.refresh_snapshot();
        app.handle_msg(Msg::Snapshot {
            gen: gen + 1,
            context: "ctx".to_string(),
            part: SnapshotPart::Namespaces(Err(SourceError::Timeout {
                source: "kubectl namespaces",
            })),
        });
        app.handle_msg(Msg::Snapshot {
            gen: gen + 1,
            context: "ctx".to_string(),
            part: SnapshotPart::Resources {
                items: Err(SourceError::Timeout {
                    source: "kubectl workloads",
                }),
                time: std::time::SystemTime::UNIX_EPOCH,
            },
        });
        app.handle_msg(Msg::Snapshot {
            gen: gen + 1,
            context: "ctx".to_string(),
            part: SnapshotPart::Nodes(Err(SourceError::Timeout {
                source: "kubectl nodes",
            })),
        });
        // El estado es Stale con datos previos y Error sin ellos; en ambos
        // casos los datos del último snapshot válido quedan intactos.
        assert_eq!(app.resources_state.state, LoadState::Stale);
        assert_eq!(app.nodes_state.state, LoadState::Error);
        assert_eq!(app.resources_state.error.as_deref(), Some("kubectl workloads: la llamada superó el plazo y el proceso fue matado. Reintenta o sube --timeout."));
        assert_eq!(app.resources[0].name, "a");
        assert_eq!(app.nodes.len(), 0);
        assert_eq!(app.namespaces_state.state, LoadState::Error);
        // el UID de la selección sobrevive
        assert_eq!(app.selected_uid.as_deref(), Some("u-a"));
    }

    #[tokio::test]
    async fn snapshot_error_sin_datos_previos_es_error() {
        let (tx, _rx) = mpsc::unbounded_channel::<Request>();
        let mut app = App::new(tx);
        app.context = Some("ctx".to_string());
        app.handle_msg(Msg::Snapshot {
            gen: app.gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Namespaces(Ok(vec![])),
        });
        app.handle_msg(Msg::Snapshot {
            gen: app.gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Resources {
                items: Err(SourceError::Timeout {
                    source: "kubectl workloads",
                }),
                time: std::time::SystemTime::UNIX_EPOCH,
            },
        });
        app.handle_msg(Msg::Snapshot {
            gen: app.gen,
            context: "ctx".to_string(),
            part: SnapshotPart::Nodes(Ok(vec![])),
        });
        assert_eq!(app.resources_state.state, LoadState::Error);
        // vacío legítimo en nodes no se confunde con error
        assert_eq!(app.nodes_state.state, LoadState::Empty);
    }
}

#[cfg(test)]
mod types_nav_tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn tipos_con_foco_mueven_su_cursor_y_enter_filtran() {
        let (tx, _rx) = mpsc::unbounded_channel::<Request>();
        let mut app = App::new(tx);
        app.focus = Panel::Types;
        assert_eq!(app.types_sel, 0);

        app.dispatch(Action::Down);
        app.dispatch(Action::Down);
        assert_eq!(
            app.types_sel, 2,
            "Pods en la tercera fila (All, Deploys, Pods)"
        );
        // j/k equivalen en el panel enfocado
        app.dispatch(Action::Up);
        assert_eq!(app.types_sel, 1);

        // Enter aplica el filtro de ese kind
        app.dispatch(Action::Activate);
        assert_eq!(app.kind_filter, Some("Deployment"));
        assert_eq!(app.focus, Panel::Types);

        // El tabulador al panel de recursos devuelve el Up/Down a la tabla
        app.focus = Panel::Resources;
        app.types_sel = 0;
        app.move_down();
        let _ = &app.selected;
    }
}
