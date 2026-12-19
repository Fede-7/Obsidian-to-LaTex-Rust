use std::{
    fs,
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
    sync::{atomic::AtomicBool, Arc},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use obsidian_to_latex::{
    build::{self, BuildOptions},
    cache::Manifest,
    check,
    config::Config,
    convert::{ConvertOptions, Converter, NotesFailed},
    export, filter, images, logging, sync, watch,
};
use tracing::{error, info};

/// Codici di uscita: 0 ok, 1 errore, 2 uso errato (clap), 3 note non convertite.
const EXIT_NOTES_FAILED: u8 = 3;

/// Converte note Obsidian in un documento LaTeX (Pandoc + LuaLaTeX + Mermaid).
#[derive(Parser)]
#[command(name = "o2l", version, about)]
struct Cli {
    /// Radice del progetto (default: cartella corrente)
    #[arg(short = 'C', long, global = true, value_name = "DIR")]
    project_dir: Option<PathBuf>,

    /// Più dettagli (-v debug, -vv traccia)
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,

    /// Meno messaggi (-q solo avvisi ed errori, -qq solo errori)
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    quiet: u8,

    #[command(subcommand)]
    command: Command,
}

/// Opzioni comuni alla conversione delle note.
#[derive(Args, Clone)]
struct ConvertArgs {
    /// Riconverte tutto, ignorando la cache
    #[arg(long)]
    force: bool,

    /// Solo queste note (nome senza .md, separate da virgola o ripetute)
    #[arg(long, value_name = "NOTA", value_delimiter = ',')]
    only: Vec<String>,

    /// Non fermarti alla prima nota fallita: scrive un capitolo segnaposto e prosegue (exit code 3 alla fine)
    #[arg(long)]
    keep_going: bool,

    /// Note convertite in parallelo (0 = tanti quanti i core)
    #[arg(short, long, default_value_t = 0, value_name = "N")]
    jobs: usize,

    /// Timeout in secondi di ogni processo esterno (pandoc, lualatex, npm)
    #[arg(long, default_value_t = 600, value_name = "SECONDI")]
    timeout: u64,
}

impl ConvertArgs {
    fn options(&self) -> ConvertOptions {
        ConvertOptions {
            force: self.force,
            only: self.only.clone(),
            keep_going: self.keep_going,
            jobs: self.jobs,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Collega le note, le converte in capitoli e compila i PDF (solo ciò che è cambiato)
    Build {
        /// Formati da generare: A4, Screen, B5J, Print2Up (default: A4 e Screen)
        formats: Vec<String>,

        #[command(flatten)]
        convert: ConvertArgs,

        /// Versione di lavoro: numeri di riga e filigrana BOZZA (PDF con suffisso -bozza)
        #[arg(long)]
        draft: bool,

        /// Dopo la build resta in attesa e ricompila a ogni modifica di note e file LaTeX
        #[arg(long)]
        watch: bool,

        /// Include tutti i capitoli di chapters/ (in ordine alfabetico) invece di
        /// quelli elencati in main.tex; main.tex non viene modificato
        #[arg(long)]
        auto_chapters: bool,

        /// Build parziale: solo le note con questo tag (frontmatter `tags:` o `#tag`),
        /// unite a quelle di --only. Il PDF contiene solo quei capitoli
        #[arg(long, value_name = "TAG", value_delimiter = ',')]
        tag: Vec<String>,
    },
    /// Converte note Markdown in frammenti .tex
    MdToTex {
        /// Nota .md o cartella di note (default: MD_SOURCE_DIR)
        input: Option<PathBuf>,
        /// File .tex o cartella di destinazione (default: CHAPTERS_DIR)
        output: Option<PathBuf>,

        #[command(flatten)]
        convert: ConvertArgs,
    },
    /// Esporta le note in HTML o EPUB (senza LaTeX), con la stessa selezione di build
    Export {
        /// Formato: html oppure epub
        format: String,
        /// File di uscita (default: PDF_DIR/appunti.<formato>)
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// Titolo del documento
        #[arg(long, default_value = "Appunti")]
        title: String,
        /// Solo queste note (nome senza .md, separate da virgola)
        #[arg(long, value_name = "NOTA", value_delimiter = ',')]
        only: Vec<String>,
        /// Solo le note con questo tag
        #[arg(long, value_name = "TAG", value_delimiter = ',')]
        tag: Vec<String>,
        /// Timeout in secondi di pandoc
        #[arg(long, default_value_t = 600, value_name = "SECONDI")]
        timeout: u64,
    },
    /// Controlla gli strumenti esterni (Pandoc, LuaLaTeX, Node, mmdc) e il progetto
    Doctor,

    /// Controlla le note senza compilare: wikilink e immagini mancanti, titoli saltati
    Check {
        /// Esce con errore anche per gli avvisi (titoli saltati, note senza titolo)
        #[arg(long)]
        strict: bool,
    },
    /// Converte i file .webp in .png
    ConvertImages {
        /// Cartella delle immagini (default: IMAGES_DIR)
        dir: Option<PathBuf>,
    },
    /// Filtro Pandoc: legge l'AST JSON da stdin e scrive quello trasformato su stdout
    Filter,
    /// Confronta classe, template e font con il progetto originale
    CheckSync {
        /// Cartella del progetto originale (Obsidian-to-LaTex)
        #[arg(long, value_name = "DIR")]
        upstream: PathBuf,
        /// Registra le impronte attuali dell'originale in UPSTREAM.json
        #[arg(long)]
        update: bool,
        /// Commit dell'originale da annotare con --update
        #[arg(long, default_value = "", value_name = "SHA")]
        commit: String,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    logging::init(cli.verbose, cli.quiet);
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if e.downcast_ref::<NotesFailed>().is_some() {
                error!("{e}");
                ExitCode::from(EXIT_NOTES_FAILED)
            } else {
                error!("{e:#}");
                ExitCode::FAILURE
            }
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let project_dir = match cli.project_dir {
        Some(dir) => dir,
        None => std::env::current_dir().context("cartella corrente non disponibile")?,
    };

    match cli.command {
        Command::Build {
            formats,
            convert,
            watch,
            draft,
            auto_chapters,
            tag,
        } => {
            let cfg = Config::load(&project_dir, true)?;
            // note scelte: --only più quelle con i tag indicati; la conversione
            // deve riguardare le stesse, altrimenti manca il capitolo
            let mut select = normalize_names(&convert.only);
            if !tag.is_empty() {
                select.extend(select_by_tags(&cfg, &tag)?);
                select.sort();
                select.dedup();
            }
            let mut convert_opts = convert.options();
            convert_opts.only = select.clone();
            let opts = BuildOptions {
                formats,
                convert: convert_opts,
                timeout: Duration::from_secs(convert.timeout),
                force: convert.force,
                draft,
                auto_chapters,
                select,
            };
            // formato e opzioni errati prima di qualunque effetto collaterale
            build::resolve_formats(&opts.formats)?;
            if watch {
                watch_build(&cfg, &opts)
            } else {
                build::run(&cfg, &opts).map(|_| ())
            }
        }
        Command::MdToTex {
            input,
            output,
            convert,
        } => {
            let cfg = Config::load(&project_dir, false)?;
            md_to_tex(&cfg, input, output, &convert)
        }
        Command::ConvertImages { dir } => {
            let cfg = Config::load(&project_dir, false)?;
            images::convert_webp_to_png(&dir.unwrap_or(cfg.images_dir))
        }
        Command::Filter => {
            let mut input = String::new();
            io::stdin().read_to_string(&mut input)?;
            let mut doc = serde_json::from_str(&input).context("JSON di pandoc non valido")?;
            filter::apply(&mut doc);
            serde_json::to_writer(io::stdout().lock(), &doc)?;
            Ok(())
        }
        Command::Export {
            format,
            output,
            title,
            only,
            tag,
            timeout,
        } => {
            let cfg = Config::load(&project_dir, false)?;
            let format = export::Format::parse(&format)?;
            let mut select = normalize_names(&only);
            if !tag.is_empty() {
                select.extend(select_by_tags(&cfg, &tag)?);
                select.sort();
                select.dedup();
            }
            let output = output
                .unwrap_or_else(|| cfg.pdf_dir.join(format!("appunti.{}", format.extension())));
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let opts = export::ExportOptions {
                format,
                select,
                title,
            };
            let written = export::export(&cfg, &opts, &output, Duration::from_secs(timeout))?;
            info!("Esportazione completata -> {}", written.display());
            Ok(())
        }
        Command::Doctor => {
            let cfg = Config::load(&project_dir, false)?;
            if !obsidian_to_latex::doctor::report(&obsidian_to_latex::doctor::run_checks(&cfg)) {
                bail!("alcuni controlli sono falliti");
            }
            Ok(())
        }
        Command::Check { strict } => {
            let cfg = Config::load(&project_dir, false)?;
            let vault = cfg.obsidian_dir().unwrap_or_else(|_| cfg.md_dir.clone());
            let (notes, mut known) = check::load_vault(&vault, &cfg.images_dir)?;
            known.bib_keys = check::load_bib_keys(&cfg.project_dir);
            let issues = check::check_all(&notes, &known);
            let (mut errors, mut warnings) = (0, 0);
            for issue in &issues {
                let text = format!("{}:{}: {}", issue.file, issue.line, issue.message);
                match issue.level {
                    check::Level::Error => {
                        errors += 1;
                        error!("{text}");
                    }
                    check::Level::Warning => {
                        warnings += 1;
                        tracing::warn!("{text}");
                    }
                }
            }
            if errors > 0 || (strict && warnings > 0) {
                bail!("{errors} errori, {warnings} avvisi in {} note", notes.len());
            }
            info!(
                "Controllo completato: {} note, {warnings} avvisi",
                notes.len()
            );
            Ok(())
        }
        Command::CheckSync {
            upstream,
            update,
            commit,
        } => {
            let root = project_dir
                .canonicalize()
                .with_context(|| project_dir.display().to_string())?;
            check_sync(&root, &upstream, update, &commit)
        }
    }
}

fn watch_build(cfg: &Config, opts: &BuildOptions) -> Result<()> {
    let report = |result: Result<build::BuildReport>| match result {
        Ok(r) => info!(
            "Pronto ({} compilati, {} invariati). In attesa di modifiche…",
            r.built.len(),
            r.skipped.len()
        ),
        // in modalità watch un errore non chiude il programma: si corregge e si salva di nuovo
        Err(e) => error!("{e:#}\nIn attesa di modifiche…"),
    };
    report(build::run(cfg, opts));

    let mut paths = vec![cfg.project_dir.clone()];
    paths.push(cfg.obsidian_dir()?);
    paths.dedup();
    watch::watch(
        &paths,
        Duration::from_millis(700),
        Arc::new(AtomicBool::new(false)),
        || {
            info!("Modifiche rilevate: ricompilo");
            report(build::run(cfg, opts));
        },
    )
}

fn md_to_tex(
    cfg: &Config,
    input: Option<PathBuf>,
    output: Option<PathBuf>,
    args: &ConvertArgs,
) -> Result<()> {
    let converter = Converter::new(
        &cfg.assets_dir,
        &cfg.project_dir,
        Duration::from_secs(args.timeout),
    )?;
    if input.is_none() {
        // senza collegamenti in MD_SOURCE_DIR una prima esecuzione non troverebbe le note
        build::link_notes(cfg)?;
    }
    let input = input.unwrap_or_else(|| cfg.md_dir.clone());

    if input.is_dir() {
        let output = output.unwrap_or_else(|| cfg.chapters_dir.clone());
        let manifest_path = Manifest::path(cfg);
        let mut manifest = Manifest::load(&manifest_path);
        let report = converter.convert_dir(&input, &output, &mut manifest, &args.options());
        manifest.save(&manifest_path)?;
        let report = report?;
        if !report.failed.is_empty() {
            return Err(NotesFailed(report.failed).into());
        }
        return Ok(());
    }
    if !input.is_file() {
        bail!("File non trovato: {}", input.display());
    }
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("nota");
    let output = output.unwrap_or_else(|| input.with_file_name(format!("{stem}.tex")));
    converter.convert_file(&input, &output)
}

fn check_sync(
    root: &std::path::Path,
    upstream: &std::path::Path,
    update: bool,
    commit: &str,
) -> Result<()> {
    let report = sync::check(root, upstream)?;
    for (label, list) in [
        ("DIVERSO dall'originale", &report.differs),
        ("MANCANTE (c'è nell'originale)", &report.missing),
        ("IN PIÙ (non c'è nell'originale)", &report.extra),
        (
            "originale cambiato dopo UPSTREAM.json",
            &report.upstream_changed,
        ),
    ] {
        for path in list {
            println!("{label}: {path}");
        }
    }
    if update {
        let path = sync::record(root, upstream, commit)?;
        println!("Impronte registrate in {}", path.display());
        return Ok(());
    }
    if report.is_clean() {
        println!("Allineato con l'originale.");
        Ok(())
    } else {
        bail!("il progetto non è allineato con l'originale (vedi sopra)")
    }
}

/// Nomi di note senza spazi e senza `.md`.
fn normalize_names(names: &[String]) -> Vec<String> {
    names
        .iter()
        .map(|n| n.trim().trim_end_matches(".md").to_string())
        .filter(|n| !n.is_empty())
        .collect()
}

/// Nomi (senza `.md`) delle note che hanno almeno uno dei tag indicati.
fn select_by_tags(cfg: &Config, tags: &[String]) -> Result<Vec<String>> {
    let vault = cfg.obsidian_dir().unwrap_or_else(|_| cfg.md_dir.clone());
    let (notes, _) = check::load_vault(&vault, &cfg.images_dir)?;
    let wanted: Vec<String> = tags
        .iter()
        .map(|t| t.trim().trim_start_matches('#').to_ascii_lowercase())
        .collect();
    let mut found: Vec<String> = notes
        .iter()
        .filter(|(_, content)| check::note_tags(content).iter().any(|t| wanted.contains(t)))
        .map(|(file, _)| file.trim_end_matches(".md").to_string())
        .collect();
    found.sort();
    if found.is_empty() {
        bail!("nessuna nota con il tag {}", tags.join(", "));
    }
    Ok(found)
}
