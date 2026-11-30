# MCP v2 — actions validées par un humain, journalisation, dépannage visuel : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** l'agent IA propose des exécutions et des sessions de dépannage visuel, un humain les valide
dans la console, tout est journalisé.

**Architecture:** table `rmm.ai_action_request` (rmm-server) ; outils MCP de proposition et de suivi ;
routes `/api/v1/ai-actions` appelées par la console avec le jeton de session (jamais le jeton MCP) ;
exécution par le chemin existant des commandes ; spectateur interne du relais qui décode le flux
(H.264 via `openh264`, tuiles JPEG) pour les captures et injecte les entrées.

**Tech Stack:** Rust (axum, sqlx, rmcp 3.12), Nuxt 4 + Nuxt UI 4 + Better Auth 1.7.28
(`@better-auth/oauth-provider`), PostgreSQL.

**Spec:** `docs/superpowers/specs/2026-11-30-mcp-v2-actions-design.md` (lire §4 à §10 en entier ; le
plan ne recopie pas la spec). Contexte v1 : `docs/superpowers/specs/2026-11-30-mcp-design.md`,
`docs/adr/0018-serveur-mcp.md`.

## Global Constraints

- Rien ne s'exécute en local : `seve test` (workflow `tache.yml`), `seve run -- '…'` pour le reste ;
  pas de cargo sur l'hôte des runners (voir `CLAUDE.md`, `tools/seve-cargo.sh`). `Cargo.lock` et
  `pnpm-lock.yaml` se régénèrent sur le serveur et se rapatrient.
- C3 : `rmm.ai_action_request` porte `organization_id`, entre dans le méta-test des tables organisées et
  dans `crates/server-api/tests/c3_http.rs` / `mcp.rs` (C3). Défaut bloquant sinon.
- Pas de `let _ =` sur un `Result`, pas d'`unwrap()` hors tests ; pas de `catch` vide.
- i18n FR/EN pour toute chaîne de la console (`apps/console/i18n/…`).
- Commentaires et docs en français, identifiants en anglais.
- Le jeton MCP ne doit **jamais** suffire à exécuter : toute exécution naît d'un `POST
  /api/v1/ai-actions/{id}/approve` authentifié par le jeton de session (audience `rmm-server`).
- Bornes (spec) : expiration 15 min ; 50 machines ; 10 demandes `pending` par personne et organisation ;
  `reason` ≤ 2 000 caractères ; session visuelle 5–30 min (défaut 15), 1 par machine, 3 par personne ;
  `desktop_type` ≤ 2 000 caractères ; capture ≤ 1 568 px de grand côté ; connexion de moins de 15 min
  pour valider (`auth_time`).
- Migration : prochain numéro libre sur `seve/main` au moment du lot (`0016_…` aujourd'hui) ; la vérifier
  avant de créer le fichier.

## Review Focus

- Deux validations concurrentes de la même demande → une seule exécution (test dédié, tâche A3).
- Session console de plus de 15 min, jeton encore en cache → la validation est refusée par rmm-server
  (`auth_time`), pas seulement par l'écran (tâche A4/A6).
- Membre de plusieurs organisations qui ouvre le lien d'une demande d'une autre organisation active →
  bascule puis affichage, jamais `not_found` muet (tâche A6, test de composant / page).
- Réglage coupé pendant une session visuelle ouverte → la session se ferme à l'appel suivant (tâche B3).
- Capture réduite (1 568 px) → un clic aux coordonnées de la capture tombe au bon pixel de l'écran réel,
  multi-écrans compris (tâche B2, test de traduction).

---

## Lot A — actions d'exécution, validation, portée, journalisation

### Task A1: Schéma, couche d'accès, réglages

**Files:**
- Create: `crates/server-core/migrations/0016_actions_agents_ia.{up,down}.sql`
- Create: `crates/server-core/src/repo/ai_actions.rs`
- Modify: `crates/server-core/src/repo/ai_access.rs`, `crates/server-core/src/repo/mod.rs`,
  `crates/server-core/src/repo/commands.rs` (colonne d'origine, script intégral dans `command.run`)
- Test: `crates/server-core/tests/db_ai_actions.rs` (`#[ignore]` base PostgreSQL, comme `db_parc.rs`)

**Interfaces — Produces:**
- `rmm.org_ai_access` + `actions_enabled bool NOT NULL DEFAULT false`, `desktop_enabled bool NOT NULL
  DEFAULT false` ; contrainte : `desktop_enabled → actions_enabled → enabled`.
- `rmm.ai_action_request` : colonnes du §4.3 + `duration_minutes int NULL` (session visuelle) +
  `session_closed_at timestamptz NULL` ; `kind text CHECK (kind IN ('execution','desktop_session'))` ;
  `status text CHECK (status IN ('pending','approving','approved','refused','expired','cancelled'))`.
- `rmm.command_jobs` + `ai_action_request_id uuid NULL` (origine).
- `pub struct AiAccessSettings { enabled: bool, actions_enabled: bool, desktop_enabled: bool }` ;
  `Database::ai_access_settings(&self, &OrgScope) -> Result<AiAccessSettings>` ;
  `Database::set_ai_access_settings(&self, &OrgScope, AiAccessSettings) -> Result<()>` (audit
  `ai_access.update` ancien/nouveau). `ai_access()` reste (lecture seule = `enabled`).
- `ai_actions.rs` : `NewAiActionRequest`, `AiActionRequest`, `AiActionStatus`, `AiActionKind` ;
  `create_ai_action_request(&OrgScope, NewAiActionRequest) -> Result<AiActionRequest>` (bornes,
  audit `ai_action.proposed` avec le script intégral) ; `get_ai_action_request(&OrgScope, Uuid)` ;
  `list_ai_action_requests(&OrgScope, filter: AiActionFilter) -> Result<Vec<_>>` (filtre `requested_by`,
  statut) ; `reserve_ai_action_request(&OrgScope, Uuid, decided_by: &str) -> Result<AiActionRequest>`
  (`pending`→`approving` conditionnel, 409 sinon) ; `finish_ai_action_request(&OrgScope, Uuid,
  AiActionOutcome)` (`approved` + `execution_id`, ou `refused` + note) ; `cancel_ai_action_request` ;
  `expire_ai_action_requests(now) -> Result<u64>` (audit `ai_action.expired` par ligne).
- `NewCommandJob` + `ai_action_request_id: Option<Uuid>` ; `command.run` porte `script` (texte intégral,
  toutes origines) et `ai_action_request_id`.

- [ ] Tests d'abord (`db_ai_actions.rs`) : création bornée (51 machines → `Invalid`, 11e `pending` →
  `Invalid`) ; réservation concurrente (deux `reserve_…` en parallèle → un seul `Ok`) ; expiration ;
  audit `ai_action.proposed` contient `script` ; `command.run` contient `script` ; contrainte des
  réglages (`desktop_enabled` sans `actions_enabled` → erreur) ; méta-test C3 voit la nouvelle table.
- [ ] Implémenter ; `seve test` vert.
- [ ] Commit `feat(core): demandes d'action des agents IA et réglages d'organisation`.

### Task A2: Exécution partagée et routes `/api/v1/ai-actions`

**Files:**
- Create: `crates/server-api/src/routes/ai_actions.rs`
- Modify: `crates/server-api/src/routes/executions.rs` (extraire), `crates/server-api/src/routes/mod.rs`,
  `crates/server-api/src/routes/ai_access.rs` (trois booléens), `crates/server-auth/src/claims.rs`
  (`auth_time: Option<i64>`), `packages/api-client/openapi.json` (régénéré)
- Test: `crates/server-api/tests/ai_actions.rs`, `c3_http.rs`, `roles.rs`, `openapi.rs`

**Interfaces — Produces:**
- `pub(crate) async fn launch_execution(state: &ApiState, ctx: &Ctx, request: NewCommandJob) ->
  Result<CreatedExecutionDto, ApiError>` : création + envoi `RunCommand` + `command.undeliverable`
  (corps actuel de `create_execution`, qui l'appelle désormais).
- `pub(crate) fn validate_execution(...)` : validations communes à `POST /executions` et à
  `execution_propose` (exclusivité `script`/`script_id`, shell, bornes).
- Routes (`Need<RunCommands>` ; `RemoteControl` en plus pour `kind = desktop_session`) :
  `GET /ai-actions?status=`, `GET /ai-actions/{id}`, `POST /ai-actions/{id}/approve`,
  `POST /ai-actions/{id}/refuse` (`{note?}`), `POST /ai-actions/{id}/stop` (session visuelle, lot B).
  Validation : §4.7 de la spec, dans cet ordre ; `auth_time` absent ou > 15 min → 403
  `reauth_required` ; `decided_by != requested_by` → 403 ; réglages relus ; script de bibliothèque
  supprimé → `script_id: None`.
- `GET/PUT /ai-access` : `{enabled, actions_enabled, desktop_enabled}` (compatibilité : `PUT` avec seul
  `enabled` reste accepté).

- [ ] Tests d'abord : jeton MCP sur `/api/v1/ai-actions/*` → 401 ; autre membre → 403 ; `auth_time`
  vieux → 403 `reauth_required` ; expirée / déjà décidée → 409 ; réglage coupé entre-temps → `refused`
  et aucune exécution ; machine supprimée → `refused` `machines_changed` ; script modifié dans la
  bibliothèque → exécution avec le texte figé ; script supprimé → exécution créée ; exécution porte
  `ai_action_request_id` ; C3 (lire/valider/refuser une demande d'une autre organisation → 404) ;
  `roles.rs` : viewer ne valide pas ; OpenAPI à jour.
- [ ] Implémenter ; régénérer `openapi.json` (procédure du test `openapi`) ; `seve test` vert.
- [ ] Commit `feat(api): validation des demandes d'action des agents IA`.

### Task A3: Outils MCP d'action, portée, journalisation des appels

**Files:**
- Modify: `crates/server-api/src/mcp/tools.rs`, `crates/server-api/src/mcp/mod.rs` (consignes),
  `crates/server-auth/src/mcp.rs` (`scope`), `crates/server-api/skills/rmm/SKILL.md` (section « Agir »)
- Test: `crates/server-api/tests/mcp.rs`

**Interfaces — Produces:**
- `McpClaims.scope: Vec<String>` (lu depuis `scope`, chaîne séparée par des espaces) ;
  constante `SCOPE_ACTIONS = "rmm:actions"`.
- Outils : `execution_propose`, `action_get`, `actions_list`, `action_cancel`, `execution_cancel`
  (spec §4.5) ; codes de refus ajoutés : `ai_actions_disabled`, `insufficient_scope`,
  `too_many_pending`. Annotations : `readOnlyHint: false` ; `destructiveHint: true` pour
  `execution_propose` et `execution_cancel`. `approval_url = <console>/ai-actions/<id>?org=<org_id>`
  (origine : `RMM_MCP_RESOURCE` sans `/mcp`, ou `RMM_JWT_ISSUER`).
- Audit `mcp.tool_call` pour **chaque** appel (dans `call`, après le résultat) : `tool`, cibles par
  identifiant, `status`, `duration_ms`, `via`, `client_id` — jamais les arguments libres.
- Test du catalogue : renommer `le_catalogue_a_les_21_outils…` → compter 26 outils.

- [ ] Tests d'abord : sans portée → `insufficient_scope` sur les outils d'action, lecture OK ; réglage
  coupé → `ai_actions_disabled` ; viewer → `forbidden` ; proposition → demande `pending`, URL correcte,
  aucune exécution créée ; `action_get` d'une demande d'un autre membre → `not_found` ;
  `execution_cancel` sur une exécution non issue d'une demande de la personne → refus ; un appel de
  `machines_list` écrit un `mcp.tool_call` sans arguments ; C3 sur chaque outil d'action.
- [ ] Implémenter ; `seve test` vert.
- [ ] Commit `feat(mcp): outils de proposition d'actions et journal des appels`.

### Task A4: Console — portée, `auth_time`, routes API

**Files:**
- Modify: `apps/console/server/lib/mcp-oauth.ts` (`MCP_OAUTH_SCOPES` + `rmm:actions`),
  `apps/console/server/lib/auth.ts` (`definePayload` + `auth_time` = secondes de
  `session.createdAt`), `apps/console/server/api/console/mcp-consent.get.ts` (portées demandées),
  `apps/console/app/pages/consent.vue`, `docs/adr/0002-jeton-better-auth.md` (revendication ajoutée)
- Test: tests unitaires et d'intégration existants de `mcp-oauth`, `auth`, `consent`

- [ ] Tests d'abord : métadonnées OAuth listent `rmm:actions` ; jeton d'accès MCP porte `scope` demandé ;
  jeton de session porte `auth_time` ; l'écran de consentement affiche la ligne « Proposer des actions… »
  seulement si la portée est demandée (FR/EN).
- [ ] Implémenter ; `seve test` vert. Commit `feat(console): portée rmm:actions et âge de connexion`.

### Task A5: Console — réglages et audit

**Files:**
- Modify: `apps/console/app/components/AiAccessCard.vue` (trois interrupteurs dépendants),
  `apps/console/app/pages/audit.vue` (filtre « Agents IA » = `via: mcp`, détail : script intégral,
  texte tapé), i18n.
- Test: tests de composants.

- [ ] Tests d'abord (interrupteurs grisés selon dépendance, rôle non admin en lecture seule ; filtre et
  détail d'audit) ; implémenter ; `seve test` vert ; commit `feat(console): réglages des actions des agents IA et filtre d'audit`.

### Task A6: Console — pages `/ai-actions`

**Files:**
- Create: `apps/console/app/pages/ai-actions/index.vue`, `apps/console/app/pages/ai-actions/[id].vue`,
  composant d'affichage du script (réutiliser celui de `executions/` s'il existe)
- Modify: navigation (compteur des demandes `pending` de la personne, organisation active), i18n,
  aide utilisateur (ADR 0016), page d'exécution (« Proposée par … validée par … »)
- Test: tests de composants / pages

- [ ] Tests d'abord : script intégral à chasse fixe et numéroté, empreinte, contexte `SYSTEM` en
  évidence ; justification étiquetée « écrite par l'agent » ; « Valider » désactivé si aucune machine en
  ligne, avertissement si certaines ; `reauth_required` → bouton « Se reconnecter pour valider » qui
  revient sur la page ; `?org=` différent de l'organisation active → bascule ; refus avec motif ; pas de
  « tout valider ».
- [ ] Implémenter ; `seve test` vert ; commit `feat(console): validation des actions des agents IA`.

### Task A7: Documentation et ADR ; land du lot A

- Create: `docs/adr/00NN-actions-des-agents-ia.md` (prochain numéro libre) ; Modify:
  `docs/console/mcp.md` (sections Actions, Journalisation), `docs/adr/README.md`.
- [ ] `seve test` vert, titre de tâche vérifié, `seve land`.

---

## Lot B — dépannage visuel (spec §10), tâche Sève séparée après le land du lot A

### Task B1: Décodage et image courante

**Files:**
- Create: `crates/server-relay/src/ai_viewer/{mod.rs,frame.rs}` (ou crate `rmm-desktop-decode` si
  `openh264` alourdit trop `server-relay` — au choix du constructeur, justifié dans l'ADR)
- Modify: `Cargo.toml` (dépendance `openh264` avec la source compilée, `image` ou `png` + décodeur JPEG
  en Rust pur), `Cargo.lock` (régénéré), `NOTICE`
- Test: séquence H.264 de référence engagée dans `crates/server-relay/tests/fixtures/`, tuiles JPEG
  générées par `rmm_desktop::jpeg`.

**Interfaces — Produces:** `pub struct FrameStore` : `push(VideoFrame) -> Result<()>` (H.264 ou tuiles),
`snapshot(max_side: u32) -> Option<Snapshot { png: Vec<u8>, width, height, screen_width,
screen_height, sha256 }>`.

- [ ] Tests : image clé H.264 décodée aux bonnes dimensions ; P-frames appliquées ; tuiles assemblées ;
  réduction à 1 568 px en gardant le ratio ; rien avant la première image clé → `None`.
- [ ] Vérifier que l'image Docker de rmm-server compile (`seve ci dispatch images.yml` sur `main` après
  land, ou job ponctuel) ; commit.

### Task B2: Spectateur interne et traduction des actions

**Files:** `crates/server-relay/src/ai_viewer/{session.rs,input.rs}`, `crates/server-relay/src/lib.rs`
(jambe spectateur sans WebSocket, `relay.attach_internal_viewer(...)`).

**Interfaces — Produces:** `AiDesktopSession` : `open(relay, scope, machine, opener, request_id,
deadline)`, `screenshot()`, `click(x, y, button, double)`, `move_to`, `scroll`, `type_text`,
`key(combo)`, `select_screen`, `close(reason)` ; traduction coordonnées capture → écran ; `type_text`
en suite de `Key` (codes `KeyboardEvent.code`, majuscules par `ShiftLeft`, caractères hors clavier US
refusés avec un message clair) ; capture rendue ~500 ms après chaque action ; audit
`desktop.ai_input` / `desktop.ai_screenshot` / `desktop.ai_session.open|close`. SecureAttention et
Clipboard jamais émis.

- [ ] Tests : traduction (capture 1 568 → écran 3 840, multi-écrans), combinaisons (`ctrl+shift+esc`),
  refus des caractères non tapables, audit de chaque action, fermeture à l'échéance ; consentement refusé
  → session refusée auditée.

### Task B3: Outils MCP, validation, console

- Outils `desktop_session_propose`, `desktop_screenshot` (contenu MCP `image`, `image/png`),
  `desktop_click`, `desktop_move`, `desktop_scroll`, `desktop_type`, `desktop_key`,
  `desktop_select_screen`, `desktop_session_end` ; réglage `desktop_enabled` et `RemoteControl` vérifiés
  à chaque appel ; validation (A2) ouvre la session ; `POST /ai-actions/{id}/stop`.
- Console : page de la demande : visionneuse existante en spectateur + « Arrêter la session de
  l'agent » ; libellés de consentement.
- Tests : C3 sur chaque outil ; outil hors session, après échéance, après arrêt → refus ; réglage coupé
  en cours → fermeture ; skill « Agir à l'écran » (ne jamais taper de mot de passe).
- ADR (complément), `docs/console/mcp.md` ; `seve test` ; land.

## Release

Tâche dédiée `chore(release): 0.3.0` (`node tools/release/version.mjs 0.3.0` depuis `seve/main`),
land, tag `v0.3.0` via l'API GitHub, suivi `main.yml` (Scaleway) puis Flux : livré quand
`console.rmm.pulsemyit.fr` sert `appVersion: "0.3.0"` et que `POST /mcp` répond 401.
