//! Conversione di note Obsidian in un documento LaTeX.
//!
//! Porting in Rust degli script di `build/` (bash + filtro Lua per Pandoc):
//!
//! * [`filter`]  – filtro sull'AST JSON di Pandoc (callout, aside, immagini, codice)
//! * [`convert`] – Markdown -> frammenti `.tex` (Pandoc + filtro + post-processing)
//! * [`build`]   – collegamenti alle note, Mermaid, compilazione LuaLaTeX per formato
//! * [`images`]  – conversione `.webp` -> `.png`
//! * [`config`]  – lettura di `.env` e risoluzione dei path
//! * [`text`]    – utilità su testo/AST (stringify, escape LaTeX)

pub mod build;
pub mod config;
pub mod convert;
pub mod filter;
pub mod images;
pub mod text;
