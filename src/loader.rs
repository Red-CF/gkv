//! Worker dedicado: un solo hilo tokio que ejecuta los comandos de
//! fuentes. La TUI envía peticiones y recoge respuestas por canales;
//! el teclado nunca se bloquea. Todo gcloud se procesa secuencialmente
//! por contrato (un worker = un comando a la vez).

use std::time::{Duration, SystemTime};

use tokio::sync::mpsc;

use crate::model::{EventView, ResourceView};
use crate::sources::{
    gcloud::{ArtifactPackage, ArtifactRepository, ArtifactTag, ArtifactVersion, Gcloud, Project},
    kubectl::{self, Kubectl},
    SourceError,
};

pub type Gen = u64;

#[derive(Debug)]
pub enum Request {
    ActiveProject {
        gen: Gen,
    },
    Projects {
        gen: Gen,
    },
    Clusters {
        gen: Gen,
        project: String,
    },
    Contexts {
        gen: Gen,
    },
    /// Un snapshot completo del contexto: namespaces, workloads y nodes.
    /// Cada parte lleva su propio resultado; un fallo no borra las demás.
    /// `namespace: None` pide todo el clúster; solo con elección explícita.
    Snapshot {
        gen: Gen,
        context: String,
        namespace: Option<String>,
    },
    /// Eventos bajo demanda: solo para el objeto seleccionado.
    Events {
        gen: Gen,
        context: String,
        namespace: String,
        uid: String,
    },
    /// Repositorios de Artifact Registry del proyecto.
    ArtRepos {
        gen: Gen,
    },
    /// Packages de un repositorio Docker, bajo selección.
    ArtPackages {
        gen: Gen,
        location: String,
        repository: String,
    },
    /// Versiones y tags de un package, en dos lecturas secuenciales.
    ArtVersions {
        gen: Gen,
        location: String,
        repository: String,
        package: String,
    },
}

pub struct EventsLoad {
    pub events: Result<Vec<EventView>, SourceError>,
    pub time: SystemTime,
}

/// Una parte del snapshot llega sola, nada más terminar su llamada:
/// la tabla pinta los workloads sin esperar nodos ni namespaces.
#[derive(Debug)]
pub enum SnapshotPart {
    Namespaces(Result<Vec<String>, SourceError>),
    Resources {
        items: Result<Vec<ResourceView>, SourceError>,
        time: SystemTime,
    },
    Nodes(Result<Vec<ResourceView>, SourceError>),
}

#[derive(Debug)]
pub struct SnapshotLoad {
    pub namespaces: Result<Vec<String>, SourceError>,
    pub resources: Result<Vec<ResourceView>, SourceError>,
    pub nodes: Result<Vec<ResourceView>, SourceError>,
    pub time: SystemTime,
}

#[derive(Clone, Debug)]
pub struct ContextsLoad {
    pub current: Option<String>,
    pub identities: Vec<kubectl::ContextIdentity>,
}

#[derive(Debug)]
pub struct ArtVersionsLoad {
    pub versions: Vec<ArtifactVersion>,
    pub tags: Vec<ArtifactTag>,
    pub version_time: SystemTime,
    pub tag_time: SystemTime,
}

#[derive(Debug)]
pub enum Msg {
    Events {
        gen: Gen,
        result: Result<Vec<EventView>, SourceError>,
    },
    ActiveProject {
        gen: Gen,
        result: Result<String, SourceError>,
    },
    Projects {
        gen: Gen,
        result: Result<(Vec<Project>, bool), SourceError>,
    },
    Clusters {
        gen: Gen,
        project: String,
        result: Result<Vec<String>, SourceError>,
    },
    Contexts {
        gen: Gen,
        result: Result<ContextsLoad, SourceError>,
    },
    Snapshot {
        gen: Gen,
        context: String,
        part: SnapshotPart,
    },
    ArtRepos {
        gen: Gen,
        result: Result<Vec<ArtifactRepository>, SourceError>,
    },
    ArtPackages {
        gen: Gen,
        location: String,
        repository: String,
        result: Result<Vec<ArtifactPackage>, SourceError>,
    },
    ArtVersions {
        gen: Gen,
        location: String,
        repository: String,
        package: String,
        result: Result<ArtVersionsLoad, SourceError>,
    },
}

pub struct Loader {
    pub tx: mpsc::UnboundedSender<Request>,
    pub rx: mpsc::UnboundedReceiver<Msg>,
}

impl Loader {
    pub fn start(timeout: Duration) -> Loader {
        let (req_tx, mut req_rx) = mpsc::unbounded_channel::<Request>();
        let (msg_tx, msg_rx) = mpsc::unbounded_channel::<Msg>();

        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime en el worker");
            rt.block_on(async move {
                let gcloud = Gcloud::new("gcloud".to_string(), timeout).ok();
                let kubectl = Kubectl::new("kubectl".to_string(), timeout).ok();
                while let Some(request) = req_rx.recv().await {
                    run(request, gcloud.as_ref(), kubectl.as_ref(), &msg_tx).await;
                }
            });
        });

        Loader {
            tx: req_tx,
            rx: msg_rx,
        }
    }
}

/// Límite del picker de proyectos: la organización puede tener miles y
/// la interfaz marca el resultado como parcial.
const PROJECTS_LIMIT: &str = "50";

fn unavailable() -> SourceError {
    SourceError::Io {
        source: "fuentes",
        detail: "la fuente no está disponible en esta máquina".to_string(),
    }
}

async fn run(
    request: Request,
    gcloud: Option<&Gcloud>,
    kubectl: Option<&Kubectl>,
    tx: &mpsc::UnboundedSender<Msg>,
) {
    match request {
        Request::ActiveProject { gen } => {
            let result = match gcloud {
                Some(g) => g.active_project().await,
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::ActiveProject { gen, result });
        }
        Request::Projects { gen } => {
            let result = match gcloud {
                Some(g) => g.projects_limited(PROJECTS_LIMIT).await,
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::Projects { gen, result });
        }
        Request::Clusters { gen, project } => {
            let result = match gcloud {
                Some(g) => g.clusters(&project).await.map(|clusters| {
                    clusters
                        .iter()
                        .map(|c| {
                            format!(
                                "{} · {} · {}",
                                c.name,
                                c.location_or_zone(),
                                if c.status.is_empty() { "?" } else { &c.status }
                            )
                        })
                        .collect()
                }),
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::Clusters {
                gen,
                project,
                result,
            });
        }
        Request::Contexts { gen } => {
            let result = match kubectl {
                Some(k) => {
                    let identities = k.context_identities().await;
                    match identities {
                        Ok(ids) => {
                            let current = k.current_context().await.ok();
                            Ok(ContextsLoad {
                                current,
                                identities: ids,
                            })
                        }
                        Err(e) => Err(e),
                    }
                }
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::Contexts { gen, result });
        }
        Request::Events {
            gen,
            context,
            namespace,
            uid,
        } => {
            let result = match kubectl {
                Some(k) => k.events(&context, &namespace, &uid).await,
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::Events { gen, result });
        }
        Request::ArtRepos { gen } => {
            let result = match gcloud {
                Some(g) => {
                    let project = g.active_project().await.unwrap_or_default();
                    g.artifact_repositories(&project).await
                }
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::ArtRepos { gen, result });
        }
        Request::ArtPackages {
            gen,
            location,
            repository,
        } => {
            let result = match gcloud {
                Some(g) => {
                    let project = g.active_project().await.unwrap_or_default();
                    g.artifact_packages(&project, &location, &repository).await
                }
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::ArtPackages {
                gen,
                location,
                repository,
                result,
            });
        }
        Request::ArtVersions {
            gen,
            location,
            repository,
            package,
        } => {
            let result = match gcloud {
                Some(g) => {
                    let project = g.active_project().await.unwrap_or_default();
                    g.artifact_versions_and_tags(&project, &location, &repository, &package)
                        .await
                        .map(|(v, t)| ArtVersionsLoad {
                            versions: v,
                            tags: t,
                            version_time: SystemTime::now(),
                            tag_time: SystemTime::now(),
                        })
                }
                None => Err(unavailable()),
            };
            let _ = tx.send(Msg::ArtVersions {
                gen,
                location,
                repository,
                package,
                result,
            });
        }
        Request::Snapshot {
            gen,
            context,
            namespace,
        } => {
            let Some(k) = kubectl else {
                let _ = tx.send(Msg::Snapshot {
                    gen,
                    context: context.clone(),
                    part: SnapshotPart::Resources {
                        items: Err(unavailable()),
                        time: SystemTime::now(),
                    },
                });
                return;
            };
            // Tres llamadas concurrentes del mismo kubectl. Cada una
            // envía su parte al terminar: el worker queda libre para la
            // siguiente petición y la UI recibe datos por partes.
            let tx_ns = tx.clone();
            let tx_res = tx.clone();
            let tx_nodes = tx.clone();
            let ctx_ns = context.clone();
            let ctx_res = context.clone();
            let ctx_nodes = context.clone();
            let k_ns = k.clone();
            let k_res = k.clone();
            let k_nodes = k.clone();
            tokio::spawn(async move {
                let ns = k_ns.namespaces(&ctx_ns).await;
                let _ = tx_ns.send(Msg::Snapshot {
                    gen,
                    context: ctx_ns,
                    part: SnapshotPart::Namespaces(ns),
                });
            });
            tokio::spawn(async move {
                let res = k_res.resources(&ctx_res, namespace.as_deref()).await;
                let time = SystemTime::now();
                let _ = tx_res.send(Msg::Snapshot {
                    gen,
                    context: ctx_res,
                    part: SnapshotPart::Resources { items: res, time },
                });
            });
            tokio::spawn(async move {
                let nodes = k_nodes.nodes(&ctx_nodes).await;
                let _ = tx_nodes.send(Msg::Snapshot {
                    gen,
                    context: ctx_nodes,
                    part: SnapshotPart::Nodes(nodes),
                });
            });
        }
    }
}
