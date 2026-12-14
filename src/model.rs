use std::fmt;

use serde_json::Value;

/// Estado visible de una fuente de datos. La UI nunca usa una lista
/// vacía para representar un error: cada estado se dibuja igual de
/// explícito en los cuatro paneles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LoadState {
    /// Carga iniciada.
    #[default]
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
#[derive(Debug)]
pub struct ResourceView {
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
