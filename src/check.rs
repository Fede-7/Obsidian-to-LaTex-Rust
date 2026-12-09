//! `o2l check`: controllo delle note Obsidian, senza LaTeX né Pandoc.
//!
//! Segnala, con file e riga: wikilink a note inesistenti, immagini mancanti,
//! titoli che saltano di livello (`#` seguito da `###`) e note senza titolo.
//! Gli errori fanno fallire il comando; gli avvisi solo con `--strict`.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use anyhow::{bail, Context, Result};
use regex::Regex;
use walkdir::WalkDir;

/// Gravità di un problema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub file: String,
    pub line: usize,
    pub level: Level,
    pub message: String,
}

/// `[[nota]]`, `[[nota#sezione|alias]]`, `![[file.png|100]]`. Gruppo 1: `!`, gruppo 2: bersaglio.
static WIKILINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(!?)\[\[([^\]\|#]+)(?:#[^\]\|]*)?(?:\|[^\]]*)?\]\]").unwrap());

/// `![alt](percorso)`: gruppo 1 il percorso.
static MD_IMAGE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!\[[^\]]*\]\(([^)\s]+)").unwrap());

static HEADING_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#{1,6})\s").unwrap());

/// Estensioni che indicano un allegato (immagine o PDF), non una nota.
const ATTACHMENT_EXTS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "svg", "pdf"];

/// Ciò che esiste nella vault: note (nomi senza `.md`) e file (nomi con estensione),
/// in minuscolo, perché Obsidian non distingue le maiuscole.
pub struct Known {
    pub notes: HashSet<String>,
    pub files: HashSet<String>,
}

/// Esamina il testo di una nota e restituisce i problemi trovati.
pub fn check_note(file: &str, content: &str, known: &Known) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut in_code = false;
    let mut previous_level: Option<usize> = None;
    let mut has_title = false;

    for (idx, raw) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        // il codice inline non contiene collegamenti veri
        let text = strip_inline_code(raw);

        if let Some(cap) = HEADING_RE.captures(raw) {
            let level = cap[1].len();
            if level == 1 {
                has_title = true;
            }
            if let Some(prev) = previous_level {
                if level > prev + 1 {
                    issues.push(issue(
                        file,
                        line_no,
                        Level::Warning,
                        format!(
                        "il titolo di livello {level} segue un livello {prev}: salto di livello"
                    ),
                    ));
                }
            }
            previous_level = Some(level);
        }

        for cap in WIKILINK_RE.captures_iter(&text) {
            let embed = &cap[1] == "!";
            let target = cap[2].trim();
            if is_attachment(target) {
                if !known.files.contains(&file_key(target)) {
                    issues.push(issue(
                        file,
                        line_no,
                        Level::Error,
                        format!("file non trovato: {target}"),
                    ));
                }
            } else if !known.notes.contains(&note_key(target)) {
                let kind = if embed {
                    "nota incorporata"
                } else {
                    "collegamento a nota"
                };
                issues.push(issue(
                    file,
                    line_no,
                    Level::Error,
                    format!("{kind} inesistente: [[{target}]]"),
                ));
            }
        }

        for cap in MD_IMAGE_RE.captures_iter(&text) {
            let path = cap[1].trim_matches(|c| c == '<' || c == '>');
            if path.starts_with("http://") || path.starts_with("https://") {
                continue;
            }
            if !known.files.contains(&file_key(path)) {
                issues.push(issue(
                    file,
                    line_no,
                    Level::Error,
                    format!("immagine mancante: {path}"),
                ));
            }
        }
    }

    if !has_title {
        issues.push(issue(
            file,
            1,
            Level::Warning,
            "nessun titolo di primo livello (#)".to_string(),
        ));
    }
    issues
}

/// Esamina tutte le note di una vault. `notes` sono (nome del file, contenuto).
pub fn check_all(notes: &[(String, String)], known: &Known) -> Vec<Issue> {
    let mut all: Vec<Issue> = notes
        .iter()
        .flat_map(|(file, content)| check_note(file, content, known))
        .collect();
    all.sort_by(|a, b| (a.file.as_str(), a.line).cmp(&(b.file.as_str(), b.line)));
    all
}

fn issue(file: &str, line: usize, level: Level, message: String) -> Issue {
    Issue {
        file: file.to_string(),
        line,
        level,
        message,
    }
}

fn is_attachment(target: &str) -> bool {
    Path::new(target)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ATTACHMENT_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Nome in minuscolo di un bersaglio di nota (senza `.md` finale).
fn note_key(target: &str) -> String {
    let base = target.rsplit('/').next().unwrap_or(target);
    base.trim_end_matches(".md").to_ascii_lowercase()
}

/// Nome in minuscolo di un file (solo l'ultimo componente del percorso).
fn file_key(target: &str) -> String {
    target
        .rsplit('/')
        .next()
        .unwrap_or(target)
        .to_ascii_lowercase()
}

/// Sostituisce il codice inline `` `...` `` con spazi, mantenendo le colonne.
fn strip_inline_code(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_code = false;
    for c in line.chars() {
        if c == '`' {
            in_code = !in_code;
            out.push(' ');
        } else if in_code {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Tag di una nota (minuscoli, senza `#`): quelli del frontmatter (`tags: [a, b]`,
/// `tags: a, b` o lista con `- a`) e quelli inline `#tag` fuori dal codice.
pub fn note_tags(content: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut lines = content.lines().peekable();

    if lines.peek().is_some_and(|l| l.trim_end() == "---") {
        lines.next();
        let mut in_tags_list = false;
        for line in lines.by_ref() {
            if line.trim_end() == "---" {
                break;
            }
            if let Some(value) = line.strip_prefix("tags:") {
                in_tags_list = value.trim().is_empty();
                tags.extend(split_tags(value));
            } else if in_tags_list {
                match line.trim_start().strip_prefix("- ") {
                    Some(item) => tags.extend(split_tags(item)),
                    None => in_tags_list = false,
                }
            }
        }
    }

    let mut in_code = false;
    for raw in lines {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || HEADING_RE.is_match(raw) {
            continue;
        }
        for cap in INLINE_TAG_RE.captures_iter(&strip_inline_code(raw)) {
            tags.push(cap[1].to_ascii_lowercase());
        }
    }
    tags.sort();
    tags.dedup();
    tags
}

/// `#tag` in una riga (non preceduto da lettere, così non cattura URL o ancore).
static INLINE_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)#([A-Za-z][\w/-]*)").unwrap());

/// Valori di un campo `tags:` in formato `[a, b]` o `a, b`, senza `#` e virgolette.
fn split_tags(value: &str) -> Vec<String> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|t| {
            t.trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .trim_start_matches('#')
        })
        .filter(|t| !t.is_empty())
        .map(|t| t.to_ascii_lowercase())
        .collect()
}

/// Legge la vault: note `.md` e tutti i file (vault e cartella immagini).
pub fn load_vault(vault: &Path, images: &Path) -> Result<(Vec<(String, String)>, Known)> {
    if !vault.is_dir() {
        bail!("cartella delle note non trovata: {}", vault.display());
    }
    let mut notes = Vec::new();
    let mut known = Known {
        notes: HashSet::new(),
        files: HashSet::new(),
    };
    let mut roots: Vec<PathBuf> = vec![vault.to_path_buf()];
    if images.is_dir() {
        roots.push(images.to_path_buf());
    }
    for root in roots {
        for entry in WalkDir::new(&root).follow_links(true).sort_by_file_name() {
            // un collegamento rotto o una cartella illeggibile (per esempio un PDF che punta
            // fuori dalla vault, o fuori da un container) non deve fermare il controllo
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    tracing::warn!("saltato: {e}");
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            known.files.insert(name.to_ascii_lowercase());
            if let Some(stem) = name.strip_suffix(".md") {
                known.notes.insert(stem.to_ascii_lowercase());
                let content = fs::read_to_string(entry.path())
                    .with_context(|| format!("impossibile leggere {}", entry.path().display()))?;
                notes.push((name, content));
            }
        }
    }
    Ok((notes, known))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(notes: &[&str], files: &[&str]) -> Known {
        Known {
            notes: notes.iter().map(|s| s.to_ascii_lowercase()).collect(),
            files: files.iter().map(|s| s.to_ascii_lowercase()).collect(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn broken_symlink_does_not_stop_vault_loading() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("A.md"), "# A").unwrap();
        std::os::unix::fs::symlink("/percorso/che/non/esiste.pdf", dir.path().join("Doc.pdf"))
            .unwrap();
        let (notes, known) = load_vault(dir.path(), &dir.path().join("nessuna")).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(known.notes.contains("a"));
    }

    #[test]
    fn broken_wikilink_is_an_error_with_its_line() {
        let k = known(&["Analisi"], &[]);
        let issues = check_note(
            "A.md",
            "# A\n\nvedi [[Analisi]] e [[Mancante#Sez|alias]]\n",
            &k,
        );
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].line, 3);
        assert_eq!(issues[0].level, Level::Error);
        assert!(issues[0].message.contains("[[Mancante]]"));
    }

    #[test]
    fn links_are_case_insensitive_and_accept_aliases_and_sections() {
        let k = known(&["Analisi Uno"], &[]);
        assert!(check_note("A.md", "# A\n[[analisi uno#x|y]]\n", &k).is_empty());
    }

    #[test]
    fn missing_images_wikilink_and_markdown_are_errors() {
        let k = known(&[], &["logo.png"]);
        let text = "# A\n![[logo.png|100]]\n![[manca.jpg]]\n![x](Images/logo.png)\n![y](Images/nope.webp)\n";
        let issues = check_note("A.md", text, &k);
        let msgs: Vec<&str> = issues.iter().map(|i| i.message.as_str()).collect();
        assert_eq!(msgs.len(), 2, "{msgs:?}");
        assert!(msgs[0].contains("manca.jpg"));
        assert!(msgs[1].contains("nope.webp"));
    }

    #[test]
    fn code_blocks_and_inline_code_are_ignored() {
        let k = known(&[], &[]);
        let text = "# A\n```\n[[non esiste]]\n```\nQui `[[nemmeno]]` conta.\n";
        assert!(check_note("A.md", text, &k).is_empty());
    }

    #[test]
    fn skipped_heading_level_is_a_warning() {
        let k = known(&[], &[]);
        let issues = check_note("A.md", "# Titolo\n\n### Salto\n", &k);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].level, Level::Warning);
        assert_eq!(issues[0].line, 3);
    }

    #[test]
    fn note_without_title_is_a_warning() {
        let k = known(&[], &[]);
        let issues = check_note("A.md", "## Solo sottotitolo\n", &k);
        assert!(issues
            .iter()
            .any(|i| i.message.contains("primo livello") && i.level == Level::Warning));
    }

    #[test]
    fn tags_come_from_frontmatter_and_inline_text() {
        let text = "---\ntitle: X\ntags: [Esame, analisi]\n---\n# Titolo #nonunTag\nTesto #Algebra e `#codice` e https://a.it/#frag\n```\n#nemmeno\n```\n";
        assert_eq!(note_tags(text), vec!["algebra", "analisi", "esame"]);
    }

    #[test]
    fn tags_list_form_in_frontmatter() {
        let text = "---\ntags:\n  - fisica\n  - \"lab\"\nautore: me\n---\nCorpo\n";
        assert_eq!(note_tags(text), vec!["fisica", "lab"]);
    }

    #[test]
    fn note_without_tags_has_none() {
        assert!(note_tags("# Solo titolo\n").is_empty());
    }
}
