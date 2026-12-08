//! Configurazione del progetto: lettura di `.env` e risoluzione dei path.
//!
//! Le variabili seguono la stessa logica di `${VAR:-default}` degli script
//! bash originali: vale il valore del file `.env`, altrimenti quello
//! dell'ambiente, altrimenti il default; un valore vuoto conta come assente.

use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, Context, Result};

#[derive(Debug, Clone)]
pub struct Config {
    /// Radice del progetto (cartella con `main.tex`, `chapters/`, `media/`...).
    pub project_dir: PathBuf,
    /// Risorse LaTeX del progetto (`ASSETS_DIR`, default `src/latex`): classe,
    /// template, `mermaid.sty`, `node_modules`. Non vanno modificate.
    pub assets_dir: PathBuf,
    /// Cartella con i collegamenti simbolici alle note (`MD_SOURCE_DIR`).
    pub md_dir: PathBuf,
    /// Frammenti `.tex` generati (`CHAPTERS_DIR`).
    pub chapters_dir: PathBuf,
    /// PDF finali (`PDF_DIR`).
    pub pdf_dir: PathBuf,
    /// Sorgenti e PDF dei diagrammi Mermaid generati, una sottocartella per formato
    /// (`MERMAID_DIR`, default nascosta `.o2l-cache/mermaid`).
    pub mermaid_dir: PathBuf,
    /// Cache della build incrementale: manifest e cartelle di lavoro LaTeX (`CACHE_DIR`).
    pub cache_dir: PathBuf,
    /// Font (`FONTS_DIR`, default `src/fonts`).
    pub fonts_dir: PathBuf,
    /// Immagini inserite nel markdown (`IMAGES_DIR`, default `media/images`).
    pub images_dir: PathBuf,
    /// Logo e background della copertina (`COVER_DIR`, default `media/cover`).
    pub cover_dir: PathBuf,
    /// File LaTeX principale (`MAIN_TEX`).
    pub main_tex: String,
    obsidian_notes: Option<String>,
}

impl Config {
    /// Carica la configurazione. Se `require_env` è vero il file `.env` deve esistere.
    pub fn load(project_dir: &Path, require_env: bool) -> Result<Self> {
        let project_dir = project_dir.canonicalize().with_context(|| {
            format!(
                "cartella di progetto non trovata: {}",
                project_dir.display()
            )
        })?;

        let env_file = project_dir.join(".env");
        let mut vars = HashMap::new();
        if env_file.is_file() {
            let iter = dotenvy::from_path_iter(&env_file)
                .with_context(|| format!("impossibile leggere {}", env_file.display()))?;
            for item in iter {
                let (k, v) =
                    item.with_context(|| format!("riga non valida in {}", env_file.display()))?;
                vars.insert(k, v);
            }
        } else if require_env {
            return Err(anyhow!(
                "{} non trovato: copia .env_example in .env e impostalo",
                env_file.display()
            ));
        }

        let get = |key: &str| -> Option<String> {
            vars.get(key)
                .filter(|v| !v.is_empty())
                .cloned()
                .or_else(|| env::var(key).ok().filter(|v| !v.is_empty()))
        };
        let path = |key: &str, default: &str| -> PathBuf {
            resolve_path(
                &project_dir,
                &get(key).unwrap_or_else(|| default.to_string()),
            )
        };

        // Una variabile che punta a una cartella inesistente (per esempio dopo lo
        // spostamento dei file) ricade sul nuovo default, con un avviso.
        let or_default = |key: &str, default: &str| -> PathBuf {
            let p = path(key, default);
            let fallback = resolve_path(&project_dir, default);
            if get(key).is_some() && !p.is_dir() && fallback.is_dir() {
                eprintln!(
                    "avviso: {key} punta a {}, che non esiste: uso {default}",
                    p.display()
                );
                return fallback;
            }
            p
        };
        // SOURCES_DIR è il nome vecchio di COVER_DIR: se COVER_DIR non è impostata e
        // SOURCES_DIR punta a una cartella esistente, la si usa con un avviso.
        let cover = match (get("COVER_DIR"), get("SOURCES_DIR")) {
            (None, Some(old)) if resolve_path(&project_dir, &old).is_dir() => {
                eprintln!("avviso: SOURCES_DIR è deprecata, usa COVER_DIR nel file .env");
                resolve_path(&project_dir, &old)
            }
            _ => or_default("COVER_DIR", "media/cover"),
        };

        Ok(Config {
            assets_dir: path("ASSETS_DIR", "src/latex"),
            md_dir: path("MD_SOURCE_DIR", ".o2l-cache/md"),
            chapters_dir: path("CHAPTERS_DIR", "chapters"),
            pdf_dir: path("PDF_DIR", "pdf"),
            mermaid_dir: path("MERMAID_DIR", ".o2l-cache/mermaid"),
            cache_dir: path("CACHE_DIR", ".o2l-cache"),
            fonts_dir: path("FONTS_DIR", "src/fonts"),
            images_dir: or_default("IMAGES_DIR", "media/images"),
            cover_dir: cover,
            main_tex: get("MAIN_TEX").unwrap_or_else(|| "main.tex".to_string()),
            obsidian_notes: get("OBSIDIAN_NOTES_DIR"),
            project_dir,
        })
    }

    /// Cartella delle note Obsidian; errore se `OBSIDIAN_NOTES_DIR` non è impostata.
    pub fn obsidian_dir(&self) -> Result<PathBuf> {
        let value = self
            .obsidian_notes
            .as_deref()
            .ok_or_else(|| anyhow!("OBSIDIAN_NOTES_DIR non impostata in .env"))?;
        Ok(resolve_path(&self.project_dir, value))
    }
}

/// Path assoluti invariati, relativi riferiti alla radice del progetto.
pub fn resolve_path(project_dir: &Path, value: &str) -> PathBuf {
    let p = Path::new(value);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        project_dir.join(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_absolute() {
        let base = Path::new("/proj");
        assert_eq!(
            resolve_path(base, "chapters"),
            PathBuf::from("/proj/chapters")
        );
        assert_eq!(resolve_path(base, "/abs/x"), PathBuf::from("/abs/x"));
    }
}
