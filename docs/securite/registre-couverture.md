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
| `211226` | `fa4068c` | delta `31a52a7..fa4068c` (onboarding d'une structure, formulaires publics, installation en une commande, releases publiques, conservation et fin de contrat, refonte PALMI, contre-revue des correctifs) et restes : composants de formulaire Vue et validations client contre serveur, `c3_etancheite.rs` appel par appel, restes du serveur, des agents et de la livraison | [`211226-a`](releves/211226-a.md), [`211226-b`](releves/211226-b.md), [`211226-c`](releves/211226-c.md) |

## État par zone

Lignes : code hors tests, compté à `8b1bf84`. Total : environ 171 000. La colonne « État » donne le sha de la
dernière lecture ; une zone « non relue » en `211226` n'a pas changé depuis `31a52a7`. En `211226`, « delta lu » veut dire
que seules les lignes changées depuis `31a52a7` ont été lues, avec leur contexte.

### Serveur

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | `211226` (`fa4068c`) | Reste à lire |
|---|---|---|---|---|---|
| `crates/server-core/src/repo/` | (dans 19 500) | `101226` : `commands.rs`, `scheduled_tasks.rs`, `deployments.rs` lus, le reste balayé | lu : les 20 autres fichiers (liste dans `111226-a`) | `retention.rs` relu en entier (#234) ; deltas de `ai_actions`, `terminal_recordings`, `deployments`, `download_links` lus ; chaque requête de `repo/` recontrôlée pour le filtre d'organisation (balayage, plages dans `211226-b`) | rien ; à relire si le code change |
| `crates/server-core/` hors `repo/` | (dans 19 500) | `101226` : `db.rs`, `authz.rs` (extraits) | partiel : `scope`, `store`, `authz`, `audit`, `ip`, `password`, `page`, `hub` lus ; `cron.rs` hors tests ; migrations 0011, 0017, 0020, 0021, 0027 | lu : `ids.rs`, migrations 0008, 0014, 0018, 0019, 0022, 0026, 0029 ; `db.rs` 1-296, `features.rs` 1-150 ; deltas de `audit`, `config`, `ip`, `metrics` | `config.rs` et `metrics.rs` hors delta, `features.rs` 150-214, migration 0005 hors 118-124 |
| `crates/server-api/src/routes/` | (dans 15 900) | `101226` : `executions.rs`, `eventlogs.rs` lus | lu : les 24 autres routes | deltas de `eventlogs.rs` et `executions.rs` lus (#114) ; `scripts.rs` relu ; plages de `agent_updates.rs`, `download_pages.rs`, `terminal.rs` | rien |
| `crates/server-api/src/` hors routes | (dans 15 900) | `101226` : `auth.rs`, `ai_desktop.rs`, `dto.rs` (delta) | partiel : `mcp/mod`, `mcp/tools`, `mcp/desktop`, `lib`, `auth`, `error`, `ai_desktop`, `denials`, `state`, `viewer_lease` et six fichiers `dto_*` lus | `viewer_lease.rs`, `dto_download_pages.rs` relus ; `mcp/skills.rs` 190-223 (fin du fichier) ; `dto_files.rs` et `dto_instance.rs` hors fins de fichier ; deltas de `state.rs`, `auth.rs`, `mcp/tools.rs` | `dto.rs` hors plages, fins de `dto_files.rs` et `dto_instance.rs` |
| `crates/server-tasks/` | 1 900 | `081226` (`50b04d6`) : lu en entier ; `101226` : `scheduled.rs` relu | `campaigns.rs` relu, `scheduler.rs` par plages | `conservation.rs` lu (neuf) ; `throttle.rs` 1-260 (le reste est le module de tests), `download.rs` 1-400 ; deltas de `scheduler.rs` et `lib.rs` (#160, #161) | `scheduler.rs` hors delta non relu |
| `crates/server-gateway/` | 4 500 | `081226` : par extraits | lu : les 11 fichiers de `src/` | deltas de `gateway.rs`, `hub.rs`, `limits.rs`, `session.rs` lus (#158, #112), plus plages de `gateway.rs` et `session.rs` | tests seulement |
| `crates/server-relay/` | 9 500 | `081226` : `lib.rs` 880-1790 | lu, sauf ci-contre | `fanout.rs` lu (neuf) ; deltas de `lib.rs`, `transport.rs`, `limit.rs`, `config.rs` (#112, #113) | `ai_viewer/input.rs` après 620 |
| `crates/server-auth/` | 1 600 | `081226` (`50b04d6`) : lu en entier, sans constat (note : verrou du cache de clés tenu pendant le téléchargement du JWKS, `verifier.rs`, `key()`) | `mcp.rs` 1-200 relu | non relu (inchangé depuis `31a52a7`) | rien (inchangé depuis `50b04d6`) |
| `crates/server/` | 2 600 | `081226` (`50b04d6`) : lu en entier | delta de `lib.rs` lu, `admin.rs` relu, `operator.rs` 1-188 | deltas de `admin.rs`, `main.rs`, `lib.rs`, `config.rs`, `operator.rs` lus (commande `purge-retention`) | rien |
| Tests d'étanchéité (`c3_etancheite.rs`, `c3_http.rs`) | hors compte | `101226` : `c3_etancheite.rs` confronté aux fonctions de `repo/` (#152) | `c3_http.rs` lu ; `c3_etancheite.rs` confronté par nom aux 77 fonctions des fichiers lus | `c3_etancheite.rs` lu en entier, appel par appel, confronté aux requêtes de `repo/` (tableau par fichier dans le rapport, écarts dans #295) ; delta de `c3-console.spec.ts` | `c3_http.rs` non recoupé avec les écarts relevés ; début de `c3-console.spec.ts` hors delta |

### Console

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | `211226` (`fa4068c`) | Reste à lire |
|---|---|---|---|---|---|
| `apps/console/server/` | 6 000 | `101226` : lu, sauf les fichiers ci-contre | six fichiers relus pour le masquage par rôle | lu : `lib/onboarding/` (9 fichiers), routes `api/console/onboarding*` et `api/public/*`, `lib/lead.ts`, `altcha.ts`, `conservation.ts`, `auth.ts`, `mcp-consent-ip.ts`, `config.ts`, `cli/secrets.ts`, `cli/bootstrap-config.ts`, `middleware/00.ip-filter.ts`, `ip-filter-handler.ts`, courriels ; `audit.ts` 1-248 | `lib/billing.ts` (delta d'un commentaire), `lib/cli/main.ts` et `cli/operations.ts` hors plages, `lib/ip-filter.ts`, `mcp-handlers.ts` hors delta, `mcp-oauth.ts`, `mcp-tokens.ts`, `rmm-schema.ts`, `console-handlers.ts`, `console-queries.ts` |
| `apps/console/shared/` | 130 | `101226` : `access.ts` | lu (`access.ts`, `billing.ts`) | lu : `foreign-company.ts`, `company-number.ts`, `brand.ts`, `access.ts` | `access.ts` contre `authz.rs`, ligne à ligne |
| `apps/console/app/` (interface Vue) | 23 700 | `081226` : recherche de puits, une vingtaine de fichiers lus | partiel : `pages/**` (58 fichiers), layouts, middleware, 36 utilitaires, 12 composables, 2 plugins et 15 composants lus ; masquage par rôle comparé aux routes | lu : 54 composants (formulaires de paquets, scripts, tâches planifiées, fenêtres, exécutions compris), 18 utilitaires, 4 composables, layouts, `nuxt.config.ts`, pages d'onboarding, `install-command.ts` ; validations client recoupées avec le serveur (script, exécution, tâche planifiée, fenêtre, déploiement, groupe, jeton d'enrôlement, liste d'IP, page de téléchargement) ; delta de la refonte PALMI lu pour le reste | pages de formulaire hors delta (`deployments/new`, `packages/new`, `scheduled-tasks/new` et `[id]`, `agent-updates/**`, `settings/policies`), sept composants et recoupement des campagnes, de l'accès IA et des fonctionnalités (liste dans `211226-a`), `main.css`, locales |
| `packages/` | 8 500 | non lu | partiel : sources de `user-docs`, `api-client`, `shared`, `better-auth-fixture` lues | non relu | fichiers générés (`openapi.json`, `schema.ts`), contenus Markdown |
| `apps/landing/` (site public) | hors compte | non lu | non lu | partiel : `site.js` 1-125 (formulaires), `build/landing/Dockerfile` ; `serve.mjs` et `index.html` balayés | `serve.mjs`, `vendor/altcha/`, autres pages |
| Dépendances de la console (Better Auth 1.7.28 et ses plugins) | hors dépôt | non lu (`node_modules` absent ; une copie 1.7.7 a servi de repère) | non lu | non lu (hors périmètre) ; en dépendent : `readRawBody` de `h3`, `accept-invitation` et `organization/update` de Better Auth | les mêmes, plus les trois comportements ci-contre |

### Agents et protocole

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | `211226` (`fa4068c`) | Reste à lire |
|---|---|---|---|---|---|
| `crates/agent/` | 14 900 | `101226` : `update/` (sauf `guard.rs`), `tls.rs`, `handshake.rs`, `agent.rs`, `dispatch.rs`, `exec/unix.rs`, `tray.rs` | lu : `files/`, `pty.rs`, `relay.rs`, `download.rs`, `config.rs`, `keystore.rs`, `fsutil.rs`, `proctree.rs`, `desktop.rs`, `main.rs`, `platform.rs`, `exec/mod.rs`, `desktop_helper.rs`, `tray.rs`, `linux*.rs`, `macos*.rs` ; `update/guard.rs` hors tests | deltas de `desktop_helper.rs`, `macos_desktop.rs`, `linux_desktop.rs` lus (#52) ; `activity.rs` 150-214 (tests seulement) ; plages de `update/mod.rs`, `update/switch.rs`, `main.rs` | tests ; `update/guard.rs`, `probation.rs`, `journal.rs`, `fetch.rs` non relus pour macOS |
| `crates/protocol/` | 5 400 | `081226` (`50b04d6`) : lu en entier (bornes à la réception) ; `101226` : deltas de `desktop.rs` et `eventlog.rs` | `files/path.rs` relu | non relu (inchangé depuis `31a52a7`) | rien |
| `crates/agent-windows/` | 19 900 | `081226` : paquets, ACL, tubes, pseudo-terminal, inventaire ; `101226` : `eventlog/`, `system_dll.rs`, `acl.rs`, `package/mod.rs`, `service/mod.rs`, `protocol.rs`, `desktop/native/{encoder,service}.rs` | lu : `exec/`, `keystore.rs`, `sddl.rs`, `wide.rs`, `package/` (sauf `winget.rs` 1-470), `conpty/`, `windows_update/`, `tray/native.rs`, `desktop/native/` (sauf `encoder`, `service`), `desktop/pipe.rs`, `install/native.rs`, `update/native.rs`, `service/native.rs`, `inventory/registry.rs` | lu : `desktop/keymap.rs`, `desktop/h264.rs` ; `tray/layout.rs` 1-388 (hors tests) ; `install/native.rs` 45-70 | fins de fichiers (tests), `position()` et peinture de `tray/native.rs` |
| `crates/agent-windows-host/` | 1 600 | `081226` : lu en entier ; `101226` : `platform.rs` | lu (hors `platform.rs`, inchangé) | non relu (inchangé depuis `31a52a7`) | rien |
| `crates/desktop/` | 2 900 | `081226` : icône (`tray/`), `pipeline.rs` 60-399 ; `101226` : `framing.rs` | lu : `lib`, `geometry`, `pixels`, `jpeg`, `helper`, `tray/mod` ; `pipeline.rs`, `rate.rs`, `tray/view.rs` hors tests | non relu (inchangé depuis `31a52a7`) | rien |
| `crates/agent-linux/` | 9 600 | `081226` : paquets, inventaire, consentement, icône ; `101226` : cache des paquets | lu : `session.rs`, `fsutil.rs`, `desktop/` (pipewire, mutter, kwin, wayland, x11, helper) ; `install.rs`, `tray/`, `inventory/`, `package/` hors tests | non relu (inchangé depuis `31a52a7`) | tests ; dépendances `x11rb`, `zbus` |
| `crates/agent-macos/` | 11 100 | `081226` : paquets, launchd, journal, FFI, inventaire ; `101226` : `logfile.rs` | lu : `session.rs`, `desktop/` et `desktop/ffi/` (10 fichiers), `package/mod.rs` ; `install.rs`, `launchd.rs`, `menubar/`, `inventory/`, `package/` hors tests | `desktop/peer.rs` lu (neuf) ; deltas de `desktop/helper.rs` et `mod.rs` (#52) ; mise à jour : pas de code propre à macOS, `install.rs` et `launchd.rs` balayés | comportement de la mise à jour sur un Mac réel, tests |
| `crates/agent-android/` et `android/` | 5 100 | `081226` : application Java et pont JNI | lu en entier (14 fichiers Rust, 17 fichiers Java, manifeste, `build.sh`) | `res/values/strings.xml` lu, `values-en` comparé par clés | rien |

### Déploiement, construction, CI

| Zone | Lignes | Avant `111226` | `111226` (`31a52a7`) | `211226` (`fa4068c`) | Reste à lire |
|---|---|---|---|---|---|
| `deploy/compose/postgres/` | (dans 2 900) | `101226` : lu (#149) | non relu | `verifier-base-geree.sql` lu ; `roles.sql` par plages et delta ; deltas de `apply-roles.sh` et `test-roles.sh` (#149) | rien |
| `deploy/compose/` hors postgres | (dans 2 900) | `081226` : `caddy/build/main.go` ; `101226` : `docker-compose.yml` (service `db-roles`), `caddy/Caddyfile` (exemptions) | lu : `docker-compose.yml`, surcharge locale, `.env.example`, `generate-secrets.sh`, `caddy/Caddyfile`, `caddy/Dockerfile` | `docker-compose.ipv4.yml` et `caddy/Caddyfile` lus ; deltas de `docker-compose.yml`, `.env.example`, `caddy/Dockerfile`, `caddy/test-proxy.sh` (#9) | `caddy/build/go.mod` ; `generate-secrets.sh` non relu depuis `111226` |
| `deploy/install.sh`, `deploy/tests/`, `deploy/images/` | neuf (#209) | n'existait pas | n'existait pas | lu : `install.sh`, `tests/{ci.sh,faux-docker.sh,run.sh}`, `images/package-oci.mjs` | rien |
| `deploy/backup/` | (dans 2 900) | `101226` : `restaurer.sh` (étape base) | lu : les cinq scripts | delta de `restaurer.sh` et 388-423, `tests/faux-docker.sh` | `tests/ci.sh`, `tests/run.sh` |
| `build/` | 2 100 | `101226` : `agent-windows/Dockerfile`, `imports-autorisees.txt` | lu : `server/`, `console/`, `landing/`, `agent-windows/`, `agent-linux/`, `agent-macos/`, `agent-android/` | lu : `agent-windows/extract-oci.mjs`, `agent-macos/tests/ci.sh` ; deltas de `console/`, `landing/`, `agent-android/pepk*` ; `agent-macos/sign.sh` et `verify.sh` par plages | `agent-windows/tests/ci.sh` |
| `.seve/`, `tools/` | 1 900 | `081226` : `tools/telecharger.sh`, `analyse-secrets.sh`, `cspn/dossier.mjs`, `exceptions.mjs` | lu : `.seve/config.yml`, les 14 workflows, scripts de `tools/release`, `tools/recette/*.sh`, `audit-dependances.sh`, `seve-cargo.sh` | lu : `tools/release/` (six fichiers, dont `public-releases.mjs` et `publish-agents.mjs`), `tools/recette/*.sh`, scripts de capture ; deltas des workflows, `agent-*.yml` par plages (#50) | `tools/recette/*.mjs`, `tools/landing-captures/*.mjs`, `tools/console-captures/capture.mjs`, `tools/comparatifs/`, `tools/securite/`, `tools/release/version.mjs` (balayés), tests de `tools/` |

## Estimation d'ensemble

À `fa4068c`, après `211226` : le code ajouté depuis `31a52a7` (environ 15 700 lignes hors site public, images et
documentation) a été lu en entier pour les fonctions neuves (onboarding, formulaires publics, installation,
import des releases publiques, conservation) et par son delta pour le reste. Avec les restes repris du
registre (composants Vue, C3 appel par appel, restes du serveur et des agents), environ 80 à 85 % du code est
lu de façon suivie avec relevé, environ 10 % de plus balayé. Les restes les plus gros sont les pages de
formulaire Vue hors delta, `apps/landing/` (site statique, seuls ses formulaires ont été lus), les modules de
tests, et les dépendances (jamais lues : Better Auth, `h3`, `sqlx`, `x11rb`, `zbus`, `rmcp`, `hyper`). Ces
chiffres sont une estimation tirée des comptes rendus des auditeurs, pas une mesure. Rien n'a été exécuté :
les faits qui demandent un Mac, une VM Windows, un téléphone, la configuration de production ou une réponse
du mainteneur de Sève restent à établir (listes dans les relevés et issues `a-valider`).

## Passes prévues

| Passe | Domaine | État | Relevé |
|---|---|---|---|
| `111226-a` | passerelle, relais, MCP de `server-api`, routes, reste de `repo/` (ancienne `101226-b`) | faite | [`releves/111226-a.md`](releves/111226-a.md) |
| `111226-b` | Android, macOS, Linux, reste de Windows, `agent/files`, `pty`, `relay`, reste de `desktop` (ancienne `101226-c`) | faite | [`releves/111226-b.md`](releves/111226-b.md) |
| `111226-c` | interface Vue, `packages/`, reste de `deploy/`, `build/`, `.seve/`, `tools/` | faite, interface Vue partielle | [`releves/111226-c.md`](releves/111226-c.md) |
| `211226-a` | console : onboarding, formulaires publics, conservation côté console, restes de Nitro, interface Vue (composants de formulaire, validations client contre serveur, refonte PALMI) | faite, pages de formulaire hors delta partielles | [`releves/211226-a.md`](releves/211226-a.md) |
| `211226-b` | serveur Rust et agents (delta, contre-revue des correctifs, restes), `c3_etancheite.rs` appel par appel | faite | [`releves/211226-b.md`](releves/211226-b.md) |
| `211226-c` | installation en une commande, releases publiques, déploiement, construction, CI | faite | [`releves/211226-c.md`](releves/211226-c.md) |
| à nommer | dépendances (Better Auth 1.7.28, `h3`, `sqlx`, `rmcp`, `hyper`, `x11rb`, `zbus`), pages de formulaire Vue hors delta, `apps/landing/`, `c3_http.rs` recoupé avec les écarts de #295, modules de tests | non planifiée | |
