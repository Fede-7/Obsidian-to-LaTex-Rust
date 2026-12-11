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

/// Ambiente LaTeX che disegna un blocco di diagramma, in base alla lingua del blocco:
/// `mermaid`, `dot`/`graphviz` (Graphviz), `plantuml`/`puml`, `tikz`.
pub(super) fn diagram_env(fence: &str) -> Option<&'static str> {
    match fence.to_lowercase().as_str() {
        "mermaid" => Some("mermaid"),
        "dot" | "graphviz" => Some("ubdot"),
        "plantuml" | "puml" => Some("ubplantuml"),
        "tikz" => Some("ubtikz"),
        _ => None,
    }
}

/// Un blocco TikZ va racchiuso in `tikzpicture` se non lo contiene già e il primo
/// ambiente che incontra non è autonomo: nessun ambiente, un grafico pgfplots
/// (`axis`, `groupplot`) o un `scope`. Altri ambienti (`tikzcd`, `forest`, …) restano com'è.
fn tikz_needs_picture(body: &str) -> bool {
    let Some(start) = body.find("\\begin{") else {
        return true;
    };
    let name = body[start + 7..].split('}').next().unwrap_or("");
    name != "tikzpicture"
        && (name.ends_with("axis")
            || matches!(
                name,
                "groupplot" | "scope" | "pgfonlayer" | "pgfinterruptboundingbox"
            ))
}

/// LaTeX di un diagramma, oppure `None` se `fence` non è un diagramma.
///
/// PlantUML senza `@startuml` e TikZ senza ambiente vengono completati, così nelle
/// note basta scrivere il contenuto. Per `mermaid` il testo resta identico a prima:
/// il PDF del diagramma è nominato con l'MD5 del sorgente.
pub(super) fn diagram_latex(fence: &str, body: &str) -> Option<String> {
    let env = diagram_env(fence)?;
    let trimmed = body.trim_end_matches('\n');
    let body = match env {
        "ubplantuml" if !body.contains("@start") => format!("@startuml\n{trimmed}\n@enduml"),
        "ubtikz" if tikz_needs_picture(body) => {
            format!("\\begin{{tikzpicture}}\n{trimmed}\n\\end{{tikzpicture}}")
        }
        _ => body.to_string(),
    };
    Some(format!("\\begin{{{env}}}\n{body}\n\\end{{{env}}}"))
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

    if let Some(latex) = diagram_latex(fence, body) {
        return Some(vec![raw_block(latex)]);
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
    fn other_diagrams_become_their_environments() {
        let block = |lang: &str, text: &str| json!({"t":"CodeBlock","c":[["",[lang],[]],text]});
        let custom = HashMap::new();
        let out = code_block(&block("dot", "digraph { a -> b }\n"), &custom).unwrap();
        assert_eq!(
            out[0]["c"][1].as_str().unwrap(),
            "\\begin{ubdot}\ndigraph { a -> b }\n\n\\end{ubdot}"
        );
        // alias
        assert_eq!(diagram_env("Graphviz"), Some("ubdot"));
        assert_eq!(diagram_env("puml"), Some("ubplantuml"));
        assert_eq!(diagram_env("python"), None);

        // PlantUML: @startuml/@enduml aggiunti se mancano, rispettati se presenti
        let l = diagram_latex("plantuml", "A -> B\n").unwrap();
        assert_eq!(
            l,
            "\\begin{ubplantuml}\n@startuml\nA -> B\n@enduml\n\\end{ubplantuml}"
        );
        let l = diagram_latex("plantuml", "@startuml\nA -> B\n@enduml\n").unwrap();
        assert!(!l.contains("@startuml\n@startuml"));

        // TikZ: tikzpicture aggiunto se manca, rispettato se presente
        let l = diagram_latex("tikz", "\\draw (0,0) -- (1,1);").unwrap();
        assert_eq!(
            l,
            "\\begin{ubtikz}\n\\begin{tikzpicture}\n\\draw (0,0) -- (1,1);\n\\end{tikzpicture}\n\\end{ubtikz}"
        );
        let l = diagram_latex(
            "tikz",
            "\\begin{tikzpicture}\\draw (0,0);\\end{tikzpicture}",
        )
        .unwrap();
        assert_eq!(l.matches("\\begin{tikzpicture}").count(), 1);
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

    #[test]
    fn tikz_is_wrapped_only_when_needed() {
        let wrapped = |b: &str| {
            diagram_latex("tikz", b)
                .unwrap()
                .contains("\\begin{tikzpicture}")
        };
        assert!(wrapped("\\draw (0,0) -- (1,1);"));
        assert!(wrapped(
            "\\begin{axis}\n\\addplot3[surf]{x*y};\n\\end{axis}"
        ));
        assert!(wrapped("\\begin{scope}\\draw (0,0);\\end{scope}"));
        let full = "\\begin{tikzpicture}\\draw (0,0);\\end{tikzpicture}";
        assert_eq!(
            diagram_latex("tikz", full)
                .unwrap()
                .matches("tikzpicture")
                .count(),
            2
        );
        assert!(!wrapped("\\begin{tikzcd} A \\arrow[r] & B \\end{tikzcd}"));
    }
}
