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
    /// Namespace to read. Defaults to the namespace your kubeconfig
    /// assigns to the context, or `default`. All namespaces only from
    /// the picker.
    #[arg(long)]
    namespace: Option<String>,
    /// Seconds per source process before the child is killed. A scoped
    /// read answers in a couple of seconds on a reachable cluster.
    #[arg(long, default_value_t = 15)]
    timeout: u64,
    /// Seconds between automatic snapshot refreshes. 0 disables
    /// them (the default): the refresh stays manual with r.
    #[arg(long, default_value_t = 0)]
    refresh: u64,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    run_tui(&args)?;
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

fn run_tui(args: &Args) -> anyhow::Result<()> {
    enter_raw()?;

    // Todos los caminos de salida (q, Ctrl-C, error, panic) terminan aquí
    // y el terminal se restaura con leave_raw.
    let default_panic = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let _ = leave_raw();
        default_panic(info);
    }));

    let result = run_loop(args);

    leave_raw()?;
    result
}

fn run_loop(args: &Args) -> anyhow::Result<()> {
    let mut terminal: Terminal<CrosstermBackend<Stdout>> =
        Terminal::new(CrosstermBackend::new(io::stdout()))?;
    terminal.hide_cursor()?;
    let mut loader = gkv::loader::Loader::start(Duration::from_secs(args.timeout));
    let mut app = App::with_overrides(
        loader.tx.clone(),
        app::Overrides {
            project: args.project.clone(),
            context: args.context.clone(),
            namespace: args.namespace.clone(),
        },
    );

    // Sonda de prueba para el camino de restauración tras panic (M1).
    if std::env::var_os("GKV_PANIC_PROBE").is_some() {
        panic!("probe: M1 panic-restore check");
    }

    // Refresco periódico opcional. El guard de pending_snapshot evita
    // procesos duplicados aunque el intervalo sea más corto que la carga.
    let refresh = Duration::from_secs(args.refresh);
    let mut last_refresh = std::time::Instant::now();

    loop {
        // Respuestas del worker: drenar sin bloquear el teclado.
        while let Ok(msg) = loader.rx.try_recv() {
            app.handle_msg(msg);
        }
        terminal.draw(|frame| ui::draw(frame, &mut app))?;

        if refresh.as_secs() > 0 && last_refresh.elapsed() >= refresh && !app.pending_snapshot {
            last_refresh = std::time::Instant::now();
            app.refresh_snapshot();
        }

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
