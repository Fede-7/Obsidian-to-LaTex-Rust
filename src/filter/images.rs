//! Immagini: `![[file|200]]`, didascalie, dimensioni, conversione `.webp` -> `.png`.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use super::{raw_inline, walk_pass};
use crate::text::{escape_latex, node_type, strip_ws};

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

/// Testo "grezzo" della didascalia: i nodi con un campo testo (`Str`, `Code`,
/// `Math`, `RawInline`) e gli spazi tra le parole.
fn caption_text(caption: &[Value]) -> String {
    let mut out = String::new();
    for inline in caption {
        let c = inline.get("c");
        match node_type(inline) {
            "Str" => out.push_str(c.and_then(Value::as_str).unwrap_or("")),
            "Space" | "SoftBreak" | "LineBreak" => out.push(' '),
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

/// File, dimensioni (in px), didascalia ed etichetta di un'immagine Pandoc.
struct ImageSpec {
    src: String,
    width: Option<String>,
    height: Option<String>,
    /// Testo del testo alternativo, se non è solo una dimensione.
    caption: String,
    /// Identificatore Pandoc (`{#fig:nome}`), usato come `\label`.
    id: String,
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

    let text = caption_text(caption);
    let (width, height) = match parse_dimensions(title).or_else(|| parse_dimensions(&text)) {
        Some((w, h)) => (Some(w), h),
        None => (None, None),
    };
    // `![didascalia|200](img)`: la parte dopo `|` è la dimensione, non la didascalia;
    // una didascalia che è solo una dimensione (`![230](img)`) non esiste
    let caption = match text.split_once('|') {
        _ if parse_dimensions(&text).is_some() => String::new(),
        Some((before, _)) => before.trim().to_string(),
        None => text.trim().to_string(),
    };
    let id = c
        .get(0)
        .and_then(|attr| attr.get(0))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some(ImageSpec {
        src,
        width,
        height,
        caption,
        id,
    })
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

    // didascalia ed etichetta solo se presenti: `\label` serve ai riferimenti @fig:
    let mut body = format!(
        "\\centering\n\\includegraphics[{}]{{{}}}\n",
        options.join(", "),
        spec.src
    );
    if !spec.caption.is_empty() {
        body.push_str(&format!("\\caption{{{}}}\n", escape_latex(&spec.caption)));
    }
    if spec.id.starts_with("fig:") {
        body.push_str(&format!("\\label{{{}}}\n", spec.id));
    }
    Some(vec![raw_inline(format!(
        "\\begin{{figure}}[H]\n{body}\\end{{figure}}"
    ))])
}

/// Riferimenti `@fig:nome`, `@tab:nome` e `@eq:nome` (come nel progetto originale) -> `\ref`.
/// Lavora sui nodi `Str`: il testo intorno al riferimento resta invariato.
pub(super) fn crossref(node: &Value) -> Option<Vec<Value>> {
    if node_type(node) != "Str" {
        return None;
    }
    let text = node.get("c")?.as_str()?;
    if !text.contains('@') {
        return None;
    }
    let mut out = Vec::new();
    let mut last = 0;
    for m in REF_RE.captures_iter(text) {
        let whole = m.get(0)?;
        let kind = &m[1];
        let label = format!("{kind}:{}", &m[2]);
        if whole.start() > last {
            out.push(json!({"t": "Str", "c": &text[last..whole.start()]}));
        }
        out.push(raw_inline(ref_tex(kind, &label)));
        last = whole.end();
    }
    if out.is_empty() {
        return None;
    }
    if last < text.len() {
        out.push(json!({"t": "Str", "c": &text[last..]}));
    }
    Some(out)
}

/// `@fig:nome` / `@tab:nome` / `@eq:nome` riconosciuti da Pandoc come citazioni
/// (estensione `citations`): tutte le citazioni del nodo devono essere di questo tipo,
/// altrimenti il nodo resta una citazione bibliografica.
pub(super) fn crossref_cite(node: &Value) -> Option<Vec<Value>> {
    if node_type(node) != "Cite" {
        return None;
    }
    let citations = node.get("c")?.get(0)?.as_array()?;
    let mut refs = Vec::new();
    for cit in citations {
        let id = cit.get("citationId")?.as_str()?;
        let m = REF_ID_RE.captures(id)?;
        let label = format!("{}:{}", &m[1], &m[2]);
        refs.push(ref_tex(&m[1], &label));
    }
    if refs.is_empty() {
        return None;
    }
    Some(vec![raw_inline(refs.join(", "))])
}

/// Testo LaTeX di un riferimento: figure e tabelle col numero, equazioni tra parentesi,
/// sezioni col titolo (le sezioni non sono numerate, quindi `\nameref`).
fn ref_tex(kind: &str, label: &str) -> String {
    match kind {
        "fig" => format!("Figura~\\ref{{{label}}}"),
        "tab" => format!("Tabella~\\ref{{{label}}}"),
        "sec" => format!("Sezione~«\\nameref{{{label}}}»"),
        _ => format!("(\\ref{{{label}}})"),
    }
}

static REF_ID_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(fig|tab|eq|sec):([A-Za-z0-9_-]+)$").unwrap());

/// `@fig:nome` / `@tab:nome` / `@eq:nome` / `@sec:nome` (il nome: lettere, cifre, `_` e `-`).
static REF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"@(fig|tab|eq|sec):([A-Za-z0-9_-]+)").unwrap());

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

    #[test]
    fn caption_keeps_spaces_between_words() {
        let node = json!({"t":"Image","c":[["fig:x",[],[]],
            [{"t":"Str","c":"Il"},{"t":"Space"},{"t":"Str","c":"logo|120"}],["x.png",""]]});
        let tex = image(&node).map(|v| format!("{v:?}")).unwrap_or_default();
        assert!(tex.contains("\\\\caption{Il logo}"), "{tex}");
    }

    #[test]
    fn figure_gets_caption_and_label_from_identifier() {
        let img = json!({"t":"Image","c":[["fig:uno",[],[]],[{"t":"Str","c":"Un 50% test"}],["a.png",""]]});
        let out = image(&img).unwrap();
        let tex = out[0]["c"][1].as_str().unwrap();
        assert!(tex.contains("\\caption{Un 50\\% test}"), "{tex}");
        assert!(tex.contains("\\label{fig:uno}"), "{tex}");
    }

    #[test]
    fn crossrefs_split_the_text_around_the_reference() {
        let node = json!({"t":"Str","c":"Vedi @fig:uno."});
        let out = crossref(&node).unwrap();
        assert_eq!(out[0], json!({"t":"Str","c":"Vedi "}));
        assert_eq!(out[1]["c"][1], "Figura~\\ref{fig:uno}");
        assert_eq!(out[2], json!({"t":"Str","c":"."}));
        let tab = crossref(&json!({"t":"Str","c":"@tab:dati"})).unwrap();
        assert_eq!(tab[0]["c"][1], "Tabella~\\ref{tab:dati}");
        assert!(crossref(&json!({"t":"Str","c":"nessun riferimento"})).is_none());
    }

    #[test]
    fn section_reference_uses_the_title() {
        let node = json!({"t":"Str","c":"@sec:intro."});
        let out = crossref(&node).unwrap();
        assert_eq!(out[0]["c"][1], "Sezione~«\\nameref{sec:intro}»");
        let cite = json!({"t":"Cite","c":[[{"citationId":"sec:intro","citationPrefix":[],"citationSuffix":[],"citationMode":{"t":"AuthorInText"},"citationNoteNum":0,"citationHash":0}],[]]});
        let out = crossref_cite(&cite).unwrap();
        assert_eq!(out[0]["c"][1], "Sezione~«\\nameref{sec:intro}»");
    }

    #[test]
    fn eq_references_use_parentheses() {
        let out = crossref(&json!({"t":"Str","c":"come @eq:energia."})).unwrap();
        assert_eq!(out[1]["c"][1], "(\\ref{eq:energia})");
    }
}

#[cfg(test)]
mod cite_tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn cite_to_table_or_equation_becomes_reference() {
        let node = json!({"t":"Cite","c":[[{"citationId":"tab:esempio","citationPrefix":[],"citationSuffix":[],"citationMode":{"t":"AuthorInText"},"citationNoteNum":1,"citationHash":0}],[{"t":"Str","c":"@tab:esempio"}]]});
        let out = crossref_cite(&node).unwrap();
        assert_eq!(out[0]["c"][1], "Tabella~\\ref{tab:esempio}");
    }

    #[test]
    fn bibliographic_cite_is_kept() {
        let node = json!({"t":"Cite","c":[[{"citationId":"knuth84","citationPrefix":[],"citationSuffix":[],"citationMode":{"t":"NormalCitation"},"citationNoteNum":1,"citationHash":0}],[]]});
        assert!(crossref_cite(&node).is_none());
    }
}
