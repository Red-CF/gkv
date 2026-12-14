//! Relaciones visibles del snapshot. Reglas del plan:
//! - ownership por `ownerReferences` resuelto por UID y namespace.
//! - Service→Pods por `spec.selector` comparado con labels: es selección,
//!   nunca ownership.
//! - Ingress→Service y HPA→objetivo por referencias explícitas del spec.
//! - Pod→Node por `spec.nodeName` (ubicación observada).
//!
//! Un owner ausente o un UID distinto no producen aristas falsas: se
//! marca "no resuelto" y ya está.

use crate::model::ResourceView;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evidence {
    /// ownerReferences resuelto por UID.
    Ownership,
    /// spec.selector comparado con labels del Pod.
    Selection,
    /// Backends/targetRef declarados en el spec.
    Config,
    /// spec.nodeName observado en el snapshot.
    Placement,
}

impl Evidence {
    pub fn label(&self) -> &'static str {
        match self {
            Evidence::Ownership => "ownership",
            Evidence::Selection => "selección",
            Evidence::Config => "config",
            Evidence::Placement => "ubicación",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    /// Flecha legible: el recurso elegido en el extremo "from".
    pub from: String,
    pub to: String,
    pub evidence: Evidence,
    /// Referencia declarada que no se pudo resolver en el snapshot.
    pub unresolved: bool,
}

impl Relation {
    pub fn arrow(&self) -> char {
        if self.unresolved {
            '⇢'
        } else {
            '→'
        }
    }
}

fn labels(value: &serde_json::Value) -> Option<&serde_json::Map<String, serde_json::Value>> {
    value.pointer("/metadata/labels")?.as_object()
}

/// Relación de un recurso: hijos declarados y padres observados.
pub fn relations_for<'a>(
    target: &'a ResourceView,
    resources: &'a [ResourceView],
    nodes: &'a [ResourceView],
) -> Vec<Relation> {
    // El kind crudo manda: la vista abrevia (HPA).
    let raw_kind = &target.raw_kind;
    let mut out: Vec<Relation> = Vec::new();

    // Hijos: quien me declara como owner (uid distinto al propio).
    for other in resources {
        if other.uid == target.uid {
            continue;
        }
        if let Some((_owner_kind, _owner_name, ou)) = &other.owner {
            if *ou == target.uid && *_owner_kind == *raw_kind {
                out.push(Relation {
                    from: format!("{}/{}", target.kind, target.name),
                    to: format!("{}/{}", other.kind, other.name),
                    evidence: Evidence::Ownership,
                    unresolved: false,
                });
            }
        }
    }

    // Owner declarado del objetivo: resuelto o no resuelto, nunca inventado.
    if let Some((ok, on, ou)) = &target.owner {
        let resolved = resources.iter().any(|r| r.uid == *ou);
        out.push(Relation {
            from: format!("{}/{}", target.kind, target.name),
            to: if resolved {
                format!("{}/{}", ok, on)
            } else {
                format!("{}/{} (no resuelto)", ok, on)
            },
            evidence: Evidence::Ownership,
            unresolved: !resolved,
        });
    }

    // Service selector → Pods con labels compatibles en el mismo ns.
    if raw_kind == "Service" {
        let selector = labels_of(target.raw.pointer("/spec/selector"));
        if let Some(selector) = selector {
            if !selector.is_empty() {
                let label_sel: Vec<(String, String)> = selector
                    .iter()
                    .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                    .collect();
                for pod in resources {
                    if pod.kind != "Pod" || pod.namespace != target.namespace {
                        continue;
                    }
                    if let Some(pod_labels) = labels(pod.raw_value()) {
                        if label_sel.iter().all(|(k, v)| {
                            pod_labels.get(k).and_then(|x| x.as_str()) == Some(v.as_str())
                        }) {
                            out.push(Relation {
                                from: format!("Service/{}", target.name),
                                to: format!("Pod/{}", pod.name),
                                evidence: Evidence::Selection,
                                unresolved: false,
                            });
                        }
                    }
                }
            }
        } else {
            // Service sin selector: caso aparte, sin aristas por similitud.
            out.push(Relation {
                from: format!("Service/{}", target.name),
                to: "sin selector (endpoints no derivables)".to_string(),
                evidence: Evidence::Selection,
                unresolved: true,
            });
        }
    }

    // Ingress → Services nombrados en sus rules.
    if raw_kind == "Ingress" {
        let names = backend_services(target.raw_value());
        if names.is_empty() {
            out.push(Relation {
                from: format!("Ingress/{}", target.name),
                to: "sin backends declarados".to_string(),
                evidence: Evidence::Config,
                unresolved: true,
            });
        }
        for svc in names {
            let resolved = resources
                .iter()
                .any(|r| r.kind == "Service" && r.name == svc && r.namespace == target.namespace);
            out.push(Relation {
                from: format!("Ingress/{}", target.name),
                to: if resolved {
                    format!("Service/{}", svc)
                } else {
                    format!("Service/{} (no resuelto)", svc)
                },
                evidence: Evidence::Config,
                unresolved: !resolved,
            });
        }
    }

    // HPA → scaleTargetRef.
    if raw_kind == "HorizontalPodAutoscaler" {
        let (rt, rn) = target_ref(target.raw_value()).unzip();
        match (rt, rn) {
            (Some(rt), Some(rn)) => {
                let resolved = resources
                    .iter()
                    .any(|r| r.kind == rt && r.name == rn && r.namespace == target.namespace);
                out.push(Relation {
                    from: format!("HPA/{}", target.name),
                    to: if resolved {
                        format!("{}/{}", rt, rn)
                    } else {
                        format!("{}/{} (no resuelto)", rt, rn)
                    },
                    evidence: Evidence::Config,
                    unresolved: !resolved,
                });
            }
            _ => out.push(Relation {
                from: format!("HPA/{}", target.name),
                to: "sin scaleTargetRef declarado".to_string(),
                evidence: Evidence::Config,
                unresolved: true,
            }),
        }
    }

    // Pod → Node por nodeName.
    if raw_kind == "Pod" {
        if let Some(node_name) = target
            .raw_value()
            .pointer("/spec/nodeName")
            .and_then(|n| n.as_str())
        {
            let exists = nodes.iter().any(|n| n.name == node_name);
            out.push(Relation {
                from: format!("Pod/{}", target.name),
                to: if exists {
                    format!("Node/{}", node_name)
                } else {
                    format!("Node/{} (no resuelto)", node_name)
                },
                evidence: Evidence::Placement,
                unresolved: !exists,
            });
        }
    }

    out
}

fn labels_of(
    value: Option<&serde_json::Value>,
) -> Option<&serde_json::Map<String, serde_json::Value>> {
    value.and_then(|v| v.as_object())
}

fn backend_services(value: &serde_json::Value) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(rules) = value.pointer("/spec/rules").and_then(|r| r.as_array()) {
        for rule in rules {
            if let Some(paths) = rule.pointer("/http/paths").and_then(|p| p.as_array()) {
                for path in paths {
                    if let Some(name) = path
                        .pointer("/backend/service/name")
                        .and_then(|n| n.as_str())
                    {
                        names.push(name.to_string());
                    }
                }
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

fn target_ref(value: &serde_json::Value) -> Option<(String, String)> {
    let spec = value.get("spec")?;
    let kind = spec.get("scaleTargetRef")?.get("kind")?.as_str()?;
    let name = spec.get("scaleTargetRef")?.get("name")?.as_str()?;
    Some((kind.to_string(), name.to_string()))
}

impl ResourceView {
    pub fn raw_value(&self) -> &serde_json::Value {
        &self.raw
    }
}
