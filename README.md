<p align="right"><a href="README.en.md" hreflang="en" lang="en">English</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/palmi-logo-sombre.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/readme/palmi-logo-clair.svg">
    <img src="docs/readme/palmi-logo-clair.svg" alt="PALMI" width="220">
  </picture>
</p>

<h3 align="center">Vos infrastructures, en main.</h3>

<p align="center">
  Prise en main à distance, scripts, déploiements et journaux Windows dans une console libre,<br>
  pour administrer les postes de tous vos clients depuis un seul endroit.
</p>

<p align="center">
  <a href="LICENSE"><img alt="Licence AGPL-3.0" src="https://img.shields.io/badge/licence-AGPL--3.0-2B0E34?style=flat-square"></a>
  <a href="docs/exploitation/release.md"><img alt="Version" src="https://img.shields.io/github/package-json/v/pulsemyit/Palmi?filename=apps%2Fconsole%2Fpackage.json&label=version&color=3B4FE0&style=flat-square"></a>
  <a href="docs/exploitation/installation.md#4-récupérer-le-code-et-les-images"><img alt="Images sur le registre public pulsemyit-public" src="https://img.shields.io/badge/images-rg.fr--par.scw.cloud%2Fpulsemyit--public-ECEBFF?style=flat-square&labelColor=2B0E34"></a>
  <img alt="Agents Windows, Linux, macOS, Android" src="https://img.shields.io/badge/agents-Windows%20%C2%B7%20Linux%20%C2%B7%20macOS%20%C2%B7%20Android-2B0E34?style=flat-square">
</p>

<p align="center">
  <a href="https://palmi-project.org"><strong>palmi-project.org</strong></a> ·
  <a href="https://palmi-project.org/fonctionnalites/">Fonctionnalités</a> ·
  <a href="https://palmi-project.org/securite/">Sécurité</a> ·
  <a href="https://palmi-project.org/hebergement/">Hébergement</a> ·
  <a href="docs/exploitation/installation.md">Installation</a>
</p>

<p align="center">
  <img src="docs/readme/console-appareils-1280-clair.webp" alt="Liste des appareils d'une organisation, avec leur groupe, leur système et leur état" width="860">
</p>

## Ce que fait PALMI

- **Prise en main à distance** : bureau distant avec traversée NAT, aucun port entrant chez le client.
- **Déploiement de paquets et de correctifs** Windows, prêts à installer ou à programmer.
- **Exécution PowerShell distante** et terminal distant, avec enregistrement des sessions.
- **Journaux d'événements Windows** consultés depuis la console.
- **Multi-organisations** : chaque client est cloisonné dans son organisation.
- **Agents** Windows, Linux, macOS et Android ; serveur et agent en Rust, console Nuxt.
- **Auto-hébergé, sans compte tiers**, sous licence libre AGPL-3.0, agent compris.

La spécification complète est le [cahier des charges](docs/CDC.md) ([PDF](docs/CDC.pdf)) : elle fait foi.

## Ce que PALMI ne fait pas

- Pas de supervision.
- Pas d'alertes.
- Pas de tickets.
- Pas de sauvegarde des postes administrés.
- Pas d'antivirus.

## Aperçu

Captures de la console sur un parc de démonstration (données fictives).

<table>
  <tr>
    <td><img src="docs/readme/console-bureau-1280-clair.webp" alt="Prise en main à distance du bureau d'un poste Windows depuis la console"></td>
    <td><img src="docs/readme/console-terminal-1280-sombre.webp" alt="Terminal distant sur un serveur Linux, session enregistrée, en thème sombre"></td>
  </tr>
  <tr>
    <td align="center"><sub>Bureau distant d'un poste Windows</sub></td>
    <td align="center"><sub>Terminal distant, session enregistrée</sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/readme/console-correctifs-1280-clair.webp" alt="Correctifs Windows en attente sur un poste, prêts à installer ou à programmer"></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub>Correctifs Windows en attente, prêts à installer ou à programmer</sub></td>
  </tr>
</table>

## Installation rapide

Sur un serveur Linux amd64 neuf (Debian ou Ubuntu), avec Docker Engine 27 ou plus récent, `git`,
`openssl`, `curl` et deux noms DNS (`console.<domaine>` et `agents.<domaine>`), le script
[`deploy/install.sh`](deploy/install.sh) installe l'instance à partir des images publiques :

```bash
curl -fsSLO https://raw.githubusercontent.com/pulsemyit/Palmi/main/deploy/install.sh
less install.sh                                   # le lire avant de le lancer en root
sudo sh install.sh --domain exemple.fr --admin-email alice@exemple.fr
```

La console reste ouverte à toute adresse tant que `RMM_CONSOLE_ALLOWED_CIDRS` est vide. Les options du
script sont décrites dans le
[guide d'installation](docs/exploitation/installation.md#démarrage-rapide-une-commande).

Pour installer à la main, à partir des images publiques de la release (téléchargement anonyme, sans
`docker login`) :

```bash
git clone --branch v<version> https://github.com/pulsemyit/Palmi.git && cd Palmi/deploy/compose
cp .env.example .env && ./generate-secrets.sh   # puis RMM_DOMAIN et RMM_*_IMAGE=rg.fr-par.scw.cloud/pulsemyit-public/rmm-*:v<version> dans .env
docker compose pull rmm-server console caddy && docker compose up -d --no-build
```

Créez ensuite le premier administrateur et vos organisations, puis enrôlez les agents :
[`docs/exploitation/installation.md`](docs/exploitation/installation.md) décrit l'installation pas à pas
(DNS, `.env`, amorçage, liste d'IP, sauvegarde, montée de version). Sans accès au registre, ou sur un
hôte arm64, les images se construisent sur place ou se chargent depuis les artefacts de la CI
(`docker load`). Les deux voies sont décrites dans
[`docs/exploitation/release.md`](docs/exploitation/release.md#5-auto-hébergement--deux-voies-pour-obtenir-les-images-dune-release).

Le produit est en développement actif (versions `0.x`).

## Architecture

```mermaid
flowchart LR
  ops(["Opérateurs<br>navigateur"])
  agents(["Agents<br>Windows · Linux · macOS · Android"])

  subgraph hote ["Serveur auto-hébergé · docker compose"]
    caddy["rmm-caddy<br>Caddy + layer4<br>seuls ports publiés : 80, 443"]
    console["console<br>Nuxt 4 · Better Auth"]
    server["rmm-server<br>Rust<br>écouteur agents · écouteur opérateur"]
    db[("PostgreSQL")]
  end

  ops -- "console.&lt;domaine&gt;<br>TLS terminé, liste d'IP" --> caddy
  agents -- "agents.&lt;domaine&gt;<br>TLS de bout en bout, certificat épinglé" --> caddy
  caddy -- "interface" --> console
  caddy -- "/api/v1" --> server
  caddy -- "passage TCP" --> server
  console --> db
  server --> db

  classDef palmi fill:#2B0E34,stroke:#2B0E34,color:#ECEBFF
  classDef accent fill:#ECEBFF,stroke:#3B4FE0,color:#2B0E34
  class caddy,console,server palmi
  class db,ops,agents accent
```

Deux noms d'hôte, deux écouteurs : le proxy ne termine pas le TLS des agents, et l'hôte de la console
n'a aucune route vers l'écouteur agents. Le détail est dans
[`installation.md` § 1](docs/exploitation/installation.md#1-architecture) et
[`serveur.md`](docs/exploitation/serveur.md).

## Décisions structurantes

| | |
|---|---|
| **Langage** | **Rust** pour l'agent et les services serveur |
| **Console** | Nuxt 4 + Nuxt UI 4 (Better Auth vit dans Nitro) |
| **Dépôt** | Monorepo mixte : espace de travail pnpm + espace de travail Cargo |
| **Licence** | **AGPL-3.0** (`LICENSE`, `NOTICE`) — Logiciel libre auto-hébergé ; hébergement et prestations de support éventuels selon l'offre et la commande |
| **Références étudiées** | MeshCentral (Apache-2.0) pour l'administration de parc, RustDesk (AGPL-3.0) pour le bureau distant. **Études, pas des bases dont on dérive.** |
| **Agents** | Windows, Linux, macOS et Android (`crates/agent-*`, `android/`) |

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
- [`docs/console/mcp.md`](docs/console/mcp.md) — brancher un agent IA (Claude, ChatGPT) sur le parc par
  le serveur MCP, désactivé par défaut : l'agent lit le parc et, si l'organisation l'autorise, propose
  des actions qu'un humain valide dans la console (ADR 0018 et 0022)

## Sécurité

PALMI donne un accès à distance aux machines d'un parc : son agent tourne avec les droits les plus
élevés du système. **Une vulnérabilité se signale en privé, jamais dans une issue publique** : voir
[`SECURITY.md`](SECURITY.md) (signalement privé de GitHub, ou par courriel).

Le [dossier préparatoire CSPN](docs/certification/cspn/README.md) rassemble la revue statique du
4 décembre 2026, le projet de cible de sécurité, les guides, le plan de preuves et les issues de suivi.
Le périmètre, les corrections et les essais restent à finaliser avec un laboratoire compétent.
Cette préparation ne constitue pas une certification ANSSI.

## Contribuer

Les contributions sont les bienvenues : lisez [`CONTRIBUTING.md`](CONTRIBUTING.md) et le
[code de conduite](CODE_OF_CONDUCT.md).

## Licence

Copyright (C) 2026 Aidalinfo / Pulse myIT.

Ce programme est un logiciel libre : vous pouvez le redistribuer et le modifier selon les termes de la
[GNU Affero General Public License version 3](LICENSE). Quiconque le met à disposition comme service
en réseau doit en fournir le code source correspondant, modifications comprises, à ses utilisateurs.
Les ressources tierces et les implémentations de référence étudiées sont listées dans
[`NOTICE`](NOTICE).

PALMI est distribué sous la licence GNU AGPL version 3 ; consultez le fichier LICENSE, notamment ses dispositions relatives aux garanties et à la responsabilité, sous réserve du droit applicable. L'auto-hébergement ne comprend pas, à lui seul, de prestation de support ou d'exploitation par Pulse myIT. L'organisation qui exploite l'instance doit évaluer ses risques et organiser notamment les accès, les mises à jour et les sauvegardes. Une prestation éventuellement commandée fait l'objet de conditions distinctes. Pour signaler une vulnérabilité, consultez SECURITY.md.

> **English**
>
> PALMI is distributed under the GNU AGPL version 3; see the LICENSE file, in particular its provisions on warranties and liability, subject to applicable law. Self-hosting does not, by itself, include any support or operating service from Pulse myIT. The organisation that operates the instance must assess its risks and arrange, in particular, access control, updates and backups. Any service that may be ordered is subject to separate terms. To report a vulnerability, see SECURITY.md.
