//! Esportazione in HTML o EPUB dalle stesse note, senza LaTeX.
//!
//! Le note selezionate sono concatenate in un unico markdown e passate a Pandoc.
//! I callout Obsidian (`> [!teorema] Titolo`) diventano etichette in grassetto,
//! perché il filtro LaTeX non si applica a questi formati.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
};

use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;

use crate::{
    assets,
    build::link_notes,
    config::Config,
    convert::{fix_callout_tables, list_notes, MARKDOWN_FORMAT},
    proc,
};

/// Formato di uscita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Html,
    Epub,
}

impl Format {
    pub fn parse(name: &str) -> Result<Format> {
        match name.to_ascii_lowercase().as_str() {
            "html" => Ok(Format::Html),
            "epub" => Ok(Format::Epub),
            other => bail!("formato \"{other}\" non supportato (html, epub)"),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Epub => "epub",
        }
    }
}

/// Opzioni di `o2l export`.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub format: Format,
    /// Note da includere (nomi senza `.md`); vuoto = tutte.
    pub select: Vec<String>,
    pub title: String,
}

/// `> [!tipo] titolo` (con o senza titolo).
static CALLOUT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*>\s*)\[!([\w-]+)\]\s*(.*)$").unwrap());

/// `![[file.png|200]]` e `![](percorso)` (le seconde non remote).
static WIKI_IMG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[\[([^\]|#]+)").unwrap());
static MD_IMG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!\[[^\]]*\]\(([^)\s]+)").unwrap());

/// Nomi delle immagini citate nel markdown (da cercare nella vault).
fn image_names(markdown: &str) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for cap in WIKI_IMG_RE.captures_iter(markdown) {
        names.insert(cap[1].trim().to_string());
    }
    for cap in MD_IMG_RE.captures_iter(markdown) {
        let target = cap[1].trim();
        if !target.starts_with("http://")
            && !target.starts_with("https://")
            && !target.starts_with("data:")
        {
            names.insert(target.to_string());
        }
    }
    names.into_iter().collect()
}

/// Scrive l'esportazione in `output` e restituisce il suo percorso.
pub fn export(
    cfg: &Config,
    opts: &ExportOptions,
    output: &Path,
    timeout: std::time::Duration,
) -> Result<PathBuf> {
    // come nella build: collega le note del vault in MD_SOURCE_DIR prima di leggerle
    link_notes(cfg)?;
    let (notes, _broken) = list_notes(&cfg.md_dir)?;
    if let Some(missing) = opts
        .select
        .iter()
        .find(|s| !notes.iter().any(|n| n.stem == **s))
    {
        bail!("nota \"{missing}\" non trovata in {}", cfg.md_dir.display());
    }
    let selected: Vec<_> = notes
        .iter()
        .filter(|n| opts.select.is_empty() || opts.select.contains(&n.stem))
        .collect();
    if selected.is_empty() {
        bail!("nessuna nota da esportare");
    }

    let mut markdown = String::new();
    for note in &selected {
        let text = fs::read_to_string(&note.path)
            .with_context(|| format!("impossibile leggere {}", note.path.display()))?;
        markdown.push_str(&prepare(&text));
        markdown.push_str("\n\n");
    }

    let names = image_names(&markdown);
    if let Ok(vault) = cfg.obsidian_dir() {
        assets::materialize(&cfg.images_dir, &names, &vault)
            .context("impossibile copiare le immagini dalla vault")?;
    }

    let resources = env::join_paths([&cfg.images_dir, &cfg.md_dir, &cfg.cover_dir])
        .context("percorsi delle risorse non validi")?;
    let mut cmd = Command::new("pandoc");
    cmd.arg(format!("--from={MARKDOWN_FORMAT}"))
        .arg("--toc")
        .arg(format!("--metadata=title:{}", opts.title))
        .arg("--resource-path")
        .arg(resources)
        .arg(format!("--output={}", output.display()));
    match opts.format {
        Format::Html => {
            cmd.args(["--to=html5", "--standalone", "--embed-resources"]);
        }
        Format::Epub => {
            cmd.args(["--to=epub3", "--split-level=1"]);
        }
    }
    let out = proc::run(cmd, Some(markdown.into_bytes()), Some(timeout))?;
    if !out.status.success() {
        let detail = proc::tail_lines(&out.stderr_text(), 15);
        return Err(anyhow!("pandoc è terminato con {}:\n{detail}", out.status));
    }
    Ok(output.to_path_buf())
}

/// Testo di una nota pronto per Pandoc: tabelle nei callout e callout come etichette.
pub fn prepare(markdown: &str) -> String {
    let fixed = fix_callout_tables(markdown);
    fixed
        .lines()
        .map(|line| match CALLOUT_RE.captures(line) {
            Some(cap) => {
                let kind = capitalize(&cap[2]);
                let title = cap[3].trim();
                if title.is_empty() {
                    format!("{}**{kind}.**", &cap[1])
                } else {
                    format!("{}**{kind}.** {title}", &cap[1])
                }
            }
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callouts_become_bold_labels() {
        let md = "> [!teorema] Lagrange\n> testo\n\n> [!lemma]\n> altro\n\n> citazione normale\n";
        let out = prepare(md);
        assert!(out.contains("> **Teorema.** Lagrange"), "{out}");
        assert!(out.contains("> **Lemma.**\n"), "{out}");
        assert!(out.contains("> citazione normale"), "{out}");
    }

    #[test]
    fn formats_are_parsed() {
        assert_eq!(Format::parse("EPUB").unwrap(), Format::Epub);
        assert_eq!(Format::parse("html").unwrap(), Format::Html);
        assert!(Format::parse("pdf").is_err());
    }
}
