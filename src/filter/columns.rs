//! Due colonne: `> [!2colum]` con un separatore `---`, ciascuna colonna in una minipage.

use serde_json::Value;
use tracing::warn;

use super::{plain, quote_parts, raw_block, safe_images, split_first_line, TAG_RE};
use crate::text::{node_type, stringify_all, trim_ws};

// ============================================================
//  Callout [!2colum]: due colonne della stessa larghezza
// ============================================================
//
// Sintassi Obsidian (qualsiasi blocco: testo, immagini, codice, callout,
// elenchi, tabelle, grafici mermaid):
//   > [!2colum]
//   >
//   > contenuto della colonna sinistra
//   >
//   > ---
//   >
//   > contenuto della colonna destra
//
// Il primo `---` separa le colonne; gli eventuali `---` successivi restano
// nella colonna destra. Alias del tag: 2col, 2cols, 2column, 2columns, 2colonne.

pub(super) const TWOCOL_TAGS: [&str; 6] =
    ["2colum", "2col", "2cols", "2column", "2columns", "2colonne"];

pub(super) fn two_columns(node: &Value) -> Option<Vec<Value>> {
    let (content, inlines) = quote_parts(node)?;

    let (title_inlines, rest) = split_first_line(inlines);
    let tag = TAG_RE.captures(&stringify_all(&title_inlines))?[1].to_lowercase();
    if !TWOCOL_TAGS.contains(&trim_ws(&tag)) {
        return None;
    }

    let mut left: Vec<Value> = Vec::new();
    let mut right: Vec<Value> = Vec::new();
    let mut seen_rule = false;
    if !rest.is_empty() {
        left.push(plain(rest));
    }
    for block in content.iter().skip(1) {
        if node_type(block) == "HorizontalRule" && !seen_rule {
            seen_rule = true;
        } else if seen_rule {
            right.push(block.clone());
        } else {
            left.push(block.clone());
        }
    }
    if !seen_rule {
        warn!("[2colum] manca il separatore '---' tra le due colonne: callout lasciato com'è");
        return None;
    }

    let mut blocks = vec![raw_block("\\begin{ubtwocol}")];
    blocks.extend(safe_images(left));
    blocks.push(raw_block("\\ubtwocolsplit"));
    blocks.extend(safe_images(right));
    blocks.push(raw_block("\\end{ubtwocol}"));
    Some(blocks)
}

// ============================================================
//  Blocchi di codice
// ============================================================
