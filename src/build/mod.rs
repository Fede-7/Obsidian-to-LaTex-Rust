//! Compilazione del documento (porting di `build.sh`, ora incrementale).
//!
//! 1. collegamenti simbolici alle note Obsidian in `MD_SOURCE_DIR`
//! 2. conversione delle sole note cambiate in capitoli `.tex`
//! 3. dipendenze Node (`mermaid-cli`) se mancano
//! 4. LuaLaTeX per ogni formato, nella sua cartella di lavoro, con tante
//!    passate quante servono perché indice e riferimenti si stabilizzino;
//!    se nessun input è cambiato il formato viene saltato

use std::fs;

use anyhow::{anyhow, Context, Result};
use tracing::{info, warn};

use crate::{
    cache::{latex_fingerprint, Manifest},
    config::Config,
    convert::{Converter, NotesFailed},
};

pub mod acronyms;
mod auto_chapters;
mod figures;
mod latex;
mod mermaid;
mod metadata;
mod options;
mod vault;

pub(crate) use mermaid::resolve_mmdc;

pub use options::{paper_spec, resolve_formats, BuildOptions, DEFAULT_FORMATS, KNOWN_FORMATS};

use auto_chapters::write_auto_main;
use figures::prepare_images;
use latex::compile_format;
pub use mermaid::mermaid_format_dir;
use mermaid::{chapters_use_mermaid, prepare_mermaid};
pub use vault::link_notes;

/// Esito di una build.
#[derive(Debug, Default)]
pub struct BuildReport {
    pub built: Vec<String>,
    pub skipped: Vec<String>,
}

/// Esegue l'intera build.
///
/// Se alcune note non si convertono e `keep_going` è attivo, la build prosegue
/// con i capitoli segnaposto e alla fine restituisce [`NotesFailed`] (exit code 3);
/// senza `keep_going` si ferma subito dopo la conversione.
pub fn run(cfg: &Config, opts: &BuildOptions) -> Result<BuildReport> {
    let formats = resolve_formats(&opts.formats)?;

    link_notes(cfg)?;

    for tool in ["pandoc", "lualatex"] {
        which::which(tool).map_err(|_| anyhow!("{tool} non trovato nel PATH."))?;
    }

    let manifest_path = Manifest::path(cfg);
    let mut manifest = Manifest::load(&manifest_path);

    let converter = Converter::new(&cfg.assets_dir, &cfg.project_dir, opts.timeout)?;
    let mut convert_opts = opts.convert.clone();
    convert_opts.force |= opts.force;
    let converted =
        converter.convert_dir(&cfg.md_dir, &cfg.chapters_dir, &mut manifest, &convert_opts);
    // il manifest va salvato anche se qualche nota è fallita: le altre restano in cache
    manifest
        .save(&manifest_path)
        .with_context(|| format!("impossibile salvare {}", manifest_path.display()))?;
    let report = converted?;

    if !report.failed.is_empty() && !opts.convert.keep_going {
        return Err(NotesFailed(report.failed).into());
    }

    prepare_images(cfg)?;
    // mermaid-cli (Node, Chromium) serve solo se i capitoli hanno diagrammi Mermaid:
    // senza, una build funziona anche con Node assente o rotto
    let path_env = if chapters_use_mermaid(cfg) {
        prepare_mermaid(cfg, opts.timeout)?
    } else {
        info!("Nessun diagramma Mermaid nei capitoli: mmdc non necessario");
        std::env::var_os("PATH").unwrap_or_default()
    };

    // file da compilare al posto di main.tex, e la sua chiave nell'impronta: il
    // contenuto generato dipende da main.tex e da chapters/, già nell'impronta
    // una build parziale (--only / --tag) usa il main generato con i soli capitoli scelti
    let order_file = cfg.project_dir.join(auto_chapters::ORDER_FILE).is_file();
    let auto = opts.auto_chapters || !opts.select.is_empty() || order_file;
    // order.txt attiva la modalità automatica da sola: chi ha un main.tex con l'elenco
    // dei capitoli deve saperlo, perché quell'elenco viene ignorato
    if order_file && !opts.auto_chapters && opts.select.is_empty() {
        warn!(
            "order.txt presente: i capitoli seguono order.txt e l'elenco \\input di {} viene ignorato",
            cfg.main_tex
        );
    }
    let (main, main_key) = if auto {
        (
            write_auto_main(cfg, &opts.select)?,
            format!("auto-chapters:{}", opts.select.join(",")),
        )
    } else {
        (cfg.main_tex.clone(), cfg.main_tex.clone())
    };
    if !opts.select.is_empty() {
        info!(
            "Build parziale: {} capitoli ({})",
            opts.select.len(),
            opts.select.join(", ")
        );
    }

    let mut result = BuildReport::default();
    for fmt in &formats {
        let name = options::output_name(fmt, opts.draft);
        let fingerprint = latex_fingerprint(
            cfg,
            &name,
            paper_spec(fmt).expect("validato"),
            &main_key,
            &mut manifest.files,
        );
        let pdf = cfg.pdf_dir.join(format!("{name}.pdf"));
        let up_to_date = !opts.force
            && !opts.convert.force
            && pdf.is_file()
            && manifest
                .builds
                .get(&name)
                .is_some_and(|f| *f == fingerprint);
        if up_to_date {
            info!("Formato {fmt}: invariato, PDF già aggiornato");
            result.skipped.push(fmt.clone());
            continue;
        }

        // un formato fallito non deve lasciare un'impronta "buona"
        manifest.builds.remove(&name);
        manifest.save(&manifest_path)?;
        compile_format(cfg, fmt, &path_env, opts.timeout, &main, opts.draft)?;
        // l'impronta va calcolata dopo: LaTeX può aver scritto in cartelle osservate (mermaid)
        manifest.builds.insert(
            name.clone(),
            latex_fingerprint(
                cfg,
                &name,
                paper_spec(fmt).expect("validato"),
                &main_key,
                &mut manifest.files,
            ),
        );
        manifest.save(&manifest_path)?;
        result.built.push(fmt.clone());
    }

    // main.pdf = primo formato richiesto
    let first = cfg.pdf_dir.join(format!(
        "{}.pdf",
        options::output_name(&formats[0], opts.draft)
    ));
    fs::copy(&first, cfg.project_dir.join("main.pdf"))
        .with_context(|| format!("impossibile copiare {}", first.display()))?;

    let list: Vec<String> = formats.iter().map(|f| format!("main-{f}.pdf")).collect();
    info!(
        "Compilazione completata -> {}/: {}",
        cfg.pdf_dir.display(),
        list.join(" ")
    );

    if !report.failed.is_empty() {
        return Err(NotesFailed(report.failed).into());
    }
    Ok(result)
}
