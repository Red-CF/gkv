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

impl Gcloud {
    /// Repositorios del proyecto, con `--location=all`.
    pub async fn artifact_repositories(
        &self,
        project_id: &str,
    ) -> Result<Vec<ArtifactRepository>, SourceError> {
        let stdout = self
            .json(
                &[
                    "artifacts".to_string(),
                    "repositories".to_string(),
                    "list".to_string(),
                    format!("--project={}", project_id),
                    "--location=all".to_string(),
                    "--format=json".to_string(),
                ],
                "gcloud repositories",
            )
            .await?;
        serde_json::from_str(&stdout).map_err(|_| SourceError::NotJson {
            source: "gcloud repositories",
        })
    }

    /// Packages de un repositorio Docker. Solo se abre bajo selección.
    pub async fn artifact_packages(
        &self,
        project_id: &str,
        location: &str,
        repository: &str,
    ) -> Result<Vec<ArtifactPackage>, SourceError> {
        let stdout = self
            .json(
                &[
                    "artifacts".to_string(),
                    "packages".to_string(),
                    "list".to_string(),
                    format!("--project={}", project_id),
                    format!("--location={}", location),
                    format!("--repository={}", repository),
                    "--format=json".to_string(),
                ],
                "gcloud packages",
            )
            .await?;
        serde_json::from_str(&stdout).map_err(|_| SourceError::NotJson {
            source: "gcloud packages",
        })
    }

    /// Versiones y tags de un package, en dos lecturas secuenciales. Las
    /// horas de cada fuente se comunican por separado: no forman una
    /// transacción.
    pub async fn artifact_versions_and_tags(
        &self,
        project_id: &str,
        location: &str,
        repository: &str,
        package: &str,
    ) -> Result<(Vec<ArtifactVersion>, Vec<ArtifactTag>), SourceError> {
        let versions_stdout = self
            .json(
                &[
                    "artifacts".to_string(),
                    "versions".to_string(),
                    "list".to_string(),
                    format!("--project={}", project_id),
                    format!("--location={}", location),
                    format!("--repository={}", repository),
                    format!("--package={}", package),
                    "--format=json".to_string(),
                ],
                "gcloud versions",
            )
            .await?;
        let versions: Vec<ArtifactVersion> =
            serde_json::from_str(&versions_stdout).map_err(|_| SourceError::NotJson {
                source: "gcloud versions",
            })?;

        // La segunda lectura es independiente: si tags falla, las
        // versiones ya cargadas no se pierden; los tags quedan vacíos y
        // la vista usará los embebidos en las versiones.
        let tags: Vec<ArtifactTag> = match self
            .json(
                &[
                    "artifacts".to_string(),
                    "tags".to_string(),
                    "list".to_string(),
                    format!("--project={}", project_id),
                    format!("--location={}", location),
                    format!("--repository={}", repository),
                    format!("--package={}", package),
                    "--format=json".to_string(),
                ],
                "gcloud tags",
            )
            .await
        {
            Ok(stdout) => serde_json::from_str(&stdout).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        Ok((versions, tags))
    }
}

/// Campos parciales del repositorio. El `name` embebe
/// projects/PROJ/locations/LOC/repositories/NAME.
#[derive(Debug, Deserialize, PartialEq)]
pub struct ArtifactRepository {
    pub name: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub description: String,
}

impl ArtifactRepository {
    pub fn location(&self) -> &str {
        self.name.split('/').nth(3).unwrap_or("")
    }

    pub fn repo_name(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or("")
    }

    /// El drill-down de versiones solo se abre en Docker standard; los
    /// demás modos se listan con su modo y cobertura explícita.
    pub fn drillable(&self) -> bool {
        self.format == "DOCKER" && self.mode == "STANDARD_REPOSITORY"
    }
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct ArtifactPackage {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

impl ArtifactPackage {
    pub fn package_name(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or("")
    }
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct ArtifactVersion {
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub create_time: String,
    #[serde(default)]
    pub update_time: String,
}

impl ArtifactVersion {
    /// Digest SHA-256 del manifest: identidad de la versión.
    pub fn digest(&self) -> Option<String> {
        self.name
            .rsplit_once("/versions/")
            .and_then(|(_, d)| d.strip_prefix("sha256:"))
            .map(|d| d.to_string())
    }

    pub fn package_path(&self) -> String {
        match self.name.rsplit_once("/versions/") {
            Some((pp, _)) => pp.to_string(),
            None => String::new(),
        }
    }
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct ArtifactTag {
    pub name: String,
    /// Referencia de versión de la API por la que se une, no por string.
    pub version: String,
}

#[cfg(test)]
mod artifact_tests {
    use super::*;

    #[test]
    fn lista_vacia_es_empty_y_no_error() {
        let clusters: Vec<GkeCluster> = serde_json::from_str("[]").unwrap();
        assert!(clusters.is_empty());
        // Un proyecto sin permisos llega como Error, no como lista vacía;
        // el mapping lo cubre el test de integración con binarios falsos.
        let repos: Vec<ArtifactRepository> = serde_json::from_str(
            r#"[{"name": "projects/p/locations/europe/repositories/r", "format": "DOCKER", "mode": "STANDARD_REPOSITORY"}]"#,
        )
        .unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].location(), "europe");
        assert_eq!(repos[0].repo_name(), "r");
        assert!(repos[0].drillable());
        let non_docker: ArtifactRepository = serde_json::from_value(serde_json::json!({
            "name": "projects/p/locations/europe/repositories/maven-repo",
            "format": "MAVEN",
            "mode": "STANDARD_REPOSITORY"
        }))
        .unwrap();
        // El drill-down de versiones no se abre fuera de Docker standard.
        assert!(!non_docker.drillable());
        let remote: ArtifactRepository = serde_json::from_value(serde_json::json!({
            "name": "projects/p/locations/europe/repositories/proxy",
            "format": "DOCKER",
            "mode": "REMOTE_REPOSITORY"
        }))
        .unwrap();
        assert!(!remote.drillable());
    }

    #[test]
    fn version_une_package_path_y_digest_por_la_api() {
        let v: ArtifactVersion = serde_json::from_value(serde_json::json!({
            "name": "projects/p/locations/europe/repositories/r/packages/api/versions/sha256:91ab5b8d"
        }))
        .unwrap();
        assert_eq!(v.digest().as_deref(), Some("91ab5b8d"));
        assert_eq!(
            v.package_path(),
            "projects/p/locations/europe/repositories/r/packages/api"
        );
        let tag: ArtifactTag = serde_json::from_value(serde_json::json!({
            "name": "projects/p/locations/europe/repositories/r/packages/api/tags/v1",
            "version": "projects/p/locations/europe/repositories/r/packages/api/versions/sha256:91ab5b8d"
        }))
        .unwrap();
        assert!(tag.version.ends_with("sha256:91ab5b8d"));
    }
}
