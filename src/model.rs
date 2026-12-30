use std::fmt;

use serde_json::Value;

/// Estado visible de una fuente de datos. La UI nunca usa una lista
/// vacía para representar un error: cada estado se dibuja igual de
/// explícito en los cuatro paneles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LoadState {
    /// Nadie ha pedido esta fuente todavía. Distinto de cargando: una
    /// fuente sin petición nunca debe mostrar "cargando".
    #[default]
    Idle,
    /// Carga iniciada.
    Loading,
    /// Respuesta válida con una lista vacía.
    Empty,
    /// Respuesta válida con datos.
    Ready,
    /// Error: la UI conserva el último snapshot válido si lo había.
    Error,
    /// Los datos existieron antes, pero la última lectura falló.
    Stale,
}

impl fmt::Display for LoadState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadState::Idle => write!(f, "sin pedir"),
            LoadState::Loading => write!(f, "cargando"),
            LoadState::Empty => write!(f, "vacío"),
            LoadState::Ready => write!(f, "datos disponibles"),
            LoadState::Error => write!(f, "error"),
            LoadState::Stale => write!(f, "datos obsoletos"),
        }
    }
}

/// Cambio de pestaña de la lista de tipos (M1..M3): aún no es un nodo
/// del modelo de recursos.
#[derive(Clone, Debug)]
pub struct ResourceView {
    /// Kind tal como llegó en el JSON (sin abreviar).
    pub raw_kind: String,
    pub kind: String,
    pub name: String,
    pub namespace: String,
    pub uid: String,
    /// Referencia de ownership cruda cuando llegó en la respuesta.
    pub owner: Option<(String, String, String)>,
    /// Resumen breve para la columna de estado; se completa en M4.
    pub state: String,
    /// JSON original recortado para el panel de detalle.
    pub raw: Value,
}

impl ResourceView {
    /// Parse parcial: lo que falta queda vacío y el recurso sobrevive.
    pub fn from_value(value: &Value) -> Option<Self> {
        let kind = value.get("kind")?.as_str()?.to_string();
        let metadata = value.get("metadata")?;
        let name = metadata.get("name")?.as_str()?.to_string();
        let namespace = metadata
            .get("namespace")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let uid = metadata
            .get("uid")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let owner = value
            .get("metadata")
            .and_then(|m| m.get("ownerReferences"))
            .and_then(Value::as_array)
            .and_then(|refs| refs.first())
            .and_then(|o| {
                let (k, n, u) = (
                    o.get("kind")?.as_str()?.to_string(),
                    o.get("name")?.as_str()?.to_string(),
                    o.get("uid")?.as_str()?.to_string(),
                );
                Some((k, n, u))
            });
        let state = summarize(&kind, value);
        Some(Self {
            raw_kind: kind.clone(),
            kind: display_kind(&kind),
            name,
            namespace,
            uid,
            owner,
            state,
            raw: value.clone(),
        })
    }
}

fn display_kind(kind: &str) -> String {
    match kind {
        "HorizontalPodAutoscaler" => "HPA".to_string(),
        other => other.to_string(),
    }
}

/// Primer vistazo del estado bruto sin derivar severidad (M4).
fn summarize(kind: &str, value: &Value) -> String {
    let status = value.get("status");
    match kind {
        "Pod" => {
            let phase = status
                .and_then(|s| s.get("phase"))
                .and_then(Value::as_str)
                .unwrap_or("?");
            let waiting = status
                .and_then(|s| s.get("containerStatuses"))
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter().find_map(|c| {
                        c.get("state")?
                            .get("waiting")?
                            .get("reason")?
                            .as_str()
                            .map(String::from)
                    })
                });
            match waiting {
                Some(reason) => format!("{phase} · {reason}"),
                None => phase.to_string(),
            }
        }
        "Deployment" => {
            format!(
                "{}/{} ready",
                status
                    .and_then(|s| s.get("readyReplicas"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                status
                    .and_then(|s| s.get("replicas"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
            )
        }
        "Node" => {
            let ready = status
                .and_then(|s| s.get("conditions"))
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter()
                        .filter(|c| c.get("type").and_then(Value::as_str) == Some("Ready"))
                        .find_map(|c| c.get("status").and_then(Value::as_str).map(String::from))
                })
                .unwrap_or_default();
            if ready.is_empty() {
                "?".to_string()
            } else {
                ready
            }
        }
        "Service" => value
            .get("spec")
            .and_then(|s| s.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string(),
        "HorizontalPodAutoscaler" => format!(
            "{}/{}-{}",
            status
                .and_then(|s| s.get("currentReplicas"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            value
                .get("spec")
                .and_then(|s| s.get("minReplicas"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            value
                .get("spec")
                .and_then(|s| s.get("maxReplicas"))
                .and_then(Value::as_i64)
                .unwrap_or(0)
        ),
        _ => "?".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pod_extrae_fase_y_waiting() {
        let raw = r#"{"kind":"Pod","metadata":{"name":"p1","namespace":"app","uid":"u1",
            "ownerReferences":[{"kind":"ReplicaSet","name":"rs","uid":"u2"}]},
            "status":{"phase":"Running","containerStatuses":[{"state":{"waiting":{"reason":"CrashLoopBackOff"}}}]}}"#;
        let view = ResourceView::from_value(&serde_json::from_str(raw).unwrap()).unwrap();
        assert_eq!(view.kind, "Pod");
        assert_eq!(view.state, "Running · CrashLoopBackOff");
        assert_eq!(view.owner.as_ref().unwrap().1, "rs");
    }

    #[test]
    fn hpa_se_abrevia_y_deployment_cuenta_ready() {
        let hpa = r#"{"kind":"HorizontalPodAutoscaler","metadata":{"name":"h","uid":"u1"},
            "spec":{"minReplicas":2,"maxReplicas":6},"status":{"currentReplicas":3}}"#;
        let view = ResourceView::from_value(&serde_json::from_str(hpa).unwrap()).unwrap();
        assert_eq!(view.kind, "HPA");
        assert_eq!(view.state, "3/2-6");

        let deploy = r#"{"kind":"Deployment","metadata":{"name":"d","uid":"u1"},
            "status":{"replicas":3,"readyReplicas":2}}"#;
        let view = ResourceView::from_value(&serde_json::from_str(deploy).unwrap()).unwrap();
        assert_eq!(view.state, "2/3 ready");
    }

    #[test]
    fn recurso_sin_uid_sigue_parseando() {
        let minimal = r#"{"kind":"Service","metadata":{"name":"svc"},"spec":{"type":"ClusterIP"}}"#;
        let view = ResourceView::from_value(&serde_json::from_str(minimal).unwrap()).unwrap();
        assert_eq!(view.uid, "");
        assert_eq!(view.state, "ClusterIP");
    }
}

/// Severidad derivada para la tabla. Regla del plan: mostrar estado
/// bruto junto a la severidad, nunca convertir un desconocido en OK.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Ok,
    Warn,
    Err,
    Unknown,
}

impl Severity {
    pub fn label(&self) -> &'static str {
        match self {
            Severity::Ok => "OK",
            Severity::Warn => "WARN",
            Severity::Err => "ERROR",
            Severity::Unknown => "UNKNOWN",
        }
    }
}

/// Derivación conservadora: cualquier valor que no se entienda es
/// UNKNOWN, y un Running con contenedores no listos no es saludable.
pub fn severity(view: &ResourceView) -> Severity {
    match view.raw_kind.as_str() {
        "Pod" => {
            let phase = view.raw.pointer("/status/phase").and_then(Value::as_str);
            let all_ready = view
                .raw
                .pointer("/status/containerStatuses")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .all(|c| c.get("ready").and_then(Value::as_bool) == Some(true))
                });
            match (phase, all_ready) {
                (Some("Running"), Some(true)) => Severity::Ok,
                (Some("Running"), _) => Severity::Warn,
                (Some("Pending"), _) => Severity::Warn,
                (Some("Failed"), _) | (Some("Succeeded"), _) => Severity::Err,
                _ => Severity::Unknown,
            }
        }
        "Deployment" => {
            let desired = view.raw.pointer("/status/replicas").and_then(Value::as_i64);
            let ready = view
                .raw
                .pointer("/status/readyReplicas")
                .and_then(Value::as_i64);
            match (desired, ready) {
                (Some(d), Some(r)) if r == d && d > 0 => Severity::Ok,
                (Some(_), Some(0)) => Severity::Err,
                (Some(_), Some(_)) => Severity::Warn,
                _ => Severity::Unknown,
            }
        }
        "Node" => view
            .raw
            .pointer("/status/conditions")
            .and_then(Value::as_array)
            .and_then(|list| {
                list.iter()
                    .find(|c| c.get("type").and_then(Value::as_str) == Some("Ready"))
                    .and_then(|c| {
                        c.get("status")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                    })
            })
            .map(|ready| match ready.as_str() {
                "True" => Severity::Ok,
                "False" => Severity::Err,
                _ => Severity::Unknown,
            })
            .unwrap_or(Severity::Unknown),
        "Service" | "Ingress" => Severity::Ok,
        "ReplicaSet" => {
            let desired = view.raw.pointer("/spec/replicas").and_then(Value::as_i64);
            let ready = view
                .raw
                .pointer("/status/readyReplicas")
                .and_then(Value::as_i64);
            match (desired, ready) {
                (Some(d), Some(r)) if r == d => Severity::Ok,
                (Some(_), Some(0)) => Severity::Err,
                (Some(_), Some(_)) => Severity::Warn,
                _ => Severity::Unknown,
            }
        }
        _ => Severity::Unknown,
    }
}

/// Evento de Kubernetes, parse parcial para la vista bajo demanda.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventView {
    pub reason: String,
    pub kind: String,
    pub message: String,
    pub count: i64,
    pub last: String,
}

impl EventView {
    pub fn from_value(value: &Value) -> Option<Self> {
        event_from_value(value)
    }
}

pub fn event_from_value(value: &Value) -> Option<EventView> {
    let reason = value.get("reason")?.as_str()?.to_string();
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let count = value.get("count").and_then(Value::as_i64).unwrap_or(0);
    let last = value
        .get("lastTimestamp")
        .or_else(|| value.get("eventTime"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some(EventView {
        reason,
        kind,
        message,
        count,
        last,
    })
}

#[cfg(test)]
mod severity_tests {
    use super::*;

    fn view_of(raw: &str) -> ResourceView {
        ResourceView::from_value(&serde_json::from_str(raw).unwrap()).unwrap()
    }

    #[test]
    fn pod_running_listo_es_ok_y_crashloop_es_warn_con_estado_bruto() {
        let ok = view_of(
            r#"{"kind":"Pod","metadata":{"name":"p","uid":"u"},
            "status":{"phase":"Running","containerStatuses":[{"ready":true}]}}"#,
        );
        assert_eq!(severity(&ok), Severity::Ok);
        assert_eq!(ok.state, "Running");

        let bad = view_of(
            r#"{"kind":"Pod","metadata":{"name":"c","uid":"u"},
            "status":{"phase":"Running","containerStatuses":[{"state":{"waiting":{"reason":"CrashLoopBackOff"}},"ready":false}]}}"#,
        );
        assert_eq!(severity(&bad), Severity::Warn);
        assert_eq!(bad.state, "Running · CrashLoopBackOff");
    }

    #[test]
    fn deployment_parcial_avisos_y_nodo_unknown() {
        let partial = view_of(
            r#"{"kind":"Deployment","metadata":{"name":"d","uid":"u"},
            "status":{"replicas":3,"readyReplicas":1}}"#,
        );
        assert_eq!(severity(&partial), Severity::Warn);

        let dead =
            view_of(r#"{"kind":"Deployment","metadata":{"name":"d","uid":"u"},"status":{}}"#);
        let _ = dead; // sin estado: UNKNOWN
        assert_eq!(severity(&dead), Severity::Unknown);

        let node = view_of(
            r#"{"kind":"Node","metadata":{"name":"n","uid":"u"},
            "status":{"conditions":[{"type":"Ready","status":"Unknown","reason":"NodeStatusUnknown"}]}}"#,
        );
        assert_eq!(severity(&node), Severity::Unknown);
        assert_eq!(node.state, "Unknown");
    }

    #[test]
    fn evento_parsea_campos_con_defaults() {
        let ev = event_from_value(
            &serde_json::from_str(
                r#"{"reason":"BackOff",
            "type":"Warning","message":"Back-off x","count":27,
            "lastTimestamp":"2026-12-14T11:58:00Z"}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(ev.reason, "BackOff");
        assert_eq!(ev.kind, "Warning");
        assert_eq!(ev.count, 27);
        // Evento sin type/count: defaults, no error.
        let minimal =
            event_from_value(&serde_json::from_str(r#"{"reason":"Started"}"#).unwrap()).unwrap();
        assert_eq!(minimal.count, 0);
        assert_eq!(minimal.kind, "");
    }
}
