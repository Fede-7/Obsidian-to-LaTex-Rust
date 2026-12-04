//! Modalità `--watch`: ricompila quando una nota o un file LaTeX cambia.

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use notify::{EventKind, RecursiveMode, Watcher};
use tracing::{debug, info};

/// Estensioni che, se cambiano, richiedono una nuova build.
const WATCHED_EXTENSIONS: [&str; 5] = ["md", "tex", "sty", "cls", "bib"];

fn is_relevant(path: &Path) -> bool {
    let hidden = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_none_or(|n| n.starts_with('.') || n.ends_with('~') || n.ends_with(".tmp"));
    !hidden
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| WATCHED_EXTENSIONS.contains(&e))
}

/// Osserva `paths` (non ricorsivamente) e chiama `on_change` dopo ogni
/// raffica di modifiche, quando per `debounce` non ne arrivano altre.
/// Termina quando `stop` diventa vero.
pub fn watch(
    paths: &[PathBuf],
    debounce: Duration,
    stop: Arc<AtomicBool>,
    mut on_change: impl FnMut(),
) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let _ = tx.send(res);
    })
    .context("impossibile avviare l'osservazione dei file")?;

    for path in paths {
        watcher
            .watch(path, RecursiveMode::NonRecursive)
            .with_context(|| format!("impossibile osservare {}", path.display()))?;
        info!("Osservo {}", path.display());
    }

    let mut pending_since: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(event)) => {
                let interesting = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) && event.paths.iter().any(|p| is_relevant(p));
                if interesting {
                    debug!("modifica: {:?}", event.paths);
                    pending_since = Some(Instant::now());
                }
            }
            Ok(Err(e)) => debug!("errore di osservazione: {e}"),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if pending_since.is_some_and(|t| t.elapsed() >= debounce) {
            pending_since = None;
            on_change();
            // gli eventi causati dalla build stessa non devono riavviarla
            while rx.try_recv().is_ok() {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::atomic::AtomicUsize, thread};

    #[test]
    fn relevance_filter() {
        assert!(is_relevant(Path::new("/a/Nota.md")));
        assert!(is_relevant(Path::new("main.tex")));
        assert!(!is_relevant(Path::new("main.pdf")));
        assert!(!is_relevant(Path::new(".#Nota.md")));
        assert!(!is_relevant(Path::new("Nota.md~")));
        assert!(!is_relevant(Path::new("senza_estensione")));
    }

    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    fn wait_until(what: &str, cond: impl Fn() -> bool) {
        let start = Instant::now();
        while !cond() {
            assert!(start.elapsed() < Duration::from_secs(10), "timeout: {what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn rebuilds_once_per_burst_of_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let stop = Arc::new(AtomicBool::new(false));
        let _guard = Stop(stop.clone());
        let runs = Arc::new(AtomicUsize::new(0));

        let handle = {
            let (root, stop, runs) = (root.clone(), stop.clone(), runs.clone());
            thread::spawn(move || {
                watch(&[root], Duration::from_millis(200), stop, || {
                    runs.fetch_add(1, Ordering::SeqCst);
                })
                .unwrap();
            })
        };
        thread::sleep(Duration::from_millis(300)); // l'osservatore parte

        // file ignorato: nessuna build
        fs::write(root.join("main.pdf"), "x").unwrap();
        thread::sleep(Duration::from_millis(500));
        assert_eq!(runs.load(Ordering::SeqCst), 0);

        // raffica di tre scritture: una sola build
        for i in 0..3 {
            fs::write(root.join("Nota.md"), format!("v{i}")).unwrap();
            thread::sleep(Duration::from_millis(30));
        }
        wait_until("prima build", || runs.load(Ordering::SeqCst) >= 1);
        thread::sleep(Duration::from_millis(600));
        assert_eq!(runs.load(Ordering::SeqCst), 1);

        stop.store(true, Ordering::Relaxed);
        handle.join().unwrap();
    }
}
