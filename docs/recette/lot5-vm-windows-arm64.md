# Recette du lot 5 — déploiement de paquets et correctifs, VM Windows 11 ARM64

- **Date** : 2026-11-27 (matin)
- **Poste** : VM Windows 11 Pro ARM64 build 26300, sous QEMU (HVF) sur Mac M5 (même VM qu'au
  [lot 0](lot0-vm-windows-arm64.md))
- **Serveur** : pile `deploy/compose` en mode local
- **Agent** : `rmm-agent.exe` aarch64, non signé
- **Commits de l'agent et du serveur** : non consignés par l'orchestrateur pour cette série d'essais
  (le lot 5 agent est entré par `f88ec16`, le serveur par `2bd0671` et `4ee2419`, avant cette recette)
- **Clients** : [`tools/recette/`](../../tools/recette/README.md) (`deploy.sh`, `api.sh`)

> Réserve : c'est une VM **ARM**. Elle valide `aarch64-pc-windows-msvc`, pas la cible n°1
> `x86_64-pc-windows-msvc`. Ces essais sont à rejouer sur une machine x86_64 réelle.

## Résultats

| Essai | Critère (CDC §6.2, lot 5) | Résultat |
|---|---|---|
| Correctif Windows **KB4052623** listé puis installé par un déploiement de type `windows_updates` créé par l'API | 4 (correctifs listés, installation déclenchée) | **OK** — installé en **40 s**, `HRESULT` 0 |
| Paquet **winget** Notepad++ déployé sur la VM | 1 (gestionnaire de paquets) | **OK** — **35 s** |
| Paquet **MSI** 7-Zip **26.00** publié dans le dépôt du serveur puis déployé sur la VM | 1 (`.msi`) | **OK** — **10 s** du dépôt à l'agent ; empreinte (sha) du fichier reçu **identique** à celle du dépôt ; répertoire de travail de l'agent **nettoyé** après l'installation |

## Non vérifié sur la VM

- Critère 1 sur un **groupe** de plusieurs machines (une seule VM disponible) et affichage dans les
  écrans de la console (essais menés par l'API).
- Critères 2 (relance sans réinstaller), 3 (fenêtre de maintenance), 5 (100 machines, débit et
  plafond) et 6 (retrait d'un paquet) : non joués sur la VM ; seuls les tests automatisés de la CI les
  couvrent.
- Paquet `.exe` silencieux.
- Cible x86_64.
