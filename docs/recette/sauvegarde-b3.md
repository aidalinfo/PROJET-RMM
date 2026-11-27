# Recette B3 — restauration complète et montée de version (lot 11)

Exigences : CDC §7.4 **B3** (« restauration testée, pas seulement documentée ») et lot 11 (« une
sauvegarde non restaurée n'est pas une sauvegarde ») ; CDC §7.3 **E6** (montée de version sans
interruption des agents). Procédure : [`docs/exploitation/sauvegarde.md`](../exploitation/sauvegarde.md)
(§ 10, répétition sur un poste en mode local).

- **Date** : 2026-11-27 (matin)
- **Serveur** : pile `deploy/compose` en mode local sur le Mac, scripts `deploy/backup/`
- **Parc** : la VM Windows 11 Pro ARM64 build 26300 (QEMU HVF sur Mac M5), agent aarch64 non signé
- **Commits** : non consignés par l'orchestrateur pour ces essais, hormis le correctif `cdbf297`
  ci-dessous

## Résultats

| Vérification | Résultat |
|---|---|
| **B3** : restauration complète (`deploy/backup/restaurer.sh`) d'une sauvegarde sur une **pile vierge** | **OK** après correctif — restauration en **15 s** |
| Retour du parc après restauration | **OK** — la VM s'est **reconnectée** seule |
| `.env` restauré | **OK** — **identique** à celui de la pile sauvegardée |
| **E6** (CDC §7.3) : montée de version de la pile | **OK** — l'agent s'est reconnecté seul |

## Défaut trouvé et corrigé

| Défaut | Cause | Correctif |
|---|---|---|
| `restaurer.sh` échouait sur une **pile vierge** | le nom du projet compose était lu par `docker compose config`, qui exige un `.env` — or une pile vierge n'en a pas encore (il fait partie de ce qui est restauré) | `cdbf297` — `fix(deploy): lire le nom du projet compose sans .env lors d'une restauration` (`deploy/backup/lib.sh`) |

Ce défaut n'était pas visible en CI : le job `backup-scripts` joue les scripts avec un faux `docker`
(`docs/exploitation/sauvegarde.md` § 9, « Non vérifié par la CI »). Seule la restauration réelle l'a
révélé, ce qui est la raison d'être de B3.

## Non vérifié

- Restauration sur un **serveur** vierge distinct (essai fait sur le poste, en mode local), avec DNS et
  certificat publics.
- Parc de plus d'une machine ; agents Linux et macOS.
- À rejouer à chaque jalon (B3).
