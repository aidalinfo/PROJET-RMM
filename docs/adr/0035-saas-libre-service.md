# ADR 0035 — PALMI Cloud en libre-service : inscription, organisation et abonnement par appareil

- **Statut :** proposée (spécification, aucun code ; points à trancher par le commanditaire au § 9)
- **Date :** 18 décembre 2026
- **Issue :** #250 ; reprend ou remplace #106 à #111 (§ 11) ; s'appuie sur #234 (ADR 0034)
- **Points du CDC :** N6 et §10.1 (modèle économique), §11.2 et §11.3 (organisations, facturation),
  lot 12, §7.5 et C3 (cloisonnement), S8 (audit), S11 (secrets), R1 (RGPD)
- **ADR liées :** 0011 (journal de l'instance), 0014 (changement d'offre), 0026 (fonctionnalités par
  organisation), 0031 (rôles PostgreSQL), 0034 (conservation et fin de contrat)

## Contexte

### Décision du commanditaire (Killian, canal Palmi, 18/12/2026)

PALMI Cloud est « juste une organisation en plus sur notre SaaS ». Il n'y a ni installation ni formation
payantes, et Pulse myIT ne passe pas de temps par client. Un client doit pouvoir s'abonner **même pour
10 machines, sans minimum**. Ce sont les seuls points décidés. Tout le reste de ce document est une
**proposition**.

### Ce qui existe sur `main` (`cb0d9a7`)

| Sujet | État | Où |
|---|---|---|
| Inscription | **Fermée** : sur invitation seulement (`SIGN_UP_REQUIRES_INVITATION`), ou par l'amorçage | `apps/console/server/lib/auth.ts` (crochet `/sign-up/email`) |
| Vérification de l'adresse | Exigée (`requireEmailVerification`) | `auth.ts` |
| Création d'organisation | Réservée à l'administrateur de l'instance (`allowUserToCreateOrganization`) ; aucune commande native de Better Auth (CDC §11.4) | `auth.ts`, CLI `console-admin` |
| Facturation | Plugin `@better-auth/stripe`, **par organisation**, offres forfaitaires ou **au membre** (`seatPriceId`, quantité = membres). Changement d'offre maison quand une offre au siège est en jeu (ADR 0014). Webhook idempotent, organisation interne jamais facturée | `billing.ts`, `config.ts` (`loadBillingConfig`), `docs/exploitation/facturation.md` |
| Règle N6 dans le code | `billing.ts` : « ce module ne fournit aucune vérification « abonné ? » […] et ne doit jamais en fournir ». `facturation.md` : « aucune limite (machines, membres, sessions…) n'est attachée à une offre » ; « un abonnement impayé […] se règle commercialement, pas par la console ». `loadBillingConfig` refuse tout champ inconnu, exprès pour empêcher une limite de machines | idem |
| Comptage des appareils | `MachinesRepo::count_machines` exclut `deleted_at` et `disabled_at`. Aucun relevé ni historique | `crates/server-core/src/repo/machines.rs` |
| Enrôlement | `enroll_agent_from` consomme le jeton puis insère la machine dans une transaction. Aucune limite par organisation | `crates/server-core/src/repo/enrollment.rs` |
| Quotas | **Globaux**, mêmes valeurs pour toutes les organisations : `RMM_RELAY_MAX_SESSIONS_PER_ORG` (32), `RMM_PACKAGES_QUOTA_BYTES` (50 Gio), `RMM_PACKAGES_MAX_BYTES`, `RMM_DEPLOY_MAX_CONCURRENT_PER_ORG`, `RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG`. Aucune valeur propre à une organisation | `docs/exploitation/serveur.md` |
| Anti-robot | ALTCHA auto-hébergé (`altcha.ts`), utilisé par `POST /api/public/lead` | `altcha.ts`, `lead.ts` |
| Fin de contrat | Résiliation **par l'opérateur** (`console-admin org end-contract`), fermeture immédiate, suppression à J+30 (`rmm.organization_contracts`), deux étapes : rmm-server pour le parc, puis la console pour les comptes. Facturation jamais purgée | ADR 0034, `docs/exploitation/conservation.md` |
| Rôles PostgreSQL | rmm-server n'a **aucun droit** sur le schéma `auth` (abonnements compris) ; la console écrit dans `rmm` (`rmm_console_data`) | ADR 0031 |
| Site public | Page Tarifs : SaaS « dès 1 appareil, sans minimum », prix progressif au-delà du 100e appareil, paiement annuel, prix fondateur pour les 50 premières organisations garanti 24 mois, devis au-delà de 500. « Le SaaS n'est pas encore ouvert. » | `apps/landing/tarifs/index.html` |

### Ce qui manque

Une inscription libre, une organisation créée sans opérateur, un abonnement calculé **par appareil**, et
un cycle de vie complet : essai, paiement, impayé, suspension, résiliation. Il manque aussi des limites
contre les abus, applicables tant que le paiement n'est pas confirmé.

## 1. Parcours cible (sans action de Pulse myIT)

1. **Page Tarifs** (site statique). Le bouton « Créer mon organisation » mène à `<console>/inscription`.
   L'adresse de la console est une constante de construction du site. Le site ne porte aucun prix calculé
   par la console (§ 8).
2. **Inscription** (`/inscription`, console). Champs : nom, adresse e-mail professionnelle, mot de passe,
   nom de l'organisation (société), pays. Trois consentements sont **cochés séparément**, rien n'est
   pré-coché :
   - CGU et CGV, obligatoire ;
   - politique de confidentialité et annexe RGPD (contrat de sous-traitance), obligatoire ;
   - nouvelles par e-mail, facultatif (liste Brevo existante, `lead.ts`).

   Le formulaire porte une **solution ALTCHA** (`altcha.ts`, défi à usage unique), vérifiée par le crochet
   `before` de `/sign-up/email`. Ce crochet n'accepte la requête sans invitation que si le libre-service
   est activé (§ 7).
3. **Vérification de l'adresse** : courriel existant (`verifyEmailMail`). Le lien est **dérivé de l'URL de
   base** de l'instance (`BETTER_AUTH_URL`), jamais écrit en dur. Tant que l'adresse n'est pas vérifiée,
   il n'y a ni organisation ni session.
   *Arrêté au lot L3 : aucun compte n'existe avant l'ouverture du lien. L'étape 2 ne demande que l'adresse et
   la preuve de travail, par une route propre (`POST /api/public/signup`) ; `/sign-up/email` reste réservé aux
   invitations. Le nom et le mot de passe sont choisis depuis le lien, par la personne qui l'a reçu.*
   - Le nom d'organisation saisi attend sur le compte, dans un champ additionnel du `user` ou une table
     dédiée, à arrêter au lot L3. *Arrêté au lot L3 : ni l'un ni l'autre. Le nom, le pays et les
     accords sont demandés à la personne connectée, sur l'écran de démarrage.*
   - Un compte **jamais vérifié** est supprimé après `RMM_SIGNUP_UNVERIFIED_DAYS` jours (7 proposés),
     avec ce qu'il attendait. Son sort entre dans `AUTH_TABLE_FATES` (ADR 0034) : sans cela,
     l'inscription libre laisserait s'accumuler des comptes et des adresses inutilisés. *Sans objet au
     lot L3 : ce compte n'existe pas. La demande en attente (`signupPending`) est supprimée à l'expiration du
     lien, 24 heures ; `RMM_SIGNUP_UNVERIFIED_DAYS` n'existe pas.*
4. **Création automatique de l'organisation**, au premier passage après la vérification. Le serveur
   l'exécute dans un crochet de vérification (`emailVerification.afterEmailVerification` ou équivalent :
   à confirmer au lot L3 ; *écarté : l'organisation naît d'une confirmation explicite de la personne connectée,
   qui donne ses accords à ce moment ; un compte n'en obtient qu'une*) :
   - organisation Better Auth au nom saisi, slug dérivé et dédoublonné, membre `owner`
     (`CREATOR_ROLE`) ;
   - `metadata.rmm.origin = self_service` ;
   - ligne `rmm.organization_billing` à l'état `trial` (§ 5) ;
   - groupe de machines par défaut ;
   - preuve des consentements (§ 4.4) ;
   - audit `organization.self_service_created` au journal de l'instance (ADR 0011).

   Le cloisonnement reste celui d'aujourd'hui (§7.5) : le libre-service ne crée aucun chemin d'accès
   nouveau.
5. **Premier appareil** : écran de démarrage (« Ajoutez votre premier appareil »). Il réutilise
   l'existant : jeton d'enrôlement, installeurs (ADR 0015), page publique de téléchargement et QR code
   Android (ADR 0027, 0028). L'écran se ferme dès que la première machine est enrôlée.
6. **Passage au payant** : depuis Paramètres › Facturation, Stripe Checkout (§ 2). Le paiement confirmé
   par le webhook fait passer l'organisation à `active` et lève les limites de l'essai (§ 4).

**Un compte, une organisation en essai.** Un utilisateur inscrit seul ne peut avoir **qu'une**
organisation en essai. Une organisation de plus (cas d'un MSP) se crée depuis la console, avec un
abonnement distinct par organisation (§11.3). Ce point est à trancher au § 9, Q6.

## 2. Abonnement par appareil

### 2.1 Unité facturée

**Appareil facturé** (reprise de la définition décidée dans #106) : une machine de l'organisation,
`deleted_at IS NULL AND disabled_at IS NULL`, tous OS confondus (Windows, macOS, Linux, Android). C'est
exactement `count_machines` sans `include_disabled`. Le client maîtrise sa facture en désactivant ou en
supprimant un appareil.

- Un appareil **muet** (sans connexion depuis N jours) est compté par défaut. Une exclusion est
  possible par la clé `RMM_BILLING_IDLE_EXCLUSION_DAYS`, vide par défaut (§ 9, Q4).
- Les appareils MDM sans agent (#101) ne sont pas comptés aujourd'hui. Le modèle de comptage doit
  pouvoir les inclure plus tard.

### 2.2 Grille : configuration seulement

**Aucun prix n'est écrit dans le code ni dans ce document comme décision.** La grille vit dans
Stripe : produits et prix, montants HT. La console ne connaît que des **identifiants de prix** et des
**paramètres**, lus au démarrage et validés strictement comme aujourd'hui (champ inconnu refusé) :

| Clé (nom indicatif) | Contenu |
|---|---|
| `RMM_BILLING_DEVICE_PRICES` | JSON : `monthly`, `annual` (identifiants de prix Stripe **progressifs**, `billing_scheme=tiered`, `tiers_mode=graduated`), `founderMonthly`, `founderAnnual` (facultatifs) |
| `RMM_BILLING_FOUNDER_SLOTS` | nombre d'organisations éligibles au prix fondateur (exemple publié : 50) |
| `RMM_BILLING_FOUNDER_MONTHS` | durée garantie du prix fondateur (exemple publié : 24) |
| `RMM_BILLING_QUOTE_THRESHOLD` | nombre d'appareils au-delà duquel l'équipe commerciale est prévenue (exemple publié : 500) |
| `RMM_BILLING_SALES_EMAIL` | destinataire des alertes commerciales |
| `RMM_TRIAL_DAYS`, `RMM_TRIAL_MAX_DEVICES`… | essai et limites (§ 4) |

Les **paliers** (les 100 premiers appareils à un prix, chacun des suivants à un autre) sont ceux du prix
progressif Stripe. La console **lit** les paliers des prix configurés (API Stripe, en cache) pour les
afficher et pour simuler la facture. Elle ne les recopie jamais. La grille publiée sur le site
(`tarifs/index.html`) sert d'exemple de configuration. La grille finale est validée par Killian.

### 2.3 Mécanique Stripe : options

**Option A — Compteur d'usage (Billing Meter), facturé à terme échu.** rmm-server envoie chaque jour le
nombre d'appareils, avec une agrégation `last` (Stripe propose `sum`, `count` et `last`).
- Pour : Stripe calcule tout ; aucune quantité à tenir à jour.
- Contre : la doc Stripe indique que l'essai **sans moyen de paiement ne prend pas en charge les lignes
  à l'usage** (`trial_settings.end_behavior`). Un compteur à intervalle annuel ne figure pas dans la doc
  lue, et l'annuel deviendrait un paiement en fin d'année, contraire au « paiement annuel » d'avance
  publié. L'agrégation `last` est contournable : on supprime des appareils la veille du relevé. La prise
  en charge des prix à l'usage par le plugin `@better-auth/stripe` 1.7.28 n'a pas été vérifiée (à faire
  au lot L5 si l'option A revenait).

**Option B — Quantité imposée par le serveur sur un prix progressif (proposée).** L'abonnement a **une
ligne** : prix progressif mensuel ou annuel, quantité = nombre d'appareils facturés.
- C'est le principe déjà en place pour les sièges (ADR 0014 : « quantité imposée par le serveur,
  jamais choisie par le client »). Seule la source change : les appareils remplacent les membres.
- Fonctionne avec l'essai sans moyen de paiement, avec l'annuel payé d'avance et avec le plugin
  (Checkout reçoit la ligne et sa quantité).
- **Hausse** : dès qu'un relevé quotidien dépasse la quantité de l'abonnement, la console la relève
  (`subscriptions.update`). Le client paie l'appareil ajouté pour le reste de la période. **Quand ce
  prorata est-il facturé ?**
  - En mensuel, `create_prorations` suffit : il part sur la facture du mois suivant.
  - En annuel, `create_prorations` reporterait le prorata jusqu'au renouvellement, soit jusqu'à un an
    plus tard.
  - Proposition : en annuel, regrouper les hausses du mois et les facturer une fois par mois (prorata
    facturé à part, ou `always_invoice` sur une mise à jour mensuelle groupée), pour éviter une facture
    par appareil ajouté.
  - À prouver au lot L5.
- **Baisse** : jamais en cours de période (pas d'avoir). Au renouvellement, la quantité est ramenée au
  nombre du jour. On facture ainsi le **pic au prorata** : impossible à contourner et prévisible.
- Mensuel et annuel suivent la même règle. En annuel, la hausse est facturée au prorata de l'année
  restante. Cela remplace la « tolérance et la montée automatique » de #110.

**Option C — Facture mensuelle calculée par la console** (lignes de facture ajoutées à la main). Écartée :
elle réécrit ce que Stripe fait, et l'essai et l'annuel restent à construire.

**Proposé : option B.** À prouver en environnement de test Stripe au lot L5, avant tout écran :
- prix progressif × quantité × prorata ;
- essai sans carte puis Checkout ;
- passage du mensuel à l'annuel ;
- échéancier du prix fondateur.

### 2.4 Mensuel, annuel, changement d'offre

- **Deux « offres »** seulement : mensuel et annuel, sur le même produit. Passer du mensuel à l'annuel
  prend effet immédiatement, au prorata. Passer de l'annuel au mensuel prend effet **au renouvellement**
  (*subscription schedule* Stripe). Le chemin maison de l'ADR 0014 refuse aujourd'hui
  `scheduleAtPeriodEnd` : il faut le lever pour ce cas.
- Les offres forfaitaires ou au membre actuelles (`RMM_BILLING_PLANS`, `seatPriceId`) n'ont aucun
  client en production : Stripe n'est pas configuré en prod. Proposition : les **retirer** au lot L5,
  plutôt que de maintenir deux modèles (§ 9, Q8).

### 2.5 Prix fondateur

- Attribué **à la première souscription payée**, tant que des places restent
  (`RMM_BILLING_FOUNDER_SLOTS`). La réservation est atomique en base (verrou consultatif ou compteur avec
  contrainte) pour que deux souscriptions simultanées ne prennent pas la même dernière place.
- Mise en œuvre : *subscription schedule* Stripe avec une première phase au prix fondateur pendant
  `RMM_BILLING_FOUNDER_MONTHS`, puis une phase au prix standard. La garantie est portée par Stripe, pas
  par une tâche de la console.
- La place est perdue à la résiliation : elle n'est pas rendue au compteur. Une réactivation repart au
  prix standard (§ 9, Q3).

### 2.6 Essai

- Proposition : **essai sans carte**, `RMM_TRIAL_DAYS` jours, borné par les limites de l'essai (§ 4).
  Sans essai (`RMM_TRIAL_DAYS=0`), l'organisation reste en `trial` sans échéance, avec les mêmes
  limites, jusqu'au premier paiement.
- Les CGV exigent que **rien ne soit facturé sans action du client** à la fin de l'essai. Il n'y a donc
  **pas de facture automatique** : sans moyen de paiement à l'échéance, l'organisation passe en
  `trial_expired` (§ 3). En Stripe : `missing_payment_method=cancel`, ou pas d'abonnement Stripe avant
  le Checkout. L'organisation reste accessible pour régler. Elle est résiliée automatiquement après
  `RMM_TRIAL_GRACE_DAYS` jours, puis supprimée à J+30 (ADR 0034).

### 2.7 Factures, moyens de paiement, TVA

- Stripe Billing émet les factures et les envoie par e-mail. Le portail client Stripe donne les
  factures, le moyen de paiement et l'adresse de facturation. Il est déjà ouvert depuis Paramètres ›
  Facturation.
- Checkout collecte l'adresse de facturation et le **numéro de TVA intracommunautaire**
  (`tax_id_collection`). La TVA est calculée par Stripe Tax ou par des taux fixes, à trancher avec la
  comptabilité (§ 8).
- Moyens de paiement : carte et prélèvement SEPA (configuration Stripe, sans code). Les factures sont
  des pièces comptables gardées dix ans **chez Stripe et en comptabilité**. La console ne les purge
  jamais (ADR 0034).

### 2.8 Au-delà du seuil de devis

Aucune coupure ni aucun refus d'enrôlement. Au premier relevé au-dessus de `RMM_BILLING_QUOTE_THRESHOLD`,
le propriétaire et `RMM_BILLING_SALES_EMAIL` reçoivent un courriel. Le prix progressif continue de
s'appliquer, son dernier palier étant ouvert, jusqu'à ce qu'un devis remplace le prix : opération
manuelle dans Stripe (§ 6). Le webhook rattache un prix sur mesure par une métadonnée `rmm_plan`, comme
le prévoyait #108.

## 3. Cycle de vie d'une organisation en libre-service

Ces états sont **nouveaux**. Ils se distinguent de la résiliation par l'opérateur de l'ADR 0034, qui
ferme l'organisation **immédiatement**.

```
trial ──(paiement confirmé)──▶ active ──(échec de paiement)──▶ past_due
  │                              ▲                                │
  │ échéance sans carte          │ (facture réglée)               │ mise en demeure + délai écoulé
  ▼                              │                                ▼
trial_expired ───────────────────┴──────(paiement)─────────── suspended
  │ RMM_TRIAL_GRACE_DAYS                                            │ RMM_DUNNING_TERMINATE_DAYS
  └──────────────▶ résiliée (organization_contracts, ADR 0034) ◀────┘
                     │ RMM_CONTRACT_PURGE_DAYS (30)
                     ▼
                   supprimée
```

| État | Console | Agents, tâches, relais | Limites (§ 4) | Sortie |
|---|---|---|---|---|
| `trial` | complète | normaux | essai | paiement → `active` ; échéance → `trial_expired` |
| `active` | complète | normaux | aucune propre à l'organisation | échec de paiement → `past_due` ; résiliation par le client → résiliée à la fin de la période payée |
| `past_due` | complète, bandeau au propriétaire | normaux | aucune | facture réglée → `active` ; délai → `suspended` |
| `trial_expired`, `suspended` | **réduite** : le propriétaire voit Facturation et l'export des données ; les autres membres voient un message | agents connectés, inventaire à jour ; **actions refusées** (prise en main, terminal, scripts, déploiements, fichiers), tâches planifiées suspendues | essai | paiement → `active` ; délai → résiliée |
| résiliée | fermée (`ORGANIZATION_CLOSED`, ADR 0034) | agents connectés, organisation fermée à ses membres | — | annulable par l'opérateur jusqu'à la purge |

- **Impayé** (proposition de calendrier, durées configurables) :
  - J0 : premier échec de paiement. Stripe relance (Smart Retries, jusqu'à 8 tentatives sur
    2 semaines) et prévient le client.
  - J+`RMM_DUNNING_NOTICE_DAYS` (7) : **mise en demeure** envoyée par courriel par la console, avec le
    délai de régularisation (texte relu par l'avocat), au propriétaire, auditée.
  - Délai `RMM_DUNNING_CURE_DAYS` (15) écoulé : `suspended`.
  - `RMM_DUNNING_TERMINATE_DAYS` (30) après la suspension : **résiliation automatique** (ligne
    `organization_contracts`, `ended_by = system:billing`), puis suppression à J+30 selon l'ADR 0034.
- **Le calendrier est tenu par la console, pas par Stripe.** Stripe relance jusqu'à 2 semaines, moins que
  7 + 15 jours. Si Stripe est réglé pour **annuler** l'abonnement à la fin des relances, l'organisation
  serait fermée avant la mise en demeure, ce que les CGV interdisent. Réglage Stripe exigé : fin des
  relances = abonnement `unpaid` ou laissé `past_due`, **jamais** `canceled` (§ 6). Le lot L5 vérifie ce
  réglage au démarrage s'il est lisible par l'API, sinon la procédure d'exploitation le documente.
- **Résiliation par le client** : depuis le portail Stripe, effective à la fin de la période payée.
  `customer.subscription.deleted` ne suffit **pas** à fermer une organisation : cet événement arrive
  aussi à la fin d'un essai, après des relances, ou quand l'opérateur remplace l'abonnement par un devis
  (§ 2.8). La fermeture n'est déclenchée que si la **cause** est une résiliation demandée par le client
  (`cancellation_details.reason = cancellation_requested`, ou une demande enregistrée par la console) et
  qu'aucun autre abonnement actif ne couvre l'organisation. Elle crée alors la ligne
  `organization_contracts` (`ended_by = system:stripe`). Toute autre cause est auditée et prévient
  l'opérateur, sans fermer. Un courriel rappelle l'export des données. Comme toute fermeture
  automatique, ce point dépend du § 9, Q2.
- **Export après la fermeture** : une organisation résiliée est fermée tout de suite (ADR 0034), alors
  que les CGV promettent l'export dans les 30 jours qui suivent la fin du contrat. Proposition : pendant
  les 30 jours, le propriétaire garde l'accès à l'**export** seul (liste des appareils en CSV), comme en
  `suspended`. Sinon, l'export reste une demande traitée par l'opérateur (§ 6).
- La **suspension** est réversible sans opérateur : le webhook `invoice.paid` rend l'état `active`.
  Elle ne supprime rien.
- Une **résiliation ou suppression déclenchée automatiquement**, sans opérateur, touche des données de
  production. C'est une décision explicite du commanditaire (§ 9, Q2). Sans cette décision, le lot L6
  s'arrête à `suspended` et prévient l'opérateur, qui résilie avec la CLI existante.

## 4. Sécurité et abus

### 4.1 Limites de l'essai

Les limites ne portent que sur des **quantités**, jamais sur des fonctions. Elles valent pour `trial`,
`trial_expired` et `suspended`, et pour aucun autre état :

| Clé (nom indicatif) | Effet | Où |
|---|---|---|
| `RMM_TRIAL_MAX_DEVICES` | appareils facturables au plus. Au-delà, l'enrôlement est **refusé** (`enrollment_limit`), audité, et l'écran invite à passer au payant | rmm-server, `enroll_agent_from` |
| `RMM_TRIAL_MAX_RELAY_SESSIONS` | sessions de relais simultanées (inférieur à `RMM_RELAY_MAX_SESSIONS_PER_ORG`) | rmm-server, relais |
| `RMM_TRIAL_PACKAGES_QUOTA_BYTES` | quota du dépôt de paquets | rmm-server, dépôt |
| `RMM_TRIAL_MAX_ENROLLMENT_TOKENS`, `RMM_TRIAL_MAX_INVITATIONS` | jetons d'enrôlement actifs, invitations en attente | rmm-server, console |

Une fois l'organisation `active`, ces limites disparaissent. Les quotas globaux actuels (`RMM_*_PER_ORG`)
continuent de s'appliquer, à toutes les organisations de la même façon : ils protègent l'instance, ils
ne dépendent pas d'une offre.

### 4.2 Anti-fraude et protection de l'instance

- **Robots** : ALTCHA à l'inscription, limitation existante de Better Auth sur `/sign-up/email`, plus un
  plafond par IP et par jour (`RMM_SIGNUP_MAX_PER_IP_PER_DAY`).
- **Adresses jetables** : liste de domaines refusés, en configuration, facultative. L'adresse doit être
  vérifiée avant toute organisation.
- **Disjoncteur de l'instance** :
  - `RMM_SIGNUP_MAX_TRIAL_ORGS` : organisations en essai simultanées sur l'instance. Au-delà,
    l'inscription répond « ouverture momentanément complète » et prévient l'opérateur.
  - `RMM_SIGNUP_MAX_PER_DAY` : inscriptions par jour.
  - *Arrêté au lot L3 : plafonds comptés sous verrou, sur un registre de 24 heures (`signupLedger`) ; une
    demande garde sa place d'essai une heure, et le plafond est contrôlé de nouveau à la création. Plafond
    commun des courriels demandés sans session vers une même adresse (`signup/mail-limit.ts`).*
  - Interrupteur `RMM_SIGNUP_MODE=invitation` : ferme le libre-service sans redéploiement de code.
- **Usage malveillant**. Un outil de prise en main gratuit et sans vérification est un vecteur connu
  d'arnaques au faux support et d'accès persistant. Les parades :
  - plafond d'appareils de l'essai ;
  - audit existant ;
  - adresse de signalement publiée ;
  - fermeture immédiate par l'opérateur (`console-admin org end-contract`, ADR 0034) ;
  - interrupteurs de fonctionnalités par organisation (ADR 0026), coupables par l'opérateur pour une
    organisation suspecte ;
  - paiement Stripe avec Radar dès le passage au payant.

  **Couper la prise en main pendant l'essai** serait la parade la plus forte. Mais ce serait une
  fonction réservée aux payants, donc contraire à N6 : ce choix revient au commanditaire (§ 9, Q5).
  Proposition : ne pas la couper par défaut, et laisser une clé `RMM_TRIAL_DISABLED_FEATURES`, vide par
  défaut.
- **Une seule instance de rmm-server** : les limites de l'essai et le disjoncteur bornent la charge
  qu'ajoutent les inscriptions. Les organisations payantes sont bornées par les quotas globaux
  existants. Le relevé quotidien (§ 5) est une seule requête agrégée par passage.

### 4.3 Courriels

Tous les courriels (vérification, mise en demeure, suspension, alerte de devis, fin d'essai) passent par
`mailer.ts`, en FR et en EN selon la langue du compte. Leurs liens sont **dérivés de l'URL de base**.

### 4.4 Preuve du consentement

Une table `legalAcceptance` (schéma `auth`) : utilisateur, organisation, document (`cgu`, `cgv`,
`privacy`, `dpa`), **version** du document (`RMM_LEGAL_VERSIONS`, identifiant de version publié avec la
page juridique), date et IP.

C'est une **preuve de contrat, à garder 5 ans** (#234). Elle doit donc **survivre à la suppression du
compte à J+30** : elle est détachée comme `stripe_customer_id` dans `organization_contracts`, et entrée
dans `AUTH_TABLE_FATES` avec ce sort. Une nouvelle version des CGV demande une nouvelle acceptation à la
connexion suivante du propriétaire.

## 5. Contrainte d'architecture : une table passerelle

L'abonnement vit dans le schéma `auth`, que **rmm-server ne peut pas lire** (ADR 0031). Les limites
s'appliquent pourtant dans rmm-server : enrôlement, relais, dépôt de paquets, actions refusées en
suspension. On reprend donc le modèle de l'ADR 0034 (option 3) : **une table du schéma `rmm`, écrite
par la console, lue par rmm-server**.

```sql
-- Nom et colonnes indicatifs : arrêtés au lot L1.
CREATE TABLE rmm.organization_billing (
    organization_id text PRIMARY KEY,
    status          text NOT NULL CHECK (status IN ('trial','trial_expired','active','past_due','suspended')),
    trial_ends_at   timestamptz,
    status_since    timestamptz NOT NULL DEFAULT now(),
    updated_by      text NOT NULL   -- 'system:stripe', 'system:billing', identifiant d'utilisateur
);
CREATE TABLE rmm.device_usage_daily (
    organization_id text NOT NULL,
    day             date NOT NULL,
    devices         integer NOT NULL,
    by_os           jsonb NOT NULL,
    PRIMARY KEY (organization_id, day)
);
```

- **Absence de ligne = aucune limite et aucun comptage facturable**. C'est le cas de l'auto-hébergement,
  de l'organisation interne et des organisations créées par l'opérateur. Rien ne change pour l'existant
  (O3, O6).
- **Ne pas échouer ouvert.** L'organisation (`auth`) et sa ligne `organization_billing` (`rmm`)
  s'écrivent sous deux rôles PostgreSQL, sans transaction commune (ADR 0031). Un échec entre les deux
  donnerait une organisation en libre-service sans limite et non facturée. Les parades :
  1. la ligne `organization_billing` est écrite **avant** l'organisation Better Auth, avec l'identifiant
     prévu ; une ligne orpheline est sans effet et purgée (*gardée au lot L3 si des appareils y ont été
     relevés : l'usage ne disparaît pas par effet de bord*) ;
  2. en mode hébergé, une organisation `metadata.rmm.origin = self_service` **sans** ligne est traitée
     comme `trial` par la console, et la tâche planifiée recrée la ligne.

  Ces deux parades sont testées au lot L3 (échec simulé entre les deux écritures).
- **Écriture par la console seule**, dans le traitement du webhook déjà idempotent. Le webhook fait
  `active`, `past_due` et le retour à `active`. La tâche planifiée de la console fait les échéances
  (`trial_expired`, `suspended`). Chaque changement d'état est audité S8 (acteur système).
- **Lecture par rmm-server**, sous la portée de l'organisation (`OrgScope`) :
  - l'enrôlement lit l'état et compte les machines **dans la transaction** de `enroll_agent_from`,
    après un `SELECT … FOR UPDATE` sur la ligne de l'organisation, pour que deux enrôlements simultanés
    ne dépassent pas le plafond ;
  - le relais, le dépôt de paquets et les routes d'action lisent l'état comme ils lisent déjà les
    interrupteurs de l'ADR 0026 (`OrgScope::with_features`) : point de décision unique, pas un test par
    route.
- **Relevé quotidien** : tâche de rmm-server (`server-tasks`), une ligne par organisation et par jour,
  idempotente (clé primaire), seulement pour les organisations qui ont une ligne `organization_billing`.
  La console lit le relevé pour fixer la quantité Stripe (§ 2.3).
- **C3 et méta-tests** : les deux tables entrent dans `c3_etancheite.rs` et `c3_http.rs` pour les
  routes de lecture d'usage. Elles entrent aussi dans `ORGANIZATION_TABLES` (purge à la fin de contrat,
  ADR 0034). Une organisation ne lit jamais l'état ni l'usage d'une autre.
- **Garde N6 dans le code** : aucun module n'expose de « abonné ? » ni d'« offre ? ». Seul l'**état**
  ci-dessus est exposé, et seulement à ces points de décision. Un test de garde vérifie qu'aucun code ne
  lit `auth.subscription` en dehors de `billing.ts`.

## 6. Ce qui reste manuel, et pourquoi

| Reste manuel | Pourquoi |
|---|---|
| Créer produits, prix progressifs, prix fondateur, portail client, TVA dans Stripe, puis poser les identifiants en configuration | Opération d'exploitation unique ; aucun prix dans le code |
| Tenir la page Tarifs du site au niveau des prix Stripe | Le site est statique, sans appel à la console. Un écart reste possible : contrôle à chaque changement de prix (`docs/exploitation/facturation.md`) |
| Devis au-delà du seuil ; prix sur mesure | Négociation commerciale ; rattachement automatique par métadonnée |
| Litiges de paiement, remboursements, avoirs | Stripe Dashboard ; trop rares et trop variés pour être automatisés |
| Enquête sur un abus, fermeture d'une organisation suspecte | Jugement humain ; outils existants (CLI, ADR 0026, 0034) |
| Organisation offerte (partenaire, interne) | `metadata.rmm.billing = free`, existant |
| Relecture juridique des pages et des courriels de mise en demeure | Maître Moussa (§ 8) |
| Régler Stripe pour que la fin des relances ne **résilie pas** l'abonnement (`unpaid` ou `past_due`, jamais `canceled`) | Le calendrier de mise en demeure appartient à la console (§ 3) ; réglage unique du compte Stripe |

Rien d'autre : inscription, organisation, premier appareil, paiement, factures, relances, suspension et
résiliation se font sans Pulse myIT. La résiliation et la suppression automatiques supposent l'accord du
§ 9, Q2.

## 7. Mode d'exploitation

Le libre-service n'existe qu'en **mode hébergé**. C'est le mode explicite demandé par #107, avec un nom
indicatif :

- `RMM_HOSTING_MODE=self-hosted` (défaut) : inscription sur invitation, aucune facturation, aucune ligne
  `organization_billing`, aucun relevé, aucune limite d'essai. Les variables Stripe sont **refusées au
  démarrage** dans ce mode, pour qu'elles ne soient jamais ignorées sans bruit.
- `RMM_HOSTING_MODE=hosted` : Stripe complet obligatoire (règle « tout ou rien » actuelle).
  `RMM_SIGNUP_MODE=self-service|invitation` ouvre ou ferme le libre-service.

## 8. Écarts avec les pages juridiques (à faire relire par Maître Moussa)

Constats sur `apps/landing/juridique/cgv.html` (`main`). Ce document ne propose aucune rédaction.

1. **« Le contrat est conclu pour un mois et se renouvelle tacitement chaque mois »** : le paiement
   annuel publié sur la page Tarifs n'y figure pas (durée, renouvellement, résiliation en cours
   d'année, prorata).
2. **« Le paiement intervient dans les trente jours suivant la date de la facture »** : le paiement par
   carte ou par prélèvement est immédiat à l'échéance.
3. **« La commande se fait sur devis, sans souscription en ligne »** (page Tarifs, support) et la
   section « commande » (« accepte la commande par une personne habilitée ») : à adapter pour une
   souscription en ligne par cases à cocher.
4. **« À la fin de l'essai, rien n'est facturé sans action du client »** : la conception de l'essai
   (§ 2.6) le respecte. À confirmer pour la durée et les limites de l'essai.
5. **« Pour un impayé, une suspension suppose une mise en demeure préalable et un délai raisonnable de
   régularisation »** : le calendrier du § 3 et le texte du courriel de mise en demeure sont à valider.
   La **résiliation et la suppression automatiques** après impayé ne sont pas décrites.
6. **Client professionnel seulement ?** L'inscription libre ouvre la porte aux consommateurs (droit de
   rétractation, prix TTC, médiateur). À trancher : un numéro de TVA ou de SIRET obligatoire, ou une
   case « j'agis pour une entreprise ».
7. **Preuve du consentement** (§ 4.4) : contenu, durée de 5 ans, IP gardée.
8. **Prix fondateur** : conditions (places, 24 mois, perte à la résiliation) à écrire dans les CGV ou sur
   la page Tarifs.
9. **Annexe RGPD** : l'acceptation en ligne vaut-elle signature du contrat de sous-traitance (art. 28) ?
10. **Facturation au pic, sans avoir à la baisse** (§ 2.3) : la règle de calcul de la quantité (pic de
    la période, baisse au renouvellement seulement) est à écrire dans les CGV ou sur la page Tarifs.

## 9. À trancher par le commanditaire

| # | Question | Proposition |
|---|---|---|
| Q1 | **N6 et `facturation.md`.** Les limites de l'essai, la suspension pour impayé et l'état `trial_expired` (actions refusées **sans impayé**, faute de passage au payant) font qu'un code du produit **consulte l'état de paiement** d'une organisation, ce qu'interdisent aujourd'hui `facturation.md` et l'en-tête de `billing.ts`. #107 posait « aucun blocage ». | Accepter la lecture suivante : en mode hébergé seulement, des **limites de quantité contre les abus** tant que le paiement n'est pas confirmé, et la **suspension des actions** à la fin d'un essai non converti ou après impayé et mise en demeure. Aucune fonction réservée à une offre ; aucune limite pour une organisation qui paie ; rien en auto-hébergement. Réviser N6, §10.1, §11.3, le lot 12 et `facturation.md` dans ce sens. |
| Q2 | Résiliation **et suppression automatiques**, sans opérateur : après impayé, après une fin d'essai non convertie, après une résiliation demandée par le client depuis le portail Stripe | Oui, avec des durées configurables et un mode test. Sinon, arrêt à `suspended` (ou abonnement résilié côté Stripe), opérateur prévenu, et résiliation par la CLI existante. |
| Q2b | Quantité facturée = **pic** de la période au prorata, baisse au renouvellement seulement, sans avoir (question ouverte de #109 : date fixe ou pic) | Pic au prorata (§ 2.3) : impossible à contourner, prévisible pour le client. |
| Q3 | Prix fondateur : mensuel et annuel ? progressif ou fixe ? perdu à la résiliation ? | Fixe, mensuel et annuel, perdu à la résiliation. |
| Q4 | Appareil muet depuis N jours : compté ? | Compté (option vide par défaut). |
| Q5 | Prise en main coupée pendant l'essai (anti-arnaque) ? | Non par défaut (N6) ; clé disponible. |
| Q6 | Plusieurs organisations par compte en libre-service (MSP) ? | Une en essai ; d'autres une fois la première payante, chacune avec son abonnement. |
| Q7 | Durée de l'essai et `RMM_TRIAL_MAX_DEVICES` | Valeurs de configuration, à fixer à l'ouverture. |
| Q8 | Retirer les offres forfaitaires et au membre (`RMM_BILLING_PLANS`, ADR 0014) ? | Oui, au lot L5 (aucun client en production). |
| Q9 | Grille et paliers | Validés par Killian ; uniquement dans Stripe et la configuration. |

## 10. Découpage en lots (issues de code, dans cet ordre)

Chaque lot a ses tests (CDC §6.1). Tout lot qui ajoute une ressource à portée d'organisation l'ajoute à
C3 dans la même PR.

| Lot | Contenu | Tests | Dépend de |
|---|---|---|---|
| **L0** Décision | Accord sur ce document (§ 9). Révision de N6, §10.1, §11.3, du lot 12 et de `facturation.md`, datée | relecture | — |
| **L1** Mode hébergé et table d'état | `RMM_HOSTING_MODE`, `RMM_SIGNUP_MODE`, migration `organization_billing` et `device_usage_daily` (non destructive, `down` fourni), lecture par `OrgScope` | auto-hébergé : aucune route ni écran, Stripe refusé ; hébergé partiel : refus de démarrer ; C3 ; `ORGANIZATION_TABLES` | L0 |
| **L2** Comptage et relevé quotidien | Tâche `server-tasks`, fonction de comptage sous portée, route de lecture de l'usage (`manage_billing`), OpenAPI | PostgreSQL réel : désactivé, supprimé, réenrôlé (pas de double compte), transfert, Android, relevé rejoué ; C3 HTTP | L1 |
| **L3** Inscription libre | Page `/inscription` (i18n FR/EN), ALTCHA, consentements et `legalAcceptance`, création d'organisation après vérification, écran de démarrage, disjoncteurs | intégration : sans ALTCHA refusé, sans consentement refusé, adresse non vérifiée = pas d'organisation, une seule organisation en essai, mode `invitation` = fermé, liens dérivés de l'URL de base ; `AUTH_TABLE_FATES` | L1 |
| **L4** Limites de l'essai | Plafonds à l'enrôlement (transaction, verrou), au relais, au dépôt ; refus audités ; message à l'agent sans relances en boucle | PostgreSQL réel : N-ième accepté, (N+1)-ième refusé, enrôlements concurrents ; `active` = sans limite ; absence de ligne = sans limite | L1, L2 |
| **L5** Abonnement par appareil | Prix progressif mensuel et annuel, quantité imposée (relevé), hausse proratisée, baisse au renouvellement, essai, prix fondateur (échéancier), retrait des offres au membre, webhook → `organization_billing` | Stripe simulé : quantité jamais prise du navigateur, prorata, place fondateur concurrente, idempotence du webhook ; **recette Stripe en environnement de test** (`docs/recette/`) | L2 |
| **L6** Impayés, suspension, résiliation | États `past_due`, `suspended` et `trial_expired`, courriels (mise en demeure), actions refusées en suspension, résiliation par le client ou automatique → `organization_contracts` | calendrier complet sur horloge simulée, retour à `active` au paiement, mode test, facturation jamais purgée ; `subscription.deleted` d'une autre cause que la résiliation par le client ne ferme rien ; **tâches planifiées suspendues** en `suspended` et `trial_expired` (le planificateur ne passe pas par `OrgScope::can`, test dédié dans `server-tasks`) | L5, Q2 |
| **L7** Écrans | Facturation : offre, usage et répartition par OS, simulation de facture à partir des paliers Stripe, historique, bandeaux d'état ; vue opérateur (organisations, état, usage) ; aide utilisateur | composants et intégration : propriétaire seul, autres rôles sans prix, aucune donnée d'une autre organisation, rien en auto-hébergé, FR/EN | L5, L6 |
| **L8** Site et pages juridiques | Bouton Tarifs → inscription ; CGV, CGU, confidentialité et annexe RGPD mises à jour (§ 8) ; adresse de signalement | relecture de Maître Moussa ; liens vérifiés | parallèle, avant l'ouverture |

**Ouverture au public** : L0 à L8 intégrés, recette Stripe complète en environnement de test, puis
`RMM_SIGNUP_MODE=self-service` en production.

## 11. Sort des issues #106 à #111

| Issue | Proposition | Raison |
|---|---|---|
| #106 (épopée) | **Fermer**, remplacée par une épopée « PALMI Cloud en libre-service » qui porte L0 à L8 | La grille par instance (forfaits par tranche de postes, mise en service) est remplacée par le prix par appareil sans minimum |
| #107 | **Reprendre** comme L0 et L1 | Décision N6 et mode explicite : toujours nécessaires, avec la lecture du § 9, Q1 |
| #108 | **Réécrire** comme L5 | Prix progressif par appareil au lieu de paliers d'offres ; plus de mise en service |
| #109 | **Reprendre** comme L2 | Le comptage demandé ; relevé quotidien au lieu de mensuel (quantité au pic) |
| #110 | **Fermer** | Plus de tolérance ni de montée d'offre : la quantité suit les appareils (§ 2.3) |
| #111 | **Réécrire** comme L7 | Mêmes écrans, sans paliers d'offres ni tolérance |

## Test réel

Aucun : ce document est une spécification. Ce qui reste **à prouver**, et dans quel lot :

- **L5, Stripe en environnement de test** :
  - prix progressif × quantité mise à jour × prorata ;
  - essai sans carte puis Checkout via `@better-auth/stripe` 1.7.28 ;
  - mensuel → annuel immédiat, annuel → mensuel au renouvellement (échéancier) ;
  - échéancier du prix fondateur ;
  - une mise à jour de quantité sur un abonnement piloté par un échéancier (prix fondateur, annuel vers
    mensuel) survit au changement de phase ;
  - facturation mensuelle groupée des hausses en annuel (§ 2.3) ;
  - `cancellation_details.reason` distingue la résiliation par le client des autres causes (§ 3) ;
  - réglage « fin des relances » sans annulation ;
  - `tax_id_collection`.

  Si le plugin ne permet pas un point, le recours est un chemin maison comme dans l'ADR 0014, consigné
  dans l'ADR du lot.
- **L4, PostgreSQL réel** : plafond respecté sous enrôlements concurrents.
- **L6, horloge simulée** : calendrier d'impayé de bout en bout.

## Conséquences

- Si Q1 est acceptée, la règle « aucun code ne consulte l'état d'un abonnement » devient : « en mode
  hébergé, seul l'**état** de l'organisation (`organization_billing`) est consulté, aux points de
  décision de l'enrôlement, du relais, du dépôt et des actions ; jamais l'offre ni le montant ».
  L'auto-hébergement reste sans aucune limite.
- Le modèle au membre (ADR 0014) est retiré au lot L5 si Q8 est acceptée. L'ADR 0014 passe alors
  « remplacée par 0035 » pour la partie siège.
- Deux tables de plus dans `rmm`, couvertes par C3 et par les méta-tests de conservation. Une table de
  plus dans `auth` (`legalAcceptance`), gardée 5 ans.
- **Modifications du CDC à appliquer quand ce document est accepté** (pas avant, pour ne pas glisser un
  non-objectif) :
  - N6 et §10.1 : ajouter la lecture du § 9, Q1 ;
  - §11.3 : remplacer « sièges » par « appareils facturés » et renvoyer à cet ADR ;
  - lot 12 : ajouter les lots L1 à L8 ;
  - §11.4 : la création d'organisation par libre-service.
