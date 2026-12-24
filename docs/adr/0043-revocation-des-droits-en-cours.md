# ADR 0043 — Révocation des droits sur les requêtes et sessions déjà ouvertes

- **Statut :** proposée. Orientations **décidées par l'humain**, sur ses cartes (D1 à D3) ou relayées par l'agent
  local du poste (D4 à D6). Le délai à inscrire dans la cible (Q2) reste ouvert. Rien n'est implémenté.
- **Date :** 4 décembre 2026, réécrite le 21 décembre 2026 sur le code 0.17.14, décisions reportées
  et base mise à jour (0.17.20) le 24 décembre 2026
- **Issue :** #67 (CSPN **CS-02**, épopée #61, décision DEC-03 de
  `docs/certification/cspn/15-suivi-evaluation.md`). Voisines : #66 (client OAuth des agents IA), #99 (sessions
  du relais), #69 (clés de signature).
- **Complète :** ADR 0002 (jeton et fenêtre résiduelle), 0018 (serveur MCP), 0022 (actions des agents IA),
  0031 (rôles PostgreSQL), 0038 (administration des membres, #315).
- **Base examinée :** commit `bfcb4995`. Lecture du code seule : **aucun délai n'a été mesuré**, les bornes
  ci-dessous sont déduites des durées configurées.

## Contexte

La cible de sécurité doit fixer, pour chaque façon de retirer un droit, le délai au-delà duquel plus aucune
action n'est possible, y compris dans une session distante déjà ouverte.

La console (Better Auth) relit la session et `member` à chaque requête. rmm-server ne voit que des jetons
signés de 5 minutes, vérifiés localement : il n'apprend un retrait de droit que par l'absence de jeton neuf.

### Ce qui borne déjà l'accès

- **Requêtes REST et MCP :** jeton de 5 minutes plus 10 s de tolérance (`auth.ts:61`,
  `crates/server-auth/src/verifier.rs:43`). Rôle et organisation viennent du jeton
  (`crates/server-api/src/auth.rs`, `authenticate_token` ; `mcp/tools.rs`, `member_ctx`).
- **Terminal, bureau, fichiers ouverts par la console (#99) :** la jambe expire avec le jeton présenté, et
  chaque jeton neuf repasse la chaîne de l'API (`crates/server-api/src/viewer_lease.rs`,
  `crates/server-relay/src/authority.rs`). S'y ajoutent une durée maximale (8 h) et une fermeture sur
  inactivité (1 h, sauf transferts), valeurs provisoires (`crates/server/src/config.rs:28-29`).
- **Coupure immédiate d'une jambe :** le mécanisme existe (`ViewerLease::revoked`, registre
  `AiDesktopSessions::cut_legs`), mais ne sert qu'à l'ouverture d'une session d'agent IA (#49).
- **Accès OAuth (MCP) :** jetons d'accès, de rafraîchissement et codes supprimés après les chemins de
  `OAUTH_REVOKING_PATHS` (`auth.ts:330-341`), dont la révocation de ses propres sessions (#85).

### Ce qui manque

- Aucune révocation ne prend effet avant l'échéance du jeton. La console n'appelle jamais rmm-server.
- **Préalable : le second lot de #66** (route de rmm-server, date de révocation, ADR 0022) n'est pas fait. Seul
  le rattachement au client OAuth est intégré, bien que l'issue soit fermée (confirmé par le pilote le
  21 décembre 2026) : `createMcpClientRevokeHandler` supprime les jetons sans prévenir rmm-server.
- Le jeton de la console ne porte pas l'identifiant de la session (`definePayload`, `auth.ts:1149`).
- L'administrateur d'une organisation peut désactiver un membre et déconnecter ses sessions depuis la fiche du
  membre (ADR 0038). Mais aucun écran ni commande de la CLI ne permet à l'administrateur de l'**instance** de
  bannir un compte ou de couper tous ses accès : seulement les routes HTTP `/api/auth/admin/*`.
- La route de l'ADR 0038 (`POST /api/console/members/:memberId/actions`, `member-admin.ts`) ne passe pas par
  `OAUTH_REVOKING_PATHS` : le signal devra partir aussi de là.
- Autre limite connue, détail en accès restreint, selon [SECURITY.md](../../SECURITY.md).

## Matrice des événements (état actuel, bornes déduites)

`J` = 5 min 10 s au plus. « Bureau d'agent IA » : la session vit jusqu'à son échéance (30 min au plus), mais
n'est pilotée que par des appels MCP, soumis à la colonne MCP.

| Événement | Console | REST | MCP | Terminal, bureau, fichiers ouverts | Bureau d'agent IA |
|---|---|---|---|---|---|
| Déconnexion | immédiat | J | non coupé (décision, ADR 0018) | J | ≤ 30 min |
| Révocation de ses sessions | immédiat | J | rafraîchissement immédiat, accès J | J | ≤ 30 min |
| Changement de mot de passe, case cochée (défaut) | immédiat | J | rafraîchissement immédiat, accès J | J | ≤ 30 min |
| Changement de mot de passe, **case décochée** | **autres sessions conservées** | non révoqué | non révoqué | non révoqué | non révoqué |
| Réinitialisation du mot de passe | immédiat | J | rafraîchissement immédiat, accès J | J | ≤ 30 min |
| Bannissement, suppression du compte, révocation par un administrateur | immédiat | J | rafraîchissement immédiat, accès J | J | ≤ 30 min |
| Retrait d'un membre | immédiat | J | J | J | ≤ 30 min |
| Rétrogradation | immédiat | J, ancien rôle | J, ancien rôle | J, ancien rôle | ≤ 30 min |
| Accès d'un membre désactivé (ADR 0038), compte d'une seule organisation | immédiat | J | rafraîchissement immédiat, accès J | J | ≤ 30 min |
| Accès d'un membre désactivé, compte partagé | immédiat dans l'organisation | J | J | J | ≤ 30 min |
| 2FA réinitialisée ou sessions déconnectées par un administrateur (ADR 0038) | immédiat | J | rafraîchissement immédiat, accès J | J | ≤ 30 min |
| 2FA ou nouveau mot de passe exigé (ADR 0038) | bloqué aussitôt | J | J, sans organisation ensuite | J | ≤ 30 min |
| Retrait d'un client MCP | sans objet | sans objet | rafraîchissement immédiat, accès J | sans objet | ≤ 30 min |
| Fonctionnalité coupée (ADR 0026) | immédiat | immédiat | immédiat | immédiat (`close_org_sessions`) | immédiat pour le bureau |
| Machine désactivée ou retirée | sans objet | immédiat | immédiat | immédiat (`close_machine_sessions`) | immédiat |
| Liste d'IP modifiée | non examiné | immédiat | non examiné | J | non examiné |

La rotation des clés de signature relève de #69.

## Options

1. **Garder la seule expiration (état actuel, #99).** 5 min 10 s partout. Rien à construire, mais un compte
   volé ou banni garde la main jusqu'à cinq minutes sur un poste.
2. **Relecture de la base d'authentification par rmm-server.** Contraire à l'ADR 0031, qui retire à rmm-server
   tout droit sur le schéma `auth`.
3. **Signal de la console et date de révocation**, en généralisant la route décidée pour #66. Effet immédiat ;
   l'expiration de l'option 1 reste le filet si un signal manque ou si la base est modifiée à la main.

L'ADR 0002 avait écarté la fermeture sur événement **seule**, parce qu'un signal perdu laissait la session
ouverte. L'option 3 ne remplace pas la revérification de #99 : elle s'y ajoute.

## Orientations retenues

Trois origines, à ne pas confondre. **En cas d'écart, la décision de l'humain prime** sur la réponse de l'agent
local.

### Décisions de l'humain, données sur ses cartes

Transmises par le pilote le 24 décembre 2026. Extraits des réponses entre guillemets.

| Point | Décision de l'humain | Effet sur les textes antérieurs |
|---|---|---|
| D1 — Autres sessions au changement de mot de passe | « Oui, d'office : la case disparaît » | Confirme Q5. Remplace le choix laissé à la personne (ADR 0018, #85), à réviser avec le code. |
| D2 — Retrait d'un client IA | « Client IA retiré : on n'y touche pas » (actions déjà validées) | Maintient l'ADR 0022. |
| D3 — rmm-server injoignable | « Accepter et rejouer les gestes de sécurité ; refuser seulement retrait de membre et rétrogradation » | Remplace Q6, qui n'exceptait que le bannissement. |

### Décisions de l'humain, relayées par l'agent local

Transmises par le pilote le 24 décembre 2026 comme « décision de l'humain relayée, pas un clic de sa part ».

| Point | Décision relayée |
|---|---|
| D4 — Mécanisme (confirme Q1) | La console prévient rmm-server, qui refuse aussitôt les anciens jetons et coupe les sessions ouvertes. L'expiration en 5 min 10 s reste le filet. |
| D5 — Arrêt d'urgence (confirme Q4) | Arrêt d'urgence d'un compte par l'administrateur de l'instance : toutes ses sessions et tous ses accès sont coupés. C'est le geste prévu en cas de vol de session. |
| D6 — Accès d'un membre désactivé, rmm-server injoignable | Acceptée : l'accès à la console est coupé tout de suite, et la révocation est rejouée au retour du serveur. |

### Réponses initiales de l'agent local

Données sur délégation générale de l'humain et transmises par le pilote le 21 décembre 2026, avec la mention
« réponse de l'agent local, pas un accord humain ». La colonne « Suite » dit ce que l'humain en a fait depuis.

| Question | Réponse de l'agent local | Suite |
|---|---|---|
| Q1 — Mécanisme | Option 3 : généraliser la route de révocation de #66 (date de révocation, fermeture immédiate). | Confirmée par D4 |
| Q2 — Délais | Refus et fermeture dès la fin de l'action dans la console ; cible indicative de 2 s, fixée après mesure. Hors console : 5 min 10 s, plus une hypothèse d'environnement. | **Ouverte** jusqu'à la mesure |
| Q3 — MCP et OAuth | La déconnexion ne coupe pas les accès MCP ; « révoquer mes autres sessions » les coupe. | Déjà le cas (ADR 0018) |
| Q4 — Arrêt d'urgence | Oui : une action de la console, pour l'administrateur de l'instance. | Confirmée par D5 |
| Q5 — Mot de passe | Oui : la déconnexion des autres sessions devient obligatoire. | Confirmée par D1 |
| Q6 — rmm-server injoignable | Refuser l'action dans la console, sauf le bannissement, toujours possible et rejoué au retour de rmm-server. | Remplacée par D3 et D6 |

### Portée des « gestes de sécurité » (D3, D6)

Bannissement, suppression du compte, accès d'un membre désactivé, déconnexion, session fermée, mot de passe changé
ou réinitialisé, 2FA réinitialisée ou exigée, retrait d'un client IA, arrêt d'urgence. Hors D6, cette énumération
est la lecture de la session : elle a été soumise à l'humain, qui ne l'a ni corrigée ni confirmée ligne par ligne.

## Conception proposée

À préciser à l'implémentation ; ces points découlent de l'option 3 et ne figurent pas dans les réponses.

- **Portée de la date :** session (déconnexion, session fermée), personne (bannissement, mot de passe, arrêt
  d'urgence), personne et organisation (retrait, accès désactivé, rétrogradation), personne et client OAuth
  (#66). Le jeton de la console reçoit un identifiant de session.
- **Effet :** tout jeton émis avant la date, ou dans la même seconde (`iat` est en secondes), est refusé par la
  chaîne commune aux requêtes, à l'ouverture et au renouvellement des jambes ; les jambes et bureaux d'agent IA
  visés sont coupés, avec un motif distinct de celui de #49.
- **Déconnexion :** les accès MCP et le bureau d'agent IA de la personne ne sont pas touchés (Q3).
- **Courses :** enregistrer la date avant de couper, et inscrire chaque jambe avant de la contrôler (ordre déjà
  suivi par `serve_viewer`). Signal avant l'action (un échec bloque le retrait de membre et la rétrogradation,
  et met les autres en file, D3) puis après son enregistrement, pour qu'un jeton émis entre les deux ne conserve
  pas l'ancien rôle.
- **Authentification de l'appel :** celle prévue pour #66 (session de la personne) ne suffit pas ; une
  réinitialisation de mot de passe n'a pas de session et un administrateur agit sur autrui. Il faut un jeton de
  service signé par la console, d'audience distincte, refusé par toutes les autres routes.
- **Rejeu (D3) :** file durable côté console. Tant que rmm-server est injoignable, une jambe ouverte se ferme au
  plus tard à l'échéance de son jeton (`J`). Au redémarrage de rmm-server, les jetons antérieurs restent
  acceptables jusqu'au rejeu, donc `J` au plus.
- **Exhaustivité :** une liste unique des chemins révocants, dont `/admin/set-role`, `/organization/leave` et la
  route de l'ADR 0038, et un test qui échoue si Better Auth ou cette route en expose un qui n'y est pas.
- **C3 :** les lignes sans organisation (session, personne, client) sont une exception à justifier dans le test
  d'étanchéité ; celles qui portent une organisation y sont couvertes.
- **Audit :** demande, prise d'effet, sessions fermées, échecs et rejeux.

**Hypothèse d'environnement à inscrire dans la cible :** les droits ne sont pas modifiés directement en base ;
sinon seule la borne `J` s'applique.

## Test réel

Aucun à ce stade. À produire :

- **Sève :** chaque ligne de la matrice avec jeton déjà émis, jeton neuf et rafraîchissement ; courses à
  l'ouverture, au renouvellement et à la reconnexion ; autre compte et autre organisation non touchés ;
  rmm-server injoignable (gestes de sécurité acceptés, dont la désactivation d'un membre,
  puis rejoués ; retrait et rétrogradation refusés) ;
  client IA retiré sans effet sur les actions validées ; décalage d'horloge.
- **Recette Windows :** terminal, bureau et transfert actifs, révocation, mesure du délai de fermeture. Cette
  mesure fixe la valeur de Q2.

## Décision

Option 3, avec D1 à D6. **Reste ouvert : le délai à inscrire dans la cible (Q2)**, soumis au commanditaire après la
mesure de la recette Windows.

## Ordre de mise en œuvre

1. **Second lot de #66** : route de rmm-server, date de révocation, demandes en attente annulées, bureaux d'agent
   IA fermés. Concevoir d'emblée la date avec les portées ci-dessus et le jeton de service.
2. **rmm-server** : refus des jetons antérieurs, coupure des jambes, audit, test C3.
3. **Console, propagation** : identifiant de session dans le jeton, liste unique des chemins révocants, signal
   avant et après, file de rejeu, refus du retrait et de la rétrogradation si rmm-server est injoignable.
4. **Console, écrans** : case du mot de passe retirée et imposée côté serveur (D1), arrêt d'urgence (D5), FR/EN ;
   ADR 0002, 0018, 0022 et 0038 révisés avec le code.
5. **Recette Windows avec mesure**, puis délai soumis au commanditaire.
6. **Dossier CSPN** : cible (FS-02), R-04, RES-08, TEST-13 et TEST-18, DEC-03, manifeste.

D1 ne dépend pas de rmm-server et peut être livré seul, avant les autres étapes. rmm-server se déploie avant la
console, qui appelle sa route.
