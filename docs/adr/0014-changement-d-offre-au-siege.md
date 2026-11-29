# ADR 0014 — Changement d'offre au siège : fait par la console, pas par le portail Stripe

- **Statut :** acceptée
- **Date :** 29 novembre 2026
- **Points du CDC :** §10.1, §11.1 à §11.3 (lot 12), S8 ; recette `docs/recette/facturation-stripe-test.md`,
  défaut F2 ; commit `45955dd`

## Contexte

La facturation SaaS passe par le plugin `@better-auth/stripe` (1.7.28) : un abonnement par organisation,
un seul actif ou en essai, et la quantité du prix au siège égale au nombre de membres
(`docs/exploitation/facturation.md`).

Pour changer l'offre d'un abonnement existant, le plugin (`/subscription/upgrade`) ne modifie pas
l'abonnement lui-même : il ouvre une session du portail client Stripe avec le flux
`subscription_update_confirm`, qu'il remplit d'**une seule ligne, sans quantité**. Stripe garde donc la
quantité de la ligne remplacée.

Recette du 29 novembre 2026 avec Stripe en environnement de test (défaut **F2**) : organisation de
3 membres, passage de l'offre forfaitaire « Essentiel » à l'offre au siège « Pro » (5 €/membre/mois).
L'aperçu du portail annonçait **5,00 €**, Stripe avait `quantity 1` et la base `seats = 1`. Le client
était facturé 1 siège au lieu de 3. Le portail ne sait pas non plus **ajouter** une ligne de sièges (offre
« base + siège ») ni en **retirer** une (retour à un forfait).

La souscription initiale (Stripe Checkout) n'a pas ce défaut : le plugin y transmet des lignes avec leur
quantité ; il suffit que cette quantité soit imposée par le serveur plutôt que prise du navigateur.

## Options

1. **Garder le flux du plugin et accepter 1 siège.** Refusé : la facture est fausse dès que l'offre est
   au siège, et la quantité ne serait corrigée qu'au prochain ajout ou retrait de membre. Le CDC
   facture l'hébergement par organisation (§10.1) ; une facture fausse n'est pas acceptable.
2. **Corriger le plugin, ou contribuer en amont.** Il faudrait que le plugin transmette la quantité et
   les lignes de sièges au changement d'offre (dans le flux du portail si Stripe le permet, sinon par une
   modification directe de l'abonnement). Cela dépend de
   l'amont (revue, version publiée, alignement sur `better-auth`), dans un délai inconnu ; une copie
   modifiée du plugin serait à maintenir à chaque version. Pas retenu pour corriger F2, mais une
   contribution reste possible et rendrait le chemin maison inutile.
3. **Flux maison pour les changements qui touchent une offre au siège (retenu).** La console modifie
   elle-même l'abonnement Stripe ; les changements entre offres forfaitaires restent au plugin et au
   portail, qui affiche l'aperçu du prorata.
4. **Toujours passer par Stripe Checkout pour un changement d'offre.** Checkout crée un **nouvel**
   abonnement : contraire à « un abonnement par organisation » (et à l'index
   `subscription_one_active_per_reference`), il faudrait résilier l'ancien et gérer le chevauchement et
   le prorata à la main. Refusé.

## Décision

Dans le crochet `before` des requêtes de facturation (`organizationScoped`,
`apps/console/server/lib/billing.ts`), pour `/subscription/upgrade` :

- **Quantité imposée par le serveur**, toujours : nombre de membres de l'organisation pour une offre au
  siège (au moins 1), 1 pour une offre forfaitaire. Le paramètre `seats` envoyé par le navigateur est
  ignoré (souscription comme changement d'offre).
- **Changement qui touche une offre au siège** : un abonnement actif ou en essai lié à Stripe existe,
  l'offre change, et l'offre de départ **ou** d'arrivée a un `seatPriceId`. La console :
  1. refait les contrôles d'accès du plugin (`authorizeBillingReference`, `upgrade-subscription` :
     propriétaire, sa propre organisation, jamais l'organisation interne), puisque le plugin n'est pas
     appelé sur ce chemin ;
  2. refuse un changement programmé en fin de période (`scheduleAtPeriodEnd`) :
     `SCHEDULED_PLAN_CHANGE_UNSUPPORTED`, le changement s'applique immédiatement ;
  3. lit l'abonnement Stripe et calcule les lignes (`planChangeItems`, `planLineItems`) : chaque ligne
     de l'ancienne offre est remplacée par la ligne de même rôle (base, siège) de la nouvelle, ou
     supprimée ; les lignes manquantes sont ajoutées (ligne de sièges ajoutée, ajustée ou retirée) ; une
     ligne étrangère aux deux offres n'est pas touchée (si l'offre précédente est inconnue, toutes ses
     lignes sont remplacées) ;
  4. met à jour l'abonnement Stripe (`subscriptions.update`, `proration_behavior: create_prorations` :
     prorata facturé au moyen de paiement enregistré) ;
  5. met à jour la base (`plan`, `seats`) ;
  6. répond comme le plugin (`url` de retour vers la console, `redirect`) et audite l'action
     `billing.subscription.upgrade` (S8). Un refus (accès, changement programmé, erreur de Stripe) est
     audité en **échec** avec son code ; l'abonnement et la base restent inchangés.
- **Changement entre deux offres forfaitaires** : inchangé, le plugin ouvre le portail
  (`subscription_update_confirm`, aperçu du prorata), avec `seats = 1` imposé.

Le webhook `customer.subscription.updated` qui suit confirme l'état sans le régresser (sièges conservés).

## Test réel

- **Recette Stripe du 29 novembre 2026** (`docs/recette/facturation-stripe-test.md`) : constat du défaut
  F2 sur le flux du plugin (aperçu du portail 5,00 € pour 3 membres, `quantity 1`, `seats = 1`), et
  changement « Essentiel » → « Pro » via le portail une fois celui-ci configuré.
- **Flux corrigé : à revérifier sur Stripe en environnement de test.** Il n'est prouvé à ce jour que par
  les tests ci-dessous, avec un client Stripe simulé.
- `apps/console/tests/integration/billing.spec.ts` (job `console-integration`, PostgreSQL réel, client
  Stripe simulé), organisation de 3 membres :
  - souscription Checkout d'une offre au siège avec `seats: 1` : ligne à quantité 3 ; forfait avec
    `seats: 7` : quantité 1 ;
  - forfait → au siège : `subscriptions.update` avec `[{ price: siège, quantity: 3 }]` et
    `create_prorations`, aucune session du portail ouverte, base `plan = siege, seats = 3`, un audit de
    succès ; après le webhook, `seats = 3` ;
  - au siège → base + siège (2 lignes : base × 1, siège × 3), puis → forfait avec `seats: 9` (ligne de
    sièges retirée, base × 1, `seats = 1`) ;
  - changement entre deux offres à base + siège (organisation de 2 membres) : abonnement existant
    modifié, sièges × 2, pas de second abonnement ;
  - refus de Stripe sur ce chemin : 400, audit `failure`, abonnement inchangé ; entre forfaits, refus du
    portail mal configuré : `STRIPE_PORTAL_CONFIGURATION`, audit `failure`.
- `apps/console/tests/unit/billing-config.spec.ts` : calcul des lignes (forfait → siège, forfait →
  base + siège, base + siège → forfait avec ligne étrangère intacte, offre précédente inconnue).
- **Non couvert par un test dédié** : le refus `SCHEDULED_PLAN_CHANGE_UNSUPPORTED` et le refus d'un
  non-propriétaire **sur ce chemin** (le refus d'un administrateur est testé sur les autres routes de
  facturation ; le contrôle est la même fonction `authorizeBillingReference`).

## Conséquences

- **Double chemin** pour `/subscription/upgrade` : le portail (entre forfaits) et la console (dès qu'une
  offre au siège est en jeu). Le client ne voit pas d'aperçu du prorata dans le second cas.
- **Maintenance** : le chemin maison reproduit des contrôles du plugin (`authorizeReference`) et sa forme
  de réponse. Une montée de version de `@better-auth/stripe` doit revérifier ces deux points, et
  retirer le chemin maison si le plugin sait un jour transmettre la quantité au changement d'offre.
- **Audit** : ce chemin court-circuite le crochet `after` de Better Auth ; il audite lui-même succès et
  échecs (`recordAudit` passé au plugin de facturation).
- Pas de changement programmé en fin de période quand une offre au siège est en jeu.
- Si Stripe accepte la modification mais que l'écriture en base échoue, la requête est en échec alors
  que l'abonnement Stripe a changé ; la base n'est resynchronisée que par le webhook
  `customer.subscription.updated` (cas non testé).
- Documentation : `docs/exploitation/facturation.md` (« Sièges », « Changement d'offre »).
