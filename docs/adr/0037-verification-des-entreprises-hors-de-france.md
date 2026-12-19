# ADR 0037 — Onboarding : vérifier une entreprise hors de France

- **Statut :** proposée (issue #263), à accepter à la relecture de la PR. Décisions du 19/12 et points encore
  ouverts au § 6.
- **Date :** 19 décembre 2026
- **Issue :** #263. Prolonge l'ADR 0036 (#253, onboarding d'une structure par SIREN/SIRET).
- **Points du CDC :** §7.5 et C3 (cloisonnement), S8 (audit), S11 (secrets), R1 (RGPD).

## Contexte

L'onboarding de #253 ne sait vérifier qu'une entreprise française (SIREN/SIRET, API Recherche d'entreprises).
Killian (19/12) demande de pouvoir vérifier une entreprise **hors de France** : Union européenne, Royaume-Uni,
États-Unis et autres pays. Contraintes posées dans l'issue : parcours France inchangé, aucune clé en dur,
fournisseur éteint tant que sa clé n'est pas configurée, adresses publiques dérivées de l'URL de base, pas
d'activation en production sans accord écrit de Killian.

## Sources par zone (pages officielles lues le 19/12/2026)

Ce que les pages lues ne disent pas est marqué **non vérifié** : à confirmer en recette avant toute
activation. Les pages FAQ et techniques de VIES sont rendues en JavaScript et n'ont pas pu être lues ; le
schéma `companyProfile` de Companies House n'a pas pu être résolu.

| Zone | Source | Ce qu'elle prouve | Coût, accès | Conditions et limites |
|---|---|---|---|---|
| France | API Recherche d'entreprises (DINUM) | immatriculation, activité, adresse | gratuite, sans clé | inchangé (ADR 0036) |
| UE (26 États hors France) | **VIES**, API REST de la Commission européenne, `POST https://ec.europa.eu/taxation_customs/vies/rest-api/check-vat-number` ([spec Swagger](https://ec.europa.eu/assets/taxud/vow-information/swagger_publicVAT.yaml), [`check-status`](https://ec.europa.eu/taxation_customs/vies/rest-api/check-status)) | qu'un **numéro de TVA intracommunautaire** est valide (`valid`), avec `name` et `address` | vérifié : URL, corps, réponse, `EL` (Grèce) et `XI` (Irlande du Nord) dans `check-status`, Royaume-Uni absent. **Non vérifié** : gratuité et absence de clé (aucune clé dans la spec), quotas | pas une preuve d'immatriculation : une entreprise sans activité intracommunautaire peut ne pas avoir de numéro valide. **Non vérifié** : États qui ne publient ni nom ni adresse, codes d'erreur (`INVALID_INPUT`, `MS_UNAVAILABLE`…), conditions d'usage automatisé |
| Royaume-Uni | **Companies House**, Public Data API, `GET https://api.company-information.service.gov.uk/company/{numéro}` ([profil](https://developer-specs.company-information.service.gov.uk/companies-house-public-data-api/reference/company-profile/company-profile)) | immatriculation, statut, siège | **clé d'API** (HTTP Basic, la clé en nom d'utilisateur, mot de passe vide, [authentification](https://developer.company-information.service.gov.uk/authentication)). **Non vérifié** : gratuité | 600 requêtes par 5 minutes et par application, puis 429 ; bannissement possible en cas d'abus ([limites](https://developer-specs.company-information.service.gov.uk/guides/rateLimiting)). Valeurs de `company_status` vérifiées ([constants.yml](https://github.com/companieshouse/api-enumerations/blob/master/constants.yml) : `active`, `dissolved`, `liquidation`, `closed`, `converted-closed`, `removed`…). **Non vérifié** : noms des champs du profil (`company_name`, `registered_office_address`…), format du numéro (8 caractères, préfixes `SC`, `NI`, `OC`) ; ce format ne bloque jamais une déclaration |
| États-Unis | pas de registre fédéral : immatriculation par État (Secretary of State). L'EIN n'est pas vérifiable publiquement : l'IRS ne le confirme qu'à son titulaire (lettre 147C, CP575, [IRS](https://www.irs.gov/businesses/small-businesses-self-employed/employer-id-numbers)) | — | — | **vérification manuelle** par l'administrateur (décision du 19/12) |
| Autres pays | — | — | — | **vérification manuelle** par l'administrateur (décision du 19/12) |

### Option écartée : agrégateur payant

OpenCorporates (`GET /v0.4/companies/{juridiction}/{numéro}`, [API](https://api.opencorporates.com/documentation/API-Reference))
couvre plus de 140 juridictions, dont les États américains, mais il est payant pour un usage commercial
([tarifs](https://opencorporates.com/plug-in-our-data/) : à partir de 2 250 £/an pour 500 appels/mois) et ses
données sont sous licence ODbL. **Écarté le 19/12/2026 par Killian** (« vérif manuelle, je ne veux aucun
frais ») : aucun fournisseur payant ; États-Unis et autres pays passent par la déclaration et la vérification
manuelle. Aucun code ne le prévoit.

## Parcours

1. **Pays de la structure.** Premier champ de l'étape « Structure », France par défaut. La France garde
   exactement le parcours de #253 : même saisie SIREN/SIRET, mêmes appels, mêmes réponses (`POST
   /api/console/onboarding { number, locale }` sans pays = France).
2. **Identifiant selon le pays.** UE : numéro de TVA intracommunautaire (préfixe pays facultatif, `EL` pour la
   Grèce) ; Royaume-Uni : numéro Companies House (8 caractères, `SC…`, `NI…`, `OC…`) ; ailleurs : numéro
   d'immatriculation libre (lettres, chiffres, `/ . -`). En déclaration, un numéro qui n'a pas la forme du
   pays est accepté comme numéro d'immatriculation (entreprise sans TVA, numéro britannique d'une forme non
   prévue) : il n'est pas vérifié automatiquement (`other_id`). Les départements d'outre-mer (Guadeloupe,
   Martinique, Guyane, La Réunion, Mayotte) suivent le parcours de la France et sont absents de la liste ; les
   collectivités d'outre-mer y restent (couverture SIRENE non vérifiée ; une structure qui a un SIREN choisit
   « France »).
3. **Vérification automatique** quand le fournisseur du pays est configuré (VIES pour l'UE, Companies House
   pour le Royaume-Uni) : la fiche est relue par le serveur, comme pour la France. Statut **vérifiée
   automatiquement**.
4. **Déclaration** sinon : fournisseur éteint, injoignable, numéro inconnu du fournisseur (cas courant dans
   VIES), réponse sans nom (VIES), ou pays sans fournisseur (États-Unis et autres). La structure saisit sa
   raison sociale et son adresse. Statut **déclarée, à vérifier** ; la raison du repli est gardée
   (`autoCheck` : `disabled`, `unavailable`, `not_found`, `no_name`, `none`, `other_id`). Un numéro refusé ou
   inconnu du fournisseur se déclare ; seule une entreprise que le registre dit **fermée** (Companies House :
   `dissolved`, `closed`, `converted-closed`, `removed`) est refusée, sans déclaration possible.
5. **Revue par l'administrateur de l'instance** (`/server/onboarding-reviews`, rôle global `admin`) :
   approuver (**vérifiée par un administrateur**) ou refuser (**refusée**, avec un motif montré à la
   structure). Session d'usurpation refusée ; un administrateur ne revoit pas sa propre déclaration
   (séparation des rôles). Chaque décision est auditée.
6. **Usage puis contrat**, comme pour la France. Le contrat n'est envoyé qu'à une structure **vérifiée**
   (automatiquement ou par un administrateur). Pour une structure hors de France, l'envoi est en plus fermé
   par le drapeau `RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED`, **éteint par défaut** : le contrat (droit
   applicable, juridiction, signataire hors de France) n'est pas tranché (§ 6). Drapeau éteint, l'écran dit
   que la structure est vérifiée et que le contrat lui sera proposé plus tard ; rien n'est facturé. Un tel
   brouillon reste `draft` : sans activité, il est supprimé au bout de 90 jours (ADR 0036, § 7), revue comprise.

Statuts affichés à la structure : vérifiée automatiquement, vérifiée par un administrateur, déclarée à
vérifier, refusée (motif). Une structure refusée recommence avec une autre saisie ; l'onboarding refusé reste
un brouillon, supprimé au bout de 90 jours comme les autres (ADR 0036, § 7).

## Décision technique

- **Données** (migration additive, colonnes facultatives ajoutées à `structureOnboarding`) : `country`
  (ISO 3166-1 alpha-2 ; vide = France, lignes de #253), `companyIdKind` (`vat`, `gb_company`,
  `registration`), `companyId`, `verification` (`verified`, `pending_review`, `rejected` ; vide = vérifiée,
  lignes de #253), `verificationSource` (`vies`, `companies_house`, `declared`), `reviewedBy`, `reviewedAt`,
  `reviewNote`. `siren` reste obligatoire (la migration de Better Auth n'enlève pas un `NOT NULL`) : il vaut
  la chaîne vide hors de France. L'archive du contrat (`structureContractArchive`) gagne `country` et
  `companyId`. `metadata.rmm` de l'organisation créée gagne `country` et `companyId` hors de France.
- **Fournisseurs** (`server/lib/onboarding/foreign-registry.ts`), écrits pour PALMI d'après la documentation
  publique, sans code repris : même forme que le registre français (cache court par pays et numéro, 429 avec
  `Retry-After`, délai d'attente). Pays validé contre une liste fermée (ISO 3166-1 alpha-2, 249 codes) ; liste des
  États de l'UE figée dans `shared/foreign-company.ts`.
- **Configuration** (`server/lib/onboarding/config.ts`), chaque fournisseur éteint par défaut :
  - `RMM_COMPANY_VIES_ENABLED=true` : VIES n'a pas de clé, il lui faut donc un drapeau explicite.
    `RMM_COMPANY_VIES_URL` facultatif, `https://` exigé.
  - `RMM_COMPANY_UK_API_KEY` : Companies House allumé seulement avec sa clé. `RMM_COMPANY_UK_URL` facultatif.
  - `RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED=true` : envoi du contrat hors de France.
  - La clé n'apparaît dans aucun message d'erreur ni journal ; aucune n'est en dur.
  - Comme `RMM_ESIGN_OPENAPI_ENABLED` (ADR 0036, décision 8), ces variables ne sont pas transmises par
    `deploy/compose` : ajout à faire à l'activation.
  - Aucune nouvelle adresse publique : la console n'expose rien de plus, et les URL déjà dérivées de
    `BETTER_AUTH_URL` (ADR 0036) sont inchangées.
- **Routes** :
  - `GET /api/console/onboarding` dit en plus quels fournisseurs sont actifs et si le contrat hors France
    l'est (`foreign: { vies, companiesHouse, contract }`), pour que l'écran propose la bonne saisie.
  - `POST /api/console/onboarding/lookup { country, number }` et `POST /api/console/onboarding { country,
    number, locale }` (vérification automatique) ou `{ country, declared: { name, number, address,
    postalCode, city }, locale }` (déclaration).
  - `GET /api/console/onboarding-reviews` et `POST /api/console/onboarding-reviews/:id { decision, note }` :
    administrateur de l'instance seulement (401 sans session, 403 sinon).
- **Cloisonnement** : les onboardings restent filtrés par `userId` ; la revue est le seul accès d'un compte à
  l'onboarding d'un autre, réservée au rôle global `admin`, et ne rend que la fiche déclarée (ni contrat, ni
  signataire). Le test C3 couvre les deux nouvelles routes.
- **Audit** (journal de l'instance) : `onboarding.start` porte le pays, la source et la vérification ;
  `onboarding.review` porte la décision, le motif et l'administrateur.
- **Pièce justificative** (extrait d'immatriculation) : **non faite en v1**. L'administrateur demande la pièce
  par e-mail à l'adresse du compte. Un téléversement serait une nouvelle donnée conservée (taille, type,
  durée, règle de conservation) : écarté par défaut le 19/12, réversible (§ 6, point 3).

## Test réel

- Unitaires : normalisation et contrôle des identifiants par pays, réponses VIES (valide avec et sans nom,
  invalide, erreur de service) et Companies House (active, dissoute, 404, 429, clé absente des erreurs),
  configuration (drapeaux, clés, URL en `https`), contrat avec un identifiant étranger.
- Intégration (PostgreSQL et Better Auth réels, fournisseurs simulés) : France inchangée ; UE vérifiée par
  VIES ; déclaration puis approbation et refus ; contrat refusé avant vérification et drapeau éteint ;
  revue interdite à un non-administrateur et à l'auteur de la déclaration.
- C3 : l'utilisateur de A ne lit ni ne décide la revue de l'onboarding de B ; un non-administrateur reçoit 403.
- **Non fait** : appels réels à VIES et à Companies House (aucune clé dans la CI, aucun appel externe dans les
  tests). À faire en recette avec une clé Companies House de test et VIES allumé.

## 6. Décisions du commanditaire et points ouverts

Décisions de Killian (19/12/2026) :

1. **Aucun fournisseur payant** (« vérif manuelle, je ne veux aucun frais ») : États-Unis et autres pays =
   déclaration puis vérification manuelle par l'administrateur de l'instance. OpenCorporates est écarté.
2. **Contrat pour un signataire hors de France** : transmis à Maître Moussa (droit applicable, juridiction,
   langue qui fait foi, TVA et autoliquidation dans l'UE, valeur de la signature électronique simple dans le
   pays du signataire). D'ici sa réponse, `RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED` reste éteint.

Choix par défaut du 19/12/2026 (réversibles) :

3. **Pas de pièce justificative téléversée** : moins de données à conserver. L'administrateur demande un
   extrait du registre par e-mail au déclarant.
4. **La revue reste à l'administrateur de l'instance** (rôle global `admin`), sans rôle dédié.
5. **VIES et Companies House restent éteints** : toute structure hors de France se déclare et est vérifiée à la
   main tant qu'ils ne sont pas allumés.

Point en attente : **avis de Maître Moussa** sur le contrat hors de France (relecture demandée le 19/12, aucun
avis reçu à la date de cette PR). Le contrat reste fermé hors de France d'ici là.

## 7. Reste à activer (aucune activation dans cette PR)

1. L'onboarding lui-même : `RMM_ESIGN_OPENAPI_ENABLED` et les clés Openapi (ADR 0036).
2. Contrat hors de France : après l'avis de Maître Moussa et un texte validé, `RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED=true`.
3. VIES (`RMM_COMPANY_VIES_ENABLED=true`) : après confirmation de ses conditions d'usage et une recette réelle
   (codes d'erreur, États sans nom ni adresse).
4. Companies House (`RMM_COMPANY_UK_API_KEY`) : après création d'un compte développeur et une recette réelle
   (champs du profil, format du numéro).
5. Variables à ajouter au service `console` de `deploy/compose` le jour de chaque activation.
