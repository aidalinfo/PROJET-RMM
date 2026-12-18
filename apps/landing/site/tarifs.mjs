// Grille tarifaire de PALMI (issue #201, décision du commanditaire du 17/12/2026) : SEULE source des prix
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
    mensuel: 150,
    annuel: 125,
    moisOfferts: 2,
    /** Tranche progressive : ce prix s'applique à chaque appareil au-delà du 100e, jusqu'au 500e (17/12/2026). */
    palier: { de: 101, a: 500, mensuel: 100, annuel: 85 },
    /** Au-delà : sur devis. */
    devisAuDela: 500
  },
  /** Prix fondateur : par appareil et par mois. */
  fondateur: { prix: 100, organisations: 50, moisGarantis: 24 },
  /** Libre, auto-hébergé : gratuit et illimité. */
  libre: 0,
  /** Support du libre : par mois et par instance. */
  support: [4900, 9900],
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

/** Montant lisible : « 1,50 € » (fr) ou « €1.50 » (en) ; sans décimales pour 10 € et plus s'il est rond. */
export function eur (centimes, lang) {
  const whole = centimes % 100 === 0 && centimes >= 1000
  const n = (centimes / 100).toFixed(whole ? 0 : 2)
  return lang === 'fr' ? `${n.replace('.', ',')}\u00a0€` : `€${n}`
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
