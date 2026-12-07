//! Compilazione del documento (porting di `build.sh`, ora incrementale).
//!
//! 1. collegamenti simbolici alle note Obsidian in `MD_SOURCE_DIR`
//! 2. conversione delle sole note cambiate in capitoli `.tex`
//! 3. dipendenze Node (`mermaid-cli`) se mancano
//! 4. LuaLaTeX per ogni formato, nella sua cartella di lavoro, con tante
//!    passate quante servono perché indice e riferimenti si stabilizzino;
//!    se nessun input è cambiato il formato viene saltato

use std::{collections::BTreeSet, fs, time::Duration};

use anyhow::{anyhow, bail, Context, Result};
use tracing::info;

use crate::{
    cache::{latex_fingerprint, Manifest},
    config::Config,
    convert::{ConvertOptions, Converter, NotesFailed},
};

/// Formati noti, nell'ordine di presentazione.
pub const KNOWN_FORMATS: [&str; 4] = ["A4", "Print2Up", "B5J", "Screen"];

/// Formati generati senza argomenti (come nel progetto originale; gli altri su richiesta).
pub const DEFAULT_FORMATS: [&str; 2] = ["A4", "Screen"];

mod figures;
mod latex;
mod mermaid;
mod vault;

use figures::prepare_images;
use latex::compile_format;
pub use mermaid::mermaid_format_dir;
use mermaid::prepare_mermaid;
pub use vault::link_notes;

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

    prepare_images(cfg)?;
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
