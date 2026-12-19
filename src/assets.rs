//! Immagini citate dalle note ma conservate nella vault (per esempio in
//! `assets/<Nota>/`), non in `IMAGES_DIR`.
//!
//! Obsidian salva gli allegati accanto alle note o in una cartella `assets`
//! della vault, mentre LaTeX cerca solo in `IMAGES_DIR`: qui le immagini
//! richieste vengono copiate in `IMAGES_DIR` (convertendo i WebP in PNG veri).

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use walkdir::WalkDir;

use crate::images::{convert_webp_bytes, is_webp};

/// Indice dei file immagine della vault: nome (anche minuscolo) -> percorso.
pub struct VaultImages {
    exact: HashMap<String, PathBuf>,
    lower: HashMap<String, PathBuf>,
}

impl VaultImages {
    /// Scansiona ricorsivamente la vault (collegamenti simbolici inclusi).
    pub fn scan(vault: &Path) -> Result<Self> {
        let mut exact = HashMap::new();
        let mut lower = HashMap::new();
        if !vault.is_dir() {
            return Ok(Self { exact, lower });
        }
        for entry in WalkDir::new(vault)
            .follow_links(true)
            .sort_by_file_name()
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            lower
                .entry(name.to_lowercase())
                .or_insert_with(|| entry.path().to_path_buf());
            exact
                .entry(name)
                .or_insert_with(|| entry.path().to_path_buf());
        }
        Ok(Self { exact, lower })
    }

    fn get(&self, name: &str) -> Option<&PathBuf> {
        self.exact
            .get(name)
            .or_else(|| self.lower.get(&name.to_lowercase()))
    }

    /// Sorgente nella vault per `name`; un riferimento `.png` può nascere da
    /// un `.webp` (il filtro riscrive l'estensione).
    pub fn resolve(&self, name: &str) -> Option<(PathBuf, bool)> {
        if let Some(p) = self.get(name) {
            return Some((p.clone(), false));
        }
        if let Some(stem) = name.strip_suffix(".png") {
            if let Some(p) = self.get(&format!("{stem}.webp")) {
                return Some((p.clone(), true));
            }
        }
        None
    }
}

/// Copia in `images_dir` le immagini `names` trovate nella vault, convertendo
/// in PNG veri i WebP (anche `.png` mascherati). Restituisce i nomi mancanti
/// anche nella vault. Un file già presente con lo stesso contenuto non si tocca.
pub fn materialize(images_dir: &Path, names: &[String], vault: &Path) -> Result<Vec<String>> {
    let index = VaultImages::scan(vault)?;
    fs::create_dir_all(images_dir)
        .with_context(|| format!("impossibile creare {}", images_dir.display()))?;
    let mut missing = Vec::new();
    for name in names {
        let Some((source, _)) = index.resolve(name) else {
            missing.push(name.clone());
            continue;
        };
        let bytes = fs::read(&source)
            .with_context(|| format!("impossibile leggere {}", source.display()))?;
        let webp = is_webp(&bytes);
        let dest_name = if webp {
            let stem = Path::new(name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(name);
            format!("{stem}.png")
        } else {
            name.clone()
        };
        let dest = images_dir.join(&dest_name);
        let out = if webp {
            convert_webp_bytes(&bytes)?
        } else {
            bytes.clone()
        };
        if fs::read(&dest).ok().as_deref() != Some(out.as_slice()) {
            fs::write(&dest, &out)
                .with_context(|| format!("impossibile scrivere {}", dest.display()))?;
        }
        // un'immagine `.webp` richiesta come tale (export HTML/EPUB): copia anche l'originale
        if webp && name.ends_with(".webp") {
            let orig = images_dir.join(name);
            if fs::read(&orig).ok().as_deref() != Some(bytes.as_slice()) {
                fs::write(&orig, &bytes)
                    .with_context(|| format!("impossibile scrivere {}", orig.display()))?;
            }
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, RgbImage};

    fn fake_png(path: &Path) {
        let img = RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3]));
        img.save_with_format(path, ImageFormat::Png).unwrap();
    }

    fn webp_bytes() -> Vec<u8> {
        let img = RgbImage::from_pixel(2, 2, image::Rgb([4, 5, 6]));
        let mut cur = std::io::Cursor::new(Vec::new());
        img.write_to(&mut cur, ImageFormat::WebP).unwrap();
        cur.into_inner()
    }

    #[test]
    fn resolves_from_assets_subfolders_and_converts_masked_webp() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        let note_assets = vault.join("assets/Lezione 1");
        let images = dir.path().join("media/images");
        fs::create_dir_all(&note_assets).unwrap();
        fake_png(&note_assets.join("vera.png"));
        fs::write(note_assets.join("mascherata.png"), webp_bytes()).unwrap();
        fs::write(note_assets.join("animata.webp"), webp_bytes()).unwrap();

        let names = vec![
            "vera.png".to_string(),
            "mascherata.png".to_string(),
            "animata.png".to_string(),
            "assente.png".to_string(),
        ];
        let missing = materialize(&images, &names, &vault).unwrap();
        assert_eq!(missing, vec!["assente.png"]);
        for f in ["vera.png", "mascherata.png", "animata.png"] {
            let bytes = fs::read(images.join(f)).unwrap();
            assert!(!is_webp(&bytes), "{f} deve essere un PNG vero");
        }
    }
}
