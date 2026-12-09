# Diagrammi Mermaid

Raccolta di diagrammi con sintassi diverse, per verificare che la pipeline li gestisca tutti.

## Tipi di diagramma

### Flowchart con forme e stili
```mermaid
flowchart LR
    A([Inizio]) --> B[/Input utente/]
    B --> C{Valido?}
    C -->|sì| D[(Database)]
    C -->|no| E>Errore]
    D --> F((Fine))
    E --> B
    classDef ok fill:#d4edda,stroke:#28a745
    class D,F ok
```

### Diagramma di sequenza con note e cicli
```mermaid
sequenceDiagram
    autonumber
    actor Utente
    participant Web as Interfaccia
    participant API
    Utente->>Web: Richiede il PDF
    loop Ogni capitolo
        Web->>API: Converti nota
        API-->>Web: Frammento .tex
    end
    Note over Web,API: Pandoc + filtro
    alt Successo
        Web-->>Utente: main-A4.pdf
    else Errore
        Web-->>Utente: Messaggio d'errore
    end
```

### Diagramma delle classi
```mermaid
classDiagram
    class Config {
        +PathBuf assets_dir
        +PathBuf cover_dir
        +load() Config
    }
    class Cache {
        -manifest
        +fingerprint() String
    }
    Config <|-- Cache : usa
    Cache "1" o-- "*" Capitolo
```

### Diagramma di stato
```mermaid
stateDiagram-v2
    [*] --> Nota
    Nota --> Convertita : pandoc
    Convertita --> Compilata : lualatex
    Compilata --> [*]
    Convertita --> Errore : fallisce
    Errore --> Nota : correggi
```

### Entità e relazioni
```mermaid
erDiagram
    CORSO ||--o{ LEZIONE : contiene
    LEZIONE ||--|{ NOTA : produce
    NOTA }o--o{ TAG : ha
    CORSO {
        string nome
        int cfu
    }
```

### Gantt
```mermaid
gantt
    title Preparazione esame
    dateFormat  YYYY-MM-DD
    section Studio
    Teoria        :a1, 2026-12-10, 10d
    Esercizi      :after a1, 7d
    section Ripasso
    Simulazione   :2026-12-27, 3d
```

### Grafico a torta
```mermaid
pie showData title Ore di studio
    "Teoria" : 40
    "Esercizi" : 35
    "Ripasso" : 25
```

### Mappa mentale
```mermaid
mindmap
  root((Appunti))
    Note
      Markdown
      Wikilink
    Output
      PDF
      EPUB
    Diagrammi
      Mermaid
```

### Percorso utente
```mermaid
journey
    title Una sessione di studio
    section Preparazione
      Scrivere note: 4: Io
      Compilare: 3: Io
    section Lettura
      Rivedere il PDF: 5: Io
```

### Git graph
```mermaid
gitGraph
    commit
    branch riordino
    commit
    commit
    checkout main
    merge riordino
```

## Direttive e caratteri speciali

Tema e direttiva `init`, con accenti e simboli nei testi:

```mermaid
%%{init: {'theme': 'forest'}}%%
flowchart TD
    A["Università & città: è già così?"] --> B["α + β = γ"]
    B --> C["50% fatto — «ok»"]
```

## Diagrammi in contesti diversi

### Dentro un callout

> [!info] Il flusso di build
> Il percorso completo, da nota a PDF:
>
> ```mermaid
> flowchart LR
>     N[Nota .md] --> P[Pandoc] --> F[Filtro] --> L[LuaLaTeX] --> D[PDF]
> ```

### In due colonne

> [!2colum]
> Testo a sinistra, con un elenco:
>
> - conversione
> - compilazione
>
> ---
>
> ```mermaid
> flowchart TB
>     A --> B --> C
> ```

### Due diagrammi affiancati

> [!2colum]
> ```mermaid
> pie title Metà
>     "A" : 50
>     "B" : 50
> ```
>
> ---
>
> ```mermaid
> stateDiagram-v2
>     [*] --> Uno
>     Uno --> [*]
> ```

### Aside con grafico laterale

> [!aside]
> Il testo sta accanto al grafico.
>
> ---
>
> ```mermaid
> flowchart TD
>     X --> Y
> ```

### Diagramma ripetuto (stesso sorgente, un solo PDF)

```mermaid
flowchart TD
    X --> Y
```
