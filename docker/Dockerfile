# syntax=docker/dockerfile:1
#
# Immagine con tutto il necessario: o2l, Pandoc >= 3.8, TeX Live (LuaLaTeX), Node 22,
# mermaid-cli e Chromium. Si usa tramite scripts/o2l-docker.sh.
#
#   docker build -f docker/Dockerfile -t o2l .

# ---- 1. compilazione di o2l -------------------------------------------------
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked && cp target/release/o2l /o2l

# ---- 2. immagine finale ------------------------------------------------------
FROM node:22-bookworm-slim

ARG PANDOC_VERSION=3.8.2.1
ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
        texlive-luatex texlive-lang-italian texlive-latex-extra texlive-fonts-recommended \
        texlive-science texlive-pictures texlive-plain-generic latexmk \
        texlive-bibtex-extra biber \
        fonts-noto-core fonts-noto-mono fonts-noto-cjk \
        chromium poppler-utils ca-certificates curl \
        graphviz plantuml librsvg2-bin \
    && curl -fsSL -o /tmp/pandoc.deb \
        "https://github.com/jgm/pandoc/releases/download/${PANDOC_VERSION}/pandoc-${PANDOC_VERSION}-1-$(dpkg --print-architecture).deb" \
    && dpkg -i /tmp/pandoc.deb \
    && rm -rf /tmp/pandoc.deb /var/lib/apt/lists/*

# mermaid-cli usa il Chromium di sistema (niente download di Puppeteer)
ENV PUPPETEER_SKIP_DOWNLOAD=true \
    PUPPETEER_EXECUTABLE_PATH=/usr/bin/chromium
RUN npm install -g --no-audit --no-fund @mermaid-js/mermaid-cli@11

# o2l usa questo mmdc (variabile MMDC): aggiunge la configurazione di Chromium per i container
COPY docker/puppeteer.json /opt/o2l/puppeteer.json
COPY docker/mmdc /opt/o2l/mmdc
RUN chmod +x /opt/o2l/mmdc
ENV MMDC=/opt/o2l/mmdc

COPY --from=build /o2l /usr/local/bin/o2l

# Il progetto va montato in /work; HOME e cache TeX in una cartella scrivibile da qualsiasi utente
ENV HOME=/cache \
    TEXMFVAR=/cache/texmf-var \
    TEXMFCACHE=/cache/texmf-cache \
    XDG_CACHE_HOME=/cache
RUN mkdir -p /cache /work && chmod 777 /cache
WORKDIR /work

# commit da cui è costruita l'immagine: scripts/o2l-docker.sh la aggiorna se non corrisponde al repository
ARG GIT_SHA=sconosciuto
LABEL org.opencontainers.image.revision=$GIT_SHA

ENTRYPOINT ["o2l"]
CMD ["--help"]
