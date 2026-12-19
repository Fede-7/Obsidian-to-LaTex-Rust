//! Dati del frontespizio da `metadata.yaml` (nella radice del progetto).
//!
//! Si legge YAML vero: valori su una riga, virgolette, numeri, blocchi
//! multilinea (`abstract: |`) e liste (più relatori, più parole chiave).
//! Una lista diventa valori separati da virgola; i ritorni a capo diventano
//! spazi. Se il YAML non è valido si ripiega sul vecchio formato a riga
//! singola `chiave: valore`, così i file esistenti continuano a funzionare.
//! Le chiavi diventano macro LaTeX in `o2l_meta.tex`, caricato da `main.tex`
//! dopo i valori di default: `title`, `year`, `university`, `uniname`, `author`,
//! `supervisor`, `matricola`, `keywords`, `abstract`.

use std::{fs, path::Path};

use anyhow::{Context, Result};
use yaml_rust2::{Yaml, YamlLoader};

use crate::text::escape_latex;

/// File generato nella cartella di lavoro e caricato da `main.tex`.
pub const META_TEX: &str = "o2l_meta.tex";
/// File dei metadati nella radice del progetto.
pub const METADATA_FILE: &str = "metadata.yaml";

/// Coppie `(chiave, valore)` in ordine, con chiavi in minuscolo.
pub fn parse_metadata(text: &str) -> Vec<(String, String)> {
    match YamlLoader::load_from_str(text) {
        Ok(docs) => match docs.first() {
            Some(Yaml::Hash(map)) => map
                .iter()
                .filter_map(|(k, v)| Some((scalar(k)?.to_lowercase(), value(v)?)))
                .collect(),
            _ => Vec::new(),
        },
        Err(_) => parse_flat(text),
    }
}

/// Valore YAML come testo; `None` per null e mappe.
fn scalar(y: &Yaml) -> Option<String> {
    match y {
        Yaml::String(s) => Some(s.trim().to_string()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Real(r) => Some(r.clone()),
        Yaml::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Valore YAML come testo su una riga: liste unite da virgole, a capo in spazi.
fn value(y: &Yaml) -> Option<String> {
    let text = match y {
        Yaml::Array(items) => items
            .iter()
            .filter_map(scalar)
            .collect::<Vec<_>>()
            .join(", "),
        other => scalar(other)?,
    };
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Vecchio formato: una coppia `chiave: valore` per riga, virgolette rimosse.
fn parse_flat(text: &str) -> Vec<(String, String)> {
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
        out.push_str(&format!(
            "\\gdef\\xauthors{{\\hi{{\\iuser{{{author}}}}}}}\n"
        ));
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
        let pairs =
            parse_metadata("# commento\nTitle: \"Tesi & co\"\nyear: 2026\n\nauthor: 'Mario'\n");
        assert_eq!(pairs[0], ("title".to_string(), "Tesi & co".to_string()));
        assert_eq!(pairs[1], ("year".to_string(), "2026".to_string()));
        assert_eq!(pairs[2], ("author".to_string(), "Mario".to_string()));
    }

    #[test]
    fn yaml_lists_numbers_and_multiline_abstract() {
        let text = "title: \"Tesi: parte 2\"\nyear: 2026\nsupervisor:\n  - Prof. Uno\n  - Prof. Due\nkeywords: [Rust, LaTeX]\nabstract: |\n  Prima riga\n  seconda riga\n\n  terza\n";
        let pairs = parse_metadata(text);
        let get = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("title"), Some("Tesi: parte 2"));
        assert_eq!(get("year"), Some("2026"));
        assert_eq!(get("supervisor"), Some("Prof. Uno, Prof. Due"));
        assert_eq!(get("keywords"), Some("Rust, LaTeX"));
        assert_eq!(get("abstract"), Some("Prima riga seconda riga terza"));
    }

    #[test]
    fn invalid_yaml_falls_back_to_one_line_pairs() {
        let pairs = parse_metadata("title: a: b: c\n[non chiuso\nauthor: 'Mario'\n");
        assert!(
            pairs.contains(&("author".to_string(), "Mario".to_string())),
            "{pairs:?}"
        );
    }

    #[test]
    fn macros_are_escaped_and_author_sets_xauthors() {
        let tex = metadata_tex(&parse_metadata("title: 50% di Rust\nauthor: Mario Rossi\n"));
        assert!(tex.contains("\\gdef\\documentname{50\\% di Rust}"), "{tex}");
        assert!(tex.contains("\\gdef\\author{Mario Rossi}"), "{tex}");
        assert!(
            tex.contains("\\gdef\\xauthors{\\hi{\\iuser{Mario Rossi}}}"),
            "{tex}"
        );
        assert!(!tex.contains("documentyear"));
    }
}
