use serde_json::Value;

use super::langs;
use super::{plain, quote_parts, raw_block, raw_inline, split_first_line, TAG_PREFIX_RE, TAG_RE};
use crate::text::{escape_latex, stringify_all, trim_ws};

// ============================================================
//  Callout [!tipo]
// ============================================================

pub(super) fn callout(node: &Value) -> Option<Vec<Value>> {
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::aside::aside;
    use super::*;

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
