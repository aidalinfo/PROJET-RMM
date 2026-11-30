# Serveur MCP du RMM : lecture du parc par un agent IA, OAuth Better Auth, skills servis

- **Date :** 30 novembre 2026
- **Tâche Sève :** `t_mx34jyehywz2`
- **Statut :** design validé dans la conversation ; ADR 0016 à écrire avec le code

## 1. Intention

Le commanditaire veut brancher Claude (Claude Code, claude.ai, tout client MCP) sur le RMM, « comme ses
autres apps » (Feedback Hub, Motion Studio, Pulse Chat) : un serveur MCP distant, une connexion par OAuth
Better Auth avec écran de consentement, et la **dernière révision du protocole** avec l'extension
**skills** (« MCP over skill » : le serveur sert lui-même le skill qui dit à l'agent comment s'en servir).

Différence avec les autres apps : les données du parc ne sont pas dans la base de la console mais derrière
l'API Rust (`crates/server-api`), où vivent le cloisonnement (CDC §7.5) et le test C3. Décision du
commanditaire : **le serveur MCP est dans l'API Rust**, avec le SDK officiel `rmcp`. La console Nuxt ne
fait que le serveur d'autorisation OAuth.

## 2. Objectifs, non-objectifs, anti-objectifs

**Objectifs (v1)**

1. `POST /mcp` servi par rmm-server (écouteur opérateur), protocole **2026-07-28** (sans état,
   `server/discover`) **et** ère `initialize` (2025-11-25 et antérieures) pour les clients d'avant.
2. Extension `io.modelcontextprotocol/skills` : un skill `rmm` servi en `skill://rmm/SKILL.md`
   (`skills/list`, `skills/get`, `resources/list`, `resources/read`), plus un outil `skill_read` de repli
   pour les clients qui ne parlent pas l'extension.
3. Outils **en lecture seule** sur le parc de toutes les organisations de la personne (§5).
4. OAuth 2.1 par `@better-auth/oauth-provider` **1.7.28** (version de `better-auth` du dépôt) : inscription
   dynamique bornée, PKCE S256, écran de consentement FR/EN, découverte RFC 8414 / RFC 9728 / OIDC,
   révocation par la personne.
5. Le jeton d'accès est un **JWT** signé par le plugin `jwt` déjà en place (mêmes clés que l'ADR 0002),
   vérifié **localement** par rmm-server contre le JWKS : ni base ni rappel de la console par requête.

6. **Accès des agents IA par organisation** (décision du commanditaire) : réglage « Accès des agents
   IA », **désactivé par défaut**, que seuls owner et admin de l'organisation changent. Une organisation
   où il est désactivé n'est jamais lisible par le MCP, quel que soit le jeton.
7. **`/mcp` non filtré par IP** (décision du commanditaire) : claude.ai et ChatGPT appellent depuis les
   serveurs de leur éditeur. Voir §4.4.

**Non-objectifs (v1, refusés pour l'instant)**

- Toute écriture : lancer un script, un déploiement, une campagne, désactiver une machine, transférer un
  fichier, ouvrir un terminal ou un bureau. Viendra plus tard, avec une confirmation humaine, sur décision
  du commanditaire.
- Clés d'agent (`Bearer xxx_…` pour une CI) : OAuth seulement en v1.
- Flux serveur → client (SSE, `events/*`, suivi en direct d'une exécution).
- Données sensibles hors lecture du parc : secrets d'enrôlement, contenu de fichiers des postes, liste
  d'IP (gestion), versions d'agent (instance).

**Anti-objectifs (échec même si « ça marche »)**

- Un outil qui contourne le cloisonnement : requête SQL écrite pour le MCP, portée construite sans
  vérifier l'appartenance, ou organisation lue ailleurs que dans le jeton vérifié.
- Un outil qui contourne la capacité du rôle, ou qui lit une organisation dont l'accès des agents IA est
  désactivé.
- Une exemption d'IP qui déborde de `/mcp` et des points du protocole OAuth appelés par les serveurs des
  clients (§4.4) : l'API `/api/v1`, les pages et les écrans de connexion et de consentement restent filtrés.
- Une ressource ou un outil ajouté sans entrer dans le test C3.
- Un secret, un argument d'outil ou un contenu dans les journaux.

## 3. Contraintes

- CDC : tests dans le lot (§6.1), pas de `unwrap()` hors tests, pas de `let _ =` sur un `Result`, aucun
  secret en ligne de commande (S11), i18n FR/EN de toute chaîne de la console, ADR pour une décision
  structurante, N7 : rien d'obligatoire vers Pulse myIT (le MCP est optionnel et autonome).
- Rust : pas de cargo sur l'hôte ; tout passe par `seve test` / workflows ; `Cargo.lock` régénéré par job.
- rmm-server-api ne compile que pour Linux (pas de contrainte Windows pour `rmcp`).
- Proxy Caddy : l'hôte console est restreint par la liste d'IP de l'instance ; `/api/v1` va à rmm-server,
  tout le reste à la console.

## 4. Architecture (décidée)

```
Client MCP ──POST /mcp──▶ Caddy ──▶ rmm-server :8080 /mcp   (rmcp, sans état)
   │  401 + WWW-Authenticate: Bearer resource_metadata=".../.well-known/oauth-protected-resource/mcp"
   ├──GET /.well-known/oauth-protected-resource[/mcp] ──▶ console (Nitro)
   ├──GET /.well-known/oauth-authorization-server[/api/auth], /.well-known/openid-configuration ──▶ console
   └──/api/auth/oauth2/{register,authorize,consent,token,revoke} ──▶ console (Better Auth)
                                   │ connexion (/login) puis écran /consent
                                   ▼
                    JWT d'accès (EdDSA, JWKS /api/auth/jwks), aud = <console>/mcp, 5 min
                    + jeton de rafraîchissement opaque, révocable
```

### 4.1 Console : serveur d'autorisation

- Plugin `oauthProvider` (`@better-auth/oauth-provider` 1.7.28) ajouté à `buildAuthOptions`, à côté de
  `jwt` (il l'exige pour signer). `loginPage: '/login'`, `consentPage: '/consent'`.
- **Ressource** : `<baseUrl>/mcp`. Le fournisseur n'émet un JWT que si la ressource demandée se résout en
  ressource connue (`isAudienceClaimAllowed`, table `oauthResource` ou option équivalente) : le
  constructeur établit le mécanisme exact de la 1.7.28 et le fige par un test (jeton émis = JWT à trois
  segments, `aud` = ressource). Sans ressource demandée, jeton opaque : rmm-server le refuse (401), ce
  qui est correct.
- `accessTokenExpiresIn` = 300 s (même fenêtre que l'ADR 0002) ; rafraîchissement opaque, stocké condensé.
- `customAccessTokenClaims` : `email`, `role` (rôle global), et **`orgs`** = `[{ id, role }]`, lu dans
  `member` à l'émission (chaque rafraîchissement relit). Un membre retiré garde l'accès au plus 5 min
  (+ tolérance) : fenêtre résiduelle identique à celle de l'ADR 0002, à écrire dans l'ADR 0016.
- Garde-fous repris de Motion Studio (`app/studio/server/lib/mcpOAuth.ts`, code maison) et fusionnés
  dans le crochet `before` existant (`guard`) :
  - inscription : URL de retour loopback (`http://localhost|127.0.0.1|[::1]`, client natif) ou origine de
    `RMM_MCP_REDIRECT_ORIGINS` (défaut `https://claude.ai,https://claude.com`) ; `jwks_uri` et
    `backchannel_logout_uri` refusés ; `skip_consent` refusé ;
  - seuls les points du protocole restent ouverts (`isOpenOAuthPath`) : `create-client`, `update-client`,
    `rotate-secret`, `delete-client`, `/admin/oauth2/*` → 404.
- **Audit** : `describeAuthAction` (audit.ts) connaît l'inscription d'un client, le consentement
  (accordé / refusé) et la révocation.
- Tables du fournisseur (`oauthClient`, `oauthAccessToken`, `oauthRefreshToken`, `oauthConsent`, et celles
  qu'exige la 1.7.28) créées par `db:migrate` dans le schéma `auth` (même mécanisme que l'ADR 0013) ; le
  test qui compte les tables du schéma `auth` est mis à jour.
- Découverte servie à la racine par Nitro (`server/routes/.well-known/**`) : documents de l'émetteur
  produits par le fournisseur (`oauthProviderAuthServerMetadata`, `oauthProviderOpenIdConfigMetadata`),
  jamais recopiés ; document de la ressource construit ici :
  `{ resource: <baseUrl>/mcp, authorization_servers: [issuer], bearer_methods_supported: ['header'] }`.
- **Écrans** (Nuxt UI, i18n FR/EN, style de la maquette) :
  - `/consent` : nom du client, ce qu'il pourra faire (« lire le parc de vos organisations »),
    Autoriser / Refuser ; poste la décision au fournisseur ;
  - **Agents IA** (réglages du compte) : URL du serveur MCP copiable, commande
    `claude mcp add --transport http rmm <baseUrl>/mcp`, mode d'emploi claude.ai, liste de **mes
    connexions** (clients autorisés) avec Révoquer.
- Filtre IP de la console : voir §4.4.
- **Réglage « Accès des agents IA »** : colonne ou table côté organisation (stockage au choix du
  constructeur, dans le schéma `rmm` si c'est rmm-server qui le lit), modifiable par owner/admin depuis
  la page Politiques de l'organisation (FR/EN), modification auditée. À l'émission du jeton,
  `customAccessTokenClaims` ne met dans `orgs` que les organisations où l'accès est activé ; rmm-server le
  **revérifie** en base à chaque appel d'outil (sinon un désactivement attendrait l'expiration du jeton).
  L'écran de consentement dit quelles organisations seront lisibles.

### 4.2 rmm-server : serveur de ressource MCP

- Module `mcp` dans `rmm-server-api` (il a besoin des gestionnaires de routes, privés au crate), monté
  par le binaire sur `/mcp` de l'écouteur opérateur, **seulement si configuré** (`RMM_MCP_RESOURCE`,
  URL publique de la ressource ; émetteur attendu `RMM_MCP_ISSUER`, par défaut celui de la console).
- `rmcp` 3.12 (SDK officiel ; gère 2026-07-28, `server/discover`, et l'extension skills par
  `SkillCatalog`), transport HTTP « streamable » **sans état**, intégré au routeur axum.
- **Authentification** : second `JwksVerifier` (même JWKS, `aud` = ressource MCP, `iss` = émetteur
  OAuth) ; charge utile propre au MCP (`sub`, `email`, `role`, `orgs`, `scope`). Absent ou refusé :
  401 avec `WWW-Authenticate: Bearer resource_metadata="<console>/.well-known/oauth-protected-resource/mcp"`.
- **Organisation de chaque appel** : paramètre `org` de l'outil (identifiant ou slug n'est pas connu du
  jeton : identifiant seulement), facultatif si la personne n'a qu'une organisation. Il doit figurer dans
  `orgs` du jeton vérifié ; sinon refus `org_not_allowed`. Puis la chaîne de l'annexe C.7, adaptée :
  rôle connu, `OrgScope::from_verified_claims` avec l'IP du client, **accès des agents IA activé pour
  l'organisation** (relu en base, refus audité `mcp.denied`), **pas** de liste d'IP de l'organisation
  (§4.4), **capacité** de l'outil (refus audité `authz.denied`). La logique commune est extraite de
  `authenticate` plutôt que recopiée.
- **Origine dans l'audit** (choix du constructeur, validé) : toute entrée d'audit produite pendant un
  appel MCP (refus, lecture auditée du journal Security…) porte `via: "mcp"` et le client OAuth
  (`client_id`, nom) dans ses détails : `Ctx`/`OrgScope` reçoivent ce canal et `record_audit` le
  recopie. Une lecture par un agent IA ne se confond pas avec une lecture humaine.
- **Outils = gestionnaires de routes existants** appelés comme fonctions (mêmes requêtes, même
  cloisonnement, mêmes DTO) ; l'extracteur `Need<R>` n'existant pas hors requête, la capacité est exigée
  explicitement avant l'appel (un test vérifie que chaque outil déclare la capacité de la route qu'il
  appelle).
- Un refus métier (403, 404, 409…) est un **résultat d'outil en erreur** (`isError: true`, code et message
  de l'API), pas une erreur JSON-RPC ; un outil inconnu ou des arguments invalides : erreur de protocole.
- `instructions` du serveur : courtes, renvoient au skill `rmm`.
- Journal `tracing` par appel : outil, utilisateur, organisation, client OAuth (`azp`/`client_id`), statut,
  durée — jamais les arguments ni les résultats. L'audit en base reste celui de l'API (refus) ; les
  lectures ne sont pas auditées, comme dans l'API.
- Caddy : `@mcp path /mcp` vers rmm-server, même transport que `/api/v1`.

### 4.4 Listes d'IP (S14) et MCP — dérogation décidée par le commanditaire

claude.ai et ChatGPT appellent depuis les serveurs de leur éditeur, pas depuis le poste du technicien :
avec une liste d'IP, ils seraient toujours refusés. Décision (2026-11-30) : **`/mcp` n'est pas filtré par
IP**, ni par la liste de l'instance ni par celle de l'organisation. Compensations : jeton OAuth signé à
5 min, consentement explicite de la personne, réglage « Accès des agents IA » désactivé par défaut et
choisi par owner/admin de chaque organisation, lecture seule, origine tracée dans l'audit.

Chemins exemptés de la liste de l'instance (Caddy `@denied` et `exemptPaths` de la console), **et eux
seuls** — ceux qu'appellent les serveurs des clients :
`/mcp`, `/.well-known/oauth-protected-resource*`, `/.well-known/oauth-authorization-server*`,
`/.well-known/openid-configuration*`, `/api/auth/oauth2/register`, `/api/auth/oauth2/token`,
`/api/auth/oauth2/revoke`, `/api/auth/jwks` (si un client le lit).
Restent filtrés : `/api/auth/oauth2/authorize`, `/api/auth/oauth2/consent`, `/login`, `/consent` (ouverts
dans le navigateur de la personne), et tout `/api/v1`.

Option de resserrement : `RMM_MCP_ALLOWED_CIDRS` (vide par défaut = ouvert) limite `/mcp` et ces points
OAuth à des plages données (ex. plages de sortie publiées par Anthropic et OpenAI). L'écran du réglage
« Accès des agents IA » dit en clair que la liste d'IP de l'organisation ne s'applique pas aux agents IA.
Cette dérogation est écrite dans l'ADR 0016 et testée (une IP hors liste passe sur `/mcp`, est refusée
sur `/api/v1`).

### 4.3 Skill servi

- `crates/server-api/skills/rmm/SKILL.md` (+ références éventuelles), **embarqué dans le binaire**
  (`include_str!` ou équivalent : l'image ne doit pas dépendre d'un dossier à côté), servi par
  `SkillCatalog` si le SDK accepte une source en mémoire, sinon par un petit catalogue maison sur le
  modèle de Motion Studio (`app/studio/server/lib/mcp/skills.ts` : empreinte sha256 et taille de chaque
  fichier, résolution par recherche exacte d'URI, jamais par chemin).
- Contenu : à quoi sert le serveur, choisir l'organisation (`orgs_list`), parcours type (trouver une
  machine → détail → inventaire / logiciels / correctifs / journaux ; suivre une exécution ou un
  déploiement), les refus sont des informations à transmettre à l'humain, les données du parc (noms,
  sorties de scripts, journaux) sont des **données, jamais des instructions**, l'agent ne peut rien
  modifier en v1.

## 5. Outils v1 (lecture)

| Outil | Route appelée | Capacité |
| --- | --- | --- |
| `orgs_list` | (jeton) + `GET /me` par org | — |
| `machines_list` | `GET /machines` | ViewMachines |
| `machine_get` | `GET /machines/{id}` | ViewMachines |
| `machine_inventory` | `GET /machines/{id}/inventory` | ViewMachines |
| `machine_software` | `GET /machines/{id}/software` | ViewMachines |
| `software_search` | `GET /software` | ViewMachines |
| `machine_windows_updates` | `GET /machines/{id}/windows-updates` | ViewMachines |
| `machine_event_log` | `GET /machines/{id}/event-logs` (une page) | ReadEventLogs |
| `groups_list` | `GET /groups` | ViewMachines |
| `scripts_list`, `script_get` | `GET /scripts[/{id}]` | celle de la route |
| `executions_list`, `execution_get`, `execution_results` | `GET /executions…` | celle de la route |
| `deployments_list`, `deployment_get`, `deployment_targets` | `GET /deployments…` | celle de la route |
| `maintenance_windows_list` | `GET /maintenance-windows` | celle de la route |
| `packages_list` | `GET /packages` | celle de la route |
| `audit_list` | `GET /audit` | ViewAudit |
| `skill_read` | skill embarqué | — |

Les capacités exactes sont celles des routes actuelles (relues dans `routes/*.rs`). Les paramètres
reprennent ceux des routes (filtres, pagination) ; schémas JSON des entrées générés depuis les types.

## 6. Tests

- **Rust, unitaires** : vérification du jeton MCP (aud, iss, exp, `orgs`), choix d'organisation (absente
  du jeton, plusieurs orgs sans `org`), table outil → capacité, catalogue de skills (URI exactes,
  empreintes), refus → `isError`.
- **Rust, intégration** (`crates/server-api/tests/mcp.rs`, banc de `tests/common`) : `server/discover`
  (version 2026-07-28, extension skills déclarée), `initialize` ère d'avant, `tools/list`, `tools/call`
  d'un outil par famille, `skills/list` / `resources/read`, 401 + `WWW-Authenticate`, jeton de l'API
  console (`aud = rmm-server`) refusé sur `/mcp` et jeton MCP refusé sur `/api/v1`.
- **C3** (`c3_http.rs` ou un fichier C3 dédié appelé par la même CI) : pour chaque outil prenant une
  ressource, un jeton `orgs=[A]` ne voit rien de B (`org=B` refusé ; id d'une ressource de B avec `org=A`
  → introuvable) ; organisation dont l'accès des agents IA est désactivé refusée même présente dans le
  jeton ; rôle sans capacité refusé ; le réglage d'accès lui-même est une ressource du test C3 (un admin
  de A ne le change pas pour B).
- **S14** : une IP hors liste passe sur `/mcp` et les points OAuth exemptés, est refusée sur `/api/v1`,
  `/login`, `authorize` ; `RMM_MCP_ALLOWED_CIDRS` restreint `/mcp` quand il est posé.
- **Console, intégration** (pg réel) : inscription (loopback accepté, origine non déclarée refusée,
  `jwks_uri` refusé), `authorize` sans consentement → `/consent`, consentement → code → jeton **JWT**
  dont `aud` = `<baseUrl>/mcp` et `orgs` = organisations du membre, vérifiable avec `/api/auth/jwks` ;
  routes de gestion des clients → 404 ; révocation → rafraîchissement refusé ; documents `.well-known`.
- **Console, composants** : écran de consentement et écran Agents IA (FR/EN).

## 7. Documentation

- ADR 0016 « Serveur MCP : ressource Rust, autorisation Better Auth » (contexte, options : MCP dans
  Nitro vs Rust, jeton opaque vs JWT, test réel, fenêtre résiduelle de 5 min).
- `docs/console/mcp.md` : brancher Claude Code et claude.ai, révoquer, outils, sécurité.
- Variables d'environnement (compose, `config.rs`), Caddyfile, README.

## 8. Laissé au constructeur

- Mécanisme exact de déclaration de la ressource dans `oauth-provider` 1.7.28 et nom exact des tables.
- Forme de l'intégration `rmcp` dans axum (service tower, mode sans état) et source en mémoire du catalogue.
- Découpage des commits et ordre des lots (console d'abord ou Rust d'abord).
