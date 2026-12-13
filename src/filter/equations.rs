//! Equazioni numerate: `$$ ... \label{eq:nome} $$` -> `equation` di LaTeX, così
//! il numero compare e `@eq:nome` (in [`super::images::crossref`]) lo richiama.

use serde_json::Value;

use super::{raw_inline, walk_pass};
use crate::text::node_type;

/// Display math con `\label{eq:...}` -> `\begin{equation}...\end{equation}`.
/// Le formule senza etichetta restano come le produce Pandoc.
pub(super) fn equation(node: &Value) -> Option<Vec<Value>> {
    if node_type(node) != "Math" {
        return None;
    }
    let c = node.get("c")?.as_array()?;
    let is_display = c.first()?.get("t")?.as_str()? == "DisplayMath";
    let text = c.get(1)?.as_str()?;
    if !is_display || !text.contains("\\label{eq:") {
        return None;
    }
    Some(vec![raw_inline(format!(
        "\\begin{{equation}}\n{}\n\\end{{equation}}",
        text.trim()
    ))])
}

/// Applica [`equation`] a tutto il documento.
pub(super) fn apply_equations(doc: &mut Value) {
    walk_pass(doc, &mut equation);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn labelled_display_math_becomes_numbered_equation() {
        let node = json!({"t":"Math","c":[{"t":"DisplayMath"},"E = mc^2 \\label{eq:energia}"]});
        let out = equation(&node).unwrap();
        let tex = out[0]["c"][1].as_str().unwrap();
        assert!(tex.starts_with("\\begin{equation}"), "{tex}");
        assert!(tex.contains("\\label{eq:energia}"), "{tex}");
    }

    #[test]
    fn other_math_is_untouched() {
        let inline = json!({"t":"Math","c":[{"t":"InlineMath"},"x^2 \\label{eq:x}"]});
        let plain = json!({"t":"Math","c":[{"t":"DisplayMath"},"x^2"]});
        assert!(equation(&inline).is_none());
        assert!(equation(&plain).is_none());
    }
}
