// Agents PALMI téléchargeables (issue #212) : libellés et canaux. Adresses et version viennent de
// telechargements.mjs (seul endroit où sont écrits le serveur de releases, la version et les canaux, #211).
import { V, adresseRelease } from './telechargements.mjs'
import { MENTION_MCP } from './tarifs.mjs'

/** Version publique des agents : celle de telechargements.mjs (une seule source). */
export const AGENTS_VERSION = V

/**
 * Le texte des comparatifs, relu le 17/12/2026, citait la version 0.16.0 (et « version 0.16 »). Les affirmations qui
 * l'accompagnent (téléchargement public, sans compte, SHA-256, macOS non notarisé) valent pour la version publiée :
 * elle remplace la version relue, preuve dans docs/preuves/comparatifs/.
 */
export function versionPubliee (donnees) {
  const mineure = V.split('.').slice(0, 2).join('.')
  return JSON.parse(JSON.stringify(donnees).replaceAll('0.16.0', V).replaceAll('version 0.16', `version ${mineure}`))
}

/**
 * Mention MCP : la phrase des comparatifs est celle de la page Tarifs (`MENTION_MCP`, issue #242), jamais une
 * variante : le texte relu porte une valeur de remplacement, remplacée ici par la source unique.
 */
export function mentionMcp (donnees, lang) {
  const litteral = lang === 'fr'
    ? "Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client."
    : "MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility."
  const m = MENTION_MCP[lang]
  return JSON.parse(JSON.stringify(donnees).replaceAll(litteral, `${m.inclus} ${m.fournisseur}`))
}

/** Un lien par fichier : libellé français, libellé anglais, canal de release. */
export const AGENTS = [
  { fr: 'Windows x64', en: 'Windows x64', canal: 'windows-x64' },
  { fr: 'Windows arm64', en: 'Windows arm64', canal: 'windows-arm64' },
  { fr: 'Linux, paquets .deb et .rpm', en: 'Linux .deb and .rpm packages', canal: 'linux-paquets' },
  { fr: 'Linux x86_64, binaire', en: 'Linux x86_64 binary', canal: 'linux-x86_64' },
  { fr: 'Linux aarch64, binaire', en: 'Linux aarch64 binary', canal: 'linux-aarch64' },
  { fr: 'macOS (non notarisé)', en: 'macOS (not notarized)', canal: 'macos' },
  { fr: 'Android (APK)', en: 'Android (APK)', canal: 'android' }
].map((a) => ({ ...a, href: adresseRelease(a.canal, AGENTS_VERSION) }))

/** Bloc commun « Télécharger les agents PALMI » (texte validé). */
export const BLOC_AGENTS = {
  fr: {
    titre: 'Télécharger les agents PALMI',
    texte: `Les agents PALMI ${AGENTS_VERSION} sont téléchargeables publiquement, sans compte, avec l'empreinte SHA-256 de chaque fichier. L'agent macOS n'est pas notarisé par Apple.`
  },
  en: {
    titre: 'Download the PALMI agents',
    texte: `PALMI ${AGENTS_VERSION} agents are publicly downloadable, with no account, with the SHA-256 fingerprint of each file. The macOS agent is not notarized by Apple.`
  }
}
