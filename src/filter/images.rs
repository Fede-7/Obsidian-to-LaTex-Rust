//! Immagini: `![[file|200]]`, didascalie, dimensioni, conversione `.webp` -> `.png`.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::{raw_inline, walk_pass};
use crate::text::{node_type, strip_ws};

pub(super) static DIM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)x(\d+)$").unwrap());

pub(super) static NUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)$").unwrap());

// ============================================================
//  Immagini
// ============================================================

pub(super) fn webp_to_png(src: &str) -> String {
    match src.strip_suffix(".webp") {
        Some(stem) => format!("{stem}.png"),
        None => src.to_string(),
    }
}

/// `(larghezza, altezza)` da testi come `230` o `230x100`.
fn parse_dimensions(text: &str) -> Option<(String, Option<String>)> {
    let clean = strip_ws(text);
    if let Some(c) = DIM_RE.captures(&clean) {
        return Some((c[1].to_string(), Some(c[2].to_string())));
    }
    NUM_RE.captures(&clean).map(|c| (c[1].to_string(), None))
}

/// Testo "grezzo" della didascalia: solo i nodi con un campo testo
/// (`Str`, `Code`, `Math`, `RawInline`), come `inline.text` nel filtro Lua.
fn caption_text(caption: &[Value]) -> String {
    let mut out = String::new();
    for inline in caption {
        let c = inline.get("c");
        match node_type(inline) {
            "Str" => out.push_str(c.and_then(Value::as_str).unwrap_or("")),
            "Code" | "Math" | "RawInline" => out.push_str(
                c.and_then(|c| c.get(1))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ),
            _ => {}
        }
    }
    out
}

/// File e dimensioni (in px) di un'immagine Pandoc.
struct ImageSpec {
    src: String,
    width: Option<String>,
    height: Option<String>,
}

/// La larghezza arriva dal titolo (wikilink Obsidian `![[img|230]]`) oppure
/// dal testo alternativo (Markdown `![230](img)`); titolo e didascalia vengono
/// scartati perché Pandoc li trasformerebbe in `alt={...}` che manda in crash LaTeX.
fn image_spec(node: &Value) -> Option<ImageSpec> {
    if node_type(node) != "Image" {
        return None;
    }
    let c = node.get("c")?;
    let caption = c.get(1)?.as_array()?;
    let target = c.get(2)?;
    let src = webp_to_png(target.get(0).and_then(Value::as_str).unwrap_or(""));
    let title = target.get(1).and_then(Value::as_str).unwrap_or("");

    let (width, height) =
        match parse_dimensions(title).or_else(|| parse_dimensions(&caption_text(caption))) {
            Some((w, h)) => (Some(w), h),
            None => (None, None),
        };
    Some(ImageSpec { src, width, height })
}

/// `Image` -> ambiente `figure` con `includegraphics`.
pub(super) fn image(node: &Value) -> Option<Vec<Value>> {
    let spec = image_spec(node)?;

    let mut options = Vec::new();
    if let Some(w) = &spec.width {
        options.push(format!("width={w}px"));
    }
    if let Some(h) = &spec.height {
        options.push(format!("height={h}px"));
    }
    options.push("keepaspectratio".to_string());

    Some(vec![raw_inline(format!(
        "\\begin{{figure}}[H]\n\\centering\n\\includegraphics[{}]{{{}}}\n\\end{{figure}}",
        options.join(", "),
        spec.src
    ))])
}

/// `Image` dentro un contenitore (colonna, riquadro): niente `figure`, che LaTeX
/// non ammette dentro un `minipage`/`tcolorbox` ("Not in outer par mode").
/// Usa `\ubcolimg[<larghezza>]{<file>}` (o2l_layout.tex), che limita l'immagine alla riga.
pub(super) fn column_image(node: &Value) -> Option<Vec<Value>> {
    let spec = image_spec(node)?;
    let width = spec.width.map(|w| format!("[{w}px]")).unwrap_or_default();
    Some(vec![raw_inline(format!(
        "\\ubcolimg{width}{{{}}}",
        spec.src
    ))])
}

/// Sostituisce le immagini dei blocchi con la versione adatta ai contenitori.
pub(super) fn safe_images(blocks: Vec<Value>) -> Vec<Value> {
    let mut root = Value::Array(blocks);
    walk_pass(&mut root, &mut column_image);
    match root {
        Value::Array(blocks) => blocks,
        _ => unreachable!("la radice è un array"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn webp_extension_is_replaced() {
        assert_eq!(webp_to_png("a/b.webp"), "a/b.png");
        assert_eq!(webp_to_png("a/b.png"), "a/b.png");
        assert_eq!(webp_to_png("webp"), "webp");
    }

    #[test]
    fn image_dimensions() {
        let img = |caption: &str, title: &str| json!({"t":"Image","c":[["",[],[]],[{"t":"Str","c":caption}],["x.webp",title]]});
        let out = image(&img("230", "wikilink")).unwrap();
        let tex = out[0]["c"][1].as_str().unwrap();
        assert!(
            tex.contains("[width=230px, keepaspectratio]{x.png}"),
            "{tex}"
        );

        let out = image(&img("alt", "100x50")).unwrap();
        let tex = out[0]["c"][1].as_str().unwrap();
        assert!(
            tex.contains("[width=100px, height=50px, keepaspectratio]"),
            "{tex}"
        );

        let out = image(&img("alt", "")).unwrap();
        let tex = out[0]["c"][1].as_str().unwrap();
        assert!(tex.contains("[keepaspectratio]"), "{tex}");
    }
}
