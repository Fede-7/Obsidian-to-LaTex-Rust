//! Blocchi di codice: linguaggi per `listings`, codice inline con caratteri non ASCII.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::aside::trim_trailing_newlines;
use super::{langs, raw_block};
use crate::text::{escape_latex, node_type, stringify, trim_ws};

/// Mappature personalizzate dai metadati YAML (`lstlanguages: {fence: linguaggio}`).
pub(super) fn custom_languages(doc: &Value) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(entries) = doc
        .pointer("/meta/lstlanguages/c")
        .and_then(Value::as_object)
    else {
        return map;
    };
    for (lang, value) in entries {
        let mapped = match node_type(value) {
            "MetaString" => value.get("c").and_then(Value::as_str).map(str::to_string),
            "MetaBool" => value
                .get("c")
                .and_then(Value::as_bool)
                .map(|b| b.to_string()),
            "MetaInlines" | "MetaBlocks" => value.get("c").map(stringify),
            _ => None,
        };
        if let Some(mapped) = mapped {
            map.insert(lang.to_lowercase(), mapped);
        }
    }
    map
}

/// Escape per il codice inline composto con `\JetBrains` (testo, non verbatim).
fn escape_inline_code(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\textbackslash{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '"' => out.push_str("\\textquotedbl{}"),
            '$' | '&' | '%' | '_' | '#' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Avvolge ogni sequenza di caratteri non ASCII in `(*@ ... @*)`, l'escape di
/// `listings` (`escapeinside` nella classe): senza, LuaLaTeX va in errore.
fn wrap_nonascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut in_run = false;
    for ch in s.chars() {
        let non_ascii = !ch.is_ascii();
        if non_ascii && !in_run {
            out.push_str("(*@");
        } else if !non_ascii && in_run {
            out.push_str("@*)");
        }
        in_run = non_ascii;
        out.push(ch);
    }
    if in_run {
        out.push_str("@*)");
    }
    out
}

/// Codice: i blocchi e, solo se contengono caratteri non ASCII, il codice inline
/// (Pandoc userebbe `\lstinline`, che con LuaLaTeX fallisce su quei caratteri).
pub(super) fn code(node: &Value, custom: &HashMap<String, String>) -> Option<Vec<Value>> {
    match node_type(node) {
        "Code" => {
            let text = node.pointer("/c/1").and_then(Value::as_str)?;
            if text.is_ascii() {
                return None;
            }
            Some(vec![json!({
                "t": "RawInline",
                "c": ["latex", format!("{{\\JetBrains {}}}", escape_inline_code(text))]
            })])
        }
        "CodeBlock" => code_block(node, custom),
        _ => None,
    }
}

/// Ogni blocco di codice diventa
/// `\begin{ubcode}{<linguaggio listings>}{<etichetta>} ... \end{ubcode}`
/// (ambiente definito in `unina_doc_class.cls`); i blocchi `mermaid` diventano
/// l'ambiente `mermaid`. Si emette LaTeX diretto perché Pandoc, per i linguaggi
/// che non conosce, scrive un `lstlisting` senza `language=` e il codice perde i colori.
fn code_block(node: &Value, custom: &HashMap<String, String>) -> Option<Vec<Value>> {
    if node_type(node) != "CodeBlock" {
        return None;
    }
    let fence = node
        .pointer("/c/0/1/0")
        .and_then(Value::as_str)
        .unwrap_or("");
    let body = node.pointer("/c/1").and_then(Value::as_str).unwrap_or("");

    if fence.to_lowercase() == "mermaid" {
        return Some(vec![raw_block(format!(
            "\\begin{{mermaid}}\n{body}\n\\end{{mermaid}}"
        ))]);
    }

    let key = trim_ws(&fence.to_lowercase()).to_string();
    let lang = custom
        .get(&key)
        .map(String::as_str)
        .or_else(|| langs::listings_language(&key))
        .unwrap_or("");
    let label = match langs::display_name(&key) {
        Some(name) => name.to_string(),
        None => capitalize(fence),
    };
    let label = escape_latex(&label);

    let text = trim_trailing_newlines(body);
    if text.is_empty() {
        return None;
    }
    let text = wrap_nonascii(text);

    Some(vec![raw_block(format!(
        "\\begin{{ubcode}}{{{lang}}}{{{label}}}\n{text}\n\\end{{ubcode}}"
    ))])
}

/// Il fence con la prima lettera maiuscola (vuoto se il fence è vuoto).
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_block_languages() {
        let block = |lang: &str, text: &str| json!({"t":"CodeBlock","c":[["",[lang],[]],text]});
        let custom = HashMap::new();

        let out = code_block(&block("JavaScript ", "let x;\n\n"), &custom).unwrap();
        assert_eq!(
            out[0]["c"][1].as_str().unwrap(),
            "\\begin{ubcode}{JavaScript}{JavaScript}\nlet x;\n\\end{ubcode}"
        );

        // linguaggio sconosciuto: nessun colore ma etichetta con la prima maiuscola
        let out = code_block(&block("zig", "const a = 1;"), &custom).unwrap();
        assert_eq!(
            out[0]["c"][1].as_str().unwrap(),
            "\\begin{ubcode}{}{Zig}\nconst a = 1;\n\\end{ubcode}"
        );

        // blocco vuoto: lasciato com'è
        assert!(code_block(&block("python", "\n"), &custom).is_none());

        // mermaid: ambiente mermaid
        let out = code_block(&block("mermaid", "graph TD\nA-->B\n"), &custom).unwrap();
        assert_eq!(
            out[0]["c"][1].as_str().unwrap(),
            "\\begin{mermaid}\ngraph TD\nA-->B\n\n\\end{mermaid}"
        );
    }

    #[test]
    fn custom_language_from_metadata() {
        let doc = json!({"meta": {"lstlanguages": {"t":"MetaMap","c":{
            "Zig": {"t":"MetaInlines","c":[{"t":"Str","c":"C"}]},
            "foo": {"t":"MetaString","c":"bash"}
        }}}, "blocks": []});
        let custom = custom_languages(&doc);
        assert_eq!(custom.get("zig").map(String::as_str), Some("C"));
        assert_eq!(custom.get("foo").map(String::as_str), Some("bash"));
    }
}
