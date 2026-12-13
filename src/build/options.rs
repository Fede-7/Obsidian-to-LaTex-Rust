//! Opzioni di `o2l build` e formati di uscita.

use std::{collections::BTreeSet, time::Duration};

use anyhow::{bail, Result};

use crate::convert::ConvertOptions;

/// Formati noti, nell'ordine di presentazione.
pub const KNOWN_FORMATS: [&str; 4] = ["A4", "Print2Up", "B5J", "Screen"];

/// Formati generati senza argomenti (come nel progetto originale; gli altri su richiesta).
pub const DEFAULT_FORMATS: [&str; 2] = ["A4", "Screen"];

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
    /// Versione di lavoro: numeri di riga e filigrana "BOZZA"; PDF `-bozza`.
    pub draft: bool,
    /// Include tutti i capitoli di `chapters/` invece dell'elenco di `main.tex`.
    pub auto_chapters: bool,
    /// Note da includere (nomi senza `.md`); se non vuoto la build è parziale
    /// e include solo questi capitoli.
    pub select: Vec<String>,
}

impl Default for BuildOptions {
    fn default() -> Self {
        BuildOptions {
            formats: Vec::new(),
            convert: ConvertOptions::default(),
            timeout: Duration::from_secs(600),
            force: false,
            draft: false,
            auto_chapters: false,
            select: Vec::new(),
        }
    }
}

/// Nome del PDF (senza estensione) di un formato, con il suffisso della bozza.
pub fn output_name(format: &str, draft: bool) -> String {
    if draft {
        format!("main-{format}-bozza")
    } else {
        format!("main-{format}")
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
}
