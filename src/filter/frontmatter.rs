//! Frontmatter della nota (`title`, `author`, `date`, `abstract`).
//!
//! - `title` sostituisce il titolo di primo livello (o lo aggiunge in cima);
//! - `author` e `date` diventano una riga sotto il titolo;
//! - `abstract` diventa una citazione sotto la riga.
//!
//! Copertina e `main.tex` restano del progetto: questi campi valgono per il capitolo.

use serde_json::{json, Value};

use crate::text::node_type;

pub(super) fn frontmatter(doc: &mut Value) {
    let meta = doc.get("meta").cloned().unwrap_or(Value::Null);
    let title = meta_inlines(&meta, "title");
    let authors = meta_authors(&meta);
    let date = meta_inlines(&meta, "date");
    let abstract_blocks = meta_blocks(&meta, "abstract");
    if title.is_none() && authors.is_empty() && date.is_none() && abstract_blocks.is_empty() {
        return;
    }
    let Some(blocks) = doc.get_mut("blocks").and_then(Value::as_array_mut) else {
        return;
    };

    let mut heading = blocks.iter().position(is_level_one_heading);
    if let Some(title) = title {
        match heading {
            Some(i) => blocks[i]["c"][2] = Value::Array(title),
            None => {
                blocks.insert(0, json!({"t": "Header", "c": [1, ["", [], []], title]}));
                heading = Some(0);
            }
        }
    }

    let mut extra = Vec::new();
    let mut byline: Vec<Vec<Value>> = Vec::new();
    if !authors.is_empty() {
        byline.push(join(authors, ", "));
    }
    if let Some(date) = date {
        byline.push(date);
    }
    if !byline.is_empty() {
        extra.push(json!({"t": "Para", "c": join(byline, " · ")}));
    }
    if !abstract_blocks.is_empty() {
        extra.push(json!({"t": "BlockQuote", "c": abstract_blocks}));
    }
    let at = heading.map_or(0, |i| i + 1);
    blocks.splice(at..at, extra);
}

fn is_level_one_heading(block: &Value) -> bool {
    node_type(block) == "Header" && block["c"][0] == 1
}

/// Inline di un campo di frontmatter (`MetaInlines` o `MetaString`).
fn meta_inlines(meta: &Value, key: &str) -> Option<Vec<Value>> {
    let field = meta.get(key)?;
    match node_type(field) {
        "MetaInlines" => field["c"].as_array().cloned(),
        "MetaString" => Some(text(field["c"].as_str()?)),
        _ => None,
    }
}

/// Autori: una lista di `MetaInlines`, oppure un solo valore.
fn meta_authors(meta: &Value) -> Vec<Vec<Value>> {
    let Some(field) = meta.get("author") else {
        return Vec::new();
    };
    match node_type(field) {
        "MetaList" => field["c"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(meta_inlines_value)
            .collect(),
        _ => meta_inlines(meta, "author").into_iter().collect(),
    }
}

fn meta_inlines_value(item: &Value) -> Option<Vec<Value>> {
    match node_type(item) {
        "MetaInlines" => item["c"].as_array().cloned(),
        "MetaString" => Some(text(item["c"].as_str()?)),
        _ => None,
    }
}

/// Blocchi di un campo di frontmatter (`MetaBlocks`), come `abstract`.
fn meta_blocks(meta: &Value, key: &str) -> Vec<Value> {
    match meta.get(key) {
        Some(field) if node_type(field) == "MetaBlocks" => {
            field["c"].as_array().cloned().unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Testo come inline Pandoc: parole separate da `Space`.
fn text(s: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, word) in s.split_whitespace().enumerate() {
        if i > 0 {
            out.push(json!({"t": "Space"}));
        }
        out.push(json!({"t": "Str", "c": word}));
    }
    out
}

/// Unisce più liste di inline con un separatore di testo.
fn join(parts: Vec<Vec<Value>>, sep: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 {
            out.extend(text(sep));
        }
        out.extend(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::stringify_all;

    fn doc(meta: Value, blocks: Value) -> Value {
        json!({"pandoc-api-version": [1, 23], "meta": meta, "blocks": blocks})
    }

    fn heading(text: &str) -> Value {
        json!({"t": "Header", "c": [1, ["", [], []], [{"t": "Str", "c": text}]]})
    }

    #[test]
    fn title_replaces_the_first_heading() {
        let mut d = doc(
            json!({"title": {"t": "MetaInlines", "c": [{"t": "Str", "c": "Nuovo"}]}}),
            json!([heading("Vecchio")]),
        );
        frontmatter(&mut d);
        let blocks = d["blocks"].as_array().unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            stringify_all(blocks[0]["c"][2].as_array().unwrap()),
            "Nuovo"
        );
    }

    #[test]
    fn title_is_added_when_there_is_no_heading() {
        let mut d = doc(
            json!({"title": {"t": "MetaString", "c": "Solo titolo"}}),
            json!([{"t": "Para", "c": [{"t": "Str", "c": "testo"}]}]),
        );
        frontmatter(&mut d);
        let blocks = d["blocks"].as_array().unwrap();
        assert_eq!(node_type(&blocks[0]), "Header");
        assert_eq!(
            stringify_all(blocks[0]["c"][2].as_array().unwrap()),
            "Solo titolo"
        );
        assert_eq!(node_type(&blocks[1]), "Para");
    }

    #[test]
    fn author_date_and_abstract_follow_the_title() {
        let mut d = doc(
            json!({
                "title": {"t": "MetaInlines", "c": [{"t": "Str", "c": "T"}]},
                "author": {"t": "MetaList", "c": [
                    {"t": "MetaInlines", "c": [{"t": "Str", "c": "Ada"}]},
                    {"t": "MetaInlines", "c": [{"t": "Str", "c": "Alan"}]}
                ]},
                "date": {"t": "MetaInlines", "c": [{"t": "Str", "c": "2026"}]},
                "abstract": {"t": "MetaBlocks", "c": [{"t": "Para", "c": [{"t": "Str", "c": "Riassunto"}]}]}
            }),
            json!([{"t": "Para", "c": [{"t": "Str", "c": "corpo"}]}]),
        );
        frontmatter(&mut d);
        let blocks = d["blocks"].as_array().unwrap();
        let kinds: Vec<&str> = blocks.iter().map(node_type).collect();
        assert_eq!(kinds, ["Header", "Para", "BlockQuote", "Para"]);
        let words: Vec<&str> = blocks[1]["c"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["c"].as_str())
            .collect();
        assert_eq!(words, ["Ada", ",", "Alan", "·", "2026"]);
    }

    #[test]
    fn notes_without_frontmatter_are_untouched() {
        let original = doc(json!({}), json!([heading("Titolo")]));
        let mut d = original.clone();
        frontmatter(&mut d);
        assert_eq!(d, original);
    }
}
