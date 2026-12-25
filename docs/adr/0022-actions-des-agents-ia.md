# ADR 0022 — Actions des agents IA : proposées par l'agent, validées par un humain dans la console

- **Statut :** acceptée
- **Date :** 30 novembre 2026
- **Tâche Sève :** `t_mx3e0dmc9ztt`
- **Points du CDC :** §7.5 (cloisonnement, C3), S8 (audit), S10 (droits), S11 (aucun secret en argument),
  S14 (listes d'IP), N9 (aucun moteur de script dans l'agent) ; ADR 0002 (jeton de la console), ADR 0018
  (serveur MCP)
- **Conception :** `docs/superpowers/specs/2026-11-30-mcp-v2-actions-design.md` (§1 à §9 ; dépannage
  visuel du §10 : complément ci-dessous, tâche Sève `t_mx3h1vtfmhml`)

## Contexte

Le serveur MCP de l'ADR 0018 ne fait que lire. L'agent IA diagnostique (« le spouleur est planté sur
PC-COMPTA-02 ») mais le technicien doit recopier dans la console la commande qu'il propose. Le
commanditaire veut fermer cette boucle sans donner la main à l'agent :

- un agent lit des données écrites par d'autres (journaux, noms de logiciels, sorties de scripts), il
  peut donc être manipulé par une consigne cachée dans ces données ;
- `/mcp` est joignable hors des listes d'IP (dérogation de l'ADR 0018 ; depuis le 25 décembre 2026, elle
  ne couvre plus les outils `desktop_*`) ;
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
demande n'est visible par l'agent que si elle est celle de la personne **et du client OAuth qui l'a
proposée** (sinon `not_found` ; révision du 4 décembre 2026 ci-dessous).
`execution_cancel` n'interrompt qu'une exécution issue d'une demande validée de la personne, par le
gestionnaire de `POST /executions/{id}/cancel` ; annuler ne lance rien, d'où l'absence de validation.
Le lien rendu est `<console>/ai-actions/<id>?org=<organisation>` (origine tirée de `RMM_MCP_RESOURCE`).

### Validation (`/api/v1/ai-actions`)

`GET /ai-actions`, `GET /ai-actions/{id}`, `POST /ai-actions/{id}/approve`, `POST /ai-actions/{id}/refuse`,
capacité `RunCommands`, jeton de session seulement (un jeton MCP est refusé en 401 par son audience).
Validation, dans l'ordre :

1. **connexion de moins de 15 minutes** : nouvelle revendication `auth_time` du jeton de la console
   (secondes, `session.createdAt` de Better Auth ou, plus récente, la dernière confirmation de la session
   par un code TOTP, `session.stepUpAt` ; posée par `definePayload`), contrôlée par rmm-server et non
   seulement par l'écran ; absente ou trop ancienne : 403 `reauth_required`, la demande reste en
   attente (révision du 3 décembre 2026 ci-dessous) ;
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
- `crates/server-api/tests/mcp.rs` : 26 outils (35 avec le lot B) ; C3 du MCP sur chaque outil d'action ; sans portée →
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
  validation est passée `refused` (motif `interrupted`, audit `ai_action.refused`) par le balayage du
  planificateur au bout de 2 minutes (lot B) : elle ne reste jamais bloquée. L'exécution a pu partir ;
  l'audit `command.run` le dirait.
- Le dépannage visuel (spec §10) réutilise la demande : complément ci-dessous.
- Pistes ouvertes, hors de cette décision : validation par un second membre (« quatre yeux »), extension
  aux déploiements de paquets et aux correctifs, notification d'une demande en attente.

## Complément (lot B) : dépannage visuel par session validée

### Contexte

Spec §10 : « que Claude/ChatGPT puissent dépanner et voir l'UI, cliquer, changer l'écran ». Valider
chaque clic serait impraticable : l'agent obtient une **session bornée accordée par un humain**, sur le
modèle d'une prise en main par un technicien.

### Options

1. **Nouvelle fonction dans l'agent du poste** (captures PNG à la demande, injection d'entrées
   dédiée). Écartée : mise à jour de tous les agents, second chemin d'entrées à sécuriser, et rien que
   le technicien puisse regarder en même temps.
2. **Décodage dans un navigateur sans tête côté serveur.** Écartée : une pile Chromium dans
   l'image du serveur, pour décoder une image.
3. **Spectateur interne au serveur (retenu).** Une jambe `viewer` ordinaire du relais, reliée en
   mémoire au lieu d'un WebSocket (`crates/server-relay/src/ai_viewer`), reçoit le flux comme un
   navigateur : même jeton à usage unique, image clé à l'arrivée, numérotation des entrées, bornes,
   audit `desktop.join`. Le serveur décode l'image et traduit les actions en `DesktopControl`. **Aucune
   mise à jour des agents des postes.**

### Décision

- **Réglage** `desktop_enabled` (troisième interrupteur, exige les actions) ; portée `rmm:actions` ;
  capacité `RemoteControl` de la personne, vérifiée à la proposition, **avant** la réservation de la
  validation (un refus laisse la demande en attente) et à chaque appel d'outil. Réglage coupé : les
  sessions de l'organisation se ferment aussitôt (`PUT /ai-access`) et, au plus tard, à l'appel suivant.
- **Liste d'IP de l'organisation** : appliquée à la demande de session et à chaque action, sauf
  `desktop_session_end` (ADR 0018, révision du 25 décembre 2026).
- **Demande** `kind = desktop_session` : une machine, `duration_minutes` 5 à 30 (15 par défaut), même
  borne des demandes en attente, même écran et mêmes règles de validation (personne, connexion de
  moins de 15 minutes). Avant la réservation : machine en ligne, aucune session de bureau déjà ouverte
  sur la machine, une session d'agent IA par machine et trois par personne (409, la demande reste en
  attente) ; ces bornes sont revérifiées sous un verrou à l'ouverture. L'agent IA ne rejoint jamais une
  session de bureau existante : si une s'ouvre entre la réservation et l'ouverture, la demande est
  refusée (`desktop_in_use`) et cette session reste inchangée.
- **Ouverture** (`ai_desktop.rs`) : session de bureau du relais avec le consentement du **groupe**
  (inchangé) ; le nom présenté au poste est « Agent IA / AI agent (<adresse de la personne>) » dans le
  champ existant `operator_name` (aucun nouveau champ de protocole : les agents déjà déployés
  l'affichent tels quels). Ouverture, entrées et fin sont journalisées au nom de la personne avec le
  canal `mcp` du client de la demande. La demande passe `approved` (sans exécution).
- **Fin** : échéance, `desktop_session_end`, `POST /ai-actions/{id}/stop` (tout membre qui lit les
  demandes : arrêter ne fait que réduire l'effet), réglage coupé, refus de consentement ou fin de la
  session du relais. `session_closed_at` est écrit, audit `desktop.ai_session.close` (motif, durée,
  nombre d'actions). La session du relais ouverte pour l'agent est terminée avec elle. Registre en
  mémoire (instance unique, N4) : après un redémarrage, le planificateur clôt la demande une minute
  après son échéance (motif `interrupted`).
- **Outils** : `desktop_session_propose`, `desktop_screenshot` (contenu MCP `image`, `image/png`, à
  côté du JSON), `desktop_click`, `desktop_move`, `desktop_scroll`, `desktop_type`, `desktop_key`,
  `desktop_select_screen`, `desktop_session_end`. Coordonnées : celles de la **dernière capture**
  remise ; refus `screenshot_required` sans capture, `screen_changed` si l'image a changé d'écran ou de
  taille depuis. Chaque action rend une capture prise ~500 ms après. Jamais `SecureAttention` ni
  `Clipboard` (refusés par nom, et filtrés par le spectateur interne).
- **Traduction** (`ai_viewer/input.rs`) : capture → pixels de l'image reçue (l'agent du poste les
  rapporte lui-même à l'écran affiché, multi-écrans compris : image assemblée) ; combinaisons
  (`ctrl+shift+esc`) en touches `KeyboardEvent.code` ; texte en suite de touches pour la disposition
  **du poste** passée en paramètre, `us` (QWERTY) ou `fr` (AZERTY Windows/Linux), parce que l'agent du
  poste injecte des codes de balayage : un caractère que la disposition ne produit pas d'une touche
  (accent d'une touche morte, emoji) est refusé, rien n'est envoyé.
- **Journal** : `desktop.ai_session.open` / `close` / `stop`, `desktop.ai_input` (action, coordonnées de
  la capture et de l'image, touche, **texte tapé intégral**, empreinte de la capture de référence),
  `desktop.ai_screenshot` (empreinte SHA-256, dimensions ; l'image n'est jamais conservée).

### Décodage côté serveur et OpenH264

- `FrameStore` (`ai_viewer/frame.rs`) tient l'image courante : H.264 Annex B décodé unité par unité par
  **OpenH264** (crate `openh264` 0.9, source C++ de Cisco compilée par `openh264-sys2`, BSD-2-Clause,
  consigné dans `NOTICE`), ou tuiles JPEG décodées en Rust pur (`image`, `zune-jpeg`) et posées dans
  l'image. Rien avant la première image clé ; une erreur de décodage redemande une image clé. Capture
  réduite à 1 568 px de grand côté (ratio gardé), encodée en PNG, empreinte SHA-256. Image bornée à
  80 millions de pixels. Chaque tuile JPEG est vérifiée sur son en-tête **avant** décodage (dimensions
  égales au rectangle annoncé), puis décodée avec des `Limits` de `image` bornées à ces dimensions
  (#54). Le décodage tourne sur un fil bloquant (`spawn_blocking`).
- Placé dans `rmm-server-relay` (module `ai_viewer`) plutôt que dans un crate à part : seul le serveur
  en dépend, et le spectateur interne a besoin des internes du relais.
- Construction : `openh264-sys2` compile du C++ ; l'image `build/server/Dockerfile` installe `g++` (et
  `g++-aarch64-linux-gnu` en croisé) et passe `CXX_<cible>`. `nasm` est facultatif (sans lui, repli
  en C++, moins rapide). L'image finale `distroless/cc` fournit `libstdc++` ; la cible `smoke` le
  vérifie en lançant le binaire.
- **Brevets** : la licence de brevets H.264 que Cisco accorde couvre ses binaires pré-compilés, pas
  une compilation depuis la source. Décodage côté serveur seulement, dans un produit sous AGPL :
  point signalé au commanditaire, à examiner avant une distribution commerciale (alternative :
  charger le binaire de Cisco à l'exécution, fonction `libloading` du crate).

### Test réel (lot B)

- `crates/server-relay/src/ai_viewer/frame.rs` : séquence H.264 de référence **produite par
  l'encodeur OpenH264 dans le test** (image clé puis deux images delta, carré qui se déplace) décodée
  aux bonnes dimensions et aux bons pixels ; rien avant l'image clé ; perte → attente d'une image clé ;
  tuiles JPEG de l'encodeur de repli des agents assemblées ; réduction à 1 568 px ; image démesurée
  refusée. Pas de fichier binaire engagé : la séquence est régénérée à chaque test, par le même
  OpenH264 que celui du décodeur.
- `ai_viewer/input.rs` : capture 1 568 → image 3 840 (deux écrans), combinaisons, refus de
  Ctrl+Alt+Suppr et des caractères non tapables, codes valides du protocole pour `us` et `fr`.
- `crates/server-relay/src/tests.rs` : spectateur interne sur un relais en mémoire (image clé demandée,
  capture, clic reçu par l'agent aux bonnes coordonnées, refus du presse-papiers et de
  Ctrl+Alt+Suppr, refus de consentement vu avec son motif, autre organisation refusée, fin pour tous).
- `crates/server-api/tests/ai_desktop.rs` (PostgreSQL) : proposition → validation → capture PNG en
  contenu `image` → double clic et frappe reçus par l'agent simulé → journal de chaque capture et
  action (texte intégral) → arrêt par la personne ; réglage, portée, rôle, durée, machine hors ligne ;
  réglage coupé en cours → session fermée ; refus de consentement → session close et auditée ; C3 sur
  chaque outil et sur `stop` / `approve`.
- `crates/server-core/src/repo/ai_actions.rs` : balayage `approving` → `interrupted`.

Non testé ici, à jouer en recette sur de vrais postes : flux H.264 réels de Media Foundation (Windows,
profil Baseline) et des agents macOS/Linux, texte du dialogue de consentement à l'écran du poste,
saisie AZERTY réelle, image arm64 (construite seulement par `images.yml`).

## Révision du 3 décembre 2026 : confirmation par code TOTP (« mode sudo »)

**Constat.** Se déconnecter puis se reconnecter toutes les 15 minutes pour valider une demande est un
frein réel à l'usage (retour du commanditaire), sans gain par rapport à une preuve du second facteur.

**Décision.** Avec la double authentification active, `reauth_required` ouvre une boîte qui demande le
code TOTP. `POST /api/auth/two-factor/verify-totp` sur la session **ouverte** (endpoint de Better Auth,
sans effet de bord pour un compte déjà enrôlé) pose `session.stepUpAt` (crochet `after`, `auth.ts`) ;
`auth_time` devient la plus récente de `createdAt` et `stepUpAt`. La règle de rmm-server (15 minutes,
`reauth_required`) ne change pas. Sans double authentification : reconnexion, comme avant (le mot de
passe seul ne reconfirme pas la session). Better Auth ne verrouille le second facteur qu'à la
connexion : la console ferme la session au 5ᵉ code faux (`STEP_UP_MAX_FAILURES`), en plus de sa
limitation à 3 requêtes `/two-factor/*` par 10 s. Un cookie de session volé ne rouvre donc la validation
qu'avec le second facteur, comme une connexion.

**Test réel.** `tests/integration/auth.spec.ts` (session vieillie de 20 minutes, code faux sans effet,
code juste → `auth_time` rajeuni sur la même session, session fermée au 5ᵉ code faux) et
`tests/component/ai-actions.spec.ts` (boîte, puis validation sans reconnexion).

## Révision du 4 décembre 2026 : rattachement au client OAuth (issue #66, CS-01)

**Constat** (revue statique de préparation CSPN, version 0.9.0). Le client OAuth (`azp`) était stocké
avec la demande mais jamais relu : `action_get`, `actions_list`, `action_cancel`, `execution_cancel` et
les outils `desktop_*` ne comparaient que la personne (`requested_by`). Un second client connecté par la
même personne, avec la portée `rmm:actions`, lisait et retirait les demandes du premier et pilotait la
session de dépannage validée pour lui. Un jeton sans `azp` ni `client_id` était admis et ses demandes
rattachées à un client `inconnu`, partagé.

**Décision** (commanditaire, 4 décembre 2026).

- **Quadruplet.** L'autorisation d'une action IA est rattachée à l'organisation, à la personne, au client
  OAuth et à la demande. Aucune exception de partage entre clients, pas même en lecture.
- **Contrôle commun.** Tout outil MCP qui consomme une demande ou sa session passe par
  `mcp::tools::agent_request` : lecture filtrée dans la requête
  (`Database::get_agent_ai_action_request` : organisation, demande, `requested_by`, `client_id`).
  `actions_list` filtre aussi sur le client (`AiActionFilter::client_id`), `action_cancel` retire sous la
  même condition dans la requête de mise à jour, et le registre des sessions de bureau ne rend une
  session à l'agent que pour ce couple personne et client (`AiDesktopSessions::get_for_agent`).
- **Réponse à l'agent.** `not_found`, sans distinguer une demande inexistante de celle d'une autre
  personne ou d'un autre client ; `execution_cancel` garde `forbidden` (l'exécution elle-même se lit par
  les outils de lecture : le refus n'apprend rien de plus).
- **Trace.** Si la demande existe dans l'organisation : `mcp.denied`, motif
  `foreign_ai_action_request`, `mismatch` (`other_client` ou `other_user`), outil, demande, client
  demandeur (`requesting_client_id`) et client appelant (`calling_client_id`).
- **Identité client obligatoire.** `McpClaims::client_id` n'est plus facultatif : un jeton sans `azp` ni
  `client_id`, ou dont les deux diffèrent, est refusé dès la vérification (`401`), pour tous les outils,
  lecture comprise. La valeur de secours `inconnu` disparaît. Un rafraîchissement du jeton garde le même
  client : il ne change rien.
- **Console inchangée.** Validation, refus et arrêt (`/ai-actions/{id}/…`) restent ceux de la personne,
  quel que soit le client : l'arrêt d'une session ne dépend pas de l'application qui l'a proposée.

**Révocation d'un client : décidée, prévue pour un second lot** (commanditaire, 4 décembre 2026 ; ce
lot-ci se limite au rattachement). Aujourd'hui, la révocation (« Mes connexions ») supprime jetons et
consentement côté console ; rmm-server ne la voit pas (ADR 0013) : un jeton d'accès déjà émis reste
valable jusqu'à son échéance (5 minutes), une demande en attente reste validable et une session ouverte
vit jusqu'à la sienne (30 minutes au plus), la personne gardant l'arrêt dans la console.

- **Propagation (option retenue parmi trois).** Avant de supprimer jetons et consentement, la console
  appelle une **nouvelle route de rmm-server**, avec la session de la personne (audience
  `rmm-server`). Cette route :
  - annule les demandes en attente de ce client pour cette personne, **dans toutes ses organisations**
    (une entrée d'audit par organisation, motif de révocation) ;
  - ferme aussitôt ses sessions de dépannage visuel (seul rmm-server les tient, en mémoire) ;
  - **date la révocation** du couple personne et client, pour refuser tout jeton de ce client émis
    avant (`iat` antérieur). Un consentement redonné ensuite produit des jetons plus récents : admis,
    sans rouvrir une ancienne demande ni recréer une session close.

  Écartées : la lecture par Rust du consentement Better Auth à chaque appel (couplage au schéma `auth`,
  contraire à l'ADR 0013, session coupée seulement à l'appel suivant) ; l'écriture par la console d'une
  table `rmm` relue par Rust (sessions coupées seulement à l'appel suivant ou par un balayage).
  **Exception C3 à justifier** dans ce lot : l'enregistrement de la révocation porte sur une personne
  et un client, pas sur une organisation ; il devra être déclaré et couvert par le test d'étanchéité
  (ou justifié comme table hors organisation).
- **Exécutions déjà validées : inchangées.** Elles ont été validées par la personne et restent
  arrêtables depuis la console ; l'audit de la révocation les liste.

**Test réel.** `crates/server-auth/src/mcp.rs` (client absent, vide ou incohérent refusé) ;
`crates/server-core/tests/db_ai_actions.rs` (`une_demande_n_est_visible_que_du_client_oauth_qui_l_a_proposee`) ;
`crates/server-core/tests/c3_etancheite.rs` (lecture de l'agent et liste par client, autre
organisation) ; `crates/server-api/tests/mcp.rs`
(`une_demande_d_action_est_liee_au_client_oauth_qui_l_a_proposee` : deux clients, deux organisations,
autre personne, jeton rafraîchi, jeton sans client ou incohérent, aucun ordre remis à l'agent, refus
tracés) ; `crates/server-api/tests/ai_desktop.rs`
(`une_session_validee_n_est_pilotee_que_par_le_client_oauth_qui_l_a_proposee` : capture, clic,
déplacement, molette, frappe, touche, écran et fin refusés à B, rien au journal des entrées, A garde la
main).

## Révision du 7 décembre 2026 : la console ne fait rien pendant que l'agent tient un poste (issue #49)

**Contexte.** Une session de dépannage visuel donne à l'agent IA le clavier et la souris d'un poste
pendant 5 à 30 minutes. Si la console de la personne est ouverte sur ce poste, l'agent peut ouvrir le
lien de validation d'une demande qu'il vient de proposer et cliquer « Valider » : la connexion de moins
de 15 minutes est déjà là, puisqu'elle vient de servir à valider la session. Il peut aussi lancer une
exécution par l'écran ordinaire (`POST /executions`), sans demande ni validation. Le serveur ne sait pas
reconnaître de façon fiable le poste d'où la console est utilisée.

**Options.** (1) Refuser, tant qu'une session d'agent IA est ouverte pour la personne, la validation
des demandes **et** les routes de la console qui agissent sur le parc ; (2) refuser la validation
seulement, et avertir sur l'écran de validation de la session ; (3) exiger un code TOTP par demande
(`auth_time` postérieur à la demande), ce qui revient sur la révision du 3 décembre ; (4) avertir
seulement. Les options 2 et 3 laissent ouverte la variante `POST /executions`.

**Décision (commanditaire, 7 décembre 2026) : option 1.** Tant qu'une session de dépannage visuel est
en cours pour la personne, **dans n'importe laquelle de ses organisations**, rmm-server répond
`409 ai_session_open` à :

- la validation d'une demande d'agent IA (`POST /ai-actions/{id}/approve`), exécution ou nouvelle
  session : la demande reste en attente ;
- une exécution (`POST /executions`) ;
- un déploiement de paquet ou de mises à jour Windows (`POST /deployments`,
  `POST /windows-update-deployments`) ;
- la création ou la modification d'une tâche planifiée (`POST /scheduled-tasks`,
  `PUT /scheduled-tasks/{id}`) ;
- l'ouverture d'un terminal ou l'ajout d'un spectateur (`POST /machines/{id}/terminal-sessions`,
  `POST /terminal-sessions/{id}/viewers`) ;
- la création d'un dossier, la suppression d'un fichier, l'ouverture d'un transfert
  (`/machines/{id}/files/directories`, `/files/delete`, `/file-transfers`) ;
- la prise en main d'un **autre** poste (`POST /machines/{id}/desktop-sessions`,
  `POST /desktop-sessions/{id}/viewers`). Rejoindre la session de l'agent sur sa machine reste permis :
  la personne y regarde ce que fait l'agent, qui tient déjà ce poste.

Restent permis : la lecture, le refus d'une demande, l'arrêt de la session de l'agent et l'annulation
d'une exécution. Une autre personne n'est pas concernée. La personne arrête la session (ou attend son
échéance), puis agit. Conséquence : la borne de trois sessions par personne ne s'atteint plus par la
console, une seule pouvant être validée à la fois. Garde par défaut depuis le complément ci-dessous :
une nouvelle route est refusée sans rien ajouter.

**Test réel.** `crates/server-api/tests/ai_desktop.rs`
(`tant_qu_un_agent_ia_tient_un_poste_la_console_de_la_personne_n_agit_pas` : validation, exécution,
terminal, dossier et prise en main d'un autre poste refusés, demande toujours en attente ; regarder la
session de l'agent permis ; collègue non gêné ; tout revient après l'arrêt).

### Complément du 7 décembre 2026 : garde par défaut (issue #49, contre-revue)

**Contexte.** La garde ci-dessus était une liste de routes à refuser. La contre-revue (campagne
`071226`) y a trouvé un trou : `PATCH /scripts/{id}` réécrit le corps d'un script qu'une tâche
planifiée relit à chaque passage, ce qui redonne une exécution SYSTEM sans validation, après la fin de
la session. Voisines : relance d'un déploiement, arguments d'une version de paquet, campagnes de mise à
jour des agents, publication d'un binaire d'agent, machines, réglages de l'accès des agents IA.

**Décision.** Même périmètre de décision (option 1, « refus large »), mise en œuvre inversée : pendant
une session de la personne, **toute requête de sa console autre qu'une lecture (`GET`, `HEAD`) est
refusée** (`409 ai_session_open`), sauf une liste courte de routes permises
(`ai_desktop::PERMITTED_DURING_AI_SESSION`) : refus d'une demande, arrêt de la session, annulation d'une
exécution, d'un déploiement ou d'une campagne ; et les deux routes qui appliquent la garde elles-mêmes
(validation d'une demande, après sa lecture, pour qu'une demande d'une autre organisation reste en 404 ;
prise en main, pour rejoindre la session de l'agent sur son poste). La garde est posée dans l'extracteur
`Need` (`ai_desktop::refuse_console_write`), avant la capacité : une route nouvelle est refusée sans
rien ajouter. Les outils MCP n'y passent pas. Les jambes spectateur en WebSocket (`GET`) gardent leur
garde propre.

**Limite hors de portée de rmm-server.** Un agent qui tient le clavier du poste de la personne peut y
laisser un programme qui agira après la fin de la session avec la session du navigateur : la garde ne
ferme que le temps de la session. (Les routes Better Auth de la console, invitation d'un membre ou
changement de rôle, ne passent pas par rmm-server : elles ont leur propre garde depuis le complément
« la console Nuxt aussi » ci-dessous.)

**Test réel.** `crates/server-api/tests/ai_desktop.rs`
(`pendant_la_session_toute_ecriture_de_la_console_hors_liste_permise_est_refusee` : `PATCH /scripts/{id}`
refusé, corps inchangé, puis chaque opération du contrat OpenAPI autre qu'une lecture et hors liste
permise répond `409 ai_session_open`).

### Complément du 8 décembre 2026 : refus de rmm-server audités (issue #49)

**Contexte.** Les refus `409 ai_session_open` de rmm-server ne laissaient aucune trace au journal :
seules les jambes coupées par le relais étaient auditées (`relay.denied`). Un agent qui tient le poste
de la personne et tente de valider sa propre demande, de réécrire un script ou d'ouvrir un terminal
n'apparaissait nulle part.

**Options.** (1) Passer par `audit_denial`, comme `authz.denied` : 10 refus écrits par organisation,
personne et minute, les suivants comptés (`audit.denials_throttled`, #31) ; (2) une entrée par refus,
sans borne.

**Décision (commanditaire, 8 décembre 2026) : option 2**, sous l'action de la console Nuxt pour ses
routes Better Auth, `auth.ai_session.denied` (complément « refus de la console audités » ci-dessous),
pour qu'un seul filtre du journal retrouve tous les blocages dus à une session d'agent IA.
- Une entrée par refus d'une route HTTP de rmm-server, au journal de l'organisation **de la requête**
  (C5), au nom de la personne et avec son adresse source, résultat `denied`. Détails : `method` et
  `path`, le gabarit de la route reconnue par le routeur (`/api/v1/scripts/{id}`), jamais l'URI reçue.
  Rien de la session de l'agent (organisation, machine) : elle peut être dans une autre organisation.
  Une jambe refusée (`GET …/viewer`) a pour cible la session du relais (`relay_session`), trouvée dans
  l'organisation de la requête.
- Trois points de refus écrivent l'entrée : la garde par défaut de l'extracteur `Need`
  (`refuse_console_write`), les deux routes qui appliquent la garde elles-mêmes (validation d'une
  demande, prise en main ; `refuse_while_ai_session`) et l'ouverture d'une jambe
  (`refuse_leg_while_ai_session`). La route vient de l'extracteur (`Ctx::route`).
- Pas de doublon. Le refus précède l'exigence de capacité et l'action : un rôle qui n'a pas la
  capacité reçoit le même 409, sans `authz.denied`. Le renouvellement d'une jambe reste audité par le
  relais (`relay.denied`). Un appel MCP n'a pas de route : rien n'est écrit, `mcp.tool_call` inscrit
  déjà le statut de l'appel (aucun outil n'atteint la garde aujourd'hui).
- Sans la borne de #31 : un agent qui boucle sur une route refusée écrit une ligne par requête, le temps
  de la session (30 minutes au plus, arrêtable par la personne). Un échec d'écriture est journalisé côté
  serveur ; la requête reste refusée.

**Test réel.** `crates/server-api/tests/ai_desktop.rs` :
`pendant_la_session_toute_ecriture_de_la_console_hors_liste_permise_est_refusee` (exactement une
entrée par opération refusée du contrat OpenAPI, méthode et gabarit, au nom de la personne ; un rôle
sans la capacité : même refus, pas d'`authz.denied` ; une autre organisation de la personne : l'entrée
va à son journal, pas à celui de la session ; lecture, arrêt et écriture d'après l'arrêt n'en laissent
pas), `tant_qu_un_agent_ia_tient_un_poste_la_console_de_la_personne_n_agit_pas` (refus posés par les
gestionnaires : validation, prise en main d'un autre poste) et
`une_jambe_ouverte_avant_la_session_ne_reste_pas_sous_le_clavier_de_l_agent` (jambe refusée, cible
`relay_session`).

### Complément du 8 décembre 2026 : la console Nuxt aussi (issue #105)

**Contexte.** La garde de rmm-server ne voit pas les routes de Better Auth, servies par la console Nuxt.
Un agent qui tient le poste où la console est ouverte pouvait y inviter un administrateur ou un
propriétaire, changer un rôle, autoriser un autre client MCP (`/oauth2/consent`, ou
`GET /oauth2/authorize` d'un client déjà autorisé, code reçu en boucle locale sur le poste piloté) ou,
pour un administrateur de l'instance, créer un compte, poser un mot de passe, usurper un membre. Ces
accès survivent à la session.

**Décision.** Même règle, même inversion. Le crochet `before` de Better Auth (`refuseWhileAiSession`,
`apps/console/server/lib/auth.ts`) refuse, pendant une session de la personne, toute requête HTTP autre
qu'une lecture (`GET`, `HEAD`, `OPTIONS`) et tout `/oauth2/*`, avec `409 AI_SESSION_OPEN`, sauf
`PERMITTED_DURING_AI_SESSION` : déconnexion, révocation de ses sessions, changement d'organisation active,
refus d'une invitation, fin d'une usurpation, et deux lectures servies en `POST` (`has-permission`).
La révocation d'un client MCP (`DELETE /api/console/mcp-clients/{id}`, route Nitro hors Better Auth)
reste permise : elle retire un accès.

**État des sessions.** Le registre des sessions est en mémoire de rmm-server ; la console lit
`rmm.ai_action_request` (`createAiSessionReader`, `rmm-schema.ts`) : demande `desktop_session` en cours
de validation (`approving`), ou validée, non close et non échue (validation + durée + 1 minute, la règle
du planificateur). La lecture en base est plus prudente que le registre, jamais moins : après un
redémarrage de rmm-server, la console reste gelée jusqu'à l'échéance de la demande. État illisible :
`503 AI_SESSION_STATE_UNAVAILABLE` (échec fermé), sauf les chemins toujours permis.

**Limite qui reste.** La garde ne ferme que le temps de la session (programme laissé sur le poste,
session du navigateur réutilisée après). La preuve d'identité récente pour inviter un administrateur ou
un propriétaire et pour `/admin/*`, proposée en complément dans #105, n'est pas faite ici.

**Test réel.** `apps/console/tests/integration/console-securite.spec.ts` (bloc `#105`) : invitation,
changement de rôle, retrait, création de compte et pose de mot de passe refusés, rien n'est écrit ; une
demande en cours de validation compte ; une session close, échue, refusée ou d'une autre personne ne
bloque pas ; état illisible refusé, déconnexion permise ; garde par défaut sur une route inconnue.

### Complément du 8 décembre 2026 : les jambes déjà ouvertes (issue #49, contre-revue `081226`)

**Contexte.** La garde par défaut refuse l'**ouverture** d'une action, pas une jambe du relais déjà en
cours. Les jambes spectateur sont des WebSocket ouverts en `GET`, et leur renouvellement (#99) ne
regardait pas les sessions d'agent IA. Un terminal SYSTEM ouvert sur un autre poste avant la
validation restait donc sous le clavier de l'agent pendant toute la session, et se renouvelait.

**Décision.** Pendant une session de la personne, seule reste permise la **vue du bureau** d'une
machine que tient l'un de ses agents (`ai_desktop::leg_permitted`) ; un terminal, même sur cette
machine, donnerait un shell SYSTEM à l'agent.
- Chaque jambe de navigateur est inscrite au registre des sessions d'agent IA avec un jeton de coupure
  (`ViewerLease::revoked`), retirée à sa fin. L'ouverture d'une session coupe aussitôt les jambes de
  la personne hors liste permise (`AiDesktopSessions::cut_legs`, compte `browser_legs_closed` dans
  l'audit `desktop.ai_session.open`) ; le relais ferme la jambe avec un motif lisible et audite
  `relay.denied` (`reason: ai_session_open`). Les jambes des collègues ne sont pas touchées.
- L'ouverture d'une jambe (`GET …/viewer`) et son renouvellement sont refusés pendant la session
  (`409 ai_session_open`, `RenewalDenied("ai_session_open")`). La jambe est inscrite **avant** ce
  contrôle : une session qui s'ouvre entre les deux la coupe.

**Test réel.** `crates/server-relay/src/tests.rs` (`une_jambe_coupee_par_le_serveur_se_ferme_aussitot`),
`crates/server-api/src/ai_desktop.rs` (tests du registre et de la règle) et
`crates/server-api/tests/ai_desktop.rs`
(`une_jambe_ouverte_avant_la_session_ne_reste_pas_sous_le_clavier_de_l_agent`).

### Complément du 8 décembre 2026 : refus de la console audités, connexion permise (issue #49)

**Contexte.** Suite de #49 côté console, après la garde de #105. Deux écarts avec la demande : un refus
n'était audité que si le chemin figurait parmi les actions décrites (`describeAuthAction`) ; une
mise à jour du profil, l'URI du TOTP, `GET /oauth2/authorize` ou une route ajoutée plus tard étaient
refusés sans trace, et les refus audités sortaient en `failure` (409 n'est pas un refus d'autorisation
pour `isDenial`). Et la connexion n'était permise que sans cookie de session : avec un cookie encore
valide, se reconnecter répondait `409 AI_SESSION_OPEN`.

**Décision.**
- **Chaque refus de la garde est audité** (`recordAudit`, `describeAiSessionRefusal` dans
  `apps/console/server/lib/audit.ts`) : une seule action, `auth.ai_session.denied`, résultat `denied`
  pour une session ouverte, `failure` pour un état illisible (`AI_SESSION_STATE_UNAVAILABLE`), avec le
  chemin et la méthode ; l'action demandée (`requestedAction`), sa cible et ses précisions sont reprises
  quand le chemin est décrit. Journal de l'organisation active, ou de l'instance selon la règle C5.
- **`/sign-in/email` rejoint la liste permise** : la connexion ne donne aucun droit que la personne n'a
  déjà. La reconfirmation d'une session ouverte par un code TOTP (`/two-factor/verify-totp`, « mode
  sudo ») reste refusée : elle rajeunit `auth_time`. Le second facteur de la connexion n'est pas
  concerné (Better Auth retire alors le cookie de session).

**Test réel.** `apps/console/tests/integration/console-securite.spec.ts` (bloc `#105`, cas `#49`) :
chaque route modifiante de `auth.api` servie en HTTP, hors liste permise, répond `409 AI_SESSION_OPEN`
pendant la session (serveur d'autorisation OAuth compris, MCP servi), avec exactement une entrée
`auth.ai_session.denied` par refus ; connexion sans cookie, reconnexion avec cookie et déconnexion
permises, invitation et reconfirmation TOTP toujours refusées et auditées.

### Complément du 21 décembre 2026 : les routes Nitro de la console (issue #298)

**Contexte.** La garde de #105 est dans le crochet `before` de Better Auth : elle ne voit que `/api/auth/**`.
Les routes d'écriture de l'onboarding (#253, #263) sont des routes Nitro ajoutées depuis : pendant une session,
un agent pouvait ouvrir un onboarding, envoyer un contrat (demande facturée, courriel au signataire) ou, pour un
administrateur de l'instance, approuver une déclaration hors de France, effet qui survit à la session.

**Décision.** Même règle, même inversion, pour `/api/console/**` : un middleware Nitro
(`apps/console/server/middleware/01.ai-session-guard.ts`, logique dans `server/lib/ai-session-guard.ts`) refuse
toute requête autre qu'une lecture pendant une session de la personne (`409 AI_SESSION_OPEN`, `503
AI_SESSION_STATE_UNAVAILABLE` si l'état est illisible), chemin normalisé avant le test. Une route ajoutée plus
tard est couverte sans rien écrire. Seule exception écrite (`AI_SESSION_PERMITTED_CONSOLE_ROUTES`) : la
révocation d'un client MCP, qui retire un accès. Chaque refus est audité (`auth.ai_session.denied`, journal de
l'instance). Les routes publiques (`/api/public/**`) n'ont pas de session et restent hors de la garde.

**Test réel.** `apps/console/tests/integration/console-securite.spec.ts` (bloc `#298`) : ouverture, usage et
envoi du contrat refusés, rien n'est écrit ni envoyé au prestataire ; approbation d'une déclaration refusée à
l'administrateur pendant sa session, permise une fois la session close. `tests/unit/ai-session-guard.spec.ts` :
inventaire des routes Nitro d'écriture (chacune gardée ou listée en exception), échec fermé, audit.

