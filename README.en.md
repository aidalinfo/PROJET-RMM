<p align="right"><a href="README.md" hreflang="fr" lang="fr">Français</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/palmi-logo-sombre.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/readme/palmi-logo-clair.svg">
    <img src="docs/readme/palmi-logo-clair.svg" alt="PALMI" width="220">
  </picture>
</p>

<h3 align="center">Your infrastructure, in hand.</h3>

<p align="center">
  Remote control, scripts, deployments and Windows event logs in one open-source console,<br>
  to manage every client’s machines from a single place.
</p>

<p align="center">
  <a href="LICENSE"><img alt="AGPL-3.0 license" src="https://img.shields.io/badge/license-AGPL--3.0-2B0E34?style=flat-square"></a>
  <a href="docs/exploitation/release.md"><img alt="Version" src="https://img.shields.io/github/package-json/v/pulsemyit/Palmi?filename=apps%2Fconsole%2Fpackage.json&label=version&color=3B4FE0&style=flat-square"></a>
  <a href="docs/exploitation/installation.md#4-récupérer-le-code-et-les-images"><img alt="Images on the pulsemyit-public public registry" src="https://img.shields.io/badge/images-rg.fr--par.scw.cloud%2Fpulsemyit--public-ECEBFF?style=flat-square&labelColor=2B0E34"></a>
  <img alt="Windows, Linux, macOS and Android agents" src="https://img.shields.io/badge/agents-Windows%20%C2%B7%20Linux%20%C2%B7%20macOS%20%C2%B7%20Android-2B0E34?style=flat-square">
</p>

<p align="center">
  <a href="https://palmi-project.org/en/"><strong>palmi-project.org</strong></a> ·
  <a href="https://palmi-project.org/en/features/">Features</a> ·
  <a href="https://palmi-project.org/en/security/">Security</a> ·
  <a href="https://palmi-project.org/en/hosting/">Hosting</a> ·
  <a href="https://palmi-project.org/en/docs/installation/">Installation</a>
</p>

<p align="center">
  <img src="docs/readme/console-appareils-1280-clair.webp" alt="Device list of an organization, with each device’s group, system and status" width="860">
</p>

## What PALMI does

- **Remote control**: remote desktop with NAT traversal, no inbound port at the client site.
- **Windows package and patch deployment**, ready to install or to schedule.
- **Remote PowerShell execution** and remote terminal, with session recording.
- **Windows event logs** read from the console.
- **Multiple organizations**: each client is isolated in its own organization.
- **Agents** for Windows, Linux, macOS and Android; server and agent in Rust, Nuxt console.
- **Self-hosted, with no third-party account**, under the AGPL-3.0 open-source license, agent included.

The full specification is the [requirements document](docs/CDC.md) ([PDF](docs/CDC.pdf), in French): it
is the reference.

## What PALMI does not do

- No monitoring.
- No alerting.
- No ticketing.
- No backup of the managed machines.
- No antivirus.

## Overview

Screenshots of the console on a demo fleet (fictitious data, French interface).

<table>
  <tr>
    <td><img src="docs/readme/console-bureau-1280-clair.webp" alt="Remote control of a Windows machine’s desktop from the console"></td>
    <td><img src="docs/readme/console-terminal-1280-sombre.webp" alt="Remote terminal on a Linux server, recorded session, dark theme"></td>
  </tr>
  <tr>
    <td align="center"><sub>Remote desktop of a Windows machine</sub></td>
    <td align="center"><sub>Remote terminal, recorded session</sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/readme/console-correctifs-1280-clair.webp" alt="Pending Windows updates on a machine, ready to install or to schedule"></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub>Pending Windows updates, ready to install or to schedule</sub></td>
  </tr>
</table>

## Quick start

On a fresh amd64 Linux server (Debian or Ubuntu), with Docker Engine 27 or later, `git`, `openssl`,
`curl` and two DNS names (`console.<domain>` and `agents.<domain>`), the
[`deploy/install.sh`](deploy/install.sh) script installs the instance from the public images:

```bash
curl -fsSLO https://raw.githubusercontent.com/pulsemyit/Palmi/main/deploy/install.sh
less install.sh                                   # read it before running it as root
sudo sh install.sh --domain example.com --admin-email alice@example.com
```

The console is open to any address as long as `RMM_CONSOLE_ALLOWED_CIDRS` is empty. See the
[installation guide](https://palmi-project.org/en/docs/installation/) on the website, or the
[reference guide in the repository](docs/exploitation/installation.md#démarrage-rapide-une-commande)
(in French) for the script options.

To install by hand, from the public release images (anonymous download, no `docker login`):

```bash
git clone --branch v<version> https://github.com/pulsemyit/Palmi.git && cd Palmi/deploy/compose
cp .env.example .env && ./generate-secrets.sh   # then set RMM_DOMAIN and RMM_*_IMAGE=rg.fr-par.scw.cloud/pulsemyit-public/rmm-*:v<version> in .env
docker compose pull rmm-server console caddy && docker compose up -d --no-build
```

Then create the first administrator and your organizations, and enroll the agents:
[`docs/exploitation/installation.md`](docs/exploitation/installation.md) (in French) describes the
installation step by step (DNS, `.env`, bootstrap, IP list, backup, upgrade). Without access to the
registry, or on an arm64 host, the images are built on the spot or loaded from the CI artifacts
(`docker load`). Both ways are described in
[`docs/exploitation/release.md`](docs/exploitation/release.md#5-auto-hébergement--deux-voies-pour-obtenir-les-images-dune-release)
(in French).

The product is under active development (`0.x` versions).

## Architecture

```mermaid
flowchart LR
  ops(["Operators<br>browser"])
  agents(["Agents<br>Windows · Linux · macOS · Android"])

  subgraph hote ["Self-hosted server · docker compose"]
    caddy["rmm-caddy<br>Caddy + layer4<br>only published ports: 80, 443"]
    console["console<br>Nuxt 4 · Better Auth"]
    server["rmm-server<br>Rust<br>agent listener · operator listener"]
    db[("PostgreSQL")]
  end

  ops -- "console.&lt;domain&gt;<br>TLS terminated, IP list" --> caddy
  agents -- "agents.&lt;domain&gt;<br>end-to-end TLS, pinned certificate" --> caddy
  caddy -- "web interface" --> console
  caddy -- "/api/v1" --> server
  caddy -- "TCP passthrough" --> server
  console --> db
  server --> db

  classDef palmi fill:#2B0E34,stroke:#2B0E34,color:#ECEBFF
  classDef accent fill:#ECEBFF,stroke:#3B4FE0,color:#2B0E34
  class caddy,console,server palmi
  class db,ops,agents accent
```

Two host names, two listeners: the proxy does not terminate the agents’ TLS, and the console host has no
route to the agent listener. Details are in
[`installation.md` § 1](docs/exploitation/installation.md#1-architecture) and
[`serveur.md`](docs/exploitation/serveur.md) (in French).

## Key decisions

| | |
|---|---|
| **Language** | **Rust** for the agent and the server services |
| **Console** | Nuxt 4 + Nuxt UI 4 (Better Auth lives in Nitro) |
| **Repository** | Mixed monorepo: pnpm workspace + Cargo workspace |
| **License** | **AGPL-3.0** (`LICENSE`, `NOTICE`) — Self-hosted open-source software; hosting and support services may be offered, depending on the offer and the order |
| **Projects studied** | MeshCentral (Apache-2.0) for fleet management, RustDesk (AGPL-3.0) for remote desktop. **Studied, not used as a code base.** |
| **Agents** | Windows, Linux, macOS and Android (`crates/agent-*`, `android/`) |

## Development

- Node 24 or later and pnpm (version pinned in `package.json`, `packageManager` field);
  Rust at the version pinned by [`rust-toolchain.toml`](rust-toolchain.toml).
- `pnpm install`, then `pnpm typecheck` and `pnpm test` for the TypeScript packages.
- Console: `pnpm --filter @rmm/console dev` (configuration and development accounts:
  [`apps/console/README.md`](apps/console/README.md), in French).
- Public website: `pnpm --filter @rmm/landing dev` ([`apps/landing/README.md`](apps/landing/README.md), in French).
- Rust: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
  `cargo test --workspace --locked`.

What the CI checks: [`docs/exploitation/ci.md`](docs/exploitation/ci.md). Working conventions:
[`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CLAUDE.md`](CLAUDE.md) (in French).

## Layout

```
apps/console/       administration console (Nuxt 4, Nuxt UI 4, Better Auth)
apps/landing/       public website, static
crates/protocol/    types of the agent ⇄ server protocol
crates/agent*/      agent and per-system implementations (Windows, Linux, macOS, Android)
crates/desktop/     remote desktop capture pipeline
crates/server*/     server: agent gateway, relay, scheduler, API, authentication
android/            Android application that embeds the agent (crates/agent-android)
packages/           shared TypeScript packages (API client, types, user documentation, test tools)
deploy/             installation (compose, images, backup)
docs/               requirements, ADRs, operations, study notes
brand/              PALMI brand kit
```

## Documentation

- [Documentation on the website](https://palmi-project.org/en/docs/)
- [`docs/CDC.md`](docs/CDC.md) — full requirements document (in French)
- [`docs/adr/`](docs/adr/) — architecture decisions (in French)
- [`maquette/`](maquette/) — console mockup, the reference for the interface
- [`docs/console/mcp.md`](docs/console/mcp.md) — connect an AI agent (Claude, ChatGPT) to the fleet
  through the MCP server, off by default: the agent reads the fleet and, if the organization allows it,
  proposes actions that a person approves in the console (ADR 0018 and 0022; in French)

## Security

PALMI gives remote access to the machines of a fleet: its agent runs with the highest privileges on the
system. **Report a vulnerability privately, never in a public issue**: see [`SECURITY.md`](SECURITY.md)
(GitHub private reporting, or by email).

The [CSPN preparation file](docs/certification/cspn/README.md) (in French) gathers the static review of
4 December 2026, the draft security target, the guides, the evidence plan and the follow-up issues. The
scope, the fixes and the tests still have to be finalized with a competent laboratory. This preparation
is not an ANSSI certification.

## Contributing

Contributions are welcome: read [`CONTRIBUTING.md`](CONTRIBUTING.md) and the
[code of conduct](CODE_OF_CONDUCT.md) (in French).

## License

Copyright (C) 2026 Aidalinfo / Pulse myIT.

This program is free software: you can redistribute it and/or modify it under the terms of the GNU Affero
General Public License version 3 as published by the Free Software Foundation.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even
the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General
Public License for more details.

You should have received a copy of the GNU Affero General Public License along with this program. If not,
see <https://www.gnu.org/licenses/>.

The full text of the license is in [`LICENSE`](LICENSE). Whoever makes this program available as a network
service must provide its users with the corresponding source code, modifications included. Third-party
resources and the reference implementations studied are listed in [`NOTICE`](NOTICE).

PALMI is distributed under the GNU AGPL version 3; see the LICENSE file, in particular its provisions on warranties and liability, subject to applicable law. Self-hosting does not, by itself, include any support or operating service from Pulse myIT. The organisation that operates the instance must assess its risks and arrange, in particular, access control, updates and backups. Any service that may be ordered is subject to separate terms. To report a vulnerability, see SECURITY.md.

> **Français**
>
> PALMI est distribué sous la licence GNU AGPL version 3 ; consultez le fichier LICENSE, notamment ses dispositions relatives aux garanties et à la responsabilité, sous réserve du droit applicable. L'auto-hébergement ne comprend pas, à lui seul, de prestation de support ou d'exploitation par Pulse myIT. L'organisation qui exploite l'instance doit évaluer ses risques et organiser notamment les accès, les mises à jour et les sauvegardes. Une prestation éventuellement commandée fait l'objet de conditions distinctes. Pour signaler une vulnérabilité, consultez SECURITY.md.
