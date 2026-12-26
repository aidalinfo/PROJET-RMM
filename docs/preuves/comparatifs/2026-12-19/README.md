# Preuves des comparatifs : compléments du 19/12/2026 (issue #267)

Complète le dossier du 18/12 ([../2026-12-18/README.md](../2026-12-18/README.md)). Les lignes de preuve restent
dans `../2026-12-18/PREUVES-LIGNE-A-LIGNE.md` ; les lignes corrigées le 19/12 renvoient ici.

## Revue des agents (19/12/2026)

`revue/resultat-tactical-rmm.json` : résultat de la revue par agents des affirmations de la page Tactical RMM
(N°, verdict, motif, correction FR/EN, sources). Corrections appliquées le 19/12 à la page Tactical RMM (FR et EN) :

| N° | Correction |
|---|---|
| 1 / 2 | « En bref » : l'éditeur vend aussi des instances hébergées (offre « Hosted ») |
| 23 / 24, 87 / 88 | Licence : accord écrit préalable d'AmidaWare pour tout usage commercial ou à but lucratif, usage exclu dans un autre service commercial (SaaS, hébergement géré, installation ou configuration, vente). **Rétablit une formule que la relecture juridique du 17/12 soir avait fait retirer : à confirmer par la relecture juridique avant l'intégration.** |
| 59 / 60 | Systèmes : Windows 7, 8.1, 10 et 11, Server 2008 R2, 2012 R2, 2016, 2019, 2022 et 2025 (pas de plage) |
| 19 / 20 (hors liste) | Prix : grille auto-hébergée (parrainage) et grille hébergée (« Hosted ») de la page Pricing |
| 31 / 32 (hors liste) | Lieu d'hébergement : offre « Hosted » mentionnée, lieu non indiqué dans les pages consultées |
| Cellule Prix PALMI (EN, page Tactical RMM) | Alignée sur le français : « Self-hosted: available now, with no license fee (AGPL-3.0). » ; le même écart sur les quatre autres pages anglaises est traité par la refonte (#267) |

Les autres pages et corrections de la revue sont traitées par la refonte (#267).

## Captures

L'empreinte est celle de l'original. `concurrents/` ne garde que les passages cités (`../README.md`) ; le PDF et
les textes complets sont conservés à part.

| Fichier | Source | Capture | SHA-256 |
|---|---|---|---|
| `concurrents/c26-tacticalrmm-com-pricing-attributs.txt` | attributs `data-*` des cartes de prix, extraits du HTML servi par https://tacticalrmm.com/pricing/ (`curl`, 19/12/2026 11:38 UTC ; SHA-256 du HTML complet `f74040871724292dadc8a1dec5bc22132209e9fc7e4936c7677197719b9a2677`, non engagé : l'analyse de secrets y signale, ligne 143, le jeton public du script de mesure d'audience Cloudflare de la page (`data-cf-beacon`) ; copie conservée hors dépôt dans le dossier partagé `palmi-gtm/revue/captures-2026-12-19/`) | 19/12/2026 11:38 UTC | `0e363c4775a0a5982afc874ec4111430cf5894189b51097f501064a8d06b62ec` |
| `concurrents/c26-tacticalrmm-com-pricing.pdf` | https://tacticalrmm.com/pricing/ | 19/12/2026 11:38 UTC, Google Chrome sans interface | `b381f10932b57d6cdfcafa6fa779d39909a5f9b97290d8c53c97261ecb518996` |
| `concurrents/c26-tacticalrmm-com-pricing.txt` | texte visible du HTML servi (scripts et styles retirés) | 19/12/2026 | `3595d760f87813d10e94e0ec3557c018297653f89c9734456d65dc758b91942f` |

**Attribution des prix aux offres.** Le texte visible affiche, sur chaque carte, deux paires de prix sans
étiquette (« Self-hosted Hosted » n'est qu'un sélecteur). Le HTML (extrait `c26-…-attributs.txt`) lie chaque prix à son offre par les attributs
`data-self-hosted-monthly-price`, `data-self-hosted-annual-price`, `data-hosted-monthly-price` et
`data-hosted-annual-price` (cartes `plan-0` à `plan-3`) ; les prix auto-hébergés concordent avec la page Sponsor
(`../2026-12-18/concurrents/c03-…`). Pour le palier 4, le texte visible indique « Contact us » pour le nombre
d'agents : les bornes des attributs `data-*-agents` ne sont pas reprises. Aucune mention de taxes ni de lieu
d'hébergement (pays, région, fournisseur) n'apparaît sur les pages Pricing, accueil et Sponsor.

Limites : impressions et relevés, sans horodatage par un tiers.

## Refonte des pages (#267, PR de la grille)

- `revue/resultat-{meshcentral,ninjaone,rustdesk,tactical-rmm,teamviewer}.json` : les cinq relectures par agents du
  19/12/2026, copiées depuis le dossier partagé de l'équipe produit. Leurs corrections sont reportées dans
  `../2026-12-18/PREUVES-LIGNE-A-LIGNE.md` (« corrigée le 19/12/2026 … n° X ») et `REVUE-HUMAINE.md` renvoie à
  chaque ligne relue par son numéro.
- `captures/` : rendu de la refonte, pris sur l'aperçu Sève de la tâche (Chrome sans interface, largeur émulée par
  le protocole de débogage, haut de page seulement) : `fr-tactical-1280.png`, `en-tactical-1280.png`,
  `fr-index-1280.png` (1280 px) ; `fr-tactical-390.png`, `en-ninjaone-390.png` (390 px, aucun défilement
  horizontal : largeur de contenu mesurée à 390 px).
