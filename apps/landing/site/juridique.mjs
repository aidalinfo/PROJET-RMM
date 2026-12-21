// Mentions légales et politique de confidentialité, en français et en anglais (issue #221).
// Textes du projet du 17/12/2026. Aucun crochet ni mention interne (nom de Killian, validation, « à confirmer »)
// n'est publié : ils vivent en commentaires. À recontrôler après déploiement des formulaires : ALTCHA sans cookie
// ni stockage local, données transmises à Brevo. Durées : `DUREES`. Les pages sont des projets (bandeau, `noindex`) tant que le texte final n'est
// pas relu : retirer `PROJET` alors, avec le bandeau, et dater les pages (docs/exploitation/pages-juridiques.md).
//
// Le nom du site s'écrit par le jeton `{{SITE_URL}}` (serve.mjs), jamais en dur. Adresses (courriels, contact de
// l'hébergeur, CNIL, dépôt) : `LIENS` de textes.mjs. Trois passages ne s'affichent que formulaires actifs :
// `FORMULAIRES_ACTIFS` de activation.mjs, seul drapeau.
import { FORMULAIRES_ACTIFS } from './activation.mjs'
import { LIENS } from './textes.mjs'

/**
 * Durées de conservation publiées, SEULE source (les pages les lisent ici). Décision de Killian du 17/12/2026 :
 * les durées légales. Source de chaque valeur :
 * - journauxNavigation : configuration déclarée (pas une lecture du cluster) : dépôt pulsemyit/INFRA-k8s-aidalinfo-ecoprod,
 *   branche main appliquée par Flux : clusters/INFRA-k8s-aidalinfo-ecoprod/loki/values.yaml:38 (`retention_period: 4320h`,
 *   soit 180 jours) avec `compactor.retention_enabled: true` (ligne 44) ; même valeur dans helm/loki/values.yaml:35 ;
 * - sauvegardesBase : DURÉE CIBLE, non vérifiable dans le code ni la configuration de ce dépôt : base PostgreSQL managée
 *   Scaleway rdb-prod-pulse (fr-par), relevé du 18/12 côté Scaleway. Ne pas écrire « conservées au plus » ;
 * - demandeCloture : décision de Killian (relecture juridique du 18/12), demandes reçues sans prospection ;
 * - suppressionFinContrat : appliquée par le code : à la résiliation enregistrée par l'opérateur, `purge_due_at` = +30 jours
 *   (RMM_CONTRACT_PURGE_DAYS, défaut 30 : apps/console/server/lib/conservation.ts:6 et :65 ; deploy/compose/docker-compose.yml:219),
 *   puis suppression par rmm-server (crates/server-tasks/src/conservation.rs:6) et la console. Gardés : comptes membres d'une
 *   autre organisation, administrateurs de l'instance, comptes porteurs d'un client Stripe (conservation.ts:19-25) ;
 * - attenteSuppression : liste d'attente, un mois après l'annonce si elle intervient avant le plafond ;
 * - attentePlafond : liste d'attente, 3 mois après l'inscription au plus tard (formulation définitive de Me Moussa du
 *   19/12, plafond fixé par Killian) ;
 * - audit : appliquée par le code, purge au démarrage puis toutes les heures (crates/server-tasks/src/scheduler.rs:166, :809),
 *   défaut 365 (crates/server-core/src/config.rs:123 ; docker-compose.yml:138) ; règles : enregistrements de terminal, exécutions et
 *   déploiements terminés, journaux d'audit (crates/server-core/src/repo/retention.rs:69-138). c'est le défaut du code et de docker-compose, sans réglage de production différent affirmé ;
 * - archivageContrat : contrats signés, 5 ans après la fin du contrat, archivés avec leur preuve de signature, accès
 *   restreint, sauf litige (avis de Me Moussa du 19/12) ; durée légale (prescription, art. 2224 du Code civil et L110-4 du
 *   Code de commerce) ; l'archive des contrats vit hors de l'application ;
 * - comptabilite : décision de Killian, durée légale (art. L123-22 du Code de commerce), applicable dès que la
 *   facturation existera ;
 * - prospection : 3 ans après la collecte ou le dernier contact venant du prospect (référentiel CNIL gestion
 *   commerciale ; avis de Me Moussa du 19/12),
 *   pour prospects, liste d'attente, newsletter, contact commercial et messages reçus sur la messagerie.
 * Compte client : pendant toute la durée du contrat ; la durée « compte inactif 2 ans » est supprimée.
 * Feedback Hub : à qualifier avant activation (consentement), décision Killian.
 */
export const DUREES = {
  journauxNavigation: { fr: '180 jours', en: '180 days' },
  audit: { fr: '1 an', en: '1 year' },
  sauvegardesBase: { fr: '14 jours', en: '14 days' },
  demandeCloture: { fr: '1 an', en: '1 year' },
  suppressionFinContrat: { fr: '30 jours', en: '30 days' },
  attenteSuppression: { fr: 'un mois', en: 'one month' },
  attentePlafond: { fr: 'trois mois', en: 'three months' },
  archivageContrat: { fr: '5 ans', en: '5 years' },
  comptabilite: { fr: '10 ans', en: '10 years' },
  prospection: { fr: '3 ans', en: '3 years' }
}

/** Pages en projet : bandeau « Projet, non en vigueur » et `noindex`. */
export const PROJET = true

/**
 * Dossier de l'aperçu isolé (avis de Me Moussa du 19/12) : les pages en vigueur (`juridique/mentions-legales.html`,
 * `juridique/confidentialite.html`, écrites à la main) restent en ligne aux mêmes adresses ; ce projet n'est visible
 * qu'ici (`noindex`, hors sitemap, aucun lien depuis le site), tant que `PROJET` vaut `true`. Il se trouve sous
 * `juridique/` pour être copié par l'image de la landing sans changer le Dockerfile.
 */
export const APERCU = 'juridique/projet'

const mail = (a) => `<a href="mailto:${a}">${a}</a>`
const href = (u, t = u) => `<a href="${u}">${t}</a>`

const FR = {
  lang: 'fr',
  pages: {
    'mentions-legales': { file: `${APERCU}/mentions-legales.html`, alt: `${APERCU}/legal-notice.en.html`, title: 'Mentions légales', h1: 'Mentions légales', description: 'Mentions légales du site de PALMI : éditeur, publication, hébergement.' },
    confidentialite: { file: `${APERCU}/confidentialite.html`, alt: `${APERCU}/privacy.en.html`, title: 'Confidentialité', h1: 'Politique de confidentialité', description: 'Notice de confidentialité et traceurs du site et de la console PALMI.' }
  },
  chrome: {
    skip: 'Aller au texte', brand: 'PALMI, accueil', back: 'Retour à l’accueil', toc: 'Informations juridiques',
    foot: 'Informations légales', home: 'Accueil', pied: 'Pied de page',
    foot1: 'PALMI est un logiciel libre sous AGPL-3.0, édité par Pulse myIT.', foot2: 'Un projet porté par Pulse myIT',
    draftTitle: 'Projet, non en vigueur.', draft: 'Ce texte est un projet : les durées de conservation restent à valider et il doit être relu avant sa mise en vigueur.',
    logo: { box: '0 0 284.75 179.989', id: 'k-logo-signature_inverse', label: 'PALMI, Vos infrastructures, en main.' },
    toc_items: [['mentions-legales', 'Mentions légales'], ['confidentialite', 'Confidentialité'], ['cgu', 'CGU'], ['cgv', 'CGV'], ['annexe-rgpd', 'Annexe RGPD'], ['conditions', 'Conditions du site']]
  }
}

const EN = {
  lang: 'en',
  pages: {
    'mentions-legales': { file: `${APERCU}/legal-notice.en.html`, alt: `${APERCU}/mentions-legales.html`, title: 'Legal notice', h1: 'Legal notice', description: 'Legal notice of the PALMI website: publisher, publication director, hosting.' },
    confidentialite: { file: `${APERCU}/privacy.en.html`, alt: `${APERCU}/confidentialite.html`, title: 'Privacy policy', h1: 'Privacy policy', description: 'Privacy policy of the PALMI website and console: data, purposes, retention, recipients, transfers and cookies.' }
  },
  chrome: {
    skip: 'Skip to text', brand: 'PALMI, home', back: 'Back to home', toc: 'Legal information',
    foot: 'Legal information', home: 'Home', pied: 'Footer',
    foot1: 'PALMI is free software under AGPL-3.0, published by Pulse myIT.', foot2: 'A project backed by Pulse myIT',
    draftTitle: 'Draft, not in force.', draft: 'This text is a draft: retention periods are still to be approved and the text must be reviewed before it takes effect.',
    logo: { box: '0 0 284.75 144.25', id: 'k-logo_inverse', label: 'PALMI' },
    toc_items: [['mentions-legales', 'Legal notice'], ['confidentialite', 'Privacy'], ['cgu', 'Terms of use'], ['cgv', 'Terms of sale'], ['annexe-rgpd', 'GDPR appendix'], ['conditions', 'Site terms']]
  }
}

/** Corps de la mention légale, français. Direction de la publication : Xavier BAYLE, président d'OUR PULSE, présidente de PULSE MYIT (SIREN 951 352 418), vérifié (non publié). */
function mentionsFr () {
  return `<h2>Éditeur</h2>
<p>Le site {{SITE_URL}} est édité par PULSE MYIT, société par actions simplifiée au capital de 1 000,00 €, dont le siège social est situé 38 route de Saint-Hilaire, 44190 Clisson, France, immatriculée au RCS de Nantes sous le numéro 979 954 856, numéro de TVA intracommunautaire FR26979954856.</p>
<p>Téléphone : 03 56 85 01 26. Courriel : ${mail(LIENS.courriel)}.</p>

<h2>Direction de la publication</h2>
<p>Directeur de la publication : Xavier BAYLE.</p>

<h2>Hébergement</h2>
<p>Le site est exploité sur le cluster Kubernetes ecoprod d’Aidalinfo et sur une infrastructure fournie par Scaleway SAS, société par actions simplifiée au capital de 142 050 €, 8 rue de la Ville-l’Évêque, 75008 Paris, France, RCS Paris 433 115 904. Téléphone : +33 1 73 50 20 00. Site : ${href(LIENS.scalewayContact.fr)}.</p>
<p>Le site et la console utilisent actuellement une infrastructure en région Paris (fr-par). Cette indication ne garantit pas la localisation de tous les traitements, accès ou sauvegardes, ni les conditions de la future offre hébergée.</p>

<h2>Données personnelles</h2>
<p>Pour toute question concernant les données personnelles : ${mail(LIENS.donneesPersonnelles)}, ou PULSE MYIT, Correspondant données personnelles, 38 route de Saint-Hilaire, 44190 Clisson. Voir la ${href('confidentialite.html', 'politique de confidentialité')}.</p>

<h2>Propriété intellectuelle</h2>
<p>Le code source de PALMI est publié sur ${href(LIENS.code)} sous licence GNU AGPL version 3 uniquement, sous réserve des licences propres aux composants tiers indiquées dans le dépôt. Les marques et logos appartiennent à leurs titulaires ; la licence du code n’accorde pas de droit général d’utilisation des marques. Voir les ${href('conditions.html', 'conditions du site et de l’auto-hébergement')}.</p>`
}

/**
 * Corps de la politique de confidentialité, français., Microsoft 365 : compte rattaché à la région Europe de
 * Microsoft (décision de Killian du 17/12/2026).
 * `actif` : formulaires actifs. */
function confidentialiteFr (_, actif) {
  const d = (k) => DUREES[k].fr
  const ligneAttente = actif
    ? `
<tr><td><strong>Liste d’attente et formulaires du site — après activation seulement</strong> : adresse électronique, société, nombre d’appareils, et le cas échéant enregistrement de l’accord et données techniques de sécurité.</td><td>Enregistrer la demande et informer la personne de la disponibilité du SaaS ; intérêt légitime de Pulse myIT à répondre à cette demande. Les communications promotionnelles distinctes reposent sur le consentement lorsqu’il est requis et recueilli séparément, ou sur l’intérêt légitime dans les cas autorisés, avec droit d’opposition.</td><td>Les données sont supprimées au plus tard ${d('attentePlafond')} après l’inscription, ou ${d('attenteSuppression')} après l’annonce si cette date intervient plus tôt. La prospection distincte (newsletter, contact commercial) : ${d('prospection')} après la collecte ou le dernier contact venant du prospect, désinscription possible à tout moment.</td><td>Équipes habilitées ; Scaleway pour l’infrastructure ; Brevo SAS (RCS Paris 498 019 298) pour la gestion des listes et les messages. L’anti-robot ALTCHA fonctionne sur notre serveur.</td></tr>`
    : ''
  const puceBrevo = actif
    ? `
<li><strong>Liste d’attente et formulaires (Brevo), après activation seulement</strong> : Brevo héberge les données chez OVH (France) et Google Cloud (Belgique). Selon son accord de traitement, ses sous-traitants et sociétés du groupe peuvent accéder aux données depuis les États-Unis (Cloudflare, Zendesk, Omni, Brevo Inc.) et l’Inde (Brevo CRM Solutions Ltd). Ces transferts reposent sur le Data Privacy Framework UE–États-Unis lorsqu’il s’applique et sur des clauses contractuelles types de la Commission européenne avec des mesures complémentaires.</li>`
    : ''
  const cookiesActif = actif
    ? `
<p><em>Après activation des formulaires :</em> l’anti-robot ALTCHA est servi par notre site et fonctionne par preuve de calcul dans votre navigateur, sans cookie ni stockage local. Les données saisies sont transmises à notre serveur, puis à Brevo.</p>`
    : ''
  return `<h2>Responsable et périmètre</h2>
<p>PULSE MYIT, SAS, 38 route de Saint-Hilaire, 44190 Clisson, est responsable des traitements décrits ci-dessous lorsqu’elle en détermine les finalités et les moyens. Contact : ${mail(LIENS.donneesPersonnelles)}. Cette politique concerne le site PALMI et les services mentionnés ci-dessous. La console hébergée n’est pas encore ouverte au public.</p>

<div class="table-wrap">
<table>
<thead><tr><th scope="col">Traitement et données</th><th scope="col">Finalité et base légale</th><th scope="col">Conservation</th><th scope="col">Destinataires et prestataires</th></tr></thead>
<tbody>
<tr><td><strong>Navigation et sécurité du site</strong> : adresse IP, date et données techniques de connexion, lorsqu’elles sont enregistrées.</td><td>Fournir le site et détecter les incidents ; intérêt légitime de Pulse myIT à exploiter et sécuriser son service.</td><td>Journaux : ${d('journauxNavigation')} après leur création (configuration prévue), sauf nécessité de conservation d’un incident.</td><td>Personnes habilitées de Pulse myIT et, selon leurs missions, Aidalinfo et Scaleway pour l’exploitation et l’hébergement.</td></tr>
<tr><td><strong>Compte et sécurité de la console, pour les utilisateurs autorisés</strong> : identité, adresse électronique, identifiants et données de connexion, rôles ; données d’authentification renforcée si elle est activée.</td><td>Gérer les accès et sécuriser la console ; mesures précontractuelles ou exécution du contrat lorsque pertinentes, et intérêt légitime à sécuriser les accès et détecter les incidents.</td><td>Comptes : pendant toute la durée du contrat. À la fin du contrat, les données sont restituées sur demande ; le compte actif est supprimé à l’issue d’un délai de ${d('suppressionFinContrat')} après l’enregistrement de la fin du contrat par Pulse myIT, lors du passage suivant de la purge automatique, sous réserve des données conservées séparément lorsque la loi ou la défense de droits le justifie. Ne sont pas supprimés par cette purge : les comptes membres d’une autre organisation, les administrateurs de l’instance et les comptes liés à un identifiant client Stripe. Selon Scaleway, les sauvegardes de la base suivent un cycle prévu de ${d('sauvegardesBase')}, sans promesse d’effacement à cette échéance, sous réserve des obligations légales. Les contrats signés sont conservés ${d('archivageContrat')} après la fin du contrat, archivés avec leur preuve de signature et à accès restreint, sauf litige (prescription, art. 2224 du Code civil et L110-4 du Code de commerce).</td><td>Équipes habilitées et administrateurs autorisés ; Aidalinfo et Scaleway pour l’infrastructure.</td></tr>
<tr><td><strong>Journal d’audit et de connexion</strong> : chaque action dans la console est enregistrée avec la date, l’action, la cible, le résultat, l’adresse IP et l’adresse électronique de son auteur.</td><td>Tracer les actions sur le parc et détecter les usages anormaux ; intérêt légitime de Pulse myIT et de ses clients à sécuriser le service.</td><td>${d('audit')} (sécurité et traçabilité ; réglage par défaut de l’application), puis purge automatique programmée. La même durée s’applique aux enregistrements de sessions de terminal et à l’historique des exécutions et déploiements.</td><td>Équipes habilitées et administrateurs autorisés ; Aidalinfo et Scaleway pour l’infrastructure.</td></tr>
<tr><td><strong>Courriels nécessaires au service</strong>, pour les utilisateurs autorisés : adresse, nom le cas échéant, contenu technique du message et événements d’envoi.</td><td>Envoyer invitations, notifications et messages de sécurité ; exécution du contrat ou mesures précontractuelles lorsque pertinentes, et intérêt légitime à sécuriser le service.</td><td>Données du compte : selon la ligne précédente ; PALMI n’enregistre pas les envois dans sa base de données. Selon Scaleway, Scaleway Transactional Email supprime le contenu des messages dès leur remise et conserve les métadonnées d’envoi (expéditeur, destinataire, objet, statut) tant que le domaine d’envoi est actif.</td><td>Équipes habilitées et Scaleway Transactional Email, prestataire d’envoi.</td></tr>
<tr><td><strong>Contact par courriel</strong> : adresse, nom et coordonnées communiquées, contenu de la demande et réponse.</td><td>Répondre aux demandes ; intérêt légitime à traiter les demandes, ou mesures précontractuelles si la personne demande des informations en vue d’un contrat.</td><td>Demande sans prospection : données supprimées ${d('demandeCloture')} après la clôture de la demande. Lorsque les données sont utilisées à des fins de prospection : ${d('prospection')} après la collecte ou le dernier contact venant du prospect.</td><td>Équipes habilitées de Pulse myIT ; Microsoft, fournisseur de la messagerie Microsoft 365 (Exchange Online) : Microsoft Ireland Operations Limited (Irlande).</td></tr>${ligneAttente}
</tbody>
</table>
</div>

<p><strong>Facturation</strong> : la console ne traite aujourd’hui aucune donnée de facturation ni de paiement. Le module de souscription en ligne par Stripe existe dans le logiciel mais n’est pas activé sur le service. Lorsque le paiement en ligne sera ouvert, il passera par Stripe (Stripe Payments Europe Limited, Irlande), pour le paiement par carte et les abonnements, puis par Stancer, établissement de paiement établi en France, solution prévue ensuite. Les paiements en ligne ne sont pas encore ouverts. Les modalités de traitement des cartes seront précisées avant leur activation. Les factures et pièces comptables seront conservées ${d('comptabilite')} (art. L123-22 du Code de commerce), dès que la facturation existera.</p>
<p>Le cas échéant, seules les données nécessaires à la preuve d’une opposition, d’un consentement ou à une obligation légale sont conservées en accès restreint pendant la durée justifiée correspondante. Les durées indiquées sont celles prévues par la configuration du service, sans constituer un constat d’exécution ; celles des traitements non encore actifs s’appliqueront dès leur activation.</p>
<p>Pour les données que les clients administrent sur leurs propres appareils, le client est en principe responsable du traitement ; lorsque Pulse myIT les traite pour son compte, elle agit sur ses instructions et selon l’annexe relative aux données personnelles applicable. Cette qualification dépend des opérations réelles.</p>

<h2>Destinataires et transferts</h2>
<p>Les personnes habilitées de Pulse myIT et les prestataires mentionnés ci-dessus reçoivent uniquement les données nécessaires à leur mission. L’infrastructure principale identifiée à ce jour est située en région Paris chez Scaleway. Le lieu des serveurs ne suffit pas à exclure des accès ou transferts hors de l’Espace économique européen (EEE). Les transferts identifiés à ce jour sont les suivants.</p>
<ul>
<li><strong>Messagerie (Microsoft 365)</strong> : la boîte ${LIENS.courriel} est hébergée par Microsoft 365 (Exchange Online). Notre messagerie utilise Microsoft 365 (Microsoft Ireland Operations Limited) ; le compte est rattaché à la région Europe. Microsoft et ses sous-traitants peuvent traiter certaines données aux États-Unis et dans d’autres pays où ils opèrent. Ces transferts sont encadrés par les clauses contractuelles types de la Commission européenne et par la certification de Microsoft au cadre de protection des données UE–États-Unis, prévues dans son avenant sur la protection des données (${href(LIENS.microsoftDpa, 'Microsoft Products and Services Data Protection Addendum')}), consultable sur le site de Microsoft.</li>${puceBrevo}
<li><strong>Paiement en ligne (Stripe), prévu</strong> : lorsque le paiement en ligne sera ouvert. Des transferts vers les États-Unis (Stripe, Inc.) peuvent intervenir ; leurs garanties seront précisées avant l’ouverture du paiement en ligne.</li>
<li><strong>Hébergement et courriels (Scaleway)</strong> : le site, la console et l’envoi des courriels du service (Scaleway Transactional Email) sont hébergés par Scaleway en région Paris. Le contrat de sous-traitance de Scaleway situe ses services dans l’Union européenne et exclut tout transfert hors de l’Union sans information préalable. Si un transfert hors de l’EEE devenait nécessaire, les personnes concernées seraient informées des pays destinataires et des garanties applicables. Selon Scaleway, aucune donnée de Transactional Email n’est répliquée, mise en cache ou sauvegardée hors de l’Union européenne. Aucun transfert hors de l’EEE n’est identifié à ce jour pour ces services.</li>
</ul>
<p>Vous pouvez obtenir une copie des garanties applicables en écrivant à ${mail(LIENS.donneesPersonnelles)}.</p>

<h2>Vos droits</h2>
<p>Selon les conditions applicables, vous disposez des droits d’accès, rectification, effacement, limitation et opposition, ainsi que du droit à la portabilité lorsque le RGPD le prévoit. Lorsque le traitement repose sur votre consentement, vous pouvez le retirer à tout moment sans remettre en cause le traitement antérieur. Vous pouvez vous opposer à tout moment et sans frais à la prospection commerciale. Écrivez à ${mail(LIENS.donneesPersonnelles)} ou à l’adresse postale ci-dessus ; vous pouvez aussi déposer une réclamation auprès de la ${href(LIENS.cnil, 'CNIL')}.</p>

<h2>Cookies et stockage local</h2>
<h3>Ce site</h3>
<p>Le site {{SITE_URL}} ne dépose aucun cookie. Il n’utilise ni outil de mesure d’audience, ni stockage local du navigateur, et ne charge aucune ressource d’un tiers : les polices sont hébergées sur le site. Ce constat a été fait le 17 décembre 2026 sur les pages publiées.</p>${cookiesActif}
<h3>La console</h3>
<p>La console app.{{SITE_HOST}} n’utilise ni outil de mesure d’audience, ni traceur publicitaire, ni ressource d’un tiers. Elle dépose les traceurs suivants, nécessaires à son fonctionnement ou à la mémorisation de vos choix d’interface :</p>
<ul>
<li>cookie de session <code>__Secure-better-auth.session_token</code>, qui maintient votre connexion pendant 7 jours, prolongés lorsque la console est utilisée ;</li>
<li>cookie <code>__Secure-better-auth.two_factor</code>, pendant 10 minutes au plus, lors d’une connexion avec double authentification ;</li>
<li>cookie <code>__Secure-better-auth.trust_device</code>, pendant 30 jours, uniquement si vous demandez à ne plus saisir le code sur cet appareil ;</li>
<li>cookies techniques de courte durée, lors d’une intervention d’un administrateur sur un compte (1 heure) ou d’une déconnexion d’un client MCP (5 minutes) ;</li>
<li>cookie <code>rmm_locale</code>, qui mémorise la langue de l’interface pendant 1 an ;</li>
<li>stockage local <code>rmm-color-mode</code>, qui mémorise le thème clair ou sombre.</li>
</ul>
<p>Ces traceurs sont strictement nécessaires au service ou servent à la personnalisation de l’interface. Ils ne sont donc pas soumis au consentement. Relevé dans le code de la console le 17 décembre 2026.</p>`
}

/** Corps de la mention légale, anglais. Publication director: Xavier BAYLE, president of OUR PULSE, president of PULSE MYIT (SIREN 951 352 418), verified (not published). */
function mentionsEn () {
  return `<h2>Publisher</h2>
<p>{{SITE_URL}} is published by PULSE MYIT, a French société par actions simplifiée with share capital of €1,000, registered office at 38 route de Saint-Hilaire, 44190 Clisson, France, registered with the Nantes trade and companies register under number 979 954 856, VAT number FR26979954856. Telephone: +33 3 56 85 01 26. Email: ${mail(LIENS.courriel)}.</p>

<h2>Publication director</h2>
<p>Publication director: Xavier BAYLE.</p>

<h2>Hosting</h2>
<p>The site operates on Aidalinfo’s ecoprod Kubernetes cluster and infrastructure provided by Scaleway SAS, a société par actions simplifiée with share capital of €142,050, 8 rue de la Ville-l’Évêque, 75008 Paris, France, registered in Paris under number 433 115 904. Telephone: +33 1 73 50 20 00. Website: ${href(LIENS.scalewayContact.en)}.</p>
<p>The site and console currently use infrastructure in the Paris region (fr-par). This does not guarantee the location of every processing activity, access or backup, or the conditions of the future hosted service.</p>

<h2>Personal data and intellectual property</h2>
<p>For privacy enquiries: ${mail(LIENS.donneesPersonnelles)} or PULSE MYIT, Correspondant données personnelles, 38 route de Saint-Hilaire, 44190 Clisson, France. See our ${href('privacy.en.html', 'privacy policy')}.</p>
<p>PALMI source code is published at ${href(LIENS.code)} under the GNU AGPL version 3 only, subject to third-party component licences stated in the repository. Trademarks and logos belong to their respective owners; the code licence does not grant a general right to use trademarks.</p>`
}

/** Corps de la politique de confidentialité, anglais. Microsoft 365: account attached to Microsoft's Europe region (Killian's decision, 17/12/2026). */
function confidentialiteEn (_, actif) {
  const d = (k) => DUREES[k].en
  const ligneAttente = actif
    ? `
<tr><td><strong>Waitlist and website forms — only once active</strong>: email, company, number of devices, and where applicable consent record and technical security data.</td><td>Record the request and notify the person when SaaS becomes available; legitimate interest in responding. Separate promotional messages rely on consent where required and separately obtained, or legitimate interest where permitted, with a right to object.</td><td>Data is deleted no later than ${d('attentePlafond')} after sign-up, or ${d('attenteSuppression')} after the announcement if that date comes earlier. Separate marketing (newsletter, sales contact): ${d('prospection')} after collection or the prospect’s last contact; unsubscribe at any time.</td><td>Authorised staff; Scaleway for infrastructure; Brevo SAS (Paris trade register 498 019 298) for lists and messages. ALTCHA runs on our server.</td></tr>`
    : ''
  const puceBrevo = actif
    ? `
<li><strong>Waitlist and forms (Brevo), only once active</strong>: Brevo hosts data with OVH (France) and Google Cloud (Belgium). Under its data processing agreement, its sub-processors and group companies may access data from the United States (Cloudflare, Zendesk, Omni, Brevo Inc.) and India (Brevo CRM Solutions Ltd). These transfers rely on the EU–US Data Privacy Framework where applicable and on European Commission standard contractual clauses with supplementary measures.</li>`
    : ''
  const cookiesActif = actif
    ? `
<p><em>Once the forms are active:</em> the ALTCHA anti-bot check is served by our site and works by proof of work in your browser, without cookies or local storage. Submitted data is sent to our server, then to Brevo.</p>`
    : ''
  return `<h2>Controller and scope</h2>
<p>PULSE MYIT, SAS, 38 route de Saint-Hilaire, 44190 Clisson, France, is the controller for the processing described below when it determines its purposes and means. Contact: ${mail(LIENS.donneesPersonnelles)}. The hosted console is not yet open to the public.</p>

<div class="table-wrap">
<table>
<thead><tr><th scope="col">Processing and data</th><th scope="col">Purpose and legal basis</th><th scope="col">Retention</th><th scope="col">Recipients and providers</th></tr></thead>
<tbody>
<tr><td><strong>Site access and security</strong>: IP address, date and technical connection data, where logged.</td><td>Operate the site and detect incidents; legitimate interest in operating and securing the service.</td><td>Logs: ${d('journauxNavigation')} (planned configuration), unless an incident requires longer retention.</td><td>Authorised Pulse myIT staff, Aidalinfo and Scaleway as required for operations and hosting.</td></tr>
<tr><td><strong>Console accounts and security, authorised users</strong>: identity, email, credentials and connection data, roles, and multi-factor authentication data if enabled.</td><td>Manage and secure access; pre-contractual steps or contract performance where applicable, and legitimate interest in security.</td><td>Accounts: for the whole duration of the contract. At the end of the contract, data is returned on request; the active account is deleted after a period of ${d('suppressionFinContrat')} following Pulse myIT’s recording of the end of the contract, at the next run of the automatic purge, subject to data kept separately where the law or the defence of rights justifies it. The purge does not delete accounts that are members of another organisation, instance administrators, or accounts linked to a Stripe customer identifier. According to Scaleway, database backups follow a planned cycle of ${d('sauvegardesBase')}, with no promise of erasure by that date, subject to legal obligations. Signed contracts are kept for ${d('archivageContrat')} after the end of the contract, archived with their proof of signature and with restricted access, except in the event of a dispute (limitation period, Article 2224 of the Civil Code and L110-4 of the Commercial Code).</td><td>Authorised staff and administrators, Aidalinfo and Scaleway.</td></tr>
<tr><td><strong>Audit and sign-in log</strong>: each action in the console is logged with the date, action, target, result, IP address and the author’s email address.</td><td>Trace actions on managed devices and detect misuse; legitimate interest of Pulse myIT and its customers in securing the service.</td><td>${d('audit')} (security and traceability; the application’s default setting), then scheduled automatic purge. The same period applies to terminal session recordings and execution and deployment history.</td><td>Authorised staff and administrators, Aidalinfo and Scaleway.</td></tr>
<tr><td><strong>Service emails, authorised users</strong>: address, name where applicable, technical message content and delivery events.</td><td>Send invitations, notices and security messages; contract performance or pre-contractual steps where applicable, and legitimate interest in service security.</td><td>Account data as above; PALMI does not record deliveries in its database. According to Scaleway, Scaleway Transactional Email deletes message content once delivered and keeps sending metadata (sender, recipient, subject, status) while the sending domain is active.</td><td>Authorised staff and Scaleway Transactional Email.</td></tr>
<tr><td><strong>Email contact</strong>: address, name and contact details supplied, message and response.</td><td>Answer requests; legitimate interest in responding, or pre-contractual steps when a person asks for information before contracting.</td><td>Request without marketing: data deleted ${d('demandeCloture')} after the request is closed. Where the data is used for marketing: ${d('prospection')} after collection or the prospect’s last contact.</td><td>Authorised Pulse myIT staff and Microsoft, provider of the Microsoft 365 (Exchange Online) mailbox : Microsoft Ireland Operations Limited (Ireland).</td></tr>${ligneAttente}
</tbody>
</table>
</div>

<p><strong>Billing</strong>: the console currently processes no billing or payment data. The Stripe online subscription module exists in the software but is not enabled on the service. When online payment opens, it will go through Stripe (Stripe Payments Europe Limited, Ireland), for card payments and subscriptions, then through Stancer, a payment institution established in France, a solution planned afterwards. Online payments are not yet available. Card-processing arrangements will be specified before activation. Invoices and accounting records will be kept for ${d('comptabilite')} (Article L123-22 of the Commercial Code), once invoicing exists.</p>
<p>Only data needed to evidence an objection or consent, or meet a legal obligation, may be retained separately for a justified period. The periods stated are those provided for by the service configuration, and are not a finding that they have been carried out; those for processing not yet active will apply once it is activated. When customers manage data on their own devices, the customer is generally the controller; where Pulse myIT processes such data on the customer’s behalf, it follows the customer’s instructions and the applicable data-processing agreement, subject to actual roles.</p>

<h2>Recipients and international transfers</h2>
<p>Only authorised staff and providers receive the data needed for their work. The currently identified main infrastructure is in Scaleway’s Paris region. Server location alone does not exclude access or transfers outside the European Economic Area. The transfers identified to date are as follows.</p>
<ul>
<li><strong>Email (Microsoft 365)</strong>: the ${LIENS.courriel} mailbox is hosted by Microsoft 365 (Exchange Online). Our email uses Microsoft 365 (Microsoft Ireland Operations Limited); the account is associated with the Europe region. Microsoft and its sub-processors may process some data in the United States and in other countries where they operate. These transfers are governed by the European Commission’s standard contractual clauses and by Microsoft’s certification under the EU–US Data Privacy Framework, as provided in its data protection addendum (${href(LIENS.microsoftDpa, 'Microsoft Products and Services Data Protection Addendum')}), available on Microsoft’s website.</li>${puceBrevo}
<li><strong>Online payment (Stripe), planned</strong>: when online payment opens. Transfers to the United States (Stripe, Inc.) may occur; their safeguards will be specified before online payment opens.</li>
<li><strong>Hosting and email (Scaleway)</strong>: the site, the console and service emails (Scaleway Transactional Email) are hosted by Scaleway in the Paris region. Scaleway’s data processing agreement locates its services in the European Union and rules out any transfer outside the Union without prior notice; If a transfer outside the EEA became necessary, the people concerned would be informed of the destination countries and applicable safeguards. According to Scaleway, no Transactional Email data is replicated, cached or backed up outside the European Union. No transfer outside the EEA has been identified to date for these services.</li>
</ul>
<p>You may obtain a copy of the applicable safeguards by writing to ${mail(LIENS.donneesPersonnelles)}.</p>

<h2>Your rights</h2>
<p>Subject to applicable conditions, you may request access, rectification, erasure, restriction or object to processing, and request portability where applicable. You may withdraw consent at any time without affecting prior lawful processing, and object to direct marketing at any time free of charge. Contact ${mail(LIENS.donneesPersonnelles)} or write to the address above. You may also complain to the French supervisory authority, ${href(LIENS.cnil, 'CNIL')}.</p>

<h2>Cookies and local storage</h2>
<h3>This site</h3>
<p>{{SITE_URL}} sets no cookies. It uses no audience measurement and no browser local storage, and loads no third-party resources: fonts are served from the site itself. This was checked on 17 December 2026 on the published pages.</p>${cookiesActif}
<h3>The console</h3>
<p>The console at app.{{SITE_HOST}} uses no audience measurement, no advertising trackers and no third-party resources. It sets the following trackers, which are needed for it to work or to remember your interface choices:</p>
<ul>
<li>session cookie <code>__Secure-better-auth.session_token</code>, which keeps you signed in for 7 days, extended while you use the console;</li>
<li><code>__Secure-better-auth.two_factor</code>, for up to 10 minutes during a two-factor sign-in;</li>
<li><code>__Secure-better-auth.trust_device</code>, for 30 days, only if you ask not to enter the code again on this device;</li>
<li>short-lived technical cookies when an administrator acts on an account (1 hour) or when an MCP client signs out (5 minutes);</li>
<li><code>rmm_locale</code>, which remembers the interface language for 1 year;</li>
<li>local storage <code>rmm-color-mode</code>, which remembers the light or dark theme.</li>
</ul>
<p>These trackers are strictly necessary for the service or used to personalise the interface, so they do not require consent. Checked in the console code on 17 December 2026.</p>`
}

const BODIES = {
  fr: { 'mentions-legales': mentionsFr, confidentialite: confidentialiteFr },
  en: { 'mentions-legales': mentionsEn, confidentialite: confidentialiteEn }
}

/** Page complète : en-tête, sommaire, texte, pied, comme les pages de `juridique/` (juridique.css). */
function render (L, slug, actif) {
  const p = L.pages[slug]
  const c = L.chrome
  const fr = L.lang === 'fr'
  const up = '../../'
  const home = fr ? '../../' : '../../en/'
  const toc = c.toc_items.map(([s, text]) => {
    const own = L.pages[s]
    const target = own ? own.file.split('/').pop() : `../${s}.html`
    return `<li><a href="${target}"${s === slug ? ' aria-current="page"' : ''}${own || fr ? '' : ' hreflang="fr"'}>${text}</a></li>`
  }).join('\n        ')
  const foot = c.toc_items.map(([s, text]) => {
    const own = L.pages[s]
    const target = own ? own.file.split('/').pop() : `../${s}.html`
    return `<li><a href="${target}"${own || fr ? '' : ' hreflang="fr"'}>${text}</a></li>`
  }).join('\n        ')
  const canon = (file) => `{{SITE_URL}}/${file}`
  const frFile = (fr ? p : { file: p.alt }).file
  const enFile = (fr ? { file: p.alt } : p).file
  const body = BODIES[L.lang][slug](L, actif)
  return `<!doctype html>
<html lang="${L.lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${p.title} · PALMI</title>
<meta name="description" content="${p.description}">
${PROJET ? '<meta name="robots" content="noindex">\n' : ''}<meta name="theme-color" content="#2b0e34">
<link rel="canonical" href="${canon(p.file)}">
<link rel="alternate" hreflang="fr" href="${canon(frFile)}">
<link rel="alternate" hreflang="en" href="${canon(enFile)}">
<link rel="alternate" hreflang="x-default" href="${canon(frFile)}">
<link rel="icon" href="${up}palmi-tuile.svg" type="image/svg+xml">
<link rel="stylesheet" href="${up}palmi.css">
<link rel="stylesheet" href="../juridique.css">
</head>
<body>
<a class="skip" href="#contenu">${c.skip}</a>
<header class="top">
  <div class="wrap">
    <a class="brand" href="${home}" aria-label="${c.brand}"><svg viewBox="0 0 284.75 144.25" aria-hidden="true"><use href="${up}palmi-logos.svg#k-logo_inverse"/></svg></a>
    <a class="back" href="${home}">${c.back}</a>
  </div>
</header>
${PROJET ? `<div class="draft" role="note" data-draft>
  <div class="wrap">
    <p><strong>${c.draftTitle}</strong> ${c.draft}</p>
  </div>
</div>
` : ''}<main id="contenu">
  <div class="wrap">
    <nav class="toc" aria-label="${c.toc}">
      <h2>${c.toc}</h2>
      <ul>
        ${toc}
      </ul>
    </nav>
    <article class="doc">
      <h1>${p.h1}</h1>
${body.split('\n').map((l) => (l ? `      ${l}` : l)).join('\n')}
    </article>
  </div>
</main>
<footer class="foot">
  <div class="wrap">
    <div class="fgrid">
      <div><svg class="logo" viewBox="${c.logo.box}" role="img" aria-label="${c.logo.label}"><use href="${up}palmi-logos.svg#${c.logo.id}"/></svg></div>
      <nav aria-label="${c.pied}">
        <h2>${c.foot}</h2>
        <ul>
        <li><a href="${home}">${c.home}</a></li>
        ${foot}
        </ul>
      </nav>
    </div>
    <div class="fbot">
      <p>${c.foot1}</p>
      <p>${c.foot2}</p>
    </div>
  </div>
</footer>
</body>
</html>
`
}

/** Les quatre pages (fichier relatif à la racine publique → contenu). `actif` : formulaires actifs. */
export function pagesJuridiques (actif = FORMULAIRES_ACTIFS) {
  const out = new Map()
  for (const L of [FR, EN]) {
    for (const slug of Object.keys(L.pages)) out.set(L.pages[slug].file, render(L, slug, actif))
  }
  return out
}
