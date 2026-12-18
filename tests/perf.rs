//! Medición de rendimiento separando proceso, parse y render, como pide
//! el plan antes de fijar presupuestos. Los tiempos se imprimen en la
//! salida del test; los asserts son límites amplios que no vuelven
//! frágil la CI.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use gkv::model::ResourceView;
use gkv::sources::process;
use tokio::process::Command;

fn pod_json(i: usize) -> serde_json::Value {
    serde_json::json!({
        "kind": "Pod",
        "metadata": {
            "name": format!("pod-{i:07}"),
            "namespace": format!("ns-{}", i % 40),
            "uid": format!("uid-{i:08}"),
            "labels": {"app": format!("svc-{}", i % 80)}
        },
        "spec": {
            "nodeName": format!("node-{}", i % 60),
            "containers": [{"name": "app",
                "image": "europe-docker.pkg.dev/p/r/api:v1.4.2"}]
        },
        "status": {
            "phase": "Running",
            "containerStatuses": [{"name": "app",
                "imageID": "docker-pullable://europe-docker.pkg.dev/p/r/api@sha256:91ab5b8d"}]
        }
    })
}

#[test]
fn parse_de_inventario_grande_20k_pods() {
    let items: Vec<serde_json::Value> = (0..20_000).map(pod_json).collect();
    let bytes = serde_json::json!({"kind": "List", "items": items}).to_string();
    println!("payload:              {:>6} KiB", bytes.len() / 1024);

    let t0 = Instant::now();
    let list: serde_json::Value = serde_json::from_str(&bytes).unwrap();
    let t_parse = Instant::now();

    let views: Vec<ResourceView> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(ResourceView::from_value)
        .collect::<Option<_>>()
        .unwrap();
    let t_map = Instant::now();

    // Coste del conteo del panel de Tipos con el inventario cargado.
    let mut counts: std::collections::HashMap<&str, usize> = Default::default();
    for v in &views {
        *counts.entry(v.raw_kind.as_str()).or_insert(0) += 1;
    }
    let t_count = Instant::now();

    println!(
        "parse JSON:           {:>5} ms",
        t_parse.duration_since(t0).as_millis()
    );
    println!(
        "mapeo a ResourceView: {:>5} ms",
        t_map.duration_since(t_parse).as_millis()
    );
    println!(
        "conteo Tipos:         {:>5} ms",
        t_count.duration_since(t_map).as_millis()
    );
    assert_eq!(views.len(), 20_000);
    assert_eq!(counts.get("Pod"), Some(&20_000));
    // Márgenes amplios para no volver la CI frágil.
    assert!(t_map.duration_since(t_parse).as_millis() < 20_000);
}

#[tokio::test]
async fn arranque_de_proceso_y_respuesta_de_fixture() {
    // Ciclo completo runner: spawn, salida, lectura acotada. Mide el
    // coste de proceso en torno a cada llamada, separado de parse y
    // render.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("perf-bin");
    std::fs::write(&path, "#!/bin/bash\nprintf 'gke_a\\nb\\n'\n").unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();

    let t0 = Instant::now();
    for _ in 0..50 {
        let mut cmd = Command::new(&path);
        process::run(&mut cmd, Duration::from_secs(5))
            .await
            .expect("run");
    }
    let t1 = Instant::now();
    println!(
        "50 spawns:            {:>5} ms ({} ms/spawn)",
        t1.duration_since(t0).as_millis(),
        t1.duration_since(t0).as_millis() / 50
    );
    assert!(t1.duration_since(t0).as_millis() < 20_000);
}

#[test]
fn limite_de_stdout_32mib_documentado() {
    println!(
        "MAX_STDOUT:           {} MiB",
        process::MAX_STDOUT / (1024 * 1024)
    );
    // El dato es el documento del tope; una violación del mínimo debe
    // fallar sin que clippy la trate como assert de constante.
    if process::MAX_STDOUT < 32 * 1024 * 1024 {
        panic!("el tope de stdout bajó por debajo de 32 MiB");
    }
}
