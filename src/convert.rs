//! Markdown (Obsidian) -> frammenti `.tex` (porting di `md-to-tex.sh`).
//!
//! Pipeline per ogni nota:
//!
//! 1. pre-elaborazione ([`fix_callout_tables`])
//! 2. `pandoc` Markdown -> AST JSON
//! 3. filtro in-process ([`crate::filter::apply`])
//! 4. `pandoc` AST JSON -> LaTeX con il template dei frammenti
//! 5. post-processing ([`postprocess`]) al posto dei vecchi `sed`/`perl`

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::LazyLock,
};

use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;
use serde_json::Value;

use crate::filter;

/// Template dei frammenti: usato solo se `build/md-to-tex.template` non esiste.
const EMBEDDED_TEMPLATE: &str = include_str!("../build/md-to-tex.template");

const MARKDOWN_FORMAT: &str = "markdown+wikilinks_title_after_pipe-implicit_figures";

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

    squeeze_blank_lines(&s)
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

// ============================================================
//  Pandoc
// ============================================================

fn run_pandoc(args: &[String], input: Vec<u8>) -> Result<Vec<u8>> {
    let mut child = Command::new("pandoc")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .context("impossibile avviare pandoc (è nel PATH?)")?;

    let mut stdin = child.stdin.take().expect("stdin è piped");
    // scrittura in un thread: evita lo stallo se pandoc riempie stdout prima di aver letto tutto
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let output = child.wait_with_output().context("pandoc non risponde")?;
    let _ = writer.join();

    if !output.status.success() {
        bail!("pandoc è terminato con {}", output.status);
    }
    Ok(output.stdout)
}

/// Cartella temporanea rimossa alla chiusura (per il template incorporato).
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ============================================================
//  Conversione
// ============================================================

pub struct Converter {
    template: PathBuf,
    _tmp: Option<TempDir>,
}

impl Converter {
    /// Usa `<build_dir>/md-to-tex.template` se esiste, altrimenti il template incorporato.
    pub fn new(build_dir: &Path) -> Result<Self> {
        let file = build_dir.join("md-to-tex.template");
        if file.is_file() {
            return Ok(Converter {
                template: file,
                _tmp: None,
            });
        }
        let dir = std::env::temp_dir().join(format!("o2l-{}", std::process::id()));
        fs::create_dir_all(&dir).context("impossibile creare la cartella temporanea")?;
        let tmp = TempDir(dir.clone());
        let template = dir.join("md-to-tex.template");
        fs::write(&template, EMBEDDED_TEMPLATE)?;
        Ok(Converter {
            template,
            _tmp: Some(tmp),
        })
    }

    /// Converte una nota Markdown in un frammento `.tex`.
    pub fn convert_file(&self, input: &Path, output: &Path) -> Result<()> {
        // Risolvi il symlink per ottenere il percorso reale del file in Obsidian
        let real_input = input
            .canonicalize()
            .with_context(|| format!("file non trovato: {}", input.display()))?;
        let markdown = fs::read_to_string(&real_input)
            .with_context(|| format!("impossibile leggere {} (UTF-8?)", real_input.display()))?;
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }

        // Markdown -> AST JSON
        let json = run_pandoc(
            &[format!("--from={MARKDOWN_FORMAT}"), "--to=json".to_string()],
            fix_callout_tables(&markdown).into_bytes(),
        )?;
        let mut doc: Value = serde_json::from_slice(&json).context("JSON di pandoc non valido")?;

        // filtro: callout, aside, immagini, codice
        filter::apply(&mut doc);

        // AST JSON -> LaTeX
        run_pandoc(
            &[
                "--from=json".to_string(),
                "--to=latex".to_string(),
                format!("--template={}", self.template.display()),
                "--top-level-division=chapter".to_string(),
                "--syntax-highlighting=idiomatic".to_string(),
                "--table-of-contents".to_string(),
                "--toc-depth=2".to_string(),
                format!("--output={}", output.display()),
            ],
            serde_json::to_vec(&doc)?,
        )
        .context("conversione AST -> LaTeX fallita (serve un pandoc recente: opzione --syntax-highlighting)")?;

        let tex = fs::read_to_string(output)
            .with_context(|| format!("pandoc non ha prodotto {}", output.display()))?;
        fs::write(output, postprocess(&tex))?;

        println!("Convertito: {} -> {}", input.display(), output.display());
        Ok(())
    }

    /// Converte tutte le note `*.md` di una cartella (anche collegamenti
    /// simbolici) in `<output_dir>/<nome>.tex`, in ordine alfabetico.
    pub fn convert_dir(&self, input_dir: &Path, output_dir: &Path) -> Result<()> {
        fs::create_dir_all(output_dir)?;

        let mut notes = Vec::new();
        for entry in fs::read_dir(input_dir)
            .with_context(|| format!("impossibile leggere {}", input_dir.display()))?
        {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name.ends_with(".md") {
                continue;
            }
            let path = entry.path();
            // file normali, oppure collegamenti (anche rotti: l'errore esce in conversione)
            let is_file = path.metadata().map(|m| m.is_file()).unwrap_or(false);
            let is_link = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
            if is_file || is_link {
                notes.push(path);
            }
        }
        notes.sort();

        for note in notes {
            let stem = note
                .file_stem()
                .ok_or_else(|| anyhow!("nome file non valido: {}", note.display()))?;
            let mut out = output_dir.join(stem);
            out.set_extension("tex");
            self.convert_file(&note, &out)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn usepackage_is_removed_from_body() {
        let tex = "a\n\\usepackage{foo}\n\\usepackage[x=1]{bar}\nb\n";
        assert_eq!(postprocess(tex), "a\n\nb\n");
    }

    #[test]
    fn blank_lines_are_squeezed() {
        assert_eq!(squeeze_blank_lines("a\n\n\n\nb\n"), "a\n\nb\n");
        // le righe con soli spazi non sono "vuote"
        assert_eq!(squeeze_blank_lines("a\n  \n\nb\n"), "a\n  \n\nb\n");
        assert_eq!(squeeze_blank_lines("a\n\n\n"), "a\n\n");
        assert_eq!(squeeze_blank_lines("a\nb"), "a\nb");
    }
}
