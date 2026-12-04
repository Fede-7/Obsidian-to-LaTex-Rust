//! Controllo di allineamento con il progetto originale.
//!
//! Alcuni file di `build/` (classe, template, pacchetti) e `fonts/` sono copie
//! dell'originale. `UPSTREAM.json` registra l'impronta SHA-256 di ogni copia al
//! momento dell'ultima sincronizzazione; `o2l check-sync --upstream <dir>`
//! confronta il progetto originale con queste impronte e con i file locali.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::cache::{hex, sha256_hex};

pub const FILE_NAME: &str = "UPSTREAM.json";

/// File di `build/` copiati senza modifiche dall'originale.
const BUILD_FILES: [&str; 3] = ["unina_doc_class.cls", "template.tex", "md-to-tex.template"];

#[derive(Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Upstream {
    /// Commit dell'originale a cui corrispondono le impronte (facoltativo).
    #[serde(default)]
    pub commit: String,
    /// Percorso relativo -> SHA-256.
    pub files: BTreeMap<String, String>,
}

/// File tracciati nella radice di un progetto: classe/template in `build/`, `fonts/`, `sources/`.
fn tracked(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut add = |rel: String, path: &Path| {
        if let Ok(data) = fs::read(path) {
            out.insert(rel, hex(&sha256_digest(&data)));
        }
    };
    for name in BUILD_FILES {
        add(format!("build/{name}"), &root.join("build").join(name));
    }
    for dir in ["fonts", "sources"] {
        for entry in WalkDir::new(root.join(dir))
            .sort_by_file_name()
            .into_iter()
            .flatten()
        {
            if entry.file_type().is_file() {
                let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
                add(rel.to_string_lossy().replace('\\', "/"), entry.path());
            }
        }
    }
    out
}

fn sha256_digest(data: &[u8]) -> Vec<u8> {
    // stessa funzione di cache::sha256_hex ma sul solo contenuto, in forma binaria
    use sha2::{Digest, Sha256};
    Sha256::digest(data).to_vec()
}

/// Esito del confronto.
#[derive(Debug, Default)]
pub struct SyncReport {
    /// Il file locale non coincide con l'originale.
    pub differs: Vec<String>,
    /// Presente nell'originale, assente qui.
    pub missing: Vec<String>,
    /// Presente qui (tracciato), assente nell'originale.
    pub extra: Vec<String>,
    /// L'originale è cambiato rispetto a `UPSTREAM.json` (va risincronizzato).
    pub upstream_changed: Vec<String>,
}

impl SyncReport {
    pub fn is_clean(&self) -> bool {
        self.differs.is_empty()
            && self.missing.is_empty()
            && self.extra.is_empty()
            && self.upstream_changed.is_empty()
    }
}

/// Confronta `project` con l'originale in `upstream_dir`.
pub fn check(project: &Path, upstream_dir: &Path) -> Result<SyncReport> {
    if !upstream_dir.join("build").is_dir() {
        bail!(
            "{} non sembra il progetto originale (manca build/)",
            upstream_dir.display()
        );
    }
    let theirs = tracked(upstream_dir);
    let ours = tracked(project);
    let recorded = load(project)?;

    let mut report = SyncReport::default();
    for (path, hash) in &theirs {
        match ours.get(path) {
            None => report.missing.push(path.clone()),
            Some(mine) if mine != hash => report.differs.push(path.clone()),
            _ => {}
        }
        if recorded
            .as_ref()
            .is_some_and(|r| r.files.get(path) != Some(hash))
        {
            report.upstream_changed.push(path.clone());
        }
    }
    for path in ours.keys() {
        if !theirs.contains_key(path) {
            report.extra.push(path.clone());
        }
    }
    Ok(report)
}

pub fn load(project: &Path) -> Result<Option<Upstream>> {
    let path = project.join(FILE_NAME);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    Ok(Some(serde_json::from_str(&text).with_context(|| {
        format!("{} non valido", path.display())
    })?))
}

/// Registra in `UPSTREAM.json` le impronte attuali dell'originale.
pub fn record(project: &Path, upstream_dir: &Path, commit: &str) -> Result<PathBuf> {
    let up = Upstream {
        commit: commit.to_string(),
        files: tracked(upstream_dir),
    };
    let path = project.join(FILE_NAME);
    fs::write(&path, serde_json::to_vec_pretty(&up)?)?;
    Ok(path)
}

/// Impronta complessiva (per i log).
pub fn digest(files: &BTreeMap<String, String>) -> String {
    let parts: Vec<&[u8]> = files.values().map(|v| v.as_bytes()).collect();
    sha256_hex(&parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(root: &Path, cls: &str, font: &str) {
        fs::create_dir_all(root.join("build")).unwrap();
        fs::create_dir_all(root.join("fonts")).unwrap();
        fs::write(root.join("build/unina_doc_class.cls"), cls).unwrap();
        fs::write(root.join("fonts/F.ttf"), font).unwrap();
    }

    #[test]
    fn detects_alignment_and_drift() {
        let up = tempfile::tempdir().unwrap();
        let me = tempfile::tempdir().unwrap();
        project(up.path(), "cls1", "font");
        project(me.path(), "cls1", "font");
        record(me.path(), up.path(), "abc").unwrap();
        assert!(check(me.path(), up.path()).unwrap().is_clean());

        // l'originale cambia la classe
        fs::write(up.path().join("build/unina_doc_class.cls"), "cls2").unwrap();
        let r = check(me.path(), up.path()).unwrap();
        assert_eq!(r.differs, ["build/unina_doc_class.cls"]);
        assert_eq!(r.upstream_changed, ["build/unina_doc_class.cls"]);

        // copiata: restano solo le impronte da aggiornare
        fs::copy(
            up.path().join("build/unina_doc_class.cls"),
            me.path().join("build/unina_doc_class.cls"),
        )
        .unwrap();
        let r = check(me.path(), up.path()).unwrap();
        assert!(r.differs.is_empty() && !r.upstream_changed.is_empty());
        record(me.path(), up.path(), "def").unwrap();
        assert!(check(me.path(), up.path()).unwrap().is_clean());

        // file mancante / in più
        fs::write(up.path().join("fonts/G.ttf"), "g").unwrap();
        fs::write(me.path().join("fonts/H.ttf"), "h").unwrap();
        let r = check(me.path(), up.path()).unwrap();
        assert_eq!(r.missing, ["fonts/G.ttf"]);
        assert_eq!(r.extra, ["fonts/H.ttf"]);
    }

    #[test]
    fn rejects_non_project_directory() {
        let d = tempfile::tempdir().unwrap();
        assert!(check(d.path(), d.path()).is_err());
    }
}
