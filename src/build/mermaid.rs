//! Diagrammi Mermaid: installazione di mermaid-cli, nomi dei PDF, pulizia.

use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::{anyhow, bail, Context, Result};
use md5::{Digest, Md5};
use tracing::{debug, info};

use crate::{cache::hex, config::Config, proc};

// ============================================================
//  Mermaid
// ============================================================

/// Dove trovare `mmdc`, in ordine: variabile `MMDC`, installazione locale
/// (`<assets_dir>/node_modules/.bin/mmdc`), `mmdc` nel `PATH`.
pub(crate) fn resolve_mmdc(cfg: &Config) -> Option<PathBuf> {
    resolve_mmdc_with(cfg, env::var_os("MMDC"))
}

fn resolve_mmdc_with(cfg: &Config, from_env: Option<OsString>) -> Option<PathBuf> {
    if let Some(value) = from_env.filter(|v| !v.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some(path);
        }
    }
    let local = cfg.assets_dir.join("node_modules/.bin/mmdc");
    if local.is_file() {
        return Some(local);
    }
    which::which("mmdc").ok()
}

/// Installa mermaid-cli se manca e restituisce il `PATH` per i processi LaTeX.
///
/// Se `mmdc` è già disponibile (variabile `MMDC`, installazione locale o `PATH`,
/// come nell'immagine Docker) non si esegue nessun `npm install`.
pub(super) fn prepare_mermaid(cfg: &Config, timeout: Duration) -> Result<OsString> {
    if resolve_mmdc(cfg).is_none() {
        which::which("npm").map_err(|_| {
            anyhow!(
                "mmdc e npm non trovati. Installa Node.js (>= 22.13) oppure usa l'immagine \
                 Docker (scripts/o2l-docker.sh). `o2l doctor` controlla gli strumenti."
            )
        })?;
        info!("Installo mermaid-cli (npm install)…");
        let mut cmd = Command::new("npm");
        cmd.arg("install")
            .arg("--prefix")
            .arg(&cfg.assets_dir)
            .args(["--no-audit", "--no-fund"]);
        let out = proc::run(cmd, None, Some(timeout.max(Duration::from_secs(900))))?;
        if !out.status.success() {
            bail!(
                "npm install è terminato con {}:\n{}\nSe node non parte, `o2l doctor` indica il motivo; \
                 in alternativa usa l'immagine Docker (scripts/o2l-docker.sh).",
                out.status,
                proc::tail_lines(&out.stderr_text(), 15)
            );
        }
    }

    let mmdc = resolve_mmdc(cfg).ok_or_else(|| {
        anyhow!(
            "mmdc non trovato dopo l'installazione in {}. Esegui `o2l doctor`.",
            cfg.assets_dir.display()
        )
    })?;
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = mmdc.parent() {
        dirs.push(dir.to_path_buf());
    }
    dirs.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    env::join_paths(dirs).context("PATH non valido")
}

/// MD5 esadecimale del contenuto (nome dei PDF dei diagrammi).
fn md5_hex(data: &[u8]) -> String {
    hex(&Md5::digest(data))
}

/// Cartella dei diagrammi di un formato: `<MERMAID_DIR>/<formato>`.
pub fn mermaid_format_dir(cfg: &Config, fmt: &str) -> PathBuf {
    cfg.mermaid_dir.join(fmt)
}

/// Dopo la build: elimina i PDF dei diagrammi che non corrispondono più a
/// nessun sorgente `.mmd` (diagrammi modificati o rimossi).
///
/// `mermaid.sty` nomina i PDF con l'MD5 **in maiuscolo** (`\pdf@filemdfivesum`),
/// mentre qui lo calcoliamo in minuscolo: i nomi si confrontano senza
/// distinguere maiuscole e minuscole, altrimenti si eliminerebbero tutti i PDF.
pub(super) fn prune_mermaid(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut keep = BTreeSet::new();
    let mut pdfs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        match path.extension().and_then(|e| e.to_str()) {
            Some("mmd") => {
                if let Ok(data) = fs::read(&path) {
                    keep.insert(format!("mermaid-{}.pdf", md5_hex(&data)).to_lowercase());
                }
            }
            Some("pdf") => pdfs.push(path),
            _ => {}
        }
    }
    for pdf in pdfs {
        let name = pdf.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !keep.contains(&name.to_lowercase()) {
            debug!("diagramma non più usato: {name}");
            let _ = fs::remove_file(&pdf);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mmdc_resolution_prefers_env_then_local() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::load(dir.path(), false).unwrap();
        let local = cfg.assets_dir.join("node_modules/.bin");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("mmdc"), "").unwrap();
        let custom = dir.path().join("mio-mmdc");
        std::fs::write(&custom, "").unwrap();

        assert_eq!(
            resolve_mmdc_with(&cfg, Some(custom.clone().into())),
            Some(custom)
        );
        assert_eq!(resolve_mmdc_with(&cfg, None), Some(local.join("mmdc")));
        // una variabile che punta a un file inesistente è ignorata
        assert_eq!(
            resolve_mmdc_with(&cfg, Some("/non/esiste/mmdc".into())),
            Some(local.join("mmdc"))
        );
    }

    use super::*;

    #[test]
    fn md5_matches_known_vector() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn prune_keeps_only_pdfs_of_current_sources() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::write(d.join("mermaid-0.mmd"), "graph TD; A-->B").unwrap();
        let keep = format!("mermaid-{}.pdf", md5_hex(b"graph TD; A-->B"));
        fs::write(d.join(&keep), "pdf").unwrap();
        fs::write(d.join("mermaid-deadbeef.pdf"), "vecchio").unwrap();
        prune_mermaid(d);
        assert!(d.join(&keep).exists());
        assert!(!d.join("mermaid-deadbeef.pdf").exists());
    }

    #[test]
    fn prune_keeps_uppercase_md5_names_written_by_the_latex_package() {
        // pdftexcmds (usato da mermaid.sty) scrive l'MD5 in maiuscolo
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::write(d.join("mermaid-0.mmd"), "graph TD; A-->B").unwrap();
        let upper = format!("mermaid-{}.pdf", md5_hex(b"graph TD; A-->B").to_uppercase());
        assert_ne!(
            upper,
            upper.to_lowercase(),
            "il caso di prova deve avere maiuscole"
        );
        fs::write(d.join(&upper), "pdf").unwrap();
        fs::write(d.join("mermaid-DEADBEEF.pdf"), "vecchio").unwrap();
        prune_mermaid(d);
        assert!(d.join(&upper).exists(), "il PDF in uso va conservato");
        assert!(!d.join("mermaid-DEADBEEF.pdf").exists());
    }
}
