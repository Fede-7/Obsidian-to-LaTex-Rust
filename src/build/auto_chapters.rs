//! Capitoli automatici (`o2l build --auto-chapters`).
//!
//! Di norma `main.tex` elenca i capitoli a mano (`\input{chapters/...}`). Con
//! l'opzione si includono invece tutti i `.tex` di `chapters/`, in ordine
//! alfabetico, in un `main` generato nella cache: il `main.tex` dell'utente
//! non viene modificato.
//!
//! Se nella radice esiste `order.txt`, l'ordine è quello del file (un nome per
//! riga, con o senza `.md`; righe che iniziano con `#` sono commenti). I capitoli
//! non elencati seguono in ordine alfabetico. In presenza di `order.txt` la
//! modalità automatica è attiva anche senza `--auto-chapters`.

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
///
/// Con `select` non vuoto include solo quei capitoli (nomi delle note, senza `.tex`).
pub(super) fn write_auto_main(cfg: &Config, select: &[String]) -> Result<String> {
    let source_path = cfg.project_dir.join(&cfg.main_tex);
    let source = fs::read_to_string(&source_path)
        .with_context(|| format!("impossibile leggere {}", source_path.display()))?;
    let order = match fs::read_to_string(cfg.project_dir.join(ORDER_FILE)) {
        Ok(text) => parse_order(&text),
        Err(_) => Vec::new(),
    };
    let chapters = select_chapters(chapter_names(&cfg.chapters_dir, &order)?, select)
        .with_context(|| format!("in {}", cfg.chapters_dir.display()))?;
    let generated = build_main(&source, &chapters)?;

    fs::create_dir_all(&cfg.cache_dir)?;
    let target = cfg.cache_dir.join(AUTO_MAIN);
    fs::write(&target, generated)
        .with_context(|| format!("impossibile scrivere {}", target.display()))?;
    Ok(target.to_string_lossy().into_owned())
}

/// File con l'ordine dei capitoli, nella radice del progetto.
pub(crate) const ORDER_FILE: &str = "order.txt";

/// Nomi (senza `.md`) nell'ordine di `order.txt`: righe vuote e commenti `#` ignorati,
/// doppioni tenuti solo la prima volta.
pub(crate) fn parse_order(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = line.strip_suffix(".md").unwrap_or(line).to_string();
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Nomi dei `.tex` di `chapters/`: prima quelli di `order` (nell'ordine dato,
/// se esistono), poi gli altri in ordine alfabetico.
fn chapter_names(chapters: &Path, order: &[String]) -> Result<Vec<String>> {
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
    let mut ordered: Vec<String> = Vec::new();
    for name in order {
        let file = format!("{name}.tex");
        if let Some(found) = names.iter().find(|n| **n == file) {
            ordered.push(found.clone());
        }
    }
    for name in names {
        if !ordered.contains(&name) {
            ordered.push(name);
        }
    }
    Ok(ordered)
}

/// Sceglie i capitoli (nomi `.tex`) in base alla selezione di note (nomi senza `.tex`).
/// Senza selezione restano tutti; una nota selezionata senza capitolo è un errore.
fn select_chapters(all: Vec<String>, select: &[String]) -> Result<Vec<String>> {
    if select.is_empty() {
        return Ok(all);
    }
    let wanted: Vec<String> = select
        .iter()
        .map(|s| format!("{}.tex", crate::convert::chapter_stem(s)))
        .collect();
    if let Some(missing) = wanted.iter().find(|w| !all.contains(w)) {
        bail!(
            "capitolo \"{}\" non trovato",
            missing.trim_end_matches(".tex")
        );
    }
    Ok(all.into_iter().filter(|c| wanted.contains(c)).collect())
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

    #[test]
    fn selection_keeps_only_the_chosen_chapters_in_order() {
        let all = names(&["A.tex", "B.tex", "C.tex"]);
        assert_eq!(
            select_chapters(all.clone(), &names(&["C", "A"])).unwrap(),
            names(&["A.tex", "C.tex"])
        );
        assert_eq!(select_chapters(all.clone(), &[]).unwrap(), all);
        let err = select_chapters(all, &names(&["Nope"]))
            .unwrap_err()
            .to_string();
        assert!(err.contains("Nope"), "{err}");
    }

    #[test]
    fn order_file_lists_names_with_or_without_md_and_skips_comments() {
        let text = "# titolo\n\nBeta.md\nAlfa\n  \nBeta\n# Gamma\n";
        assert_eq!(
            parse_order(text),
            vec!["Beta".to_string(), "Alfa".to_string()]
        );
    }

    #[test]
    fn chapters_follow_order_then_the_rest_alphabetically() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["Alfa.tex", "Beta.tex", "Gamma.tex", "Delta.tex"] {
            fs::write(dir.path().join(n), "x").unwrap();
        }
        let order = parse_order("Gamma\nBeta\nFantasma\n");
        assert_eq!(
            chapter_names(dir.path(), &order).unwrap(),
            names(&["Gamma.tex", "Beta.tex", "Alfa.tex", "Delta.tex"])
        );
        assert_eq!(
            chapter_names(dir.path(), &[]).unwrap(),
            names(&["Alfa.tex", "Beta.tex", "Delta.tex", "Gamma.tex"])
        );
    }
}
