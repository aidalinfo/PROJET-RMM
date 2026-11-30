#!/usr/bin/env python3
"""Écrit le lot de commandes VectorCraft qui dessine le symbole du projet et l'exporte.

Le symbole : un cadre d'écran aux angles arrondis, entamé à son coin inférieur droit par un pointeur
qui y entre — la prise en main à distance. Il ne porte aucun nom (le nom du produit n'est pas arrêté,
CDC §5).

Le document VectorCraft a quatre planches de 512 px :
  0 « icone »         fond bleu de la console, symbole blanc (48 px et plus) ;
  1 « symbole-bleu »  symbole seul, bleu, fond transparent ;
  2 « symbole-blanc » symbole seul, blanc, pour fond sombre (la planche est sombre dans la source,
                      les exports sont transparents) ;
  3 « icone-petite »  icône redessinée pour 16 à 32 px : symbole agrandi, cadre et découpe épaissis
                      (à 16 px, le cadre de l'icône normale tombe à un pixel).

Usage (depuis la racine du dépôt) :
  python3 docs/identite/logo/generer-symbole.py docs/identite/logo > symbole.jsonl
  flatpak run --filesystem="$PWD" --command=vectorcraft-cli ai.storyteller.vectorcraft \
      run --commands symbole.jsonl

Chaque paramètre de `P` se surcharge en argument : `generer-symbole.py DOSSIER G=24 tip=0.42`.
"""
import json
import math
import os
import sys

OUT = os.path.abspath(sys.argv[1])
os.makedirs(os.path.join(OUT, "png"), exist_ok=True)

P = dict(
    # cadre : côté, épaisseur, rayon extérieur
    FS=256.0, T=40.0, R=64.0,
    # espace entre le pointeur et le cadre qu'il entame
    G=22.0,
    # pointeur, pointe vers le haut avant rotation : pointe à -a, ailes à (±w, b), encoche à c
    a=110.0, b=80.0, w=80.0, c=36.0,
    # position de la pointe sur la diagonale du cadre (0 coin haut-gauche, 1 coin bas-droit)
    tip=0.40,
    # rayon d'adoucissement des angles du pointeur
    rnd=7.0,
    # fond de l'icône, marge du symbole seul
    R_TILE=112.0, PAD=40.0,
    # icône des petites tailles : agrandissement, épaisseur, espace et adoucissement (en px de planche)
    K_SMALL=1.34, T_SMALL=50.0, G_SMALL=28.0, RND_SMALL=10.0,
    # couleurs : accent de la console (--accent, oklch(0.55 0.19 258)), encre, fond sombre (--side-bg)
    accent="#156cdd", ink="#ffffff", dark="#13161c",
)
for kv in sys.argv[2:]:
    key, value = kv.split("=", 1)
    P[key] = type(P[key])(value)

SIZE, GAP = 512, 64
THETA = math.radians(-45)  # le pointeur vise le coin haut-gauche


def rotate(x, y):
    return (x * math.cos(THETA) - y * math.sin(THETA), x * math.sin(THETA) + y * math.cos(THETA))


def geometry(k):
    """Cadre (x, y, côté) et sommets du pointeur à l'échelle k, l'ensemble centré sur (0, 0)."""
    local = [(0, -P["a"]), (P["w"], P["b"]), (0, P["c"]), (-P["w"], P["b"])]
    arrow = [rotate(x * k, y * k) for x, y in local]
    tip = P["FS"] * k * P["tip"]
    arrow = [(x - arrow[0][0] + tip, y - arrow[0][1] + tip) for x, y in arrow]
    xs = [0, P["FS"] * k] + [p[0] for p in arrow]
    ys = [0, P["FS"] * k] + [p[1] for p in arrow]
    cx, cy = (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2
    size = (max(xs) - min(xs), max(ys) - min(ys))
    return (-cx, -cy, P["FS"] * k), [(x - cx, y - cy) for x, y in arrow], size


steps = []


def add(command, **params):
    """Ajoute une étape ; rend son numéro, que les étapes suivantes citent en "$N.id"."""
    steps.append({"command": command, "params": params})
    return len(steps) - 1


def ref(step, path="id"):
    return f"${step}.{path}"


def polygon(points):
    return "M" + " L".join(f"{x:.3f},{y:.3f}" for x, y in points) + " Z"


def tile(ox):
    t = add("shape.rectangle", x=ox, y=0, width=SIZE, height=SIZE, radius=P["R_TILE"])
    add("paint.setFill", ids=[ref(t)], color=P["accent"])
    add("paint.setStroke", ids=[ref(t)], none=True)
    add("object.setProps", id=ref(t), name="fond")


def symbol(ox, oy, k, color, thickness=None, gap=None, soften=None):
    (fx, fy, fs), arrow, _ = geometry(k)
    fx, fy = fx + ox, fy + oy
    arrow = [(x + ox, y + oy) for x, y in arrow]
    T = (thickness if thickness is not None else P["T"]) * k
    G = (gap if gap is not None else P["G"]) * k
    r = (soften if soften is not None else P["rnd"]) * k
    R = P["R"] * k
    # cadre : rectangle arrondi évidé
    outer = add("shape.rectangle", x=fx, y=fy, width=fs, height=fs, radius=R)
    inner = add("shape.rectangle", x=fx + T, y=fy + T, width=fs - 2 * T, height=fs - 2 * T,
                radius=max(R - T, 0))
    ring = add("object.pathfinder.minusFront", ids=[ref(outer), ref(inner)])
    # découpe : l'enveloppe du pointeur (pointe et ailes, sans l'encoche), élargie de G en joints
    # ronds, retirée du cadre ; l'enveloppe évite de laisser un éclat de cadre entre les ailes
    hull = add("path.create", d=polygon((arrow[0], arrow[1], arrow[3])), closed=True)
    add("select.set", ids=[ref(hull)])
    knockout = add("object.path.offsetPath", offset=G, joins="round")
    frame = add("object.pathfinder.minusFront", ids=[ref(ring, "ids.0"), ref(knockout, "ids.0")])
    add("select.set", ids=[ref(hull)])
    add("edit.clear")
    # pointeur aux angles adoucis : rentré de r en onglets, puis ressorti de r en joints ronds
    raw = add("path.create", d=polygon(arrow), closed=True)
    add("select.set", ids=[ref(raw)])
    inset = add("object.path.offsetPath", offset=-r, joins="miter", miterLimit=10)
    add("select.set", ids=[ref(raw)])
    add("edit.clear")
    add("select.set", ids=[ref(inset, "ids.0")])
    pointer = add("object.path.offsetPath", offset=r, joins="round")
    add("select.set", ids=[ref(inset, "ids.0")])
    add("edit.clear")
    parts = [ref(frame, "ids.0"), ref(pointer, "ids.0")]
    add("paint.setFill", ids=parts, color=color)
    add("paint.setStroke", ids=parts, none=True)
    add("object.setProps", id=ref(frame, "ids.0"), name="cadre")
    add("object.setProps", id=ref(pointer, "ids.0"), name="pointeur")
    group = add("object.group", ids=parts)
    add("object.setProps", id=ref(group), name="symbole")


add("file.new", width=SIZE, height=SIZE, units="Pixels", colorMode="rgb", name="symbole",
    artboards=4, artboardLayout={"layout": "row", "spacing": GAP})
add("artboard.setProps", artboards=[
    {"index": 0, "name": "icone"},
    {"index": 1, "name": "symbole-bleu"},
    {"index": 2, "name": "symbole-blanc", "color": P["dark"]},
    {"index": 3, "name": "icone-petite"},
])

tile(0)
symbol(SIZE / 2, SIZE / 2, 1.0, P["ink"])

_, _, (bw, bh) = geometry(1.0)
k = (SIZE - 2 * P["PAD"]) / max(bw, bh)
symbol(1 * (SIZE + GAP) + SIZE / 2, SIZE / 2, k, P["accent"])
symbol(2 * (SIZE + GAP) + SIZE / 2, SIZE / 2, k, P["ink"])

ks = P["K_SMALL"]
tile(3 * (SIZE + GAP))
symbol(3 * (SIZE + GAP) + SIZE / 2, SIZE / 2, ks, P["ink"],
       thickness=P["T_SMALL"] / ks, gap=P["G_SMALL"] / ks, soften=P["RND_SMALL"] / ks)

add("document.save", path=f"{OUT}/symbole.vectorcraft")
add("document.export", path=f"{OUT}/icone.svg", artboard=0)
add("document.export", path=f"{OUT}/symbole-bleu.svg", artboard=1)
add("document.export", path=f"{OUT}/symbole-blanc.svg", artboard=2, includeArtboardFill=False)
add("document.export", path=f"{OUT}/icone-petite.svg", artboard=3)
for s in (16, 24, 32):
    add("document.export", path=f"{OUT}/png/icone-{s}.png", artboard=3, scale=s / SIZE)
for s in (48, 64, 128, 180, 192, 256, 512, 1024):
    add("document.export", path=f"{OUT}/png/icone-{s}.png", artboard=0, scale=s / SIZE)
for name, index in (("symbole-bleu", 1), ("symbole-blanc", 2)):
    add("document.export", path=f"{OUT}/png/{name}-512.png", artboard=index, includeArtboardFill=False)
    add("document.export", path=f"{OUT}/png/{name}-1024.png", artboard=index, scale=2,
        includeArtboardFill=False)

for step in steps:
    print(json.dumps(step, ensure_ascii=False))
