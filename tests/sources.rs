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

/// El fixture viaja dentro del cuerpo del script (heredoc), nunca por
/// una variable de entorno del proceso de test: los tests corren en
/// paralelo y una variable compartida los cruza.
fn fake_script(dir: &std::path::Path, name: &str, stdout: &str) -> String {
    let path = dir.join(name);
    let body = format!("#!/bin/bash\ncat <<'GKV_EOF'\n{stdout}\nGKV_EOF\n");
    std::fs::write(&path, body).unwrap();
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
    let fake = fake_script(dir.path(), "gcloud", PROJECTS_FIXTURE.trim_end());
    let g = gcloud(&fake);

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

    let clusters_fake = fake_script(dir.path(), "gcloud-clusters", CLUSTERS_FIXTURE.trim_end());
    let clusters = gcloud(&clusters_fake)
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
    let fake = fake_script(dir.path(), "gcloud", "demo-proj");
    assert_eq!(
        gcloud(&fake).active_project().await.expect("active"),
        "demo-proj"
    );
}

#[tokio::test]
async fn gcloud_distingue_permiso_timeout_json_invalido() {
    let dir = tempfile::tempdir().unwrap();

    let denied = dir.path().join("gcloud-denied");
    std::fs::write(
        &denied,
        "#!/bin/bash\necho 'ERROR: (gcloud.container.clusters.list) ResponseError: code=403, message=Required \"container.clusters.list\" permission(s)' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&denied, Permissions::from_mode(0o755)).unwrap();
    let err = gcloud(&denied.to_string_lossy())
        .clusters("x")
        .await
        .unwrap_err();
    assert!(matches!(err, SourceError::Denied { .. }), "got {err:?}");

    let _ = fake_script(dir.path(), "unused-file", "placeholder");
    let path_slow = dir.path().join("gcloud-slow");
    std::fs::write(&path_slow, "#!/bin/bash\nsleep 30\n").unwrap();
    std::fs::set_permissions(&path_slow, Permissions::from_mode(0o755)).unwrap();
    let slow = Gcloud::new(
        path_slow.to_string_lossy().into_owned(),
        Duration::from_millis(400),
    )
    .unwrap();
    let err = slow.projects().await.unwrap_err();
    assert!(matches!(err, SourceError::Timeout { .. }), "got {err:?}");

    let garbage = fake_script(dir.path(), "gcloud-garbage", "not json at all");
    let err = gcloud(&garbage).projects().await.unwrap_err();
    assert!(matches!(err, SourceError::NotJson { .. }), "got {err:?}");
}

#[tokio::test]
async fn kubectl_carga_contextos_namespaces_y_recursos() {
    let dir = tempfile::tempdir().unwrap();
    // stdout por heredoc con varias líneas: printf via script body
    let list_path = dir.path().join("kc-list");
    std::fs::write(&list_path, "#!/bin/bash\nprintf 'gke_a\\nb\\n\\nc\\n'\n").unwrap();
    std::fs::set_permissions(&list_path, Permissions::from_mode(0o755)).unwrap();
    let k = kubectl(&list_path.to_string_lossy());
    assert_eq!(
        k.contexts().await.expect("contexts"),
        vec!["gke_a", "b", "c"]
    );

    let current = fake_script(dir.path(), "kc-cur", "ctx-demo");
    assert_eq!(
        kubectl(&current).current_context().await.expect("current"),
        "ctx-demo"
    );

    let k2 = kubectl(&fake_script(
        dir.path(),
        "kc-ns",
        NAMESPACES_FIXTURE.trim_end(),
    ));
    assert_eq!(
        k2.namespaces("ctx").await.expect("namespaces"),
        vec!["default", "app"]
    );

    let k3 = kubectl(&fake_script(
        dir.path(),
        "kc-res",
        RESOURCES_FIXTURE.trim_end(),
    ));
    let items = k3.resources("ctx").await.expect("resources");
    assert_eq!(items.len(), 8, "todos los kinds del fixture");
    let pods: Vec<_> = items.iter().filter(|v| v.kind == "Pod").collect();
    assert_eq!(pods.len(), 2);
    assert!(pods.iter().any(|p| p.state.contains("CrashLoopBackOff")));

    let k4 = kubectl(&fake_script(
        dir.path(),
        "kc-nodes",
        NODES_FIXTURE.trim_end(),
    ));
    let nodes = k4.nodes("ctx").await.expect("nodes");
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
