use std::time::Duration;

use tokio::process::Command;

use crate::model::{EventView, ResourceView};

pub fn events_from(stdout: &str) -> Vec<EventView> {
    json_items(stdout)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| EventView::from_value(&item))
        .collect()
}

use super::process;
use super::SourceError;

/// Adaptador de kubectl. Solo lectura: nunca `use-context`,
/// `set-context` ni `get-credentials`. Los métodos son bloqueantes a
/// propósito: solo el hilo del loader los llama, y ahí bloquear es el
/// comportamiento deseado (gcloud secuencial, un comando a la vez).
#[derive(Clone)]
pub struct Kubectl {
    pub bin: String,
    pub timeout: Duration,
}

impl Kubectl {
    pub fn new(bin: String, timeout: Duration) -> Result<Self, String> {
        if bin.is_empty() {
            return Err("el nombre del binario kubectl está vacío".to_string());
        }
        Ok(Self { bin, timeout })
    }

    pub async fn contexts(&self) -> Result<Vec<String>, SourceError> {
        let out = self
            .run(
                &[
                    "config".to_string(),
                    "get-contexts".to_string(),
                    "-o".to_string(),
                    "name".to_string(),
                ],
                "kubectl contexts",
            )
            .await?;
        Ok(out
            .stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect())
    }

    pub async fn current_context(&self) -> Result<String, SourceError> {
        let out = self
            .run(
                &["config".to_string(), "current-context".to_string()],
                "kubectl context",
            )
            .await?;
        Ok(out.stdout.trim().to_string())
    }

    pub async fn namespaces(&self, context: &str) -> Result<Vec<String>, SourceError> {
        let stdout = self
            .get(
                &["namespaces"],
                &["-o", "json"],
                context,
                "kubectl namespaces",
            )
            .await?;
        names(&stdout).ok_or(SourceError::NotJson {
            source: "kubectl namespaces",
        })
    }

    /// Workloads de un namespace (`--namespace`), o de todo el clúster
    /// solo cuando se pide explícitamente con `None`.
    pub async fn resources(
        &self,
        context: &str,
        namespace: Option<&str>,
    ) -> Result<Vec<ResourceView>, SourceError> {
        let scope = match namespace {
            Some(ns) => format!("--namespace={ns}"),
            None => "--all-namespaces".to_string(),
        };
        let stdout = self
            .get(
                &["deployments,replicasets,pods,services,ingresses,hpas"],
                &[scope.as_str(), "-o", "json"],
                context,
                "kubectl workloads",
            )
            .await?;
        parse_kinds(
            &stdout,
            &[
                "Deployment",
                "ReplicaSet",
                "Pod",
                "Service",
                "Ingress",
                "HorizontalPodAutoscaler",
            ],
        )
        .ok_or(SourceError::NotJson {
            source: "kubectl workloads",
        })
    }

    pub async fn nodes(&self, context: &str) -> Result<Vec<ResourceView>, SourceError> {
        let stdout = self
            .get(&["nodes"], &["-o", "json"], context, "kubectl nodes")
            .await?;
        parse_kinds(&stdout, &["Node"]).ok_or(SourceError::NotJson {
            source: "kubectl nodes",
        })
    }

    pub async fn events(
        &self,
        context: &str,
        namespace: &str,
        uid: &str,
    ) -> Result<Vec<EventView>, SourceError> {
        // Solo para el objeto seleccionado: el field-selector filtra por
        // involvedObject.uid en el servidor.
        let mut args = vec![
            "--context".to_string(),
            context.to_string(),
            "--namespace".to_string(),
            namespace.to_string(),
            "get".to_string(),
            "events".to_string(),
            "--field-selector=involvedObject.uid=".to_string() + uid,
            "-o".to_string(),
            "json".to_string(),
        ];
        let _ = &mut args;
        let out = self.run(&args, "kubectl events").await?;
        Ok(events_from(&out.stdout))
    }

    async fn get(
        &self,
        kinds: &[&str],
        base_flags: &[&str],
        context: &str,
        source: &'static str,
    ) -> Result<String, SourceError> {
        let mut args = vec![
            "--context".to_string(),
            context.to_string(),
            "get".to_string(),
        ];
        args.extend(kinds.iter().map(|s| s.to_string()));
        args.extend(base_flags.iter().map(|s| s.to_string()));
        Ok(self.run(&args, source).await?.stdout)
    }

    async fn run(
        &self,
        args: &[String],
        source: &'static str,
    ) -> Result<process::Output, SourceError> {
        let mut cmd = Command::new(self.bin.clone());
        cmd.args(args.to_vec());
        process::run(&mut cmd, self.timeout)
            .await
            .map_err(|e| SourceError::from_process(source, e))
    }
}

/// Envoltura `List` de kubectl: los items o None si la salida no es JSON
/// o no traiga `items`.
fn json_items(stdout: &str) -> Option<Vec<serde_json::Value>> {
    let value: serde_json::Value = serde_json::from_str(stdout).ok()?;
    value.get("items")?.as_array().cloned()
}

fn names(stdout: &str) -> Option<Vec<String>> {
    Some(
        json_items(stdout)?
            .into_iter()
            .filter_map(|item| {
                item.get("metadata")?
                    .get("name")?
                    .as_str()
                    .map(String::from)
            })
            .collect(),
    )
}

fn parse_kinds(stdout: &str, kinds: &[&str]) -> Option<Vec<ResourceView>> {
    // La comparación va contra el kind crudo del JSON: la vista puede
    // abreviar ("HorizontalPodAutoscaler" -> "HPA").
    Some(
        json_items(stdout)?
            .into_iter()
            .filter_map(|item| {
                let raw_kind = item.get("kind")?.as_str()?;
                if !kinds.contains(&raw_kind) {
                    return None;
                }
                ResourceView::from_value(&item)
            })
            .collect(),
    )
}

/// Lo que kubectl ya sabe de un contexto **sin llamar al control
/// plane**: nombre, clúster y namespace por defecto. La tabla de
/// `config get-contexts` no transporta certificados ni tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextIdentity {
    pub name: String,
    pub cluster: String,
    pub namespace: Option<String>,
}

impl ContextIdentity {
    /// El nombre de contexto de GKE tiene forma
    /// `gke_PROJECT_LOCATION_CLUSTER`: los tres trozos se infieren y se
    /// etiquetan como inferidos en la interfaz, nunca como verificados.
    pub fn gke_parts(&self) -> Option<(String, String, String)> {
        let rest = self.cluster.strip_prefix("gke_")?;
        let mut pieces = rest.splitn(3, '_');
        Some((
            pieces.next()?.to_string(),
            pieces.next()?.to_string(),
            pieces.next()?.to_string(),
        ))
    }
}

/// Parse de la tabla `kubectl config get-contexts`: cinco columnas
/// separadas por espacios; los nombres de GKE no llevan espacios, la
/// última puede venir vacía. La marca `*` señala el contexto activo.
pub fn context_identity_table(stdout: &str) -> Vec<ContextIdentity> {
    stdout
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            match fields.len() {
                5 => Some(ContextIdentity {
                    name: fields[1].to_string(),
                    cluster: fields[2].to_string(),
                    namespace: (!fields[4].is_empty()).then(|| fields[4].to_string()),
                }),
                4 => Some(ContextIdentity {
                    name: fields[1].to_string(),
                    cluster: fields[2].to_string(),
                    namespace: None,
                }),
                _ => None,
            }
        })
        .collect()
}

impl Kubectl {
    /// Contextos con su identidad: `config get-contexts` en formato
    /// tabla. Solo lectura de kubeconfig, sin `--raw` ni credenciales.
    pub async fn context_identities(&self) -> Result<Vec<ContextIdentity>, SourceError> {
        let out = self
            .run(
                &["config".to_string(), "get-contexts".to_string()],
                "kubectl contexts",
            )
            .await?;
        Ok(context_identity_table(&out.stdout))
    }
}
