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
    /// Radice del progetto (cartella con `main.tex`, `fonts/`, `build/`...).
    pub project_dir: PathBuf,
    /// `<project_dir>/build`: classe `.cls`, `mermaid.sty`, `node_modules`.
    pub build_dir: PathBuf,
    /// Cartella con i collegamenti simbolici alle note (`MD_SOURCE_DIR`).
    pub md_dir: PathBuf,
    /// Frammenti `.tex` generati (`CHAPTERS_DIR`).
    pub chapters_dir: PathBuf,
    /// PDF finali (`PDF_DIR`).
    pub pdf_dir: PathBuf,
    /// Sorgenti e PDF dei diagrammi Mermaid, una sottocartella per formato (`MERMAID_DIR`).
    pub mermaid_dir: PathBuf,
    /// Cache della build incrementale: manifest e cartelle di lavoro LaTeX (`CACHE_DIR`).
    pub cache_dir: PathBuf,
    /// Font (`FONTS_DIR`).
    pub fonts_dir: PathBuf,
    /// Immagini (`IMAGES_DIR`).
    pub images_dir: PathBuf,
    /// File della copertina (`SOURCES_DIR`).
    pub sources_dir: PathBuf,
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

        Ok(Config {
            build_dir: project_dir.join("build"),
            md_dir: path("MD_SOURCE_DIR", "chapters_md"),
            chapters_dir: path("CHAPTERS_DIR", "chapters"),
            pdf_dir: path("PDF_DIR", "pdf"),
            mermaid_dir: path("MERMAID_DIR", "mermaid"),
            cache_dir: path("CACHE_DIR", ".o2l-cache"),
            fonts_dir: path("FONTS_DIR", "fonts"),
            images_dir: path("IMAGES_DIR", "Images"),
            sources_dir: path("SOURCES_DIR", "sources"),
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
