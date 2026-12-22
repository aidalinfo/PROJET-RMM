// Grille tarifaire de PALMI (issue #201 ; montants revus par #328, décision du 22/12/2026) : SEULE source des prix
// du site. Pages Tarifs, FAQ, page Hébergement, JSON-LD (`offers`) et llms.txt lisent ce fichier ; aucun
// prix n'est écrit ailleurs (tests/site.test.mjs le vérifie). Montants en centimes d'euro, hors taxes.
//
// Les CGV restent la règle de la commande : le service hébergé se commande sur devis, sans souscription en
// ligne. Le SaaS (cloud en libre-service) n'est pas encore ouvert (décision du 17/12/2026) : sa grille est
// affichée comme « tarifs prévus à l'ouverture », avec une liste d'attente ; le libre est disponible.
import { esc, formulaire, formulaireListeAttente } from './composants.mjs'
import { LIENS, TEXTES } from './textes.mjs'

export const TARIFS = {
  /** SaaS ouvert ? Tant que non : liste d'attente, offre cloud sans `availability` dans le JSON-LD (jamais `PreOrder` : ce n’est qu’une liste d’attente), aucun essai promis. */
  saasOuvert: false,
  devise: 'EUR',
  /** Tous les prix sont hors taxes (JSON-LD : `valueAddedTaxIncluded: false`). */
  ht: true,
  /** Offre cloud, hébergée par Pulse myIT : prix par appareil et par mois. */
  cloud: {
    mensuel: 229,
    annuel: 209,
    /** Tranche progressive : ce prix s'applique à chaque appareil au-delà du 100e, jusqu'au 500e (17/12/2026). */
    palier: { de: 101, a: 500, mensuel: 159, annuel: 145 },
    /** Au-delà : sur devis. */
    devisAuDela: 500
  },
  /** Libre, auto-hébergé : gratuit et illimité. */
  libre: 0,
  /**
   * Support du libre (#325, contenu validé le 22/12/2026) : prix par mois et par instance, puis une valeur par
   * ligne de SUPPORT.lignes. Les délais sont des objectifs, pas des garanties ; n'y ajouter aucune promesse.
   */
  support: [
    {
      prix: 7900,
      fr: { nom: 'Essentiel', contact: 'E-mail', reponse: '2 jours ouvrés', temps: '1 h par mois', misesAJour: 'Questions et diagnostic' },
      en: { nom: 'Essential', contact: 'Email', reponse: '2 business days', temps: '1 h per month', misesAJour: 'Questions and diagnosis' }
    },
    {
      prix: 15900,
      fr: { nom: 'Pro', contact: 'E-mail et visio', reponse: '1 jour ouvré', temps: '2 h par mois', misesAJour: 'Questions et diagnostic, et une mise à jour accompagnée par trimestre (1 h maximum, prise sur le temps inclus)' },
      en: { nom: 'Pro', contact: 'Email and video call', reponse: '1 business day', temps: '2 h per month', misesAJour: 'Questions and diagnosis, and one assisted update per quarter (1 h maximum, taken from the included time)' }
    }
  ],
  /** Exemples de facture mensuelle du SaaS, en nombre d'appareils (paiement mensuel et annuel). */
  exemples: [5, 25, 100, 250],
  /**
   * Boutons « liste d'attente SaaS » et « nous contacter » (accueil, Hébergement, Tarifs). `formulaire` : id de la
   * section de la page Tarifs (`page`) qui porte le formulaire relié à Brevo par la console (#205) ; le bouton
   * y mène. Nul : le bouton mène à l'adresse de contact. Ce courriel (`sujet`) reste affiché sous chaque formulaire,
   * repli quand la console est indisponible ou le script bloqué. Jamais de script, de clé ni d'identifiant de liste
   * ici : la politique de contenu du site reste inchangée.
   */
  boutons: {
    // libellés (fr, en) repris par l'accueil, la page Hébergement et la page Tarifs
    libelles: { listeAttente: { fr: 'Demander à rejoindre la liste d’attente SaaS', en: 'Request to join the SaaS waitlist' }, contact: { fr: 'Nous contacter', en: 'Contact us' } },
    /** Page des formulaires, par langue (chemin de la page `tarifs`, vérifié par tests/site.test.mjs). */
    page: { fr: '/tarifs/', en: '/en/pricing/' },
    listeAttente: { formulaire: 'liste-attente', sujet: { fr: 'Liste d’attente SaaS PALMI', en: 'PALMI SaaS waitlist' } },
    contact: { formulaire: 'nous-contacter', sujet: { fr: 'PALMI : contact', en: 'PALMI: contact' } }
  }
}

/**
 * Mention « serveur MCP et agents IA inclus » (#242, décision du 18/12/2026) : valable pour toutes les offres
 * (libre, SaaS, support). Une seule source : pages Tarifs et Agents IA, llms.txt et tests la lisent ici.
 * Ne promet rien d'autre : l'abonnement au fournisseur d'IA reste à la charge du client.
 */
export const MENTION_MCP = {
  fr: { inclus: 'Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d’agent IA.', fournisseur: 'L’abonnement au fournisseur d’IA reste à la charge du client.' },
  en: { inclus: 'MCP server and AI agents included, at no extra charge per user or per AI agent connection.', fournisseur: 'The subscription to the AI provider remains the customer’s own cost.' }
}

/** Libellés communs aux deux niveaux de support (#325). */
export const SUPPORT = {
  fr: {
    prix: (montant) => `${montant} HT par mois et par instance`,
    lignes: { contact: 'Contact', reponse: 'Première réponse visée', temps: 'Temps inclus', misesAJour: 'Mises à jour' },
    gratuit: 'Le logiciel reste gratuit et complet sans support.',
    limites: 'Au-delà du temps inclus : sur devis. Les délais sont des objectifs, pas des garanties.',
    note: 'Support du lundi au vendredi, de 9 h à 18 h (heure de Paris), hors jours fériés. Le temps non utilisé ne se reporte pas. Astreinte, développement et administration du serveur ou des appareils non compris. Contrat mensuel, résiliable avant chaque échéance.'
  },
  en: {
    prix: (montant) => `${montant} per month per instance, excluding VAT`,
    lignes: { contact: 'Contact', reponse: 'Target first response', temps: 'Included time', misesAJour: 'Updates' },
    gratuit: 'The software stays free and complete without support.',
    limites: 'Beyond the included time: on quotation. Response times are targets, not guarantees.',
    note: 'Support Monday to Friday, 9 am to 6 pm (Paris time), excluding public holidays. Unused time does not carry over. On-call duty, development and administration of the server or devices are not included. Monthly contract, cancellable before each renewal date.'
  }
}

/** Les deux niveaux de support côte à côte, empilés sous 900 px (cartes `.choix` des comparatifs). */
export function niveauxSupport (lang) {
  const s = SUPPORT[lang]
  // l'anglais colle les deux-points au mot ; le français les précède d'une espace (rendue insécable au rendu)
  const deuxPoints = lang === 'fr' ? ' : ' : ': '
  const carte = (n) => `<div class="choix palmi">
<h3>${n[lang].nom}${deuxPoints}${s.prix(eur(n.prix, lang))}</h3>
<ul>
${Object.entries(s.lignes).map(([cle, libelle]) => `<li><strong>${libelle}</strong>${deuxPoints}${n[lang][cle]}</li>`).join('\n')}
</ul>
</div>`
  return `<div class="verdict">
${TARIFS.support.map(carte).join('\n')}
</div>`
}

/**
 * Montant mensuel HT du SaaS pour `n` appareils, en centimes : les 100 premiers au prix de base, chacun des
 * suivants au prix de la tranche (progressif). `annuel` : prix du paiement annuel. Au-delà de 500 : devis.
 */
export function mensuelCloud (n, annuel = false) {
  const { palier, devisAuDela } = TARIFS.cloud
  if (!Number.isInteger(n) || n < 1 || n > devisAuDela) throw new Error(`hors grille : ${n} appareils (devis au-delà de ${devisAuDela})`)
  const base = annuel ? TARIFS.cloud.annuel : TARIFS.cloud.mensuel
  const tranche = annuel ? palier.annuel : palier.mensuel
  const premiers = Math.min(n, palier.de - 1)
  return premiers * base + (n - premiers) * tranche
}

/** Montant lisible : « 2,29 € » (fr) ou « €2.29 » (en) ; sans décimales pour 10 € et plus s'il est rond. */
export function eur (centimes, lang) {
  const whole = centimes % 100 === 0 && centimes >= 1000
  const n = (centimes / 100).toFixed(whole ? 0 : 2)
  return lang === 'fr' ? `${n.replace('.', ',')}\u00a0€` : `€${n}`
}

/**
 * Prix cités dans le texte des comparatifs (vs-fr.mjs, vs-en.mjs, vs-grille.json) : chaque jeton `{{P:clé}}`
 * est remplacé par le montant de la grille, au format des textes validés (« 2,29 € », « €2.29 »).
 */
export function prixDans (donnees, lang) {
  const { mensuel, annuel, palier } = TARIFS.cloud
  const centimes = {
    mensuel, annuel, palier: palier.mensuel, palierAnnuel: palier.annuel,
    cent: mensuelCloud(100), centParAn: mensuelCloud(100, true) * 12,
    exemple: mensuelCloud(250), exempleAnnuel: mensuelCloud(250, true)
  }
  const montant = (cle) => {
    if (!(cle in centimes)) throw new Error(`prix inconnu : ${cle}`)
    const [entier, decimales] = (centimes[cle] / 100).toFixed(2).split('.')
    const milliers = entier.replace(/\B(?=(\d{3})+$)/g, lang === 'fr' ? ' ' : ',')
    const nombre = decimales === '00' && centimes[cle] >= 1000 ? milliers : `${milliers}${lang === 'fr' ? ',' : '.'}${decimales}`
    return lang === 'fr' ? `${nombre} €` : `€${nombre}`
  }
  const remplace = (v) => {
    if (typeof v === 'string') return v.replace(/\{\{P:(\w+)\}\}/g, (_, cle) => montant(cle))
    if (Array.isArray(v)) return v.map(remplace)
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, remplace(x)]))
    return v
  }
  return remplace(donnees)
}

/** Boutons « liste d'attente SaaS » (principal) et « nous contacter » (secondaire), HTML prêt à insérer. */
export function boutonsAttente (lang) {
  const l = TARIFS.boutons.libelles
  return `<a class="btn btn-p" href="${esc(bouton('listeAttente', lang))}">${l.listeAttente[lang]}</a><a class="btn btn-s" href="${esc(bouton('contact', lang))}">${l.contact[lang]}</a>`
}

/** Adresse d'un bouton : la section du formulaire sur la page Tarifs, sinon le courriel de repli. */
export function bouton (cle, lang) {
  const b = TARIFS.boutons[cle]
  if (b.formulaire) {
    if (!/^[a-z][a-z0-9-]*$/.test(b.formulaire)) throw new Error(`formulaire ${cle} : id de section attendu`)
    return `${TARIFS.boutons.page[lang]}#${b.formulaire}`
  }
  return repli(cle, lang)
}

/** Courriel de repli d'un bouton : l'adresse de contact, avec le sujet du bouton. */
export function repli (cle, lang) {
  return `mailto:${LIENS.courriel}?subject=${encodeURIComponent(TARIFS.boutons[cle].sujet[lang])}`
}

/**
 * Formulaire d'une section de la page Tarifs (#205, #217) : liste d'attente SaaS ou contact (message obligatoire,
 * comme le veut la console). Repli par courriel : le paragraphe `.lead-repli` sert sans script (le script le
 * masque) ; avec le script, le lien suit le message d'erreur quand la console manque ou ne répond pas
 * (`data-fallback`). Pas de titre : la section en a un.
 */
export function formulaireTarifs (cle, lang) {
  const t = TEXTES[lang].lead
  const form = cle === 'listeAttente'
    ? formulaireListeAttente(lang, { title: undefined, fallback: repli(cle, lang) })
    : formulaire('contact', lang, {
      fallback: repli(cle, lang),
      button: t.contact.bouton,
      fields: [
        { name: 'firstName', label: t.contact.prenom, autocomplete: 'given-name' },
        { name: 'lastName', label: t.contact.nom, autocomplete: 'family-name' },
        { name: 'company', label: t.contact.societe, autocomplete: 'organization' },
        { name: 'message', label: t.contact.message, rows: 5, required: true }
      ]
    })
  return `<div class="lead-bloc">
${form}
<p class="lead-repli">${t.repli} <a href="${esc(repli(cle, lang))}">${LIENS.courriel}</a>.</p>
</div>`
}
