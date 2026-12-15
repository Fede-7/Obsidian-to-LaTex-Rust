# Obsidian → LaTeX (versione Rust)

Porting in Rust di [Obsidian-to-LaTex](https://github.com/Fede-7/Obsidian-to-LaTex): converte note Markdown in stile Obsidian in capitoli LaTeX tramite **Pandoc**, poi compila un documento unico con **LuaLaTeX** usando la classe `unina_doc_class.cls`. I diagrammi (**Mermaid**, **Graphviz**, **PlantUML**, **TikZ**) diventano PDF o disegni e vengono inseriti nel documento.

Gli script `bash` e il filtro `Lua` sono sostituiti da un unico eseguibile, `o2l`.

## Cosa è stato portato in Rust

| Originale | Rust |
|---|---|
| `build/build.sh` | `o2l build` (`src/build/`) |
| `build/md-to-tex.sh` (+ `sed`/`perl`) | `o2l md-to-tex` (`src/convert.rs`, regex native) |
| `build/obsidian_to_latex.lua` | `o2l filter` / `src/filter/` (filtro sull'AST JSON di Pandoc) |
| `build/convert_webp_to_png.sh` (ffmpeg) | `o2l convert-images` (`src/images.rs`, senza ffmpeg) |

**Resta invariato** (non è codice portabile): la classe `unina_doc_class.cls`, `mermaid.sty`, i template (in `src/latex/`), i font (`src/fonts/`) e `main.tex`. Restano anche gli strumenti esterni: Pandoc, LuaLaTeX e `mermaid-cli` (Node.js).

Non servono più `bash`, `perl`, `sed`, `find`, `realpath`, `file`, `ffmpeg`: il porting funziona quindi anche su macOS e Windows senza WSL.

## Installazione

Ci sono due strade. La prima evita ogni problema di dipendenze.

### Con Docker (consigliato)

Serve solo [Docker](https://docs.docker.com/get-docker/) (o Podman). Pandoc 3.8, TeX Live, Node, mermaid-cli e Chromium sono già nell'immagine; funziona uguale su Linux, macOS e Windows (da WSL2).

```bash
git clone https://github.com/Fede-7/Obsidian-to-LaTex-Rust.git && cd Obsidian-to-LaTex-Rust
cp .env_example .env                       # e imposta OBSIDIAN_NOTES_DIR
scripts/o2l-docker.sh build A4             # al posto di `o2l build A4`
```

`scripts/o2l-docker.sh` accetta gli stessi comandi di `o2l` (`build`, `check`, `export`, `doctor`...). La prima volta scarica l'immagine da `ghcr.io` oppure, se non è raggiungibile, la costruisce dal `docker/Dockerfile` (qualche minuto e alcuni GB su disco, per via di TeX Live). I file generati appartengono al tuo utente. Le cartelle indicate in `.env` con un percorso assoluto (di solito la vault) vengono montate in automatico, in sola lettura per le note; un percorso relativo che esce dal progetto (`../vault`) non è visibile nel container, quindi usa un percorso assoluto. La cache dei font TeX sta in `~/.cache/o2l-docker`, così le build successive partono subito. Con `--watch` su macOS/Windows le modifiche ai file possono non essere rilevate: ricompila a mano.

### Installazione nativa

- Rust (edition 2021) per compilare
- **Pandoc ≥ 3.8** (serve l'opzione `--syntax-highlighting`) con `wikilinks_title_after_pipe`
- TeX Live / MacTeX con `lualatex` e i pacchetti completi
- Node.js ≥ 22.13 e npm (per `@mermaid-js/mermaid-cli`, installato in `src/latex/` alla prima build; se `mmdc` è già nel `PATH` o indicato nella variabile d'ambiente `MMDC`, non si installa nulla)

`o2l doctor` esegue davvero ogni strumento e dice cosa non va, per esempio un `node` che non parte per una libreria mancante dopo un aggiornamento parziale del sistema, e rimanda a Docker se serve. Controlla anche `biber` (se c'è `refs.bib`) e `makeindex` (se le note hanno `\index{}`), solo quando servono.

## Struttura delle cartelle

```
.
├── .env                    configurazione (da .env_example)
├── main.tex                indice dei capitoli: lo modifichi tu
├── chapters/               capitoli in .tex generati da o2l (non modificare)
├── pdf/                    PDF finali
├── media/
│   ├── cover/              logo e background della copertina (uni_logo.pdf)
│   └── images/             immagini citate nelle note (![[logo.png]])
├── .o2l-cache/             cartella nascosta: cache, collegamenti alle note,
│                           sorgenti e PDF dei diagrammi Mermaid generati
├── src/                    codice Rust (src/*.rs) e risorse LaTeX
│   ├── latex/              classe, template, mermaid.sty, o2l_layout.tex
│   ├── fonts/              font
│   └── UPSTREAM.json       impronte della copia dall'originale
├── tests/  scripts/  .github/
```

Da modificare: le note (la vault indicata da `OBSIDIAN_NOTES_DIR`), `main.tex`, `media/`. Il resto è di o2l. Le variabili vecchie (`IMAGES_DIR`, `SOURCES_DIR`) funzionano finché puntano a una cartella esistente, altrimenti si usa il nuovo default con un avviso.

## Prova rapida

Con gli strumenti dei requisiti installati, da un clone pulito:

```bash
cargo build --release
cp .env_example .env             # il predefinito punta all'esempio incluso
export PATH="$PWD/target/release:$PATH"
o2l build A4                     # crea pdf/main-A4.pdf
```

Per usare le tue note: in `.env` imposta `OBSIDIAN_NOTES_DIR` (la vault) e `IMAGES_DIR` (le immagini citate), e metti il logo della copertina in `media/cover/uni_logo.pdf` (se manca la copertina esce senza logo, con un avviso). Le immagini dell'esempio sono segnaposto (`media/images/`). La prima build installa da sola `mermaid-cli` in `src/latex/` (serve rete e Node.js). Se manca un'immagine citata dalle note, la build si ferma subito e le elenca.

## Uso

```bash
cargo build --release
cp .env_example .env      # poi imposta OBSIDIAN_NOTES_DIR e gli altri path

# dalla radice del progetto:
o2l build                    # formati predefiniti: A4 e Screen (come l'originale)
o2l build A4 B5J Print2Up    # formati a scelta: A4, Screen, B5J, Print2Up
o2l build --watch            # ricompila a ogni modifica di note e file LaTeX
o2l build --only "Nota"      # solo quelle note (o --tag esame): PDF parziale
o2l check                    # wikilink, immagini, titoli, @fig/@tab/@eq senza etichetta e citazioni assenti da refs.bib
o2l export epub              # EPUB (o html) dalle stesse note

o2l md-to-tex                      # MD_SOURCE_DIR -> CHAPTERS_DIR (solo note cambiate)
o2l md-to-tex nota.md nota.tex     # una sola nota
o2l convert-images [CARTELLA]      # .webp -> .png
o2l filter < ast.json > out.json   # solo il filtro, su stdin/stdout
o2l check-sync --upstream ../Obsidian-to-LaTex   # allineamento con l'originale
```

`-C <DIR>` indica un'altra radice del progetto (default: cartella corrente). I PDF finiscono in `pdf/main-<formato>.pdf`, e `main.pdf` è il primo formato richiesto.

La configurazione (`.env`) è quella dell'originale, con i nuovi default (`IMAGES_DIR=media/images`, `COVER_DIR=media/cover`, `FONTS_DIR=src/fonts`, `ASSETS_DIR=src/latex`) e `CACHE_DIR` (default `.o2l-cache`): vedi `.env_example`. I path relativi sono riferiti alla radice del progetto.

### Opzioni di `build` e `md-to-tex`

| Opzione | Effetto |
|---|---|
| `--force` | ignora la cache e rifà tutto |
| `--only Nota1,Nota2` | converte solo quelle note (nome senza `.md`; errore se non esistono) |
| `--keep-going` | una nota che non si converte non ferma la build: al suo posto un capitolo segnaposto (riquadro "Conversione fallita"), exit code 3 alla fine |
| `-j N` | note convertite in parallelo (0 = un job per core) |
| `--timeout S` | timeout in secondi di ogni processo esterno (default 600) |
| `--watch` | (solo `build`) resta in attesa e ricompila; un errore non chiude il programma |
| `--auto-chapters` | (solo `build`) include tutti i `.tex` di `chapters/` in ordine alfabetico, invece di quelli elencati in `main.tex`; il `main.tex` non viene modificato (si compila una copia generata in `.o2l-cache/`) |

### Export HTML / EPUB

`o2l export html|epub` produce un documento leggibile su tablet e telefono dalle stesse note, senza LaTeX. Un capitolo per nota (EPUB), indice in testa, wikilink e immagini come in Pandoc; i callout diventano etichette in grassetto (`**Teorema.** Titolo`), perché il filtro LaTeX non si applica.

| Opzione | Effetto |
|---|---|
| `--only NOTA,...` / `--tag TAG,...` | stessa selezione della build parziale |
| `--title TESTO` | titolo del documento (default: Appunti) |
| `--output FILE` | file di uscita (default: `PDF_DIR/appunti.html` o `.epub`) |
| `-v` / `-q` | più / meno messaggi (globali; `-vv` = traccia) |

Codici di uscita: `0` ok, `1` errore, `2` uso errato, `3` una o più note non convertite.

### Build incrementale

`o2l build` ricorda in `.o2l-cache/manifest.json` cosa ha già fatto:

- **Note**: ogni capitolo `.tex` è rigenerato solo se cambia l'impronta SHA-256 della nota (insieme a versione di `o2l`, Pandoc e template). Le note eliminate dal vault perdono anche il loro capitolo e il collegamento.
- **Formati**: un PDF è ricompilato solo se è cambiato qualcosa che lo riguarda (capitoli, immagini, font, copertina, `main.tex`, classe, opzioni), valutato sul **contenuto** dei file: un `touch`, una copia o un `git checkout` che non cambiano i byte non causano ricompilazioni. Gli hash sono memorizzati nel manifest e ricalcolati solo se cambiano dimensione o data. I formati sono compilati in cartelle di lavoro separate (`.o2l-cache/build/<formato>`).
- **LuaLaTeX**: le passate si ripetono finché indice e riferimenti non cambiano più (massimo 4), non sempre due.
- **Diagrammi**: il PDF di ogni diagramma (Mermaid, Graphviz, PlantUML) è nominato con l'MD5 del sorgente; si rigenerano solo quelli modificati e quelli non più usati vengono eliminati.

Un manifest illeggibile o scritto da un'altra versione viene scartato e si riparte da zero. Se qualcosa sembra "bloccato", `--force` o la cancellazione di `.o2l-cache/` ripristinano tutto.

Pandoc e le note: gli avvisi di Pandoc sono mostrati, lo stderr è incluso nei messaggi d'errore, e ogni processo esterno ha un timeout.

## Sintassi supportata

Come il progetto originale: callout Obsidian (`> [!note]`, `[!warning]`, `[!esempio]`, `[!quote]`...), callout `> [!aside]` (testo + immagine o grafico Mermaid), wikilink `![[img.png|300]]`, blocchi di codice con `listings`, diagrammi Mermaid, conversione `.webp` → `.png`. Esempi in `Obsidian-folder-example/`: `Guida alla sintassi.md` (tutta la sintassi, con il risultato accanto), `Mermaid.md` (dieci tipi di diagramma, anche in callout, colonne e aside; si compila con `o2l build --only Mermaid`) e `Diagrammi.md` (Graphviz, PlantUML, TikZ e grafici 3D pgfplots; `o2l build --only Diagrammi`). I file `tests/fixtures/Example.md`, `Complete.md` e `Layout.md` servono ai test.

### Estensioni del porting

**Altri diagrammi.** Oltre a ```` ```mermaid ````, il blocco di codice può avere queste lingue e viene reso come diagramma (per mostrarne il sorgente usa un'altra lingua, per esempio `text`):

| Lingua | Strumento | Note |
|---|---|---|
| `dot`, `graphviz` | Graphviz (`dot`) | PDF vettoriale |
| `plantuml`, `puml` | PlantUML + `rsvg-convert` | `@startuml`/`@enduml` si possono omettere |
| `tikz` | LaTeX (TikZ) | si può scrivere solo il contenuto, senza `tikzpicture` |

I diagrammi funzionano anche nelle colonne, nei callout e dopo il `---` di un aside. Graphviz, PlantUML e `rsvg-convert` servono solo se le note usano quei blocchi (`o2l doctor` lo controlla); nell'immagine Docker ci sono già. I diagrammi piccoli restano a dimensione naturale, quelli troppo grandi si riducono alla riga. Esempio: `Obsidian-folder-example/Diagrammi.md` (`o2l build --only Diagrammi`).

**Due colonne** `[!2colum]` (alias `2col`, `2cols`, `2column`, `2columns`, `2colonne`): due colonne di pari larghezza separate da una riga `---`. Ogni colonna può contenere testo, immagini, codice, tabelle, grafici Mermaid e callout annidati.

```markdown
> [!2colum]
> Testo, immagine o callout della colonna sinistra
>
> ---
>
> Contenuto della colonna destra
```

Le colonne non si spezzano tra due pagine (sono minipage): LaTeX le sposta intere, quindi evita colonne più alte di una pagina. Senza `---` il callout resta com'è e compare un avviso.

**Aside solo testo** `> [!aside] 40%`: un riquadro stretto con bordo leggero (come le citazioni), con larghezza in percentuale (10–70%) o in px; senza dimensione il 55% della riga. Con `---` seguito da immagine o Mermaid resta l'aside con figura laterale di prima (anche un diagramma Graphviz, PlantUML o TikZ).

Il LaTeX di queste estensioni è in `src/latex/o2l_layout.tex`, caricato da `o2l build` all'inizio del documento: `unina_doc_class.cls` resta identica a quella dell'originale, così l'aggiornamento è una semplice copia.

## Figure, riferimenti, elenchi, bozza, ordine

**Figure con didascalia.** `![Didascalia|200](immagine.png){#fig:nome}`: la parte prima di `|` è la didascalia, dopo `|` la larghezza in px; `{#fig:nome}` dà l'etichetta. Le immagini senza didascalia restano senza `\caption`.

**Riferimenti.** `@fig:nome` diventa "Figura N", `@tab:nome` diventa "Tabella N" (la tabella si etichetta con `Table: Didascalia {#tab:nome}`). `@eq:nome` diventa "(N)" e `@sec:nome` diventa "Sezione «Titolo»" (il titolo si etichetta con `## Titolo {#sec:nome}`; le sezioni non sono numerate, quindi si richiama il titolo). `o2l check` segnala i riferimenti senza etichetta.

**Elenchi.** `\listoffigures` e `\listoftables` compaiono solo se nei capitoli ci sono didascalie. Il `main.tex` dell'esempio contiene già la riga `\IfFileExists{\ubauxdir o2l_lists.tex}{\input{\ubauxdir o2l_lists.tex}}{}` dopo `\tableofcontents`: se la sposti o la togli, sposti o togli gli elenchi.

**Bozza.** `o2l build --draft` aggiunge numeri di riga e la filigrana "BOZZA" e produce `pdf/main-<formato>-bozza.pdf`; la versione finale non cambia.

**Ordine dei capitoli.** Se nella radice c'è `order.txt` (un nome per riga, con o senza `.md`, `#` per i commenti), i capitoli seguono il suo ordine; gli altri vengono dopo in ordine alfabetico. Con `order.txt` la modalità "capitoli automatici" è attiva e `main.tex` non viene usato per l'elenco dei capitoli.

**Frontespizio da `metadata.yaml`.** Nella radice un file YAML con le chiavi seguenti (liste per più relatori o più parole chiave, blocchi multilinea come `abstract: |`; i ritorni a capo diventano spazi; se il YAML non è valido si legge il vecchio formato a riga singola): `title`, `year`, `university`, `uniname`, `author`, `supervisor`, `matricola`, `keywords`, `abstract`. Con `supervisor` si stampa la pagina del relatore, con `abstract` la pagina dell'estratto e le parole chiave. Le chiavi assenti restano ai valori di default di `main.tex`. Esempio:

```yaml
title: Tesi di prova
year: 2026
author: Mario Rossi
supervisor: Prof. Bianchi
matricola: 123456
keywords: rust, latex
abstract: Un riassunto di una riga.
```

**Appendici.** Una nota con `appendix: true` nel frontmatter inizia la parte degli appendici (`\appendix`, capitoli lettera A, B...). Mettila in fondo con `order.txt`: tutto ciò che viene dopo resta negli appendici.

**Elenco delle abbreviazioni.** Nella radice un file `acronyms.txt` con una voce per riga, `SIGLA = descrizione` (`#` per i commenti). Viene stampato come capitolo non numerato dopo il sommario e gli elenchi. Nel testo, alla prima comparsa di ogni sigla in ogni nota, la sigla diventa `descrizione (SIGLA)` (es. `Large Language Model (LLM)`); le comparse successive restano `SIGLA`. La sostituzione riguarda solo il testo normale: titoli, didascalie, codice e formule restano invariati. Cambiare `acronyms.txt` ricostruisce tutte le note.

**Indice analitico.** Scrivi `\index{termine}` direttamente nel Markdown (dopo il termine, senza spazi prima). Se il documento ha voci, `o2l` esegue `makeindex` dopo la prima passata e stampa l'indice in fondo al documento. Senza `makeindex` installato la build prosegue con un avviso e senza indice. Su Debian/Ubuntu: `sudo apt install texlive-binaries` (già incluso nei pacchetti TeX completi).

## Bibliografia

Metti un file `refs.bib` (BibTeX/BibLaTeX) nella radice del progetto e cita nelle note con la sintassi di Pandoc:

```markdown
Come spiegato in [@knuth84], il testo si compone così. Più fonti: [@knuth84; @lamport94].
```

Se `refs.bib` esiste, `o2l` converte le citazioni con `--biblatex`, `main.tex` carica `biblatex` (backend biber) e stampa la bibliografia in fondo al documento; durante la build viene eseguito `biber` (su Debian/Ubuntu: `sudo apt install biber texlive-bibtex-extra`). Senza `refs.bib` non cambia nulla. Se `biber` manca la build prosegue con un avviso e le citazioni restano non risolte. Quando `refs.bib` cambia il PDF si ricompila.

## Allineamento con l'originale

`src/UPSTREAM.json` registra l'impronta di classe, template, font e copertina copiati dall'originale. Le chiavi usano i nomi dell'originale (`build/`, `fonts/`, `sources/`), mentre nel progetto i file stanno in `src/latex/`, `src/fonts/` e `media/cover/`. Dopo aver aggiornato l'originale:

```bash
o2l check-sync --upstream ../Obsidian-to-LaTex          # elenca differenze (exit 1 se non allineato)
cp ../Obsidian-to-LaTex/build/unina_doc_class.cls src/latex/ # ...e gli altri file segnalati
o2l check-sync --upstream ../Obsidian-to-LaTex --update --commit <sha>
```

## Test

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

I test di integrazione confrontano l'output con `tests/fixtures/*.expected.tex`: `Complete` ed `Example` sono stati verificati sulla pipeline originale (bash + Lua); `Layout` copre le estensioni. I test della build usano un finto `lualatex` e `mmdc`, quindi non serve TeX. Se Pandoc manca o è troppo vecchio (serve ≥ 3.8), i test che lo usano vengono saltati.

Per un controllo con LaTeX vero, `scripts/ab-test.sh <cartella-del-progetto-originale>` compila lo stesso vault con il progetto originale e con questo porting (A4 e Screen, o i formati indicati) e confronta pagine, testo e pixel dei PDF; poi verifica la build incrementale e la cache dei diagrammi Mermaid. Richiede Pandoc ≥ 3.8, LuaLaTeX con i font del progetto, `mmdc`, poppler-utils e python3; lavora in una cartella temporanea (`AB_DIR`) senza toccare né l'originale né questo repository.

L'integrazione continua (`.github/workflows/ci.yml`) esegue formattazione, clippy e test, più il job `e2e` con `scripts/ab-test.sh` (non bloccante finché non è stato visto passare su GitHub). `check-sync` va lanciato in locale: richiede una copia dell'originale.

## Differenze rispetto all'originale

- `\usepackage[opzioni]{pacchetto}` scritto a mano nel corpo di una nota viene rimosso del tutto; l'originale rimuoveva solo la forma senza opzioni e lasciava intatta quella con le opzioni (con LaTeX darebbe errore nel corpo del documento).
- Negli escape dei titoli dei callout, `\`, `~` e `^` producono comandi LaTeX validi (`\textbackslash{}`, `\textasciitilde{}`, `\textasciicircum{}`) invece di sequenze che LaTeX leggeva come accenti.
- `lstlanguages` nei metadati YAML funziona anche con Pandoc 3.8 (nell'originale `pandoc.utils.to_table` non esiste e il filtro andava in errore).
- Formati predefiniti `A4` e `Screen`, come nell'originale; `B5J` e `Print2Up` si richiedono esplicitamente.
- Build incrementale, conversione parallela, `--watch`, `--keep-going`, `--auto-chapters`, timeout e `check-sync` sono aggiunte del porting.
- Ambienti matematici: i callout `[!teorema]`, `[!lemma]`, `[!proposizione]`, `[!corollario]` sono numerati per sezione con un contatore condiviso (`Teorema 2.1`); `[!dimostrazione]` finisce con il quadratino. Il titolo del callout è opzionale. I rimandi tra teoremi (`vedi Teorema 2.1`) non sono ancora supportati.
- Frontmatter della nota: `title` diventa il titolo del capitolo (sostituisce il `#` iniziale); `author`, `date` e `abstract` compaiono sotto il titolo. L'originale ignora questi campi.
- Colonne `[!2colum]` spezzabili tra pagine (multicols); con una tabella dentro, la colonna resta su una pagina (multicols non ammette tabelle longtable).
- `package-lock.json` non è incluso: conteneva path locali dell'autore.
- Immagini: la build crea il `.png` accanto a ogni `.webp` che non ne ha uno aggiornato, senza cancellare l'originale (`convert-images`, invece, lo sostituisce). Se un'immagine citata dai capitoli non esiste, la build si ferma prima di LuaLaTeX ed elenca tutte le mancanti con il capitolo che le cita (exit 1).
