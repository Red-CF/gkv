use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Normal,
    Filter,
    Picker,
    Help,
    /// Pantalla propia de Artifact Registry: su contrato de teclado está
    /// separado del modo normal.
    Artifacts,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Quit,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    FocusNext,
    FocusPrev,
    Activate,
    Back,
    PickProject,
    PickContext,
    PickNamespace,
    ShowTree,
    ShowEvents,
    OpenArtifacts,
    ShowUsage,
    Refresh,
    OpenFilter,
    ShowHelp,
    Input(char),
    Erase,
    ApplyFilter,
}

pub fn map_key(mode: Mode, key: KeyEvent) -> Option<Action> {
    use Action as A;

    // Press y Repeat funcionan; Release evita acciones duplicadas.
    if key.kind == KeyEventKind::Release {
        return None;
    }

    // La salida global se evalúa antes que el modo.
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C'))
    {
        return Some(A::Quit);
    }

    // Ctrl no se convierte en comando o texto. Ctrl+Alt se admite como AltGr.
    let altgr =
        key.modifiers.contains(KeyModifiers::CONTROL) && key.modifiers.contains(KeyModifiers::ALT);
    if key.modifiers.contains(KeyModifiers::CONTROL) && !altgr {
        return None;
    }

    // Option/AltGr escribe en el filtro; fuera de él no ejecuta comandos.
    if mode != Mode::Filter && key.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }

    match mode {
        Mode::Filter => match key.code {
            KeyCode::Esc => Some(A::Back),
            KeyCode::Enter => Some(A::ApplyFilter),
            KeyCode::Backspace => Some(A::Erase),
            KeyCode::Char(c) => Some(A::Input(c)),
            _ => None,
        },
        Mode::Picker => match key.code {
            KeyCode::Up => Some(A::Up),
            KeyCode::Down => Some(A::Down),
            KeyCode::Enter => Some(A::Activate),
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => Some(A::Back),
            KeyCode::Char(c) => match c.to_ascii_lowercase() {
                'j' => Some(A::Down),
                'k' => Some(A::Up),
                _ => None,
            },
            _ => None,
        },
        Mode::Help => match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Char('?') => {
                Some(A::Back)
            }
            _ => None,
        },
        Mode::Artifacts => match key.code {
            KeyCode::Up => Some(A::Up),
            KeyCode::Down => Some(A::Down),
            KeyCode::Enter => Some(A::Activate),
            KeyCode::Esc => Some(A::Back),
            KeyCode::Char(c) => match c.to_ascii_lowercase() {
                'q' => Some(A::Quit),
                'j' => Some(A::Down),
                'k' => Some(A::Up),
                'r' => Some(A::Refresh),
                _ => None,
            },
            _ => None,
        },
        Mode::Normal => match key.code {
            KeyCode::Up => Some(A::Up),
            KeyCode::Down => Some(A::Down),
            KeyCode::PageUp => Some(A::PageUp),
            KeyCode::PageDown => Some(A::PageDown),
            KeyCode::Home => Some(A::Home),
            KeyCode::End => Some(A::End),
            KeyCode::Tab => Some(A::FocusNext),
            KeyCode::BackTab => Some(A::FocusPrev),
            KeyCode::Enter => Some(A::Activate),
            KeyCode::Esc => Some(A::Back),
            KeyCode::F(1) => Some(A::ShowHelp),
            KeyCode::Char(c) => match c.to_ascii_lowercase() {
                'q' => Some(A::Quit),
                'j' => Some(A::Down),
                'k' => Some(A::Up),
                'p' => Some(A::PickProject),
                'c' => Some(A::PickContext),
                'n' => Some(A::PickNamespace),
                't' => Some(A::ShowTree),
                'e' => Some(A::ShowEvents),
                'a' => Some(A::OpenArtifacts),
                'u' => Some(A::ShowUsage),
                'r' => Some(A::Refresh),
                '/' => Some(A::OpenFilter),
                '?' => Some(A::ShowHelp),
                _ => None,
            },
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn q_escribe_en_el_filtro_en_vez_de_salir() {
        assert_eq!(
            map_key(Mode::Filter, key(KeyCode::Char('q'))),
            Some(Action::Input('q'))
        );
    }

    #[test]
    fn ctrl_c_sale_desde_todos_los_modos() {
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        for mode in [
            Mode::Normal,
            Mode::Filter,
            Mode::Picker,
            Mode::Help,
            Mode::Artifacts,
        ] {
            assert_eq!(map_key(mode, ctrl_c), Some(Action::Quit));
        }
    }

    #[test]
    fn release_no_dispara_acciones() {
        let release = KeyEvent {
            kind: KeyEventKind::Release,
            ..key(KeyCode::Char('q'))
        };
        assert_eq!(map_key(Mode::Normal, release), None);
    }

    #[test]
    fn altgr_escribe_en_el_filtro() {
        let altgr_at = KeyEvent::new(
            KeyCode::Char('@'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        );
        assert_eq!(map_key(Mode::Filter, altgr_at), Some(Action::Input('@')));
    }

    #[test]
    fn shift_tab_retrocede_el_foco() {
        assert_eq!(
            map_key(Mode::Normal, key(KeyCode::BackTab)),
            Some(Action::FocusPrev)
        );
    }
}
