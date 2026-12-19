//! `o2l doctor`: controlla gli strumenti esterni e il progetto.
//!
//! Gli strumenti vengono **eseguiti** (`--version`), non solo cercati nel `PATH`:
//! un `node` che non parte per una libreria condivisa mancante, per esempio dopo un
//! aggiornamento parziale del sistema, viene mostrato con il suo messaggio d'errore.

use std::{path::Path, process::Command, time::Duration};

use crate::{build, config::Config, proc};

/// Versione minima di Pandoc (l'AST JSON e i filtri la richiedono).
const PANDOC_MIN: (u32, u32) = (3, 8);
/// Versione minima di Node.js richiesta da mermaid-cli.
const NODE_MIN: (u32, u32) = (22, 13);

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    pub detail: String,
    pub hint: Option<String>,
}

impl Check {
    fn ok(name: &'static str, detail: impl Into<String>) -> Self {
        Check {
            name,
            status: Status::Ok,
            detail: detail.into(),
            hint: None,
        }
    }
    fn warn(name: &'static str, detail: impl Into<String>, hint: impl Into<String>) -> Self {
        Check {
            name,
            status: Status::Warn,
            detail: detail.into(),
            hint: Some(hint.into()),
        }
    }
    fn fail(name: &'static str, detail: impl Into<String>, hint: impl Into<String>) -> Self {
        Check {
            name,
            status: Status::Fail,
            detail: detail.into(),
            hint: Some(hint.into()),
        }
    }
}

/// Primo `major.minor` che compare nel testo (`pandoc 3.8.2.1`, `v22.13.0`).
pub fn parse_version(text: &str) -> Option<(u32, u32)> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let mut parts = text[start..]
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()?
        .split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

/// Esegue `program args` e ne restituisce la prima riga di output, o l'errore.
fn first_line(program: &std::ffi::OsStr, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    match proc::run(cmd, None, Some(Duration::from_secs(60))) {
        Ok(out) if out.status.success() => {
            // alcuni strumenti (dot -V) scrivono la versione su stderr
            let first = |text: &str| text.lines().next().unwrap_or("").trim().to_string();
            let line = first(&String::from_utf8_lossy(&out.stdout));
            Ok(if line.is_empty() {
                first(&out.stderr_text())
            } else {
                line
            })
        }
        Ok(out) => Err(proc::tail_lines(&out.stderr_text(), 3)),
        Err(e) => Err(format!("{e:#}")),
    }
}

const DOCKER_HINT: &str =
    "In alternativa usa l'immagine Docker: scripts/o2l-docker.sh (non serve installare nulla).";

fn check_pandoc() -> Check {
    match first_line("pandoc".as_ref(), &["--version"]) {
        Err(e) => Check::fail(
            "pandoc",
            e,
            format!("Installa Pandoc >= 3.8 (https://pandoc.org/installing.html). {DOCKER_HINT}"),
        ),
        Ok(line) => match parse_version(&line) {
            Some(v) if v >= PANDOC_MIN => Check::ok("pandoc", line),
            _ => Check::fail(
                "pandoc",
                format!("{line}: troppo vecchio"),
                format!(
                    "Serve Pandoc >= {}.{}. {DOCKER_HINT}",
                    PANDOC_MIN.0, PANDOC_MIN.1
                ),
            ),
        },
    }
}

fn check_lualatex() -> Check {
    match first_line("lualatex".as_ref(), &["--version"]) {
        Ok(line) => Check::ok("lualatex", line),
        Err(e) => Check::fail(
            "lualatex",
            e,
            format!(
                "Installa TeX Live con LuaLaTeX (pacchetti luatex e latex-extra). {DOCKER_HINT}"
            ),
        ),
    }
}

fn check_node() -> Check {
    match first_line("node".as_ref(), &["--version"]) {
        Err(e) => Check::fail(
            "node",
            e,
            format!(
                "Node.js non parte: sul tuo sistema potrebbe essere un aggiornamento parziale \
                 (completa l'aggiornamento dei pacchetti) oppure installa Node con fnm/nvm. {DOCKER_HINT}"
            ),
        ),
        Ok(line) => match parse_version(&line) {
            Some(v) if v >= NODE_MIN => Check::ok("node", line),
            _ => Check::warn(
                "node",
                format!("{line}: versione vecchia"),
                format!(
                    "mermaid-cli richiede Node >= {}.{}.",
                    NODE_MIN.0, NODE_MIN.1
                ),
            ),
        },
    }
}

fn check_mermaid(cfg: &Config, node_ok: bool) -> Check {
    match build::resolve_mmdc(cfg) {
        Some(path) => match first_line(path.as_os_str(), &["--version"]) {
            Ok(v) => Check::ok("mmdc", format!("{v} ({})", path.display())),
            Err(e) => Check::fail(
                "mmdc",
                format!("{} non parte: {e}", path.display()),
                format!("Se manca Chromium o node è rotto, correggi quello. {DOCKER_HINT}"),
            ),
        },
        None if !node_ok => Check::fail(
            "mmdc",
            "non installato e node non funziona",
            format!("Senza node mermaid-cli non si può installare. {DOCKER_HINT}"),
        ),
        None => match first_line("npm".as_ref(), &["--version"]) {
            Ok(v) => Check::warn(
                "mmdc",
                format!("non installato (npm {v})"),
                "Verrà installato in src/latex alla prima build (serve la rete).",
            ),
            Err(e) => Check::fail(
                "mmdc",
                format!("non installato e npm non funziona: {e}"),
                format!("Installa npm. {DOCKER_HINT}"),
            ),
        },
    }
}

/// Vero se qualche nota contiene un blocco di codice con una di queste lingue.
fn notes_use_fence(dir: &Path, languages: &[&str]) -> bool {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .any(|text| {
            text.lines().any(|line| {
                // anche dentro callout e aside: "> ```dot"
                let line = line.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
                let Some(rest) = line
                    .strip_prefix("```")
                    .or_else(|| line.strip_prefix("~~~"))
                else {
                    return false;
                };
                let lang: String = rest
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                languages.contains(&lang.to_lowercase().as_str())
            })
        })
}

/// Strumento facoltativo: si controlla (eseguendolo) solo se le note lo usano.
fn check_optional(
    name: &'static str,
    used: bool,
    program: &str,
    args: &[&str],
    what: &str,
) -> Check {
    if !used {
        return Check::ok(name, format!("non serve (nessun blocco {what} nelle note)"));
    }
    match first_line(program.as_ref(), args) {
        Ok(line) => Check::ok(name, line),
        Err(e) => Check::fail(
            name,
            format!("{e} (le note hanno blocchi {what})"),
            format!("Installa {program}. {DOCKER_HINT}"),
        ),
    }
}

fn check_diagram_tools(cfg: &Config) -> Vec<Check> {
    let notes = cfg.obsidian_dir().ok();
    let uses = |langs: &[&str]| {
        notes
            .as_ref()
            .is_some_and(|dir| notes_use_fence(dir, langs))
    };
    let dot = uses(&["dot", "graphviz"]);
    let uml = uses(&["plantuml", "puml"]);
    vec![
        check_optional("graphviz", dot || uml, "dot", &["-V"], "dot/plantuml"),
        check_optional("plantuml", uml, "plantuml", &["-version"], "plantuml"),
        check_optional(
            "rsvg-convert",
            uml,
            "rsvg-convert",
            &["--version"],
            "plantuml",
        ),
    ]
}

/// Strumento richiesto solo se il progetto lo usa. Con `args` si esegue il programma
/// (solo se serve); con `None` si controlla solo che sia nel `PATH` (per gli strumenti
/// senza un'opzione di versione, come `makeindex`).
fn check_needed(
    name: &'static str,
    used: bool,
    program: &str,
    args: Option<&[&str]>,
    absent: &str,
    present: &str,
    hint: &str,
) -> Check {
    if !used {
        return Check::ok(name, format!("non serve ({absent})"));
    }
    let found = match args {
        Some(args) => first_line(program.as_ref(), args),
        None => which::which(program)
            .map(|path| path.display().to_string())
            .map_err(|_| format!("{program} non trovato nel PATH")),
    };
    match found {
        Ok(line) => Check::ok(name, line),
        Err(e) => Check::fail(
            name,
            format!("{e} ({present})"),
            format!("{hint} {DOCKER_HINT}"),
        ),
    }
}

/// Vero se qualche nota contiene il testo indicato.
fn notes_contain(dir: &Path, needle: &str) -> bool {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .any(|text| text.contains(needle))
}

/// `biber` (bibliografia) e `makeindex` (indice analitico), solo se il progetto li usa.
fn check_latex_tools(cfg: &Config) -> Vec<Check> {
    let has_bib = cfg.project_dir.join("refs.bib").is_file();
    let has_index = cfg
        .obsidian_dir()
        .ok()
        .is_some_and(|dir| notes_contain(&dir, "\\index{"));
    vec![
        check_needed(
            "biber",
            has_bib,
            "biber",
            Some(&["--version"]),
            "nessun refs.bib",
            "il progetto ha refs.bib",
            "Installa biber (pacchetti biber e texlive-bibtex-extra).",
        ),
        check_needed(
            "makeindex",
            has_index,
            "makeindex",
            None,
            "nessun \\index{} nelle note",
            "le note hanno \\index{}",
            "Installa makeindex (incluso in TeX Live).",
        ),
    ]
}

fn check_project(cfg: &Config) -> Vec<Check> {
    let mut out = Vec::new();
    let dir = |label: &'static str, path: &Path, hint: &str, fail: bool| {
        if path.is_dir() {
            Check::ok(label, path.display().to_string())
        } else if fail {
            Check::fail(label, format!("{} non esiste", path.display()), hint)
        } else {
            Check::warn(label, format!("{} non esiste", path.display()), hint)
        }
    };
    match cfg.obsidian_dir() {
        Ok(p) if p.is_dir() => out.push(Check::ok("note", p.display().to_string())),
        Ok(p) => out.push(Check::fail(
            "note",
            format!("{} non esiste", p.display()),
            "Imposta OBSIDIAN_NOTES_DIR nel file .env.",
        )),
        Err(e) => out.push(Check::fail(
            "note",
            format!("{e:#}"),
            "Copia .env_example in .env e imposta OBSIDIAN_NOTES_DIR.",
        )),
    }
    out.push(dir(
        "font",
        &cfg.fonts_dir,
        "Servono i font del progetto (src/fonts).",
        true,
    ));
    out.push(dir(
        "risorse LaTeX",
        &cfg.assets_dir,
        "Manca src/latex (classe e template).",
        true,
    ));
    if cfg.cover_dir.join("uni_logo.pdf").is_file() {
        out.push(Check::ok("logo", "media/cover/uni_logo.pdf"));
    } else {
        out.push(Check::warn(
            "logo",
            "uni_logo.pdf assente: la copertina esce senza logo",
            "Copia il tuo logo in media/cover/uni_logo.pdf.",
        ));
    }
    out
}

/// Esegue tutti i controlli.
pub fn run_checks(cfg: &Config) -> Vec<Check> {
    let node = check_node();
    let node_ok = node.status != Status::Fail;
    let mut checks = vec![check_pandoc(), check_lualatex(), node];
    checks.push(check_mermaid(cfg, node_ok));
    checks.extend(check_diagram_tools(cfg));
    checks.extend(check_latex_tools(cfg));
    checks.extend(check_project(cfg));
    checks
}

/// Stampa il resoconto; restituisce `true` se nessun controllo è fallito.
pub fn report(checks: &[Check]) -> bool {
    for c in checks {
        let mark = match c.status {
            Status::Ok => "ok  ",
            Status::Warn => "avv ",
            Status::Fail => "ERR ",
        };
        println!("[{mark}] {:<14} {}", c.name, c.detail);
        if let (Some(hint), false) = (&c.hint, c.status == Status::Ok) {
            println!("       -> {hint}");
        }
    }
    let failed = checks.iter().filter(|c| c.status == Status::Fail).count();
    if failed == 0 {
        println!("\nTutto a posto.");
    } else {
        let tools = [
            "pandoc",
            "lualatex",
            "node",
            "mmdc",
            "graphviz",
            "plantuml",
            "rsvg-convert",
            "biber",
            "makeindex",
        ];
        let tool_failed = checks
            .iter()
            .any(|c| c.status == Status::Fail && tools.contains(&c.name));
        println!("\n{failed} controlli falliti.");
        if tool_failed {
            println!("{DOCKER_HINT}");
        }
    }
    failed == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("pandoc 3.8.2.1"), Some((3, 8)));
        assert_eq!(parse_version("v22.13.0"), Some((22, 13)));
        assert_eq!(parse_version("11.4.2"), Some((11, 4)));
        assert_eq!(parse_version("nessuna versione"), None);
        assert!(parse_version("pandoc 3.1.3").unwrap() < PANDOC_MIN);
        assert!(parse_version("v24.22.3").unwrap() >= NODE_MIN);
    }

    #[test]
    fn detects_diagram_blocks_in_notes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "testo\n\n```python\nx\n```\n").unwrap();
        assert!(!notes_use_fence(dir.path(), &["dot", "graphviz"]));
        std::fs::write(dir.path().join("b.md"), "> ```Dot title\n> a -> b\n").unwrap();
        // anche dentro un callout, dove il blocco è preceduto da "> "
        assert!(notes_use_fence(dir.path(), &["dot"]));
        std::fs::remove_file(dir.path().join("b.md")).unwrap();
        assert!(!notes_use_fence(dir.path(), &["dot"]));
        std::fs::write(dir.path().join("c.md"), "  ```dot\ndigraph{}\n```\n").unwrap();
        assert!(notes_use_fence(dir.path(), &["dot", "graphviz"]));
        assert!(!notes_use_fence(dir.path(), &["plantuml"]));
    }

    #[test]
    fn unused_tool_is_not_run_and_missing_used_tool_fails() {
        let unused = check_needed(
            "x",
            false,
            "o2l-inesistente",
            Some(&[]),
            "nessuno",
            "c'è",
            "Installa x.",
        );
        assert_eq!(unused.status, Status::Ok);
        assert!(unused.detail.contains("non serve"));
        let used = check_needed(
            "x",
            true,
            "o2l-inesistente",
            Some(&[]),
            "nessuno",
            "c'è",
            "Installa x.",
        );
        assert_eq!(used.status, Status::Fail);
        assert!(used.hint.unwrap().contains("Installa x."));
        // senza argomenti si cerca nel PATH: `sh` c'è, uno strumento inventato no
        assert_eq!(
            check_needed("x", true, "sh", None, "n", "p", "h").status,
            Status::Ok
        );
        let missing = check_needed("x", true, "o2l-inesistente", None, "n", "p", "h");
        assert_eq!(missing.status, Status::Fail);
        assert!(missing.detail.contains("non trovato"));
    }

    #[test]
    fn finds_index_marks_in_notes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "testo").unwrap();
        assert!(!notes_contain(dir.path(), "\\index{"));
        std::fs::write(dir.path().join("b.md"), "voce\\index{x}").unwrap();
        assert!(notes_contain(dir.path(), "\\index{"));
    }

    #[test]
    fn missing_tool_reports_error_with_docker_hint() {
        let err = first_line("o2l-strumento-inesistente".as_ref(), &["--version"]).unwrap_err();
        assert!(!err.is_empty());
        let c = Check::fail("x", err, DOCKER_HINT);
        assert_eq!(c.status, Status::Fail);
        assert!(c.hint.unwrap().contains("Docker"));
    }
}
