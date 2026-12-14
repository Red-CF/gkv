use std::fmt;

/// Estado visible de una fuente de datos. La UI nunca usa una lista
/// vacía para representar un error: cada estado se dibuja igual de
/// explícito en los cuatro paneles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadState {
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
            LoadState::Loading => write!(f, "cargando"),
            LoadState::Empty => write!(f, "vacío"),
            LoadState::Ready => write!(f, "datos disponibles"),
            LoadState::Error => write!(f, "error"),
            LoadState::Stale => write!(f, "datos obsoletos"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estados_se_etiquetan_con_texto() {
        assert_eq!(LoadState::Error.to_string(), "error");
        assert_eq!(LoadState::Stale.to_string(), "datos obsoletos");
    }
}
