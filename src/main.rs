mod app;
mod keys;
mod ui;

use app::App;
use clap::Parser;
use crossterm::event::{poll, read, Event};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io::{self, Stdout};
use std::panic;
use std::time::Duration;

/// Read-only TUI bridging Google Cloud, GKE and Artifact Registry.
#[derive(Parser, Debug)]
#[command(name = "gkv", version, about)]
struct Args {
    /// Project to inspect. Defaults to the active gcloud project.
    #[arg(long)]
    project: Option<String>,
    /// kubectl context to inspect. Defaults to the current context.
    #[arg(long)]
    context: Option<String>,
    /// Namespace filter. Empty means all namespaces.
    #[arg(long)]
    namespace: Option<String>,
    /// Seconds per source process before the child is killed.
    #[arg(long, default_value_t = 30)]
    timeout: u64,
}

fn main() -> anyhow::Result<()> {
    Args::parse();
    run_tui()?;
    Ok(())
}

fn enter_raw() -> io::Result<()> {
    crossterm::terminal::enable_raw_mode()?;
    crossterm::execute!(io::stdout(), crossterm::terminal::EnterAlternateScreen)?;
    Ok(())
}

fn leave_raw() -> io::Result<()> {
    crossterm::execute!(io::stdout(), crossterm::terminal::LeaveAlternateScreen)?;
    crossterm::terminal::disable_raw_mode()?;
    Ok(())
}

fn run_tui() -> anyhow::Result<()> {
    enter_raw()?;

    // Todos los caminos de salida (q, Ctrl-C, error, panic) terminan aquí
    // y el terminal se restaura con leave_raw.
    let default_panic = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let _ = leave_raw();
        default_panic(info);
    }));

    let result = run_loop();

    leave_raw()?;
    result
}

fn run_loop() -> anyhow::Result<()> {
    let mut terminal: Terminal<CrosstermBackend<Stdout>> =
        Terminal::new(CrosstermBackend::new(io::stdout()))?;
    terminal.hide_cursor()?;
    let mut app = App::new();

    // Sonda de prueba para el camino de restauración tras panic (M1).
    if std::env::var_os("GKV_PANIC_PROBE").is_some() {
        panic!("probe: M1 panic-restore check");
    }

    loop {
        app.update_rows(ui::visible_rows(app.filter.as_deref()));
        terminal.draw(|frame| ui::draw(frame, &app))?;

        // Sin fuente de datos todavía (M2): 100 ms de tick bastan para
        // redibujar en resize y en cambio de estado.
        if poll(Duration::from_millis(100))? {
            let event = read()?;
            if let Event::Key(key) = event {
                if let Some(action) = keys::map_key(app.mode, key) {
                    app.dispatch(action);
                }
            }
        }
        if app.should_quit {
            return Ok(());
        }
    }
}
