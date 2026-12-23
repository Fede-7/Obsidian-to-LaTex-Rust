//! Elenco delle abbreviazioni da `acronyms.txt` (nella radice del progetto).
//!
//! Una voce per riga: `SIGLA = descrizione`. Righe vuote e commenti `#` sono
//! ignorati; l'ordine del file è quello stampato. Il file generato
//! `o2l_acronyms.tex` è caricato da `main.tex` insieme agli elenchi.

use std::{fs, path::Path};

use anyhow::{Context, Result};

use crate::text::escape_latex;

/// File generato nella cartella di lavoro e caricato da `main.tex`.
pub const ACRONYMS_TEX: &str = "o2l_acronyms.tex";
/// File delle voci nella radice del progetto.
pub const ACRONYMS_FILE: &str = "acronyms.txt";

/// Coppie `(sigla, descrizione)` nell'ordine del file.
pub fn parse_acronyms(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (sigla, desc) = l.split_once('=')?;
            let sigla = sigla.trim();
            if sigla.is_empty() {
                return None;
            }
            Some((sigla.to_string(), desc.trim().to_string()))
        })
        .collect()
}

/// Tabella LaTeX con un capitolo non numerato, o stringa vuota se non ci sono voci.
pub fn acronyms_tex(entries: &[(String, String)]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\\clearpage\n\\chapter*{Elenco delle abbreviazioni}\n\\begin{tabular}{@{}p{0.2\\linewidth}p{0.75\\linewidth}@{}}\n",
    );
    for (sigla, desc) in entries {
        out.push_str(&format!(
            "\\textbf{{{}}} & {} \\\\\n",
            escape_latex(sigla),
            escape_latex(desc)
        ));
    }
    out.push_str("\\end{tabular}\n");
    out
}

/// Scrive `o2l_acronyms.tex` in `workdir` se c'è `acronyms.txt` con voci.
pub fn write_acronyms(project: &Path, workdir: &Path) -> Result<()> {
    let file = project.join(ACRONYMS_FILE);
    if !file.is_file() {
        return Ok(());
    }
    let text = fs::read_to_string(&file)
        .with_context(|| format!("impossibile leggere {}", file.display()))?;
    fs::write(
        workdir.join(ACRONYMS_TEX),
        acronyms_tex(&parse_acronyms(&text)),
    )
    .context("impossibile scrivere l'elenco delle abbreviazioni")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entries_in_order_and_skips_comments() {
        let v =
            parse_acronyms("# sigle\nLLM = Large Language Model\n\nRAG=Retrieval & Generation\n");
        assert_eq!(
            v[0],
            ("LLM".to_string(), "Large Language Model".to_string())
        );
        assert_eq!(
            v[1],
            ("RAG".to_string(), "Retrieval & Generation".to_string())
        );
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn table_is_escaped_and_empty_without_entries() {
        assert!(acronyms_tex(&[]).is_empty());
        let tex = acronyms_tex(&[("CPU".to_string(), "50% di uso".to_string())]);
        assert!(tex.contains("\\textbf{CPU} & 50\\% di uso"), "{tex}");
        assert!(tex.contains("\\chapter*{Elenco delle abbreviazioni}"));
    }
}
