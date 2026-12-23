//! Conversione di note Obsidian in un documento LaTeX.
//!
//! Porting in Rust degli script di `build/` (bash + filtro Lua per Pandoc):
//!
//! * [`filter`]  – filtro sull'AST JSON di Pandoc (callout, aside, 2colum, immagini, codice)
//! * [`convert`] – Markdown -> frammenti `.tex` (Pandoc + filtro + post-processing), parallelo e incrementale
//! * [`build`]   – collegamenti alle note, Mermaid, compilazione LuaLaTeX per formato
//! * [`cache`]   – manifest della build incrementale e impronte
//! * [`proc`]    – processi esterni con timeout e stderr catturato
//! * [`watch`]   – ricompilazione automatica
//! * [`sync`]    – controllo di allineamento con il progetto originale
//! * [`images`]  – conversione `.webp` -> `.png`
//! * [`config`]  – lettura di `.env` e risoluzione dei path
//! * [`text`]    – utilità su testo/AST (stringify, escape LaTeX)

pub mod assets;
pub mod build;
pub mod cache;
pub mod check;
pub mod config;
pub mod convert;
pub mod doctor;
pub mod export;
pub mod filter;
pub mod images;
pub mod logging;
pub mod proc;
pub mod sync;
pub mod text;
pub mod watch;
