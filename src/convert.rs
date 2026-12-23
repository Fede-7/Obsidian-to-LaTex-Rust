//! Markdown (Obsidian) -> frammenti `.tex` (porting di `md-to-tex.sh`).
//!
//! Pipeline per ogni nota:
//!
//! 1. pre-elaborazione ([`fix_callout_tables`])
//! 2. `pandoc` Markdown -> AST JSON
//! 3. filtro in-process ([`crate::filter::apply`])
//! 4. `pandoc` AST JSON -> LaTeX con il template dei frammenti
//! 5. post-processing ([`postprocess`]) al posto dei vecchi `sed`/`perl`
//!
//! [`Converter::convert_dir`] aggiunge la parte incrementale: le note vengono
//! convertite in parallelo e SOLO se cambiate (impronta SHA-256 nel manifest);
//! i capitoli delle note eliminate vengono rimossi.

use std::{
    collections::BTreeSet,
    fmt, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
    time::Duration,
};

use anyhow::{anyhow, bail, Context, Result};
use rayon::prelude::*;
use regex::Regex;
use serde_json::Value;
use tracing::{debug, info, warn};

use crate::{
    build::acronyms::{parse_acronyms, ACRONYMS_FILE},
    cache::{sha256_hex, ChapterEntry, Manifest, CONVERSION_REVISION},
    filter, proc,
    text::escape_latex,
};

/// Template dei frammenti: usato solo se `src/latex/md-to-tex.template` non esiste.
const EMBEDDED_TEMPLATE: &str = include_str!("latex/md-to-tex.template");

pub(crate) const MARKDOWN_FORMAT: &str =
    "markdown+wikilinks_title_after_pipe-implicit_figures+lists_without_preceding_blankline+mark";

// ============================================================
//  Pre-elaborazione
// ============================================================

/// In Obsidian una tabella dentro un callout può seguire direttamente la riga
/// di testo/titolo; per Pandoc serve una riga vuota (`>`) prima della tabella,
/// altrimenti la tabella diventa testo.
pub fn fix_callout_tables(src: &str) -> String {
    let lines: Vec<&str> = src.split_inclusive('\n').collect();
    let mut out = String::with_capacity(src.len() + 16);
    for (i, line) in lines.iter().enumerate() {
        out.push_str(line);
        if line.ends_with('\n') {
            if let Some(next) = lines.get(i + 1) {
                if is_callout_text_line(line) && is_callout_table_line(next) {
                    out.push_str(">\n");
                }
            }
        }
    }
    out
}

/// `^>[ \t]*[^|\s>]` : riga di callout con testo (non tabella, non annidata).
fn is_callout_text_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('>') else {
        return false;
    };
    let rest = rest.trim_start_matches([' ', '\t']);
    match rest.chars().next() {
        Some(c) => c != '|' && c != '>' && !c.is_ascii_whitespace() && c != '\x0b',
        None => false,
    }
}

/// `^>[ \t]*\|` : riga di callout che inizia una tabella.
fn is_callout_table_line(line: &str) -> bool {
    line.strip_prefix('>')
        .map(|rest| rest.trim_start_matches([' ', '\t']).starts_with('|'))
        .unwrap_or(false)
}

// ============================================================
//  Post-processing
// ============================================================

static BOUNDED_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\pandocbounded\{(.*)\}").unwrap());
static BOUNDED_ANY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\\pandocbounded\{(.*?)\}").unwrap());
static USEPACKAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\usepackage[ \t]*(?:\[[^\]\n]*\])?[ \t]*\{[^}\n]*\}").unwrap());
static L_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"l+").unwrap());
static LSTINLINE_BANG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\passthrough\{\\lstinline!(.*?)!\}").unwrap());
static LSTINLINE_QUOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\\passthrough\{\\lstinline"(.*?)"\}"#).unwrap());
static REGEX_IN_NO_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\in([A-Z])").unwrap());

/// Pulizia del `.tex` generato da Pandoc.
pub fn postprocess(tex: &str) -> String {
    // Rimuovi wrapper \pandocbounded{...} (prima per riga, poi anche su più righe)
    let s = BOUNDED_LINE.replace_all(tex, "${1}");
    let s = BOUNDED_ANY.replace_all(&s, "${1}");

    // longtable -> xltabular
    let s = s
        .replace("\\begin{longtable}", "\\begin{xltabular}{\\linewidth}")
        .replace("\\end{longtable}", "\\end{xltabular}");

    // Colonne `l` di Pandoc (`@{}lll@{}`) -> `Y` (colonna X allineata a sinistra,
    // definita dalla classe): in xltabular le `l` lasciano la tabella troppo stretta.
    let s = widen_columns(&s);

    // Rimuovi \usepackage dal corpo
    let s = USEPACKAGE.replace_all(&s, "");

    let s = squeeze_blank_lines(&s);

    // \lstinline con caratteri non ASCII manda in errore listings (LuaLaTeX):
    // in quei soli casi si usa \texttt (JetBrains), il resto resta com'è.
    let s = lstinline_ascii_only(&s);

    // Bilancia gli ambienti `cases`: se un `\begin{cases}` ne incontra un altro
    // prima del proprio `\end{cases}`, inserisce la chiusura mancante.
    let s = balance_cases(&s);

    // Fix per note con `\right.\]\right\}` (delimitatore fuori dalla math):
    // rimuove il `\right.` nullo e sposta il `\right\}` dentro la math.
    let s = s.replace("\\right.\\]\\right\\}", "\\right\\}\\]");

    // Fix per `\inW` (operatore ∈ seguito da una variabile maiuscola senza spazio):
    // inserisce uno spazio dopo il comando. Solo maiuscole: con le minuscole si
    // romperebbero `\includegraphics`, `\input`, `\index`, `\infty`, `\int`...
    let s = REGEX_IN_NO_SPACE.replace_all(&s, "\\in $1").into_owned();

    // Fix per `{#}` in math mode (pandoc escape): sostituisce con `\#`.
    let s = s.replace("{#}", "\\#");

    // Fix per `\textless{}` e simili: sostituisce con il simbolo diretto.
    let s = s.replace("\\textless{}", "<");
    let s = s.replace("\\textgreater{}", ">");

    // Fix per `$K<\min\{m,n\}` senza chiusura: pandoc escape l'apertura ma non la chiusura.
    // Sostituisce `\$K<\min\{m,n\}` con `\(K<\min\{m,n\}\)`.
    let s = s.replace("\\$K<\\min\\{m,n\\}", "\\(K<\\min\\{m,n\\}\\)");

    // Fix per `\sen` (sine in italiano): sostituisce con `\sin`.
    s.replace("\\sen", "\\sin")
}

/// Bilancia gli ambienti `cases`: se un `\begin{cases}` ne incontra un altro
/// prima del proprio `\end{cases}`, inserisce la chiusura mancante; una
/// chiusura residua viene posta prima del delimiter di matematica successivo
/// (`$`, `\)`, `\]`), così l'ambiente resta dentro la formula.
fn balance_cases(s: &str) -> String {
    const BEGIN: &str = "\\begin{cases}";
    const END: &str = "\\end{cases}";
    const DELIMS: [&str; 3] = ["$", "\\)", "\\]"];
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    let mut rest = s;
    loop {
        let nb = rest.find(BEGIN);
        let ne = rest.find(END);
        let nd = DELIMS
            .iter()
            .filter_map(|d| rest.find(d).map(|p| (p, *d)))
            .min_by_key(|(p, _)| *p);
        let (cut, tok, tok_len) = match (nb, ne, nd) {
            (Some(b), Some(e), Some((d, dstr))) => {
                if b <= e && b <= d {
                    (b, BEGIN, BEGIN.len())
                } else if e <= d {
                    (e, END, END.len())
                } else {
                    (d, "", dstr.len())
                }
            }
            (Some(b), Some(e), None) if b <= e => (b, BEGIN, BEGIN.len()),
            (Some(_), Some(e), None) => (e, END, END.len()),
            (Some(b), None, Some((d, _))) if b <= d => (b, BEGIN, BEGIN.len()),
            (Some(_), None, Some((d, dstr))) => (d, "", dstr.len()),
            (Some(b), None, None) => (b, BEGIN, BEGIN.len()),
            (None, Some(e), Some((d, _))) if e <= d => (e, END, END.len()),
            (None, Some(_), Some((d, dstr))) => (d, "", dstr.len()),
            (None, Some(e), None) => (e, END, END.len()),
            (None, None, Some((d, dstr))) => (d, "", dstr.len()),
            (None, None, None) => {
                out.push_str(rest);
                break;
            }
        };
        out.push_str(&rest[..cut]);
        match tok {
            BEGIN => {
                if depth > 0 {
                    out.push_str(END);
                }
                depth += 1;
                out.push_str(BEGIN);
            }
            END => {
                if depth > 0 {
                    depth = depth.saturating_sub(1);
                }
                out.push_str(END);
            }
            _ => {
                if depth > 0 {
                    depth = depth.saturating_sub(1);
                    out.push_str(END);
                }
                // Aggiungi il delimiter
                out.push_str(&rest[cut..cut + tok_len]);
            }
        }
        rest = &rest[cut + tok_len..];
    }
    out
}

fn lstinline_ascii_only(s: &str) -> String {
    let fix = |caps: &regex::Captures| -> String {
        if caps[1].is_ascii() {
            caps[0].to_string()
        } else {
            format!("\\texttt{{{}}}", &caps[1])
        }
    };
    let s = LSTINLINE_BANG.replace_all(s, fix);
    LSTINLINE_QUOTE.replace_all(&s, fix).into_owned()
}

fn widen_columns(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for m in L_RUN.find_iter(s) {
        if s[..m.start()].ends_with("@{}") && s[m.end()..].starts_with("@{}") {
            out.push_str(&s[last..m.start()]);
            out.push_str(&"Y".repeat(m.len()));
            last = m.end();
        }
    }
    out.push_str(&s[last..]);
    out
}

/// Riduce ogni sequenza di righe vuote a una sola.
fn squeeze_blank_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_empty = false;
    for line in s.split_inclusive('\n') {
        let empty = line.strip_suffix('\n').unwrap_or(line).is_empty();
        if empty && prev_empty {
            continue;
        }
        out.push_str(line);
        prev_empty = empty;
    }
    out
}

/// Capitolo segnaposto per una nota che non si è riusciti a convertire
/// (solo con `--keep-going`): il documento si compila e l'errore è ben visibile.
pub fn failure_placeholder(stem: &str, error: &str) -> String {
    let first_line = error.lines().next().unwrap_or("errore sconosciuto");
    format!(
        "\\chapter{{{}}}\n\\begin{{errorbox}}{{Conversione fallita}}\nLa nota non è stata convertita: {}\n\\end{{errorbox}}\n",
        escape_latex(stem),
        escape_latex(first_line),
    )
}

// ============================================================
//  Errori e risultati
// ============================================================

/// Una o più note non sono state convertite.
#[derive(Debug)]
pub struct NotesFailed(pub Vec<(String, String)>);

impl fmt::Display for NotesFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} note non convertite:", self.0.len())?;
        for (note, error) in &self.0 {
            write!(f, "\n  - {note}: {}", error.lines().next().unwrap_or(""))?;
        }
        Ok(())
    }
}

impl std::error::Error for NotesFailed {}

#[derive(Debug, Clone, Default)]
pub struct ConvertOptions {
    /// Riconverte anche le note invariate.
    pub force: bool,
    /// Solo queste note (nome senza `.md`); vuoto = tutte.
    pub only: Vec<String>,
    /// Non fermarsi alla prima nota fallita: scrive un capitolo segnaposto.
    pub keep_going: bool,
    /// Processi Pandoc in parallelo (0 = automatico).
    pub jobs: usize,
}

#[derive(Debug, Default)]
pub struct Report {
    pub converted: Vec<String>,
    pub unchanged: Vec<String>,
    pub removed: Vec<String>,
    pub failed: Vec<(String, String)>,
}

enum Outcome {
    Converted(String),
    Unchanged,
    Failed(String),
}

// ============================================================
//  Conversione
// ============================================================

/// Cartella temporanea rimossa alla chiusura (per il template incorporato).
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Converter {
    template: PathBuf,
    _tmp: Option<TempDir>,
    /// true se nella radice del progetto esiste `refs.bib`.
    biblatex: bool,
    /// Chiavi di `refs.bib`: le altre `@parola` sono testo, non citazioni.
    bib_keys: std::collections::HashSet<String>,
    /// Impronta di tutto ciò che, oltre alla nota, influenza l'output.
    config_hash: String,
    /// Voci `(sigla, descrizione)` da `acronyms.txt` (vuoto se il file manca).
    glossary: Vec<(String, String)>,
    timeout: Duration,
}

/// Una nota `.md` esistente.
#[derive(Debug)]
pub struct NoteFile {
    pub stem: String,
    pub path: PathBuf,
}

/// Note `.md` di una cartella (anche collegamenti simbolici) in ordine alfabetico,
/// più i nomi dei collegamenti rotti (nota eliminata dal vault).
pub fn list_notes(dir: &Path) -> Result<(Vec<NoteFile>, Vec<String>)> {
    let mut notes = Vec::new();
    let mut broken = Vec::new();
    for entry in
        fs::read_dir(dir).with_context(|| format!("impossibile leggere {}", dir.display()))?
    {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".md")) else {
            continue;
        };
        let path = entry.path();
        match path.metadata() {
            Ok(m) if m.is_file() => notes.push(NoteFile {
                stem: stem.to_string(),
                path,
            }),
            Ok(_) => {}
            Err(_) if entry.file_type().map(|t| t.is_symlink()).unwrap_or(false) => {
                broken.push(stem.to_string())
            }
            Err(_) => {}
        }
    }
    notes.sort_by(|a, b| a.stem.cmp(&b.stem));
    broken.sort();
    Ok((notes, broken))
}

/// `Nota` o `Nota.md` -> `Nota`.
fn normalize_note_name(name: &str) -> &str {
    name.trim()
        .strip_suffix(".md")
        .unwrap_or_else(|| name.trim())
}

/// Nome del file `.tex` di un capitolo, senza estensione: sequenze di spazi
/// collassate a uno solo perché TeX riduce comunque gli spazi nei nomi file
/// (`Lezione  16.2.tex` diventerebbe `Lezione 16.2.tex` non trovato).
pub fn chapter_stem(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len());
    let mut space = false;
    for c in stem.trim().chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

/// Scrive `content` solo se diverso da quello presente (la data di modifica
/// resta invariata, quindi l'impronta LaTeX non cambia). `true` se ha scritto.
pub fn write_if_changed(path: &Path, content: &str) -> Result<bool> {
    if fs::read_to_string(path).is_ok_and(|old| old == content) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content).with_context(|| format!("impossibile scrivere {}", path.display()))?;
    Ok(true)
}

impl Converter {
    /// Usa `<assets_dir>/md-to-tex.template` se esiste, altrimenti il template incorporato.
    pub fn new(assets_dir: &Path, project_dir: &Path, timeout: Duration) -> Result<Self> {
        let file = assets_dir.join("md-to-tex.template");
        let (template, tmp) = if file.is_file() {
            (file, None)
        } else {
            let dir = std::env::temp_dir().join(format!("o2l-{}", std::process::id()));
            fs::create_dir_all(&dir).context("impossibile creare la cartella temporanea")?;
            let tmp = TempDir(dir.clone());
            let template = dir.join("md-to-tex.template");
            fs::write(&template, EMBEDDED_TEMPLATE)?;
            (template, Some(tmp))
        };

        let version = {
            let mut cmd = Command::new("pandoc");
            cmd.arg("--version");
            let out = proc::run(cmd, None, Some(timeout))?;
            if !out.status.success() {
                bail!("`pandoc --version` non riuscito: {}", out.stderr_text());
            }
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .to_string()
        };
        let template_bytes = fs::read(&template)?;
        let biblatex = project_dir.join("refs.bib").is_file();
        let bib_bytes = fs::read(project_dir.join("refs.bib")).unwrap_or_default();
        let bib_keys = crate::check::load_bib_keys(project_dir).unwrap_or_default();
        // il glossario cambia l'output delle note: il suo testo entra nell'impronta
        let acronyms_text = fs::read_to_string(project_dir.join(ACRONYMS_FILE)).unwrap_or_default();
        let glossary = parse_acronyms(&acronyms_text);
        let config_hash = sha256_hex(&[
            env!("CARGO_PKG_VERSION").as_bytes(),
            &CONVERSION_REVISION.to_le_bytes(),
            version.as_bytes(),
            MARKDOWN_FORMAT.as_bytes(),
            &template_bytes,
            if biblatex {
                b"biblatex".as_slice()
            } else {
                b"".as_slice()
            },
            &bib_bytes,
            acronyms_text.as_bytes(),
        ]);
        debug!("{version}; impronta configurazione {}", &config_hash[..12]);

        Ok(Converter {
            template,
            _tmp: tmp,
            biblatex,
            bib_keys,
            config_hash,
            glossary,
            timeout,
        })
    }

    /// Esegue pandoc; in caso di errore include nel messaggio lo stderr, in caso
    /// di successo riporta gli avvisi come tali.
    fn pandoc(&self, args: Vec<String>, input: Vec<u8>, label: &str) -> Result<Vec<u8>> {
        let mut cmd = Command::new("pandoc");
        cmd.args(&args);
        let out = proc::run(cmd, Some(input), Some(self.timeout))?;
        let stderr = out.stderr_text();
        if !out.status.success() {
            let detail = proc::tail_lines(&stderr, 15);
            return Err(anyhow!(
                "pandoc è terminato con {}{}",
                out.status,
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(":\n{detail}")
                }
            ));
        }
        for line in stderr.lines().filter(|l| !l.trim().is_empty()) {
            warn!("{label}: pandoc: {line}");
        }
        Ok(out.stdout)
    }

    /// Impronta di una nota (già pre-elaborata) più la configurazione di conversione.
    pub fn note_hash(&self, preprocessed: &str) -> String {
        sha256_hex(&[self.config_hash.as_bytes(), preprocessed.as_bytes()])
    }

    /// Markdown pre-elaborato -> LaTeX post-elaborato.
    pub fn convert_markdown(&self, preprocessed: &str, label: &str) -> Result<String> {
        // Markdown -> AST JSON
        let json = self.pandoc(
            vec![format!("--from={MARKDOWN_FORMAT}"), "--to=json".to_string()],
            preprocessed.as_bytes().to_vec(),
            label,
        )?;
        let mut doc: Value = serde_json::from_slice(&json).context("JSON di pandoc non valido")?;

        // filtro: callout, aside, 2colum, immagini, codice, glossario
        filter::apply_with_glossary(&mut doc, &self.glossary);
        // `@Service`, `@Injectable`... non sono citazioni se non sono in refs.bib
        if self.biblatex {
            filter::drop_unknown_citations(&mut doc, &self.bib_keys);
        }

        // AST JSON -> LaTeX (su stdout: la scrittura su file la decidiamo noi)
        let mut args = vec![
            "--from=json".to_string(),
            "--to=latex".to_string(),
            format!("--template={}", self.template.display()),
            "--top-level-division=chapter".to_string(),
            "--syntax-highlighting=idiomatic".to_string(),
            "--table-of-contents".to_string(),
            "--toc-depth=2".to_string(),
        ];
        // con --biblatex Pandoc 3.9 scarta in silenzio il contenuto di una nota senza
        // citazioni: l'opzione si passa solo se il documento ne ha
        if self.biblatex && has_citation(&doc) {
            args.push("--biblatex".to_string());
        }
        let tex = self
            .pandoc(args, serde_json::to_vec(&doc)?, label)
            .context("conversione AST -> LaTeX fallita (serve un pandoc recente: opzione --syntax-highlighting)")?;
        let tex = String::from_utf8(tex).context("pandoc ha prodotto un output non UTF-8")?;
        Ok(postprocess(&tex))
    }

    /// Converte una nota Markdown in un frammento `.tex` (sempre, senza cache).
    pub fn convert_file(&self, input: &Path, output: &Path) -> Result<()> {
        // Risolvi il symlink per ottenere il percorso reale del file in Obsidian
        let real_input = input
            .canonicalize()
            .with_context(|| format!("file non trovato: {}", input.display()))?;
        let markdown = fs::read_to_string(&real_input)
            .with_context(|| format!("impossibile leggere {} (UTF-8?)", real_input.display()))?;

        let tex =
            self.convert_markdown(&fix_callout_tables(&markdown), &input.display().to_string())?;
        write_if_changed(output, &tex)?;
        info!("Convertito: {} -> {}", input.display(), output.display());
        Ok(())
    }

    fn process(&self, note: &NoteFile, out: &Path, known: &Manifest, force: bool) -> Outcome {
        let markdown = match fs::read_to_string(&note.path) {
            Ok(m) => m,
            Err(e) => return Outcome::Failed(format!("impossibile leggere la nota (UTF-8?): {e}")),
        };
        let preprocessed = fix_callout_tables(&markdown);
        let hash = self.note_hash(&preprocessed);

        let key = out.to_string_lossy();
        if !force
            && out.is_file()
            && known
                .chapters
                .get(key.as_ref())
                .is_some_and(|e| e.hash == hash)
        {
            return Outcome::Unchanged;
        }
        match self
            .convert_markdown(&preprocessed, &note.stem)
            .and_then(|tex| write_if_changed(out, &tex))
        {
            Ok(_) => Outcome::Converted(hash),
            Err(e) => Outcome::Failed(format!("{e:#}")),
        }
    }

    /// Converte le note `*.md` di `input_dir` in `<output_dir>/<nome>.tex`,
    /// in parallelo e solo quelle cambiate; rimuove i capitoli delle note sparite.
    ///
    /// Le note fallite sono nel [`Report`]: decide il chiamante se è un errore.
    /// Con `keep_going` al loro posto viene scritto un capitolo segnaposto.
    pub fn convert_dir(
        &self,
        input_dir: &Path,
        output_dir: &Path,
        manifest: &mut Manifest,
        opts: &ConvertOptions,
    ) -> Result<Report> {
        fs::create_dir_all(output_dir)?;

        let (notes, broken) = list_notes(input_dir)?;
        if notes.is_empty() {
            bail!("nessuna nota .md trovata in {}", input_dir.display());
        }
        for stem in &broken {
            warn!("collegamento rotto (nota eliminata?): {stem}.md");
        }

        let wanted: BTreeSet<&str> = opts.only.iter().map(|n| normalize_note_name(n)).collect();
        if let Some(missing) = wanted.iter().find(|w| !notes.iter().any(|n| n.stem == **w)) {
            let available: Vec<&str> = notes.iter().map(|n| n.stem.as_str()).collect();
            bail!(
                "nota \"{missing}\" non trovata in {} (disponibili: {})",
                input_dir.display(),
                available.join(", ")
            );
        }
        let selected: Vec<&NoteFile> = notes
            .iter()
            .filter(|n| wanted.is_empty() || wanted.contains(n.stem.as_str()))
            .collect();

        let jobs = if opts.jobs == 0 {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        } else {
            opts.jobs
        };
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(jobs)
            .build()
            .context("impossibile creare il pool di thread")?;
        let known: &Manifest = manifest;
        let results: Vec<(String, PathBuf, Outcome)> = pool.install(|| {
            selected
                .par_iter()
                .map(|note| {
                    let out = output_dir.join(format!("{}.tex", chapter_stem(&note.stem)));
                    let outcome = self.process(note, &out, known, opts.force);
                    (note.stem.clone(), out, outcome)
                })
                .collect()
        });

        let mut report = Report::default();
        for (stem, out, outcome) in results {
            let key = out.to_string_lossy().into_owned();
            match outcome {
                Outcome::Converted(hash) => {
                    info!("Convertito: {stem}");
                    manifest.chapters.insert(key, ChapterEntry { hash });
                    report.converted.push(stem);
                }
                Outcome::Unchanged => {
                    debug!("Invariata: {stem}");
                    report.unchanged.push(stem);
                }
                Outcome::Failed(error) => {
                    warn!("Nota \"{stem}\" non convertita: {error}");
                    manifest.chapters.remove(&key);
                    if opts.keep_going {
                        write_if_changed(&out, &failure_placeholder(&stem, &error))?;
                    }
                    report.failed.push((stem, error));
                }
            }
        }

        // note eliminate dal vault: via anche il loro capitolo
        if wanted.is_empty() {
            let present: BTreeSet<String> = notes.iter().map(|n| chapter_stem(&n.stem)).collect();
            let orphans: Vec<(String, String)> = manifest
                .chapters
                .keys()
                .filter_map(|key| {
                    let path = Path::new(key);
                    if path.parent() != Some(output_dir) {
                        return None;
                    }
                    let stem = path.file_name()?.to_str()?.strip_suffix(".tex")?;
                    (!present.contains(stem)).then(|| (key.clone(), stem.to_string()))
                })
                .collect();
            for (key, stem) in orphans {
                match fs::remove_file(&key) {
                    Ok(()) => info!("Rimosso capitolo orfano: {stem}.tex"),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => warn!("impossibile rimuovere {key}: {e}"),
                }
                manifest.chapters.remove(&key);
                report.removed.push(stem);
            }
        }

        info!(
            "Note: {} convertite, {} invariate, {} rimosse{}",
            report.converted.len(),
            report.unchanged.len(),
            report.removed.len(),
            if report.failed.is_empty() {
                String::new()
            } else {
                format!(", {} FALLITE", report.failed.len())
            },
        );
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_names_collapse_repeated_spaces() {
        assert_eq!(chapter_stem("Lezione  16.2"), "Lezione 16.2");
        assert_eq!(chapter_stem("  Lezione   8 - Slide "), "Lezione 8 - Slide");
        assert_eq!(chapter_stem("Lezione 1"), "Lezione 1");
        assert_eq!(chapter_stem("0. Note sul corso"), "0. Note sul corso");
    }

    #[test]
    fn table_after_callout_title_gets_blank_line() {
        let src = "> [!info] Titolo\n> | a | b |\n> |---|---|\n> | 1 | 2 |\n";
        let out = fix_callout_tables(src);
        assert_eq!(
            out,
            "> [!info] Titolo\n>\n> | a | b |\n> |---|---|\n> | 1 | 2 |\n"
        );
    }

    #[test]
    fn table_fix_is_idempotent_and_leaves_other_text() {
        let already = "> [!info]\n>\n> | a |\n";
        assert_eq!(fix_callout_tables(already), already);
        let plain = "testo\n| a | b |\n";
        assert_eq!(fix_callout_tables(plain), plain);
        // riga di tabella seguita da riga di tabella: nessuna aggiunta
        let rows = "> | a |\n> | b |\n";
        assert_eq!(fix_callout_tables(rows), rows);
    }

    #[test]
    fn longtable_becomes_xltabular_with_y_columns() {
        let tex = "\\begin{longtable}[]{@{}lll@{}}\n\\toprule\n\\end{longtable}\n";
        let out = postprocess(tex);
        assert!(
            out.contains("\\begin{xltabular}{\\linewidth}[]{@{}YYY@{}}"),
            "{out}"
        );
        assert!(out.contains("\\end{xltabular}"));
    }

    #[test]
    fn only_column_spec_letters_are_replaced() {
        let tex = "@{}ll@{} e ancora la lettera l in @{}lcr@{}";
        assert_eq!(
            widen_columns(tex),
            "@{}YY@{} e ancora la lettera l in @{}lcr@{}"
        );
    }

    #[test]
    fn pandocbounded_is_unwrapped() {
        let tex = "\\pandocbounded{\\includegraphics{a.png}}\n";
        assert_eq!(postprocess(tex), "\\includegraphics{a.png}\n");
    }

    #[test]
    fn in_operator_gets_a_space_but_real_commands_are_untouched() {
        assert_eq!(postprocess("$x\\inW$\n"), "$x\\in W$\n");
        let keep = "\\input{a} \\index{b} $\\infty \\int_0^1$ \\includegraphics{c.png}\n";
        assert_eq!(postprocess(keep), keep);
    }

    #[test]
    fn usepackage_is_removed_from_body() {
        let tex = "a\n\\usepackage{foo}\n\\usepackage[x=1]{bar}\nb\n";
        assert_eq!(postprocess(tex), "a\n\nb\n");
    }

    #[test]
    fn cases_without_end_are_balanced() {
        let tex = "$\\begin{cases}a\\end{cases}\\Rightarrow\\begin{cases}b$";
        assert_eq!(
            postprocess(tex),
            "$\\begin{cases}a\\end{cases}\\Rightarrow\\begin{cases}b\\end{cases}$"
        );
        // ambienti già bilanciati: invariati
        let ok = "\\begin{cases}a\\\\ b\\end{cases}";
        assert_eq!(postprocess(ok), ok);
    }

    #[test]
    fn blank_lines_are_squeezed() {
        assert_eq!(squeeze_blank_lines("a\n\n\n\nb\n"), "a\n\nb\n");
        // le righe con soli spazi non sono "vuote"
        assert_eq!(squeeze_blank_lines("a\n  \n\nb\n"), "a\n  \n\nb\n");
        assert_eq!(squeeze_blank_lines("a\n\n\n"), "a\n\n");
        assert_eq!(squeeze_blank_lines("a\nb"), "a\nb");
    }

    #[test]
    fn lstinline_with_non_ascii_becomes_texttt() {
        let tex = "a \\passthrough{\\lstinline!x = é!} b \\passthrough{\\lstinline!ok!} \\passthrough{\\lstinline\"→\"}\n";
        assert_eq!(
            postprocess(tex),
            "a \\texttt{x = é} b \\passthrough{\\lstinline!ok!} \\texttt{→}\n"
        );
    }

    #[test]
    fn placeholder_is_valid_and_escaped() {
        let p = failure_placeholder("Nota_1", "pandoc è terminato con 64\nseconda riga");
        assert!(
            p.starts_with("\\chapter{Nota\\_1}\n\\begin{errorbox}{Conversione fallita}"),
            "{p}"
        );
        assert!(p.contains("pandoc è terminato con 64\n"));
        assert!(!p.contains("seconda riga"));
        assert!(p.trim_end().ends_with("\\end{errorbox}"));
    }

    #[test]
    fn note_names_are_normalized() {
        assert_eq!(normalize_note_name("Nota.md"), "Nota");
        assert_eq!(normalize_note_name(" Nota "), "Nota");
        assert_eq!(normalize_note_name("Nota.v2"), "Nota.v2");
    }

    #[test]
    fn notes_failed_message_lists_each_note() {
        let e = NotesFailed(vec![("A".into(), "x\ny".into()), ("B".into(), "z".into())]);
        assert_eq!(e.to_string(), "2 note non convertite:\n  - A: x\n  - B: z");
    }

    #[test]
    fn write_if_changed_keeps_the_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/a.tex");
        assert!(write_if_changed(&p, "uno").unwrap());
        let m1 = fs::metadata(&p).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert!(!write_if_changed(&p, "uno").unwrap());
        assert_eq!(m1, fs::metadata(&p).unwrap().modified().unwrap());
        assert!(write_if_changed(&p, "due").unwrap());
        assert_eq!(fs::read_to_string(&p).unwrap(), "due");
    }

    #[cfg(unix)]
    #[test]
    fn list_notes_reports_broken_links_and_sorts() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("vault");
        let links = dir.path().join("links");
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(&links).unwrap();
        fs::write(real.join("B.md"), "b").unwrap();
        fs::write(real.join("A.v2.md"), "a").unwrap();
        std::os::unix::fs::symlink(real.join("B.md"), links.join("B.md")).unwrap();
        std::os::unix::fs::symlink(real.join("A.v2.md"), links.join("A.v2.md")).unwrap();
        std::os::unix::fs::symlink(real.join("sparita.md"), links.join("sparita.md")).unwrap();
        fs::write(links.join("note.txt"), "x").unwrap();

        let (notes, broken) = list_notes(&links).unwrap();
        let stems: Vec<&str> = notes.iter().map(|n| n.stem.as_str()).collect();
        assert_eq!(stems, ["A.v2", "B"], "il punto nel nome non va perso");
        assert_eq!(broken, ["sparita"]);
    }
}

/// Vero se nell'AST c'è almeno una citazione (`Cite`).
fn has_citation(node: &Value) -> bool {
    match node {
        Value::Object(map) => {
            map.get("t").and_then(Value::as_str) == Some("Cite") || map.values().any(has_citation)
        }
        Value::Array(items) => items.iter().any(has_citation),
        _ => false,
    }
}

#[cfg(test)]
mod citation_tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn detects_cite_nodes_at_any_depth() {
        let with = json!({"blocks":[{"t":"Para","c":[{"t":"Cite","c":[]}]}]});
        let without = json!({"blocks":[{"t":"Header","c":[1,["a",[],[]],[]]}]});
        assert!(has_citation(&with));
        assert!(!has_citation(&without));
    }
}
