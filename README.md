# Obsidian → LaTeX (versione Rust)

Porting in Rust di [Obsidian-to-LaTex](https://github.com/Fede-7/Obsidian-to-LaTex): converte note Markdown in stile Obsidian in capitoli LaTeX tramite **Pandoc**, poi compila un documento unico con **LuaLaTeX** usando la classe `unina_doc_class.cls`. I diagrammi **Mermaid** diventano PDF e vengono inseriti nel documento.

Gli script `bash` e il filtro `Lua` sono sostituiti da un unico eseguibile, `o2l`.

## Cosa è stato portato in Rust

| Originale | Rust |
|---|---|
| `build/build.sh` | `o2l build` (`src/build.rs`) |
| `build/md-to-tex.sh` (+ `sed`/`perl`) | `o2l md-to-tex` (`src/convert.rs`, regex native) |
| `build/obsidian_to_latex.lua` | `o2l filter` / `src/filter/` (filtro sull'AST JSON di Pandoc) |
| `build/convert_webp_to_png.sh` (ffmpeg) | `o2l convert-images` (`src/images.rs`, senza ffmpeg) |

**Resta invariato** (non è codice portabile): la classe `unina_doc_class.cls`, `mermaid.sty`, i template, i font e `main.tex`. Restano anche gli strumenti esterni: Pandoc, LuaLaTeX e `mermaid-cli` (Node.js).

Non servono più `bash`, `perl`, `sed`, `find`, `realpath`, `file`, `ffmpeg`: il porting funziona quindi anche su macOS e Windows senza WSL.

## Requisiti

- Rust (edition 2021) per compilare
- **Pandoc ≥ 3.8** (serve l'opzione `--syntax-highlighting`) con `wikilinks_title_after_pipe`
- TeX Live / MacTeX con `lualatex` e i pacchetti completi
- Node.js ≥ 22.13 e npm (per `@mermaid-js/mermaid-cli`, installato in `build/` alla prima build)

## Uso

```bash
cargo build --release
cp .env_example .env      # imposta OBSIDIAN_NOTES_DIR e gli altri path

# dalla radice del progetto:
./target/release/o2l build              # tutti i formati: B5J A4 Print2Up Screen
./target/release/o2l build A4 Screen    # solo alcuni formati

./target/release/o2l md-to-tex                      # MD_SOURCE_DIR -> CHAPTERS_DIR
./target/release/o2l md-to-tex nota.md nota.tex     # una sola nota
./target/release/o2l convert-images [CARTELLA]      # .webp -> .png
./target/release/o2l filter < ast.json > out.json   # solo il filtro, su stdin/stdout
```

`-C <DIR>` indica un'altra radice del progetto (default: cartella corrente). I PDF finiscono in `pdf/main-<formato>.pdf`, e `main.pdf` è il primo formato richiesto.

La configurazione (`.env`) è identica all'originale: vedi `.env_example`. I path relativi sono riferiti alla radice del progetto.

## Sintassi supportata

Uguale al progetto originale: callout Obsidian (`> [!note]`, `[!warning]`, `[!esempio]`, `[!quote]`...), callout `> [!aside]` (testo + immagine o grafico Mermaid), wikilink `![[img.png|300]]`, blocchi di codice con `listings`, diagrammi Mermaid, conversione `.webp` → `.png`. Esempi in `Obsidian-folder-example/Example.md`.

## Test

```bash
cargo test
```

I test di integrazione confrontano l'output con i file `tests/fixtures/*.expected.tex`, generati dalla pipeline originale (bash + Lua) sulle stesse note. Se Pandoc manca o è troppo vecchio, quei test vengono saltati.

## Differenze rispetto all'originale

- `\usepackage[opzioni]{pacchetto}` scritto a mano nel corpo di una nota viene rimosso del tutto; l'originale rimuoveva solo la forma senza opzioni e lasciava intatta quella con le opzioni (con LaTeX darebbe errore nel corpo del documento).
- Negli escape dei titoli dei callout, `\`, `~` e `^` producono comandi LaTeX validi (`\textbackslash{}`, `\textasciitilde{}`, `\textasciicircum{}`) invece di sequenze che LaTeX leggeva come accenti.
- `lstlanguages` nei metadati YAML funziona anche con Pandoc 3.8 (nell'originale `pandoc.utils.to_table` non esiste e il filtro andava in errore).
- `package-lock.json` non è incluso: conteneva path locali dell'autore.
