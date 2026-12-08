# Identité visuelle

## Le symbole

<p>
  <img src="logo/icone.svg" width="128" alt="Icône : le symbole blanc sur fond bleu">
  &nbsp;&nbsp;
  <img src="logo/symbole-bleu.svg" width="128" alt="Symbole bleu sur fond transparent">
</p>

Un cadre d'écran aux angles arrondis, entamé à son coin par un pointeur qui y entre : la prise en main
à distance, cœur du produit. Le pointeur vient de l'extérieur du cadre, comme le technicien qui
intervient sur le poste.

**Le symbole ne porte aucun nom.** Le nom du produit n'est pas arrêté (CDC §5) : le symbole reste
valable quel que soit le nom retenu. Le logotype (symbole + nom) se composera une fois le nom choisi.

**La console ne l'utilise pas encore.** Elle affiche l'icône « hub » de la maquette, qui fait foi pour
l'interface ; remplacer `AppLogo.vue` et `favicon.svg` par ce symbole est une décision à part.

## Fichiers

| Fichier | Usage |
|---|---|
| `logo/symbole.vectorcraft` | Source VectorCraft, quatre planches (ci-dessous). |
| `logo/icone.svg` | Icône d'application : symbole blanc sur fond bleu arrondi. À partir de 48 px. |
| `logo/icone-petite.svg` | Même icône redessinée pour 16 à 32 px (favicon, onglets) : symbole agrandi, cadre et découpe épaissis. |
| `logo/symbole-bleu.svg` | Symbole seul, bleu, sur fond clair. |
| `logo/symbole-blanc.svg` | Symbole seul, blanc, sur fond sombre ou sur le bleu. |
| `logo/png/icone-<taille>.png` | Icône en 16, 24, 32 (version petite), 48, 64, 128, 180, 192, 256, 512 et 1024 px. |
| `logo/png/symbole-<couleur>-<taille>.png` | Symbole seul, fond transparent, en 512 et 1024 px. |
| `logo/generer-symbole.py` | Écrit le lot de commandes VectorCraft qui dessine et exporte tout ce qui précède. |

## Couleurs

| Rôle | Valeur | Origine |
|---|---|---|
| Bleu | `#156cdd` | `--accent` de la console, `oklch(0.55 0.19 258)` |
| Blanc | `#ffffff` | `--accent-ink` |
| Fond sombre de référence | `#13161c` | `--side-bg`, `oklch(0.2 0.012 260)` |

## Règles d'usage

- Garder autour du symbole un espace libre au moins égal à l'épaisseur du cadre.
- En dessous de 48 px, prendre `icone-petite` : à 16 px, le cadre de l'icône normale tombe à un pixel.
- Symbole seul : pas en dessous de 24 px.
- Ne pas déformer, ne pas recolorer hors bleu et blanc, ne pas séparer le pointeur du cadre.

## Régénérer

Le symbole est dessiné avec VectorCraft (suite ArtCraft) en mode automatisé, sans fenêtre : formes
de base, opérations de Pathfinder et décalage de contour. Toute la géométrie est paramétrée en tête
de `generer-symbole.py` (épaisseur du cadre, espace de découpe, forme et position du pointeur).
Depuis la racine du dépôt :

```sh
python3 docs/identite/logo/generer-symbole.py docs/identite/logo > "$TMPDIR/symbole.jsonl"
flatpak run --filesystem="$PWD" --filesystem="$TMPDIR" --command=vectorcraft-cli \
    ai.storyteller.vectorcraft run --commands "$TMPDIR/symbole.jsonl"
```

Un paramètre se surcharge en argument du générateur, par exemple `G=24 tip=0.42`.

## Brandbook

Les règles d'usage du symbole, des couleurs, de la typographie et des composants de la console sont
rassemblées dans le [brandbook RMM](../brandbook/README.md).
