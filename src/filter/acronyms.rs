//! Glossario con espansione delle sigle: alla prima comparsa di una sigla in
//! ogni nota diventa `descrizione (SIGLA)`, le comparse successive restano `SIGLA`.
//!
//! Lavora solo sul testo normale: titoli, didascalie, codice, formule e
//! blocchi grezzi vengono lasciati intatti. La prima comparsa è quella nell'ordine
//! del documento; ogni nota è convertita in modo indipendente, quindi la
//! "prima comparsa" è per nota.

use std::collections::HashSet;

use regex::Regex;
use serde_json::{json, Value};

use crate::text::node_type;

/// Nodi di cui non si tocca il contenuto (titoli, didascalie, codice, formule).
const SKIP: &[&str] = &[
    "Header",
    "Code",
    "CodeBlock",
    "RawInline",
    "RawBlock",
    "Math",
    "Image",
    "Figure",
    "Table",
];

/// Applica il glossario all'intero corpo del documento (non ai metadati).
pub fn acronyms(doc: &mut Value, glossary: &[(String, String)]) {
    if glossary.is_empty() {
        return;
    }
    let Some(pattern) = pattern(glossary) else {
        return;
    };
    let mut seen = HashSet::new();
    if let Some(blocks) = doc.get_mut("blocks") {
        visit(blocks, glossary, &pattern, &mut seen);
    }
}

/// Alternativa di tutte le sigle come parole intere, dalla più lunga alla più corta.
fn pattern(glossary: &[(String, String)]) -> Option<Regex> {
    let mut siglas: Vec<&str> = glossary.iter().map(|(s, _)| s.as_str()).collect();
    siglas.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let alternatives: Vec<String> = siglas.iter().map(|s| regex::escape(s)).collect();
    Regex::new(&format!(r"\b(?:{})\b", alternatives.join("|"))).ok()
}

fn visit(
    v: &mut Value,
    glossary: &[(String, String)],
    pattern: &Regex,
    seen: &mut HashSet<String>,
) {
    match v {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for mut item in items.drain(..) {
                if node_type(&item) == "Str" {
                    if let Some(replacement) = expand(&item, glossary, pattern, seen) {
                        out.extend(replacement);
                        continue;
                    }
                }
                if !SKIP.contains(&node_type(&item)) {
                    visit(&mut item, glossary, pattern, seen);
                }
                out.push(item);
            }
            *items = out;
        }
        Value::Object(map) => {
            for (_, child) in map.iter_mut() {
                visit(child, glossary, pattern, seen);
            }
        }
        _ => {}
    }
}

/// Un `Str` con almeno una sigla alla prima comparsa -> sequenza di inline.
/// `None` se non cambia nulla.
fn expand(
    node: &Value,
    glossary: &[(String, String)],
    pattern: &Regex,
    seen: &mut HashSet<String>,
) -> Option<Vec<Value>> {
    let text = node.get("c")?.as_str()?;
    let mut out = Vec::new();
    let mut last = 0;
    let mut changed = false;
    for m in pattern.find_iter(text) {
        let sigla = m.as_str();
        if !seen.insert(sigla.to_string()) {
            continue; // già comparsa in questa nota: resta la sigla
        }
        let Some((_, desc)) = glossary.iter().find(|(s, _)| s == sigla) else {
            continue;
        };
        changed = true;
        push_text(&mut out, &text[last..m.start()]);
        push_text(&mut out, &format!("{desc} ({sigla})"));
        last = m.end();
    }
    if !changed {
        return None;
    }
    push_text(&mut out, &text[last..]);
    Some(out)
}

/// Testo come `Str` e `Space` (Pandoc non vuole spazi dentro un `Str`).
fn push_text(out: &mut Vec<Value>, text: &str) {
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 {
            out.push(json!({"t": "Space"}));
        }
        if !word.is_empty() {
            out.push(json!({"t": "Str", "c": word}));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn glossary() -> Vec<(String, String)> {
        vec![
            ("LLM".into(), "Large Language Model".into()),
            ("RAG".into(), "Retrieval-Augmented Generation".into()),
        ]
    }

    fn para(inlines: Vec<Value>) -> Value {
        json!({"t": "Para", "c": inlines})
    }

    fn word(s: &str) -> Value {
        json!({"t": "Str", "c": s})
    }

    fn doc(blocks: Vec<Value>) -> Value {
        json!({"blocks": blocks, "meta": {}})
    }

    /// Testo piatto dei soli `Str` e `Space` di un paragrafo, per le asserzioni.
    fn flat(block: &Value) -> String {
        block["c"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| match node_type(i) {
                "Space" => " ".to_string(),
                _ => i["c"].as_str().unwrap_or("").to_string(),
            })
            .collect()
    }

    #[test]
    fn first_occurrence_is_expanded_then_only_the_sigla() {
        let mut d = doc(vec![para(vec![
            word("Un"),
            json!({"t":"Space"}),
            word("LLM"),
            json!({"t":"Space"}),
            word("e"),
            json!({"t":"Space"}),
            word("poi"),
            json!({"t":"Space"}),
            word("LLM"),
        ])]);
        acronyms(&mut d, &glossary());
        assert_eq!(
            flat(&d["blocks"][0]),
            "Un Large Language Model (LLM) e poi LLM"
        );
    }

    #[test]
    fn match_only_whole_words_and_keeps_punctuation() {
        let mut d = doc(vec![para(vec![
            word("LLMs"),
            json!({"t":"Space"}),
            word("(RAG)."),
        ])]);
        acronyms(&mut d, &glossary());
        assert_eq!(
            flat(&d["blocks"][0]),
            "LLMs (Retrieval-Augmented Generation (RAG))."
        );
    }

    #[test]
    fn each_note_expands_its_own_first_occurrence() {
        let mut first = doc(vec![para(vec![word("RAG")])]);
        let mut second = doc(vec![para(vec![word("RAG")])]);
        acronyms(&mut first, &glossary());
        acronyms(&mut second, &glossary());
        assert_eq!(
            flat(&first["blocks"][0]),
            "Retrieval-Augmented Generation (RAG)"
        );
        assert_eq!(
            flat(&second["blocks"][0]),
            "Retrieval-Augmented Generation (RAG)"
        );
    }

    #[test]
    fn headings_code_captions_and_math_are_left_alone() {
        let header = json!({"t":"Header","c":[1,["",[],[]],[word("LLM")]]});
        let code = json!({"t":"Code","c":[["",[],[]],"LLM"]});
        let math = json!({"t":"Math","c":[{"t":"InlineMath"},"LLM"]});
        let image = json!({"t":"Image","c":[["",[],[]],[word("LLM")],["x.png",""]]});
        let mut d = doc(vec![
            header,
            para(vec![
                code,
                json!({"t":"Space"}),
                math,
                json!({"t":"Space"}),
                image,
            ]),
        ]);
        acronyms(&mut d, &glossary());
        assert_eq!(d["blocks"][0]["c"][2][0]["c"], "LLM");
        let inlines = d["blocks"][1]["c"].as_array().unwrap();
        assert_eq!(inlines[0]["t"], "Code");
        assert_eq!(inlines[2]["t"], "Math");
        assert_eq!(inlines[4]["c"][1][0]["c"], "LLM");
    }

    #[test]
    fn empty_glossary_changes_nothing() {
        let mut d = doc(vec![para(vec![word("LLM")])]);
        let before = d.clone();
        acronyms(&mut d, &[]);
        assert_eq!(d, before);
    }
}
