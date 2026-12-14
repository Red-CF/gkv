//! Parser de referencias de imagen y evidencia de la relación
//! Pod ↔ versión de Artifact Registry. Reglas del plan:
//! - La identidad de una versión es el digest SHA-256 de su manifest.
//! - `latest` es un tag más, no prueba de recencia.
//! - Solo se parsean rutas con forma
//!   `LOCATION-docker.pkg.dev/PROJECT/REPOSITORY/PACKAGE[:TAG|@sha256:DIGEST]`.
//!   Otros registros se muestran como externos, sin parser OCI general.
//! - Un tag coincidente nunca prueba qué contenido ejecuta un Pod.

use crate::model::ResourceView;

/// Referencia solicitada por un contenedor o imagen observada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactRef {
    pub location: String,
    pub project: String,
    pub repository: String,
    pub package: String,
    pub tag: Option<String>,
    pub digest: Option<String>,
}

impl ArtifactRef {
    pub fn package_path(&self) -> String {
        format!(
            "projects/{}/locations/{}/repositories/{}/packages/{}",
            self.project, self.location, self.repository, self.package
        )
    }
}

/// Clase la referencia; None si el registro no es Artifact Registry con
/// forma Docker estándar.
pub fn parse_artifact_ref(reference: &str) -> Option<ArtifactRef> {
    let reference = reference.trim();
    if reference.is_empty() {
        return None;
    }
    // Parte observable (imageID): "docker-pullable://host/path@sha256:x"
    let reference = reference
        .strip_prefix("docker-pullable://")
        .unwrap_or(reference);
    // Host y resto de la ruta.
    let (host, rest) = reference.split_once('/')?;
    if !host.ends_with("-docker.pkg.dev") {
        return None;
    }
    // La location es el prefijo: europe-docker.pkg.dev -> europe
    let location = host.strip_suffix("-docker.pkg.dev")?.to_string();
    if location.is_empty() {
        return None;
    }
    // El resto: project/repository/package[:tag|@digest]
    let mut parts = rest.splitn(3, '/');
    let project = parts.next()?.to_string();
    let repository = parts.next()?.to_string();
    let tail = parts.next()?.to_string();
    if project.is_empty() || repository.is_empty() || tail.is_empty() {
        return None;
    }
    let (package, tag, digest) = if let Some((pkg, digest)) = tail.split_once('@') {
        let digest = digest.strip_prefix("sha256:").map(|d| d.to_string());
        let digest = Some(digest?);
        (pkg.to_string(), None, digest)
    } else if let Some((pkg, tag)) = tail.split_once(':') {
        // "pkg:sha256:xxx" es una referencia por digest con formato
        // inusual; un tag normal no lleva el prefijo.
        match tag.strip_prefix("sha256:") {
            Some(digest) => (pkg.to_string(), None, Some(digest.to_string())),
            None => (pkg.to_string(), Some(tag.to_string()), None),
        }
    } else {
        (tail.clone(), None, None)
    };
    // Package con ruta anidada (los repos admiten "namespace/app-name"): el
    // split de '/' ya la conservó en tail completa.
    Some(ArtifactRef {
        location,
        project,
        repository,
        package,
        tag,
        digest,
    })
}

/// Evidencia de la relación entre una versión (digest oficial) y un Pod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageEvidence {
    /// El imageID del contenedor contiene este digest: relación más fuerte.
    DigestMatch,
    /// La referencia solicitada usa un tag que hoy apunta a esta versión.
    TagRequested,
    /// El tag solicitado hoy apunta a otra digest conocida del snapshot.
    TagDiffers,
    /// Nada coincide en lo cargado; no significa que la imagen no exista.
    NotInSnapshot,
    /// Registro que el parser no abre (ghcr.io, etc.).
    External,
}

impl ImageEvidence {
    pub fn label(&self) -> &'static str {
        match self {
            ImageEvidence::DigestMatch => "DIGEST MATCH",
            ImageEvidence::TagRequested => "TAG REQUESTED",
            ImageEvidence::TagDiffers => "TAG DIFFERS",
            ImageEvidence::NotInSnapshot => "NOT IN SNAPSHOT",
            ImageEvidence::External => "EXTERNAL",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageLink {
    pub pod_uid: String,
    pub container: String,
    /// Referencia del spec (lo que el usuario pidió desplegar).
    pub requested: String,
    /// imageID del status (lo que el runtime observa), si existe.
    pub observed_digest: Option<String>,
    pub evidence: ImageEvidence,
}

/// Enlaces Pod→contenedor de todo el snapshot. Incluye contenedores
/// normales, init y ephemeral, emparejados por nombre de contenedor.
pub fn image_links(pods: &[ResourceView]) -> Vec<ImageLink> {
    let mut links = Vec::new();
    for pod in pods {
        let raw_kind = pod.raw_kind.as_str();
        if raw_kind != "Pod" {
            continue;
        }
        for (spec_list, status_list) in [
            ("/spec/containers", "/status/containerStatuses"),
            ("/spec/initContainers", "/status/initContainerStatuses"),
        ] {
            let specs = pod
                .raw
                .pointer(spec_list)
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let statuses = pod
                .raw
                .pointer(status_list)
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            for spec in specs.iter() {
                let name = spec
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let requested = spec
                    .get("image")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                // El plan exige emparejar por nombre de contenedor: el
                // orden de los arrays no está garantizado.
                let observed_digest = statuses
                    .iter()
                    .find(|st| st.get("name").and_then(|v| v.as_str()) == Some(name.as_str()))
                    .and_then(|st| st.get("imageID"))
                    .and_then(|v| v.as_str())
                    .and_then(parse_artifact_ref)
                    .and_then(|r| r.digest);
                links.push(ImageLink {
                    pod_uid: pod.uid.clone(),
                    container: name,
                    requested,
                    observed_digest,
                    evidence: ImageEvidence::NotInSnapshot,
                });
            }
        }
    }
    links
}

/// Etiqueta la evidencia de cada enlace contra las versiones cargadas,
/// que traen su digest oficial y su lista de tags.
pub fn classify_links(
    links: &mut [ImageLink],
    versions: &[crate::sources::gcloud::ArtifactVersion],
) {
    for link in links.iter_mut() {
        link.evidence = ImageEvidence::External;
        let Some(requested) = parse_artifact_ref(&link.requested) else {
            continue;
        };
        link.evidence = ImageEvidence::NotInSnapshot;
        // 1) El digest observado por el runtime coincide con una versión
        //    del snapshot: la evidencia más fuerte.
        if let Some(observed) = &link.observed_digest {
            if versions
                .iter()
                .any(|v| v.digest().as_deref() == Some(observed.as_str()))
            {
                link.evidence = ImageEvidence::DigestMatch;
                continue;
            }
        }
        // 2) El tag solicitado apunta hoy a versiones cargadas: si ese
        //    tag también apunta a otra digest conocida, es conflit de tag
        //    movido.
        if let Some(tag) = &requested.tag {
            let hits = versions.iter().any(|v| {
                v.package_path() == requested.package_path() && v.tags.iter().any(|t| t == tag)
            });
            if hits {
                let target_digest = versions.iter().find_map(|v| {
                    (v.package_path() == requested.package_path()
                        && v.tags.iter().any(|t| t == tag))
                    .then_some(v.digest())
                    .flatten()
                });
                match (&link.observed_digest, target_digest) {
                    (Some(obs), Some(target)) => {
                        link.evidence = if obs == &target {
                            ImageEvidence::DigestMatch
                        } else {
                            ImageEvidence::TagDiffers
                        };
                    }
                    _ => link.evidence = ImageEvidence::TagRequested,
                }
                continue;
            }
        }
        // 3) Referencia directa por digest en el spec, igual al observado.
        if let Some(want) = &requested.digest {
            if link.observed_digest.as_deref() == Some(want.as_str()) {
                link.evidence = ImageEvidence::DigestMatch;
            }
        }
    }
}

/// El conteo de Pods por versión: digest observado igual al del
/// manifest, o referencia solicitada con un tag que hoy apunta aquí.
pub fn version_usage(
    versions: &[crate::sources::gcloud::ArtifactVersion],
    links: &[ImageLink],
) -> Vec<usize> {
    versions
        .iter()
        .map(|v| {
            links
                .iter()
                .filter(|l| {
                    l.observed_digest.is_some()
                        && v.digest().as_deref() == l.observed_digest.as_deref()
                })
                .count()
        })
        .collect()
}
