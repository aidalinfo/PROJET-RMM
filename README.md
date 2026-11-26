# PROJET-RMM

> **Nom de code provisoire.** Le nom définitif n'est pas arrêté : « OpenDesk » est déjà pris
> (suite bureautique souveraine ZenDiS). Voir §5 du CDC pour les pistes et la procédure de
> recherche d'antériorité. Le dépôt sera renommé.

Plateforme libre d'administration et de prise en main à distance du parc.

## Les quatre fonctions socle

1. Prise en main à distance (bureau distant, traversée NAT, aucun port entrant chez le client)
2. Déploiement de paquets et de correctifs
3. Exécution PowerShell distante
4. Consultation des journaux d'événements Windows

## Décisions structurantes

| | |
|---|---|
| **Langage** | **Tout en Rust** — agent et services serveur |
| **Console** | Nuxt 4 + Nuxt UI 4 (Better Auth vit dans Nitro) |
| **Dépôt** | Monorepo mixte : espace de travail pnpm + espace de travail Cargo |
| **Licence visée** | **AGPL-3.0** — libre en auto-hébergé, on ne vend que l'hébergement |
| **Références étudiées** | MeshCentral (Apache-2.0) pour l'administration de parc, RustDesk (AGPL-3.0) pour le bureau distant. **Études, pas des bases dont on dérive.** |
| **Cible** | ~100 agents, parc très majoritairement Windows |
| **Plateformes** | Windows, Linux, macOS — x86-64 et ARM64 |

## État

Phase de cadrage. Le cahier des charges est en **version 0.1, brouillon pour relecture**.

- [`docs/CDC.md`](docs/CDC.md) — cahier des charges complet
- [`docs/CDC.pdf`](docs/CDC.pdf) — même contenu, 54 pages
- `maquette/` — maquette d'interface (à déposer)

Avant tout engagement, voir la **section 15 du CDC** : 29 points à confirmer, dont 3 bloquants
pour le jalon 0 (`EvtQuery` dans le crate `windows`, forme du jeton Better Auth, maturité de
`xcap` pour la capture vidéo continue).
