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
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{debug, warn};
use walkdir::WalkDir;

use crate::config::Config;

/// Versione del formato del manifest: cambiarla invalida tutte le cache esistenti.
pub const MANIFEST_FORMAT: u32 = 2;

/// Da incrementare quando cambia l'output della conversione (filtro, post-processing)
/// senza che cambi la versione del pacchetto.
/// Da incrementare quando cambia il modo di convertire (filtro, opzioni Pandoc):
/// invalida le note già convertite. Versione 2: riferimenti @fig/@tab/@eq come Cite,
/// --biblatex solo con citazioni. Versione 3: spazi nelle didascalie delle figure.
/// Versione 4: riferimenti @sec:.
pub const CONVERSION_REVISION: u32 = 4;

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
    /// Hash del contenuto dei file di input LaTeX, riusato finché dimensione e data non cambiano.
    #[serde(default)]
    pub files: Memo,
}

impl Default for Manifest {
    fn default() -> Self {
        Manifest {
            format: MANIFEST_FORMAT,
            tool: env!("CARGO_PKG_VERSION").to_string(),
            chapters: BTreeMap::new(),
            builds: BTreeMap::new(),
            files: Memo::new(),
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

/// Hash del contenuto di un file, con i dati che permettono di riusarlo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMemo {
    pub size: u64,
    pub mtime_ns: u128,
    pub sha: String,
}

/// Percorso del file -> ultimo hash calcolato.
pub type Memo = BTreeMap<String, FileMemo>;

/// Estensioni dei file LaTeX nella radice del progetto che entrano nell'impronta.
const ROOT_EXTENSIONS: [&str; 5] = ["tex", "sty", "cls", "bib", "cfg"];

/// Un file modificato da meno di così potrebbe cambiare ancora senza cambiare data
/// (le date hanno una granularità): in quel caso l'hash si ricalcola sempre.
const RACY_WINDOW_NS: u128 = 2_000_000_000;

fn mtime_ns(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher)?;
    Ok(hex(&hasher.finalize()))
}

/// Hash del contenuto di `path`: riusa quello memorizzato se dimensione e data
/// di modifica non sono cambiate (e il file non è stato toccato da pochi istanti).
fn content_hash(
    path: &Path,
    meta: &fs::Metadata,
    memo: &mut Memo,
    seen: &mut BTreeSet<String>,
) -> Option<String> {
    let key = path.to_string_lossy().into_owned();
    let size = meta.len();
    let mtime = meta.modified().ok().map(mtime_ns).unwrap_or(0);
    seen.insert(key.clone());

    let recent = mtime_ns(SystemTime::now()).saturating_sub(mtime) < RACY_WINDOW_NS;
    if !recent {
        if let Some(entry) = memo.get(&key) {
            if entry.size == size && entry.mtime_ns == mtime {
                return Some(entry.sha.clone());
            }
        }
    }
    let sha = hash_file(path).ok()?;
    memo.insert(
        key,
        FileMemo {
            size,
            mtime_ns: mtime,
            sha: sha.clone(),
        },
    );
    Some(sha)
}

fn add_tree(
    hasher: &mut Sha256,
    root: &Path,
    recursive: bool,
    only_ext: Option<&[&str]>,
    memo: &mut Memo,
    seen: &mut BTreeSet<String>,
) {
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
        let Some(sha) = content_hash(path, &meta, memo, seen) else {
            continue;
        };
        hasher.update(
            path.strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .as_bytes(),
        );
        hasher.update([0u8]);
        hasher.update(sha.as_bytes());
        hasher.update([0u8]);
    }
}

/// Impronta di tutto ciò che influenza il PDF di un formato: file LaTeX, classe
/// e pacchetti in `src/latex/`, capitoli generati, immagini, font, copertina,
/// opzioni di carta e percorsi configurati.
///
/// Conta il **contenuto** dei file: un `touch`, una copia o un `git checkout`
/// che non cambiano i byte non invalidano il PDF. Per restare veloce con molte
/// immagini l'hash di ogni file è memorizzato in `memo` (del manifest) e
/// ricalcolato solo se cambiano dimensione o data di modifica; le voci di file
/// non più presenti vengono eliminate.
pub fn latex_fingerprint(
    cfg: &Config,
    fmt: &str,
    paper: &str,
    main: &str,
    memo: &mut Memo,
) -> String {
    let mut hasher = Sha256::new();
    for part in [
        env!("CARGO_PKG_VERSION"),
        fmt,
        paper,
        main,
        &cfg.fonts_dir.to_string_lossy(),
        &cfg.images_dir.to_string_lossy(),
        &cfg.cover_dir.to_string_lossy(),
    ] {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    let mut seen = BTreeSet::new();
    add_tree(
        &mut hasher,
        &cfg.project_dir,
        false,
        Some(&ROOT_EXTENSIONS),
        memo,
        &mut seen,
    );
    add_tree(&mut hasher, &cfg.assets_dir, false, None, memo, &mut seen);
    add_tree(&mut hasher, &cfg.chapters_dir, false, None, memo, &mut seen);
    add_tree(&mut hasher, &cfg.images_dir, true, None, memo, &mut seen);
    add_tree(&mut hasher, &cfg.cover_dir, true, None, memo, &mut seen);
    add_tree(&mut hasher, &cfg.fonts_dir, true, None, memo, &mut seen);
    memo.retain(|key, _| seen.contains(key));
    // l'ordine dei capitoli cambia il main generato: entra nell'impronta
    if let Ok(order) = fs::read(cfg.project_dir.join("order.txt")) {
        hasher.update(b"order.txt");
        hasher.update(&order);
    }
    // l'elenco delle abbreviazioni dipende da acronyms.txt
    if let Ok(acr) = fs::read(cfg.project_dir.join("acronyms.txt")) {
        hasher.update(b"acronyms.txt");
        hasher.update(&acr);
    }
    // il frontespizio dipende da metadata.yaml
    if let Ok(meta) = fs::read(cfg.project_dir.join("metadata.yaml")) {
        hasher.update(b"metadata.yaml");
        hasher.update(&meta);
    }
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

    fn project() -> (tempfile::TempDir, Config) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for sub in [
            "src/latex",
            "chapters",
            "media/images",
            "src/fonts",
            "media/cover",
        ] {
            fs::create_dir_all(root.join(sub)).unwrap();
        }
        fs::write(root.join("main.tex"), "x").unwrap();
        fs::write(root.join("chapters/a.tex"), "uno").unwrap();
        let cfg = Config::load(root, false).unwrap();
        (dir, cfg)
    }

    fn set_mtime(path: &Path, seconds_ago: u64) {
        let when = SystemTime::now() - std::time::Duration::from_secs(seconds_ago);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }

    #[test]
    fn fingerprint_tracks_inputs() {
        let (dir, cfg) = project();
        let root = dir.path();
        let mut memo = Memo::new();
        let mut fp =
            |fmt: &str, paper: &str| latex_fingerprint(&cfg, fmt, paper, &cfg.main_tex, &mut memo);

        let base = fp("A4", "a4paper");
        assert_eq!(base, fp("A4", "a4paper"), "deterministica");
        assert_ne!(base, fp("Screen", "a4paper"), "formato");
        assert_ne!(base, fp("A4", "a5paper"), "carta");

        // un capitolo cambia (stessa dimensione, contenuto diverso)
        fs::write(root.join("chapters/a.tex"), "due").unwrap();
        let changed = fp("A4", "a4paper");
        assert_ne!(base, changed, "capitolo modificato");

        // nuova immagine
        fs::write(root.join("media/images/i.png"), "p").unwrap();
        let with_image = fp("A4", "a4paper");
        assert_ne!(changed, with_image, "immagine aggiunta");

        // un file non LaTeX nella radice non conta
        fs::write(root.join("note.txt"), "ignorato").unwrap();
        assert_eq!(with_image, fp("A4", "a4paper"));
    }

    #[test]
    fn touching_a_file_without_changing_its_content_keeps_the_fingerprint() {
        let (dir, cfg) = project();
        let root = dir.path();
        fs::write(root.join("media/images/i.png"), "contenuto").unwrap();
        let mut memo = Memo::new();

        let before = latex_fingerprint(&cfg, "A4", "a4paper", &cfg.main_tex, &mut memo);
        for file in ["media/images/i.png", "chapters/a.tex", "main.tex"] {
            set_mtime(&root.join(file), 3600); // stesso contenuto, data diversa
        }
        assert_eq!(
            before,
            latex_fingerprint(&cfg, "A4", "a4paper", &cfg.main_tex, &mut memo)
        );

        // ...e un cambio di contenuto con la stessa dimensione si nota comunque
        fs::write(root.join("media/images/i.png"), "CONTENUTO").unwrap();
        set_mtime(&root.join("media/images/i.png"), 7200);
        assert_ne!(
            before,
            latex_fingerprint(&cfg, "A4", "a4paper", &cfg.main_tex, &mut memo)
        );
    }

    #[test]
    fn memo_is_reused_for_old_unchanged_files_and_pruned() {
        let (dir, cfg) = project();
        let root = dir.path();
        fs::write(root.join("media/images/i.png"), "p").unwrap();
        set_mtime(&root.join("media/images/i.png"), 3600);
        let mut memo = Memo::new();
        latex_fingerprint(&cfg, "A4", "a4paper", &cfg.main_tex, &mut memo);
        let key = root
            .join("media/images/i.png")
            .to_string_lossy()
            .into_owned();
        assert_eq!(memo[&key].size, 1);

        // finto hash memorizzato: se dimensione e data coincidono viene riusato, non ricalcolato
        memo.get_mut(&key).unwrap().sha = "memorizzato".into();
        latex_fingerprint(&cfg, "A4", "a4paper", &cfg.main_tex, &mut memo);
        assert_eq!(memo[&key].sha, "memorizzato");

        // un file appena modificato non si fida del memo (granularità delle date)
        fs::write(root.join("media/images/i.png"), "q").unwrap();
        latex_fingerprint(&cfg, "A4", "a4paper", &cfg.main_tex, &mut memo);
        assert_ne!(memo[&key].sha, "memorizzato");

        // file eliminato: la voce sparisce
        fs::remove_file(root.join("media/images/i.png")).unwrap();
        latex_fingerprint(&cfg, "A4", "a4paper", &cfg.main_tex, &mut memo);
        assert!(!memo.contains_key(&key));
    }
}
