# Recette de la facturation (lot 12) — Stripe en environnement de test

- **Date** : 2026-11-29 (soir)
- **Console** : pile `deploy/compose` en mode local sur le poste du développeur (`rmm-*:d0ef5183ab0e`),
  organisation « Aidalinfo (interne) » (non marquée interne : `internal: false`), 3 membres, navigateur
  Chrome connecté en **propriétaire**
- **Stripe** : environnement de test du compte « Pulse myIT » (aucune transaction réelle) ; **clé restreinte
  dédiée** créée pour la recette (modèle « Abonnements récurrents et facturation » du tableau de bord), rangée
  dans le `.env` de la pile (fichier 600), jamais affichée
- **Offres** (`RMM_BILLING_PLANS`) : `essentiel` (forfait 29 €/mois, prix annuel 290 € en option) et `pro`
  (5 €/membre/mois, `seatPriceId`, 7 jours d'essai) ; produits et prix créés par l'API, marqués
  `metadata[usage]=recette-rmm`
- Procédure : [`docs/exploitation/facturation.md`](../exploitation/facturation.md)

## Webhook : comment il a été livré

Stripe ne peut pas appeler une console en `*.localhost` (URL publique exigée). Les **vrais événements** de
l'abonnement, lus par l'API Stripe (`GET /v1/events`), ont été livrés au point de terminaison
`/api/auth/stripe/webhook` de la console, **signés comme Stripe les signe** (en-tête `Stripe-Signature` :
`t=<horodatage>,v1=HMAC-SHA256(secret, "<t>.<corps>")`) avec un secret généré pour la recette
(`STRIPE_WEBHOOK_SECRET`). **Non couvert** : la livraison depuis les serveurs de Stripe (réseau, relivraison
automatique, liste d'IP S14 du proxy) — à jouer sur une instance publique (recette externe E7).

## Résultats

| Étape | Résultat |
|---|---|
| Console démarrée avec les trois variables | **OK** — aucune erreur, entrée « Facturation » visible pour le propriétaire |
| Écran Facturation sans abonnement | **OK** — « Aucun abonnement en cours », les deux offres (forfait ; au siège avec 7 jours d'essai), case « Facturation annuelle » |
| Souscription « Essentiel » → Stripe Checkout | **OK** — Checkout en environnement de test, 29,00 €/mois, payé avec la carte de test publiée par Stripe ; retour dans la console |
| Abonnement visible au retour | **OK** — « Essentiel · Actif », sièges 1 (offre au forfait), prochaine échéance 29 déc. 2026, portail, résiliation (synchronisé au retour de Checkout, avant tout webhook) |
| Webhook : `checkout.session.completed`, `customer.subscription.created`, `invoice.paid` | **OK** — 200, événements réservés puis marqués traités (`billingEvent.processedAt`) ; audit `billing.subscription.complete` (acteur système `stripe`) ; `customer.subscription.created` → `billing.webhook.ignored` (« Subscription already exists in database ») |
| Rejeu d'un événement déjà traité | **OK** — 200, sans second effet ni second audit |
| Événement **mal signé** | **OK** — 400 `FAILED_TO_CONSTRUCT_STRIPE_EVENT`, audit d'instance `billing.webhook.rejected` (`failure`) |
| Événement signé avec un horodatage de **10 min** | **OK** — 400 (« Timestamp outside the tolerance zone »), audité `billing.webhook.rejected` |
| Changement d'offre « Essentiel » → « Pro » | **ÉCHEC puis OK** — d'abord 400 de Stripe (« subscription update feature in the portal configuration is disabled ») : étape de configuration du portail (doc, « Côté Stripe » § 2) ; une fois activée, Stripe refuse deux prix mensuels sur un même produit (**chaque offre = un produit distinct**) ; après correction : passage par l'écran de confirmation du portail Stripe, abonnement modifié (pas de second abonnement), `customer.subscription.updated` → 200, `plan = pro`, audit `billing.subscription.updated` |
| Résiliation depuis la console | **OK** — confirmation, portail Stripe (motif, « Annuler l'abonnement »), Stripe planifie la fin au 29 déc. 2026 (`cancel_at`) ; webhook → `cancelAt` en base ; audit `billing.subscription.cancel` puis `billing.subscription.cancel-scheduled` |

## Défauts trouvés

| Défaut | Constat |
|---|---|
| **F1** | Un chargement complet de `/settings/billing` (lien direct, **retour de Checkout et du portail**) affiche « Général » : `useBilling` conclut « indisponible » tant que l'organisation active n'est pas connue, et la page redirige aussitôt ; la confirmation `?checkout=success` est perdue |
| **F2** | Offre **au siège** facturée **1 siège** pour une organisation de 3 membres (aperçu du portail 5,00 €, `quantity 1` chez Stripe, `seats = 1` en base) |
| **F3** | Deux changements d'offre refusés en **400** ont été audités `billing.subscription.upgrade` / **`success`** (S8) |
| **F4** (mineur) | Erreur de configuration Stripe affichée « Une erreur est survenue » sans indication ; écran gardé en cache : au retour d'un changement fait chez Stripe, l'ancienne offre reste affichée jusqu'au rechargement |
| Doc | « Côté Stripe » ne disait pas qu'une offre = un produit distinct, ni que le portail doit lister les produits et prix des offres pour le changement d'offre |

Corrections : voir la ligne 12 de [`README.md`](README.md).

## Non vérifié

- Livraison des webhooks par Stripe lui-même (instance publique), relivraison sur 400, liste d'IP (S14).
- Offre au siège : souscription initiale par Checkout, synchronisation des sièges à l'ajout ou au retrait
  d'un membre ; période d'essai ; facturation annuelle ; reprise d'une résiliation (`restore`).
- Moyens de paiement et factures dans le portail ; échec de paiement (cartes de test de refus).
- Organisation interne (`INTERNAL_ORGANIZATION_NOT_BILLABLE`) et refus pour un rôle sans `billing:manage`
  dans un navigateur (couverts par les tests automatisés).
- Console-admin (CLI) avec facturation configurée.
