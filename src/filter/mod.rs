//! Filtro sull'AST JSON di Pandoc (porting di `obsidian_to_latex.lua`).
//!
//! Il flusso è: `pandoc -t json` -> [`apply`] -> `pandoc -f json -t latex`.
//! Come nel filtro Lua originale, le trasformazioni sono passate separate e
//! in questo ordine (ognuna visita l'albero dal basso verso l'alto):
//!
//! 1. metadati (`lstlanguages` per linguaggi personalizzati)
//! 2. callout di layout `[!aside]` e `[!2colum]` (prima delle immagini, che le
//!    trasformerebbero in `figure`, non ammessa dentro un `minipage`)
//! 3. immagini -> `figure` LaTeX con larghezza
//! 4. callout `[!tipo]` -> ambienti della classe
//! 5. codice: blocchi -> `ubcode` / `mermaid`, inline non ASCII -> `\JetBrains`

mod code;
mod images;
pub mod langs;

use code::{code, custom_languages};
mod aside;
mod columns;

use aside::aside;
pub use aside::aside_size;
use columns::two_columns;
use images::{image, safe_images, webp_to_png};

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::text::{escape_latex, node_type, stringify_all, trim_ws};

/// `[!tipo]` all'inizio della riga.
pub(super) static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[!([^\]]+)\]").unwrap());
/// `[!tipo]` più gli spazi che lo seguono.
pub(super) static TAG_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[![^\]]+\]\s*").unwrap());
/// Applica tutte le trasformazioni al documento Pandoc (formato JSON).
pub fn apply(doc: &mut Value) {
    let custom = custom_languages(doc);

    walk_pass(doc, &mut |node| aside(node).or_else(|| two_columns(node)));
    walk_pass(doc, &mut image);
    walk_pass(doc, &mut callout);
    walk_pass(doc, &mut |node| code(node, &custom));
}

// ============================================================
//  Attraversamento
// ============================================================

/// Visita ricorsiva dal basso verso l'alto. Per ogni lista di nodi, `f` può
/// sostituire un nodo con zero o più nodi (`Some`) oppure lasciarlo (`None`).
pub(super) fn walk_pass(v: &mut Value, f: &mut dyn FnMut(&Value) -> Option<Vec<Value>>) {
    match v {
        Value::Array(items) => {
            for item in items.iter_mut() {
                walk_pass(item, f);
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items.drain(..) {
                match f(&item) {
                    Some(replacement) => out.extend(replacement),
                    None => out.push(item),
                }
            }
            *items = out;
        }
        Value::Object(map) => {
            for (_, child) in map.iter_mut() {
                walk_pass(child, f);
            }
        }
        _ => {}
    }
}

pub(super) fn raw_block(text: impl Into<String>) -> Value {
    json!({"t": "RawBlock", "c": ["tex", text.into()]})
}

fn raw_inline(text: impl Into<String>) -> Value {
    json!({"t": "RawInline", "c": ["tex", text.into()]})
}

pub(super) fn plain(inlines: Vec<Value>) -> Value {
    json!({"t": "Plain", "c": inlines})
}

/// Prima riga (fino al primo `SoftBreak`/`LineBreak`) e resto di un paragrafo.
pub(super) fn split_first_line(inlines: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let mut title = Vec::new();
    let mut rest = Vec::new();
    let mut in_title = true;
    for inline in inlines {
        if in_title {
            if matches!(node_type(inline), "SoftBreak" | "LineBreak") {
                in_title = false;
            } else {
                title.push(inline.clone());
            }
        } else {
            rest.push(inline.clone());
        }
    }
    (title, rest)
}

/// Contenuto di un blockquote il cui primo blocco è un paragrafo non vuoto.
pub(super) fn quote_parts(node: &Value) -> Option<(&Vec<Value>, &Vec<Value>)> {
    if node_type(node) != "BlockQuote" {
        return None;
    }
    let content = node.get("c")?.as_array()?;
    let first = content.first()?;
    if !matches!(node_type(first), "Para" | "Plain") {
        return None;
    }
    let inlines = first.get("c")?.as_array()?;
    if inlines.is_empty() {
        return None;
    }
    Some((content, inlines))
}

// ============================================================
//  Callout [!tipo]
// ============================================================

fn callout(node: &Value) -> Option<Vec<Value>> {
    let (content, inlines) = quote_parts(node)?;

    let (title_inlines, mut body) = split_first_line(inlines);
    let first_line = stringify_all(&title_inlines);
    let kind = TAG_RE.captures(&first_line)?[1].to_lowercase();
    let env = langs::callout_environment(trim_ws(&kind))?;

    let raw_title = TAG_PREFIX_RE.replace(&first_line, "");
    let title = escape_latex(trim_ws(&raw_title));

    // \begin{ambiente}{titolo} come primo elemento del primo paragrafo
    body.insert(0, raw_inline(format!("\\begin{{{env}}}{{{title}}}")));

    let mut blocks = vec![plain(body)];
    blocks.extend(content.iter().skip(1).cloned());
    blocks.push(raw_block(format!("\\end{{{env}}}")));
    Some(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_blockquote_is_untouched() {
        let quote = json!({"t":"BlockQuote","c":[{"t":"Para","c":[{"t":"Str","c":"ciao"}]}]});
        assert!(callout(&quote).is_none());
        assert!(aside(&quote).is_none());
    }

    #[test]
    fn callout_with_title() {
        let quote = json!({"t":"BlockQuote","c":[{"t":"Para","c":[
            {"t":"Str","c":"[!warning]"},{"t":"Space"},{"t":"Str","c":"Attenzione_1"},
            {"t":"SoftBreak"},{"t":"Str","c":"testo"}
        ]}]});
        let out = callout(&quote).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0]["c"][0]["c"][1].as_str().unwrap(),
            "\\begin{warningbox}{Attenzione\\_1}"
        );
        assert_eq!(out[1]["c"][1].as_str().unwrap(), "\\end{warningbox}");
    }

    #[test]
    fn unknown_callout_kind_is_untouched() {
        let quote = json!({"t":"BlockQuote","c":[{"t":"Para","c":[{"t":"Str","c":"[!boh]"}]}]});
        assert!(callout(&quote).is_none());
    }
}
