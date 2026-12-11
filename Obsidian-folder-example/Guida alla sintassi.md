# Guida alla sintassi

Questo documento mostra tutta la sintassi supportata da **Obsidian-to-LaTeX**: ogni blocco è scritto in Markdown e subito accanto il risultato nel PDF. Si compila con `o2l build A4`.

## Titoli e testo

# Titolo di capitolo
## Sezione
### Sottosezione

Il testo normale va a capo con una riga vuota. Evidenziato con accenti: ==perché è già così, più o meno==. **Grassetto**, *corsivo*, ***grassetto e corsivo***, ~~barrato~~, ==evidenziato== e `codice inline`.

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

> [!esempio]
> Stesso tipo, con il nome in italiano.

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

## Immagini

![Immagine con didascalia|80](logo.png)

![[logo.png|200]]

La larghezza in pixel (`|80`, `|200`) è facoltativa.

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

## Matematica

Inline: $E = mc^2$, $\sum_{i=1}^n i$.

In blocco:

$$
\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}
$$

## Diagrammi Mermaid

Il blocco `mermaid` produce un PDF del diagramma, ridimensionato alla riga.

```mermaid
flowchart LR
    A[Nota .md] --> B{Pandoc}
    B -->|ok| C[LaTeX]
    B -->|errore| D[Log]
    C --> E((PDF))
```

```mermaid
sequenceDiagram
    participant U as Utente
    participant O as o2l
    U->>O: build A4
    O-->>U: main-A4.pdf
```

Per tutti i tipi di diagramma Mermaid (classi, stati, ER, Gantt, torta, mappa mentale, git graph) vedi il documento *Mermaid*.

## Altri diagrammi

Graphviz, PlantUML e TikZ si scrivono come blocchi di codice con la lingua giusta.

```dot
digraph g {
    rankdir=LR;
    node [shape=box, style="rounded,filled", fillcolor="#e8f0fe"];
    nota -> pandoc -> latex -> pdf;
}
```

```plantuml
actor Studente
Studente -> o2l : compila
o2l --> Studente : PDF
```

```tikz
\begin{tikzpicture}
  \draw[-{Stealth}] (0,0) -- (3,0) node[right] {$x$};
  \draw[blue, domain=0:2.8, smooth] plot (\x, {0.2*\x*\x});
\end{tikzpicture}
```

Grafici 3D con pgfplots: un blocco che inizia con `\begin{axis}` viene racchiuso da solo in `tikzpicture`.

```tikz
\begin{axis}[title={$f(x,y)=\sin(x)\,\sin(y)$}, xlabel=$x$, ylabel=$y$,
  xtick={0,90,...,360}, ytick={0,90,...,360}, colormap/jet, view={-30}{35}]
  \addplot3[surf, domain=0:360, y domain=0:360, samples=36] {sin(x)*sin(y)};
\end{axis}
```

Per il catalogo completo degli esempi (anche grafici a maglia e onde in 3D) vedi il documento *Diagrammi*.
