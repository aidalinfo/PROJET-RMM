# Règles d'interface pour ajouter un écran à la console RMM

> **Bloc proposé pour `CLAUDE.md`** (section Conventions) ou pour `docs/console/`. Rien n'est encore validé :
> les règles marquées **[proposition]** attendent la décision du commanditaire. Les autres décrivent ce que
> la console fait déjà (commit 23860b3) et ce que la maquette impose (`docs/console/maquette.md`, qui fait foi).

---

## 1. Avant de coder : la mini-spec (5 lignes, dans la description de la tâche Sève)

```
Écran de la maquette : §3.x <nom> | absent de la maquette (écart E.. à créer dans maquette.md §5)
Gabarit : liste | fiche | formulaire | réglages | authentification | aide
Action principale : <verbe + objet> (une seule, bouton bleu)
États : chargement · vide · aucun résultat · erreur · hors ligne (appareil) · droits insuffisants
Non-objectif touché : aucun | N.. (alors : demander au commanditaire, ne pas coder)
```

Un écran absent de la maquette s'ajoute **dans le style de la maquette** et se déclare comme écart (§5).

## 2. Jetons : jamais de valeur en dur

- Couleurs : uniquement les variables `--bg`, `--surface`, `--surface-2`, `--border`, `--text`, `--text-2`,
  `--text-3`, `--accent`, `--accent-soft`, `--ok`, `--warn`, `--err` (et `-soft`). Aucune couleur hex dans un `.vue`.
- Titres : `rmm-h1` (28 px) et `rmm-h2` (16 px). Pas de `text-[30px]` sur un titre.
- **[proposition]** Texte : 5 tailles seulement, en px : 11 (capitales de section), 12 (pastille, en-tête de
  tableau, aide), 13 (libellé, ligne), 14 (texte courant), 15 (nom en en-tête de fiche). Pas de 11,5, 12,5,
  13,5.
- **[décidé]** Racine à 16 px (`html { font-size: 16px }`) : 1 rem = 16 px, comme dans la maquette.
- **[proposition]** Largeurs : `--w-form` 760 px, `--w-read` 1080 px, `--w-page` 1360 px. Pas de nouvelle
  largeur à la main.
- **[proposition]** `--text-3` est réservé aux textes de plus de 18 px ou aux informations redondantes tant
  que sa valeur n'est pas foncée (3,7:1 sur le fond clair).

## 3. Composants existants à réutiliser

| Besoin | Utiliser | Pas |
| --- | --- | --- |
| Bouton | `.rmm-btn` (+ `--primary`, `--danger`, `--ghost`, `--lg`) | un bouton stylé à la main |
| Champ | `.rmm-input` (40 px ; `--lg` 44 px sur la connexion) | une autre hauteur |
| Carte | `.rmm-card` | une ombre ou un rayon écrit à la main |
| Pastille d'état | `DeviceStatusPill`, `ExecutionStatusPill`, `DeploymentStatusPill`… sur `.rmm-pill` | un badge Nuxt UI recoloré |
| Boîte de dialogue | `RmmModal` (largeurs 460 à 580 px) | `UModal` nu |
| Réglages | `SettingsShell`, `SettingsCard`, `SettingsRow` | une page de réglages libre |
| Choix exclusif court (2 à 4 options) | `SegmentedControl` | des boutons radio stylés à la main |
| Icône | `RmmIcon` (Material Symbols Rounded, contour par défaut) | Lucide, emoji |
| Retour | `BackButton` | un lien « ← » écrit à la main |
| Erreur de formulaire | `FormError` sous le formulaire | une alerte en haut de page |

## 4. Règles d'usage

- **1 action principale par vue**, à droite du titre ; le reste en boutons secondaires ou dans `more_horiz`.
- Une action **destructive** demande de saisir le nom de l'objet (déjà fait pour l'organisation et l'appareil).
- Un appareil **hors ligne** est signalé, jamais mis en file d'attente en silence (lot 2, critère 5 ; E16).
- Pas de bouton factice : une fonction non configurée n'est pas affichée (E9).
- Toute chaîne passe par `i18n/locales/fr.json` **et** `en.json`.
- Valeurs techniques (IP, version, identifiant, raccourci, compteur) en **Geist Mono**.
- Cible cliquable de 24 px au moins, 44 px recommandés pour les actions principales.

## 5. Mots

- **Appareil** pour l'objet géré dans toute l'interface. « Machine » et « poste » : seulement dans un texte
  technique ou d'aide qui parle du matériel. **[proposition]**
- **Agent** = le logiciel installé sur l'appareil. **Agent IA** = toujours avec « IA ».
- Vouvoiement, phrases courtes, verbe à l'infinitif sur les boutons (« Exporter », « Ajouter un appareil »).
- Pas de pluriel « (s) » : deux clés i18n (`one` / `other`). Pas de tiret long « — » dans un libellé : « · ».
- Apostrophe typographique ’ partout.

## 6. Avant de livrer

- [ ] Captures à 1 280 × 800 en clair et en sombre, données réalistes, jointes à la tâche.
- [ ] États vide, chargement et erreur visibles (E28).
- [ ] Contraste ≥ 4,5:1 pour tout texte de moins de 18 px.
- [ ] Écart avec la maquette déclaré dans `docs/console/maquette.md` §5.
