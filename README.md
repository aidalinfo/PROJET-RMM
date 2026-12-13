<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/palmi-logo-sombre.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/readme/palmi-logo-clair.svg">
    <img src="docs/readme/palmi-logo-clair.svg" alt="PALMI" width="220">
  </picture>
</p>

<p align="center"><strong>Vos infrastructures, en main.</strong></p>

PALMI réunit prise en main à distance, scripts, déploiements et journaux Windows dans une console libre, pour administrer les postes de tous vos clients depuis un seul endroit.

- Site : <https://palmi-project.org>
- [Fonctionnalités](https://palmi-project.org/fonctionnalites/) ·
  [Sécurité](https://palmi-project.org/securite/) ·
  [Hébergement](https://palmi-project.org/hebergement/)
- Licence : [GNU AGPL-3.0](LICENSE), agent compris

## Aperçu

Captures de la console sur un parc de démonstration (données fictives).

![Liste des appareils d'une organisation, avec leur groupe, leur système et leur état](docs/readme/console-appareils-1280-clair.webp)

![Prise en main à distance du bureau d'un poste Windows depuis la console](docs/readme/console-bureau-1280-clair.webp)

![Terminal distant sur un serveur Linux, session enregistrée, en thème sombre](docs/readme/console-terminal-1280-sombre.webp)

![Correctifs Windows en attente sur un poste, prêts à installer ou à programmer](docs/readme/console-correctifs-1280-clair.webp)

## Les quatre fonctions socle

1. Prise en main à distance (bureau distant, traversée NAT, aucun port entrant chez le client)
2. Déploiement de paquets et de correctifs
3. Exécution PowerShell distante
4. Consultation des journaux d'événements Windows

La spécification complète est le [cahier des charges](docs/CDC.md) ([PDF](docs/CDC.pdf)) : elle fait foi.

## Décisions structurantes

| | |
|---|---|
| **Langage** | **Rust** pour l'agent et les services serveur |
| **Console** | Nuxt 4 + Nuxt UI 4 (Better Auth vit dans Nitro) |
| **Dépôt** | Monorepo mixte : espace de travail pnpm + espace de travail Cargo |
| **Licence** | **AGPL-3.0** (`LICENSE`, `NOTICE`) — libre en auto-hébergé, on ne vend que l'hébergement |
| **Références étudiées** | MeshCentral (Apache-2.0) pour l'administration de parc, RustDesk (AGPL-3.0) pour le bureau distant. **Études, pas des bases dont on dérive.** |
| **Agents** | Windows, Linux, macOS et Android (`crates/agent-*`, `android/`) |

## État

Le produit est en développement actif (versions `0.x`, voir
[`docs/exploitation/release.md`](docs/exploitation/release.md)).

## Installation

L'installation auto-hébergée se fait sur un serveur Linux avec `docker compose` (PostgreSQL, serveur,
console, proxy inverse Caddy), sans compte tiers : suivre
[`docs/exploitation/installation.md`](docs/exploitation/installation.md). Le serveur est décrit dans
[`docs/exploitation/serveur.md`](docs/exploitation/serveur.md), les agents par système dans
[`docs/exploitation/`](docs/exploitation/) (`agent-linux.md`, `agent-macos.md`, `agent-android.md`,
`binaires-agent.md`).

## Développement

- Node 24 ou plus récent et pnpm (version épinglée dans `package.json`, champ `packageManager`) ;
  Rust à la version figée par [`rust-toolchain.toml`](rust-toolchain.toml).
- `pnpm install`, puis `pnpm typecheck` et `pnpm test` pour les paquets TypeScript.
- Console : `pnpm --filter @rmm/console dev` (configuration et comptes de développement :
  [`apps/console/README.md`](apps/console/README.md)).
- Site public : `pnpm --filter @rmm/landing dev` ([`apps/landing/README.md`](apps/landing/README.md)).
- Rust : `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
  `cargo test --workspace --locked`.

Ce que vérifie la CI : [`docs/exploitation/ci.md`](docs/exploitation/ci.md). Conventions de travail :
[`CONTRIBUTING.md`](CONTRIBUTING.md) et [`CLAUDE.md`](CLAUDE.md).

## Structure

```
apps/console/       console d'administration (Nuxt 4, Nuxt UI 4, Better Auth)
apps/landing/       site public, statique
crates/protocol/    types du protocole agent ⇄ serveur
crates/agent*/      agent et implémentations par système (Windows, Linux, macOS, Android)
crates/desktop/     chaîne de capture du bureau distant
crates/server*/     serveur : passerelle des agents, relais, planificateur, API, authentification
android/            application Android qui embarque l'agent (crates/agent-android)
packages/           paquets TypeScript partagés (client d'API, types, documentation utilisateur, outils de test)
deploy/             installation (compose, images, sauvegarde)
docs/               cahier des charges, ADR, exploitation, notes d'étude
brand/              kit de marque PALMI
```

## Documentation

- [`docs/CDC.md`](docs/CDC.md) — cahier des charges complet
- [`docs/adr/`](docs/adr/) — décisions d'architecture
- [`maquette/`](maquette/) — maquette de la console, qui fait foi pour l'interface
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
