# Audits de sécurité Mythos : coût et reste à faire

Ce fichier répond à deux questions : combien ont coûté les campagnes d'audit de sécurité menées avec le
modèle Mythos (temps et tokens), et ce qu'il reste à auditer. Le détail zone par zone, qui fait foi, est dans
le [registre de couverture](registre-couverture.md).

## Coût par campagne

Les mesures ci-dessous sont produites par `node tools/securite/cout-audits.mjs --write`, à lancer sur le poste
qui a lancé les sessions (les historiques de Claude Code n'existent que là), à la fin de chaque campagne.

Lecture des colonnes :

- **Temps actif** : somme des écarts de moins de 10 minutes entre deux réponses du modèle, sous-agents
  parallèles confondus. C'est le temps où l'audit avançait, sans les attentes. **Durée écoulée** (détail) :
  de la première à la dernière réponse, attentes comprises.
- **Sorties** : tokens écrits par le modèle. **Entrées neuves et cache écrit** : tokens lus pour la première
  fois. **Cache lu** : contexte relu depuis le cache à chaque requête, facturé bien moins cher ; c'est la
  plus grosse masse mais pas le coût principal.
- Seules les réponses d'un modèle Mythos sont comptées. Les sessions qui orchestrent les campagnes sur un
  autre modèle (pilote, Opus) ne le sont pas.
- La campagne `291126` (premier audit) n'a pas d'historique Mythos sur le poste : elle n'est pas mesurée.
  `041226` a été interrompue par le quota, puis reprise le 07/12 sous le même label.

<!-- debut:mesures (généré par tools/securite/cout-audits.mjs, ne pas éditer à la main) -->

Mesuré le 2026-12-21 sur les historiques de session Claude Code du poste de pilotage.

| Campagne | Jours | Sessions | Requêtes (dont sous-agents) | Temps actif | Sorties | Entrées neuves et cache écrit | Cache lu |
|---|---|---|---|---|---|---|---|
| `041226` | 2026-12-04 → 2026-12-07 | 6 | 818 (513) | 1 h 32 | 0,89 M | 7,38 M | 127,54 M |
| `071226` | 2026-12-07 | 8 | 311 (0) | 0 h 47 | 0,24 M | 1,93 M | 55,70 M |
| `081226` | 2026-12-08 | 1 | 241 (202) | 0 h 20 | 0,29 M | 2,33 M | 41,37 M |
| `101226` | 2026-12-10 | 2 | 269 (230) | 0 h 42 | 0,31 M | 2,33 M | 52,06 M |
| `111226` | 2026-12-11 | 1 | 560 (476) | 0 h 47 | 0,79 M | 6,14 M | 107,67 M |
| **Total** | | 18 | 2 199 (1 421) | 4 h 08 | 2,52 M | 20,12 M | 384,34 M |

Hors cache lu, les audits ont consommé **22,64 M de tokens** ; avec le cache lu, 406,98 M.

### Détail par session

| Session | Campagne | Début | Durée écoulée | Temps actif | Requêtes (dont sous-agents) | Sorties | Entrées neuves et cache écrit | Cache lu |
|---|---|---|---|---|---|---|---|---|
| `e7d81b0c` | `041226` | 2026-12-04 09:12 | 0 h 22 | 0 h 22 | 160 (138) | 0,19 M | 1,16 M | 25,32 M |
| `0c754476` | `041226` | 2026-12-04 09:48 | 5 h 42 | 0 h 28 | 451 (375) | 0,53 M | 4,95 M | 65,84 M |
| `49c6c512` | `041226` | 2026-12-07 08:26 | 1 h 58 | 0 h 08 | 51 (0) | 0,04 M | 0,44 M | 7,91 M |
| `956aa0f3` | `041226` | 2026-12-07 09:54 | 0 h 30 | 0 h 04 | 34 (0) | 0,02 M | 0,13 M | 4,08 M |
| `ffefbed4` | `071226` | 2026-12-07 10:23 | 0 h 03 | 0 h 03 | 18 (0) | 0,02 M | 0,11 M | 1,84 M |
| `481fb3d4` | `071226` | 2026-12-07 10:23 | 0 h 04 | 0 h 04 | 26 (0) | 0,02 M | 0,11 M | 2,78 M |
| `c584043e` | `071226` | 2026-12-07 10:24 | 0 h 03 | 0 h 03 | 14 (0) | 0,02 M | 0,10 M | 1,37 M |
| `763fd73e` | `041226` | 2026-12-07 10:24 | 0 h 10 | 0 h 10 | 69 (0) | 0,06 M | 0,27 M | 13,36 M |
| `2e4776cc` | `041226` | 2026-12-07 11:41 | 1 h 08 | 0 h 18 | 53 (0) | 0,05 M | 0,43 M | 11,03 M |
| `af3f078e` | `071226` | 2026-12-07 14:23 | 0 h 09 | 0 h 09 | 62 (0) | 0,05 M | 0,32 M | 12,07 M |
| `1e833d08` | `071226` | 2026-12-07 14:24 | 0 h 07 | 0 h 07 | 38 (0) | 0,03 M | 0,45 M | 6,70 M |
| `b4953631` | `071226` | 2026-12-07 14:58 | 0 h 06 | 0 h 06 | 49 (0) | 0,03 M | 0,25 M | 9,61 M |
| `225ddacc` | `071226` | 2026-12-07 14:58 | 0 h 09 | 0 h 09 | 57 (0) | 0,04 M | 0,30 M | 12,53 M |
| `908e9384` | `071226` | 2026-12-07 14:58 | 0 h 07 | 0 h 07 | 47 (0) | 0,04 M | 0,28 M | 8,81 M |
| `60004521` | `081226` | 2026-12-08 11:09 | 1 h 23 | 0 h 20 | 241 (202) | 0,29 M | 2,33 M | 41,37 M |
| `1a77eeb4` | `101226` | 2026-12-10 11:47 | 1 h 25 | 0 h 29 | 131 (108) | 0,16 M | 0,94 M | 21,78 M |
| `3065e440` | `101226` | 2026-12-10 15:39 | 0 h 12 | 0 h 12 | 138 (122) | 0,15 M | 1,39 M | 30,28 M |
| `216c174c` | `111226` | 2026-12-11 09:24 | 5 h 12 | 0 h 47 | 560 (476) | 0,79 M | 6,14 M | 107,67 M |

Hors campagne (pilote, CI, autres sujets passés sur Mythos), non comptées ci-dessus : 3 sessions, 97 requêtes, 0,50 M hors cache lu.

<!-- fin:mesures -->

## Reste à faire

Résumé du registre de couverture à `31a52a7` (après `111226`). Environ 70 à 80 % du code a été lu de façon
suivie, 10 % de plus balayé ; rien n'a été exécuté. Par ordre de priorité :

1. **Interface Vue de la console** : composants de formulaire (paquets, scripts, tâches planifiées, fenêtres,
   exécutions) et utilitaires restants, liste dans [`111226-c`](releves/111226-c.md) ; recouper les
   validations côté client avec celles du serveur.
2. **Test d'étanchéité C3** : confronter `c3_etancheite.rs` appel par appel aux fonctions de `repo/` (fait
   par nom seulement).
3. **Dépendances jamais lues** : Better Auth 1.7.28 et ses plugins (comportements dont dépendent #150, les
   invitations, `list-invitations`, la session entre onglets), `sqlx`, `rmcp`, `hyper`, `x11rb`, `zbus`.
4. **Restes du serveur** : `server-core` (`features.rs`, `ids.rs`, `config.rs`, `metrics.rs`, `db.rs` hors
   100-196, migrations 0005, 0008, 0014, 0018, 0019, 0022, 0026) ; `server-api` (`mcp/skills.rs` après 190,
   `dto.rs` hors plages, `dto_files.rs`, `dto_instance.rs`) ; `server-relay` (`ai_viewer/input.rs` après
   620) ; console Nitro (`lib/billing.ts`, `lib/audit.ts`, `lib/cli/secrets.ts`, delta de
   `lib/cli/bootstrap-config.ts`).
5. **Restes des agents** : `agent/activity.rs` après 152 ; Windows `desktop/keymap.rs`, `desktop/h264.rs`,
   `tray/layout.rs` ; mise à jour de l'agent sous macOS ; `strings.xml` d'Android ; modules de tests.
6. **Livraison** : `caddy/test-proxy.sh`, `caddy/build/go.mod`, `deploy/backup/tests/`,
   `build/agent-windows/tests/ci.sh`, `extract-oci.mjs`, `tools/recette/*.mjs`, `tools/landing-captures/*.mjs`,
   `tools/release/version.mjs`.
7. **Code modifié depuis `31a52a7`** : `git diff 31a52a7..HEAD --stat -- crates apps packages deploy build`
   donne les zones lues qui ont changé et sont à relire.
8. **Faits à établir sur machine réelle** (hors lecture statique) : ce qui demande un Mac, une VM Windows, un
   téléphone ou la configuration de production, listé dans les relevés.

À la fin d'une campagne : mettre à jour le registre à partir des relevés, réécrire ce résumé, puis relancer
le script de mesure.
