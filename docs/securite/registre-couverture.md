# Registre de couverture des audits de sécurité

Ce registre dit, zone par zone, ce que les campagnes d'audit statique ont réellement lu. Il sert à choisir
les domaines de la campagne suivante et à ne jamais présenter un audit comme exhaustif.

## Règles de tenue

- Une campagne se nomme par sa date (`JJMMAA`), qui est aussi le label de ses issues.
- Chaque session d'audit rend, avec ses issues, la liste des fichiers ou dossiers **lus en entier**, **lus en
  partie** et **balayés** (recherche par motif, sans lecture suivie). Elle dépose ce relevé dans
  `docs/securite/releves/<campagne>-<passe>.md` (un fichier par session, donc sans conflit entre sessions
  menées en parallèle) ; les tableaux ci-dessous sont mis à jour à partir des relevés, avec le sha audité.
- États :
  - **lu** : fichiers lus en entier par un auditeur ;
  - **partiel** : une partie des fichiers lue (préciser lesquels) ;
  - **balayé** : recherche par motif seulement ;
  - **non lu** : rien ;
  - **touché** : la zone a donné des issues dans une campagne antérieure à ce registre, sans relevé de ce
    qui a été lu. Ce n'est pas une preuve de couverture.
- Une zone redevient à relire quand son code change : la colonne « sha » fait foi, `git diff <sha>..HEAD -- <zone>`
  donne ce qui a bougé depuis.
- Rien n'est exécuté pendant ces campagnes : « lu » ne veut pas dire « testé ».

## Campagnes

| Campagne | Sha | Périmètre | Relevé de lecture |
|---|---|---|---|
| `291126` | non relevé | premier audit | aucun, zones déduites des issues |
| `041226` | non relevé | audit complet, 8 domaines, interrompu (quota) | aucun, zones déduites des issues |
| `071226` | non relevé | delta et reprises | aucun, zones déduites des issues |
| `081226` | `50b04d6` | passerelle, relais, API | aucun, zones déduites des issues |
| `101226` | `8b1bf84` | delta `50b04d6..8b1bf84`, cloisonnement, console Nitro, mise à jour des agents | oui, ci-dessous |

## État par zone

Lignes : code hors tests, compté à `8b1bf84`. Total : environ 171 000.

### Serveur

| Zone | Lignes | Avant `101226` | `101226` (`8b1bf84`) | Reste à lire |
|---|---|---|---|---|
| `crates/server-core/src/repo/` | (dans 19 500) | touché (#2, #19, #30, #58, #92) | partiel : `commands.rs`, `scheduled_tasks.rs`, `deployments.rs` lus ; le reste balayé (requêtes SQL sans filtre d'organisation) | `agent_updates`, `packages`, `download_*`, `terminal_recordings`, `ai_actions` |
| `crates/server-core/` hors `repo/` | (dans 19 500) | touché | partiel : `db.rs`, `authz.rs` (extraits) | tout le reste |
| `crates/server-api/src/routes/` | (dans 15 900) | touché (#7, #29, #31, #57, #59, #93, #114) | partiel : `executions.rs`, `eventlogs.rs` lus ; extracteurs d'autorisation de chaque route balayés | lecture suivie des autres routes |
| `crates/server-api/src/` hors routes | (dans 15 900) | touché (#49) | partiel : `auth.rs`, `ai_desktop.rs`, `dto.rs` (delta) | `mcp/` (outils, bureau, skills), `denials.rs`, `state.rs` |
| `crates/server-tasks/` | 1 900 | touché (#18) | partiel : `scheduled.rs` lu ; `scheduler`, `campaigns`, `download`, `throttle` balayés | lecture suivie des quatre fichiers balayés |
| `crates/server-gateway/` | 4 500 | touché (#3, #4, #5, #17, #94, #115, #116) | non lu | tout |
| `crates/server-relay/` | 9 500 | touché (#28, #51, #54, #55, #99, #112, #113) | non lu | tout |
| `crates/server-auth/` | 1 600 | inconnu | non lu | tout |
| `crates/server/` | 2 600 | touché (#114) | non lu | tout |
| Tests d'étanchéité (`c3_etancheite.rs`, `c3_http.rs`) | hors compte | touché (#19) | partiel : `c3_etancheite.rs` confronté aux fonctions de `repo/` (#152) | `c3_http.rs` |

### Console

| Zone | Lignes | Avant `101226` | `101226` (`8b1bf84`) | Reste à lire |
|---|---|---|---|---|
| `apps/console/server/` | 6 000 | touché (#6, #8, #21, #23 à #27, #32, #56, #85, #90, #95, #100, #105) | lu, sauf les fichiers ci-contre | `lib/billing.ts`, `lib/audit.ts`, `lib/cli/secrets.ts`, `lib/cli/bootstrap-config.ts` (delta seulement) |
| `apps/console/shared/` | 130 | inconnu | partiel : `access.ts` | le reste |
| `apps/console/app/` (interface Vue) | 23 700 | touché (#53) | non lu (seule la redirection après connexion de `pages/login/index.vue`) | tout : `v-html`, stockage local, rendu de textes venus des agents, pages de consentement |
| `packages/` | 8 500 | inconnu | non lu | tout |
| Dépendances de la console (Better Auth 1.7.28 et ses plugins) | hors dépôt | non lu | non lu (`node_modules` absent ; une copie 1.7.7 a servi de repère) | comportements dont dépendent #150 et la note sur les invitations |

### Agents et protocole

| Zone | Lignes | Avant `101226` | `101226` (`8b1bf84`) | Reste à lire |
|---|---|---|---|---|
| `crates/agent/` | 14 900 | touché (#11, #13, #14) | partiel : `update/` (sauf `guard.rs`), `tls.rs`, `handshake.rs`, `agent.rs`, `dispatch.rs`, `exec/unix.rs`, `tray.rs` | `files/`, `pty.rs`, `relay.rs`, `update/guard.rs` |
| `crates/protocol/` | 5 400 | touché (#116) | partiel : `codec.rs`, `lib.rs`, `eventlog.rs`, delta de `desktop.rs` | `files/path.rs`, `command.rs`, `desktop.rs` hors delta |
| `crates/agent-windows/` | 19 900 | touché (#16, #104) | partiel : `eventlog/`, `system_dll.rs`, `acl.rs`, `package/mod.rs`, `service/mod.rs`, `protocol.rs`, `desktop/native/{encoder,service}.rs` | `conpty`, `windows_update`, `tray/native.rs`, `keystore.rs`, `package/download.rs`, `exec/native.rs`, `desktop/native/{capture,inject,clipboard,helper}.rs` |
| `crates/agent-windows-host/` | 1 600 | inconnu | partiel : `platform.rs` | le reste |
| `crates/desktop/` | 2 900 | inconnu | partiel : `framing.rs` | le reste |
| `crates/agent-linux/` | 9 600 | touché (#15, #60) | partiel : cache des paquets | `desktop/` (pipewire, kwin, mutter, x11, wayland), `tray/helper.rs`, `session.rs` |
| `crates/agent-macos/` | 11 100 | touché (#52) | partiel : `logfile.rs` | `desktop/ffi/`, `menubar`, `install.rs`, `package/installer.rs` |
| `crates/agent-android/` | 5 100 | touché (#86, #87) | non lu | tout |

### Déploiement, construction, CI

| Zone | Lignes | Avant `101226` | `101226` (`8b1bf84`) | Reste à lire |
|---|---|---|---|---|
| `deploy/compose/postgres/` | (dans 2 900) | touché (#22) | lu (#149) | rien |
| `deploy/compose/` hors postgres | (dans 2 900) | touché (#9, #20, #33, #36, #37, #102) | partiel : `docker-compose.yml` (service `db-roles`), `caddy/Caddyfile` (exemptions) | le reste |
| `deploy/backup/` | (dans 2 900) | touché (#34, #35) | partiel : `restaurer.sh` (étape base) | le reste |
| `build/` | 2 100 | touché (#10, #39, #40) | partiel : `agent-windows/Dockerfile`, `imports-autorisees.txt` | le reste |
| `.seve/`, `tools/` | 1 900 | touché (#12, #38, #41, #50) | non lu | tout |

## Estimation d'ensemble

À `8b1bf84`, après `101226` : environ 15 à 20 % du code lu de façon suivie avec relevé, environ 15 % de plus
balayé. Le reste est soit « touché » par une campagne antérieure sans relevé, soit jamais regardé. Les deux
zones sans aucune passe connue sont l'interface Vue (`apps/console/app/`) et `packages/`. Ces chiffres sont
une estimation tirée des comptes rendus des auditeurs, pas une mesure.

## Passes prévues

| Passe | Domaine | État | Relevé |
|---|---|---|---|
| `101226-b` | passerelle, relais, `server-auth`, `server`, MCP de `server-api`, reste de `server-tasks` et de `repo/` | à lancer | `releves/101226-b.md` |
| `101226-c` | agents non lus : Android, macOS, Linux, reste de Windows, `agent/files`, `pty`, `relay`, reste de `protocol` et `desktop` | à lancer | `releves/101226-c.md` |
| à nommer | interface Vue (`apps/console/app/`), `packages/`, reste de `deploy/`, `build/`, `.seve/`, `tools/` | non planifiée | |
