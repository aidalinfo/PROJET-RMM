# Registre de couverture des audits de sécurité

Ce registre dit, zone par zone, ce que les campagnes d'audit statique ont réellement lu. Il sert à choisir
les domaines de la campagne suivante et à ne jamais présenter un audit comme exhaustif. Le temps et les tokens
de chaque campagne, et le résumé de ce qu'il reste à faire, sont dans [`audits-mythos.md`](audits-mythos.md).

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
| `081226` | `50b04d6` | protocole (bornes à la réception), `server`, `server-tasks`, `server-auth`, reliquats des quatre agents, icône de `crates/desktop`, client de la console par recherche de puits | pas de relevé déposé ; états repris du rapport de la campagne (hors dépôt) |
| `101226` | `8b1bf84` | delta `50b04d6..8b1bf84`, cloisonnement, console Nitro, mise à jour des agents | pas de fichier de relevé ; états reportés dans la colonne « Avant `111226` » |
| `111226` | `31a52a7` | zones non lues ou partielles : serveur (passerelle, relais, MCP, routes, dépôts SQL), agents, console (interface Vue, `packages/`) et livraison (`deploy/`, `build/`, `.seve/`, `tools/`) | [`111226-a`](releves/111226-a.md), [`111226-b`](releves/111226-b.md), [`111226-c`](releves/111226-c.md) |

## État par zone

Lignes : code hors tests, compté à `8b1bf84`. Total : environ 171 000. La colonne « État » donne le sha de la
dernière lecture ; une zone lue à un sha antérieur à `31a52a7` n'a pas changé depuis, sauf mention.

### Serveur

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | Reste à lire |
|---|---|---|---|---|
| `crates/server-core/src/repo/` | (dans 19 500) | `101226` : `commands.rs`, `scheduled_tasks.rs`, `deployments.rs` lus, le reste balayé | lu : les 20 autres fichiers (liste dans `111226-a`) | rien ; à relire si le code change |
| `crates/server-core/` hors `repo/` | (dans 19 500) | `101226` : `db.rs`, `authz.rs` (extraits) | partiel : `scope`, `store`, `authz`, `audit`, `ip`, `password`, `page`, `hub` lus ; `cron.rs` hors tests ; migrations 0011, 0017, 0020, 0021, 0027 | `features.rs`, `ids.rs`, `config.rs`, `metrics.rs`, `db.rs` hors 100-196, migrations 0005, 0008, 0014, 0018, 0019, 0022, 0026 |
| `crates/server-api/src/routes/` | (dans 15 900) | `101226` : `executions.rs`, `eventlogs.rs` lus | lu : les 24 autres routes | rien |
| `crates/server-api/src/` hors routes | (dans 15 900) | `101226` : `auth.rs`, `ai_desktop.rs`, `dto.rs` (delta) | partiel : `mcp/mod`, `mcp/tools`, `mcp/desktop`, `lib`, `auth`, `error`, `ai_desktop`, `denials`, `state`, `viewer_lease` et six fichiers `dto_*` lus | `mcp/skills.rs` après 190, `dto.rs` hors plages, `dto_files.rs`, `dto_instance.rs` |
| `crates/server-tasks/` | 1 900 | `081226` (`50b04d6`) : lu en entier ; `101226` : `scheduled.rs` relu | `campaigns.rs` relu, `scheduler.rs` par plages | rien (inchangé depuis `50b04d6`) |
| `crates/server-gateway/` | 4 500 | `081226` : par extraits | lu : les 11 fichiers de `src/` | tests seulement |
| `crates/server-relay/` | 9 500 | `081226` : `lib.rs` 880-1790 | lu, sauf ci-contre | `ai_viewer/input.rs` après 620 |
| `crates/server-auth/` | 1 600 | `081226` (`50b04d6`) : lu en entier, sans constat (note : verrou du cache de clés tenu pendant le téléchargement du JWKS, `verifier.rs`, `key()`) | `mcp.rs` 1-200 relu | rien (inchangé depuis `50b04d6`) |
| `crates/server/` | 2 600 | `081226` (`50b04d6`) : lu en entier | delta de `lib.rs` lu, `admin.rs` relu, `operator.rs` 1-188 | rien |
| Tests d'étanchéité (`c3_etancheite.rs`, `c3_http.rs`) | hors compte | `101226` : `c3_etancheite.rs` confronté aux fonctions de `repo/` (#152) | `c3_http.rs` lu ; `c3_etancheite.rs` confronté par nom aux 77 fonctions des fichiers lus | `c3_etancheite.rs` appel par appel |

### Console

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | Reste à lire |
|---|---|---|---|---|
| `apps/console/server/` | 6 000 | `101226` : lu, sauf les fichiers ci-contre | six fichiers relus pour le masquage par rôle | `lib/billing.ts`, `lib/audit.ts`, `lib/cli/secrets.ts`, `lib/cli/bootstrap-config.ts` (delta seulement) |
| `apps/console/shared/` | 130 | `101226` : `access.ts` | lu (`access.ts`, `billing.ts`) | rien |
| `apps/console/app/` (interface Vue) | 23 700 | `081226` : recherche de puits, une vingtaine de fichiers lus | partiel : `pages/**` (58 fichiers), layouts, middleware, 36 utilitaires, 12 composables, 2 plugins et 15 composants lus ; masquage par rôle comparé aux routes | lecture suivie des autres composants (formulaires de paquets, scripts, tâches planifiées, fenêtres, exécutions) et utilitaires, liste dans `111226-c` |
| `packages/` | 8 500 | non lu | partiel : sources de `user-docs`, `api-client`, `shared`, `better-auth-fixture` lues | fichiers générés (`openapi.json`, `schema.ts`), contenus Markdown |
| Dépendances de la console (Better Auth 1.7.28 et ses plugins) | hors dépôt | non lu (`node_modules` absent ; une copie 1.7.7 a servi de repère) | non lu | comportements dont dépendent #150, la note sur les invitations, `list-invitations` et la session entre onglets |

### Agents et protocole

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | Reste à lire |
|---|---|---|---|---|
| `crates/agent/` | 14 900 | `101226` : `update/` (sauf `guard.rs`), `tls.rs`, `handshake.rs`, `agent.rs`, `dispatch.rs`, `exec/unix.rs`, `tray.rs` | lu : `files/`, `pty.rs`, `relay.rs`, `download.rs`, `config.rs`, `keystore.rs`, `fsutil.rs`, `proctree.rs`, `desktop.rs`, `main.rs`, `platform.rs`, `exec/mod.rs`, `desktop_helper.rs`, `tray.rs`, `linux*.rs`, `macos*.rs` ; `update/guard.rs` hors tests | `activity.rs` après 152, tests |
| `crates/protocol/` | 5 400 | `081226` (`50b04d6`) : lu en entier (bornes à la réception) ; `101226` : deltas de `desktop.rs` et `eventlog.rs` | `files/path.rs` relu | rien |
| `crates/agent-windows/` | 19 900 | `081226` : paquets, ACL, tubes, pseudo-terminal, inventaire ; `101226` : `eventlog/`, `system_dll.rs`, `acl.rs`, `package/mod.rs`, `service/mod.rs`, `protocol.rs`, `desktop/native/{encoder,service}.rs` | lu : `exec/`, `keystore.rs`, `sddl.rs`, `wide.rs`, `package/` (sauf `winget.rs` 1-470), `conpty/`, `windows_update/`, `tray/native.rs`, `desktop/native/` (sauf `encoder`, `service`), `desktop/pipe.rs`, `install/native.rs`, `update/native.rs`, `service/native.rs`, `inventory/registry.rs` | `desktop/keymap.rs`, `desktop/h264.rs`, `tray/layout.rs` (lu en `041226`, sans relevé), fins de fichiers (tests) |
| `crates/agent-windows-host/` | 1 600 | `081226` : lu en entier ; `101226` : `platform.rs` | lu (hors `platform.rs`, inchangé) | rien |
| `crates/desktop/` | 2 900 | `081226` : icône (`tray/`), `pipeline.rs` 60-399 ; `101226` : `framing.rs` | lu : `lib`, `geometry`, `pixels`, `jpeg`, `helper`, `tray/mod` ; `pipeline.rs`, `rate.rs`, `tray/view.rs` hors tests | rien |
| `crates/agent-linux/` | 9 600 | `081226` : paquets, inventaire, consentement, icône ; `101226` : cache des paquets | lu : `session.rs`, `fsutil.rs`, `desktop/` (pipewire, mutter, kwin, wayland, x11, helper) ; `install.rs`, `tray/`, `inventory/`, `package/` hors tests | tests ; dépendances `x11rb`, `zbus` |
| `crates/agent-macos/` | 11 100 | `081226` : paquets, launchd, journal, FFI, inventaire ; `101226` : `logfile.rs` | lu : `session.rs`, `desktop/` et `desktop/ffi/` (10 fichiers), `package/mod.rs` ; `install.rs`, `launchd.rs`, `menubar/`, `inventory/`, `package/` hors tests | mise à jour de l'agent sous macOS, tests |
| `crates/agent-android/` et `android/` | 5 100 | `081226` : application Java et pont JNI | lu en entier (14 fichiers Rust, 17 fichiers Java, manifeste, `build.sh`) | `strings.xml` |

### Déploiement, construction, CI

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | Reste à lire |
|---|---|---|---|---|
| `deploy/compose/postgres/` | (dans 2 900) | `101226` : lu (#149) | non relu | rien |
| `deploy/compose/` hors postgres | (dans 2 900) | `081226` : `caddy/build/main.go` ; `101226` : `docker-compose.yml` (service `db-roles`), `caddy/Caddyfile` (exemptions) | lu : `docker-compose.yml`, surcharge locale, `.env.example`, `generate-secrets.sh`, `caddy/Caddyfile`, `caddy/Dockerfile` | `caddy/test-proxy.sh`, `caddy/build/go.mod` |
| `deploy/backup/` | (dans 2 900) | `101226` : `restaurer.sh` (étape base) | lu : les cinq scripts | `tests/` |
| `build/` | 2 100 | `101226` : `agent-windows/Dockerfile`, `imports-autorisees.txt` | lu : `server/`, `console/`, `landing/`, `agent-windows/`, `agent-linux/`, `agent-macos/`, `agent-android/` | `agent-windows/tests/ci.sh`, `extract-oci.mjs` |
| `.seve/`, `tools/` | 1 900 | `081226` : `tools/telecharger.sh`, `analyse-secrets.sh`, `cspn/dossier.mjs`, `exceptions.mjs` | lu : `.seve/config.yml`, les 14 workflows, scripts de `tools/release`, `tools/recette/*.sh`, `audit-dependances.sh`, `seve-cargo.sh` | `tools/recette/*.mjs`, `tools/landing-captures/*.mjs`, `tools/release/version.mjs` (balayés) |

## Estimation d'ensemble

À `31a52a7`, après `111226` : environ 70 à 80 % du code lu de façon suivie avec relevé (les lectures de
`081226` comprises, reprises de son rapport), environ 10 % de plus balayé. Les restes les plus gros sont une
partie des composants et utilitaires de l'interface Vue, les modules de tests, et les dépendances (jamais
lues : Better Auth, `sqlx`, `x11rb`, `zbus`, `rmcp`, `hyper`). Ces chiffres sont une estimation tirée des
comptes rendus des auditeurs, pas une mesure. Rien n'a été exécuté : les faits qui demandent un Mac, une VM
Windows, un téléphone ou la configuration de production restent à établir (listes dans les relevés).

## Passes prévues

| Passe | Domaine | État | Relevé |
|---|---|---|---|
| `111226-a` | passerelle, relais, MCP de `server-api`, routes, reste de `repo/` (ancienne `101226-b`) | faite | [`releves/111226-a.md`](releves/111226-a.md) |
| `111226-b` | Android, macOS, Linux, reste de Windows, `agent/files`, `pty`, `relay`, reste de `desktop` (ancienne `101226-c`) | faite | [`releves/111226-b.md`](releves/111226-b.md) |
| `111226-c` | interface Vue, `packages/`, reste de `deploy/`, `build/`, `.seve/`, `tools/` | faite, interface Vue partielle | [`releves/111226-c.md`](releves/111226-c.md) |
| à nommer | reste de l'interface Vue (composants de formulaire, exécutions), recoupement des validations client avec le serveur, `c3_etancheite.rs` appel par appel, dépendances | non planifiée | |
