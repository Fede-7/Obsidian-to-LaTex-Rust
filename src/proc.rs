//! Esecuzione di processi esterni (Pandoc, LuaLaTeX, npm) con stdout/stderr
//! catturati e timeout.

use std::{
    io::{Read, Write},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Context, Result};

/// Risultato di un processo terminato.
pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).trim().to_string()
    }
}

/// Avvia `cmd`, scrive `stdin` (se presente) e attende la fine.
///
/// stdout e stderr sono letti in thread separati (nessuno stallo se il
/// processo riempie le pipe); allo scadere di `timeout` il processo e tutti
/// quelli che ha avviato vengono terminati e il risultato è un errore.
pub fn run(mut cmd: Command, stdin: Option<Vec<u8>>, timeout: Option<Duration>) -> Result<Output> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    // gruppo di processi proprio: allo scadere si termina anche chi il processo ha avviato
    // (lualatex -> mmdc -> chromium), che altrimenti terrebbe aperte le pipe
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);

    let mut child = cmd
        .spawn()
        .with_context(|| format!("impossibile avviare `{name}` (è nel PATH?)"))?;

    let writer = stdin.map(|data| {
        let mut pipe = child.stdin.take().expect("stdin è piped");
        thread::spawn(move || {
            // il processo può chiudere stdin prima della fine: non è un errore
            let _ = pipe.write_all(&data);
        })
    });
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out_thread = reader(child.stdout.take().map(|p| Box::new(p) as _));
    let err_thread = reader(child.stderr.take().map(|p| Box::new(p) as _));

    let deadline = timeout.map(|t| Instant::now() + t);
    let mut pause = Duration::from_millis(1);
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .with_context(|| format!("attesa di `{name}`"))?
        {
            break Some(status);
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            kill_tree(&mut child);
            let _ = child.wait();
            break None;
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(25));
    };

    let Some(status) = status else {
        // scaduto: i thread di lettura finiscono da soli appena le pipe si chiudono
        return Err(anyhow!(
            "`{name}` non ha risposto entro {} secondi ed è stato terminato",
            timeout.map(|t| t.as_secs()).unwrap_or(0)
        ));
    };

    if let Some(w) = writer {
        let _ = w.join();
    }
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Termina il processo e, su Unix, tutto il suo gruppo.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Ultime `n` righe non vuote di un testo (per i messaggi d'errore).
pub fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    #[test]
    fn captures_stdout_stderr_and_stdin() {
        let out = run(sh("cat; echo err >&2"), Some(b"ciao".to_vec()), None).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, b"ciao");
        assert_eq!(out.stderr_text(), "err");
    }

    #[test]
    fn reports_failure_status() {
        let out = run(sh("echo boom >&2; exit 3"), None, None).unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(out.stderr_text(), "boom");
    }

    #[test]
    fn large_output_does_not_deadlock() {
        let out = run(
            sh("yes x | head -c 3000000; yes y | head -c 3000000 >&2"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(out.stdout.len(), 3_000_000);
        assert_eq!(out.stderr.len(), 3_000_000);
    }

    #[test]
    fn timeout_kills_the_process_and_its_children() {
        let started = Instant::now();
        // `sleep` è figlio della shell: senza il kill del gruppo terrebbe aperte le pipe
        let err = run(sh("sleep 30"), None, Some(Duration::from_millis(200)))
            .err()
            .expect("deve scadere");
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(err.to_string().contains("non ha risposto"), "{err}");
    }

    #[test]
    fn missing_program_is_a_clear_error() {
        let err = run(Command::new("o2l-non-esiste"), None, None)
            .err()
            .unwrap();
        assert!(err.to_string().contains("o2l-non-esiste"));
    }

    #[test]
    fn tail_keeps_last_lines() {
        assert_eq!(tail_lines("a\n\nb\nc\nd\n", 2), "c\nd");
        assert_eq!(tail_lines("", 3), "");
    }
}
