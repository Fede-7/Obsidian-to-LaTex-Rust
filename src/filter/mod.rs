//! Filtro sull'AST JSON di Pandoc (porting di `obsidian_to_latex.lua`).
//!
//! Il flusso è: `pandoc -t json` -> [`apply`] -> `pandoc -f json -t latex`.
//! Come nel filtro Lua originale, le trasformazioni sono passate separate e
//! in questo ordine (ognuna visita l'albero dal basso verso l'alto):
//!
//! 1. metadati (`lstlanguages` per linguaggi personalizzati)
//! 2. callout di layout `[!aside]` e `[!2colum]` (prima delle immagini, che le
//!    trasformerebbero in `figure`, non ammessa dentro un `minipage`)
//! 3. immagini -> `figure` LaTeX con larghezza
//! 4. callout `[!tipo]` -> ambienti della classe
//! 5. codice: blocchi -> `ubcode` / `mermaid`, inline non ASCII -> `\JetBrains`

pub mod langs;

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;
use serde_json::{json, Value};
use tracing::warn;

use crate::text::{escape_latex, node_type, stringify, stringify_all, strip_ws, trim_ws};

/// `[!tipo]` all'inizio della riga.
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[!([^\]]+)\]").unwrap());
/// `[!tipo]` più gli spazi che lo seguono.
static TAG_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[![^\]]+\]\s*").unwrap());
static DIM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)x(\d+)$").unwrap());
static NUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)$").unwrap());
static PCT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)%$").unwrap());
static PX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)px$").unwrap());
/// Wikilink `![[file|N]]` rimasto testo semplice.
static WIKILINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*!?\[\[([^|\]]+)\|?([^\]]*)\]\]\s*$").unwrap());
static SPACES_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// Applica tutte le trasformazioni al documento Pandoc (formato JSON).
pub fn apply(doc: &mut Value) {
    let custom = custom_languages(doc);

    walk_pass(doc, &mut |node| aside(node).or_else(|| two_columns(node)));
    walk_pass(doc, &mut image);
    walk_pass(doc, &mut callout);
    walk_pass(doc, &mut |node| code(node, &custom));
}

// ============================================================
//  Attraversamento
// ============================================================

/// Visita ricorsiva dal basso verso l'alto. Per ogni lista di nodi, `f` può
/// sostituire un nodo con zero o più nodi (`Some`) oppure lasciarlo (`None`).
fn walk_pass(v: &mut Value, f: &mut dyn FnMut(&Value) -> Option<Vec<Value>>) {
    match v {
        Value::Array(items) => {
            for item in items.iter_mut() {
                walk_pass(item, f);
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items.drain(..) {
                match f(&item) {
                    Some(replacement) => out.extend(replacement),
                    None => out.push(item),
                }
            }
            *items = out;
        }
        Value::Object(map) => {
            for (_, child) in map.iter_mut() {
                walk_pass(child, f);
            }
        }
        _ => {}
    }
}

fn raw_block(text: impl Into<String>) -> Value {
    json!({"t": "RawBlock", "c": ["tex", text.into()]})
}

fn raw_inline(text: impl Into<String>) -> Value {
    json!({"t": "RawInline", "c": ["tex", text.into()]})
}

fn plain(inlines: Vec<Value>) -> Value {
    json!({"t": "Plain", "c": inlines})
}

/// Prima riga (fino al primo `SoftBreak`/`LineBreak`) e resto di un paragrafo.
fn split_first_line(inlines: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let mut title = Vec::new();
    let mut rest = Vec::new();
    let mut in_title = true;
    for inline in inlines {
        if in_title {
            if matches!(node_type(inline), "SoftBreak" | "LineBreak") {
                in_title = false;
            } else {
                title.push(inline.clone());
            }
        } else {
            rest.push(inline.clone());
        }
    }
    (title, rest)
}

/// Contenuto di un blockquote il cui primo blocco è un paragrafo non vuoto.
fn quote_parts(node: &Value) -> Option<(&Vec<Value>, &Vec<Value>)> {
    if node_type(node) != "BlockQuote" {
        return None;
    }
    let content = node.get("c")?.as_array()?;
    let first = content.first()?;
    if !matches!(node_type(first), "Para" | "Plain") {
        return None;
    }
    let inlines = first.get("c")?.as_array()?;
    if inlines.is_empty() {
        return None;
    }
    Some((content, inlines))
}

// ============================================================
//  Immagini
// ============================================================

fn webp_to_png(src: &str) -> String {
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
fn image(node: &Value) -> Option<Vec<Value>> {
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
fn column_image(node: &Value) -> Option<Vec<Value>> {
    let spec = image_spec(node)?;
    let width = spec.width.map(|w| format!("[{w}px]")).unwrap_or_default();
    Some(vec![raw_inline(format!(
        "\\ubcolimg{width}{{{}}}",
        spec.src
    ))])
}

/// Sostituisce le immagini dei blocchi con la versione adatta ai contenitori.
fn safe_images(blocks: Vec<Value>) -> Vec<Value> {
    let mut root = Value::Array(blocks);
    walk_pass(&mut root, &mut column_image);
    match root {
        Value::Array(blocks) => blocks,
        _ => unreachable!("la radice è un array"),
    }
}

// ============================================================
//  Callout [!tipo]
// ============================================================

fn callout(node: &Value) -> Option<Vec<Value>> {
    let (content, inlines) = quote_parts(node)?;

    let (title_inlines, mut body) = split_first_line(inlines);
    let first_line = stringify_all(&title_inlines);
    let kind = TAG_RE.captures(&first_line)?[1].to_lowercase();
    let env = langs::callout_environment(trim_ws(&kind))?;

    let raw_title = TAG_PREFIX_RE.replace(&first_line, "");
    let title = escape_latex(trim_ws(&raw_title));

    // \begin{ambiente}{titolo} come primo elemento del primo paragrafo
    body.insert(0, raw_inline(format!("\\begin{{{env}}}{{{title}}}")));

    let mut blocks = vec![plain(body)];
    blocks.extend(content.iter().skip(1).cloned());
    blocks.push(raw_block(format!("\\end{{{env}}}")));
    Some(blocks)
}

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

fn is_mermaid(block: &Value) -> bool {
    node_type(block) == "CodeBlock"
        && block
            .pointer("/c/0/1/0")
            .and_then(Value::as_str)
            .is_some_and(|class| class.to_lowercase() == "mermaid")
}

fn trim_trailing_newlines(s: &str) -> &str {
    s.trim_end_matches('\n')
}

fn aside(node: &Value) -> Option<Vec<Value>> {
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

    // grafico mermaid dopo il "---": al posto dell'immagine
    let mermaid_code = after
        .iter()
        .find(|b| is_mermaid(b))
        .and_then(|b| b.pointer("/c/1").and_then(Value::as_str))
        .map(trim_trailing_newlines)
        .filter(|code| !code.is_empty());
    if let (true, Some(code)) = (seen_rule, mermaid_code) {
        let width = tag_size.as_deref().unwrap_or("0.420\\linewidth");
        let mut blocks = vec![raw_block(format!("\\begin{{ubasidem}}{{{width}}}"))];
        blocks.extend(text);
        blocks.push(raw_block(format!(
            "\\ubasidesplit\n\\begin{{mermaid}}\n{code}\n\\end{{mermaid}}"
        )));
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

const TWOCOL_TAGS: [&str; 6] = ["2colum", "2col", "2cols", "2column", "2columns", "2colonne"];

fn two_columns(node: &Value) -> Option<Vec<Value>> {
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

/// Mappature personalizzate dai metadati YAML (`lstlanguages: {fence: linguaggio}`).
fn custom_languages(doc: &Value) -> HashMap<String, String> {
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
fn code(node: &Value, custom: &HashMap<String, String>) -> Option<Vec<Value>> {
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

    #[test]
    fn plain_blockquote_is_untouched() {
        let quote = json!({"t":"BlockQuote","c":[{"t":"Para","c":[{"t":"Str","c":"ciao"}]}]});
        assert!(callout(&quote).is_none());
        assert!(aside(&quote).is_none());
    }

    #[test]
    fn callout_with_title() {
        let quote = json!({"t":"BlockQuote","c":[{"t":"Para","c":[
            {"t":"Str","c":"[!warning]"},{"t":"Space"},{"t":"Str","c":"Attenzione_1"},
            {"t":"SoftBreak"},{"t":"Str","c":"testo"}
        ]}]});
        let out = callout(&quote).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0]["c"][0]["c"][1].as_str().unwrap(),
            "\\begin{warningbox}{Attenzione\\_1}"
        );
        assert_eq!(out[1]["c"][1].as_str().unwrap(), "\\end{warningbox}");
    }

    #[test]
    fn unknown_callout_kind_is_untouched() {
        let quote = json!({"t":"BlockQuote","c":[{"t":"Para","c":[{"t":"Str","c":"[!boh]"}]}]});
        assert!(callout(&quote).is_none());
    }
}
