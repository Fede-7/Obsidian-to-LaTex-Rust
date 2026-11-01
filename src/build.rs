//! Compilazione del documento (porting di `build.sh`).
//!
//! 1. collegamenti simbolici alle note Obsidian in `MD_SOURCE_DIR`
//! 2. conversione delle note in capitoli `.tex`
//! 3. dipendenze Node (`mermaid-cli`) se mancano
//! 4. due passate di LuaLaTeX per ogni formato di carta richiesto

use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{anyhow, bail, Context, Result};

use crate::{config::Config, convert::Converter};

/// Formati di uscita generati senza argomenti, nell'ordine in cui compaiono.
pub const DEFAULT_FORMATS: [&str; 4] = ["B5J", "A4", "Print2Up", "Screen"];

/// Opzioni di `geometry` per un formato (arrivano alla classe come `\ubpaper`).
pub fn paper_spec(format: &str) -> Option<&'static str> {
    Some(match format {
        // Stampa
        "A4" => "a4paper",
        "Print2Up" => "a5paper",
        // Tablet & lettura digitale standard
        "B5J" => "paperwidth=182mm,paperheight=257mm",
        // Dispositivi desktop
        "Screen" => "paperwidth=528mm, paperheight=297mm",
        _ => return None,
    })
}

/// Esegue l'intera build. `formats` vuoto = tutti i formati.
pub fn run(cfg: &Config, formats: &[String]) -> Result<()> {
    let formats: Vec<String> = if formats.is_empty() {
        DEFAULT_FORMATS.iter().map(|s| s.to_string()).collect()
    } else {
        formats.to_vec()
    };
    for fmt in &formats {
        if paper_spec(fmt).is_none() {
            bail!("formato \"{fmt}\" sconosciuto (B5J, A4, Print2Up, Screen).");
        }
    }

    link_notes(cfg)?;

    for tool in ["pandoc", "lualatex"] {
        which::which(tool).map_err(|_| anyhow!("{tool} non trovato nel PATH."))?;
    }

    // Genera i frammenti LaTeX inclusi da main.tex.
    Converter::new(&cfg.build_dir)?.convert_dir(&cfg.md_dir, &cfg.chapters_dir)?;

    let path_env = prepare_mermaid(cfg)?;

    // Il pacchetto NON rigenera un PDF già presente: va svuotata a ogni build,
    // altrimenti i diagrammi modificati restano quelli vecchi.
    fs::create_dir_all(&cfg.mermaid_dir)?;
    remove_matching(&cfg.mermaid_dir, |name| {
        name.ends_with(".mmd") || name.ends_with(".pdf")
    })?;

    for fmt in &formats {
        compile_format(cfg, fmt, &path_env)?;
    }

    // main.pdf = primo formato richiesto (B5J se si genera tutto)
    let first = cfg.pdf_dir.join(format!("main-{}.pdf", formats[0]));
    fs::copy(&first, cfg.project_dir.join("main.pdf"))
        .with_context(|| format!("impossibile copiare {}", first.display()))?;

    let list: Vec<String> = formats.iter().map(|f| format!("main-{f}.pdf")).collect();
    println!("Compilazione completata -> pdf/: {} ", list.join(" "));
    Ok(())
}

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

/// Crea in `md_dir` un collegamento per ogni `*.md` della cartella Obsidian.
fn link_notes(cfg: &Config) -> Result<()> {
    let dest = &cfg.md_dir;
    fs::create_dir_all(dest)?;

    // Rimuove i collegamenti rotti creati da versioni precedenti.
    for entry in fs::read_dir(dest)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() && !entry.path().exists() {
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

    for note in notes {
        let link = dest.join(note.file_name().expect("file con nome"));
        if link.symlink_metadata().is_ok() {
            fs::remove_file(&link)?; // come `ln -sfn`
        }
        symlink(&note, &link)
            .with_context(|| format!("impossibile collegare {}", note.display()))?;
    }

    println!("Collegamenti creati con successo in {}/", dest.display());
    Ok(())
}

// ============================================================
//  Mermaid
// ============================================================

/// Installa mermaid-cli se manca e restituisce il `PATH` per i processi LaTeX.
fn prepare_mermaid(cfg: &Config) -> Result<OsString> {
    let node_modules = cfg.build_dir.join("node_modules");
    if !node_modules.is_dir() {
        which::which("npm")
            .map_err(|_| anyhow!("npm non trovato. Installa Node.js/npm prima di usare build/."))?;
        let status = Command::new("npm")
            .arg("install")
            .arg("--prefix")
            .arg(&cfg.build_dir)
            .args(["--no-audit", "--no-fund"])
            .status()
            .context("impossibile avviare npm")?;
        if !status.success() {
            bail!("npm install è terminato con {status}");
        }
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    let bin = node_modules.join(".bin");
    if bin.join("mmdc").is_file() {
        dirs.push(bin);
    }
    dirs.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let path_env = env::join_paths(dirs).context("PATH non valido")?;

    which::which_in("mmdc", Some(&path_env), &cfg.project_dir).map_err(|_| {
        anyhow!("mmdc non trovato nella cartella build/. Esegui npm install --prefix build.")
    })?;
    Ok(path_env)
}

// ============================================================
//  Compilazione
// ============================================================

/// Cancella i file di `dir` (non ricorsivo) il cui nome soddisfa `pred`.
fn remove_matching(dir: &Path, pred: impl Fn(&str) -> bool) -> Result<()> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(&pred) && entry.path().is_file() {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// `rm -f main.aux main.toc ... main-pass1.*`
fn clean_aux(project_dir: &Path, keep_toc: bool) -> Result<()> {
    let mut names = vec!["main.aux", "main.out", "main.lof", "main.lot", "main.log"];
    if !keep_toc {
        names.push("main.toc");
    }
    for name in names {
        remove_if_exists(&project_dir.join(name))?;
    }
    remove_matching(project_dir, |n| n.starts_with("main-pass1."))
}

fn lualatex(cfg: &Config, jobname: &str, tex_input: &str, path_env: &OsString) -> Result<()> {
    // TEXINPUTS con la cartella build/ davanti e i percorsi di sistema in coda
    let texinputs = env::join_paths([cfg.build_dir.as_path(), Path::new("")])?;
    let status = Command::new("lualatex")
        .current_dir(&cfg.project_dir)
        .env("TEXINPUTS", texinputs)
        // i path da .env possono essere assoluti (es. MERMAID_DIR): con la modalità
        // paranoica di TeX la scrittura del sorgente mermaid fallisce
        .env("openout_any", "a")
        .env("PATH", path_env)
        .args([
            "--shell-escape",
            &format!("-jobname={jobname}"),
            "-interaction=nonstopmode",
            "-halt-on-error",
            tex_input,
        ])
        .status()
        .context("impossibile avviare lualatex")?;
    if !status.success() {
        bail!("lualatex (job {jobname}) è terminato con {status}");
    }
    Ok(())
}

fn compile_format(cfg: &Config, fmt: &str, path_env: &OsString) -> Result<()> {
    let paper = paper_spec(fmt).expect("formato già validato");

    // Le cartelle arrivano alla classe come macro (\ubfontdir, \ubimgdir, ...):
    // il LaTeX usa i path del .env senza doverli scrivere nel .cls.
    let tex_input = format!(
        "\\def\\ubpaper{{{paper}}}\\def\\ubfontdir{{{fonts}/}}\\def\\ubimgdir{{{images}/}}\
         \\def\\ubsrcdir{{{sources}/}}\\def\\ubmermaiddir{{{mermaid}}}\\input{{{main}}}",
        fonts = cfg.fonts_dir.display(),
        images = cfg.images_dir.display(),
        sources = cfg.sources_dir.display(),
        mermaid = cfg.mermaid_dir.display(),
        main = cfg.main_tex,
    );

    println!("\n=== Formato {fmt} ({paper}) ===");

    // Un job separato nella prima passata: un aux interrotto non deve mai essere
    // letto dalla compilazione finale. L'indice dipende dal formato, quindi ogni
    // formato ha le sue due passate.
    clean_aux(&cfg.project_dir, false)?;
    lualatex(cfg, "main-pass1", &tex_input, path_env)?;
    fs::copy(
        cfg.project_dir.join("main-pass1.toc"),
        cfg.project_dir.join("main.toc"),
    )
    .context("la prima passata non ha prodotto l'indice (main-pass1.toc)")?;
    clean_aux(&cfg.project_dir, true)?;
    lualatex(cfg, "main", &tex_input, path_env)?;

    fs::create_dir_all(&cfg.pdf_dir)?;
    fs::copy(
        cfg.project_dir.join("main.pdf"),
        cfg.pdf_dir.join(format!("main-{fmt}.pdf")),
    )
    .context("lualatex non ha prodotto main.pdf")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_formats() {
        assert_eq!(paper_spec("A4"), Some("a4paper"));
        assert_eq!(paper_spec("Print2Up"), Some("a5paper"));
        assert_eq!(
            paper_spec("B5J"),
            Some("paperwidth=182mm,paperheight=257mm")
        );
        assert_eq!(
            paper_spec("Screen"),
            Some("paperwidth=528mm, paperheight=297mm")
        );
        assert_eq!(paper_spec("Letter"), None);
    }

    #[test]
    fn default_formats_are_all_valid() {
        assert!(DEFAULT_FORMATS.iter().all(|f| paper_spec(f).is_some()));
    }
}
