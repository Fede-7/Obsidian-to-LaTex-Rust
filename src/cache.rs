//! Cache della build incrementale.
//!
//! Il manifest (`<CACHE_DIR>/manifest.json`) ricorda, per ogni capitolo
//! convertito, l'impronta SHA-256 della nota (più versione del programma,
//! template e di Pandoc) e, per ogni formato, l'impronta degli input LaTeX
//! dell'ultima compilazione riuscita. Se l'impronta non cambia, il lavoro
//! viene saltato. Un manifest illeggibile, di un altro formato o scritto da
//! un'altra versione viene scartato: si ricomincia da zero, mai si usa una
//! cache dubbia.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{debug, warn};
use walkdir::WalkDir;

use crate::config::Config;

/// Versione del formato del manifest: cambiarla invalida tutte le cache esistenti.
pub const MANIFEST_FORMAT: u32 = 1;

/// Da incrementare quando cambia l'output della conversione (filtro, post-processing)
/// senza che cambi la versione del pacchetto.
pub const CONVERSION_REVISION: u32 = 1;

/// SHA-256 esadecimale della concatenazione delle parti, separate da un byte nullo.
pub fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
        hasher.update([0u8]);
    }
    hex(&hasher.finalize())
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterEntry {
    /// Impronta di configurazione + nota (dopo la pre-elaborazione).
    pub hash: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub tool: String,
    /// File `.tex` generato -> voce del capitolo.
    #[serde(default)]
    pub chapters: BTreeMap<String, ChapterEntry>,
    /// Formato (`A4`, ...) -> impronta degli input LaTeX dell'ultima build riuscita.
    #[serde(default)]
    pub builds: BTreeMap<String, String>,
}

impl Default for Manifest {
    fn default() -> Self {
        Manifest {
            format: MANIFEST_FORMAT,
            tool: env!("CARGO_PKG_VERSION").to_string(),
            chapters: BTreeMap::new(),
            builds: BTreeMap::new(),
        }
    }
}

impl Manifest {
    pub fn path(cfg: &Config) -> PathBuf {
        cfg.cache_dir.join("manifest.json")
    }

    /// Carica il manifest; se manca o non è valido per questa versione, ne restituisce uno vuoto.
    pub fn load(path: &Path) -> Manifest {
        let Ok(text) = fs::read_to_string(path) else {
            return Manifest::default();
        };
        match serde_json::from_str::<Manifest>(&text) {
            Ok(m) if m.format == MANIFEST_FORMAT && m.tool == env!("CARGO_PKG_VERSION") => m,
            Ok(m) => {
                debug!(
                    "cache scartata: formato {} / versione {} diversi da quelli attuali",
                    m.format, m.tool
                );
                Manifest::default()
            }
            Err(e) => {
                warn!("cache illeggibile ({}): la ricreo", e);
                Manifest::default()
            }
        }
    }

    /// Scrittura atomica (file temporaneo + rinomina).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(
            &tmp,
            serde_json::to_vec_pretty(self).expect("serializzazione"),
        )?;
        fs::rename(&tmp, path)
    }
}

// ============================================================
//  Impronta degli input LaTeX
// ============================================================

/// Estensioni dei file LaTeX nella radice del progetto che entrano nell'impronta.
const ROOT_EXTENSIONS: [&str; 5] = ["tex", "sty", "cls", "bib", "cfg"];

fn add_tree(hasher: &mut Sha256, root: &Path, recursive: bool, only_ext: Option<&[&str]>) {
    if !root.exists() {
        hasher.update(b"assente");
        return;
    }
    let mut walker = WalkDir::new(root).follow_links(true).sort_by_file_name();
    if !recursive {
        walker = walker.max_depth(1);
    }
    for entry in walker.into_iter().filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if let Some(exts) = only_ext {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !exts.contains(&ext) {
                continue;
            }
        }
        let Ok(meta) = entry.metadata() else { continue };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        hasher.update(
            path.strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .as_bytes(),
        );
        hasher.update(meta.len().to_le_bytes());
        hasher.update(mtime.to_le_bytes());
        hasher.update([0u8]);
    }
}

/// Impronta di tutto ciò che influenza il PDF di un formato: file LaTeX, classe
/// e pacchetti in `build/`, capitoli generati, immagini, font, copertina,
/// opzioni di carta e percorsi configurati.
///
/// Usa nome, dimensione e data di modifica dei file (non il contenuto) per
/// restare veloce anche con molte immagini; `--force` ignora l'impronta.
pub fn latex_fingerprint(cfg: &Config, fmt: &str, paper: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [
        env!("CARGO_PKG_VERSION"),
        fmt,
        paper,
        &cfg.main_tex,
        &cfg.fonts_dir.to_string_lossy(),
        &cfg.images_dir.to_string_lossy(),
        &cfg.sources_dir.to_string_lossy(),
    ] {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    add_tree(&mut hasher, &cfg.project_dir, false, Some(&ROOT_EXTENSIONS));
    add_tree(&mut hasher, &cfg.build_dir, false, None);
    add_tree(&mut hasher, &cfg.chapters_dir, false, None);
    add_tree(&mut hasher, &cfg.images_dir, true, None);
    add_tree(&mut hasher, &cfg.sources_dir, true, None);
    add_tree(&mut hasher, &cfg.fonts_dir, true, None);
    hex(&hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_deterministic_and_separates_parts() {
        assert_eq!(sha256_hex(&[b"abc"]).len(), 64);
        assert_ne!(sha256_hex(&[b"ab", b"c"]), sha256_hex(&[b"abc"]));
        assert_eq!(sha256_hex(&[b"x"]), sha256_hex(&[b"x"]));
    }

    #[test]
    fn manifest_roundtrip_and_invalidation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/manifest.json");

        // assente -> vuoto
        assert!(Manifest::load(&path).chapters.is_empty());

        let mut m = Manifest::default();
        m.chapters
            .insert("a.tex".into(), ChapterEntry { hash: "h".into() });
        m.builds.insert("A4".into(), "fp".into());
        m.save(&path).unwrap();
        let back = Manifest::load(&path);
        assert_eq!(back.chapters["a.tex"].hash, "h");
        assert_eq!(back.builds["A4"], "fp");

        // versione del programma diversa -> scartato
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace(env!("CARGO_PKG_VERSION"), "0.0.0-old");
        fs::write(&path, text).unwrap();
        assert!(Manifest::load(&path).chapters.is_empty());

        // formato diverso -> scartato
        let mut m = Manifest {
            format: MANIFEST_FORMAT + 1,
            ..Manifest::default()
        };
        m.chapters
            .insert("a.tex".into(), ChapterEntry { hash: "h".into() });
        m.save(&path).unwrap();
        assert!(Manifest::load(&path).chapters.is_empty());

        // file corrotto -> vuoto, senza panico
        fs::write(&path, "{non json").unwrap();
        assert!(Manifest::load(&path).chapters.is_empty());
    }

    #[test]
    fn fingerprint_tracks_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for sub in ["build", "chapters", "Images", "fonts", "sources"] {
            fs::create_dir_all(root.join(sub)).unwrap();
        }
        fs::write(root.join("main.tex"), "x").unwrap();
        fs::write(root.join("chapters/a.tex"), "uno").unwrap();
        let cfg = Config::load(root, false).unwrap();

        let base = latex_fingerprint(&cfg, "A4", "a4paper");
        assert_eq!(
            base,
            latex_fingerprint(&cfg, "A4", "a4paper"),
            "deterministica"
        );
        assert_ne!(
            base,
            latex_fingerprint(&cfg, "Screen", "a4paper"),
            "formato"
        );
        assert_ne!(base, latex_fingerprint(&cfg, "A4", "a5paper"), "carta");

        // un capitolo cambia (dimensione diversa)
        fs::write(root.join("chapters/a.tex"), "uno due").unwrap();
        let changed = latex_fingerprint(&cfg, "A4", "a4paper");
        assert_ne!(base, changed, "capitolo modificato");

        // nuova immagine
        fs::write(root.join("Images/i.png"), "p").unwrap();
        assert_ne!(
            changed,
            latex_fingerprint(&cfg, "A4", "a4paper"),
            "immagine aggiunta"
        );

        // un file non LaTeX nella radice non conta
        let before = latex_fingerprint(&cfg, "A4", "a4paper");
        fs::write(root.join("note.txt"), "ignorato").unwrap();
        assert_eq!(before, latex_fingerprint(&cfg, "A4", "a4paper"));
    }
}
