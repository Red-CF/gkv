use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;

use super::process;
use super::SourceError;

/// Adaptador de gcloud. Secuencial y bloqueante por contrato: la
/// documentación de scripting no soporta ejecución paralela, y el
/// único llamante es el hilo del loader, que procesa una petición
/// cada vez.
pub struct Gcloud {
    pub bin: String,
    pub timeout: Duration,
}

impl Gcloud {
    pub fn new(bin: String, timeout: Duration) -> Result<Self, String> {
        if bin.is_empty() {
            return Err("el nombre del binario gcloud está vacío".to_string());
        }
        Ok(Self { bin, timeout })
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

    async fn json(&self, args: &[String], source: &'static str) -> Result<String, SourceError> {
        Ok(self.run(args, source).await?.stdout)
    }

    /// Proyecto activo de la sesión de gcloud, para precargar la
    /// sugerencia del picker. La cadena vacía significa sin configurar.
    pub async fn active_project(&self) -> Result<String, SourceError> {
        let out = self
            .run(
                &[
                    "config".to_string(),
                    "get-value".to_string(),
                    "project".to_string(),
                ],
                "gcloud config",
            )
            .await?;
        Ok(out.stdout.trim().to_string())
    }

    pub async fn projects(&self) -> Result<Vec<Project>, SourceError> {
        let stdout = self
            .json(
                &[
                    "projects".to_string(),
                    "list".to_string(),
                    "--quiet".to_string(),
                    "--format=json".to_string(),
                ],
                "gcloud projects",
            )
            .await?;
        serde_json::from_str(&stdout).map_err(|_| SourceError::NotJson {
            source: "gcloud projects",
        })
    }

    /// Lista parcial con `--limit`: la interfaz lo marca como tal.
    pub async fn projects_limited(&self, limit: &str) -> Result<(Vec<Project>, bool), SourceError> {
        let stdout = self
            .json(
                &[
                    "projects".to_string(),
                    "list".to_string(),
                    "--quiet".to_string(),
                    format!("--limit={}", limit),
                    "--format=json".to_string(),
                ],
                "gcloud projects",
            )
            .await?;
        let projects: Vec<Project> =
            serde_json::from_str(&stdout).map_err(|_| SourceError::NotJson {
                source: "gcloud projects",
            })?;
        let partial = projects.len() >= limit.parse().unwrap_or(usize::MAX);
        Ok((projects, partial))
    }

    pub async fn clusters(&self, project_id: &str) -> Result<Vec<GkeCluster>, SourceError> {
        let stdout = self
            .json(
                &[
                    "container".to_string(),
                    "clusters".to_string(),
                    "list".to_string(),
                    format!("--project={}", project_id),
                    "--quiet".to_string(),
                    "--format=json".to_string(),
                ],
                "gcloud clusters",
            )
            .await?;
        serde_json::from_str(&stdout).map_err(|_| SourceError::NotJson {
            source: "gcloud clusters",
        })
    }
}

impl GkeCluster {
    pub fn location_or_zone(&self) -> &str {
        if self.location.is_empty() {
            &self.zone
        } else {
            &self.location
        }
    }
}

/// Campos parciales: lo que la salida no traiga, se ignora.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Project {
    #[serde(rename = "projectId")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "lifecycleState")]
    pub lifecycle_state: String,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct GkeCluster {
    pub name: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub zone: String,
    #[serde(default, rename = "nodePools")]
    pub node_pools: Vec<NodePool>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct NodePool {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proyecto_descarta_campos_nuevos_y_opcionales() {
        let raw = r#"{
            "createTime": "2026-01-10T09:00:00.000Z",
            "labels": {"environment": "dev"},
            "lifecycleState": "ACTIVE",
            "name": "demo-project",
            "projectId": "demo-project",
            "projectNumber": "123456789012",
            "unknownField": {"x": 1}
        }"#;
        let project: Project = serde_json::from_str(raw).expect("parses");
        assert_eq!(project.id, "demo-project");
        assert_eq!(project.name, "demo-project");
        assert_eq!(project.lifecycle_state, "ACTIVE");
        // La clave nueva no rompió el parseo.
        let _ = raw.contains("unknownField");
    }

    #[test]
    fn cluster_con_nodo_vacio() {
        let raw = r#"{"name": "c1"}"#;
        let cluster: GkeCluster = serde_json::from_str(raw).expect("parses");
        assert_eq!(cluster.name, "c1");
        assert!(cluster.node_pools.is_empty());
        assert_eq!(cluster.status, "");
    }
}
