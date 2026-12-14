use gkv::model::ResourceView;
use gkv::relations::{relations_for, Evidence};

fn view(raw: serde_json::Value) -> ResourceView {
    ResourceView::from_value(&raw).unwrap()
}

fn deploy(uid: &str, name: &str) -> ResourceView {
    view(serde_json::json!({
        "kind": "Deployment",
        "metadata": {"name": name, "namespace": "app", "uid": uid},
        "spec": {"replicas": 1},
        "status": {"replicas": 1, "readyReplicas": 1}
    }))
}

#[test]
fn ownership_por_uid_y_namespace() {
    let d = deploy("d1", "api");
    let rs = view(serde_json::json!({
        "kind": "ReplicaSet",
        "metadata": {"name": "api-7d9f8", "namespace": "app", "uid": "rs1",
            "ownerReferences": [{"kind": "Deployment", "name": "api", "uid": "d1"}]},
        "status": {"replicas": 1, "readyReplicas": 1}
    }));
    let rels = relations_for(&d, &[d.clone(), rs], &[]);
    assert!(rels
        .iter()
        .any(|r| r.to == "ReplicaSet/api-7d9f8" && r.evidence == Evidence::Ownership));
}

#[test]
fn recurso_recreado_con_mismo_nombre_produce_uid_no_resuelto() {
    // El Deployment viejo desapareció: el owner apunta a un UID que ya no
    // existe. Prohibido inventar la arista por similitud de nombre.
    let rs = view(serde_json::json!({
        "kind": "ReplicaSet",
        "metadata": {"name": "api-abc", "namespace": "app", "uid": "rsN",
            "ownerReferences": [{"kind": "Deployment", "name": "api", "uid": "uid-viejo"}]},
        "status": {"replicas": 1}
    }));
    let d_nuevo = deploy("uid-nuevo", "api");
    let rels = relations_for(&rs, &[rs.clone(), d_nuevo], &[]);
    let owner = rels
        .iter()
        .find(|r| r.from.contains("ReplicaSet/api-abc"))
        .expect("owner edge");
    assert!(owner.unresolved, "uid distinto no se resuelve");
    assert!(owner.to.contains("no resuelto"));
}

#[test]
fn service_sin_selector_es_caso_aparte_sin_aristas_falsas() {
    let svc = view(serde_json::json!({
        "kind": "Service",
        "metadata": {"name": "api", "namespace": "app", "uid": "s1"},
        "spec": {"type": "ExternalName", "externalName": "db.internal"}
    }));
    let pod = view(serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "api-1", "namespace": "app", "uid": "p1"},
        "status": {"phase": "Running"}
    }));
    let rels = relations_for(&svc, &[svc.clone(), pod.clone()], &[]);
    let mark = rels
        .iter()
        .find(|r| r.to.contains("sin selector"))
        .expect("marcador de service sin selector");
    assert!(mark.unresolved);
    // Ninguna arista de selección hacia el pod por similitud de nombre.
    assert!(!rels.iter().any(|r| r.to.contains("api-1")));
    // Y desde el Pod tampoco hay relacion con el Service.
    let rels_pod = relations_for(&pod, &[svc, pod.clone()], &[]);
    assert!(!rels_pod.iter().any(|r| r.to.contains("Service/api")));
}

#[test]
fn selector_de_service_cruza_por_labels() {
    let svc = view(serde_json::json!({
        "kind": "Service",
        "metadata": {"name": "api", "namespace": "app", "uid": "s1"},
        "spec": {"type": "ClusterIP", "selector": {"app": "example-api"}}
    }));
    let pod = view(serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "api-1", "namespace": "app", "uid": "p1",
            "labels": {"app": "example-api"}},
        "status": {"phase": "Running"}
    }));
    let rels = relations_for(&svc, &[svc.clone(), pod.clone()], &[]);
    assert!(rels
        .iter()
        .any(|r| r.evidence == Evidence::Selection && r.to == "Pod/api-1"));
}

#[test]
fn ingress_backend_y_hpa_target_resueltos_y_no_resueltos() {
    let ing = view(serde_json::json!({
        "kind": "Ingress",
        "metadata": {"name": "gw", "namespace": "app", "uid": "i1"},
        "spec": {"rules": [
            {"http": {"paths": [
                {"backend": {"service": {"name": "example-api", "port": {"number": 8080}}}}
            ]}}
        ]}
    }));
    let svc = view(serde_json::json!({
        "kind": "Service",
        "metadata": {"name": "example-api", "namespace": "app", "uid": "s1"},
        "spec": {"type": "ClusterIP"}
    }));
    let rels = relations_for(&ing, &[ing.clone(), svc], &[]);
    let edge = rels
        .iter()
        .find(|r| r.to == "Service/example-api")
        .expect("backend edge");
    assert_eq!(edge.evidence, Evidence::Config);
    assert!(!edge.unresolved);

    let hpa = view(serde_json::json!({
        "kind": "HorizontalPodAutoscaler",
        "metadata": {"name": "h", "namespace": "app", "uid": "h1"},
        "spec": {"scaleTargetRef": {"kind": "Deployment", "name": "fantasma"}}
    }));
    let rels_h = relations_for(&hpa, std::slice::from_ref(&hpa), &[]);
    let h = rels_h
        .iter()
        .find(|r| r.to.contains("fantasma"))
        .expect("hpa edge");
    assert!(h.unresolved);
}

#[test]
fn pod_apunta_al_nodo_observado() {
    let pod = view(serde_json::json!({
        "kind": "Pod",
        "metadata": {"name": "p", "namespace": "app", "uid": "p1"},
        "spec": {"nodeName": "node-a"},
        "status": {"phase": "Running", "containerStatuses": [{"ready": true}]}
    }));
    let node = view(serde_json::json!({
        "kind": "Node",
        "metadata": {"name": "node-a", "uid": "n1"},
        "status": {"conditions": [{"type": "Ready", "status": "True"}]}
    }));
    let rels = relations_for(
        &pod,
        std::slice::from_ref(&pod),
        std::slice::from_ref(&node),
    );
    let edge = rels
        .iter()
        .find(|r| r.to == "Node/node-a")
        .expect("placement");
    assert_eq!(edge.evidence, Evidence::Placement);
    assert!(!edge.unresolved);
}
