// Textes communs du site (menus, pied, appels) et liens sortants, en français et en anglais (issue #178).
// Aucune adresse du site ici : les adresses absolues passent par le jeton {{SITE_URL}} (serve.mjs).

/** Page d'installation du site dans la langue de la page (jamais en dur dans un contenu traduit). */
export const lienInstallation = (lang) => (lang === 'en' ? LIENS.installationEn : LIENS.installation)

/** Liens sortants : dépôt public, documentation, contribution, contact (SECURITY.md, mentions légales). */
export const LIENS = {
  code: 'https://github.com/pulsemyit/Palmi',
  docs: 'https://github.com/pulsemyit/Palmi/tree/main/docs',
  aide: 'https://github.com/pulsemyit/Palmi/tree/main/packages/user-docs/content',
  /** Documentation d'auto-hébergement du site (issue #211) : page d'installation, en français puis en anglais. */
  installation: '/documentation/installation/',
  installationEn: '/en/docs/installation/',
  /** Guide d'installation du dépôt : la référence détaillée. */
  installationDepot: 'https://github.com/pulsemyit/Palmi/blob/main/docs/exploitation/installation.md',
  contribuer: 'https://github.com/pulsemyit/Palmi/blob/main/CONTRIBUTING.md',
  securite: 'https://github.com/pulsemyit/Palmi/blob/main/SECURITY.md',
  signalement: 'https://github.com/pulsemyit/Palmi/security/advisories/new',
  licence: 'https://github.com/pulsemyit/Palmi/blob/main/LICENSE',
  notice: 'https://github.com/pulsemyit/Palmi/blob/main/NOTICE',
  courriel: 'hello@pulsemyit.fr',
  /** Contact données personnelles (projet de pages juridiques, issue #221). */
  donneesPersonnelles: 'donnees.personnelles@pulsemyit.fr',
  /** Contact de l'hébergeur (Scaleway), mentions légales, par langue. */
  scalewayContact: { fr: 'https://www.scaleway.com/fr/contact/', en: 'https://www.scaleway.com/en/contact/' },
  /** Avenant de protection des données de Microsoft (politique de confidentialité). */
  microsoftDpa: 'https://www.microsoft.com/licensing/docs/view/Microsoft-Products-and-Services-Data-Protection-Addendum-DPA',
  /** Réclamation auprès de l'autorité de contrôle (CNIL), politique de confidentialité. */
  cnil: 'https://www.cnil.fr/fr/plaintes',
  /** Site de l'éditeur et son organisation GitHub (« pulsemyit »), pour le JSON-LD Organization. */
  editeur: 'https://www.pulsemyit.fr',
  editeurGithub: 'https://github.com/pulsemyit',
  licenceAgpl: 'https://www.gnu.org/licenses/agpl-3.0.html',
  /** Pages du menu principal, dans l'ordre. */
  menu: ['fonctionnalites', 'msp', 'securite', 'open-source', 'hebergement', 'tarifs', 'comparatifs', 'faq'],
  /** Colonne « Produit » du pied. */
  piedProduit: ['fonctionnalites', 'msp', 'securite', 'hebergement', 'tarifs', 'comparatifs', 'faq'],
  /** Liens de la page 404. */
  introuvable: ['accueil', 'fonctionnalites', 'faq']
}

const JURIDIQUE_FR = [
  ['mentions-legales', 'Mentions légales'], ['confidentialite', 'Confidentialité'], ['cgu', 'CGU'],
  ['cgv', 'CGV'], ['annexe-rgpd', 'Annexe RGPD'], ['conditions', 'Conditions du site']
]

export const TEXTES = {
  fr: {
    locale: 'fr_FR',
    skip: 'Aller au contenu',
    logoAccueil: 'PALMI, accueil',
    logoSignature: 'PALMI, Vos infrastructures, en main.',
    menu: 'Menu',
    menuOuvrir: 'Ouvrir le menu',
    menuFermer: 'Fermer le menu',
    autreLangue: { court: 'EN', long: 'English', aria: 'EN, English version' },
    voirCode: 'Voir le code',
    github: 'GitHub',
    installer: 'Installer PALMI',
    codeSource: 'Code source',
    documentation: 'Documentation',
    contribuer: 'Contribuer',
    offreHebergee: 'Offre hébergée',
    vulnerabilite: 'Signaler une vulnérabilité',
    porte: 'Un projet porté par Pulse myIT',
    donneesFictives: 'Écrans de la console : données fictives',
    filAriane: 'Fil d’Ariane',
    enSavoirPlus: 'Découvrir',
    enBref: 'En bref',
    majLe: 'Mis à jour le',
    mois: ['janvier', 'février', 'mars', 'avril', 'mai', 'juin', 'juillet', 'août', 'septembre', 'octobre', 'novembre', 'décembre'],
    toutesFonctions: 'Toutes les fonctionnalités',
    retour: 'Retour à',
    voirAussi: 'À lire aussi :',
    planDuSite: 'Plan du site',
    // Formulaires reliés à Brevo par la console (issue #205) ; composant `formulaire` de composants.mjs.
    lead: {
      email: 'Adresse e-mail', envoyer: 'Envoyer', ne_pas_remplir: 'Ne pas remplir',
      ok: 'Merci, c’est bien enregistré.', erreur: 'L’envoi a échoué, réessayez dans un instant.',
      invalide: 'Vérifiez l’adresse e-mail et les champs du formulaire.', consentement: 'Cochez la case pour accepter.',
      limite: 'Trop d’envois depuis votre adresse, réessayez plus tard.', indisponible: 'Ce formulaire n’est pas disponible pour le moment.',
      attente: 'Envoi en cours…', captcha: 'Cochez « Je ne suis pas un robot » avant d’envoyer.',
      newsletter: { titre: 'Recevoir les nouvelles de PALMI', bouton: 'S’inscrire' },
      listeAttente: { titre: 'Liste d’attente du SaaS', bouton: 'Demander à rejoindre la liste d’attente SaaS', societe: 'Société', appareils: 'Nombre d’appareils à gérer' },
      contact: { bouton: 'Envoyer le message', prenom: 'Prénom', nom: 'Nom', societe: 'Société', message: 'Votre message' },
      repli: 'Le formulaire ne s’envoie pas ? Écrivez-nous à', ecrire: 'Écrivez-nous à'
    },
    pied: { fonctions: 'Fonctions', produit: 'Produit', communaute: 'Communauté', legal: 'Informations légales', phrase: 'Console libre d’administration et de prise en main à distance du parc, sous licence AGPL-3.0.' },
    juridique: JURIDIQUE_FR,
    voisines: { kick: 'Aller plus loin', titre: 'Autres fonctions' },
    final: {
      titre: 'Lisez le code avant de l’installer.',
      texte: 'Documentation, guide de contribution et code de conduite sont publics. Les vulnérabilités se signalent en privé.',
      code: 'Voir le code source sur GitHub'
    },
    ogAlt: 'PALMI, Vos infrastructures, en main. Logiciel libre sous AGPL-3.0.',
    logiciel: {
      description: 'Console libre (AGPL-3.0) d’administration et de prise en main à distance du parc : bureau distant, terminal, scripts, déploiements, correctifs et journaux Windows, journal d’audit, organisation par organisation.',
      categorie: 'Administration et prise en main à distance du parc',
      systemes: 'Windows, Linux, macOS, Android',
      offres: { libre: 'Libre (auto-hébergé)', cloud: 'SaaS (ouverture prévue)', unite: 'par appareil et par mois' }
    }
  },
  en: {
    locale: 'en_US',
    skip: 'Skip to content',
    logoAccueil: 'PALMI, home',
    logoSignature: 'PALMI',
    menu: 'Menu',
    menuOuvrir: 'Open the menu',
    menuFermer: 'Close the menu',
    autreLangue: { court: 'FR', long: 'Français', aria: 'FR, version française' },
    voirCode: 'View the code',
    github: 'GitHub',
    installer: 'Install PALMI',
    codeSource: 'Source code',
    documentation: 'Documentation',
    contribuer: 'Contribute',
    offreHebergee: 'Hosted offer',
    vulnerabilite: 'Report a vulnerability',
    porte: 'A project backed by Pulse myIT',
    donneesFictives: 'Console screens: sample data',
    filAriane: 'Breadcrumb',
    enSavoirPlus: 'Discover',
    enBref: 'In brief',
    majLe: 'Updated',
    mois: ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'],
    toutesFonctions: 'All features',
    retour: 'Back to',
    voirAussi: 'See also:',
    planDuSite: 'Site map',
    // Forms connected to Brevo through the console (issue #205); `formulaire` component in composants.mjs.
    lead: {
      email: 'Email address', envoyer: 'Send', ne_pas_remplir: 'Leave empty',
      ok: 'Thank you, you are on the list.', erreur: 'Sending failed, please try again in a moment.',
      invalide: 'Check the email address and the form fields.', consentement: 'Tick the box to agree.',
      limite: 'Too many submissions from your address, try again later.', indisponible: 'This form is not available right now.',
      attente: 'Sending…', captcha: 'Tick “I’m not a robot” before sending.',
      newsletter: { titre: 'Get PALMI news', bouton: 'Subscribe' },
      listeAttente: { titre: 'SaaS waitlist', bouton: 'Request to join the SaaS waitlist', societe: 'Company', appareils: 'Number of devices to manage' },
      contact: { bouton: 'Send the message', prenom: 'First name', nom: 'Last name', societe: 'Company', message: 'Your message' },
      repli: 'Form not sending? Write to us at', ecrire: 'Write to us at'
    },
    pied: { fonctions: 'Features', produit: 'Product', communaute: 'Community', legal: 'Legal (in French)', phrase: 'Open-source console to manage and remotely control your fleet, under the AGPL-3.0 license.' },
    juridique: [
      ['mentions-legales', 'Legal notice'], ['confidentialite', 'Privacy'], ['cgu', 'Terms of use'],
      ['cgv', 'Terms of sale'], ['annexe-rgpd', 'GDPR appendix'], ['conditions', 'Site terms']
    ],
    voisines: { kick: 'Go further', titre: 'Other features' },
    final: {
      titre: 'Read the code before you install it.',
      texte: 'Documentation, contribution guide and code of conduct are public. Vulnerabilities are reported privately.',
      code: 'View the source code on GitHub'
    },
    ogAlt: 'PALMI, Your infrastructure, in hand. Open-source software under AGPL-3.0.',
    logiciel: {
      description: 'Open-source (AGPL-3.0) console to manage and remotely control your fleet: remote desktop, terminal, scripts, deployments, Windows updates and event logs, audit log, one organization at a time.',
      categorie: 'Remote management and remote control of computers',
      systemes: 'Windows, Linux, macOS, Android',
      offres: { libre: 'Open source (self-hosted)', cloud: 'SaaS (planned)', unite: 'per device per month' }
    }
  }
}
