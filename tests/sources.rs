use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use gkv::sources::gcloud::{Gcloud, Project};
use gkv::sources::kubectl::Kubectl;
use gkv::sources::SourceError;

const PROJECTS_FIXTURE: &str = include_str!("fixtures/projects.json");
const CLUSTERS_FIXTURE: &str = include_str!("fixtures/clusters.json");
const NAMESPACES_FIXTURE: &str = include_str!("fixtures/namespaces.json");
const RESOURCES_FIXTURE: &str = include_str!("fixtures/resources.json");
const NODES_FIXTURE: &str = include_str!("fixtures/nodes.json");

fn fake_script(dir: &std::path::Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/bash\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

fn fixture_path(dir: &std::path::Path, name: &str, content: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    std::env::set_var("GKV_FIXTURE", &path);
    path
}

fn gcloud(bin: &str) -> Gcloud {
    Gcloud::new(bin.to_string(), Duration::from_secs(5)).unwrap()
}

fn kubectl(bin: &str) -> Kubectl {
    Kubectl::new(bin.to_string(), Duration::from_secs(5)).unwrap()
}

#[tokio::test]
async fn gcloud_devuelve_proyectos_y_clustes_de_fixtures() {
    let dir = tempfile::tempdir().unwrap();
    let fake = fake_script(dir.path(), "gcloud", r#"cat "$GKV_FIXTURE""#);
    let g = gcloud(&fake);

    fixture_path(dir.path(), "projects.json", PROJECTS_FIXTURE);
    let projects = g.projects().await.expect("projects parse");
    assert_eq!(projects.len(), 2);
    assert_eq!(
        projects[0],
        Project {
            id: "example-dev-platform".to_string(),
            name: "example-dev-platform".to_string(),
            lifecycle_state: "ACTIVE".to_string(),
        }
    );

    let (limited, partial) = g.projects_limited("50").await.expect("limited");
    assert!(!partial);
    assert_eq!(limited.len(), 2);

    fixture_path(dir.path(), "clusters.json", CLUSTERS_FIXTURE);
    let clusters = g
        .clusters("example-dev-platform")
        .await
        .expect("clusters parse");
    assert_eq!(clusters.len(), 2);
    assert_eq!(clusters[0].name, "example-cluster-dev");
    assert_eq!(clusters[0].node_pools.len(), 1);
    assert_eq!(clusters[0].node_pools[0].version, "1.34.2-gke.1290");
    assert_eq!(clusters[0].status, "RUNNING");
}

#[tokio::test]
async fn gcloud_activo_devuelve_el_proyecto_configurado() {
    let dir = tempfile::tempdir().unwrap();
    let fake = fake_script(dir.path(), "gcloud", "echo '  demo-proj  '");
    assert_eq!(
        gcloud(&fake).active_project().await.expect("active"),
        "demo-proj"
    );
}

#[tokio::test]
async fn gcloud_distingue_permiso_timeout_json_invalido() {
    let dir = tempfile::tempdir().unwrap();

    let denied = fake_script(
        dir.path(),
        "gcloud-denied",
        "echo 'ERROR: (gcloud.container.clusters.list) ResponseError: code=403, message=Required \"container.clusters.list\" permission(s)' >&2; exit 1",
    );
    let err = gcloud(&denied).clusters("x").await.unwrap_err();
    assert!(matches!(err, SourceError::Denied { .. }), "got {err:?}");

    let sleeper = fake_script(dir.path(), "gcloud-slow", "sleep 30");
    let slow = Gcloud::new(sleeper, Duration::from_millis(400)).unwrap();
    let err = slow.projects().await.unwrap_err();
    assert!(matches!(err, SourceError::Timeout { .. }), "got {err:?}");

    let garbage = fake_script(dir.path(), "gcloud-garbage", "echo 'not json at all'");
    let err = gcloud(&garbage).projects().await.unwrap_err();
    assert!(matches!(err, SourceError::NotJson { .. }), "got {err:?}");
}

#[tokio::test]
async fn kubectl_carga_contextos_namespaces_y_recursos() {
    let dir = tempfile::tempdir().unwrap();
    let k = kubectl(&fake_script(
        dir.path(),
        "kc-list",
        "printf 'gke_a\\nb\\n\\nc\\n'",
    ));
    assert_eq!(
        k.contexts().await.expect("contexts"),
        vec!["gke_a", "b", "c"]
    );

    let current = fake_script(dir.path(), "kc-cur", "echo '  ctx-demo  '");
    assert_eq!(
        kubectl(&current).current_context().await.expect("current"),
        "ctx-demo"
    );

    let k2 = kubectl(&fake_script(dir.path(), "kc-ns", r#"cat "$GKV_FIXTURE""#));
    fixture_path(dir.path(), "namespaces.json", NAMESPACES_FIXTURE);
    assert_eq!(
        k2.namespaces("ctx").await.expect("namespaces"),
        vec!["default", "app"]
    );

    fixture_path(dir.path(), "resources.json", RESOURCES_FIXTURE);
    let items = k2.resources("ctx").await.expect("resources");
    assert_eq!(items.len(), 8, "todos los kinds del fixture");
    let pods: Vec<_> = items.iter().filter(|v| v.kind == "Pod").collect();
    assert_eq!(pods.len(), 2);
    assert!(pods.iter().any(|p| p.state.contains("CrashLoopBackOff")));

    fixture_path(dir.path(), "nodes.json", NODES_FIXTURE);
    let nodes = k2.nodes("ctx").await.expect("nodes");
    assert_eq!(nodes.len(), 2);
    assert!(nodes.iter().any(|n| n.state.contains("True")));
}

#[tokio::test]
async fn binario_ausente_da_error_con_recomendacion() {
    let g = Gcloud::new("no-hay-binario-asi".to_string(), Duration::from_secs(2)).unwrap();
    let err = g.projects().await.unwrap_err();
    match &err {
        SourceError::BinaryMissing { bin, .. } => assert_eq!(bin, "no-hay-binario-asi"),
        other => panic!("expected binary missing, got {other:?}"),
    }
    assert!(err.to_string().contains("Instálalo"));
}
