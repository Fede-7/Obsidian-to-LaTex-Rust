# Altri diagrammi

Graphviz, PlantUML e TikZ, oltre a Mermaid: si scrivono come blocchi di codice con la lingua giusta.

## Graphviz

### Grafo orientato con stili
```dot
digraph pipeline {
    rankdir=LR;
    node [shape=box, style="rounded,filled", fillcolor="#e8f0fe", fontname="Helvetica"];
    nota [label="Nota .md"];
    pandoc [label="Pandoc"];
    filtro [label="Filtro\n(AST)"];
    latex [label="LuaLaTeX", fillcolor="#d4edda"];
    pdf [label="PDF", shape=ellipse, fillcolor="#fff3cd"];
    nota -> pandoc -> filtro -> latex -> pdf;
    filtro -> pdf [style=dashed, label="export"];
}
```

### Grafo non orientato con cluster, accenti e simboli
```graphviz
graph reti {
    subgraph cluster_a { label="Università"; style=dashed; a1 -- a2 -- a3 -- a1; }
    subgraph cluster_b { label="Città: è già così?"; b1 -- b2; }
    a3 -- b1 [label="α + β"];
}
```

### Struttura a record
```dot
digraph struttura {
    node [shape=record, fontname="Helvetica"];
    config [label="{Config|assets_dir\l|cover_dir\l|images_dir\l}"];
    cache [label="{Cache|+ fingerprint()\l}"];
    config -> cache;
}
```

## PlantUML

### Sequenza (senza @startuml)
```plantuml
actor Utente
participant "o2l" as O
participant Pandoc
Utente -> O : build A4
O -> Pandoc : converti nota
Pandoc --> O : JSON
O --> Utente : main-A4.pdf
```

### Classi, con @startuml e opzioni
```puml
@startuml
skinparam monochrome true
class Config {
  +assets_dir
  +cover_dir
}
class Cache
Config <|-- Cache
@enduml
```

### Casi d'uso
```plantuml
left to right direction
actor Studente
rectangle Appunti {
  Studente --> (Scrivere note)
  Studente --> (Compilare il PDF)
  (Compilare il PDF) .> (Controllare le note) : include
}
```

## TikZ

### Solo i comandi (tikzpicture aggiunto da o2l)
```tikz
\draw[thick, ->] (0,0) -- (3,0) node[right] {$x$};
\draw[thick, ->] (0,0) -- (0,2) node[above] {$y$};
\draw[blue, domain=0:2.8, smooth] plot (\x, {0.2*\x*\x});
\fill[red] (2,0.8) circle (2pt) node[above right] {$P$};
```

### Ambiente completo, con librerie
```tikz
\begin{tikzpicture}[node distance=1.6cm, every node/.style={draw, rounded corners, fill=blue!10}]
  \node (a) {Nota};
  \node[right=of a] (b) {Pandoc};
  \node[right=of b] (c) {LaTeX};
  \draw[-{Stealth}] (a) -- (b);
  \draw[-{Stealth}] (b) -- (c);
\end{tikzpicture}
```

### Troppo largo per la riga: si riduce da solo
```tikz
\foreach \i in {0,...,24} { \node[draw, minimum size=7mm] at (\i*0.9,0) {\i}; }
```

## Grafici 3D e funzioni (pgfplots)

Oltre a TikZ è disponibile pgfplots: un blocco che inizia con `\begin{axis}` viene racchiuso da solo in `tikzpicture`.

### Superficie 3D
```tikz
\begin{axis}[title={$f(x,y)=\sin(x)\,\sin(y)$}, xlabel=$x$, ylabel=$y$,
  xtick={0,90,...,360}, ytick={0,90,...,360}, colormap/jet, view={-30}{35}]
  \addplot3[surf, domain=0:360, y domain=0:360, samples=36] {sin(x)*sin(y)};
\end{axis}
```

### Superficie a maglia
```tikz
\begin{axis}[view={-35}{30}, xlabel=$x$, ylabel=$y$, zlabel=$z$, colormap/cool]
  \addplot3[mesh, domain=-6:6, y domain=-6:6, samples=26]
    {8*sin(deg(sqrt(x^2+y^2)))/(sqrt(x^2+y^2)+0.8)};
\end{axis}
```

### Funzione in 2D
```tikz
\begin{axis}[xlabel=$x$, ylabel=$y$, grid=major, width=8cm, height=5cm]
  \addplot[blue, thick, domain=-3:3, samples=60] {x^2 - 2};
  \addplot[red, thick, domain=-3:3, samples=60] {2*x + 1};
\end{axis}
```

### Onda in 3D (tikz-3dplot)
```tikz
\tdplotsetmaincoords{70}{120}
\begin{tikzpicture}[tdplot_main_coords, scale=0.75]
  \draw[->] (0,0,0) -- (9,0,0) node[right] {$x$};
  \draw[->] (0,0,0) -- (0,2.5,0) node[above] {$y$};
  \draw[->] (0,0,0) -- (0,0,2.5) node[above] {$z$};
  \draw[thick, blue, domain=0:8.5, samples=80, smooth, variable=\t]
    plot ({\t}, {1.6*sin(deg(\t*1.2))}, 0);
  \draw[thick, red, domain=0:8.5, samples=80, smooth, variable=\t]
    plot ({\t}, 0, {1.6*sin(deg(\t*1.2))});
  \node[blue] at (4.5,2.2,0) {campo elettrico};
  \node[red] at (4.5,0,2.4) {campo magnetico};
\end{tikzpicture}
```

## Nei contesti

### In due colonne

> [!2colum]
> ```dot
> digraph { a -> b -> c }
> ```
>
> ---
>
> ```tikz
> \draw (0,0) circle (1);
> \draw (0,0) -- (1,0);
> ```

### Con testo nell'aside

> [!aside]
> Il grafo sta accanto al testo.
>
> ---
>
> ```dot
> digraph { x -> y }
> ```

> [!aside]
> Anche PlantUML e TikZ.
>
> ---
>
> ```tikz
> \draw[->] (0,0) -- (1.5,1);
> ```

### Dentro un callout

> [!info] Flusso
> Un diagramma PlantUML nel callout:
>
> ```plantuml
> A -> B : ciao
> ```

### Il sorgente come codice

Per mostrare il sorgente invece del diagramma si usa un'altra lingua, per esempio `text`:

```text
digraph { a -> b }
```
