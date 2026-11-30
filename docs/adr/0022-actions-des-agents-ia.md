# ADR 0022 — Actions des agents IA : proposées par l'agent, validées par un humain dans la console

- **Statut :** acceptée
- **Date :** 30 novembre 2026
- **Tâche Sève :** `t_mx3e0dmc9ztt`
- **Points du CDC :** §7.5 (cloisonnement, C3), S8 (audit), S10 (droits), S11 (aucun secret en argument),
  S14 (listes d'IP), N9 (aucun moteur de script dans l'agent) ; ADR 0002 (jeton de la console), ADR 0018
  (serveur MCP)
- **Conception :** `docs/superpowers/specs/2026-11-30-mcp-v2-actions-design.md` (§1 à §9 ; le dépannage
  visuel du §10 fera l'objet d'un complément)

## Contexte

Le serveur MCP de l'ADR 0018 ne fait que lire. L'agent IA diagnostique (« le spouleur est planté sur
PC-COMPTA-02 ») mais le technicien doit recopier dans la console la commande qu'il propose. Le
commanditaire veut fermer cette boucle sans donner la main à l'agent :

- un agent lit des données écrites par d'autres (journaux, noms de logiciels, sorties de scripts), il
  peut donc être manipulé par une consigne cachée dans ces données ;
- `/mcp` est joignable hors des listes d'IP (dérogation de l'ADR 0018) ;
- un jeton OAuth volé ne doit jamais suffire à exécuter du code `SYSTEM` sur un parc.

L'ADR 0018 s'était engagée : « une portée sera exigée quand le MCP proposera autre chose que la
lecture ».

## Options

1. **Shell direct par l'agent** (outil `execution_run`). Écarté : le jeton MCP suffirait à exécuter, et
   une consigne cachée dans un journal deviendrait une exécution `SYSTEM`.
2. **Validation dans le client IA** (élicitation MCP, bouton dans claude.ai). Écarté : la validation se
   ferait hors de notre périmètre (session, double authentification, liste d'IP, CSRF de la console), par
   un canal que le jeton MCP lui-même ouvre ; et l'écran est celui de l'éditeur du client, pas le nôtre.
3. **Proposition par le MCP, validation dans la console (retenu).** Deux canaux, deux pouvoirs : le jeton
   MCP (audience `/mcp`) ne fait que créer des demandes et lire ; seule l'API de la console (`/api/v1`,
   jeton de session d'audience `rmm-server`, ADR 0002), donc un navigateur soumis à la liste d'IP, à la
   double authentification et au CSRF, peut faire exécuter une demande.

## Décision

### Réglage et portée

- `rmm.org_ai_access` gagne `actions_enabled` (et `desktop_enabled`, réservé au dépannage visuel),
  désactivés par défaut, **emboîtés par contrainte en base** : actions ⇒ lecture, bureau ⇒ actions.
  Couper la lecture coupe les actions. Capacité `ManageAiAccess` ; audit `ai_access.update` avec l'ancien
  et le nouveau triplet (`settings`, `previous_settings`), et les clés `enabled` / `previous` de la v1.
  `PUT /ai-access` garde la forme `{enabled}` : un réglage absent garde sa valeur, ramenée à ce que
  permet son parent.
- Portée OAuth **`rmm:actions`** (console : `MCP_OAUTH_SCOPES`, `scopes_supported`, ligne dédiée de
  l'écran de consentement). rmm-server refuse `execution_propose`, `action_cancel` et `execution_cancel`
  sans elle (`insufficient_scope`, avec `required_scope`) ; les lectures ne l'exigent pas. Un client
  déjà connecté pour la lecture doit redonner son consentement pour agir.
- Le réglage est relu **à chaque appel** d'outil d'action et **à chaque validation**.

### Demande d'action (`rmm.ai_action_request`, migration `0016_actions_agents_ia`)

Organisation (C3), personne pour qui l'agent agit (`requested_by` = `sub`), client OAuth, justification
(2 000 caractères), shell, contexte, délai, **texte du script figé** et son empreinte SHA-256 (copie du
script de la bibliothèque le cas échéant, `script_id` gardé pour la provenance), **machines résolues** à
la proposition (un groupe est déplié), état, échéance (15 min), décision. Bornes : 50 machines, 64 Kio
de script, 10 demandes en attente par personne et par organisation (verrou consultatif de transaction :
la borne tient sous la concurrence). Une exécution porte son origine (`command_jobs.ai_action_request_id`).

Ce qui est validé est exactement ce qui est stocké : la validation ne relit pas la bibliothèque et ne
redéplie pas le groupe.

### Outils MCP

`execution_propose`, `action_get`, `actions_list`, `action_cancel`, `execution_cancel`, déclarés
`readOnlyHint: false` (`destructiveHint: true` pour `execution_propose` et `execution_cancel`). Chaîne :
organisation du jeton, lecture activée, portée (outils qui créent ou retirent), actions activées
(`ai_actions_disabled`), capacité `RunCommands` (un `viewer` reçoit `forbidden`). La proposition
partage avec `POST /executions` la résolution du script (`routes::executions::resolve_script`). Une
demande n'est visible par l'agent que si elle est celle de la personne (sinon `not_found`).
`execution_cancel` n'interrompt qu'une exécution issue d'une demande validée de la personne, par le
gestionnaire de `POST /executions/{id}/cancel` ; annuler ne lance rien, d'où l'absence de validation.
Le lien rendu est `<console>/ai-actions/<id>?org=<organisation>` (origine tirée de `RMM_MCP_RESOURCE`).

### Validation (`/api/v1/ai-actions`)

`GET /ai-actions`, `GET /ai-actions/{id}`, `POST /ai-actions/{id}/approve`, `POST /ai-actions/{id}/refuse`,
capacité `RunCommands`, jeton de session seulement (un jeton MCP est refusé en 401 par son audience).
Validation, dans l'ordre :

1. **connexion de moins de 15 minutes** : nouvelle revendication `auth_time` du jeton de la console
   (secondes, `session.createdAt` de Better Auth, posée par `definePayload`), contrôlée par rmm-server
   et non seulement par l'écran ; absente ou trop ancienne : 403 `reauth_required`, la demande reste en
   attente ;
2. **réservation atomique** `pending` → `approving` par une mise à jour conditionnelle (état, échéance
   **et** `requested_by` = appelant) : deux validations concurrentes, une seule gagne ; un autre membre
   reçoit 403 sans faire échouer la demande (écart assumé à l'ordre de la spec §4.7, qui vérifiait la
   personne après la réservation : un clic d'un autre membre aurait refusé la demande de la personne) ;
3. réglages relus, machines revérifiées : sinon la demande passe `refused` (`ai_actions_disabled`,
   `machines_changed`), sans exécution partielle, jamais de retour en attente ;
4. exécution créée **et envoyée** par `routes::executions::launch_execution`, extraite de
   `create_execution` (création, `RunCommand`, machines injoignables, `command.undeliverable`), avec le
   texte figé, la personne pour auteur et la demande pour origine ; `script_id` seulement si le script
   existe encore ; la demande passe `approved` avec l'exécution.

Refus par la personne : `refused` et motif rendu à l'agent. Expiration : paresseuse à la lecture (une
demande en attente échue se lit `expired`) et balayage par le planificateur (`expired` écrit et audité
à chaque passage).

### Journal (spec §9)

- `ai_action.proposed` (script intégral, justification, machines, empreinte), `ai_action.approved`,
  `ai_action.refused` (avec `refusal_code` pour un refus à la validation), `ai_action.expired`,
  `ai_action.cancelled` ;
- `command.run` porte désormais le **texte intégral du script** pour **toutes** les exécutions, console
  comprise, et `ai_action_request_id` ; `command.cancel` aussi l'origine ;
- `mcp.tool_call` pour **chaque** appel d'outil dans une organisation, lecture comprise : outil, statut
  (`ok` ou code de refus), durée, et **pour un appel réussi seulement** les identifiants visés (`id` de
  l'outil, demande, machines d'une proposition). Un appel refusé ne cite aucun identifiant : celui d'une
  ressource d'une autre organisation (essai d'un agent, `not_found`) n'entre jamais dans le journal de
  l'organisation appelante, que le test C3 du MCP relit. Jamais les arguments libres ni les résultats.
  Les appels sans organisation (`orgs_list`, `skill_read`, refus `org_required` / `org_not_allowed`,
  `rate_limited`) n'ont pas de journal d'organisation où s'inscrire : ils restent dans le journal du
  serveur (traçage) ;
- la console filtre le journal par `via = mcp` (`GET /audit?via=mcp`).

## Test réel

Exécutés à chaque CI (job `rust-db`, PostgreSQL) :

- `crates/server-core/tests/db_ai_actions.rs` : bornes (51 machines, 11e demande en attente, script et
  justification), réservation concurrente (une seule gagne, cinq fois), seule la personne tranche,
  refus puis plus aucun changement, expiration par le planificateur, audit `ai_action.proposed` et
  `command.run` avec le script intégral, réglages emboîtés ;
- `crates/server-core/tests/c3_etancheite.rs` : `ai_action_request` dans `C3_TABLES` (méta-test des
  tables organisées) ; lecture, liste, réservation, refus, retrait, fin, expiration et propositions
  visant une machine, un groupe ou un script de B : introuvables depuis A ;
- `crates/server-api/tests/ai_actions.rs` : jeton MCP sur `/api/v1/ai-actions/*` → 401 ; autre membre →
  403 et demande intacte ; `auth_time` de 16 minutes ou absent → 403 `reauth_required` ; expirée et déjà
  décidée → 409 ; réglage coupé entre-temps → `refused` sans exécution ; machine retirée → `refused`
  `machines_changed` ; script de bibliothèque modifié → texte figé exécuté ; script supprimé →
  exécution créée sans provenance ; origine sur l'exécution et dans l'audit ;
- `crates/server-api/tests/c3_http.rs`, `roles.rs` : les quatre routes, 404 depuis une autre
  organisation, `RunCommands` exigé (viewer refusé) ;
- `crates/server-api/tests/mcp.rs` : 26 outils ; C3 du MCP sur chaque outil d'action ; sans portée →
  `insufficient_scope`, lecture inchangée ; réglage coupé → `ai_actions_disabled` ; viewer →
  `forbidden` ; proposition → demande en attente, lien correct, aucune exécution ; demande d'un autre
  membre → `not_found` ; validation dans la console puis lecture par l'agent ; `execution_cancel` refusé
  sur une exécution qui n'est pas issue d'une demande de la personne ; `mcp.tool_call` sans les
  arguments libres.

La recette de bout en bout (claude.ai → proposition → validation → résultat lu par l'agent, sur une VM
Windows et une machine Linux) reste à jouer sur l'instance de recette.

## Conséquences

- Aucune mise à jour des agents des postes : la v2 réutilise `RunCommand` (N9 inchangé).
- Une demande restée `approving` après un arrêt brutal du serveur entre la réservation et la fin de la
  validation n'est pas reprise automatiquement (elle n'est plus validable, l'exécution a pu partir) : cas
  à surveiller, rare (fenêtre de quelques millisecondes).
- Le dépannage visuel (spec §10) réutilisera la demande (`kind = desktop_session`, `duration_minutes`,
  `session_closed_at`, réglage `desktop_enabled`, déjà en base) ; tant qu'il n'est pas livré, une telle
  demande n'est ni proposable ni validable (`unsupported`).
- Pistes ouvertes, hors de cette décision : validation par un second membre (« quatre yeux »), extension
  aux déploiements de paquets et aux correctifs, notification d'une demande en attente.
