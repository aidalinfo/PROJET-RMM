# ADR 0018 — Serveur MCP : ressource Rust, autorisation Better Auth

- **Statut :** acceptée
- **Date :** 30 novembre 2026
- **Tâche Sève :** `t_mx34jyehywz2`
- **Points du CDC :** §7.5 (cloisonnement, C3), S8 (audit), S10 (droits), S11 (aucun secret en argument),
  S14 (listes d'IP) ; ADR 0002 (jeton Better Auth vérifié localement), ADR 0004 (cloisonnement)
- **Conception :** `docs/superpowers/specs/2026-11-30-mcp-design.md`

## Contexte

Le commanditaire veut brancher un agent IA (Claude Code, claude.ai, ChatGPT, tout client MCP) sur le RMM
« comme ses autres apps » : un serveur MCP distant, une connexion OAuth avec écran de consentement, la
dernière révision du protocole (**2026-07-28**, sans état, `server/discover`) et l'extension **skills**
(le serveur sert lui-même le mode d'emploi de ses outils).

Les données du parc ne sont pas dans la base de la console : elles sont derrière l'API Rust
(`crates/server-api`), où vivent le cloisonnement par organisation (couche d'accès aux données) et le test
C3. Une organisation peut ne pas vouloir qu'un agent IA lise son parc.

## Options

1. **MCP dans Nitro (console), qui rappelle l'API Rust.** Même pile que les autres apps maison, mais un
   second chemin vers les données (jeton de service ou relais du jeton), donc une seconde surface à
   cloisonner, et un aller-retour de plus par outil.
2. **MCP dans rmm-server, outils = gestionnaires des routes de l'API (retenu).** Le SDK officiel `rmcp`
   (3.12) gère 2026-07-28, l'ère `initialize` et l'extension skills. Chaque outil appelle le gestionnaire
   de sa route **comme une fonction** : mêmes requêtes, même cloisonnement, mêmes DTO, mêmes refus. La
   console ne fait que le serveur d'autorisation OAuth (`@better-auth/oauth-provider`).
3. **Jeton opaque vérifié par introspection à chaque appel.** Révocation immédiate, mais un rappel de la
   console par appel d'outil, ce que l'ADR 0002 a écarté pour l'API.

Jeton : **JWT** signé par le plugin `jwt` déjà en place (mêmes clés EdDSA, même JWKS
`/api/auth/jwks` que l'ADR 0002), vérifié **localement** par rmm-server.

## Décision

### Ressource et jeton

- `POST /mcp` sur l'écouteur opérateur, monté seulement si `RMM_MCP_RESOURCE` est posé (URL publique,
  `https://console.<domaine>/mcp`). Transport HTTP « streamable » **sans état** (`legacy_session_mode =
  false`, réponses JSON), en-têtes `Host` limités à `RMM_MCP_ALLOWED_HOSTS` (défaut : hôte de la ressource).
- Second `JwksVerifier` sur le même JWKS : `aud` = `RMM_MCP_RESOURCE`, `iss` = `RMM_MCP_ISSUER` (défaut
  `RMM_JWT_ISSUER`). Le jeton de l'API (`aud = rmm-server`) est refusé sur `/mcp`, le jeton MCP est refusé
  sur `/api/v1` : les audiences ne se recouvrent pas.
- **Type de jeton (RFC 9068)** : `verify_mcp` exige `typ` = `at+jwt` (ou `application/at+jwt`, sans
  casse) ; `verify` (API de la console) refuse ce type. Les deux jetons sont donc séparés par le type
  **et** par l'audience.
- Forme mesurée du jeton de `@better-auth/oauth-provider` 1.7.28 : en-tête `typ: at+jwt`,
  `aud` en **tableau** (`<console>/mcp`, puis `<console>/api/auth/oauth2/userinfo` : l'appartenance est
  vérifiée, pas l'égalité), `iss` = URL de la console (sans `/api/auth`), `sid`, `jti`, `exp = iat + 300`.
- Charge utile attendue (contrat avec la console) : `sub`, `email`, `role` (rôle global, facultatif),
  `orgs` = `[{ "id", "role" }]` (absente = vide), `azp` ou `client_id`, `scope` (chaîne séparée par des
  espaces), `exp`, `iat`, `nbf` facultatif. `orgs` mal formée (élément sans `id` ou `role`, doublon) :
  jeton refusé.
- **`scope` n'est pas vérifié en v1** : aucune portée métier n'est définie (le fournisseur émet
  `openid profile email offline_access`). Ce que lit le jeton est borné par `orgs`, le réglage de chaque
  organisation et le rôle de la personne. Une portée (`rmm:read`, puis des écritures) sera exigée quand
  le MCP proposera autre chose que la lecture.
- Absent ou refusé : `401` et `WWW-Authenticate: Bearer resource_metadata="<origine>/.well-known/
  oauth-protected-resource/mcp"` (RFC 9728), qui mène le client à la découverte OAuth servie par la
  console.

### Chaîne d'un appel d'outil (annexe C.7, adaptée)

1. IP du client (`X-Forwarded-For` du seul proxy de confiance) ; si `RMM_MCP_ALLOWED_CIDRS` est posé et
   l'IP hors plages : `403 ip_not_allowed`.
2. Jeton vérifié (`401` sinon).
3. Organisation : argument `org`, **choisi dans `orgs` du jeton vérifié** et nulle part ailleurs. Absent
   avec une seule organisation : celle-là ; absent avec plusieurs : `org_required` (la liste est rendue) ;
   hors du jeton : `org_not_allowed` (non audité : aucune portée légitime dans cette organisation).
4. Rôle connu (`unknown_role` sinon), portée `OrgScope::from_verified_claims` avec l'IP et le canal
   `mcp`.
5. **Accès des agents IA relu en base** (`rmm.org_ai_access`) : désactivé ⇒ `ai_access_disabled`, audité
   `mcp.denied`. Un désactivement s'applique à l'appel suivant, sans attendre l'expiration des jetons.
6. **Capacité de la route**, par construction : le gestionnaire prend un `Need<R>`, qui ne se fabrique
   que par l'extracteur ou par `Need::checked` (son second champ, `Checked<R>`, n'a pas de constructeur
   hors de `auth.rs`), tous deux après `ctx.require(R::CAPABILITY)` (refus audité `authz.denied`). Une
   mauvaise capacité ne compile pas.
7. Gestionnaire de la route : couche d'accès aux données, qui filtre par l'organisation de la portée
   (`not_found` pour une ressource d'une autre organisation).

Exclusions et limites propres au MCP :

- les journaux *Security* et *ForwardedEvents* (nom standard ou canal libre, mêmes règles de
  normalisation que la route) ne sont **jamais** lus par `machine_event_log` : refus `forbidden`, quel
  que soit le rôle ; ils restent lisibles dans la console avec le droit `read_security_log` ;
- **limite de débit** en mémoire, par utilisateur (`sub`) : 120 appels d'outil par minute, fenêtre fixe,
  toutes organisations et tous clients confondus. Au-delà : résultat d'outil en erreur `rate_limited`
  (et non un `429`, que les clients MCP rendent mal : l'agent lit le message et attend). Elle protège
  les agents des requêtes en direct (journaux d'événements) et la base d'un agent IA qui boucle.

Un refus métier est un **résultat d'outil en erreur** (`isError`, `{ error, message }`) ; un argument mal
formé aussi (`invalid`, l'agent peut se corriger, comme le recommande la révision 2025-11-25) ; seul un
outil inconnu est une erreur de protocole.

### Accès des agents IA par organisation

Table `rmm.org_ai_access(org_id text primary key, enabled boolean not null default false, updated_at
timestamptz not null default now(), updated_by text)` — nom et colonnes fixés par le contrat avec la
console, qui la lit à l'émission des jetons (seules les organisations ouvertes entrent dans `orgs`).
Absence de ligne : désactivé. `GET /api/v1/ai-access` (tout membre) et `PUT /api/v1/ai-access`
(capacité `manage_ai_access` : owner, admin), audité `ai_access.update` (`enabled`, `previous`). La
colonne d'organisation s'appelant `org_id`, le méta-test C3 reconnaît désormais `organization_id` et
`org_id` (`Database::organization_scoped_tables`).

### Listes d'IP (S14) — dérogation du commanditaire

claude.ai et ChatGPT appellent depuis les serveurs de leur éditeur : avec une liste d'IP, ils seraient
toujours refusés. **`/mcp` n'est filtré ni par la liste de l'instance ni par celle de l'organisation**,
sauf, depuis le 25 décembre 2026, les outils du dépannage visuel (révision en fin de document).
Caddy exempte — **seulement quand le MCP est servi** — `/mcp` et les seuls points OAuth appelés par
les serveurs des clients
(`/.well-known/oauth-protected-resource*`, `/.well-known/oauth-authorization-server*`,
`/.well-known/openid-configuration*`, `/api/auth/oauth2/register`, `/api/auth/oauth2/token`,
`/api/auth/oauth2/revoke`, `/api/auth/jwks`) ; `/login`, `/consent`, `authorize`, `consent` et `/api/v1`
restent filtrés. La liste vient de `RMM_MCP_PUBLIC_PATHS`, que le compose ne pose que si
`RMM_MCP_RESOURCE` l'est : `RMM_MCP_RESOURCE` est l'interrupteur unique (coupé par défaut) ; MCP coupé,
aucun de ces chemins n'échappe à la liste de l'instance (`test-proxy.sh`, cas « MCP coupé »).
Compensations : jeton signé de 5 min, consentement explicite, réglage par organisation
désactivé par défaut et choisi par owner/admin, lecture seule, origine tracée dans l'audit, restriction
possible par `RMM_MCP_ALLOWED_CIDRS`.

**Consentement et listes de toutes les organisations du jeton (issue #150).** Le filtre IP de la console
n'applique que la liste de l'organisation *active*, alors que le jeton porte (`orgs`) toutes les
organisations de la personne à accès IA activé : basculer sur une organisation sans liste suffisait pour
autoriser un client depuis une adresse que la liste d'une autre refuse. L'autorisation exige donc que
l'adresse (`x-rmm-client-ip`) soit admise par la liste de **chacune** de ces organisations
(`server/lib/mcp-consent-ip.ts`, même sémantique que le filtre : aucune entrée = libre, toutes expirées =
refus, adresse inconnue = refus) :

- garde de `auth.ts` sur `/oauth2/authorize`, `/oauth2/continue` et `/oauth2/consent` accepté, avant
  l'endpoint (aucun consentement enregistré) ; refuser (`accept: false`) reste possible ;
- écran de consentement (`/api/console/mcp-consent`), qui affiche un message dédié ;
- filet : `databaseHooks.verification.create.before` refuse la création de tout code
  `authorization_code`, quel que soit le chemin qui l'émet — dont le crochet `after` du fournisseur, qui
  délivre un code sans passer par `authorize` après une connexion portant `oauth_query` quand un
  consentement existe déjà.

Refus : 403 `IP_NOT_ALLOWED`, audité `mcp_client.ip_denied` au journal de chaque organisation dont la
liste refuse l'adresse ; liste ou réglage illisible : 503 `IP_ALLOWLIST_UNAVAILABLE`.

*Limite connue* : `orgs` est relu à chaque émission, rafraîchissement compris (le point `token` est hors
listes, appelé par les serveurs des clients). Une organisation qui active l'accès IA, que la personne
rejoint ou qui pose une liste **après** le consentement entre dans les jetons suivants sans que l'adresse du
consentement ait été confrontée à sa liste. La fermer suppose de retenir au consentement l'adresse (ou les
organisations admises) et de filtrer à l'émission, et de décider du sort des consentements et jetons de
rafraîchissement déjà émis : décision d'exploitation en attente (issue #150).

### Audit et journal

Toute entrée d'audit écrite pendant un appel MCP (refus, lecture du journal *Security*…) porte dans ses
détails `via: "mcp"` et `client_id` (canal `Channel::Mcp` de la portée, recopié par l'écriture du
journal) ; les entrées de la console sont inchangées. Les lectures ordinaires ne sont pas auditées, comme
dans l'API. Journal `tracing` (cible `mcp`) : outil, utilisateur, organisation, client, statut, durée —
jamais les arguments ni les résultats.

### Outils v1 (lecture seule) et skill

`orgs_list`, `skill_read`, `machines_list`, `machine_get`, `machine_inventory`, `machine_software`,
`software_search`, `machine_windows_updates`, `machine_event_log`, `groups_list`, `scripts_list`,
`script_get`, `executions_list`, `execution_get`, `execution_results`, `deployments_list`,
`deployment_get`, `deployment_targets`, `maintenance_windows_list`, `packages_list`, `audit_list`. Schéma
d'entrée de chaque outil tiré du contrat OpenAPI de sa route (paramètres de chemin et de requête), plus
`org`. Le skill `rmm` (`crates/server-api/skills/rmm/SKILL.md`) est embarqué dans le binaire ; manifeste
(empreinte `sha256:`, taille) calculé au chargement, résolution par recherche exacte d'URI. `SkillCatalog`
de `rmcp` ne lit qu'un dossier (dépendances lourdes) : catalogue en mémoire avec les types du modèle.

## Test réel

- `crates/server-auth` : vérification d'un jeton MCP signé, jeton de l'API refusé par le vérificateur MCP
  et inversement, `orgs` mal formée refusée.
- `crates/server-api/tests/mcp.rs` (base réelle, à chaque CI) : `401` et `WWW-Authenticate` exact ;
  `server/discover` 2026-07-28 (outils, ressources, extension skills) et `initialize` 2025-06-18 sans
  session ; 21 outils ; `skills/list`, `skills/get`, `resources/read` ; lecture d'une machine ; refus
  `ai_access_disabled` audité avec `via = mcp`, y compris après l'émission du jeton ; `org_required` qui
  liste les organisations ; `forbidden` pour un rôle sans la capacité ; liste d'IP de l'organisation non
  appliquée au MCP ; **C3** : un jeton de A ne lit rien de B (`org_not_allowed`, `not_found` pour chaque
  outil à identifiant, listes sans B).
- `deploy/compose/caddy/test-proxy.sh` : une IP hors liste passe sur `/mcp` et les points OAuth exemptés,
  est refusée sur `/login`, `/consent`, `authorize`, `consent`, `/api/v1`.

## Conséquences

- **Fenêtre résiduelle** : un membre retiré d'une organisation garde l'accès MCP au plus jusqu'à
  l'expiration de son jeton (5 min, plus 10 s de tolérance) — même fenêtre que l'ADR 0002. Un
  désactivement de l'accès des agents IA, lui, est immédiat (relu à chaque appel).
- Le réglage `org_ai_access` est une ressource d'organisation couverte par les deux tests C3.
- Toute écriture (lancer un script, déployer…) reste hors du MCP : elle demandera une confirmation
  humaine et une décision du commanditaire.

## Révision du 7 décembre 2026 : interrupteur, révocation, usurpation (issues #56, #85, #95)

Décisions du commanditaire du 7 décembre 2026.

- **Serveur d'autorisation coupé avec le MCP (#56).** `RMM_MCP_RESOURCE` vide : la console répond 404 à
  tout `/api/auth/oauth2/*`, `/api/auth/.well-known/*` et aux documents de découverte servis à la racine
  (`/.well-known/oauth-*`, `/.well-known/openid-configuration*`). Plus d'inscription anonyme de clients
  sur une installation qui n'a pas allumé le MCP. `/api/auth/jwks` reste servi (ADR 0002).
- **Révocation des sessions (#85).** Fermer une, plusieurs ou toutes ses sessions (`/revoke-session`,
  `/revoke-sessions`, `/revoke-other-sessions`), ou qu'un administrateur ferme une session
  (`/admin/revoke-user-session`), coupe tous les jetons OAuth de la personne (jetons d'accès et de
  rafraîchissement, codes en attente ; les consentements restent). **`/sign-out` ne coupe pas** : un agent
  branché survit à la fermeture du navigateur, comme le prévoit OIDC Back-Channel Logout 1.0 §2.7 pour un
  jeton `offline_access` ; la connexion reste visible et révocable dans « Mes connexions ». Un changement
  de mot de passe ne coupe que si la case « Déconnecter mes autres sessions » est cochée : sans elle, la
  session volée elle-même survit.
- **Usurpation (#95).** Une session d'usurpation (`impersonatedBy`, plugin admin) est refusée sur
  `/oauth2/authorize`, `/oauth2/consent` et `/oauth2/continue` (403 `IMPERSONATION_FORBIDDEN`) : aucun
  accès MCP de 14 jours n'est accordé au nom du membre par l'administrateur.

Tests : `apps/console/tests/integration/console-securite.spec.ts` (MCP coupé : 404),
`mcp-oauth.spec.ts` (révocations, `/sign-out`, usurpation).

## Révision du 25 décembre 2026 : liste d'IP de l'organisation et dépannage visuel

**Contexte.** La dérogation à S14 a été prise pour un serveur MCP en lecture seule. L'ADR 0022 y a ajouté
les outils `desktop_*`, qui montrent l'écran d'un poste et en tiennent la souris et le clavier.

**Décision** (commanditaire, 25 décembre 2026). Les outils `desktop_*` respectent la liste d'IP de
l'organisation visée par l'appel. La dérogation reste entière pour tous les autres outils MCP.

- **Adresse contrôlée** : celle du client MCP, établie comme pour l'API (`X-Forwarded-For` lu d'un proxy de
  confiance seulement).
- **Même règle que la console** (`check_operator_ip`) : aucune entrée, pas de restriction ; toutes
  expirées, refus ; adresse inconnue ou liste illisible, refus.
- **À chaque appel** : demande de session, capture, clic, déplacement, défilement, frappe, touche, choix
  d'écran. La liste est relue en base : une modification vaut dès l'action suivante.
  `desktop_session_end` en est dispensé : terminer ne fait que réduire l'effet. Un refus ne ferme pas la
  session, qu'une adresse admise peut continuer.
- **Refus** : `ip_not_allowed`, `message` en français et `message_en` en anglais ; audit
  `operator_ip.denied` au journal de l'organisation (outil, client OAuth, adresse), borné comme les autres
  refus (#31), en plus de `mcp.tool_call`.
- **Liste de l'instance** : inchangée. `RMM_CONSOLE_ALLOWED_CIDRS` est appliquée par Caddy et la console,
  qui en exemptent `/mcp` ; l'étendre à ces outils changerait le comportement d'organisations sans liste.
  `RMM_MCP_ALLOWED_CIDRS` restreint toujours `/mcp` en entier.

**Conséquence voulue.** claude.ai et ChatGPT appellent depuis les serveurs de leur éditeur. Une
organisation qui a une liste d'IP doit y ajouter ces plages (elles valent alors aussi pour sa console) ou
utiliser un client IA installé sur un poste autorisé. Une organisation sans liste ne voit aucun changement.

Tests : `crates/server-api/tests/ai_desktop.rs` (adresse admise et refusée sur chaque outil, liste
modifiée pendant une session, entrées expirées, aucune liste, autre organisation, proxy de confiance, fin
depuis une adresse refusée, outils de lecture inchangés).
