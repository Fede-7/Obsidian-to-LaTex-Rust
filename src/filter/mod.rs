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

mod callout;
mod code;
mod frontmatter;
mod images;
pub mod langs;

use callout::callout;
use code::{code, custom_languages, diagram_env, diagram_latex};
use frontmatter::frontmatter;
mod acronyms;
mod appendix;
mod aside;
mod columns;
mod equations;

use aside::aside;
pub use aside::aside_size;
use columns::two_columns;
use images::{crossref, crossref_cite, image, safe_images, webp_to_png};

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::text::node_type;

/// `[!tipo]` all'inizio della riga.
pub(super) static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[!([^\]]+)\]").unwrap());
/// `[!tipo]` più gli spazi che lo seguono.
pub(super) static TAG_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[![^\]]+\]\s*").unwrap());
/// Applica tutte le trasformazioni al documento Pandoc (formato JSON), senza glossario.
pub fn apply(doc: &mut Value) {
    apply_with_glossary(doc, &[]);
}

/// Come [`apply`], con il glossario `(sigla, descrizione)` da `acronyms.txt`.
pub fn apply_with_glossary(doc: &mut Value, glossary: &[(String, String)]) {
    frontmatter(doc);
    appendix::appendix(doc);
    let custom = custom_languages(doc);

    walk_pass(doc, &mut |node| aside(node).or_else(|| two_columns(node)));
    walk_pass(doc, &mut image);
    walk_pass(doc, &mut crossref);
    walk_pass(doc, &mut crossref_cite);
    equations::apply_equations(doc);
    acronyms::acronyms(doc, glossary);
    walk_pass(doc, &mut callout);
    walk_pass(doc, &mut |node| code(node, &custom));
}

/// Sostituisce le citazioni Pandoc il cui id non è in `keys` con il loro testo
/// originale (`c[1]`): per esempio `@Service` di Angular non è una citazione.
pub fn drop_unknown_citations(doc: &mut Value, keys: &HashSet<String>) {
    walk_pass(doc, &mut |node| {
        if node_type(node) != "Cite" {
            return None;
        }
        let c = node.get("c")?;
        let citations = c.get(0)?.as_array()?;
        let known = citations.iter().any(|cite| {
            cite.get("citationId")
                .and_then(Value::as_str)
                .is_some_and(|id| keys.contains(id))
        });
        if known {
            return None;
        }
        c.get(1).and_then(Value::as_array).cloned()
    });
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

pub(super) fn raw_inline(text: impl Into<String>) -> Value {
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn unknown_citations_become_plain_text() {
        let mut doc = json!({"blocks":[{"t":"Para","c":[
            {"t":"Str","c":"Il"},
            {"t":"Space"},
            {"t":"Cite","c":[[{"citationId":"Service","citationMode":{"t":"AuthorInText"}}],[{"t":"Str","c":"@Service"}]]},
            {"t":"Space"},
            {"t":"Cite","c":[[{"citationId":"knuth84","citationMode":{"t":"NormalCitation"}}],[{"t":"Str","c":"[@knuth84]"}]]}
        ]}]});
        let keys: HashSet<String> = ["knuth84".to_string()].into_iter().collect();
        drop_unknown_citations(&mut doc, &keys);
        let inlines = doc["blocks"][0]["c"].as_array().unwrap();
        let kinds: Vec<&str> = inlines.iter().map(node_type).collect();
        assert_eq!(kinds, ["Str", "Space", "Str", "Space", "Cite"]);
        assert_eq!(inlines[2]["c"], "@Service");
    }
}
