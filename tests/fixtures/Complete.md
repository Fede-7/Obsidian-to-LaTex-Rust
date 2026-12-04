---
title: Test completo
---

# Argomento di prova

## Sezione con `codice` nel titolo

Testo con **grassetto**, *corsivo*, `inline_code`, un [link](https://example.com), una formula $x^2 + y_1$ e una nota[^1].

[^1]: Contenuto della nota.

- elenco uno
- elenco due
  - annidato

1. primo
2. secondo

## Callout

> [!def]
> Definizione senza titolo.

> [!def] Titolo della definizione
> Contenuto con titolo.

> [!info] Info con caratteri speciali: C# & 50% x_1 {a}
> Corpo del callout.
>
> Secondo paragrafo dentro il callout.

> [!note] Nota
> - punto uno
> - punto due

> [!tip]
> Suggerimento.

> [!warning] Attenzione
> Testo di avvertimento.

> [!important]
> Importante.

> [!error] Errore
> Descrizione dell'errore.

> [!bug]
> Un bug.

> [!example] Esempio svolto
> Contenuto dell'esempio.

> [!esercizio] Esercizio uno
> Testo dell'esercizio.

> [!lab] Laboratorio
> Parte pratica.

> [!quote] Autore Famoso
> Una citazione importante.

> [!boh] Tipo sconosciuto
> Resta un blockquote normale.

> Blockquote semplice senza callout.

### Tabella dentro un callout

> [!info] Tabella nel callout
> | A | B |
> |---|---|
> | 1 | 2 |

## Aside

> [!aside]
> Testo a sinistra.
>
> ---
> ![[aside.png|100]]

> [!aside] 40%
> Testo con larghezza al 40%.
>
> ---
> ![descrizione|200](foto.webp)

> [!aside]
> - elenco nel testo
>
> ---
> ![](senza-misura.png)

> [!aside] 250
> Testo con grafico.
>
> ---
> ```mermaid
> flowchart LR
>   A --> B
> ```

## Immagini

![[img.webp|230]]

![[img.png|230x100]]

![alt text|200](foto.webp)

![](plain.png)

## Codice

```bash
#!/bin/bash
echo "Hello"
```

```python
def f():
    return 1
```

```javascript
console.log("ciao");
```

```c
int main(void) { return 0; }
```

```java
class A {}
```

```C++
int x = 0;
```

```zig
const a = 1;
```

```
blocco senza linguaggio
```

```python
```

```mermaid
sequenceDiagram
    Alice->>Bob: Ciao
```

```tex
\textbf{x} \usepackage{y}
```

## Tabelle

| Intestazione 1 | Intestazione 2 | Intestazione 3 |
|---------------|---------------|---------------|
| Riga 1, Col 1 | Riga 1, Col 2 | Riga 1, Col 3 |
| Riga 2, Col 1 | Riga 2, Col 2 | Riga 2, Col 3 |

| Sinistra | Centro | Destra |
|:---------|:------:|-------:|
| a | b | c |

## Upstream recenti

```rust
fn main() {
    println!("Ciao, mondo");
}
```

```rs
let x: u32 = 1;
```

```python
print("perché → è così")  # commento con accenti
```

Codice inline `ascii`, con accento `città` e freccia `a → b` nella stessa frase.

Elenco subito dopo il testo:
- uno
- due

## LaTeX grezzo

\usepackage{amsmath}

\usepackage[utf8]{inputenc}

Fine.
