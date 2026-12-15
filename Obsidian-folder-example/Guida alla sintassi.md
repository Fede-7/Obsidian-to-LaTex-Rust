# Guida alla sintassi

Questo documento mostra tutta la sintassi supportata da **Obsidian-to-LaTeX**: ogni blocco è scritto in Markdown e subito accanto il risultato nel PDF. Si compila con `o2l build A4`.

## Titoli e testo

# Titolo di capitolo
## Sezione
### Sottosezione

Il testo normale va a capo con una riga vuota. **Grassetto**, *corsivo*, ***grassetto e corsivo***, ~~barrato~~, ==evidenziato== e `codice inline`.

## Liste

- Elemento puntato
  - sotto-elemento
- Altro elemento

1. Primo passo
2. Secondo passo
   1. dettaglio

- [x] attività completata
- [ ] attività da fare

## Link e note a piè di pagina

Un link: [Università di Napoli](https://www.unina.it). Un link nudo: <https://www.unina.it>.

Una nota a piè di pagina[^1].

[^1]: Testo della nota.

## Citazioni e linee

> Citazione semplice.

> [!quote] Autore
> Citazione con autore.

---

## Callout

Ogni callout è un blocco `> [!tipo] Titolo facoltativo`. Il colore e la cornice dipendono dal tipo.

> [!def] Titolo della definizione
> Una definizione: il titolo è facoltativo.

> [!info] Informazione
> Testo informativo.

> [!example] Esempio
> Testo di un esempio.

> [!warning] Attenzione
> Avvertimento.

> [!error] Errore comune
> Testo di errore.

> [!lab] Laboratorio
> Attività pratica.

> [!esercizio] Esercizio
> Testo di un esercizio.

> [!tip]
> Suggerimento (si stampa come informazione).

> [!teorema] Teorema di esempio
> Ogni teorema è numerato per sezione.

> [!lemma] Lemma
> Testo del lemma.

> [!proposizione] Proposizione
> Testo della proposizione.

> [!corollario] Corollario
> Testo del corollario.

> [!dimostrazione]
> Sviluppo della dimostrazione. Chiude con il quadratino.

## Callout di layout

Aside: testo a sinistra, immagine o grafico a destra.

> [!aside]
> Il testo sta a sinistra e il logo a destra.
>
> ---
> ![[logo.png|120]]

Due colonne della stessa larghezza, separate da `---`.

> [!2colum]
> Colonna sinistra: un elenco.
>
> - primo
> - secondo
>
> ---
> Colonna destra: un testo più lungo che va a capo.

## Immagini e figure

![[logo.png|200]]

La larghezza in pixel (`|200`) è facoltativa. Con il testo alternativo si ottiene una figura con didascalia (la parte dopo `|` è la larghezza) e l'etichetta si scrive con `{#fig:nome}`:

![Il logo del progetto|120](logo.png){#fig:logo}

Il riferimento `@fig:nome` diventa il numero: come mostra @fig:logo.

## Codice

Il codice con la lingua esplicita viene colorato:

```python
def somma(a, b):
    return a + b
```

```javascript
console.log("ciao");
```

```bash
ls -la
```

## Tabelle

| Colonna 1 | Colonna 2 | Colonna 3 |
|:----------|:---------:|----------:|
| sinistra  | centro    | destra    |
| dato      | dato      | dato      |

Una tabella può avere didascalia ed etichetta con `Table: ... {#tab:nome}`, e si richiama con `@tab:nome`:

Table: Esempio di tabella con didascalia {#tab:esempio}

| Formato | Larghezza | Uso       |
|:--------|:---------:|:----------|
| A4      | 210 mm    | stampa    |
| Screen  | 528 mm    | schermo   |

Vedi @tab:esempio per i formati disponibili.

## Matematica

Inline: $E = mc^2$, $\sum_{i=1}^n i$.

In blocco:

$$
\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}
$$

Un'equazione numerata ha `\label{eq:nome}` nel blocco, è numerata per capitolo (1.1, 1.2, …) e si richiama con `@eq:nome`:

$$
E = mc^2 \label{eq:einstein}
$$

La relazione @eq:einstein lega massa ed energia.

## Diagrammi

Ogni diagramma è un blocco di codice con la lingua giusta e diventa un PDF ridimensionato alla riga. Qui un esempio per tipo; le raccolte complete sono nei documenti *Mermaid* e *Diagrammi*.

Mermaid (`mermaid`):

```mermaid
flowchart LR
    A[Nota .md] --> B{Pandoc}
    B -->|ok| C[LaTeX]
    B -->|errore| D[Log]
    C --> E((PDF))
```

Graphviz (`dot`):

```dot
digraph g {
    rankdir=LR;
    node [shape=box, style="rounded,filled", fillcolor="#e8f0fe"];
    nota -> pandoc -> latex -> pdf;
}
```

PlantUML (`plantuml`, senza `@startuml`):

```plantuml
actor Studente
Studente -> o2l : compila
o2l --> Studente : PDF
```

TikZ (`tikz`, senza `tikzpicture`):

```tikz
\draw[-{Stealth}] (0,0) -- (3,0) node[right] {$x$};
\draw[blue, domain=0:2.8, smooth] plot (\x, {0.2*\x*\x});
```

Grafici 3D con pgfplots: un blocco che inizia con `\begin{axis}` viene racchiuso da solo in `tikzpicture`.

```tikz
\begin{axis}[title={$f(x,y)=\sin(x)\,\sin(y)$}, xlabel=$x$, ylabel=$y$,
  xtick={0,90,...,360}, ytick={0,90,...,360}, colormap/jet, view={-30}{35}]
  \addplot3[surf, domain=0:360, y domain=0:360, samples=36] {sin(x)*sin(y)};
\end{axis}
```

## Bibliografia {#sec:bibliografia}

Con un file `refs.bib` nella radice del progetto si cita con la sintassi di Pandoc: un testo classico [@knuth84] o più fonti insieme [@knuth84; @lamport94]. La bibliografia si stampa in fondo al documento.

## Indice analitico

Un titolo può avere un'etichetta con `{#sec:nome}` e si richiama con `@sec:nome`, che stampa il titolo della sezione: la bibliografia è descritta in @sec:bibliografia.

Scrivendo `\index{termine}` nel testo si crea una voce dell'indice analitico: qui ad esempio il termine callout\index{callout} e il termine Mermaid\index{Mermaid}. L'indice viene stampato in fondo al documento.

## Glossario delle sigle

Ogni sigla di `acronyms.txt` si scrive nel testo come sigla semplice: alla prima comparsa in una nota diventa `descrizione (SIGLA)`, poi resta la sigla. Qui un LLM usato con un sistema RAG: la seconda volta si legge solo LLM. Titoli, didascalie, codice e formule non vengono toccati.

## Frontespizio, appendici e ordine

Questi dati stanno in file nella radice del progetto, non nelle note:

- `metadata.yaml`: file YAML con titolo, anno, autore, matricola, parole chiave e abstract del frontespizio. Relatori e parole chiave possono essere liste, l'abstract un blocco `abstract: |` su più righe.
- `acronyms.txt`: una riga `SIGLA = descrizione`, per il glossario nel testo e per l'elenco delle abbreviazioni.
- `order.txt`: l'ordine dei capitoli, un nome di nota per riga.

Una nota con `appendix: true` nel frontmatter inizia gli appendici: l'esempio ne ha uno, *Appendice*.

## Bozza e elenchi

Con `o2l build --draft` il PDF ha i numeri di riga e la filigrana BOZZA (file `-bozza`). L'elenco delle figure e quello delle tabelle compaiono da soli se il documento ha didascalie, come in questo.
