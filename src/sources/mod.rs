pub mod gcloud;
pub mod kubectl;
pub mod process;

use std::fmt;

use process::ProcessError;

/// Causas que la interfaz puede distinguir y explicar: cada una propone
/// una acción distinta (instalar, revisar permisos, reintentar) y ninguna
/// se dibuja como una lista vacía.
#[derive(Debug, Clone)]
pub enum SourceError {
    BinaryMissing {
        source: &'static str,
        bin: String,
    },
    Timeout {
        source: &'static str,
    },
    Denied {
        source: &'static str,
        detail: String,
    },
    /// Credenciales caducadas: el plugin de gcloud no puede renovar el
    /// token sin interacción.
    Auth {
        source: &'static str,
    },
    Exit {
        source: &'static str,
        detail: String,
    },
    NotJson {
        source: &'static str,
    },
    OutputLimit {
        source: &'static str,
        stream: &'static str,
    },
    Io {
        source: &'static str,
        detail: String,
    },
}

impl SourceError {
    pub fn from_process(source: &'static str, err: ProcessError) -> Self {
        match err {
            ProcessError::MissingBinary { bin } => SourceError::BinaryMissing { source, bin },
            ProcessError::Timeout => SourceError::Timeout { source },
            ProcessError::OutputLimit { stream } => SourceError::OutputLimit { source, stream },
            ProcessError::NonZero { stderr, .. } => {
                let stderr = stderr.trim();
                if stderr.contains("Reauthentication failed")
                    || stderr.contains("gcloud auth login")
                    || stderr.contains("refreshing your current auth tokens")
                {
                    return SourceError::Auth { source };
                }
                if stderr.contains("PERMISSION_DENIED")
                    || stderr.contains("Forbidden")
                    || stderr.contains("forbidden")
                    || stderr.contains("Required \"")
                    || stderr.contains("permission")
                {
                    SourceError::Denied {
                        source,
                        detail: truncate(stderr),
                    }
                } else {
                    SourceError::Exit {
                        source,
                        detail: truncate(stderr),
                    }
                }
            }
            ProcessError::Io(e) => SourceError::Io {
                source,
                detail: e.to_string(),
            },
        }
    }
}

fn truncate(text: &str) -> String {
    if text.len() > 400 {
        let mut cut = 400;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("{}…", &text[..cut])
    } else {
        text.to_string()
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceError::BinaryMissing { source, bin } => write!(
                f,
                "{source}: no se encontró el binario {bin}. Instálalo y vuelve a intentar."
            ),
            SourceError::Timeout { source } => write!(
                f,
                "{source}: sin respuesta dentro del plazo; el proceso se cortó. Con kubectl suele ser el control plane inalcanzable (VPN o red). Reintenta con r."
            ),
            SourceError::Auth { source } => write!(
                f,
                "{source}: las credenciales de gcloud caducaron. Ejecuta gcloud auth login y pulsa r."
            ),
            SourceError::Denied { source, detail } => write!(
                f,
                "{source}: permiso denegado por IAM. Revisa el rol de la cuenta activa: {detail}"
            ),
            SourceError::Exit { source, detail } => {
                write!(f, "{source}: salida de error: {detail}")
            }
            SourceError::NotJson { source } => write!(f, "{source}: la salida no es JSON válido"),
            SourceError::OutputLimit { source, stream } => write!(
                f,
                "{source}: la salida de {stream} superó el límite y se descartó"
            ),
            SourceError::Io { source, detail } => {
                write!(f, "{source}: error de I/O: {detail}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_de_permiso_se_distingue_de_salida_generica() {
        use process::ProcessError;
        let denied = SourceError::from_process(
            "gcloud clusters",
            ProcessError::NonZero {
                code: Some(1),
                stdout: String::new(),
                stderr: r#"ERROR: (gcloud.container.clusters.list) ResponseError: code=403, message=Required "container.clusters.list" permission(s)"#.to_string(),
            },
        );
        assert!(matches!(denied, SourceError::Denied { .. }));
        assert!(denied.to_string().contains("permiso denegado"));

        let generic = SourceError::from_process(
            "gcloud clusters",
            ProcessError::NonZero {
                code: Some(2),
                stdout: String::new(),
                stderr: "unknown error happened".to_string(),
            },
        );
        assert!(matches!(generic, SourceError::Exit { .. }));
        assert!(generic.to_string().contains("salida de error"));
    }

    #[test]
    fn mensajes_propone_acciones() {
        assert!(SourceError::BinaryMissing {
            source: "gcloud projects",
            bin: "gcloud".into()
        }
        .to_string()
        .contains("Instálalo"));
    }

    #[test]
    fn detalle_largo_se_ajusta_al_limite() {
        let long = "x".repeat(900);
        let err = SourceError::Exit {
            source: "g",
            detail: truncate(&long),
        };
        let text = err.to_string();
        assert!(text.chars().count() <= 401 + "g: salida de error: ".len());
        assert!(text.ends_with('…'));
    }
}
