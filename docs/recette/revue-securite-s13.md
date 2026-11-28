# Revue de sécurité avant mise en production (CDC S13)

**Date : 2026-11-28.** Compte rendu écrit exigé par le CDC (S13). Le commanditaire a accepté que la
**revue finale du produit tienne lieu de revue de sécurité écrite**, à la place de la grille interne
Aidalinfo.

> **Nature de la revue.** Revue faite **par un modèle d'IA**, **sur lecture du code** du dépôt (commit
> `3730201` de `main`), en lecture seule : quatre revues parallèles (plan agent et relais ; API, cœur et
> tâches ; console et Better Auth ; déploiement, sauvegarde, documentation et CI), contrôle de la
> couverture C3, puis contre-vérification des constats importants. **Aucun test d'intrusion**, aucune
> attaque contre une instance en service, aucun audit de l'infrastructure de déploiement. Ce document
> ne remplace pas un test d'intrusion par un tiers.
>
> Le texte du rapport repris plus bas (§ 3) vient d'une copie **un peu antérieure à sa version finale** ;
> le verdict de la version finale est le même : **déployable sous conditions, aucun défaut bloquant**.
> Les chemins `fichier:ligne` du rapport renvoient au commit revu, pas à `main` d'aujourd'hui.

## 1. Verdict

**Déployable sous conditions.** Aucun défaut bloquant. Le socle de sécurité est conforme au CDC et
vérifié dans le code : épinglage du certificat, identité par clé, enrôlement atomique, relais à jeton
unique lié à l'organisation et à la machine derrière la liste d'IP et la capacité, retour arrière piloté
par l'ancien binaire, `OrgScope` non forgeable, C3 exhaustif sur les 82 opérations du contrat et sur
toutes les tables, audit en ajout seul dans la transaction, secrets jamais en argument, CI qui exécute
réellement tout cela avec PostgreSQL et clippy `-D warnings`.

Conditions posées par la revue (copie antérieure) :

1. **S12** : ajouter `cargo audit` et `pnpm audit` bloquants à la gate (exigence écrite du CDC, non tenue).
2. **B2** : sortir le dépôt de paquets du volume « matériel cryptographique » et corriger `serveur.md` / `sauvegarde.md` (la procédure marche, mais elle ne fait pas ce que la doc dit).
3. **Lot 7 crit. 4 / E7 / B3** : faire dérouler installation puis restauration complète par un relecteur externe sur un serveur vierge réel (domaine public, ACME, passage SNI) et le consigner — la doc elle-même dit que ce n'est pas fait.
4. **Révocation des droits** : TTL JWT 15 min + rôle figé dans le jeton ⇒ un technicien retiré agit encore jusqu'à ~15 min 30 s. Réduire le TTL ou relire `member.role` côté API ; a minima documenter la fenêtre.
5. **Suppression de machine** : décider (et documenter, confirmer en console) la perte en cascade de l'historique d'exécutions/déploiements, ou passer en suppression logique.

## 2. Traitement des constats (état au 2026-11-28)

Chaque commit cité est sur `main` (vérifié le 2026-11-28 par `git merge-base --is-ancestor`).

| Constat | Exigence | Traitement | État |
|---|---|---|---|
| **I1** — aucun audit de dépendances en CI | S12 | job `audit` bloquant dans la gate (`cargo-audit` sur RustSec, `pnpm audit --prod` niveau high), exceptions datées dans `.cargo/audit.toml` ; [`audit-dependances.md`](../exploitation/audit-dependances.md) | **corrigé** (`5bab623`) |
| **I2** — révocation d'un membre jusqu'à 15 min 30 s | — | jeton de l'API à 5 min (`API_TOKEN_TTL_SECONDS`), marge de vérification ramenée à 10 s | **corrigé** (`b893d04`, marge : `f3db471`) |
| **I3** — suppression d'une machine : historique perdu en cascade | S8, lot 2 crit. 4 | suppression logique, décidée par le commanditaire | **en cours** |
| **I4** — dépôt de paquets dans l'archive du matériel cryptographique | B2 | volume `packages-data` distinct, archive `paquets.tar.age` à part, matériel réduit aux fichiers d'identité, restauration symétrique, migration (`migrer-paquets.sh`) ; [`sauvegarde.md`](../exploitation/sauvegarde.md) | **corrigé** (`25502c0`) |
| **I5** — installation et restauration jamais jouées sur serveur vierge par un tiers | lot 7 crit. 4, E7, B3 | répétition sur une VM locale vierge, décidée par le commanditaire ; le critère E7 (relecteur externe) **reste ouvert** | **ouvert** (E7) |
| **M1** — limitation des requêtes Better Auth laissée au défaut | — | `rateLimit` explicite, actif quel que soit `NODE_ENV` | **corrigé** (`b893d04`) |
| **M2** — JWKS accepté en `http://` | — | `http://` refusé hors bouclage et réseau privé, sauf variable d'acceptation explicite | **corrigé** (`f3db471`) |
| **M3** — écouteur opérateur sans délais | — | délai de lecture des en-têtes (30 s) et délai par requête (60 s, `408`) | **corrigé** (`f3db471`) |
| **M4** — `providers` des filtres de journaux non bornés en longueur | lot 3 | noms de source validés et bornés | **corrigé** (`f3db471`) |
| **M5** — `role === 'admin'` ignore les rôles multiples | — | rôle admin reconnu dans une liste de rôles | **corrigé** (`b893d04`) |
| **M6 / C4** — transfert de machine inatteignable | C4 | sous-commande `rmm-server transfer-machine`, auditée dans les deux organisations | **corrigé** (`f3db471`) |
| **M7** — résidu S6 : binaire qui ne démarre pas sous le SCM Windows non remis en arrière | S6 | à combler, décision du commanditaire | **en cours** |
| **M8** — catalogue des versions d'agent lisible par tout `viewer` | — | lecture seule, sans secret | **ouvert** (mineur) |
| **E2** — migrations `.down` jamais appliquées | E2 | à trancher (retirer les `.down.sql` ou les tester) | **ouvert** (mineur) |
| C3 côté console (membres, invitations, abonnement) hors du méta-test | C3 | `apps/console/tests/integration/c3-console.spec.ts` | **corrigé** (`b893d04`) |
| `expect()` hors tests | qualité | `expect_used` interdit par les lints du workspace, dispense des tests portée par chaque crate | **corrigé** (`f3db471`, `dae3b3a`) |
| Échecs silencieux (`unwrap_or_default`, `.ok()` sur un `Result`) | qualité | échecs journalisés ou remontés | **corrigé** (`f3db471`) |
| Invitation en attente lisible par son identifiant de 32 caractères | — | **voulu** : lien à capacité (l'identifiant aléatoire est le secret), masqué dans le journal d'accès de Caddy | sans objet |
| `NOTICE` : notes d'étude annoncées dans `docs/reference/` | §4.2 | phrase corrigée | **corrigé** (`25502c0`) |

Points ouverts à suivre avant d'annoncer la mise en production : **I3** et **M7** (en cours), **E7**
(recette par un relecteur externe), et les mineurs **E2**, **M8**.

## 3. Rapport de la revue (copie antérieure à la version finale)

### 1. Défauts pour un déploiement réel

### IMPORTANT — I1. S12 non tenu : aucun audit de dépendances en CI
- `.seve/workflows/checks.yml` (aucun job), `.seve/workflows/images.yml:48-52,92-96,131-135` : seul Trivy, avec `exit-code: '0'` (non bloquant) et hors gate du land. `grep -ri 'cargo audit\|pnpm audit' .seve tools deploy docs` ne touche que le CDC. Vérifié.
- Scénario : CVE sur `rustls`, `tungstenite`, `sqlx`, `better-auth`, `pg`, `stripe` → le land reste vert, l'instance cliente tourne avec la faille ; le CDC promet « à chaque CI complète ».
- Correctif : job `audit` dans `checks.yml` (`cargo audit --deny warnings`, `pnpm audit --prod --audit-level=high`), exceptions datées dans `audit.toml` ; ou Trivy bloquant CRITICAL/HIGH dans la gate.

### IMPORTANT — I2. Latence de révocation d'un membre : jusqu'à 15 min 30 s
- `apps/console/server/lib/auth.ts:375-392` : `expirationTime: '15m'`, `org_id` et `org_role` lus en base **à l'émission** et figés dans le JWT. `crates/server-auth/src/verifier.rs:26-33` : leeway 30 s ; `claims.rs:95-125` : iss/aud/exp/nbf seuls ; `crates/server-api/src/auth.rs:197-203` : `OrgRole::from_better_auth(&org.org_role)` sans relecture de `member`. `apps/console/app/utils/token-cache.ts:26-37` : jeton réutilisé jusqu'à 30 s avant `exp`. Vérifié.
- Scénario : technicien retiré ou rétrogradé à 10h00 ; il lance commandes, terminal, prise en main jusqu'à 10h15. Idem après `ban-user` ou `revokeSessionsOnPasswordReset` (la session meurt, pas le JWT émis).
- Correctif : TTL ≤ 5 min et leeway ≤ 10 s (le cache client absorbe le coût) ; ou relecture indexée de `member.role` dans `authenticate` ; ou `iat` minimal par (utilisateur, org) posé par la console lors d'un retrait. Documenter la fenêtre dans l'ADR 0002 en attendant.

### IMPORTANT — I3. Suppression d'une machine : perte en cascade de l'historique
- `crates/server-core/src/repo/machines.rs:373-385` : `DELETE FROM rmm.machines` simple. `migrations/0003_commandes.up.sql:39` (`command_results … ON DELETE CASCADE`), `0005_paquets.up.sql:122` (`deployment_targets`), `0005:187`, `0007_mises_a_jour_agent.up.sql:79`, `0001_parc.up.sql:59,73`. Vérifié.
- Scénario : un admin supprime un poste décommissionné ou réenrôlé sous un nouvel identifiant → sortie, code de retour et contexte de chaque exécution passée disparaissent, ainsi que son état dans chaque déploiement et campagne. Seule l'entrée d'audit `machine.delete` subsiste (lot 2 crit. 4, S8 « retrouver qui a fait quoi »). Le « retrait sans casser l'historique » du lot 5 crit. 6 n'est pas appliqué aux machines.
- Correctif : suppression logique (`deleted_at`) ou `ON DELETE SET NULL` + nom d'hôte dénormalisé ; a minima confirmation explicite en console et mention dans la doc.

### IMPORTANT — I4. Le dépôt de paquets est embarqué dans l'archive « matériel cryptographique », à l'insu de la doc (B2)
- `deploy/compose/docker-compose.yml:44-76` ne fixe pas `RMM_PACKAGES_DIR` → défaut `RMM_DATA_DIR/packages` (`crates/server/src/config.rs:291-293`), donc dans le volume `server-data`. `deploy/backup/sauvegarder.sh:145` archive tout le volume (`ls -A | grep -vx lost+found | xargs tar`) → `materiel-crypto.tar.age` contient `packages/sha256/*` (jusqu'à 4 Gio/fichier, 50 Gio/org) et `packages/tmp/`. `docs/exploitation/sauvegarde.md:19` décrit ce fichier comme les trois fichiers d'identité ; `docs/exploitation/serveur.md:115` affirme que le dépôt « se sauvegarde avec la base », ce qui est faux. Vérifié.
- Scénario : l'exploitant applique B2 (matériel chiffré vers une clé restreinte, copie au coffre) et obtient des archives de dizaines de Go ; `restaurer.sh --materiel-seul` réécrit aussi tout le dépôt, éventuellement périmé.
- Correctif : volume `packages-data` distinct monté sur `RMM_PACKAGES_DIR`, `tar --exclude=./packages --exclude=./tmp` pour le matériel, 4e fichier `paquets.tar.age` (destinataires « base »), `restaurer.sh` symétrique, corriger les deux docs.

### IMPORTANT (écart annoncé honnêtement) — I5. Installation et restauration jamais déroulées sur serveur vierge réel par un tiers
- `docs/exploitation/installation.md:14` : « n'a pas encore été joué par un relecteur externe (E7, lot 7 critère 4) ». `docs/recette/sauvegarde-b3.md:31-35` : restauration faite « sur le poste, en mode local », non sur serveur distinct avec DNS et certificat publics.
- Scénario : aucune preuve pour la topologie réelle (ACME sur `console.<domaine>`, passage SNI sur Internet, volume sur hôte Linux). O3/O9 non démontrés.
- Correctif : recette par une personne étrangère au projet sur VM Linux vierge avec vrai domaine, consignée dans `docs/recette/`.

### Mineurs (sécurité / exploitation)
- **M1** Rate limiting Better Auth laissé au défaut (`apps/console/server/lib/auth.ts`, aucune clé `rateLimit`) : actif seulement si `NODE_ENV=production`. Correctif : `rateLimit: { enabled: true }` explicite.
- **M2** `HttpJwksFetcher` accepte `http://` (`crates/server-auth/src/jwks.rs:50-56`) ; compose l'utilise sur réseau interne (`docker-compose.yml:59`), acceptable ; hors compose, substitution de clés possible. Correctif : refuser le clair hors réseau privé ou variable d'acceptation explicite.
- **M3** Écouteur opérateur sans `TimeoutLayer` ni `header_read_timeout` (`crates/server/src/lib.rs:233-240`), contrairement à l'écouteur agents (`crates/server-gateway/src/gateway.rs:380`) ; atténué par Caddy, :8080 reste joignable depuis le réseau interne.
- **M4** `providers` des filtres de journaux bornés en nombre (50) mais pas en longueur ni en caractères de contrôle (`crates/server-api/src/routes/eventlogs.rs:124-131`), contrairement à `channel` (:86).
- **M5** `allowUserToCreateOrganization` teste `user.role === 'admin'` (`auth.ts:363`) ; le plugin admin accepte `user,admin`, que le Rust tolère (`GlobalRole::from_better_auth`). Correctif : `split(',').includes('admin')`.
- **M6** C4 non exposé : `transfer_machine` existe et audite dans les deux orgs (`crates/server-core/src/repo/machines.rs:393-440`) mais n'a ni route ni commande CLI ; le changement d'organisation ne se fait que par réenrôlement (donc I3). Correctif : l'exposer par la CLI serveur.
- **M7** Sous Windows, un nouveau binaire qui ne démarre pas du tout comme service (DLL manquante) n'est remis en arrière par personne : l'essai en enfant tourne en mode `run`, pas sous SCM (`docs/adr/0007-auto-mise-a-jour.md:84-93`, `crates/agent/src/update/mod.rs:19-21`). Accepté et justifié par l'ADR ; recette VM « à prouver » (ADR :133-137). Correctif possible : actions de récupération SCM vers une sous-commande `recover` de l'ancien binaire.
- **M8** Catalogue des versions d'agent (instance) lisible par tout `viewer` de n'importe quelle org (`routes/agent_updates.rs:46-47`). Lecture seule, sans secret ; pour exhaustivité.

### 2. Écarts au CDC

- **S12** (I1) — non tenu.
- **B2** (I4) — tenu de façon trompeuse.
- **Lot 7 crit. 4, E7, B3** (I5) — non tenus, et dits tels quels dans la doc.
- **E2 « migrations réversibles »** (mineur) : 10 paires `.up/.down` existent et `db.rs:5` les annonce, mais `db.rs:92,209` filtrent `is_down_migration()` : aucun chemin ne les applique ; `installation.md:402` dit « aucune migration descendante n'est fournie ». Le retour arrière réel = restauration de base, sûr mais E2 n'est tenu qu'à moitié. Correctif : retirer les `.down.sql` et reformuler E2, ou les tester up→down→up en CI.
- **C4** (M6) : transfert existant mais inatteignable.
- **O3** (mineur) : la « méthode normale » d'obtention des images et binaires passe par Sève (`installation.md:108-116`, `binaires-agent.md:43`) ; un tiers n'a que la construction locale (8–15 Go). Documenté, donc tenu à sa charge. Correctif : publier archives `docker load` et `manifest.json` en release.
- **NOTICE:12-13** annonce des notes d'étude dans `docs/reference/`, qui ne contient que `README.md` ; les ADR 0006:41 et 0010:39 disent que RustDesk/MeshCentral n'ont pas été lus. Cohérent avec N2, mais NOTICE est inexact.
- **Non-objectifs N1-N10** : rien de glissé. Grep négatif pour ticketing/CMDB/alerting/antivirus ; `prometheus.example.yml:2-3` exclut la supervision ; la console cite N1 pour ne pas reprendre certains filtres de la maquette (`pages/devices/index.vue:9`, `devices/[id]/index.vue:4`) et documente ses écarts dans `docs/console/maquette.md` ; aucune dépendance de moteur de script dans `crates/agent*/Cargo.toml` (N9).
- **Code transposé (N2, §4.2)** : grep négatif (meshcore, MeshAgent, meshctrl, agentAllowedIP, rustdesk, hbb/hbbs/hbbr, rendezvous, scrap, enigo) dans `crates/`, `apps/`, `packages/` ; `NOTICE:21` « emprunts : aucun ».

### 3. Couverture C3

Mécanisme vérifié dans le corps des tests, pas seulement dans leurs noms :
- `crates/server-api/tests/c3_http.rs:43-104, 784-792` : `Probe::hit` exécute réellement chaque appel et marque (méthode, gabarit) ; le méta-test compare l'ensemble couvert aux 82 opérations du contrat OpenAPI (`openapi_operations()`), dans les deux sens (`missing` et `unknown`). Une route ajoutée sans son cas C3 casse le test. Chaque réponse à A est fouillée pour les marqueurs (id, nom) de B. SSE testé à part (:797).
- `crates/server-core/tests/c3_etancheite.rs:47-76, 574-610` : `C3_TABLES` (19) doit égaler exactement les tables du schéma `rmm` portant `organization_id`, et toute table du schéma doit être soit couverte, soit déclarée table d'instance (`agent_releases`, `instance_audit_log`). Les 21 `CREATE TABLE` des migrations sont tous classés.
- CI : `checks.yml:44-63`, job `rust-db` avec service Postgres et `cargo test -- --ignored` ; gate du land = `ci.yml` → `checks.yml`.

**Ressources hors de la portée du test C3 Rust** (par construction, car hors de l'API Rust) — toutes vérifiées cloisonnées par ailleurs, aucune n'est un défaut, mais elles ne sont pas sous le méta-test :
1. Membres et invitations Better Auth, et la route Nitro `apps/console/server/api/console/members.get.ts` (org de la session + revérification SQL de l'appartenance, `console-queries.ts:49`) et `invitations/[id].get.ts` (regex d'id, pending non expirée) ; limitation des requêtes Better Auth à l'org active : `auth.ts:175-192`. Couvert par `tests/integration/auth.spec.ts`, pas par C3.
2. Abonnement Stripe (`referenceId` = org active, `auth.ts:152`, index unique).
3. Jambes WebSocket du relais : le jeton est lié org+machine, usage unique, TTL 60 s (`crates/server-relay/src/token.rs:49-66`, `lib.rs:538-545, 693-702, 873-907`) ; la jambe spectateur est une route API derrière `Need<RemoteControl|OpenTerminal|TransferFiles>` (donc IP + capacité) — et ces routes sont dans C3.
4. Passerelle agents : `lookup_agent` par clé, un agent ne peut pas prétendre à un `machine_id` d'une autre org (`repo/enrollment.rs:434-456`, `server-gateway/src/handshake.rs:116-127, 170-178`).
5. Fichiers du dépôt sur disque : adressés par `sha256/<hex>` et atteints seulement via `/package-versions/{id}/file` (dans C3).

Correctif suggéré (mineur) : un cas C3 côté console (`auth.spec.ts`) qui vise `members`/`invitations`/`subscription` de B par id direct, pour que la garantie soit également mécanique sur le plan Nitro.

### 4. Qualité

- **Rust** : hors `#[cfg(test)]`, sur les 14 crates : 0 `unwrap()`, 0 `expect()`, 0 `let _ =`, 0 `.ok();` sur Result, 0 `if let Err(_)`, 0 `panic!`. Les `_ = x.tick()/recv()` sont des branches `select!` (pas des Result). `#[allow]` : un `result_large_err` (`gateway.rs:436`), un `match_like_matches_macro` justifié (`authz.rs:74-77`), deux `too_many_arguments`. `unwrap_used = "warn"` devient bloquant par clippy `-D warnings` (`checks.yml:22,34,37`).
  - Mineur : `serde_json::to_vec(self).unwrap_or_default()` (`crates/protocol/src/desktop.rs:545, 581`) rendrait un contrôle vide refusé par le relais sans diagnostic (inatteignable aujourd'hui).
  - Mineur : `child.wait().ok()` après SIGKILL (`crates/agent-linux/src/package/installer.rs:254`, `agent-macos/src/package/installer.rs:192`) : issue perdue sur une branche déjà journalisée.
  - Mineur : `time_created.format(&Rfc3339).unwrap_or_default()` vide une cellule CSV (`eventlogs.rs:514`).
- **TypeScript** : 0 `catch {}` vide, `as any`, `@ts-ignore`, `console.log`, `TODO` dans `app/`, `server/`, `shared/`. Dépendances épinglées (`better-auth` 1.7.28, pnpm 11.1.2), lockfile gelé.
- **i18n** : `en.json` et `fr.json` ont exactement les mêmes 1553 clés ; aucune chaîne en dur trouvée au grep (toasts, `label:`, composables, courriels FR/EN). Garde partielle : `tests/unit/hardcoded-text.spec.ts:11` n'analyse que l'AST des `<template>`, pas `<script>` ni `.ts`. Les messages d'erreur de l'API (en français) ne sont jamais affichés bruts : mappage du `code` (`api-errors.ts:10-17`).
- **Bouchons / TODO** : aucun dans le code livré (le seul `todo!()` est dans un `compile_fail` de doc, `scope.rs:16`).

#### Points innocentés (preuves principales)

- S3 épinglage : `crates/agent/src/tls.rs:45-90` (empreinte SHA-256 de la feuille seule, TLS 1.3) ; Caddy passe l'hôte agents en TCP brut par SNI, sans ACME (`Caddyfile:41-50`) ; certificat généré une fois, jamais régénéré en silence (`server-gateway/src/identity.rs:45-49, 90-107`), volume `server-data`.
- S4/anti-rejeu : identité dérivée de la clé (`handshake.rs:116-127`), nonces 32 octets à préfixes de rôle (`protocol/src/handshake.rs:19-26`), DPAPI + DACL sur Windows (`agent-windows/src/keystore.rs:22-23, 202-203`), 0600 Unix.
- S5/C4 : consommation du jeton en une instruction `UPDATE … WHERE … RETURNING` en transaction (`repo/enrollment.rs:305-360`), hash seul en base ; agent connu → jeton jamais lu (`gateway/handshake.rs:170-178`), jeton effacé de la config après enrôlement (`agent.rs:292-294`).
- S1 : aucun `bind`/`TcpListener` en production dans `agent*`.
- S6 : retour arrière par l'ancien binaire, candidat en essai comme enfant, `MAX_BOOTS = 3`, tests d'un binaire qui ne se reconnecte pas (`agent/tests/update.rs:247, 333`, `server/tests/agent_update_e2e.rs:530`) ; téléchargement sur le plan agent ; `SignaturePolicy::Disabled` comme point d'accroche (`update/mod.rs:64-80`).
- S7/C1/C2 : `OrgScope` à champs privés, `compile_fail` documentés (`scope.rs:14-24`), toute fonction de données l'exige.
- S8/C5 : audit dans la même transaction (`WriteTx::commit`), table en ajout seul par déclencheur (`0004_ip_audit.up.sql:34-43`), purge limitée aux lignes expirées (`audit.rs:254-270`), rétention 1..3650 j ; changements de rôle/invitations/retraits de la console écrits dans `rmm.audit_log` cloisonné (`apps/console/server/lib/audit.ts:70-86`, `auth.ts:229-271`) ; sessions relais auditées début et fin avec durée (`server-relay/src/lib.rs:663-666, 797-848`).
- S9 : trois modes câblés (`routes/desktop.rs:44-50`, `agent-windows/src/desktop/consent.rs:130-141`).
- S10 : matrice `authz.rs:78-115`, test exhaustif 16×4 ; `access.ts:43-59, 91-95` cohérent (seul un owner nomme un owner, `auth.ts:196-222`).
- S11 : secrets depuis env/stdin/fichier 0600 (`secrets.ts:39-92, 139-147`, `10-rmm-role.sh:7-13`, `generate-secrets.sh`), aucun secret en dur, jetons hachés en base.
- S14 : `client_ip` lit XFF de droite à gauche seulement si le pair est de confiance (`ip.rs:56-75`), même règle en Nuxt (`ip-filter.ts:56-69`) ; Caddy écrase XFF et applique sa propre liste (`Caddyfile:62-81`) ; `RMM_TRUSTED_PROXIES: 172.30.0.10/32` pour les deux services (`docker-compose.yml:52,124`) ; middleware Nitro global couvrant `/api/auth/*` ; `test-proxy.sh:131-141` éprouve le XFF forgé. Deux écouteurs réels (`server/src/lib.rs:93-101, 267-275`).
- Lot 2 : kill effectif (`exec/unix.rs:191-192, 320-324` ; `KILL_ON_JOB_CLOSE` + `TerminateJobObject`, `agent-windows/src/exec/native.rs:314-320`) ; hors ligne signalé, audité, pas mis en file (`routes/executions.rs:117-159`).
- Lot 3 : pagination côté agent bornée (`agent/src/config.rs:101-110`), `Capability::ReadSecurityLog` distincte et auditée (`eventlogs.rs:155-168`), CSV neutralisé contre les formules (:487-497).
- Lot 5 : retrait = `retired_at`, historique conservé (`repo/packages.rs:473-503`) ; relance limitée à `failed`/`offline` (`repo/deployments.rs:1395-1400`) ; fenêtre évaluée dans son fuseau (`scheduler.rs:307-312`) ; simultanéité et débit plafonnés (`throttle.rs`).
- Lot 6 : `.part` voisin, taille + SHA-256 vérifiées avant mise en place par `rename`/`hard_link` sans écrasement (`agent/src/files/disk.rs:504-528, 636-652`), audit par transfert bloquant (`routes/files.rs:146-156`).
- Lot 7 : création d'org réservée à l'admin d'instance (`auth.ts:363`), pas d'inscription libre (`:166-173`), idempotence testée (`cli.spec.ts:240`), E8 par `console-admin` en accès direct à la base hors Caddy (`docker-compose.yml:98-104`).
- Lot 11 : sondes distinctes (`probes.rs:63-64`), JSON (`logging.rs:30`), 22 métriques documentées = code, migrations sous verrou journalisées (`db.rs:187-235`) ; B3 joué en local et consigné (`docs/recette/sauvegarde-b3.md`), défaut trouvé et corrigé.
- Lot 12 : plugin chargé seulement si Stripe configuré (`auth.ts:128`, O6/N7), webhook signé et dédupliqué (`billing.ts:195-205`), un abonnement par org, non-paiement non bloquant (N6, `facturation.md:13-14`).
- Injection : SQL paramétré partout, `LIKE … ESCAPE` échappé (`repo/machines.rs:160-176`), `ORDER BY` fixes, dépôt `sha256/<hex>` (`store.rs:80-81`), `clean_file_name` (`repo/packages.rs:289-297`), quotas avant lecture du corps (`routes/packages.rs:338-368`).
- Sauvegarde : B1 base+matériel+`.env` chiffrés age, manifeste signé relu, matériel vers destinataires distincts, essai isolé, restauration qui refuse volume/base/env existants et contrôle l'empreinte servie (`sauvegarder.sh:116-178`, `restaurer.sh:148-291`), ~30 scénarios + shellcheck en CI (`checks.yml:97-105`).
- Signature lot 8 : `SIGN_COMMAND=""` par défaut, documentée (`build/agent-*/Dockerfile`, `binaires-agent.md:108-149`).
