//! Tabelle dei linguaggi dei blocchi di codice.

/// Nome del fence Markdown (già normalizzato) -> linguaggio di `listings`.
///
/// Contiene SOLO linguaggi che listings conosce (di serie o definiti in
/// `unina_doc_class.cls`): un nome sconosciuto farebbe fallire la compilazione.
/// Per i fence non presenti il blocco resta senza colori ma con etichetta.
pub fn listings_language(key: &str) -> Option<&'static str> {
    Some(match key {
        // Web
        "html" | "html5" | "vue" => "HTML",
        "css" => "CSS",
        "js" | "javascript" | "jsx" => "JavaScript",
        "ts" | "typescript" | "tsx" => "TypeScript",
        "xml" | "svg" => "XML",
        "http" => "http",
        "nginx" => "nginx",
        "php" => "PHP",

        // Backend
        "python" | "py" => "Python",
        "java" => "[POSIX]JAVA",
        "c" => "[POSIX]C",
        "cpp" | "c++" => "C++",
        "rb" | "ruby" => "Ruby",
        "perl" | "pl" => "Perl",
        "r" => "R",
        "scala" => "Scala",
        "rust" | "rs" => "Rust",

        // Dati / configurazione
        "json" | "jsonc" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" | "ini" | "conf" | "cfg" => "ini",
        "env" => "bash",

        // Shell
        "bash" | "sh" | "shell" | "zsh" | "fish" | "powershell" | "ps1" | "cmd" | "batch" => "bash",

        // Database
        "sql" | "mysql" | "postgresql" | "postgres" | "sqlite" | "plpgsql" | "tsql" => "SQL",

        // Funzionali
        "haskell" | "hs" => "Haskell",
        "lisp" | "clojure" | "scheme" => "Lisp",
        "erlang" => "erlang",

        // Altro
        "tex" | "latex" => "[LaTeX]TeX",
        "makefile" => "makefile",
        "dockerfile" | "docker" => "Docker",
        "asd" | "pseudocode" | "algorithm" => "asd",

        _ => return None,
    })
}

/// Nome mostrato nell'etichetta del blocco (in alto a destra).
pub fn display_name(key: &str) -> Option<&'static str> {
    Some(match key {
        "html" | "html5" => "HTML",
        "css" => "CSS",
        "vue" => "Vue",
        "js" | "javascript" => "JavaScript",
        "jsx" => "JSX",
        "ts" | "typescript" => "TypeScript",
        "tsx" => "TSX",
        "xml" => "XML",
        "svg" => "SVG",
        "http" => "HTTP",
        "nginx" => "Nginx",
        "php" => "PHP",
        "python" | "py" => "Python",
        "java" => "Java",
        "c" => "C",
        "cpp" | "c++" => "C++",
        "csharp" | "cs" => "C#",
        "go" => "Go",
        "rust" | "rs" => "Rust",
        "rb" | "ruby" => "Ruby",
        "perl" | "pl" => "Perl",
        "json" | "jsonc" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "ini" => "INI",
        "conf" | "cfg" => "Config",
        "env" => "ENV",
        "bash" => "Bash",
        "sh" | "shell" => "Shell",
        "zsh" => "Zsh",
        "fish" => "Fish",
        "powershell" | "ps1" => "PowerShell",
        "cmd" => "CMD",
        "batch" => "Batch",
        "sql" => "SQL",
        "mysql" => "MySQL",
        "postgresql" | "postgres" => "PostgreSQL",
        "sqlite" => "SQLite",
        "plpgsql" => "PL/pgSQL",
        "tsql" => "T-SQL",
        "haskell" | "hs" => "Haskell",
        "lisp" => "Lisp",
        "clojure" => "Clojure",
        "scheme" => "Scheme",
        "erlang" => "Erlang",
        "elixir" => "Elixir",
        "scala" => "Scala",
        "kotlin" => "Kotlin",
        "swift" => "Swift",
        "r" => "R",
        "markdown" | "md" => "Markdown",
        "tex" | "latex" => "LaTeX",
        "makefile" => "Makefile",
        "cmake" => "CMake",
        "dockerfile" | "docker" => "Dockerfile",
        "graphql" | "gql" => "GraphQL",
        "asd" | "pseudocode" | "algorithm" => "Pseudocodice",
        _ => return None,
    })
}

/// Ambiente LaTeX per il tipo di callout Obsidian (`> [!tipo]`).
pub fn callout_environment(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "esempio" | "example" => "esempiobox",
        "esercizio" | "exercise" => "esercizio",
        "note" | "info" | "tip" | "hint" | "success" | "question" | "faq" | "abstract"
        | "summary" | "tldr" => "infobox",
        "warning" | "warn" | "important" | "caution" => "warningbox",
        "error" | "danger" | "bug" | "fail" => "errorbox",
        "def" => "Definition",
        // teoremi e dimostrazioni: numerati per sezione in o2l_layout.tex
        "teorema" | "theorem" => "ubteorema",
        "lemma" => "ubLemma",
        "proposizione" | "proposition" => "ubproposizione",
        "corollario" | "corollary" => "ubcorollario",
        "dimostrazione" | "proof" => "ubdimostrazione",
        "lab" | "laboratorio" | "pratica" => "labbox",
        // il titolo del callout è l'autore
        "quote" | "citazione" | "cite" => "ubquote",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::callout_environment;

    #[test]
    fn math_callouts_map_to_their_environments() {
        assert_eq!(callout_environment("teorema"), Some("ubteorema"));
        assert_eq!(callout_environment("theorem"), Some("ubteorema"));
        assert_eq!(callout_environment("lemma"), Some("ubLemma"));
        assert_eq!(callout_environment("proof"), Some("ubdimostrazione"));
        assert_eq!(callout_environment("sconosciuto"), None);
    }
}
