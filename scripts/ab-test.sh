#!/usr/bin/env bash
# Confronto A/B con compilazione vera: progetto originale (bash + Lua) contro questo porting.
#
# uso: scripts/ab-test.sh <cartella-del-progetto-originale> [formati...]   (default: A4 Screen)
#
# Richiede: pandoc >= 3.8, lualatex (con i font del progetto), mmdc, poppler-utils, python3.
# Non modifica l'originale (lo copia) né questo repository: lavora in una cartella temporanea
# (AB_DIR per sceglierla). Esce con 1 se un controllo fallisce.
set -uo pipefail

ORIG=${1:?uso: $0 <progetto-originale> [formati...]}; shift
FORMATS=("$@"); [ ${#FORMATS[@]} -eq 0 ] && FORMATS=(A4 Screen)
REPO=$(cd "$(dirname "$0")/.." && pwd)
W=${AB_DIR:-$(mktemp -d)}
O2L=${O2L:-$REPO/target/release/o2l}
FAIL=0

ok()   { echo "  ok   $*"; }
bad()  { echo "  FAIL $*"; FAIL=1; }
# ultime righe di un log di compilazione, così l'errore si legge anche nell'output del job CI
tailog() { echo "  --- ultime righe di $1:"; tail -n 25 "$1" 2>/dev/null | sed "s/^/      /"; }
need() { command -v "$1" >/dev/null || { echo "manca $1"; exit 2; }; }
for t in pandoc lualatex mmdc pdfinfo pdftotext pdftoppm python3; do need $t; done
[ -x "$O2L" ] || (cd "$REPO" && cargo build --release -q) || exit 2

echo "== Preparazione in $W"
rm -rf "$W/A" "$W/B" "$W/vault"; mkdir -p "$W/A" "$W/B" "$W/vault"
cp "$REPO/tests/fixtures/Example.md" "$W/vault/"
# ==evidenziato== e' un'estensione del porting: l'originale lo lascia come testo. Per il confronto
# lo si toglie dalla nota (vale per entrambe le parti); il comportamento e' coperto dai test unitari.
sed -i -E 's/==([^=]+)==/\1/g' "$W/vault/Example.md"
# Anche [!esempio]/[!example] ora sono numerati ("Esempio x.y"): l'originale li rende senza numero.
sed -i -E 's/\[!(esempio|example)\]/[!info]/g' "$W/vault/Example.md"
cp -r "$ORIG/." "$W/A/"; rm -rf "$W/A/.git"
(cd "$REPO" && git ls-files | tar cf - -T -) | tar xf - -C "$W/B"
cp -rn "$W/A/fonts/." "$W/B/src/fonts/" 2>/dev/null
cp -rn "$W/A/sources/." "$W/B/media/cover/" 2>/dev/null
# Il main.tex del porting elenca le note della cartella di esempio: per l'A/B serve solo Example.
sed -i -e '/\\part\[/d' -e '/\\input{chapters/d' "$W/B/main.tex"
sed -i 's|\\end{document}|  \\part[Output di esempio]{Esempio}\n  \\input{chapters/Example.tex}\n\\end{document}|' "$W/B/main.tex"
# I titoli con spazio riservato (almeno due righe di testo) sono un'estensione: nel confronto si tolgono.
sed -i '/\\preto\\/d' "$W/B/src/latex/o2l_layout.tex"
# l'originale compila solo A4 e Screen: nella copia si abilitano anche gli altri due, se richiesti
sed -i "s|    # B5J)        printf|    B5J)        printf|" "$W/A/build/build.sh"
grep -q "Print2Up)" "$W/A/build/build.sh" || \
  sed -i "s|    B5J)        printf 'paperwidth=182mm,paperheight=257mm' ;;|&\n    Print2Up)   printf 'a5paper' ;;|" "$W/A/build/build.sh"
# A usa il layout originale (build/, Images/); B il layout nuovo (src/latex, media/images)
for d in A B; do
  if [ "$d" = A ]; then ASSETS=build; IMG=Images; else ASSETS=src/latex; IMG=media/images; fi
  mkdir -p "$W/$d/$ASSETS/node_modules/.bin" "$W/$d/$IMG"
  printf 'OBSIDIAN_NOTES_DIR="%s"\n' "$W/vault" > "$W/$d/.env"
  python3 "$REPO/scripts/mkpng.py" "$W/$d/$IMG/aside.png" "$W/$d/$IMG/logo.png"
done
# L'originale genera PDF Mermaid a pagina intera (mmdc senza --pdfFit) e li scala: difetto
# corretto di proposito nel porting. Nella copia A si applica lo stesso rimedio (PDF
# ritagliato, dimensioni naturali, ridotto solo se non entra), cosi' il confronto resta
# sul resto. mermaid-cli 11 vuole --pdfFit, la 12 non lo conosce piu': si prova e si ripiega.
printf '#!/bin/sh\n"%s" "$@" --pdfFit 2>/dev/null || exec "%s" "$@"\n' "$(command -v mmdc)" "$(command -v mmdc)" > "$W/A/build/node_modules/.bin/mmdc"
chmod +x "$W/A/build/node_modules/.bin/mmdc"
python3 - "$W/A/build/mermaid.sty" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
old = """      \\includegraphics[
        width=\\linewidth,
        height=0.36\\textheight,
        keepaspectratio
      ]{\\mermaid@output}%"""
new = """      \\sbox\\mermaid@box{\\includegraphics{\\mermaid@output}}%
      \\ifdim\\wd\\mermaid@box>\\linewidth
        \\includegraphics[width=\\linewidth,height=0.36\\textheight,keepaspectratio]{\\mermaid@output}%
      \\else\\ifdim\\ht\\mermaid@box>0.36\\textheight
        \\includegraphics[width=\\linewidth,height=0.36\\textheight,keepaspectratio]{\\mermaid@output}%
      \\else
        \\usebox\\mermaid@box
      \\fi\\fi"""
assert old in s
s = s.replace(old, new).replace("\\newcounter{mermaid}", "\\newcounter{mermaid}\n\\newsavebox{\\mermaid@box}")
open(p, "w").write(s)
PY
# mmdc di B: conta le chiamate, per verificare la cache dei diagrammi
CALLS="$W/mmdc-calls.txt"; : > "$CALLS"
# (si contano solo le chiamate riuscite: con mermaid-cli 12 il primo tentativo con --pdfFit fallisce)
printf '#!/bin/sh\n"%s" "$@"\nrc=$?\n[ "$rc" -eq 0 ] && echo x >> "%s"\nexit "$rc"\n' "$(command -v mmdc)" "$CALLS" > "$W/B/src/latex/node_modules/.bin/mmdc"
chmod +x "$W/B/src/latex/node_modules/.bin/mmdc"

echo "== 1. Stesso risultato dell'originale"
for f in "${FORMATS[@]}"; do
  (cd "$W/A" && rm -rf pdf && timeout 600 bash build/build.sh "$f" >"$W/A-$f.log" 2>&1) || { bad "originale $f non compila (vedi $W/A-$f.log)"; tailog "$W/A-$f.log"; continue; }
  (cd "$W/B" && rm -rf pdf .o2l-cache && timeout 600 "$O2L" build "$f" >"$W/B-$f.log" 2>&1) || { bad "porting $f non compila (vedi $W/B-$f.log)"; tailog "$W/B-$f.log"; continue; }
  if python3 "$REPO/scripts/pdfcmp.py" "$W/A/pdf/main-$f.pdf" "$W/B/pdf/main-$f.pdf" 50 >"$W/cmp-$f.txt"; then
    ok "$f identico ($(head -1 "$W/cmp-$f.txt"))"
  else
    bad "$f diverso"; cat "$W/cmp-$f.txt"
  fi
done

F=${FORMATS[0]}
echo "== 2. Build incrementale ($F)"
rm -rf "$W/B/pdf" "$W/B/.o2l-cache" "$W/B/chapters"; : > "$CALLS"
(cd "$W/B" && "$O2L" build "$F" >"$W/B-i1.log" 2>&1) || bad "prima build"
N1=$(wc -l < "$CALLS")
DIAGRAMS=$(grep -c '^```mermaid' "$W/vault/Example.md" || true)
[ "$N1" -eq "$DIAGRAMS" ] && ok "mmdc chiamato $N1 volte (uno per diagramma)" || bad "mmdc chiamato $N1 volte, diagrammi $DIAGRAMS"
PDFS=$(ls "$W"/B/.o2l-cache/mermaid/"$F"/*.pdf 2>/dev/null | wc -l)
[ "$PDFS" -eq "$DIAGRAMS" ] && ok "PDF dei diagrammi conservati ($PDFS)" || bad "PDF dei diagrammi: $PDFS invece di $DIAGRAMS"

touch "$W/vault/Example.md"
(cd "$W/B" && "$O2L" build "$F" >"$W/B-i2.log" 2>&1)
grep -q "invariato" "$W/B-i2.log" && ok "nessuna modifica: PDF non ricompilato" || bad "ricompilato senza modifiche"

touch "$W/B/media/images/aside.png" "$W/B/main.tex"
(cd "$W/B" && "$O2L" build "$F" >"$W/B-i2b.log" 2>&1)
grep -q "invariato" "$W/B-i2b.log" && ok "touch di immagine e main.tex (stesso contenuto): PDF non ricompilato" || bad "ricompilato per un semplice touch"

echo "x" >> "$W/B/media/images/aside.png"   # un byte in più: l'immagine è cambiata davvero
(cd "$W/B" && "$O2L" build "$F" >"$W/B-i2c.log" 2>&1)
grep -q "invariato" "$W/B-i2c.log" && bad "immagine modificata ma PDF non ricompilato" || ok "immagine modificata: PDF ricompilato"
python3 "$REPO/scripts/mkpng.py" "$W/B/media/images/aside.png"

# una nota nuova non cambia i diagrammi esistenti: nessuna nuova chiamata a mmdc
printf '# Seconda\n\ntesto\n' > "$W/vault/Seconda.md"
(cd "$W/B" && "$O2L" build "$F" >"$W/B-i3.log" 2>&1)
[ "$(wc -l < "$CALLS")" -eq "$N1" ] && ok "nuova nota: nessun diagramma rigenerato" || bad "diagrammi rigenerati senza motivo"

sed -i 's/\[Do Something\]/[Do Something Else]/' "$W/vault/Example.md"
(cd "$W/B" && "$O2L" build "$F" >"$W/B-i4.log" 2>&1) || bad "build dopo modifica del diagramma"
[ "$(wc -l < "$CALLS")" -eq $((N1 + 1)) ] && ok "diagramma modificato: una sola chiamata a mmdc" || bad "chiamate a mmdc: $(wc -l < "$CALLS") (attese $((N1 + 1)))"
[ "$(ls "$W"/B/.o2l-cache/mermaid/"$F"/*.pdf | wc -l)" -eq "$DIAGRAMS" ] && ok "PDF vecchio rimosso" || bad "PDF dei diagrammi non coerenti"

echo
[ $FAIL -eq 0 ] && echo "TUTTO OK (lavoro in $W)" || echo "ALCUNI CONTROLLI FALLITI (log in $W)"
exit $FAIL
