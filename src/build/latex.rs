//! Compilazione LaTeX: input del documento, passate di LuaLaTeX, log d'errore.

use std::{env, ffi::OsString, fs, path::Path, process::Command, sync::LazyLock, time::Duration};

use anyhow::{bail, Context, Result};
use regex::Regex;
use tracing::{debug, info, warn};

use super::{mermaid::prune_mermaid, mermaid_format_dir, paper_spec};
use crate::{cache::sha256_hex, config::Config, proc};

/// Passate LaTeX massime per formato.
const MAX_PASSES: usize = 4;

/// Estensioni dei file ausiliari che devono stabilizzarsi.
const AUX_EXTENSIONS: [&str; 8] = ["aux", "toc", "lof", "lot", "out", "bbl", "idx", "ind"];

// ============================================================
//  Compilazione
// ============================================================

fn latex_input(
    cfg: &Config,
    paper: &str,
    mermaid_dir: &Path,
    main: &str,
    draft: bool,
    workdir: &Path,
) -> String {
    // Le cartelle arrivano alla classe come macro (\ubfontdir, \ubimgdir, ...):
    // il LaTeX usa i path del .env senza doverli scrivere nel .cls.
    // Le estensioni del porting (o2l_layout.tex) si caricano all'inizio del
    // documento, così la classe resta identica a quella originale.
    let draft_flag = if draft { "\\def\\ubdraft{1}" } else { "" };
    // cartella degli ausiliari (dove stanno .lof/.lot e o2l_lists.tex)
    let auxdir = format!("{}/", workdir.display());
    format!(
        "\\AtBeginDocument{{\\IfFileExists{{o2l_layout.tex}}{{\\input{{o2l_layout.tex}}}}{{}}}}\
         {draft_flag}\\def\\ubauxdir{{{auxdir}}}\\def\\ubpaper{{{paper}}}\\def\\ubfontdir{{{fonts}/}}\\def\\ubimgdir{{{images}/}}\
         \\def\\ubsrcdir{{{sources}/}}\\def\\ubmermaiddir{{{mermaid}}}\\def\\ubmmdc{{{mmdc}}}\\input{{{main}}}",
        fonts = cfg.fonts_dir.display(),
        images = cfg.images_dir.display(),
        sources = cfg.cover_dir.display(),
        mermaid = mermaid_dir.display(),
        mmdc = super::mermaid::resolve_mmdc(cfg)
            .unwrap_or_else(|| cfg.assets_dir.join("node_modules/.bin/mmdc"))
            .display(),
        main = main,
        draft_flag = draft_flag,
        auxdir = auxdir,
    )
}

/// Ultimo file aperto e non ancora chiuso nel log di TeX fino al punto dell'errore.
///
/// TeX scrive `(percorso/file.tex` all'apertura e `)` alla chiusura; ogni
/// parentesi aperta, anche nel testo dei messaggi, entra nello stack così
/// quelle chiuse restano in pari. Euristica: i nomi spezzati a fine riga
/// (79 colonne) possono sfuggire.
fn error_source(log_before_error: &str) -> Option<String> {
    use regex::Regex;
    use std::sync::LazyLock;
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^\s()]*)|\)").unwrap());
    const EXTENSIONS: [&str; 6] = [".tex", ".sty", ".cls", ".def", ".cfg", ".fd"];

    let mut stack: Vec<Option<&str>> = Vec::new();
    for cap in TOKEN.captures_iter(log_before_error) {
        match cap.get(1) {
            Some(name) => {
                let name = name.as_str();
                stack.push(EXTENSIONS.iter().any(|e| name.ends_with(e)).then_some(name));
            }
            None => {
                stack.pop();
            }
        }
    }
    stack
        .iter()
        .rev()
        .flatten()
        .next()
        .map(|f| f.trim_start_matches("./").to_string())
}

/// Impronta dei file ausiliari: quando non cambia più, i riferimenti sono stabili.
fn aux_digest(workdir: &Path) -> String {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for ext in AUX_EXTENSIONS {
        parts.push(fs::read(workdir.join(format!("main.{ext}"))).unwrap_or_default());
    }
    let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
    sha256_hex(&refs)
}

fn lualatex(
    cfg: &Config,
    workdir: &Path,
    tex_input: &str,
    path_env: &OsString,
    timeout: Duration,
    fmt: &str,
) -> Result<()> {
    // TEXINPUTS con la cartella delle risorse LaTeX (src/latex) davanti e i percorsi di sistema in coda
    let texinputs = env::join_paths([cfg.assets_dir.as_path(), Path::new("")])?;
    let mut cmd = Command::new("lualatex");
    cmd.current_dir(&cfg.project_dir)
        .env("TEXINPUTS", texinputs)
        // i path da .env possono essere assoluti (es. MERMAID_DIR): con la modalità
        // paranoica di TeX la scrittura del sorgente mermaid fallisce
        .env("openout_any", "a")
        .env("PATH", path_env)
        .arg("--shell-escape")
        .arg("-jobname=main")
        .arg(format!("-output-directory={}", workdir.display()))
        .args(["-interaction=nonstopmode", "-halt-on-error"])
        .arg(tex_input);
    let out = proc::run(cmd, None, Some(timeout))?;
    if !out.status.success() {
        let log = fs::read_to_string(workdir.join("main.log")).unwrap_or_default();
        // dal log: le righe d'errore di TeX ("! ...") con un po' di contesto
        let mut detail = String::new();
        let lines: Vec<&str> = log.lines().collect();
        if let Some(i) = lines.iter().position(|l| l.starts_with('!')) {
            let end = lines[i..]
                .iter()
                .position(|l| l.starts_with("Here is how much"))
                .map_or(lines.len().min(i + 8), |n| i + n);
            detail = lines[i..end.min(i + 8)].join("\n").trim_end().to_string();
            // il log non dice in quale file è l'errore: lo si ricava dalle parentesi dei file aperti
            let before: usize = lines[..i].iter().map(|l| l.len() + 1).sum();
            if let Some(file) = error_source(&log[..before.min(log.len())]) {
                detail = format!("(file: {file})\n{detail}");
            }
        }
        if detail.is_empty() {
            detail = proc::tail_lines(&String::from_utf8_lossy(&out.stdout), 12);
        }
        bail!(
            "lualatex (formato {fmt}) è terminato con {}:\n{detail}\n(log completo: {})",
            out.status,
            workdir.join("main.log").display()
        );
    }
    Ok(())
}

/// Esegue `makeindex` quando LaTeX ha scritto `main.idx` (cioè il documento usa
/// `\index{...}`): produce `main.ind`, letto dal `main.tex` al posto del `\printindex`.
/// Senza `makeindex` si avvisa e si prosegue.
fn run_makeindex(workdir: &Path, path_env: &OsString, timeout: Duration) {
    if !workdir.join("main.idx").is_file() {
        return;
    }
    let Ok(bin) = which::which("makeindex") else {
        warn!(
            "il documento usa \\index ma `makeindex` non è installato: l'indice non sarà stampato"
        );
        return;
    };
    let mut cmd = Command::new(bin);
    cmd.current_dir(workdir)
        .env("PATH", path_env)
        .args(["-o", "main.ind", "main.idx"]);
    match proc::run(cmd, None, Some(timeout)) {
        Ok(out) if out.status.success() => debug!("makeindex eseguito"),
        Ok(out) => warn!(
            "makeindex è terminato con {}:\n{}",
            out.status,
            proc::tail_lines(&out.stderr_text(), 10)
        ),
        Err(e) => warn!("makeindex non eseguito: {e}"),
    }
}

/// Esegue biber quando esiste `refs.bib` e LaTeX ha prodotto `main.bcf`.
/// Se biber manca o fallisce si avvisa e si prosegue: il PDF viene prodotto
/// comunque, con le citazioni non risolte.
fn run_biber(cfg: &Config, workdir: &Path, path_env: &OsString, timeout: Duration) {
    if !cfg.project_dir.join("refs.bib").is_file() || !workdir.join("main.bcf").is_file() {
        return;
    }
    let Ok(bin) = which::which("biber") else {
        warn!("refs.bib presente ma `biber` non è installato: la bibliografia non sarà risolta");
        return;
    };
    let mut cmd = Command::new(bin);
    cmd.current_dir(&cfg.project_dir)
        .env("PATH", path_env)
        .arg("--input-directory")
        .arg(workdir)
        .arg("--output-directory")
        .arg(workdir)
        .arg("main");
    match proc::run(cmd, None, Some(timeout)) {
        Ok(out) if out.status.success() => debug!("biber eseguito"),
        Ok(out) => warn!(
            "biber è terminato con {}:\n{}",
            out.status,
            proc::tail_lines(&out.stderr_text(), 10)
        ),
        Err(e) => warn!("biber non eseguito: {e}"),
    }
}

/// I file `.tex` dei capitoli che il documento `main` include con `\input{...}`,
/// risolti dalla radice del progetto come fa TeX.
fn included_chapters(cfg: &Config, main: &str) -> Vec<std::path::PathBuf> {
    static INPUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\input\{([^}]+)\}").unwrap());
    let main_path = {
        let p = Path::new(main);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            cfg.project_dir.join(p)
        }
    };
    let Ok(text) = fs::read_to_string(&main_path) else {
        return Vec::new();
    };
    INPUT
        .captures_iter(&text)
        .map(|c| {
            let name = &c[1];
            let file = if name.ends_with(".tex") {
                name.to_string()
            } else {
                format!("{name}.tex")
            };
            cfg.project_dir.join(file)
        })
        // solo i capitoli veri (dentro chapters/), non altri \input del documento
        .filter(|path| path.starts_with(&cfg.chapters_dir))
        .collect()
}

/// Quante figure e tabelle con didascalia ci sono nei capitoli elencati.
/// LaTeX scrive il file degli elenchi solo se `\listoffigures` è già nel documento,
/// quindi il conteggio si fa prima, sui sorgenti `.tex`.
fn count_captions(chapters: &[std::path::PathBuf]) -> (usize, usize) {
    static FIG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)\\begin\{figure\}.*?\\end\{figure\}").unwrap());
    static TAB: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)\\begin\{xltabular\}.*?\\end\{xltabular\}").unwrap());
    let (mut figs, mut tabs) = (0, 0);
    for path in chapters {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        figs += FIG
            .find_iter(&text)
            .filter(|m| m.as_str().contains("\\caption{"))
            .count();
        tabs += TAB
            .find_iter(&text)
            .filter(|m| m.as_str().contains("\\caption{"))
            .count();
    }
    (figs, tabs)
}

/// Scrive `o2l_lists.tex`, letto dal documento dopo il sommario: contiene
/// `\listoffigures` e `\listoftables` solo se ci sono didascalie nei capitoli inclusi.
fn write_lists(workdir: &Path, chapters: &[std::path::PathBuf]) -> Result<()> {
    let (figs, tabs) = count_captions(chapters);
    let mut body = String::new();
    if figs > 0 {
        body.push_str("\\listoffigures\n");
    }
    if tabs > 0 {
        body.push_str("\\listoftables\n");
    }
    fs::write(workdir.join("o2l_lists.tex"), body).context("impossibile scrivere o2l_lists.tex")
}

pub(super) fn compile_format(
    cfg: &Config,
    fmt: &str,
    path_env: &OsString,
    timeout: Duration,
    main: &str,
    draft: bool,
) -> Result<()> {
    let paper = paper_spec(fmt).expect("formato già validato");
    let workdir = cfg.cache_dir.join("build").join(fmt);
    let mermaid_dir = mermaid_format_dir(cfg, fmt);
    let tex_input = latex_input(cfg, paper, &mermaid_dir, main, draft, &workdir);

    info!("\n=== Formato {fmt} ({paper}) ===");

    // cartella di lavoro pulita: nessun aux di un'esecuzione interrotta può essere letto
    let _ = fs::remove_dir_all(&workdir);
    fs::create_dir_all(&workdir)?;
    fs::create_dir_all(&mermaid_dir)?;
    super::metadata::write_metadata(&cfg.project_dir, &workdir)?;
    super::acronyms::write_acronyms(&cfg.project_dir, &workdir)?;
    // il pacchetto non rigenera un PDF già presente con lo stesso nome, ma i nomi
    // dipendono dal contenuto: si ripuliscono solo i sorgenti temporanei
    remove_ext(&mermaid_dir, "mmd");

    write_lists(&workdir, &included_chapters(cfg, main))?;

    let mut previous = String::new();
    for pass in 1..=MAX_PASSES {
        debug!("passata {pass}");
        lualatex(cfg, &workdir, &tex_input, path_env, timeout, fmt)?;
        if pass == 1 {
            run_biber(cfg, &workdir, path_env, timeout);
            run_makeindex(&workdir, path_env, timeout);
        }
        let digest = aux_digest(&workdir);
        if digest == previous {
            debug!("riferimenti stabili dopo {pass} passate");
            break;
        }
        if pass == MAX_PASSES {
            warn!(
                "formato {fmt}: i riferimenti non si sono stabilizzati dopo {MAX_PASSES} passate"
            );
        }
        previous = digest;
    }

    prune_mermaid(&mermaid_dir);

    fs::create_dir_all(&cfg.pdf_dir)?;
    fs::copy(
        workdir.join("main.pdf"),
        cfg.pdf_dir
            .join(format!("{}.pdf", super::options::output_name(fmt, draft))),
    )
    .context("lualatex non ha prodotto main.pdf")?;
    Ok(())
}

fn remove_ext(dir: &Path, ext: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e == ext) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_source_finds_the_open_chapter() {
        let log = "(./main.tex\nLaTeX Font Info: ok (x)\n(./chapters/Rotta.tex\n";
        assert_eq!(error_source(log).as_deref(), Some("chapters/Rotta.tex"));

        // file già chiuso: l'errore è nel file che lo contiene
        let closed = "(./main.tex (./chapters/Alfa.tex) Overfull \\hbox (3pt too wide)\n";
        assert_eq!(error_source(closed).as_deref(), Some("main.tex"));

        // pacchetti annidati
        let nested = "(./main.tex (/usr/share/x/pkg.sty (/usr/share/x/inner.def\n";
        assert_eq!(
            error_source(nested).as_deref(),
            Some("/usr/share/x/inner.def")
        );

        assert_eq!(error_source("niente file"), None);
    }

    #[test]
    fn latex_input_loads_layout_extensions() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::load(dir.path(), false).unwrap();
        let wd = Path::new("cache/build/A4");
        let s = latex_input(&cfg, "a4paper", Path::new("m/A4"), "main.tex", false, wd);
        assert!(s.contains("\\def\\ubauxdir{cache/build/A4/}"));
        assert!(!s.contains("ubdraft"));
        let d = latex_input(&cfg, "a4paper", Path::new("m/A4"), "main.tex", true, wd);
        assert!(d.contains("\\def\\ubdraft{1}"));
        assert!(s.starts_with("\\AtBeginDocument{\\IfFileExists{o2l_layout.tex}"));
        assert!(s.contains("\\def\\ubpaper{a4paper}"));
        assert!(s.contains("\\def\\ubmermaiddir{m/A4}"));
        assert!(s.ends_with("\\input{main.tex}"));
    }
}
