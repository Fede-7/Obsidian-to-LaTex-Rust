# Layout

## Due colonne

> [!2colum]
>
> Testo della **colonna sinistra**.
>
> - uno
> - due
>
> ---
>
> Testo della colonna destra.
>
> ```python
> print("ciao")
> ```

> [!2col]
> ![[foto.png|200]]
>
> ---
> ![descrizione|120](altra.webp)

> [!2colum]
>
> > [!info] Titolo
> > Callout a sinistra.
>
> ---
>
> | A | B |
> |---|---|
> | 1 | 2 |
>
> ---
>
> Un secondo filetto resta nella colonna destra.

> [!2colum]
> Prima riga nel paragrafo del tag.
>
> ---
>
> ```mermaid
> flowchart LR
>   A --> B
> ```

> [!2colum]
> Senza separatore: resta un normale blockquote.

## Aside solo testo

> [!aside]
> Riquadro di solo testo, larghezza predefinita.

> [!aside] 40%
> Riquadro stretto al 40%.
>
> Secondo paragrafo con ![[piccola.png|80]] immagine nel testo.

> [!aside] 250
> Larghezza in pixel.

## Aside invariati

> [!aside]
> Testo e immagine.
>
> ---
> ![[aside.png|100]]

> [!aside]
> Dopo la riga manca il contenuto.
>
> ---
>
> solo testo
