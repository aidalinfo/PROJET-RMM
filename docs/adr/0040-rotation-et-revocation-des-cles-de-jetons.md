# ADR 0040 — Clés de signature des jetons : âge maximal, rotation et révocation d'urgence

- **Statut :** acceptée (choix du commanditaire, issue #69)
- **Date :** 24 décembre 2026
- **Points du CDC :** §4.6.2, §7.3 (E3), S11 ; prolonge l'ADR 0002 (jeton Better Auth) et l'ADR 0018 (MCP)
- **Hors sujet :** identités Ed25519 et certificats du plan agent (issue #70)

## Contexte

La console (Better Auth 1.7.28, plugin `jwt`) signe deux sortes de jetons de 5 minutes avec les mêmes clés
Ed25519 : ceux de l'API et les jetons d'accès OAuth du serveur MCP. `rmm-server` les vérifie contre le
JWKS de la console, gardé en cache (300 s), avec un cache par destinataire (API, MCP). Trois points
n'étaient pas fixés : combien de temps une clé connue sert quand le JWKS n'est plus lisible, quand une
clé est remplacée, et comment la révoquer sans attendre. S'y ajoute la durée de vie des jetons : fixée à
l'émission, elle doit aussi l'être à la vérification, car une clé volée signe la durée qu'elle veut.

Ce que fait Better Auth 1.7.28, lu dans le paquet publié (`dist/plugins/jwt`) :

- sans `rotationInterval`, une clé n'a pas d'échéance ; et une clé **sans** échéance reste valable pour
  toujours, même si la rotation est activée ensuite (`adapter.mjs`) ;
- avec `rotationInterval`, la clé suivante est créée par le premier jeton signé après l'échéance
  (`sign.mjs`), sans publication anticipée ; l'ancienne reste publiée pendant `gracePeriod`, 30 jours par
  défaut (`index.mjs`) ;
- la clé privée est chiffrée en base avec `BETTER_AUTH_SECRET` (`utils.mjs`).

Une console en panne n'émet plus de jeton, et ceux déjà émis expirent en 5 minutes : garder longtemps des
clés anciennes ne rend presque aucun service, mais retarde la prise d'effet d'un retrait.

## Options

**Âge maximal des clés en fonctionnement dégradé** : 15 min ; 1 h ; aucun (refus dès la fin du cycle).
**Rotation** : automatique, 90 jours et 1 jour de recouvrement ; manuelle ; automatique avec les 30 jours
de recouvrement par défaut. **Révocation d'urgence** : `SIGHUP` ; redémarrage de `rmm-server`, qui coupe
aussi les agents et le relais ; attente de la fin du cache.

## Décision

1. **15 minutes au plus sans relecture réussie.** L'âge des clés se compte depuis le dernier
   rafraîchissement **réussi** ; un échec ne le remet pas à zéro. Au-delà : `503 auth_unavailable`, et non
   401, car le jeton n'est pas en cause. Réglable par `RMM_CONSOLE_JWKS_MAX_STALE_SECS`, de 300 à 3600.
2. **Rotation automatique tous les 90 jours, ancienne clé publiée 1 jour de plus.** `db:migrate` donne une
   échéance aux clés qui n'en ont pas : sa création plus 90 jours, et au moins une heure après la
   migration, pour que l'ancienne console, encore en marche, ne crée pas une clé sans échéance.
3. **Révocation d'urgence par `SIGHUP`.** La clé est supprimée de la table `jwks`, puis le signal vide tous
   les caches du processus et les fait relire. Un téléchargement commencé avant le signal est jeté. Si la
   relecture échoue, l'accès reste fermé : aucun repli sur les clés d'avant. Aucun point d'entrée HTTP :
   la révocation ne dépend pas de la clé compromise.
4. **`BETTER_AUTH_SECRET` : procédure seulement**, sans outil de rechiffrement.
5. **Interrogation de la console bornée** : un seul téléchargement à la fois, une nouvelle tentative au plus
   toutes les 10 s après un échec, un rafraîchissement forcé par un `kid` inconnu au plus toutes les 30 s.
   Pendant un téléchargement, une clé encore valable sert sans attendre.
6. **Durée de vie des jetons plafonnée à 300 s par le vérificateur**, pour l'API et le MCP (`exp` − `iat`).
   C'est exactement ce que signent les deux émetteurs, qui calculent `iat` et `exp` à partir du même
   instant : aucune marge à ajouter. `iat` devient obligatoire et ne peut dépasser l'heure du serveur de
   plus de 10 s, la tolérance déjà en place. Plafond fixé dans le code (`MAX_TOKEN_LIFETIME`), sans
   réglage : allonger les jetons de la console demande de le relever d'abord. Refus : 401.

## Test réel

- `crates/server-auth/src/verifier.rs` (horloge contrôlée) : rotation, recouvrement, retrait, redémarrage
  cache vide ; panne répétée, clé acceptée à 899 s et refusée à 900 s, rétablissement ; 200 `kid` inconnus
  simultanés ; corps JWKS invalides ; invalidation, y compris pendant une panne et pendant un
  téléchargement en cours. Durée de vie : 300 s acceptées, 301 s refusées, `iat` absent ou futur, pour les
  deux sortes de jetons (bornes exactes dans `mcp.rs`).
- `crates/server/tests/observabilite.rs` : vrai serveur et vrai agent, `SIGHUP` au processus, deux caches
  relus, agent resté connecté, délai mesuré. Terminal ouvert avec une clé volée puis révoquée :
  renouvellement refusé et session fermée ; sans renouvellement, fermée à l'échéance du jeton.
- `apps/console/tests/integration/jwks-rotation.spec.ts` : Better Auth réel sur PostgreSQL.
- `auth.spec.ts` et `mcp-oauth.spec.ts` (même dossier) : les jetons réellement émis durent 300 s.

## Conséquences

- **Bornes de prise d'effet d'un retrait** : quelques secondes avec `SIGHUP` ; 5 min sans signal ; 15 min
  sans signal et JWKS illisible.
- **Expirer une clé ne la révoque pas** : elle reste publiée un jour. Il faut la supprimer.
- **Ne jamais envoyer le signal par `docker kill` ni `docker compose kill`.** Docker marque alors le
  conteneur « arrêté à la main » (moby, `daemon/kill.go`), et `restart: unless-stopped` ne le relance plus
  après une panne. L'image n'ayant ni shell ni `kill`, le signal part de l'hôte, vers le PID du conteneur.
- **Une session de terminal, de bureau ou de fichiers ne survit pas à la révocation** : elle doit présenter
  un jeton neuf avant l'échéance du sien, et la clé révoquée n'en signe plus d'acceptable. Elle se ferme
  au plus 5 min 20 s après le signal (300 s, 10 s d'avance d'horloge admise, 10 s de tolérance). Le
  redémarrage coupe tout de suite.
- **Horloges** : si celle de la console avance de plus de 10 s sur celle de `rmm-server`, les jetons neufs
  sont refusés. Sans effet sur le déploiement Compose, où les deux partagent l'horloge de l'hôte.
- La nouvelle clé est prise au premier jeton qui la désigne, par un rafraîchissement forcé borné
  (décision 5), et au plus tard au cycle suivant.
- Plusieurs consoles partageant la même base partagent les clés. Chaque processus `rmm-server` a ses
  caches : le signal s'envoie à chacun. L'instance unique (N4) reste la seule configuration prise en charge.
