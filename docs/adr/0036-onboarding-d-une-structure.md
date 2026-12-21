# ADR 0036 — Onboarding d'une structure : SIREN/SIRET, usage et contrat signé par Openapi

- **Statut :** proposée (issue #253), à accepter à la relecture de la PR. Les points ouverts sont listés au § 7.
- **Date :** 18 décembre 2026
- **Issue :** #253. Liens : #250 et ADR 0035 (proposée, PR #252), ADR 0034 (conservation), ADR 0011 (journal
  de l'instance)
- **Points du CDC :** §7.5 et C3 (cloisonnement), S8 (audit), S11 (secrets), R1 (RGPD), §11.2 (organisations)

## Contexte

Demande de Killian (canal Palmi, 18/12/2026) : prévoir l'onboarding d'une structure. Le parcours vérifie le
SIREN ou le SIRET, la structure déclare l'usage qu'elle fera du service (son propre parc, ou le parc de
clients), puis elle signe le contrat avec Openapi.

Décision du 18/12 (dernier commentaire de #253) : **aucune dépendance aux paquets `@aidalinfo/*` de
powerpackages**. Ces paquets sont privés et sans licence, alors que PALMI est public sous AGPL. On réécrit
une version minimale dans le dépôt :

- API Recherche d'entreprises, gratuite ;
- adaptateur Openapi eSignature en appels HTTP directs ;
- PDF produit par une bibliothèque libre.

Powerpackages (auteur Pulse myIT) a été **lu** pour comprendre les deux API :

- `company-registry-fr` pour la forme des réponses de recherche-entreprises ;
- `platform-esign-adapters-openapi` pour la recette du bac à sable du 2026-10-23 (enveloppe `{ data }`,
  création facturée, callbacks non signés, documents supprimés à trois mois).

Aucun code n'en est repris.

## Options

| Sujet | Options | Retenue |
|---|---|---|
| Registre | Pappers (payant), INPI/RNE (compte), **recherche-entreprises.api.gouv.fr** (gratuite, sans clé) | API gouv |
| Signature | Paquets powerpackages (licence), **adaptateur maison derrière un port `ESignProvider`** | port + Openapi SES par code à usage unique envoyé par e-mail ; adaptateur factice pour les tests |
| PDF | Générateur maison (polices, encodage, retours à la ligne à réécrire), **pdf-lib** (MIT, sans dépendance native) | pdf-lib |
| Moment de création de l'organisation | Dès le début, « en attente » ; **après la signature** | après la signature : une organisation en attente serait active de fait (organisation active de la session, `org_id` du JWT, rmm-server la sert) |
| Stockage | Tables SQL écrites à la main ; **plugin « schéma seul » de Better Auth** (comme la facturation) | plugin : migration additive par `getMigrations`, idempotente |
| Suivi de la signature | Callback seul ; interrogation seule ; **les deux, avec relecture** | le callback ne fait que désigner la demande ; l'état est toujours relu par `GET /signatures/{id}/detail` |

## Décision

1. **Table `structureOnboarding`** (schéma `auth`, `server/lib/onboarding/schema.ts`). Elle appartient à un
   utilisateur. Chaque lecture et chaque écriture la filtre par `userId` ; le test C3
   (`c3-console.spec.ts`) le vérifie pour chaque route.
2. **Machine d'état** (`server/lib/onboarding/service.ts`) :
   `draft → sending → signing → completing → completed`, ou `declined` / `failed`.
   - `sending` est réservé **avant** l'appel à Openapi, qui facture la demande dès sa création : un double
     clic ne crée jamais deux demandes, et le POST n'est jamais rejoué.
   - `completing` est pris par une seule requête SQL : un callback et une interrogation simultanés
     n'activent la structure qu'une fois.
   - L'organisation se retrouve par un slug dérivé de l'onboarding. Une reprise après une panne ne la
     crée donc pas deux fois.
3. **Organisation** créée par `auth.api.createOrganization` (même chemin que la CLI) :
   - le propriétaire est l'utilisateur qui a mené l'onboarding ;
   - `metadata.rmm = { kind: 'client', usage: 'internal' | 'msp', onboarding, siren }` ;
   - l'usage n'est **jamais** écrit dans `kind`, parce que `kind: internal` désigne l'organisation gratuite
     de l'instance (`billing.ts`).
4. **Preuves** : le contrat envoyé, le PDF signé et la piste d'audit d'Openapi sont gardés avec leur SHA-256,
   ainsi que la version du modèle (`CONTRACT_TEMPLATE_VERSION`). Openapi supprime le document signé trois
   mois après la signature.
5. **Audit** :
   - au journal de l'instance : `onboarding.start`, `onboarding.usage`, `onboarding.contract.send`,
     `onboarding.contract.signed`, `onboarding.contract.declined`, `onboarding.contract.failed` ;
   - au journal de l'organisation créée : `onboarding.organization.activated` ;
   - en cas d'échec d'envoi, `uncertain: true` signale qu'une demande a peut-être été créée, donc facturée.
6. **Configuration** (`server/lib/onboarding/config.ts`), tout ou rien :
   - `RMM_ESIGN_OPENAPI_URL` et `RMM_ESIGN_OPENAPI_TOKEN` vont ensemble ;
   - `RMM_ESIGN_OPENAPI_CALLBACK_SECRET` est facultatif ;
   - `RMM_ESIGN_FAKE` n'est accepté qu'hors production (développement, aperçu : le contrat y est « signé »
     de lui-même 15 secondes après l'envoi, sans page de signature) ;
   - `RMM_COMPANY_REGISTRY_URL` est facultatif ;
   - sans prestataire, les routes répondent 404.

   Les adresses passées au prestataire sont dérivées de `BETTER_AUTH_URL` (`/onboarding`,
   `/api/public/esign/openapi`). Le callback n'est demandé que si la console est en HTTPS.
7. **Conservation** (`AUTH_TABLE_FATES` : `organization`) :
   - la ligne est supprimée avec l'organisation résiliée (J+30, ADR 0034) ou avec le compte ;
   - un onboarding qui n'a jamais abouti (`draft`, `declined`, `failed`) est supprimé après 90 jours sans
     activité (`ONBOARDING_ABANDONED_DAYS`, `runConsoleRetention`).

## Décisions du 19/12/2026 (Killian, canal Palmi)

Ces quatre décisions amendent la décision ci-dessus ; elles réduisent les points ouverts 3 et 5.

8. **Openapi désactivé par défaut.** « Oui ça peut être merge mais disabled le temps qu'on a pas branché les
   clés d'API. » Un drapeau explicite, `RMM_ESIGN_OPENAPI_ENABLED`, absent donc éteint par défaut. Éteint, ou
   allumé sans URL ni jeton : aucun prestataire n'est construit (donc aucun appel Openapi), les routes
   répondent 404, la liste dit `enabled: false` avec une raison (`disabled` ou `keys_missing`) et l'écran affiche
   « signature électronique pas encore disponible ». Une configuration Openapi incohérente n'empêche pas le
   démarrage tant que le drapeau est éteint. Le mode factice (`RMM_ESIGN_FAKE`, hors production) est
   indépendant du drapeau. Le service `console` de `deploy/compose` ne transmet pas le drapeau : ajout à faire à
   l'activation.
9. **Annulation puis renvoi au bon signataire.** État `cancelling` (`signing → cancelling → draft`), pris par un
   seul `update`. Le port `ESignProvider` gagne `cancelRequest`, qui ne rend la main que si l'état RELU est
   `CANCELLED` ; sinon la demande reste `signing` (rien n'est perdu, et si le signataire a signé entre-temps la
   relecture poursuit l'activation). Le renvoi n'est possible qu'après confirmation (pas de double facturation
   involontaire), borné à 3 annulations par onboarding (`esignCancelCount`, une colonne ajoutée à la table de
   l'onboarding), et audité (`onboarding.contract.cancel`, avec l'identifiant de la demande annulée). Le
   callback tardif d'une demande annulée est ignoré. **Hypothèse non vérifiée** : l'opération `DELETE
   /signatures/{id}` d'Openapi (introuvable dans la documentation consultée) ; son absence (404, 405, 501) donne
   `CANCEL_UNSUPPORTED` sans rien modifier.
10. **Conservation du contrat signé : 5 ans après la fin du contrat.** Nouvelle table `structureContractArchive`
    (migration additive), copie du PDF signé, de la piste d'audit et des empreintes, prise à l'activation, sans
    clé étrangère. Sort `archive` dans `AUTH_TABLE_FATES` : exclue de la suppression de l'organisation à J+30
    (`purgeOrganizationAccounts`). La fin de conservation `retainUntil` (résiliation + 5 ans) est posée par le passage
    qui supprime l'organisation, puis la purge de la console supprime l'archive échue. Accès restreint : aucune
    route ne la sert, l'opérateur la lit en base. Ceci remplace le point 7 pour le contrat signé (la ligne
    `structureOnboarding` reste supprimée avec l'organisation).
11. **Filtrage réseau du callback.** `RMM_ESIGN_OPENAPI_CALLBACK_CIDRS` (adresses ou CIDR) : renseignée, tout
    appel venant d'ailleurs est refusé en 403 avant la lecture du secret, EN PLUS de la vérification du secret et de
    la relecture de l'état. Vide (défaut) : signature d'en-tête et interrogation de repli seules. **Openapi ne
    semble pas publier de liste d'adresses** (non vérifié) : la liste est donc vide tant que le support d'Openapi ne
    l'a pas fournie.

## Test réel

- Tests unitaires (`tests/unit/onboarding.spec.ts`) :
  - clé de Luhn, avec l'exception INSEE de La Poste ;
  - réponses de l'API gouv : entreprise cessée, établissement fermé, diffusion partielle, 429 avec
    `Retry-After`, cache ;
  - corps exact envoyé à `POST /EU-SES` ;
  - aucune reprise du POST, reprises des lectures ;
  - jeton absent des erreurs ;
  - secret de callback comparé en temps constant ;
  - PDF en FR et en EN, champ de signature dans la page, caractères hors WinAnsi ;
  - configuration.
- Tests d'intégration sur PostgreSQL et Better Auth réels (`tests/integration/onboarding.spec.ts`) :
  - parcours complet, double clic, callback et interrogation simultanés, refus, panne à l'envoi ;
  - compte non vérifié, onboarding désactivé, purge des onboardings abandonnés.
- Décisions du 19/12 : configuration (drapeau, clés, liste d'IP), contre-épreuve sur un espion réseau
  (`tests/unit` et `tests/integration/onboarding.spec.ts`), annulation (confirmée, signée entre-temps, panne,
  non prise en charge, limite, état interrompu), archive à l'activation et sa survie à la purge de
  l'organisation puis son expiration à 5 ans (`conservation.spec.ts`), callback filtré par adresse,
  écran désactivé et annulation (`tests/component/onboarding.spec.ts`).
- C3 (`c3-console.spec.ts`) : l'utilisateur de A ne lit, ne modifie, n'envoie ni ne télécharge l'onboarding
  de B, et un callback sans le bon secret est refusé.
- **Non fait :** annulation d'une demande dans le bac à sable Openapi (opération à confirmer) ; liste des
  adresses d'Openapi pour les callbacks (à demander à leur support) ; parcours dans le bac à sable Openapi avec un vrai signataire. C'est à faire en recette avec
  un jeton de bac à sable : voir `docs/exploitation/onboarding.md`.

## 7. Points ouverts (au commanditaire)

1. **Texte du contrat.** Le modèle est un BROUILLON, marqué sur chaque page. Le texte final viendra de
   Maître Moussa. **Ne pas configurer Openapi en production avant** : chaque demande est facturée, et un
   brouillon signé n'a pas de valeur.
2. **Espace prestataire (MSP).** L'usage `msp` est enregistré, mais une seule organisation est créée.
   Plusieurs organisations clientes par compte relèvent de l'ADR 0035 (#250, #252), qui n'est pas acceptée.
3. **Callback et listes d'IP.** *(Partiellement tranché le 19/12 : décision 11, liste configurable.)*
   `/api/public/esign/openapi` n'est **pas** exempté des listes d'IP. Une
   instance qui restreint la console par IP ne reçoit pas les callbacks d'Openapi : l'état est alors relu
   par interrogation, à l'ouverture et pendant l'affichage de la page. Toute exemption est à décider, comme
   celle du webhook Stripe.
4. **Qui peut lancer un onboarding.** Tout compte connecté à l'adresse vérifiée, hors usurpation. Il y a un
   seul onboarding en cours par compte, et 30 recherches au registre par 10 minutes (aperçu et ouverture
   confondus, issue #304). Depuis le 21/12/2026 (issue #297), au plus 6 demandes de signature par compte et
   50 pour l'instance sur 24 heures glissantes, quel que soit le nombre d'onboardings : la borne de 3
   annulations, portée par la ligne, ne suffisait pas (un nouvel onboarding la remplace). Le nombre
   d'onboardings aboutis par compte n'est pas borné (l'écran propose « Ajouter une autre structure ») : à
   trancher avec l'ADR 0035. L'inscription libre reste celle de l'ADR 0035.
5. **Conservation du contrat signé.** *Tranché le 19/12 : 5 ans après la fin du contrat (décision 10).* Reste à
   valider avec la relecture juridique : la base légale et la durée, la mention dans les pages de confidentialité
   (hors de cette PR), et l'accès restreint (lecture par l'opérateur, en base).
