# Recettes réelles

Ce dossier consigne les vérifications faites **sur de vraies machines**, en complément des tests
automatisés de la CI (CDC §6.1, §6.2). On n'y écrit que ce qui a été réellement joué, avec la date, les
versions et ce qui reste à vérifier. Les clients utilisés sont dans [`tools/recette/`](../../tools/recette/README.md).

## Environnement

- **Poste** : VM **Windows 11 Pro ARM64**, build 26300, sous **QEMU avec HVF** sur un Mac M5 (4 vCPU,
  6 Go pour le lot 0).
- **Serveur** : pile `deploy/compose` en mode local (`docker-compose.local.yml`) sur le même Mac,
  console sur `console.rmm.localhost` avec le certificat interne de Caddy.
- **Agent** : `rmm-agent.exe` **aarch64**, non signé (lot 8 reporté).

> **Une VM ARM ne valide pas x86_64.** Tout ce qui est marqué « vérifié sur VM » l'est pour
> `aarch64-pc-windows-msvc`. La cible n°1 reste `x86_64-pc-windows-msvc` : chaque recette est à rejouer
> sur une machine x86_64 réelle, qui est **exigée** pour les mesures du lot 4 (latence, charge).

## État par lot

Légende : **vérifié sur VM** (critères joués sur la VM ARM64, éventuellement en partie) ; **vérifié en local** (pile
sur le poste, parc = la VM) ; **testé en CI
seulement** (tests automatisés, aucune recette réelle consignée) ; **non vérifié** (ni l'un ni l'autre,
ou pas encore construit).

| Lot | État | Vérifié sur la VM | Reste à vérifier | Recette |
|---|---|---|---|---|
| 0 — Preuve de concept | **vérifié sur VM** | critères 1 à 8 | x86_64 | [lot0-vm-windows-arm64.md](lot0-vm-windows-arm64.md) |
| 1 — Socle serveur et console | testé en CI seulement | API de la console utilisée par toutes les recettes | écrans de la console avec des données réelles | — |
| 2 — Commandes et terminal | **vérifié sur VM** (en partie) | exécution PowerShell en `SYSTEM` (critère 3 compris : processus enfant tué) ; terminal ConPTY en `SYSTEM` (critère 2) | contexte `LoggedOnUser` ; critère 1 sur 10 machines ; x86_64 | [lot0](lot0-vm-windows-arm64.md#vérifications-complémentaires), [terminal-vm-windows-arm64.md](terminal-vm-windows-arm64.md) |
| 3 — Journaux d'événements | **vérifié sur VM** | 50 derniers événements, filtres, pagination ; erreurs des 24 h en 0,05 s | x86_64 | [lot0-vm-windows-arm64.md](lot0-vm-windows-arm64.md) |
| 4 — Bureau distant | **vérifié sur VM** (en partie) | ouverture, bureau sécurisé, H.264 logiciel, injection sur l'écran de verrouillage, session rejointe ; **défauts D1 et D2** de la recette | latence, charge, multi-écrans, UAC, consentement `prompt`, navigateur réel : **x86_64 réelle exigée** | [lot4-bureau-distant.md](lot4-bureau-distant.md#résultats-sur-vm-arm64-2026-11-27) |
| 5 — Paquets et correctifs | **vérifié sur VM** (en partie) | correctif Windows KB4052623 (critère 4) ; winget Notepad++ et MSI 7-Zip 26.00 (critère 1, une machine) | groupe de machines, critères 2, 3, 5, 6, `.exe` ; x86_64 | [lot5-vm-windows-arm64.md](lot5-vm-windows-arm64.md) |
| 6 — Transfert de fichiers | non vérifié | — | lot non construit | — |
| 7 — Amorçage en ligne de commande | testé en CI seulement | — | `docker compose run console-admin` jamais joué | — |
| 8 — Signature de code | reporté | — | agents non signés (CDC, lot 8 reporté) | — |
| 9 — Agent Linux | testé en CI seulement | — | aucune recette consignée sur une machine Linux | — |
| 10 — Agent macOS | testé en CI seulement | — | jamais exécuté sur un Mac | — |
| 11 — Observabilité et exploitation | **vérifié en local** (en partie) | **B3** : restauration complète en 15 s sur pile vierge, VM reconnectée ; **E6** (CDC §7.3) : montée de version, agent reconnecté | métriques et journaux en exploitation ; restauration sur un serveur distinct | [sauvegarde-b3.md](sauvegarde-b3.md) |
| 12 — Facturation | testé en CI seulement | — | aucune recette consignée | — |

Hors lots :

| Sujet | État | Recette |
|---|---|---|
| **Revue de sécurité S13** (revue finale par un modèle, lecture du code, sans test d'intrusion) : constats et traitement | compte rendu écrit, 2026-11-28 | [revue-securite-s13.md](revue-securite-s13.md) |
| Revue de fin de lot, constat **E6** (ProgramData préexistant de l'agent Windows, correctif `9798be2`) | **vérifié sur VM** | [securite-e6.md](securite-e6.md) |
| Auto-mise à jour de l'agent avec retour arrière (CDC §4.3 mécanisme 7, S6) | testé en CI seulement (dont un bout en bout serveur + agent Linux) ; recette VM à jouer | [procédure](../exploitation/binaires-agent.md#recette-sur-la-vm-windows) |

## Défauts trouvés en recette

| Défaut | Recette | État |
|---|---|---|
| `rmm-agent.exe` dépendait de `VCRUNTIME140.dll` | lot 0 | corrigé (`681b2f8`) |
| `uninstall` lancé depuis le binaire installé laisse ce binaire | lot 0 | ouvert |
| La console écrivait son audit dans son journal si elle démarrait avant les migrations Rust | lot 0 | corrigé (`e12beef`) |
| `restaurer.sh` échouait sur une pile vierge (`docker compose config` exige `.env`) | B3 | corrigé (`cdbf297`) |
| **D1** (recette lot 4) : `ping` du bureau distant sans `pong` | lot 4 | ouvert |
| **D2** (recette lot 4) : `input_seq` par spectateur, « dernier appliqué » par session | lot 4 | ouvert |
