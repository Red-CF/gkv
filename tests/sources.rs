use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use gkv::sources::gcloud::{Gcloud, Project};
use gkv::sources::kubectl::Kubectl;
use gkv::sources::SourceError;

const PROJECTS_FIXTURE: &str = include_str!("fixtures/projects.json");
const CLUSTERS_FIXTURE: &str = include_str!("fixtures/clusters.json");

fn fake_script(dir: &std::path::Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/bash\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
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
    let fixture_projects = dir.path().join("projects.json");
    std::fs::write(&fixture_projects, PROJECTS_FIXTURE).unwrap();

    let fake = fake_script(
        dir.path(),
        "gcloud",
        "cat \"$GKV_FIXTURE\" 2>/dev/null || cat projects.json",
    );
    // El script se ejecuta con cwd del proceso de test; fijar fixture
    // con ruta absoluta evita depender del cwd.
    std::env::set_var("GKV_FIXTURE", &fixture_projects);
    let projects = gcloud(&fake).projects().await.expect("projects parse");
    assert_eq!(projects.len(), 2);
    assert_eq!(
        projects[0],
        Project {
            id: "example-dev-platform".to_string(),
            name: "example-dev-platform".to_string(),
            lifecycle_state: "ACTIVE".to_string(),
        }
    );

    let fixture_clusters = dir.path().join("clusters.json");
    std::fs::write(&fixture_clusters, CLUSTERS_FIXTURE).unwrap();
    std::env::set_var("GKV_FIXTURE", &fixture_clusters);
    let clusters = gcloud(&fake)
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
async fn kubectl_carga_contextos_actuales() {
    let dir = tempfile::tempdir().unwrap();

    let lister = fake_script(dir.path(), "kubectl", "echo 'gke_a  \nb  \n\nc  '");
    let k = kubectl(&lister);
    let contexts = k.contexts().await.expect("contexts");
    assert_eq!(
        contexts,
        vec!["gke_a", "b", "c"],
        "se recortan y filtran vacías"
    );

    let current = fake_script(dir.path(), "kubectl-cur", "echo '  ctx-demo  '");
    let got = kubectl(&current).current_context().await.expect("current");
    assert_eq!(got, "ctx-demo");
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
