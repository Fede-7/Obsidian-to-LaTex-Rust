//! Aside: `> [!aside]` con un testo e, facoltativo, un'immagine o un diagramma Mermaid.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use tracing::warn;

use super::images::{DIM_RE, NUM_RE};
use super::{
    diagram_env, diagram_latex, plain, quote_parts, raw_block, safe_images, split_first_line,
    webp_to_png, TAG_PREFIX_RE, TAG_RE,
};
use crate::text::{node_type, stringify, stringify_all, strip_ws, trim_ws};

/// Wikilink `![[file|N]]` rimasto testo semplice.
static WIKILINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*!?\[\[([^|\]]+)\|?([^\]]*)\]\]\s*$").unwrap());
static SPACES_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static PCT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)%$").unwrap());
static PX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)px$").unwrap());

// ============================================================
//  Callout [!aside]: testo a sinistra, immagine o grafico a destra
// ============================================================
//
// Sintassi Obsidian:
//   > [!aside]
//   > - testo...
//   >
//   > ---
//   >
//   > ![descrizione|200](foto.png)      oppure   ![[foto.png|200]]
//
// Larghezza: `|200` -> 200 px, `|40%` -> 40% della riga, `|200x100` -> 200 px,
// nessun valore -> si adatta alla forma dell'immagine. Al posto dell'immagine
// può esserci un grafico ```mermaid (larghezza di default 42% della riga; si
// cambia con `> [!aside] 250` o `40%`).

/// Dimensione LaTeX (`200px`, `0.400\linewidth`) oppure `None` (= automatica).
pub fn aside_size(text: &str) -> Option<String> {
    let s = strip_ws(text);
    if let Some(c) = PCT_RE.captures(&s) {
        let pct: f64 = c[1].parse().ok()?;
        let pct = pct.clamp(10.0, 70.0);
        return Some(format!("{:.3}\\linewidth", pct / 100.0));
    }
    for re in [&*PX_RE, &*DIM_RE, &*NUM_RE] {
        if let Some(c) = re.captures(&s) {
            return Some(format!("{}px", &c[1]));
        }
    }
    None
}

/// Prima immagine in ordine di documento.
fn find_image(v: &Value) -> Option<&Value> {
    match v {
        Value::Object(map) => {
            if map.get("t").and_then(Value::as_str) == Some("Image") {
                return Some(v);
            }
            map.values().find_map(find_image)
        }
        Value::Array(items) => items.iter().find_map(find_image),
        _ => None,
    }
}

fn aside_image_size(img: &Value) -> Option<String> {
    let c = img.get("c")?;
    let title = c
        .get(2)
        .and_then(|t| t.get(1))
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(size) = aside_size(title) {
        return Some(size);
    }
    let caption = stringify(c.get(1).unwrap_or(&Value::Null));
    // testo dopo l'ultimo "|" (`![descrizione|200](foto.png)`)
    caption
        .rfind('|')
        .and_then(|i| aside_size(caption[i + 1..].trim_start()))
        .or_else(|| aside_size(&caption))
}

/// Blocco ```mermaid / dot / plantuml / tikz: (lingua, codice senza righe finali vuote).
fn diagram_block(block: &Value) -> Option<(String, String)> {
    if node_type(block) != "CodeBlock" {
        return None;
    }
    let fence = block.pointer("/c/0/1/0").and_then(Value::as_str)?;
    diagram_env(fence)?;
    let code = trim_trailing_newlines(block.pointer("/c/1").and_then(Value::as_str)?);
    Some((fence.to_string(), code.to_string()))
}

pub(super) fn trim_trailing_newlines(s: &str) -> &str {
    s.trim_end_matches('\n')
}

pub(super) fn aside(node: &Value) -> Option<Vec<Value>> {
    let (content, inlines) = quote_parts(node)?;

    // prima riga = [!aside]; l'eventuale resto del paragrafo è testo
    let (title_inlines, rest) = split_first_line(inlines);
    let title_text = stringify_all(&title_inlines);
    let tag = TAG_RE.captures(&title_text)?[1].to_lowercase();
    if trim_ws(&tag) != "aside" {
        return None;
    }

    let mut text: Vec<Value> = Vec::new();
    let mut after: Vec<Value> = Vec::new();
    let mut seen_rule = false;
    if !rest.is_empty() {
        text.push(plain(rest));
    }
    for block in content.iter().skip(1) {
        if node_type(block) == "HorizontalRule" && !seen_rule {
            seen_rule = true;
        } else if seen_rule {
            after.push(block.clone());
        } else {
            text.push(block.clone());
        }
    }

    // dimensione sul tag: "> [!aside] 250" / "40%" (vale per immagine e grafico)
    let tag_size = aside_size(&TAG_PREFIX_RE.replace(&title_text, ""));

    // senza "---" non c'è né immagine né grafico da affiancare: riquadro di solo
    // testo, largo `tag_size` (default 55% della riga) e centrato
    if !seen_rule {
        if text.is_empty() {
            warn!("[aside] callout vuoto: lasciato com'è");
            return None;
        }
        let width = tag_size.as_deref().unwrap_or("0.550\\linewidth");
        let mut blocks = vec![raw_block(format!("\\begin{{ubasidet}}{{{width}}}"))];
        blocks.extend(safe_images(text));
        blocks.push(raw_block("\\end{ubasidet}"));
        return Some(blocks);
    }

    // diagramma (mermaid, dot, plantuml, tikz) dopo il "---": al posto dell'immagine
    let diagram = after
        .iter()
        .find_map(diagram_block)
        .filter(|(_, code)| !code.is_empty())
        .and_then(|(fence, code)| diagram_latex(&fence, &code));
    if let (true, Some(latex)) = (seen_rule, diagram) {
        let width = tag_size.as_deref().unwrap_or("0.420\\linewidth");
        let mut blocks = vec![raw_block(format!("\\begin{{ubasidem}}{{{width}}}"))];
        blocks.extend(text);
        blocks.push(raw_block(format!("\\ubasidesplit\n{latex}")));
        blocks.push(raw_block("\\end{ubasidem}"));
        return Some(blocks);
    }

    // immagine: Image già parsata da Pandoc, oppure wikilink ![[file|N]] rimasto testo
    let mut src: Option<String> = None;
    let mut size: Option<String> = None;
    if let Some(img) = after.iter().find_map(find_image) {
        src = img
            .pointer("/c/2/0")
            .and_then(Value::as_str)
            .map(str::to_string);
        size = aside_image_size(img);
    }
    if src.is_none() {
        for block in &after {
            let flat = SPACES_RE.replace_all(&stringify(block), " ").into_owned();
            if let Some(c) = WIKILINK_RE.captures(&flat) {
                src = Some(c[1].to_string());
                size = aside_size(&c[2]);
                break;
            }
        }
    }

    let Some(src) = src.map(|s| webp_to_png(&s)) else {
        warn!("[aside] dopo '---' manca l'immagine o il grafico mermaid: callout lasciato com'è");
        return None;
    };

    let width = size.or(tag_size).unwrap_or_else(|| "auto".to_string());
    let mut blocks = vec![raw_block(format!("\\begin{{ubaside}}{{{width}}}{{{src}}}"))];
    blocks.extend(text);
    blocks.push(raw_block("\\end{ubaside}"));
    Some(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aside_sizes() {
        assert_eq!(aside_size("200").as_deref(), Some("200px"));
        assert_eq!(aside_size(" 200px ").as_deref(), Some("200px"));
        assert_eq!(aside_size("200x100").as_deref(), Some("200px"));
        assert_eq!(aside_size("40%").as_deref(), Some("0.400\\linewidth"));
        assert_eq!(aside_size("5%").as_deref(), Some("0.100\\linewidth"));
        assert_eq!(aside_size("99%").as_deref(), Some("0.700\\linewidth"));
        assert_eq!(aside_size("textwidth"), None);
        assert_eq!(aside_size(""), None);
    }
}
