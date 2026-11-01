//! Utilità su testo e AST di Pandoc.

use serde_json::Value;

/// Spazio "alla Lua" (`%s`): spazio, tab, newline, ritorno carrello, VT, FF.
pub fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c')
}

/// Equivalente di `s:match("^%s*(.-)%s*$")`.
pub fn trim_ws(s: &str) -> &str {
    s.trim_matches(is_ws)
}

/// Rimuove tutti gli spazi (equivalente di `s:gsub("%s+", "")`).
pub fn strip_ws(s: &str) -> String {
    s.chars().filter(|c| !is_ws(*c)).collect()
}

/// Tipo (`"t"`) di un nodo AST, stringa vuota se assente.
pub fn node_type(v: &Value) -> &str {
    v.get("t").and_then(Value::as_str).unwrap_or("")
}

fn str_at(c: Option<&Value>, i: usize) -> &str {
    c.and_then(|c| c.get(i))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Testo semplice di un nodo o di una lista di nodi
/// (equivalente di `pandoc.utils.stringify`).
pub fn stringify(v: &Value) -> String {
    let mut out = String::new();
    walk(v, &mut out);
    out
}

/// Come [`stringify`], ma per una slice di nodi.
pub fn stringify_all(nodes: &[Value]) -> String {
    let mut out = String::new();
    for n in nodes {
        walk(n, &mut out);
    }
    out
}

fn walk(v: &Value, out: &mut String) {
    match v {
        Value::Array(items) => items.iter().for_each(|x| walk(x, out)),
        Value::Object(map) => {
            let t = map.get("t").and_then(Value::as_str).unwrap_or("");
            let c = map.get("c");
            match t {
                "Str" => out.push_str(c.and_then(Value::as_str).unwrap_or("")),
                "Space" | "SoftBreak" | "LineBreak" => out.push(' '),
                "Code" | "Math" => out.push_str(str_at(c, 1)),
                "RawInline" => {
                    if str_at(c, 0) == "html" && str_at(c, 1).starts_with("<br") {
                        out.push(' ');
                    }
                }
                "Note" | "CodeBlock" | "RawBlock" => {}
                "Quoted" => {
                    let single = c
                        .and_then(|c| c.get(0))
                        .and_then(|q| q.get("t"))
                        .and_then(Value::as_str)
                        == Some("SingleQuote");
                    let (open, close) = if single {
                        ('\u{2018}', '\u{2019}')
                    } else {
                        ('\u{201c}', '\u{201d}')
                    };
                    out.push(open);
                    if let Some(inner) = c.and_then(|c| c.get(1)) {
                        walk(inner, out);
                    }
                    out.push(close);
                }
                // c = [attr, inlines, ...]
                "Link" | "Image" | "Span" | "Cite" => {
                    if let Some(inner) = c.and_then(|c| c.get(1)) {
                        walk(inner, out);
                    }
                }
                _ => {
                    if let Some(c) = c {
                        walk(c, out);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Escape dei caratteri speciali di LaTeX in un testo semplice (titoli, etichette).
///
/// A differenza del filtro Lua originale, `\`, `~` e `^` producono comandi
/// validi (`\textbackslash{}`, `\textasciitilde{}`, `\textasciicircum{}`)
/// invece di sequenze che LaTeX interpreta come accenti.
pub fn escape_latex(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\textbackslash{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '$' | '&' | '%' | '_' | '#' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn escape_basic() {
        assert_eq!(escape_latex("C# & 50%"), "C\\# \\& 50\\%");
        assert_eq!(escape_latex("a_b{c}"), "a\\_b\\{c\\}");
        assert_eq!(escape_latex("a\\b"), "a\\textbackslash{}b");
        assert_eq!(escape_latex("~^"), "\\textasciitilde{}\\textasciicircum{}");
    }

    #[test]
    fn stringify_inlines() {
        let v = json!([
            {"t":"Str","c":"[!note]"},
            {"t":"Space"},
            {"t":"Emph","c":[{"t":"Str","c":"Titolo"}]},
            {"t":"SoftBreak"},
            {"t":"Code","c":[["",[],[]],"x"]}
        ]);
        assert_eq!(stringify(&v), "[!note] Titolo x");
    }

    #[test]
    fn stringify_image_alt() {
        let v =
            json!([{"t":"Image","c":[["",[],[]],[{"t":"Str","c":"230"}],["a.png","wikilink"]]}]);
        assert_eq!(stringify(&v), "230");
    }

    #[test]
    fn trims_like_lua() {
        assert_eq!(trim_ws("  a b \t"), "a b");
        assert_eq!(strip_ws(" 1 0 0 "), "100");
    }
}
