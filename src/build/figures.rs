//! Immagini dei capitoli, controllate prima di LuaLaTeX.
//!
//! Un'immagine mancante farebbe fallire LuaLaTeX con un messaggio poco leggibile:
//! qui si preparano i `.webp` e si elencano tutte le immagini assenti, con il
//! capitolo che le cita.

use std::{collections::BTreeSet, fs, path::Path, sync::LazyLock};

use anyhow::{bail, Context, Result};
use regex::Regex;
use tracing::info;

use crate::{
    assets,
    config::Config,
    images::{ensure_png_for_webp, ensure_real_pngs},
};

/// `\includegraphics[opzioni]{percorso}` e `\ubcolimg[larghezza]{percorso}` (la macro
/// delle immagini nelle colonne). I percorsi che iniziano con `\` sono macro della
/// classe (es. il logo) e non si controllano qui.
static INCLUDE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:includegraphics|ubcolimg)(?:\[[^\]]*\])?\{([^}]*)\}").unwrap()
});

/// `\begin{ubaside}{larghezza}{file}`: l'immagine accanto al testo di un callout `[!aside]`.
static ASIDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\begin\{ubaside\}\{[^}]*\}\{([^}]*)\}").unwrap());

/// Ambienti il cui contenuto è testo letterale: un `\includegraphics` scritto lì
/// (es. in un blocco di codice LaTeX) non è un'immagine del documento.
static LITERAL_ENV_RES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        "ubcode",
        "lstlisting",
        "verbatim",
        "Verbatim",
        "mermaid",
        "ubdot",
        "ubplantuml",
        "ubtikz",
    ]
    .iter()
    .map(|name| Regex::new(&format!(r"(?s)\\begin\{{{name}\}}.*?\\end\{{{name}\}}")).unwrap())
    .collect()
});

/// Estensioni provate quando il percorso ne è senza, come fa LaTeX.
const EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "pdf"];

/// Crea i PNG dei `.webp` e dei PNG mascherati, copia dalla vault le immagini
/// citate che non sono in `IMAGES_DIR`, poi verifica che tutte esistano.
pub(super) fn prepare_images(cfg: &Config) -> Result<()> {
    // il filtro riscrive `.webp` in `.png`: il PNG deve esistere prima della compilazione
    let made = ensure_png_for_webp(&cfg.images_dir)?;
    if made > 0 {
        info!("{made} immagini .webp convertite in .png accanto all'originale");
    }
    // LaTeX compila nella cartella del progetto: un percorso come `Images/a.png`
    // si trova anche partendo da lì
    let roots: [&Path; 3] = [&cfg.images_dir, &cfg.cover_dir, &cfg.project_dir];
    let names = referenced_images(&cfg.chapters_dir)?;
    let missing_here: Vec<String> = names
        .into_iter()
        .filter(|name| !found(name, &roots))
        .collect();
    if !missing_here.is_empty() {
        if let Ok(vault) = cfg.obsidian_dir() {
            let still = assets::materialize(&cfg.images_dir, &missing_here, &vault)?;
            let copied = missing_here.len() - still.len();
            if copied > 0 {
                info!(
                    "{copied} immagini copiate dalla vault in {}/",
                    cfg.images_dir.display()
                );
            }
        }
    }
    let fixed = ensure_real_pngs(&cfg.images_dir)?;
    if fixed > 0 {
        info!("{fixed} immagini .png (in realtà WebP) convertite in PNG veri");
    }
    check_images(&cfg.chapters_dir, &roots)
}

/// Nomi di file citati da `\includegraphics`, `\ubcolimg` e `\ubaside` nei capitoli.
fn referenced_images(chapters: &Path) -> Result<Vec<String>> {
    let mut names = BTreeSet::new();
    let entries = fs::read_dir(chapters)
        .with_context(|| format!("impossibile leggere {}", chapters.display()))?;
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("tex") {
            continue;
        }
        let mut tex = fs::read_to_string(&path)?;
        for re in LITERAL_ENV_RES.iter() {
            tex = re.replace_all(&tex, "").into_owned();
        }
        for cap in INCLUDE_RE
            .captures_iter(&tex)
            .chain(ASIDE_RE.captures_iter(&tex))
        {
            let name = cap[1].trim();
            if !name.is_empty() && !name.starts_with('\\') {
                names.insert(name.to_string());
            }
        }
    }
    Ok(names.into_iter().collect())
}

fn check_images(chapters: &Path, roots: &[&Path]) -> Result<()> {
    let mut missing = Vec::new();
    let entries = fs::read_dir(chapters)
        .with_context(|| format!("impossibile leggere {}", chapters.display()))?;
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("tex") {
            continue;
        }
        let mut tex = fs::read_to_string(&path)?;
        for re in LITERAL_ENV_RES.iter() {
            tex = re.replace_all(&tex, "").into_owned();
        }
        let chapter = path.file_name().unwrap_or_default().to_string_lossy();
        for cap in INCLUDE_RE
            .captures_iter(&tex)
            .chain(ASIDE_RE.captures_iter(&tex))
        {
            let name = cap[1].trim();
            if name.is_empty() || name.starts_with('\\') || found(name, roots) {
                continue;
            }
            missing.push(format!("{name} (citata in {chapter})"));
        }
    }
    missing.sort();
    missing.dedup();
    if !missing.is_empty() {
        bail!("immagini mancanti:\n  {}", missing.join("\n  "));
    }
    Ok(())
}

/// `true` se `name` esiste in una delle cartelle, con l'estensione data o una di quelle note.
fn found(name: &str, roots: &[&Path]) -> bool {
    roots.iter().any(|root| {
        root.join(name).is_file()
            || EXTENSIONS
                .iter()
                .any(|ext| root.join(format!("{name}.{ext}")).is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_images_are_listed_with_their_chapter() {
        let dir = tempfile::tempdir().unwrap();
        let chapters = dir.path().join("chapters");
        let images = dir.path().join("Images");
        fs::create_dir_all(&chapters).unwrap();
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("ok.png"), "").unwrap();
        fs::write(
            chapters.join("01.tex"),
            "\\includegraphics[width=3cm]{ok.png}\n\\includegraphics{manca.jpg}\n\\includegraphics{\\ub@logo}\n",
        )
        .unwrap();

        let err = check_images(&chapters, &[&images]).unwrap_err().to_string();
        assert!(err.contains("manca.jpg (citata in 01.tex)"), "{err}");
        assert!(!err.contains("ok.png"), "{err}");
        assert!(!err.contains("ub@logo"), "{err}");
    }

    #[test]
    fn extension_is_optional_and_sources_are_searched() {
        let dir = tempfile::tempdir().unwrap();
        let chapters = dir.path().join("chapters");
        let images = dir.path().join("Images");
        let sources = dir.path().join("sources");
        for d in [&chapters, &images, &sources] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(sources.join("logo.pdf"), "").unwrap();
        fs::write(chapters.join("02.tex"), "\\includegraphics{logo}\n").unwrap();

        check_images(&chapters, &[&images, &sources]).unwrap();
    }

    #[test]
    fn column_images_are_checked_too() {
        let dir = tempfile::tempdir().unwrap();
        let chapters = dir.path().join("chapters");
        let images = dir.path().join("Images");
        fs::create_dir_all(&chapters).unwrap();
        fs::create_dir_all(&images).unwrap();
        fs::write(chapters.join("03.tex"), "\\ubcolimg[200px]{mancante.png}\n").unwrap();

        let err = check_images(&chapters, &[&images]).unwrap_err().to_string();
        assert!(err.contains("mancante.png (citata in 03.tex)"), "{err}");
    }

    #[test]
    fn code_blocks_are_not_scanned_and_project_relative_paths_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let chapters = dir.path().join("chapters");
        let images = dir.path().join("Images");
        fs::create_dir_all(&chapters).unwrap();
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("logo.png"), "").unwrap();
        fs::write(
            chapters.join("04.tex"),
            "\\begin{ubcode}{[LaTeX]TeX}{LaTeX}\n\\includegraphics{finta.png}\n\\end{ubcode}\n\\includegraphics{Images/logo.png}\n",
        )
        .unwrap();

        // cercata solo in Images/, "Images/logo.png" non esiste; dalla cartella del progetto sì
        check_images(&chapters, &[&images, dir.path()]).unwrap();
        let err = check_images(&chapters, &[&images]).unwrap_err().to_string();
        assert!(err.contains("Images/logo.png"), "{err}");
        assert!(!err.contains("finta.png"), "{err}");
    }

    #[test]
    fn aside_images_are_checked_too() {
        let dir = tempfile::tempdir().unwrap();
        let chapters = dir.path().join("chapters");
        let images = dir.path().join("Images");
        fs::create_dir_all(&chapters).unwrap();
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("c.png"), "").unwrap();
        fs::write(
            chapters.join("05.tex"),
            "\\begin{ubaside}{100px}{c.png}\ntesto\n\\end{ubaside}\n\\begin{ubaside}{50%}{aside.png}\n\\end{ubaside}\n",
        )
        .unwrap();

        let err = check_images(&chapters, &[&images]).unwrap_err().to_string();
        assert!(err.contains("aside.png (citata in 05.tex)"), "{err}");
        assert!(!err.contains("c.png"), "{err}");
    }
}
