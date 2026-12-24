# ADR 0002 — Jeton Better Auth : JWT vérifiable localement (D2)

- **Statut :** acceptée
- **Date :** 27 novembre 2026
- **Points du CDC :** §4.6.2, §11.1, §15.2 point 10, annexe C.4, §7.5 (C1)

## Contexte

Les services Rust doivent faire confiance aux sessions émises par Better Auth (console Nuxt, Nitro)
**sans interroger la base ni rappeler Nitro à chaque requête** (§4.6.2). La route envisagée est le plugin
`jwt` : `/api/auth/token` pour obtenir un jeton, `/api/auth/jwks` pour la clé publique, vérification
locale côté Rust. La documentation de Better Auth indique que les jetons « ne sont des JWT que dans
certaines conditions, sinon opaques ». Si le jeton présenté aux services Rust était opaque, l'étape 6 de
l'annexe C.4 serait impossible. Le CDC exige de trancher par un test réel (§15.2, point 10).

## Test réel exécuté

**Banc d'essai :** `packages/better-auth-fixture/probe.mjs` monte une vraie instance `betterAuth()` avec les
plugins `organization`, `admin` et `jwt`, sur l'adaptateur mémoire de Better Auth (aucun service externe,
aucune dépendance native), et l'appelle par `auth.handler(new Request(…))` sans ouvrir de port. Le secret
de l'instance et le mot de passe sont tirés au hasard à chaque exécution. Déroulé : inscription, connexion
(`/sign-in/email`), `/token` **avant** toute organisation, création d'une organisation
(`/organization/create`), `/organization/set-active`, `/get-session`, `/token`, `/jwks`.

**Version :** `better-auth` **1.7.28** (dernière 1.7.x et `latest` sur npm au 27/11/2026), Node 24.22.3.

**Commande :** `cd packages/better-auth-fixture && node probe.mjs`, lancée sur un runner Sève par
`seve run` (job `j_mwy69k4qrnok`, tâche `t_mwy5s6fizjoi`), puis rejouée à chaque CI par le test
d'intégration `crates/server-auth/tests/better_auth.rs` (job `rust` de `checks.yml` ; premier passage
vert : run `r_q29iempfmctyxhmd`, job `j_mwy6od1bmru7hko77p`, 4 tests d'intégration réussis).

**Configuration du plugin `jwt` utilisée :**

```js
jwt({
  jwt: {
    issuer: "https://console.rmm.test",
    audience: "rmm-server",
    expirationTime: "15m",
    definePayload: async ({ user, session }) => ({
      email: user.email,
      role: user.role ?? null,                       // rôle global, plugin admin
      org_id: session.activeOrganizationId ?? null,  // organisation active
      org_role: /* rôle du membre dans org_id, lu par auth.$context.adapter */,
    }),
  },
})
```

**Observé — jeton de `/api/auth/token`** : JWS compact en **trois segments**, signé.

En-tête décodé :

```json
{ "alg": "EdDSA", "kid": "T8CzSHR4fxV5OOO4EveztsTplMNJ8Jld" }
```

Charge utile décodée (identifiants aléatoires de l'instance jetable) :

```json
{
  "iat": 1795735023,
  "email": "operateur@rmm.test",
  "role": "user",
  "org_id": "OvIaQElnk3gr79pSBsqYEmWrMeggTM1v",
  "org_role": "owner",
  "sub": "SybsvTUisQvVnpAICwsD99GUJs0olCVf",
  "exp": 1795735923,
  "iss": "https://console.rmm.test",
  "aud": "rmm-server"
}
```

JWKS de `/api/auth/jwks` (clé publique seulement) :

```json
{ "keys": [ { "alg": "EdDSA", "crv": "Ed25519", "kty": "OKP",
              "x": "Z6P_cXvIKxCt8DbaoebKEfougUEruMPnqD-H6tShwEQ",
              "kid": "T8CzSHR4fxV5OOO4EveztsTplMNJ8Jld" } ] }
```

Constats complémentaires :

- Pas d'en-tête `typ`, pas de `nbf` ; `exp` = `iat` + 15 min ; `sub` = identifiant utilisateur.
- `/token` appelé **avant** toute organisation : même forme, `org_id` et `org_role` à `null`.
- `/get-session` renvoie le **même** JWT dans l'en-tête de réponse `set-auth-jwt` (crochet `after` du
  plugin) : la console peut l'obtenir sans second appel.
- Le cookie `better-auth.session_token` vaut `<jeton de session>.<signature HMAC>` : **deux** segments,
  77 caractères ; le jeton de session nu (32 caractères) est une chaîne aléatoire. Rien de vérifiable hors
  de la base.
- Les identifiants Better Auth (utilisateur, organisation) sont des chaînes alphanumériques de
  32 caractères, **pas des UUID** (réglable par `advanced.database.generateId`).

**Vérification côté Rust :** le test d'intégration lance la sonde, vérifie le jeton `/token` et celui de
`set-auth-jwt` avec le seul JWKS (crate `rmm-server-auth`), compare `sub`, `email`, `role`, `org_id`,
`org_role` aux valeurs attendues, constate que le jeton émis sans organisation est refusé par
`Claims::require_org()` (C1), que le jeton de session (cookie et nu) est refusé comme **mal formé** (pas
comme « signature invalide »), et qu'une autre audience est refusée.

## Conditions : quand le jeton est un JWT, quand il est opaque

Établies par le test ci-dessus et par la lecture du code installé
(`better-auth/dist/plugins/jwt/{index,sign,types}.mjs`, 1.7.28) :

| Jeton | Forme | Condition |
|---|---|---|
| Réponse de `GET /api/auth/token` | **JWT signé** (JWS, `EdDSA`/Ed25519 par défaut) | Toujours, dès que le plugin `jwt` est actif et la session valide. Signé par la clé locale du plugin (table `jwks`, clé privée chiffrée par le secret), ou par `jwt.sign` si la signature est déléguée (exige alors `jwks.remoteUrl`). |
| En-tête `set-auth-jwt` de `GET /api/auth/get-session` | **JWT signé**, identique | Plugin `jwt` actif et `disableSettingJwtHeader` différent de `true`. |
| Cookie de session `better-auth.session_token` | **Opaque** | Toujours : identifiant aléatoire + signature HMAC du cookie, à résoudre en base. |
| Cache de session en cookie (`session_data`) | Opaque par défaut ; JWT seulement avec `session.cookieCache.strategy = "jwt"` et `jwt({ sessionCookieCache: true })` | Non utilisé ici. |
| Jetons d'accès du plugin `oauth-provider` / MCP | Hors périmètre, non testés | C'est là que la documentation parle de jetons opaques sauf demande d'une audience ; ce produit ne s'en sert pas pour la couture. |

La phrase « JWT seulement dans certaines conditions, sinon opaque » ne concerne donc **pas** le jeton de
`/api/auth/token` : celui-là est toujours un JWT. Ce qui est opaque, c'est le jeton de session (cookie),
que les services Rust ne doivent jamais recevoir.

## Options

1. **Plugin `jwt` + JWKS, vérification locale** — la route visée par le CDC.
2. Lire la table `session` de PostgreSQL depuis Rust — couplage au schéma interne de Better Auth, aller-
   retour base par requête, contourne la révocation (§4.6.2).
3. Rappeler Nitro (`/get-session`) à chaque requête — exactement ce que le CDC veut éviter.

## Décision

**D2 = JWT vérifiable localement.** Option 1 retenue.

- La console obtient le JWT (`/api/auth/token`, ou l'en-tête `set-auth-jwt`) et le présente aux services
  Rust en `Authorization: Bearer`. Jamais le cookie de session.
- Contrat du payload, fixé par le `definePayload` de la console : `sub` (utilisateur), `email`, `role`
  (rôle global du plugin `admin`, éventuellement plusieurs séparés par des virgules), `org_id`
  (organisation active ou `null`), `org_role` (rôle dans `org_id` ou `null`), `iss` et `aud` explicites,
  `exp` à 5 min (15 min à l'origine, voir « Révision du 28 novembre 2026 »).
- Algorithme : **EdDSA / Ed25519 seulement** (défaut du plugin). `none`, les algorithmes symétriques et
  tout autre algorithme sont refusés avant la recherche de clé ; un en-tête `crit` est refusé.
- Crate `rmm-server-auth` : `JwksVerifier` (JWKS par URL avec cache, ou en mémoire ; clé choisie par
  `kid` ; un rafraîchissement forcé sur `kid` inconnu, borné à un par `min_refresh_interval` pour qu'un
  `kid` au hasard ne fasse pas interroger la console à chaque requête ; tolérance d'horloge configurable ;
  contrôle de `iss` et `aud`), `Claims` typées, `Claims::require_org() -> Result<OrgContext, AuthError>`
  pour C1.

**Crypto : `ed25519-dalek` 2.2 (Rust pur) + lecture du JWS à la main, plutôt que `jsonwebtoken`.** Un seul
algorithme à accepter, et le décodage d'un JWS compact tient en quelques lignes : la liste blanche est
explicite dans notre code au lieu d'être la configuration d'une bibliothèque multi-algorithmes. Le backend
Rust pur de `jsonwebtoken` 12.0.0 (feature `rust_crypto`, relevée sur crates.io le 27/11/2026) tire en
plus `rsa`, `p256`, `p384` et `hmac`, inutiles ici. La vérification utilise `verify_strict` (refus des clés faibles et des signatures non canoniques).
JWKS récupéré par `reqwest` 0.12 avec rustls (racines webpki), derrière le trait `JwksFetcher` pour tester
sans réseau. `ring`, tiré par rustls, contient du C : sans incidence, ce crate est un service serveur
Linux et n'entre pas dans la vérification Windows de la CI.

## Conséquences pour `server-api`

- Un extracteur d'authentification appelle `JwksVerifier::verify` puis `Claims::require_org()` ; un échec
  donne 401 (jeton) ou 403 (pas d'organisation active). L'`OrgContext` obtenu est la seule source de
  l'organisation pour la couche d'accès aux données (C1, C2).
- Configuration : URL du JWKS (`https://<console>/api/auth/jwks`), `iss` et `aud` identiques à ceux du
  plugin `jwt` de la console.
- **Révocation :** un JWT reste valide jusqu'à `exp` (5 min) même si la session est révoquée ou si le
  membre quitte l'organisation. Garder `exp` court ; les opérations sensibles (bureau distant, commandes)
  pourront exiger un jeton récent (`iat`). Fenêtre résiduelle chiffrée dans « Révision du 28 novembre
  2026 ». À rediscuter si un besoin de révocation immédiate apparaît.
- **Changement d'organisation active :** la console doit redemander un jeton après `set-active` ; l'ancien
  porte l'ancienne organisation jusqu'à son expiration.
- **Rotation de clés :** automatique depuis l'ADR 0040 (90 jours, ancienne clé publiée 1 jour) ; le
  vérificateur suit la rotation par `kid`. Révocation d'urgence et âge maximal du cache : ADR 0040.
- Les identifiants d'organisation sont des chaînes (pas des UUID) : `OrgId` est une chaîne opaque. Si le
  protocole impose des UUID, configurer `advanced.database.generateId: "uuid"` côté console.
- Le rôle dans l'organisation est lu dans la table `member` au moment de l'émission du jeton : la console
  doit reproduire ce `definePayload` (la sonde en est l'implémentation de référence).

## Révision du 28 novembre 2026 : jeton de 5 minutes

**Constat (revue finale).** Le jeton durait 15 min, `org_role` y est figé à l'émission, les services Rust
ne relisent pas `member`, le vérificateur tolérait 30 s après `exp` et la console réutilisait le jeton
jusqu'à 30 s avant son expiration. Un technicien retiré de l'organisation ou rétrogradé gardait donc ses
droits côté API jusqu'à environ 15 min 30 s.

**Décision.**

- `expirationTime` du plugin `jwt` : **5 minutes** (`API_TOKEN_TTL_SECONDS` dans
  `apps/console/server/lib/auth.ts`). Testé : `exp - iat = 300` dans
  `apps/console/tests/integration/auth.spec.ts` (jeton émis par la vraie instance Better Auth).
- Cache du jeton dans la console (`apps/console/app/utils/token-cache.ts`) : renouvellement 30 s avant
  l'expiration, marge bornée à la moitié de la durée de vie ; l'expiration est comptée sur l'horloge du
  navigateur à partir de la réception (`exp - iat`), pour qu'un poste à l'horloge décalée ne présente pas
  un jeton déjà expiré pour l'API. Un 401 invalide le cache et la requête est rejouée une fois avec un
  jeton neuf (`useRmmApi`). Testé dans `apps/console/tests/unit/token-cache.spec.ts`.
- Tolérance d'horloge du vérificateur Rust (`crates/server-auth`, `VerifierConfig::leeway`) ramenée à
  **10 s** (changement porté par la tâche des services Rust).
- Depuis l'ADR 0040, le vérificateur refuse aussi tout jeton de plus de 300 s ou sans `iat`.

**Fenêtre résiduelle.** Après le retrait ou la rétrogradation d'un membre :

- le pire cas est un jeton émis juste avant le changement : il reste accepté par l'API jusqu'à
  `exp` + tolérance, soit **5 min 10 s** au plus. C'est aussi la durée pendant laquelle un jeton copié hors
  de la console resterait utilisable ;
- la console elle-même redemande un jeton au plus tard 4 min 30 s après l'émission ; `/token` relit alors
  `member` : un membre retiré obtient `org_role` nul (refusé par `Claims::require_org`), un membre
  rétrogradé obtient son nouveau rôle ;
- la marge de 30 s du cache n'allonge pas la fenêtre (elle fait renouveler plus tôt) ; la tolérance de
  10 s du vérificateur l'allonge d'autant ;
- les routes de la console elle-même (Better Auth, `server/api/console/**`) lisent la session et `member`
  à chaque requête : elles ne sont pas concernées.

Révocation immédiate (liste de jetons révoqués, ou relecture de `member` par les services Rust) : non
retenue à ce stade, à rouvrir si un besoin apparaît.

## Révision du 30 novembre 2026 : âge de la connexion (`auth_time`)

**Besoin.** La validation d'une action proposée par un agent IA (ADR 0022) exige une connexion de moins
de 15 minutes : un onglet resté ouvert ne doit pas suffire. Le navigateur appelle rmm-server
directement ; seul rmm-server peut donc garantir cette fraîcheur.

**Décision.** Revendication **supplémentaire** `auth_time` (secondes Unix) dans le jeton de la console,
égale à la création de la session Better Auth (`session.createdAt`, rejouée par chaque connexion, mot
de passe et second facteur compris), posée par `definePayload` (`apps/console/server/lib/auth.ts`). Lue
par `rmm-server-auth` (`Claims::auth_time`, facultative : absente des jetons émis avant ce changement)
et exigée par `POST /api/v1/ai-actions/{id}/approve` (403 `reauth_required` au-delà de 15 minutes).
Ajout compatible : les autres revendications ne changent pas. Le cache du jeton côté console est sans
effet sur la mesure : `auth_time` ne bouge pas pendant la session.

*Révision du 3 décembre 2026 (ADR 0022)* : `auth_time` est la plus récente de la création de la session
et de sa dernière confirmation par un code TOTP (`session.stepUpAt`, posée quand
`/two-factor/verify-totp` réussit sur une session ouverte). Un jeton déjà en cache garde l'ancienne
valeur : la console le renouvelle après la confirmation.

*Révision du 7 décembre 2026 (issue #6, décision du commanditaire)* : **pas de jeton de la couture pour
une session d'usurpation** (`session.impersonatedBy`, plugin admin). `/api/auth/token` y répond 403
`IMPERSONATION_FORBIDDEN`, et le jeton de l'en-tête `set-auth-jwt` de `/get-session` n'y porte ni
`org_id`, ni `org_role`, ni `role`, ni `auth_time` : les services Rust le refusent partout. Le contrat
du jeton ne change pas (aucune revendication `impersonated_by`) : une action sur le parc n'est jamais
attribuée au membre usurpé. Dans la console, les actions faites sous usurpation sont auditées au nom de
l'administrateur (`impersonatedUserId` en détail), et le début comme la fin de l'usurpation sont écrits
au journal de chaque organisation du membre.

## Révision du 7 décembre 2026 : sessions interactives du relais (#99)

**Constat (audit `041226`).** La fenêtre de 5 min 10 s ne valait que pour les requêtes. La jambe
spectateur d'une session du relais (terminal, bureau distant, transfert de fichiers) ne passait la
chaîne de l'API qu'à l'ouverture du WebSocket, et aucune session n'avait de durée maximale : un
technicien retiré, rétrogradé, banni, dont la session était révoquée ou dont l'adresse sortait de la
liste d'IP, gardait le terminal ou la prise en main ouverts aussi longtemps que son WebSocket. Un jeton
copié suffisait à ouvrir un accès qui survivait au jeton.

**Options.** Revérifier la jambe à la cadence du jeton (le navigateur présente un jeton neuf sur la
jambe) ; fermer les sessions d'un utilisateur sur événement (crochets Better Auth de retrait, de
changement de rôle, de bannissement) ; borner seulement la durée des sessions. La fermeture sur
événement laisse ouverte la session si l'événement se perd et ne couvre pas le jeton copié ; une durée
maximale seule laisse des heures de fenêtre.

**Décision (commanditaire, 7 décembre 2026) : revérification et durée maximale.**

- La jambe d'un navigateur porte une autorisation qui expire avec le jeton présenté (`exp` + 10 s de
  tolérance, celle du vérificateur). Le navigateur envoie sur la jambe, en texte, chaque jeton neuf
  (`{"type":"renew","token":…}`, vérification toutes les 20 s, `apps/console/app/utils/viewer-renewal.ts`) ;
  le relais le fait repasser par la chaîne de l'API (`crates/server-api/src/viewer_lease.rs`) : même
  organisation active et même utilisateur, liste d'IP relue, interrupteurs, capacité de la route. Sans
  jeton neuf à l'échéance, ou sur un refus, la jambe est fermée et `relay.denied` (`phase: renewal`)
  journalisé. Testé dans `crates/server-relay/src/tests.rs` (échéance, prolongation, refus).
- Toute session a une durée maximale (`RMM_RELAY_MAX_SESSION_MINUTES`, 8 h par défaut) et une session
  terminal ou bureau sans saisie est fermée après `RMM_RELAY_IDLE_MINUTES` (1 h par défaut). Ces deux
  valeurs par défaut sont **provisoires**, à valider par le commanditaire.

**Fenêtre résiduelle d'une session interactive.** Après un retrait, une rétrogradation, un
bannissement ou une révocation de session : comme pour les requêtes, **5 min 10 s au plus** (le jeton
tenu au moment du changement, plus la tolérance), au lieu d'une durée sans limite. Un changement
d'organisation active dans un autre onglet ferme aussi la jambe au renouvellement suivant (le jeton
neuf porte l'autre organisation). Le spectateur interne d'un agent IA (ADR 0022) n'a pas d'autorisation
à échéance : son accès est gouverné par le serveur MCP ; il reste soumis à la durée maximale et à
l'inactivité de la session.

