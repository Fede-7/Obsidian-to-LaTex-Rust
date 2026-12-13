//! Dati del frontespizio da `metadata.yaml` (nella radice del progetto).
//!
//! Il parser legge solo coppie `chiave: valore` su una riga (senza liste né
//! blocchi multilinea; le virgolette attorno al valore sono rimosse). Le chiavi
//! diventano macro LaTeX in `o2l_meta.tex`, caricato da `main.tex` dopo i valori
//! di default: `title`, `year`, `university`, `uniname`, `author`, `supervisor`,
//! `matricola`, `keywords`, `abstract`.

use std::{fs, path::Path};

use anyhow::{Context, Result};

use crate::text::escape_latex;

/// File generato nella cartella di lavoro e caricato da `main.tex`.
pub const META_TEX: &str = "o2l_meta.tex";
/// File dei metadati nella radice del progetto.
pub const METADATA_FILE: &str = "metadata.yaml";

/// Coppie `(chiave, valore)` in ordine, con chiavi in minuscolo.
pub fn parse_metadata(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(value);
        out.push((key.trim().to_lowercase(), value.to_string()));
    }
    out
}

/// Macro LaTeX per le chiavi note (le altre sono ignorate).
pub fn metadata_tex(pairs: &[(String, String)]) -> String {
    let get = |k: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| key == k)
            .map(|(_, v)| escape_latex(v))
    };
    let mut out = String::from("% generato da o2l da metadata.yaml\n");
    fn def(out: &mut String, macro_name: &str, value: Option<String>) {
        if let Some(v) = value {
            out.push_str(&format!("\\gdef\\{macro_name}{{{v}}}\n"));
        }
    }
    def(&mut out, "documentname", get("title"));
    def(&mut out, "documentyear", get("year"));
    def(&mut out, "documentUniversity", get("university"));
    def(&mut out, "documentUniName", get("uniname"));
    if let Some(author) = get("author") {
        out.push_str(&format!("\\gdef\\author{{{author}}}\n"));
        out.push_str(&format!("\\gdef\\xauthors{{\\hi{{\\iuser{{{author}}}}}}}\n"));
    }
    def(&mut out, "ubsupervisor", get("supervisor"));
    def(&mut out, "ubmatricola", get("matricola"));
    def(&mut out, "ubkeywords", get("keywords"));
    def(&mut out, "ubabstract", get("abstract"));
    out
}

/// Scrive `o2l_meta.tex` in `workdir` se c'è `metadata.yaml`; altrimenti non fa nulla.
pub fn write_metadata(project: &Path, workdir: &Path) -> Result<()> {
    let file = project.join(METADATA_FILE);
    if !file.is_file() {
        return Ok(());
    }
    let text = fs::read_to_string(&file)
        .with_context(|| format!("impossibile leggere {}", file.display()))?;
    fs::write(workdir.join(META_TEX), metadata_tex(&parse_metadata(&text)))
        .context("impossibile scrivere i metadati del frontespizio")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_keys_and_strips_quotes() {
        let pairs = parse_metadata("# commento\nTitle: \"Tesi & co\"\nyear: 2026\n\nauthor: 'Mario'\n");
        assert_eq!(pairs[0], ("title".to_string(), "Tesi & co".to_string()));
        assert_eq!(pairs[1], ("year".to_string(), "2026".to_string()));
        assert_eq!(pairs[2], ("author".to_string(), "Mario".to_string()));
    }

    #[test]
    fn macros_are_escaped_and_author_sets_xauthors() {
        let tex = metadata_tex(&parse_metadata("title: 50% di Rust\nauthor: Mario Rossi\n"));
        assert!(tex.contains("\\gdef\\documentname{50\\% di Rust}"), "{tex}");
        assert!(tex.contains("\\gdef\\author{Mario Rossi}"), "{tex}");
        assert!(tex.contains("\\gdef\\xauthors{\\hi{\\iuser{Mario Rossi}}}"), "{tex}");
        assert!(!tex.contains("documentyear"));
    }
}
