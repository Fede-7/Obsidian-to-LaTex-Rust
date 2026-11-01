use std::{
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use obsidian_to_latex::{build, config::Config, convert::Converter, filter, images};

/// Converte note Obsidian in un documento LaTeX (Pandoc + LuaLaTeX + Mermaid).
#[derive(Parser)]
#[command(name = "o2l", version, about)]
struct Cli {
    /// Radice del progetto (default: cartella corrente)
    #[arg(short = 'C', long, global = true, value_name = "DIR")]
    project_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Collega le note, le converte in capitoli e compila i PDF
    Build {
        /// Formati da generare: B5J, A4, Print2Up, Screen (default: tutti)
        formats: Vec<String>,
    },
    /// Converte note Markdown in frammenti .tex
    MdToTex {
        /// Nota .md o cartella di note (default: MD_SOURCE_DIR)
        input: Option<PathBuf>,
        /// File .tex o cartella di destinazione (default: CHAPTERS_DIR)
        output: Option<PathBuf>,
    },
    /// Converte i file .webp in .png
    ConvertImages {
        /// Cartella delle immagini (default: IMAGES_DIR)
        dir: Option<PathBuf>,
    },
    /// Filtro Pandoc: legge l'AST JSON da stdin e scrive quello trasformato su stdout
    Filter,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Errore: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let project_dir = match cli.project_dir {
        Some(dir) => dir,
        None => std::env::current_dir().context("cartella corrente non disponibile")?,
    };

    match cli.command {
        Command::Build { formats } => {
            let cfg = Config::load(&project_dir, true)?;
            build::run(&cfg, &formats)
        }
        Command::MdToTex { input, output } => {
            let cfg = Config::load(&project_dir, false)?;
            md_to_tex(&cfg, input, output)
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
    }
}

fn md_to_tex(cfg: &Config, input: Option<PathBuf>, output: Option<PathBuf>) -> Result<()> {
    let converter = Converter::new(&cfg.build_dir)?;
    let input = input.unwrap_or_else(|| cfg.md_dir.clone());

    if input.is_dir() {
        let output = output.unwrap_or_else(|| cfg.chapters_dir.clone());
        return converter.convert_dir(&input, &output);
    }
    if !input.is_file() {
        anyhow::bail!("File non trovato: {}", input.display());
    }
    let output = output.unwrap_or_else(|| input.with_extension("tex"));
    converter.convert_file(&input, &output)
}
