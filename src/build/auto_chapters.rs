//! Capitoli automatici (`o2l build --auto-chapters`).
//!
//! Di norma `main.tex` elenca i capitoli a mano (`\input{chapters/...}`). Con
//! l'opzione si includono invece tutti i `.tex` di `chapters/`, in ordine
//! alfabetico, in un `main` generato nella cache: il `main.tex` dell'utente
//! non viene modificato.

use std::{fs, path::Path, sync::LazyLock};

use anyhow::{bail, Context, Result};
use regex::Regex;

use crate::config::Config;

/// File generato nella cache e compilato al posto di `main.tex`.
const AUTO_MAIN: &str = "main-auto.tex";

/// Una riga `\input{chapters/...}`, con un eventuale commento `%` in coda, nel `main.tex` originale.
static CHAPTER_INPUT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\\input\{chapters/[^}]*\}\s*(%.*)?$").unwrap());

/// Scrive il `main` con i capitoli automatici e restituisce il percorso da passare a `\input`.
pub(super) fn write_auto_main(cfg: &Config) -> Result<String> {
    let source_path = cfg.project_dir.join(&cfg.main_tex);
    let source = fs::read_to_string(&source_path)
        .with_context(|| format!("impossibile leggere {}", source_path.display()))?;
    let chapters = chapter_names(&cfg.chapters_dir)?;
    let generated = build_main(&source, &chapters)?;

    fs::create_dir_all(&cfg.cache_dir)?;
    let target = cfg.cache_dir.join(AUTO_MAIN);
    fs::write(&target, generated)
        .with_context(|| format!("impossibile scrivere {}", target.display()))?;
    Ok(target.to_string_lossy().into_owned())
}

/// Nomi dei `.tex` di `chapters/` in ordine alfabetico.
fn chapter_names(chapters: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(chapters)
        .with_context(|| format!("impossibile leggere {}", chapters.display()))?
    {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) == Some("tex") {
            names.push(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    names.sort();
    Ok(names)
}

/// Sostituisce gli `\input{chapters/...}` di `source` con quelli di `chapters`.
///
/// Il blocco va dove stava il primo `\input` (così le `\part` prima restano
/// davanti); se `source` non ne ha, prima di `\end{document}`.
pub(super) fn build_main(source: &str, chapters: &[String]) -> Result<String> {
    let block: Vec<String> = chapters
        .iter()
        .map(|c| format!("  \\input{{chapters/{c}}}"))
        .collect();

    let lines: Vec<&str> = source.lines().collect();
    let first = lines.iter().position(|l| CHAPTER_INPUT_RE.is_match(l));
    let mut out: Vec<String> = Vec::new();
    match first {
        Some(first) => {
            for (i, line) in lines.iter().enumerate() {
                if i == first {
                    out.extend(block.iter().cloned());
                } else if !CHAPTER_INPUT_RE.is_match(line) {
                    out.push(line.to_string());
                }
            }
        }
        None => {
            let end = lines
                .iter()
                .rposition(|l| l.contains("\\end{document}"))
                .context("main.tex senza \\end{document}: impossibile inserire i capitoli")?;
            for (i, line) in lines.iter().enumerate() {
                if i == end {
                    out.extend(block.iter().cloned());
                }
                out.push(line.to_string());
            }
        }
    }
    if out.is_empty() {
        bail!("main.tex vuoto");
    }
    Ok(out.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn list_replaces_the_hand_written_inputs_in_place() {
        let source = "\\begin{document}\n  \\part{P}\n  \\input{chapters/B.tex}\n  \\input{chapters/A.tex}\n\\end{document}\n";
        let out = build_main(source, &names(&["A.tex", "B.tex", "C.tex"])).unwrap();
        assert_eq!(
            out,
            "\\begin{document}\n  \\part{P}\n  \\input{chapters/A.tex}\n  \\input{chapters/B.tex}\n  \\input{chapters/C.tex}\n\\end{document}\n"
        );
    }

    #[test]
    fn without_inputs_chapters_go_before_end_document() {
        let source = "\\begin{document}\n\\end{document}\n";
        let out = build_main(source, &names(&["A.tex"])).unwrap();
        assert_eq!(
            out,
            "\\begin{document}\n  \\input{chapters/A.tex}\n\\end{document}\n"
        );
    }

    #[test]
    fn missing_end_document_is_an_error() {
        assert!(build_main("\\begin{document}\n", &names(&["A.tex"])).is_err());
    }

    #[test]
    fn inputs_with_a_trailing_comment_are_replaced_too() {
        let source = "\\begin{document}\n\\input{chapters/A.tex} % introduzione\n\\end{document}\n";
        let out = build_main(source, &names(&["A.tex", "B.tex"])).unwrap();
        assert_eq!(out.matches("chapters/A.tex").count(), 1, "{out}");
        assert!(out.contains("chapters/B.tex"), "{out}");
    }
}
