#!/usr/bin/env python3
"""Confronta due PDF: pagine, formato, testo e pixel. Esce con 1 se differiscono.

uso: pdfcmp.py A.pdf B.pdf [dpi]   (richiede poppler: pdfinfo, pdftotext, pdftoppm)
"""
import glob, os, struct, subprocess, sys, tempfile, zlib


def info(path):
    out = subprocess.run(["pdfinfo", path], capture_output=True, text=True, check=True).stdout
    return {l.split(":")[0]: l.split(":", 1)[1].strip() for l in out.splitlines() if ":" in l}


def text(path):
    return subprocess.run(["pdftotext", "-layout", path, "-"], capture_output=True, text=True, check=True).stdout


def pixels(folder):
    pages = {}
    for f in sorted(glob.glob(os.path.join(folder, "*.png"))):
        data, i, idat = open(f, "rb").read(), 8, b""
        while i < len(data):
            n = struct.unpack(">I", data[i:i + 4])[0]
            if data[i + 4:i + 8] == b"IDAT":
                idat += data[i + 8:i + 8 + n]
            i += 12 + n
        pages[os.path.basename(f)] = zlib.decompress(idat)
    return pages


def main():
    a, b = sys.argv[1], sys.argv[2]
    dpi = sys.argv[3] if len(sys.argv) > 3 else "50"
    ia, ib = info(a), info(b)
    ta, tb = text(a), text(b)
    la, lb = ta.splitlines(), tb.splitlines()
    text_diff = sum(1 for x, y in zip(la, lb) if x != y) + abs(len(la) - len(lb))
    with tempfile.TemporaryDirectory() as tmp:
        da, db = os.path.join(tmp, "a"), os.path.join(tmp, "b")
        os.makedirs(da), os.makedirs(db)
        subprocess.run(["pdftoppm", "-r", dpi, "-png", a, da + "/p"], check=True)
        subprocess.run(["pdftoppm", "-r", dpi, "-png", b, db + "/p"], check=True)
        pa, pb = pixels(da), pixels(db)
    diff = [k for k in sorted(set(pa) | set(pb)) if pa.get(k) != pb.get(k)]
    same_pages = ia.get("Pages") == ib.get("Pages") and ia.get("Page size") == ib.get("Page size")
    print(f"pagine {ia.get('Pages')}/{ib.get('Pages')}  formato {ia.get('Page size')} | {ib.get('Page size')}")
    print(f"parole {len(ta.split())}/{len(tb.split())}  righe di testo diverse: {text_diff}")
    print(f"pagine diverse al pixel ({dpi} dpi): {diff if diff else 'nessuna'}")
    sys.exit(0 if same_pages and text_diff == 0 and not diff else 1)


main()
