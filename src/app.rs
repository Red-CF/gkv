use crate::keys::{Action, Mode};

/// Número de filas visibles que salta PageUp/PageDown.
const PAGE: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Types,
    Resources,
    Detail,
}

pub struct App {
    pub mode: Mode,
    pub should_quit: bool,
    /// panel with keyboard focus
    pub focus: Panel,
    /// applied filter, shown in header/footer
    pub filter: Option<String>,
    /// editable filter draft while mode == Filter
    pub draft: String,
    /// selected row in the resources table
    pub selected: usize,
    pub rows: usize,
}

impl App {
    pub fn new() -> Self {
        Self {
            mode: Mode::Normal,
            should_quit: false,
            focus: Panel::Resources,
            filter: None,
            draft: String::new(),
            selected: 0,
            rows: 0,
        }
    }

    pub fn update_rows(&mut self, rows: usize) {
        self.rows = rows;
        if rows == 0 {
            self.selected = 0;
        } else if self.selected >= rows {
            self.selected = rows - 1;
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        use Action as A;
        match self.mode {
            Mode::Normal => self.dispatch_normal(action),
            Mode::Filter => match action {
                A::Input(c) => self.draft.push(c),
                A::Erase => {
                    self.draft.pop();
                }
                A::ApplyFilter => {
                    let trimmed = self.draft.trim().to_string();
                    self.filter = (!trimmed.is_empty()).then_some(trimmed);
                    self.mode = Mode::Normal;
                    self.selected = 0;
                }
                A::Back => {
                    self.draft.clear();
                    self.mode = Mode::Normal;
                }
                A::Quit => self.should_quit = true,
                _ => {}
            },
            Mode::Picker => match action {
                A::Activate => self.mode = Mode::Normal, // selección real llega con M3
                A::Back => self.mode = Mode::Normal,
                A::Up | A::Down => {} // navegar el picker llega con M3
                A::Quit => self.should_quit = true,
                _ => {}
            },
            Mode::Help => match action {
                A::Back => self.mode = Mode::Normal,
                A::Quit => self.should_quit = true,
                _ => {}
            },
        }
    }

    fn dispatch_normal(&mut self, action: Action) {
        use Action as A;
        match action {
            A::Quit => self.should_quit = true,
            A::Back => {} // sin historial de navegación hasta M3
            A::Up => self.move_up(),
            A::Down => self.move_down(),
            A::PageUp => self.move_up_by(PAGE),
            A::PageDown => self.move_down_by(PAGE),
            A::Home => self.selected = 0,
            A::End => {
                self.selected = self.rows.saturating_sub(1);
            }
            A::FocusNext => {
                self.focus = match self.focus {
                    Panel::Types => Panel::Resources,
                    Panel::Resources => Panel::Detail,
                    Panel::Detail => Panel::Types,
                }
            }
            A::FocusPrev => {
                self.focus = match self.focus {
                    Panel::Types => Panel::Detail,
                    Panel::Resources => Panel::Types,
                    Panel::Detail => Panel::Resources,
                }
            }
            A::Activate => {} // detalle completo llega con M3/M4
            A::OpenFilter => {
                self.draft = self.filter.clone().unwrap_or_default();
                self.mode = Mode::Filter;
            }
            A::ShowHelp => self.mode = Mode::Help,
            // pickers y vistas especializadas llegan con M3+
            A::PickProject | A::PickContext | A::PickNamespace => self.mode = Mode::Picker,
            A::ShowTree | A::ShowEvents | A::OpenArtifacts | A::ShowUsage | A::Refresh => {}
            A::Input(_) | A::Erase | A::ApplyFilter => {}
        }
    }

    fn move_up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    fn move_down(&mut self) {
        if self.rows > 0 {
            self.selected = (self.selected + 1).min(self.rows - 1);
        }
    }

    fn move_up_by(&mut self, n: usize) {
        self.selected = self.selected.saturating_sub(n);
    }

    fn move_down_by(&mut self, n: usize) {
        if self.rows > 0 {
            self.selected = (self.selected + n).min(self.rows - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtro_enter_aplica_y_esc_restaura() {
        let mut app = App::new();
        app.update_rows(3);
        app.dispatch(Action::OpenFilter);
        app.draft.push_str("api");
        app.dispatch(Action::ApplyFilter);
        app.dispatch(Action::OpenFilter);
        app.dispatch(Action::Back);
        assert_eq!(app.filter.as_deref(), Some("api"));
        assert_eq!(app.draft, "");
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn filtro_borrado_completo_limpia_el_filtro() {
        let mut app = App::new();
        app.update_rows(3);
        app.dispatch(Action::OpenFilter);
        app.draft.push('x');
        app.dispatch(Action::ApplyFilter);
        app.dispatch(Action::OpenFilter);
        app.dispatch(Action::Erase);
        app.dispatch(Action::ApplyFilter);
        assert_eq!(app.filter, None);
    }
}
