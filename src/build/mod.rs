//! Compilazione del documento (porting di `build.sh`, ora incrementale).
//!
//! 1. collegamenti simbolici alle note Obsidian in `MD_SOURCE_DIR`
//! 2. conversione delle sole note cambiate in capitoli `.tex`
//! 3. dipendenze Node (`mermaid-cli`) se mancano
//! 4. LuaLaTeX per ogni formato, nella sua cartella di lavoro, con tante
//!    passate quante servono perché indice e riferimenti si stabilizzino;
//!    se nessun input è cambiato il formato viene saltato

use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::{anyhow, bail, Context, Result};
use md5::{Digest, Md5};
use tracing::{debug, info, warn};

use crate::{
    cache::{hex, latex_fingerprint, sha256_hex, Manifest},
    config::Config,
    convert::{ConvertOptions, Converter, NotesFailed},
    proc,
};

/// Formati noti, nell'ordine di presentazione.
pub const KNOWN_FORMATS: [&str; 4] = ["A4", "Print2Up", "B5J", "Screen"];

/// Formati generati senza argomenti (come nel progetto originale; gli altri su richiesta).
pub const DEFAULT_FORMATS: [&str; 2] = ["A4", "Screen"];

/// Passate LaTeX massime per formato.
const MAX_PASSES: usize = 4;

/// Estensioni dei file ausiliari che devono stabilizzarsi.
const AUX_EXTENSIONS: [&str; 5] = ["aux", "toc", "lof", "lot", "out"];

/// Opzioni di `o2l build`.
#[derive(Debug, Clone)]
pub struct BuildOptions {
    /// Formati richiesti; vuoto = [`DEFAULT_FORMATS`].
    pub formats: Vec<String>,
    pub convert: ConvertOptions,
    /// Timeout di ogni processo esterno.
    pub timeout: Duration,
    /// Ricrea anche i PDF dei formati invariati.
    pub force: bool,
}

impl Default for BuildOptions {
    fn default() -> Self {
        BuildOptions {
            formats: Vec::new(),
            convert: ConvertOptions::default(),
            timeout: Duration::from_secs(600),
            force: false,
        }
    }
}

/// Opzioni di `geometry` per un formato (arrivano alla classe come `\ubpaper`).
pub fn paper_spec(format: &str) -> Option<&'static str> {
    Some(match format {
        // Stampa
        "A4" => "a4paper",
        "Print2Up" => "a5paper",
        // Tablet & lettura digitale standard
        "B5J" => "paperwidth=182mm,paperheight=257mm",
        // Dispositivi desktop
        "Screen" => "paperwidth=528mm, paperheight=297mm",
        _ => return None,
    })
}

/// Valida e normalizza i formati richiesti (senza duplicati, ordine conservato).
pub fn resolve_formats(requested: &[String]) -> Result<Vec<String>> {
    let list: Vec<String> = if requested.is_empty() {
        DEFAULT_FORMATS.iter().map(|s| s.to_string()).collect()
    } else {
        requested.to_vec()
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for fmt in list {
        if paper_spec(&fmt).is_none() {
            bail!(
                "formato \"{fmt}\" sconosciuto ({}).",
                KNOWN_FORMATS.join(", ")
            );
        }
        if seen.insert(fmt.clone()) {
            out.push(fmt);
        }
    }
    Ok(out)
}

/// Esito di una build.
#[derive(Debug, Default)]
pub struct BuildReport {
    pub built: Vec<String>,
    pub skipped: Vec<String>,
}

/// Esegue l'intera build.
///
/// Se alcune note non si convertono e `keep_going` è attivo, la build prosegue
/// con i capitoli segnaposto e alla fine restituisce [`NotesFailed`] (exit code 3);
/// senza `keep_going` si ferma subito dopo la conversione.
pub fn run(cfg: &Config, opts: &BuildOptions) -> Result<BuildReport> {
    let formats = resolve_formats(&opts.formats)?;

    link_notes(cfg)?;

    for tool in ["pandoc", "lualatex"] {
        which::which(tool).map_err(|_| anyhow!("{tool} non trovato nel PATH."))?;
    }

    let manifest_path = Manifest::path(cfg);
    let mut manifest = Manifest::load(&manifest_path);

    let converter = Converter::new(&cfg.build_dir, opts.timeout)?;
    let mut convert_opts = opts.convert.clone();
    convert_opts.force |= opts.force;
    let converted =
        converter.convert_dir(&cfg.md_dir, &cfg.chapters_dir, &mut manifest, &convert_opts);
    // il manifest va salvato anche se qualche nota è fallita: le altre restano in cache
    manifest
        .save(&manifest_path)
        .with_context(|| format!("impossibile salvare {}", manifest_path.display()))?;
    let report = converted?;

    if !report.failed.is_empty() && !opts.convert.keep_going {
        return Err(NotesFailed(report.failed).into());
    }

    let path_env = prepare_mermaid(cfg, opts.timeout)?;

    let mut result = BuildReport::default();
    for fmt in &formats {
        let fingerprint = latex_fingerprint(
            cfg,
            fmt,
            paper_spec(fmt).expect("validato"),
            &mut manifest.files,
        );
        let pdf = cfg.pdf_dir.join(format!("main-{fmt}.pdf"));
        let up_to_date = !opts.force
            && !opts.convert.force
            && pdf.is_file()
            && manifest.builds.get(fmt).is_some_and(|f| *f == fingerprint);
        if up_to_date {
            info!("Formato {fmt}: invariato, PDF già aggiornato");
            result.skipped.push(fmt.clone());
            continue;
        }

        // un formato fallito non deve lasciare un'impronta "buona"
        manifest.builds.remove(fmt);
        manifest.save(&manifest_path)?;
        compile_format(cfg, fmt, &path_env, opts.timeout)?;
        // l'impronta va calcolata dopo: LaTeX può aver scritto in cartelle osservate (mermaid)
        manifest.builds.insert(
            fmt.clone(),
            latex_fingerprint(
                cfg,
                fmt,
                paper_spec(fmt).expect("validato"),
                &mut manifest.files,
            ),
        );
        manifest.save(&manifest_path)?;
        result.built.push(fmt.clone());
    }

    // main.pdf = primo formato richiesto
    let first = cfg.pdf_dir.join(format!("main-{}.pdf", formats[0]));
    fs::copy(&first, cfg.project_dir.join("main.pdf"))
        .with_context(|| format!("impossibile copiare {}", first.display()))?;

    let list: Vec<String> = formats.iter().map(|f| format!("main-{f}.pdf")).collect();
    info!(
        "Compilazione completata -> {}/: {}",
        cfg.pdf_dir.display(),
        list.join(" ")
    );

    if !report.failed.is_empty() {
        return Err(NotesFailed(report.failed).into());
    }
    Ok(result)
}

// ============================================================
//  Collegamenti alle note
// ============================================================

#[cfg(unix)]
fn symlink(original: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(original, link)
}

#[cfg(windows)]
fn symlink(original: &Path, link: &Path) -> io::Result<()> {
    // senza privilegi per i symlink si ripiega su una copia
    std::os::windows::fs::symlink_file(original, link)
        .or_else(|_| fs::copy(original, link).map(|_| ()))
}

/// Crea in `md_dir` un collegamento per ogni `*.md` della cartella Obsidian
/// e rimuove quelli rotti (note eliminate o spostate).
pub fn link_notes(cfg: &Config) -> Result<()> {
    let dest = &cfg.md_dir;
    fs::create_dir_all(dest)?;

    for entry in fs::read_dir(dest)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() && !entry.path().exists() {
            debug!("collegamento rotto rimosso: {}", entry.path().display());
            fs::remove_file(entry.path())?;
        }
    }

    let notes_dir = cfg.obsidian_dir()?;
    if !notes_dir.is_dir() {
        bail!(
            "cartella delle note Obsidian non trovata: {}",
            notes_dir.display()
        );
    }

    let mut notes: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(&notes_dir)? {
        let path = entry?.path();
        let hidden = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_none_or(|n| n.starts_with('.'));
        if !hidden && path.extension().is_some_and(|e| e == "md") && path.exists() {
            notes.push(path);
        }
    }
    notes.sort();

    let present: BTreeSet<&std::ffi::OsStr> = notes.iter().filter_map(|n| n.file_name()).collect();
    // collegamenti validi ma verso note che non esistono più nel vault: via anche quelli
    for entry in fs::read_dir(dest)? {
        let path = entry?.path();
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
            && path.extension().is_some_and(|e| e == "md")
            && path.file_name().is_some_and(|n| !present.contains(n))
        {
            debug!("collegamento obsoleto rimosso: {}", path.display());
            fs::remove_file(&path)?;
        }
    }

    for note in notes {
        let link = dest.join(note.file_name().expect("file con nome"));
        if link.symlink_metadata().is_ok() {
            fs::remove_file(&link)?; // come `ln -sfn`
        }
        symlink(&note, &link)
            .with_context(|| format!("impossibile collegare {}", note.display()))?;
    }

    info!("Collegamenti creati con successo in {}/", dest.display());
    Ok(())
}

// ============================================================
//  Mermaid
// ============================================================

/// Installa mermaid-cli se manca e restituisce il `PATH` per i processi LaTeX.
fn prepare_mermaid(cfg: &Config, timeout: Duration) -> Result<OsString> {
    let node_modules = cfg.build_dir.join("node_modules");
    if !node_modules.is_dir() {
        which::which("npm")
            .map_err(|_| anyhow!("npm non trovato. Installa Node.js/npm prima di usare build/."))?;
        info!("Installo mermaid-cli (npm install)…");
        let mut cmd = Command::new("npm");
        cmd.arg("install")
            .arg("--prefix")
            .arg(&cfg.build_dir)
            .args(["--no-audit", "--no-fund"]);
        let out = proc::run(cmd, None, Some(timeout.max(Duration::from_secs(900))))?;
        if !out.status.success() {
            bail!(
                "npm install è terminato con {}:\n{}",
                out.status,
                proc::tail_lines(&out.stderr_text(), 15)
            );
        }
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    let bin = node_modules.join(".bin");
    if bin.join("mmdc").is_file() {
        dirs.push(bin);
    }
    dirs.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let path_env = env::join_paths(dirs).context("PATH non valido")?;

    which::which_in("mmdc", Some(&path_env), &cfg.project_dir).map_err(|_| {
        anyhow!("mmdc non trovato nella cartella build/. Esegui npm install --prefix build.")
    })?;
    Ok(path_env)
}

/// MD5 esadecimale del contenuto (nome dei PDF dei diagrammi).
fn md5_hex(data: &[u8]) -> String {
    hex(&Md5::digest(data))
}

/// Cartella dei diagrammi di un formato: `<MERMAID_DIR>/<formato>`.
pub fn mermaid_format_dir(cfg: &Config, fmt: &str) -> PathBuf {
    cfg.mermaid_dir.join(fmt)
}

/// Dopo la build: elimina i PDF dei diagrammi che non corrispondono più a
/// nessun sorgente `.mmd` (diagrammi modificati o rimossi).
///
/// `mermaid.sty` nomina i PDF con l'MD5 **in maiuscolo** (`\pdf@filemdfivesum`),
/// mentre qui lo calcoliamo in minuscolo: i nomi si confrontano senza
/// distinguere maiuscole e minuscole, altrimenti si eliminerebbero tutti i PDF.
fn prune_mermaid(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut keep = BTreeSet::new();
    let mut pdfs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        match path.extension().and_then(|e| e.to_str()) {
            Some("mmd") => {
                if let Ok(data) = fs::read(&path) {
                    keep.insert(format!("mermaid-{}.pdf", md5_hex(&data)).to_lowercase());
                }
            }
            Some("pdf") => pdfs.push(path),
            _ => {}
        }
    }
    for pdf in pdfs {
        let name = pdf.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !keep.contains(&name.to_lowercase()) {
            debug!("diagramma non più usato: {name}");
            let _ = fs::remove_file(&pdf);
        }
    }
}

// ============================================================
//  Compilazione
// ============================================================

fn latex_input(cfg: &Config, paper: &str, mermaid_dir: &Path) -> String {
    // Le cartelle arrivano alla classe come macro (\ubfontdir, \ubimgdir, ...):
    // il LaTeX usa i path del .env senza doverli scrivere nel .cls.
    // Le estensioni del porting (o2l_layout.tex) si caricano all'inizio del
    // documento, così la classe resta identica a quella originale.
    format!(
        "\\AtBeginDocument{{\\IfFileExists{{o2l_layout.tex}}{{\\input{{o2l_layout.tex}}}}{{}}}}\
         \\def\\ubpaper{{{paper}}}\\def\\ubfontdir{{{fonts}/}}\\def\\ubimgdir{{{images}/}}\
         \\def\\ubsrcdir{{{sources}/}}\\def\\ubmermaiddir{{{mermaid}}}\\input{{{main}}}",
        fonts = cfg.fonts_dir.display(),
        images = cfg.images_dir.display(),
        sources = cfg.sources_dir.display(),
        mermaid = mermaid_dir.display(),
        main = cfg.main_tex,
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
    // TEXINPUTS con la cartella build/ davanti e i percorsi di sistema in coda
    let texinputs = env::join_paths([cfg.build_dir.as_path(), Path::new("")])?;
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

fn compile_format(cfg: &Config, fmt: &str, path_env: &OsString, timeout: Duration) -> Result<()> {
    let paper = paper_spec(fmt).expect("formato già validato");
    let workdir = cfg.cache_dir.join("build").join(fmt);
    let mermaid_dir = mermaid_format_dir(cfg, fmt);
    let tex_input = latex_input(cfg, paper, &mermaid_dir);

    info!("\n=== Formato {fmt} ({paper}) ===");

    // cartella di lavoro pulita: nessun aux di un'esecuzione interrotta può essere letto
    let _ = fs::remove_dir_all(&workdir);
    fs::create_dir_all(&workdir)?;
    fs::create_dir_all(&mermaid_dir)?;
    // il pacchetto non rigenera un PDF già presente con lo stesso nome, ma i nomi
    // dipendono dal contenuto: si ripuliscono solo i sorgenti temporanei
    remove_ext(&mermaid_dir, "mmd");

    let mut previous = String::new();
    for pass in 1..=MAX_PASSES {
        debug!("passata {pass}");
        lualatex(cfg, &workdir, &tex_input, path_env, timeout, fmt)?;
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
        cfg.pdf_dir.join(format!("main-{fmt}.pdf")),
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
    fn known_formats() {
        assert_eq!(paper_spec("A4"), Some("a4paper"));
        assert_eq!(paper_spec("Print2Up"), Some("a5paper"));
        assert_eq!(
            paper_spec("B5J"),
            Some("paperwidth=182mm,paperheight=257mm")
        );
        assert_eq!(
            paper_spec("Screen"),
            Some("paperwidth=528mm, paperheight=297mm")
        );
        assert_eq!(paper_spec("Letter"), None);
    }

    #[test]
    fn default_and_known_formats_are_valid() {
        assert!(DEFAULT_FORMATS.iter().all(|f| paper_spec(f).is_some()));
        assert!(KNOWN_FORMATS.iter().all(|f| paper_spec(f).is_some()));
    }

    #[test]
    fn resolve_formats_defaults_dedups_and_rejects() {
        assert_eq!(resolve_formats(&[]).unwrap(), ["A4", "Screen"]);
        let req = ["Screen", "A4", "Screen"].map(String::from);
        assert_eq!(resolve_formats(&req).unwrap(), ["Screen", "A4"]);
        let err = resolve_formats(&["Letter".to_string()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("formato \"Letter\" sconosciuto"), "{err}");
    }

    #[test]
    fn md5_matches_known_vector() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn prune_keeps_only_pdfs_of_current_sources() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::write(d.join("mermaid-0.mmd"), "graph TD; A-->B").unwrap();
        let keep = format!("mermaid-{}.pdf", md5_hex(b"graph TD; A-->B"));
        fs::write(d.join(&keep), "pdf").unwrap();
        fs::write(d.join("mermaid-deadbeef.pdf"), "vecchio").unwrap();
        prune_mermaid(d);
        assert!(d.join(&keep).exists());
        assert!(!d.join("mermaid-deadbeef.pdf").exists());
    }

    #[test]
    fn prune_keeps_uppercase_md5_names_written_by_the_latex_package() {
        // pdftexcmds (usato da mermaid.sty) scrive l'MD5 in maiuscolo
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::write(d.join("mermaid-0.mmd"), "graph TD; A-->B").unwrap();
        let upper = format!("mermaid-{}.pdf", md5_hex(b"graph TD; A-->B").to_uppercase());
        assert_ne!(
            upper,
            upper.to_lowercase(),
            "il caso di prova deve avere maiuscole"
        );
        fs::write(d.join(&upper), "pdf").unwrap();
        fs::write(d.join("mermaid-DEADBEEF.pdf"), "vecchio").unwrap();
        prune_mermaid(d);
        assert!(d.join(&upper).exists(), "il PDF in uso va conservato");
        assert!(!d.join("mermaid-DEADBEEF.pdf").exists());
    }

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
        let s = latex_input(&cfg, "a4paper", Path::new("m/A4"));
        assert!(s.starts_with("\\AtBeginDocument{\\IfFileExists{o2l_layout.tex}"));
        assert!(s.contains("\\def\\ubpaper{a4paper}"));
        assert!(s.contains("\\def\\ubmermaiddir{m/A4}"));
        assert!(s.ends_with("\\input{main.tex}"));
    }
}
