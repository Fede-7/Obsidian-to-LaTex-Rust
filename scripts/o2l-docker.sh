#!/usr/bin/env bash
# Esegue o2l dentro un container Docker: non serve installare Pandoc, TeX Live,
# Node né mermaid-cli. Funziona come il comando `o2l`, per esempio:
#
#   scripts/o2l-docker.sh doctor
#   scripts/o2l-docker.sh build A4
#   scripts/o2l-docker.sh build --only Mermaid
#
# Va lanciato dalla cartella del progetto (quella con .env e main.tex).
#
# Variabili:
#   O2L_IMAGE    immagine da usare (default ghcr.io/fede-7/obsidian-to-latex-rust:latest)
#   O2L_BUILD=1  costruisce l'immagine dal Dockerfile del repository invece di scaricarla
#   O2L_UPDATE=0 non controlla se l'immagine corrisponde alla versione del repository
#   O2L_DOCKER   comando container (default: docker, altrimenti podman)
#   O2L_CACHE    cartella della cache dei font TeX (default ~/.cache/o2l-docker)
set -euo pipefail

IMAGE="${O2L_IMAGE:-ghcr.io/fede-7/obsidian-to-latex-rust:latest}"
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROJECT="$(pwd -P)"
CACHE="${O2L_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/o2l-docker}"

DOCKER="${O2L_DOCKER:-}"
if [ -z "$DOCKER" ]; then
  if command -v docker >/dev/null 2>&1; then DOCKER=docker
  elif command -v podman >/dev/null 2>&1; then DOCKER=podman
  else
    echo "errore: serve Docker (https://docs.docker.com/get-docker/) o Podman." >&2
    exit 127
  fi
fi

# --- immagine: scaricata, altrimenti costruita dal repository -------------------
build_image() {
  if [ ! -f "$REPO/docker/Dockerfile" ]; then
    echo "errore: Dockerfile non trovato in $REPO/docker" >&2
    exit 1
  fi
  echo "Costruisco l'immagine $IMAGE (la prima volta richiede alcuni minuti)..." >&2
  "$DOCKER" build -f "$REPO/docker/Dockerfile" -t "$IMAGE" \
    --build-arg "GIT_SHA=$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo sconosciuto)" "$REPO" >&2
}

if [ "${O2L_BUILD:-0}" = 1 ]; then
  build_image
elif ! "$DOCKER" image inspect "$IMAGE" >/dev/null 2>&1; then
  echo "Scarico l'immagine $IMAGE..." >&2
  "$DOCKER" pull -q "$IMAGE" >/dev/null 2>&1 || build_image
fi

# L'immagine contiene il programma o2l: se il repository è stato aggiornato e l'immagine
# no, si prova a scaricare quella nuova (senza rete si usa quella che c'è).
if [ "${O2L_UPDATE:-1}" != 0 ] && [ "${O2L_BUILD:-0}" != 1 ]; then
  want="$(git -C "$REPO" rev-parse HEAD 2>/dev/null || true)"
  have="$("$DOCKER" image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$IMAGE" 2>/dev/null || true)"
  if [ -n "$want" ] && [ "$have" != "$want" ]; then
    echo "L'immagine non corrisponde al repository: provo ad aggiornarla..." >&2
    "$DOCKER" pull -q "$IMAGE" >/dev/null 2>&1 || echo "avviso: aggiornamento non riuscito, uso l'immagine locale." >&2
  fi
fi

# --- cartelle assolute indicate in .env (di solito la vault) ---------------------
# Vengono montate allo stesso percorso, così .env vale uguale dentro e fuori.
mounts=()
if [ -f "$PROJECT/.env" ]; then
  while IFS='=' read -r key value; do
    case "$key" in
      OBSIDIAN_NOTES_DIR|MD_SOURCE_DIR|CHAPTERS_DIR|PDF_DIR|MERMAID_DIR|FONTS_DIR|ASSETS_DIR|IMAGES_DIR|COVER_DIR|SOURCES_DIR|CACHE_DIR) ;;
      *) continue ;;
    esac
    value="${value%%#*}"                        # commento finale
    value="${value%"${value##*[![:space:]]}"}"  # spazi finali
    value="${value%\"}"; value="${value#\"}"; value="${value%\'}"; value="${value#\'}"
    case "$value" in
      /*)
        [ -d "$value" ] || continue
        case "$value/" in "$PROJECT"/*) continue ;; esac   # già dentro il progetto
        if [ "$key" = OBSIDIAN_NOTES_DIR ]; then
          mounts+=(-v "$value:$value:ro")
        else
          mounts+=(-v "$value:$value")
        fi
        ;;
      ../*|..)
        echo "avviso: $key=$value esce dal progetto e non è visibile nel container: usa un percorso assoluto." >&2
        ;;
    esac
  done < <(grep -E '^[A-Z_]+=' "$PROJECT/.env" || true)
fi

mkdir -p "$CACHE"
tty_flags=(-i)
if [ -t 0 ] && [ -t 1 ]; then tty_flags=(-it); fi

exec "$DOCKER" run --rm "${tty_flags[@]}" \
  --user "$(id -u):$(id -g)" \
  -v "$PROJECT:/work" \
  -v "$CACHE:/cache" \
  ${mounts[@]+"${mounts[@]}"} \
  "$IMAGE" "$@"
