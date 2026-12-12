#!/usr/bin/env python3
"""Genera TlakuTest-Bidi.ttf: fuente sintética de prueba para el texto de derecha a izquierda.

Obra propia del proyecto (MIT, ver README.txt): cada letra es un rectángulo de ancho y altura
conocidos, no deriva de ninguna fuente existente. No necesita fonttools: arma las tablas a mano
con `struct` (head, hhea, maxp, hmtx, cmap, loca, glyf, post, name, OS/2, GSUB).
Uso: python3 make_bidi_font.py   (reescribe TlakuTest-Bidi.ttf)

Contenido:
- Hebreo: alef (U+05D0, ancho 600, alto 700), bet (U+05D1, 500, 500), gimel (U+05D2, 400, 300).
- Árabe con unión (GSUB isol/init/medi/fina de la escritura arab): beh (U+0628) con cuatro formas
  de alto distinto, alef (U+0627) con forma aislada y final.
- Latín y números: a (500x500), b (500x700), 1 (300x700), 2 (400x700); espacio (300).
- Paréntesis asimétricos: "(" tiene la barra a la izquierda y ")" a la derecha, para comprobar
  que en un tramo de derecha a izquierda se usa el glifo espejo.
"""
import os
import struct

UPM = 1000


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x0, y1), (x1, y1), (x1, y0)]  # horario: exterior en TrueType


# nombre: (ancho, contornos). El orden define los índices de glifo.
GLYPHS = [
    (".notdef", 500, [rect(50, 0, 450, 700)]),
    ("space", 300, []),
    ("alef_he", 600, [rect(50, 0, 550, 700)]),
    ("bet_he", 500, [rect(50, 0, 450, 500)]),
    ("gimel_he", 400, [rect(50, 0, 350, 300)]),
    ("beh", 500, [rect(50, 0, 450, 400)]),
    ("beh.init", 300, [rect(50, 0, 250, 450)]),
    ("beh.medi", 250, [rect(0, 0, 250, 500)]),
    ("beh.fina", 350, [rect(0, 0, 300, 550)]),
    ("alef_ar", 250, [rect(50, 0, 200, 700)]),
    ("alef_ar.fina", 250, [rect(0, 0, 200, 750)]),
    ("a", 500, [rect(50, 0, 450, 500)]),
    ("b", 500, [rect(50, 0, 450, 700)]),
    ("a.ss01", 500, [rect(50, 0, 450, 600)]),
    ("one", 300, [rect(50, 0, 250, 700)]),
    ("two", 400, [rect(50, 0, 350, 700)]),
    ("parenleft", 300, [rect(50, 0, 120, 700)]),
    ("parenright", 300, [rect(180, 0, 250, 700)]),
]
INDEX = {name: i for i, (name, _, _) in enumerate(GLYPHS)}
CMAP = {
    0x20: "space", 0x61: "a", 0x62: "b", 0x31: "one", 0x32: "two", 0x28: "parenleft",
    0x29: "parenright", 0x05D0: "alef_he", 0x05D1: "bet_he", 0x05D2: "gimel_he",
    0x0628: "beh", 0x0627: "alef_ar",
}
# Formas de unión: (etiqueta, glifo base -> glifo sustituto).
JOINING = [
    ("fina", {"beh": "beh.fina", "alef_ar": "alef_ar.fina"}),
    ("init", {"beh": "beh.init"}),
    ("isol", {}),
    ("medi", {"beh": "beh.medi"}),
]


# Conjunto estilístico con nombre propio (tabla `name`, id 256): a -> a.ss01.
STYLISTIC = ("ss01", {"a": "a.ss01"})
SS01_NAME_ID = 256


def u16(*v):
    return struct.pack(">" + "H" * len(v), *v)


def glyf_entry(contours):
    if not contours:
        return b""
    pts = [p for c in contours for p in c]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    out = struct.pack(">hhhhh", len(contours), min(xs), min(ys), max(xs), max(ys))
    end, n = [], 0
    for c in contours:
        n += len(c)
        end.append(n - 1)
    out += u16(*end) + u16(0)
    out += bytes([1] * len(pts))  # todos en la curva, deltas de 16 bits
    px = py = 0
    dx = dy = b""
    for x, y in pts:
        dx += struct.pack(">h", x - px)
        dy += struct.pack(">h", y - py)
        px, py = x, y
    out += dx + dy
    return out + b"\0" * (-len(out) % 4)


def coverage(glyphs):
    ids = sorted(INDEX[g] for g in glyphs)
    return u16(1, len(ids), *ids)


def gsub():
    # Una consulta de sustitución simple (tipo 1, formato 2) por función.
    feats = sorted([(tag, m) for tag, m in JOINING if m] + [STYLISTIC])
    lookups = []
    for _, m in feats:
        keys = sorted(m, key=lambda g: INDEX[g])
        cov = coverage(keys)
        body = u16(2, 6 + 2 * len(keys), len(keys), *[INDEX[m[k]] for k in keys])
        sub = body + cov
        lookups.append(u16(1, 0, 1, 8) + sub)
    # LookupList
    ll_head = 2 + 2 * len(lookups)
    offs, pos = [], ll_head
    for lk in lookups:
        offs.append(pos)
        pos += len(lk)
    lookup_list = u16(len(lookups), *offs) + b"".join(lookups)
    # FeatureList (etiquetas en orden alfabético)
    order = sorted(range(len(feats)), key=lambda i: feats[i][0])
    fl_head = 2 + 6 * len(feats)
    records, tables = b"", b""
    for rank, i in enumerate(order):
        records += feats[i][0].encode() + u16(fl_head + len(tables))
        if feats[i][0] == "ss01":
            # FeatureParams de un conjunto estilístico: versión 0 y el nombre para la interfaz.
            tables += u16(6, 1, i) + u16(0, SS01_NAME_ID)
        else:
            tables += u16(0, 1, i)
    feature_list = u16(len(feats)) + records + tables
    # ScriptList: arab (uniones) y latn (conjunto estilístico), cada una con un LangSys por omisión.
    def script_table(indices):
        return u16(4, 0) + u16(0, 0xFFFF, len(indices), *indices)

    tags = [t for t, _ in feats]
    arab = script_table([tags.index(t) for t in ("fina", "init", "medi")])
    latn = script_table([tags.index("ss01")])
    script_list = u16(2) + b"arab" + u16(14) + b"latn" + u16(14 + len(arab)) + arab + latn
    head = 10
    sl_off = head
    fl_off = sl_off + len(script_list)
    ll_off = fl_off + len(feature_list)
    return struct.pack(">HHHHH", 1, 0, sl_off, fl_off, ll_off) + script_list + feature_list + lookup_list


def build():
    glyf, loca, hmtx = b"", [0], b""
    for _, w, contours in GLYPHS:
        entry = glyf_entry(contours)
        glyf += entry
        loca.append(len(glyf))
        xmin = min((p[0] for c in contours for p in c), default=0)
        hmtx += struct.pack(">Hh", w, xmin)
    n = len(GLYPHS)
    head = struct.pack(">IIIIHHqqhhhhHHhhh", 0x00010000, 0x00010000, 0, 0x5F0F3CF5, 0, UPM, 0, 0,
                       0, 0, 600, 800, 0, 8, 2, 1, 0)
    hhea = struct.pack(">Ihhh" + "H" + "hhh" + "hhh" + "hhhh" + "h" + "H", 0x00010000, 800, -200, 0,
                       600, 0, 0, 600, 1, 0, 0, 0, 0, 0, 0, 0, n)
    maxp = struct.pack(">IH" + "H" * 13, 0x00010000, n, 4, 2, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0)
    groups = sorted(CMAP.items())
    cmap_sub = struct.pack(">HHIII", 12, 0, 16 + 12 * len(groups), 0, len(groups))
    for cp, g in groups:
        cmap_sub += struct.pack(">III", cp, cp, INDEX[g])
    cmap = struct.pack(">HHHHI", 0, 1, 3, 10, 12) + cmap_sub
    post = struct.pack(">IIhhIIIII", 0x00030000, 0, -100, 50, 0, 0, 0, 0, 0)
    names = {1: "Tlaku Bidi", 2: "Regular", 4: "Tlaku Bidi Regular", 6: "TlakuBidi-Regular", SS01_NAME_ID: "Tall A"}
    recs, strings = b"", b""
    for nid in sorted(names):
        s = names[nid].encode("utf-16-be")
        recs += struct.pack(">HHHHHH", 3, 1, 0x409, nid, len(s), len(strings))
        strings += s
    name = struct.pack(">HHH", 0, len(names), 6 + 12 * len(names)) + recs + strings
    os2 = struct.pack(">HhHHH" + "h" * 8 + "hhh" + "10s" + "IIII" + "4s" + "HHH" + "hhh" + "HH" + "II" + "hhHHH",
                      *([4, 500, 400, 5, 0] + [0] * 8 + [50, 250, 0] + [b"\0" * 10] + [0, 0, 0, 0]
                        + [b"TLKU"] + [0x40, 0x20, 0x05D2] + [800, -200, 0] + [800, 200] + [1, 0]
                        + [500, 700, 0, 0x20, 1]))
    long_loca = b"".join(struct.pack(">I", o) for o in loca)
    tables = {
        b"GSUB": gsub(), b"OS/2": os2, b"cmap": cmap, b"glyf": glyf, b"head": head, b"hhea": hhea,
        b"hmtx": hmtx, b"loca": long_loca, b"maxp": maxp, b"name": name, b"post": post,
    }
    count = len(tables)
    out = struct.pack(">IHHHH", 0x00010000, count, 128, 3, count * 16 - 128)
    offset = 12 + 16 * count
    body = b""
    for tag in sorted(tables):
        data = tables[tag]
        padded = data + b"\0" * (-len(data) % 4)
        total = sum(struct.unpack(">%dI" % (len(padded) // 4), padded)) & 0xFFFFFFFF
        out += tag + struct.pack(">III", total, offset + len(body), len(data))
        body += padded
    return out + body


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    data = build()
    with open(os.path.join(here, "TlakuTest-Bidi.ttf"), "wb") as f:
        f.write(data)
    print("TlakuTest-Bidi.ttf", len(data), "bytes")
