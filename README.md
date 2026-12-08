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
| **Licence** | **AGPL-3.0** (`LICENSE`, `NOTICE`) — libre en auto-hébergé, on ne vend que l'hébergement |
| **Références étudiées** | MeshCentral (Apache-2.0) pour l'administration de parc, RustDesk (AGPL-3.0) pour le bureau distant. **Études, pas des bases dont on dérive.** |
| **Cible** | ~100 agents, parc très majoritairement Windows |
| **Plateformes** | Windows, Linux, macOS — x86-64 et ARM64 |

## État

Le produit est en développement actif (versions `0.x`, voir
[`docs/exploitation/release.md`](docs/exploitation/release.md)). Les conventions de travail sont dans
`CLAUDE.md`.

- [`docs/exploitation/installation.md`](docs/exploitation/installation.md) — installer une instance

- [`docs/CDC.md`](docs/CDC.md) — cahier des charges complet
- [`docs/CDC.pdf`](docs/CDC.pdf) — même contenu
- [`maquette/`](maquette/) — maquette de la console, qui fait foi pour l'interface
- [`docs/brandbook/`](docs/brandbook/README.md) — brandbook RMM (v0.3, brouillon) : marque, règles
  d'interface et écarts de la console
- [`apps/landing/`](apps/landing/) : page publique du produit, statique, scène 3D en three.js
  (`pnpm --filter @rmm/landing dev`)
- [`docs/console/mcp.md`](docs/console/mcp.md) — brancher un agent IA (Claude, ChatGPT) sur le parc, en
  lecture seule, par le serveur MCP (ADR 0018)

## Préparation CSPN

Le [dossier préparatoire CSPN](docs/certification/cspn/README.md) rassemble la revue statique du
4 décembre 2026, le projet de cible de sécurité, les guides, le plan de preuves et les issues de suivi.
Le périmètre, les corrections et les essais restent à finaliser avec un laboratoire compétent.
Cette préparation ne constitue pas une certification ANSSI.

## Contribuer

Les contributions sont les bienvenues : lisez [`CONTRIBUTING.md`](CONTRIBUTING.md) et le
[code de conduite](CODE_OF_CONDUCT.md). Une vulnérabilité se signale en privé, jamais dans une issue
publique : voir [`SECURITY.md`](SECURITY.md).

## Licence

Copyright (C) 2026 Aidalinfo / Pulse myIT.

Ce programme est un logiciel libre : vous pouvez le redistribuer et le modifier selon les termes de la
[GNU Affero General Public License version 3](LICENSE). Quiconque le met à disposition comme service
en réseau doit en fournir le code source correspondant, modifications comprises, à ses utilisateurs.
Les ressources tierces et les implémentations de référence étudiées sont listées dans
[`NOTICE`](NOTICE).
