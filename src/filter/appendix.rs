//! Appendici: una nota con `appendix: true` nel frontmatter inizia la parte
//! degli appendici. `\appendix` si chiama una sola volta nel documento (la guardia
//! `\ubinappendix` evita di riavviare la numerazione con la nota successiva).

use serde_json::{json, Value};

/// Se il frontmatter ha `appendix: true`, mette in testa ai blocchi il comando
/// `\appendix` (una sola volta per documento, grazie alla guardia).
pub(super) fn appendix(doc: &mut Value) {
    let flagged = doc
        .pointer("/meta/appendix/c")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !flagged {
        return;
    }
    let tex = "\\ifdefined\\ubinappendix\\else\\appendix\\gdef\\ubinappendix{1}\\fi";
    if let Some(blocks) = doc.get_mut("blocks").and_then(Value::as_array_mut) {
        blocks.insert(0, json!({"t": "RawBlock", "c": ["tex", tex]}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flagged_note_starts_with_guarded_appendix_command() {
        let mut doc =
            json!({"meta":{"appendix":{"t":"MetaBool","c":true}},"blocks":[{"t":"Para","c":[]}]});
        appendix(&mut doc);
        assert_eq!(doc["blocks"][0]["t"], "RawBlock");
        assert!(doc["blocks"][0]["c"][1]
            .as_str()
            .unwrap()
            .contains("\\appendix"));
    }

    #[test]
    fn unflagged_note_is_untouched() {
        let mut doc = json!({"meta":{},"blocks":[{"t":"Para","c":[]}]});
        appendix(&mut doc);
        assert_eq!(doc["blocks"].as_array().unwrap().len(), 1);
    }
}
