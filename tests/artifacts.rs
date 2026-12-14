use gkv::artifacts::{
    classify_links, image_links, parse_artifact_ref, version_usage, ImageEvidence,
};
use gkv::model::ResourceView;
use gkv::sources::gcloud::ArtifactVersion;

fn pod(raw: serde_json::Value) -> ResourceView {
    ResourceView::from_value(&raw).unwrap()
}

#[test]
fn parse_refs_de_la_forma_docker_pkg_dev() {
    // Referencia solicitada con tag.
    let r = parse_artifact_ref(
        "europe-docker.pkg.dev/example-prod/container-images/example-api:v1.4.2",
    )
    .unwrap();
    assert_eq!(r.location, "europe");
    assert_eq!(r.project, "example-prod");
    assert_eq!(r.repository, "container-images");
    assert_eq!(r.package, "example-api");
    assert_eq!(r.tag.as_deref(), Some("v1.4.2"));
    assert_eq!(r.digest, None);

    // imageID observado (prefijo del runtime + digest).
    let r = parse_artifact_ref(
        "docker-pullable://europe-docker.pkg.dev/example-prod/container-images/example-api@sha256:91ab5b8d",
    )
    .unwrap();
    assert_eq!(r.digest.as_deref(), Some("91ab5b8d"));
    assert!(r.tag.is_none());

    // Package anidado (namespace/nombre): conserva la ruta completa.
    let r = parse_artifact_ref("europe-docker.pkg.dev/p/r/team/app:latest").unwrap();
    assert_eq!(r.package, "team/app");
    assert_eq!(r.tag.as_deref(), Some("latest"));
    // latest aquí es sólo otro tag, no el más reciente.
}

#[test]
fn refs_externas_o_mal_formadas_no_se_abren() {
    assert!(parse_artifact_ref("ghcr.io/example/crashloop:latest").is_none());
    assert!(parse_artifact_ref("nginx").is_none());
    assert!(parse_artifact_ref("").is_none());
    assert!(parse_artifact_ref("europe-docker.pkg.dev/only-host-path").is_none());
}

fn version(digest: &str, tags: &[&str]) -> ArtifactVersion {
    serde_json::from_value(serde_json::json!({
        "name": format!(
            "projects/p/locations/europe/repositories/r/packages/api/versions/sha256:{}",
            digest
        ),
        "tags": tags
    }))
    .expect("parses")
}

#[test]
fn evidencia_digest_match_va_del_imageid_al_manifest() {
    let p = pod(serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "p1", "namespace": "app", "uid": "u1"},
        "spec": {"containers": [{"name": "server",
            "image": "europe-docker.pkg.dev/p/r/api:v2"}]},
        "status": {"phase": "Running",
            "containerStatuses": [{"name": "server",
                "image": "europe-docker.pkg.dev/p/r/api:v2",
                "imageID": "docker-pullable://europe-docker.pkg.dev/p/r/api@sha256:91ab5b8d"}]}
    }));
    let mut links = image_links(std::slice::from_ref(&p));
    let versions = vec![version("91ab5b8d", &["v1"])]; // el tag v1 no es el pedido
    classify_links(&mut links, &versions);
    assert_eq!(links[0].evidence, ImageEvidence::DigestMatch);
    // El imageID se conserva por separado de la referencia solicitada.
    assert_eq!(links[0].requested, "europe-docker.pkg.dev/p/r/api:v2");
    assert_eq!(links[0].observed_digest.as_deref(), Some("91ab5b8d"));
}

#[test]
fn tag_movido_es_tag_differs_y_tag_igual_es_tag_requested() {
    // El Pod pide v1; hoy v1 apunta a otro digest (fue movido).
    let moved = serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "p", "namespace": "app", "uid": "u"},
        "spec": {"containers": [{"name": "c",
            "image": "europe-docker.pkg.dev/p/r/api:v1"}]},
        "status": {"containerStatuses": [{ "name": "c",
            "imageID": "docker-pullable://europe-docker.pkg.dev/p/r/api@sha256:2222dead"}]}
    });
    let mut links = image_links(&[pod(moved)]);
    // v1 hoy apunta a 70cf, distinto del observado 2222dead.
    let versions = vec![version("70cfaabb", &["v1"])];
    classify_links(&mut links, &versions);
    assert_eq!(links[0].evidence, ImageEvidence::TagDiffers);

    // El Pod pide v1 y no hay digest en el status: TAG REQUESTED no
    // prueba qué contenido ejecuta.
    let asked = serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "p2", "namespace": "app", "uid": "u2"},
        "spec": {"containers": [{"name": "c",
            "image": "europe-docker.pkg.dev/p/r/api:v1"}]},
        "status": {}
    });
    let mut links = image_links(&[pod(asked)]);
    classify_links(&mut links, &versions);
    assert_eq!(links[0].evidence, ImageEvidence::TagRequested);
}

#[test]
fn sin_coincidencia_y_registro_externo() {
    let raw = serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "p", "namespace": "app", "uid": "u"},
        "spec": {"containers": [
            {"name": "c", "image": "ghcr.io/example/crashloop:latest"},
            {"name": "d", "image": "europe-docker.pkg.dev/p/r/api:v9"}
        ]},
        "status": {}
    });
    let mut links = image_links(&[pod(raw)]);
    let versions = vec![version("91ab", &["v1"])]; // v9 no existe en el snapshot
    classify_links(&mut links, &versions);
    assert_eq!(links[0].evidence, ImageEvidence::External);
    assert_eq!(links[1].evidence, ImageEvidence::NotInSnapshot);
}

#[test]
fn versiones_sin_tags_y_corte_de_digest() {
    let v = version("91ab5b8d0c1a2b3d", &[]);
    assert!(v.tags.is_empty(), "versión sin tags es válida");
    assert_eq!(v.digest().as_deref(), Some("91ab5b8d0c1a2b3d"));
    // package_path une por referencia de versión de la API
    assert_eq!(
        v.package_path(),
        "projects/p/locations/europe/repositories/r/packages/api"
    );
}

#[test]
fn uso_cuenta_solo_digest_observado() {
    let pod_v = pod(serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "p", "namespace": "app", "uid": "u"},
        "spec": {"containers": [{"name": "c", "image": "europe-docker.pkg.dev/p/r/api:v1"}]},
        "status": {"containerStatuses": [{"name": "c",
            "imageID": "docker-pullable://europe-docker.pkg.dev/p/r/api@sha256:91ab"}]}
    }));
    let links = image_links(std::slice::from_ref(&pod_v));
    let counts = version_usage(&[version("91ab", &["v1"]), version("70cf", &[])], &links);
    assert_eq!(counts, vec![1, 0], "sólo la versión observada cuenta usage");
}

#[test]
fn contenedores_se_emparejan_por_nombre_no_por_orden() {
    // El spec y el status llegan en distinto orden: el plan exige el
    // emparejamiento por nombre de contenedor.
    let p = pod(serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "p", "namespace": "app", "uid": "u"},
        "spec": {"containers": [
            {"name": "server", "image": "europe-docker.pkg.dev/p/r/api:srv"},
            {"name": "sidecar", "image": "europe-docker.pkg.dev/p/r/api:car"}
        ]},
        "status": {"containerStatuses": [
            {"name": "sidecar",
             "imageID": "docker-pullable://europe-docker.pkg.dev/p/r/api@sha256:0001"},
            {"name": "server",
             "imageID": "docker-pullable://europe-docker.pkg.dev/p/r/api@sha256:91ab"}
        ]}
    }));
    let links = image_links(std::slice::from_ref(&p));
    let server = links.iter().find(|l| l.container == "server").unwrap();
    assert_eq!(
        server.observed_digest.as_deref(),
        Some("91ab"),
        "digest del nombre correcto"
    );
    let sidecar = links.iter().find(|l| l.container == "sidecar").unwrap();
    assert_eq!(sidecar.observed_digest.as_deref(), Some("0001"));
    // Y el init también entra con su lista propia.
    let init_p = pod(serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "pi", "namespace": "app", "uid": "u2"},
        "spec": {"initContainers": [{"name": "m",
            "image": "europe-docker.pkg.dev/p/r/api:init"}]},
        "status": {"initContainerStatuses": [{"name": "m",
            "imageID": "docker-pullable://europe-docker.pkg.dev/p/r/api@sha256:init1"}]}
    }));
    let links = image_links(std::slice::from_ref(&init_p));
    assert_eq!(links[0].observed_digest.as_deref(), Some("init1"));
}
