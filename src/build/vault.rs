//! Collegamenti alle note Obsidian in `.o2l-cache/md/` (`MD_SOURCE_DIR`).

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{bail, Context, Result};
use tracing::{debug, info};

use crate::config::Config;

// ============================================================
//  Collegamenti alle note
// ============================================================

#[cfg(unix)]
fn symlink(original: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(original, link)
}

#[cfg(windows)]
fn symlink(original: &Path, link: &Path) -> io::Result<()> {
    // senza privilegi per i symlink si ripiega su una copia
    std::os::windows::fs::symlink_file(original, link)
        .or_else(|_| fs::copy(original, link).map(|_| ()))
}

/// Crea in `md_dir` un collegamento per ogni `*.md` della cartella Obsidian
/// e rimuove quelli rotti (note eliminate o spostate).
pub fn link_notes(cfg: &Config) -> Result<()> {
    let dest = &cfg.md_dir;
    fs::create_dir_all(dest)?;

    for entry in fs::read_dir(dest)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() && !entry.path().exists() {
            debug!("collegamento rotto rimosso: {}", entry.path().display());
            fs::remove_file(entry.path())?;
        }
    }

    let notes_dir = cfg.obsidian_dir()?;
    if !notes_dir.is_dir() {
        bail!(
            "cartella delle note Obsidian non trovata: {}",
            notes_dir.display()
        );
    }

    let mut notes: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(&notes_dir)? {
        let path = entry?.path();
        let hidden = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_none_or(|n| n.starts_with('.'));
        if !hidden && path.extension().is_some_and(|e| e == "md") && path.exists() {
            notes.push(path);
        }
    }
    notes.sort();

    let present: BTreeSet<&std::ffi::OsStr> = notes.iter().filter_map(|n| n.file_name()).collect();
    // collegamenti validi ma verso note che non esistono più nel vault: via anche quelli
    for entry in fs::read_dir(dest)? {
        let path = entry?.path();
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
            && path.extension().is_some_and(|e| e == "md")
            && path.file_name().is_some_and(|n| !present.contains(n))
        {
            debug!("collegamento obsoleto rimosso: {}", path.display());
            fs::remove_file(&path)?;
        }
    }

    for note in notes {
        let link = dest.join(note.file_name().expect("file con nome"));
        if link.symlink_metadata().is_ok() {
            fs::remove_file(&link)?; // come `ln -sfn`
        }
        symlink(&note, &link)
            .with_context(|| format!("impossibile collegare {}", note.display()))?;
    }

    info!("Collegamenti creati con successo in {}/", dest.display());
    Ok(())
}
