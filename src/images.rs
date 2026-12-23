//! Conversione delle immagini `.webp` in `.png` (porting di `convert_webp_to_png.sh`).
//!
//! A differenza dello script originale non serve `ffmpeg`: la decodifica WebP
//! e la codifica PNG sono fatte dal crate `image`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, Context, Result};
use image::ImageFormat;
use walkdir::WalkDir;

fn files_with_extension(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .collect();
    files.sort();
    files
}

/// Un file `.png` che in realtà contiene WebP (`RIFF....WEBP`).
pub fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

fn is_webp_data(bytes: &[u8]) -> bool {
    is_webp(bytes)
}

/// Decodifica WebP e ricodifica come PNG vero.
pub fn convert_webp_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    webp_to_png_bytes(bytes)
}

fn webp_to_png_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory_with_format(bytes, ImageFormat::WebP)
        .context("decodifica WebP fallita")?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)
        .context("codifica PNG fallita")?;
    Ok(out.into_inner())
}

/// Converte ricorsivamente i `.webp` di `dir` (e i `.png` che sono WebP mascherati).
pub fn convert_webp_to_png(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        bail!("Directory {} non trovata", dir.display());
    }

    println!("🔄 Conversione WebP -> PNG...");
    println!("==========================================");
    println!("Cartella target: {} (incluso sottocartelle)", dir.display());
    println!();

    let mut converted = 0u32;
    let mut failed = 0u32;

    // 1. tutti i file .webp
    for file in files_with_extension(dir, "webp") {
        let output = file.with_extension("png");
        println!("⏳ Conversione: {}...", file.display());
        let result = fs::read(&file)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| webp_to_png_bytes(&bytes))
            .and_then(|png| fs::write(&output, png).map_err(Into::into));
        match result {
            Ok(()) => {
                println!(
                    "✅ {} → {}",
                    file.display(),
                    output.file_name().and_then(|n| n.to_str()).unwrap_or("")
                );
                fs::remove_file(&file)?;
                converted += 1;
            }
            Err(e) => {
                println!("❌ Errore con {}: {e:#}", file.display());
                failed += 1;
            }
        }
    }

    // 2. i file .png che sono effettivamente WebP
    for file in files_with_extension(dir, "png") {
        let Ok(bytes) = fs::read(&file) else { continue };
        if !is_webp_data(&bytes) {
            continue;
        }
        println!("⏳ Conversione: {} (WebP mascherato)...", file.display());
        let temp = file.with_extension("png.tmp");
        let result = webp_to_png_bytes(&bytes)
            .and_then(|png| fs::write(&temp, png).map_err(Into::into))
            .and_then(|()| fs::rename(&temp, &file).map_err(Into::into));
        match result {
            Ok(()) => {
                println!("✅ {} (WebP) → PNG vero", file.display());
                converted += 1;
            }
            Err(e) => {
                println!("❌ Errore con {}: {e:#}", file.display());
                let _ = fs::remove_file(&temp);
                failed += 1;
            }
        }
    }

    println!();
    println!("==========================================");
    if failed == 0 {
        println!("✅ Conversione completata!");
    } else {
        println!("❌ Conversione terminata con errori.");
    }
    println!("   File convertiti: {converted}");
    if failed > 0 {
        println!("   ⚠️  File falliti: {failed}");
    } else {
        println!("   Nessun file fallito! 🎉");
    }

    // Verifica finale (ricorsiva)
    println!();
    println!("🔍 Verifica finale...");
    let pngs = files_with_extension(dir, "png");
    println!("   File PNG: {}", pngs.len());
    println!(
        "   File WebP rimasti: {}",
        files_with_extension(dir, "webp").len()
    );
    let jpgs = files_with_extension(dir, "jpg").len() + files_with_extension(dir, "jpeg").len();
    println!("   File JPG/JPEG rimasti: {jpgs}");

    println!();
    println!("🔎 Verifica contenuto:");
    let fake = pngs
        .iter()
        .filter(|p| fs::read(p).map(|b| is_webp_data(&b)).unwrap_or(false))
        .count();
    if fake > 0 {
        println!("   ⚠️  Ancora {fake} file .png sono in realtà WebP!");
    } else {
        println!("   ✅ Tutti i .png sono PNG veri!");
    }
    if failed > 0 {
        bail!("{failed} file non convertiti (vedi sopra)");
    }
    Ok(())
}

/// Crea il `.png` accanto a ogni `.webp` di `dir` che non ne ha uno più recente.
///
/// A differenza di [`convert_webp_to_png`] non cancella nulla: la build la usa,
/// e non deve toccare gli originali. Restituisce quanti PNG ha scritto.
pub fn ensure_png_for_webp(dir: &Path) -> Result<usize> {
    if !dir.is_dir() {
        return Ok(0);
    }
    let mut written = 0;
    let mut failed = Vec::new();
    for file in files_with_extension(dir, "webp") {
        let output = file.with_extension("png");
        if is_newer_or_equal(&output, &file) {
            continue;
        }
        let result = fs::read(&file)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| webp_to_png_bytes(&bytes))
            .and_then(|png| fs::write(&output, png).map_err(Into::into));
        match result {
            Ok(()) => written += 1,
            Err(e) => failed.push(format!("{}: {e:#}", file.display())),
        }
    }
    if !failed.is_empty() {
        bail!("immagini WebP non convertibili:\n  {}", failed.join("\n  "));
    }
    Ok(written)
}

/// Rende veri PNG i `.png` di `dir` che contengono WebP mascherato (LuaLaTeX
/// non li legge: `readpng: internal error`). Restituisce quanti ne ha riscritti.
pub fn ensure_real_pngs(dir: &Path) -> Result<usize> {
    if !dir.is_dir() {
        return Ok(0);
    }
    let mut rewritten = 0;
    let mut failed = Vec::new();
    for file in files_with_extension(dir, "png") {
        let Ok(bytes) = fs::read(&file) else { continue };
        if !is_webp_data(&bytes) {
            continue;
        }
        match webp_to_png_bytes(&bytes) {
            Ok(png) => {
                let tmp = file.with_extension("png.tmp");
                match fs::write(&tmp, png).and_then(|()| fs::rename(&tmp, &file)) {
                    Ok(()) => rewritten += 1,
                    Err(e) => {
                        let _ = fs::remove_file(&tmp);
                        failed.push(format!("{}: {e:#}", file.display()));
                    }
                }
            }
            Err(e) => failed.push(format!("{}: {e:#}", file.display())),
        }
    }
    if !failed.is_empty() {
        bail!(
            "immagini WebP mascherate non convertibili:\n  {}",
            failed.join("\n  ")
        );
    }
    Ok(rewritten)
}

/// `true` se `output` esiste ed è stato scritto dopo `source`.
fn is_newer_or_equal(output: &Path, source: &Path) -> bool {
    match (
        fs::metadata(output).and_then(|m| m.modified()),
        fs::metadata(source).and_then(|m| m.modified()),
    ) {
        (Ok(o), Ok(s)) => o >= s,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_lossless_webp_directory() {
        let dir = std::env::temp_dir().join(format!("o2l-webp-{}", std::process::id()));
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();

        // WebP lossless di 2x2 pixel, generato con il crate image
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut webp = std::io::Cursor::new(Vec::new());
        img.write_to(&mut webp, ImageFormat::WebP).unwrap();
        let webp = webp.into_inner();
        fs::write(sub.join("a.webp"), &webp).unwrap();
        // un .png che in realtà è WebP
        fs::write(dir.join("fake.png"), &webp).unwrap();

        convert_webp_to_png(&dir).unwrap();

        assert!(!sub.join("a.webp").exists());
        for png in [sub.join("a.png"), dir.join("fake.png")] {
            let bytes = fs::read(&png).unwrap();
            assert_eq!(&bytes[1..4], b"PNG", "{} non è un PNG vero", png.display());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_directory_is_an_error() {
        assert!(convert_webp_to_png(Path::new("/nonexistent/o2l")).is_err());
    }

    #[test]
    fn a_corrupt_webp_makes_the_conversion_fail() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("rotta.webp"), "non sono un webp").unwrap();
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        let mut ok = std::io::Cursor::new(Vec::new());
        img.write_to(&mut ok, ImageFormat::WebP).unwrap();
        fs::write(dir.path().join("buona.webp"), ok.into_inner()).unwrap();

        let err = convert_webp_to_png(dir.path()).unwrap_err().to_string();
        assert!(err.contains("1 file non convertiti"), "{err}");
        // il file buono è stato comunque convertito, quello rotto è rimasto
        assert!(dir.path().join("buona.png").is_file());
        assert!(dir.path().join("rotta.webp").is_file());
    }

    #[test]
    fn detects_webp_magic() {
        assert!(is_webp_data(b"RIFF\x00\x00\x00\x00WEBPVP8 "));
        assert!(!is_webp_data(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0d"));
        assert!(!is_webp_data(b"RIFF"));
    }

    #[test]
    fn ensure_png_keeps_the_original_and_skips_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([5, 6, 7, 255]));
        let mut webp = std::io::Cursor::new(Vec::new());
        img.write_to(&mut webp, ImageFormat::WebP).unwrap();
        fs::write(dir.path().join("a.webp"), webp.into_inner()).unwrap();

        assert_eq!(ensure_png_for_webp(dir.path()).unwrap(), 1);
        assert!(
            dir.path().join("a.webp").is_file(),
            "l'originale non va cancellato"
        );
        let bytes = fs::read(dir.path().join("a.png")).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        // seconda passata: il PNG è già aggiornato, nulla da fare
        assert_eq!(ensure_png_for_webp(dir.path()).unwrap(), 0);
    }

    #[test]
    fn ensure_png_on_missing_directory_is_a_noop() {
        assert_eq!(
            ensure_png_for_webp(Path::new("/nonexistent/o2l")).unwrap(),
            0
        );
    }
}
