// Typographie française du site (issue #245) : une seule fonction, appliquée par le générateur à tout le
// texte FR produit. Avant « ? ! ; » une espace fine insécable (U+202F), avant « : » une espace insécable
// (U+00A0), après « une espace fine insécable. Sans cela, le signe passe seul à la ligne.
// Jamais touchés : <code>, <pre>, <script> (sauf données structurées), <style>, <textarea>, les attributs
// (sauf le `content` des balises <meta> de référencement), les adresses et les heures (aucune espace avant
// leur « : »).

export const FINE = '\u202f'
export const INSECABLE = '\u00a0'

/** Espaces sécables (ou espace insécable ordinaire) autour de la ponctuation haute. */
const ESP = '[ \\t\\r\\n\\u00a0\\u202f]+'
const AVANT_FINE = new RegExp(`${ESP}(?=[?!;»])`, 'g')
const AVANT_DEUX_POINTS = new RegExp(`${ESP}(?=:)`, 'g')
const APRES_GUILLEMET = new RegExp(`«${ESP}`, 'g')

/** Texte brut français : applique les quatre règles. */
export function typographieTexte (texte) {
  return texte
    .replace(AVANT_FINE, FINE)
    .replace(AVANT_DEUX_POINTS, INSECABLE)
    .replace(APRES_GUILLEMET, `«${FINE}`)
}

const OPAQUES = new Set(['code', 'pre', 'style', 'textarea', 'script'])
const META_TEXTE = /^(description|twitter:title|twitter:description|og:title|og:description|og:image:alt|twitter:image:alt)$/

/** Attribut `content` d'une balise <meta> de description ou de partage : texte lisible, donc corrigé. */
function meta (balise) {
  const nom = /\b(?:name|property)="([^"]*)"/.exec(balise)?.[1]
  if (!nom || !META_TEXTE.test(nom)) return balise
  return balise.replace(/(\bcontent=")([^"]*)(")/, (_, a, v, b) => `${a}${typographieTexte(v)}${b}`)
}

/**
 * Fragment ou page HTML en français : corrige le texte des nœuds, les données structurées JSON-LD et les
 * `content` des <meta> de description, rien d'autre.
 */
export function typographieHtml (html) {
  let opaque = null // nom de la balise ouverte dont le contenu est intouchable
  let ldjson = false
  let sortie = ''
  const re = /<!--[\s\S]*?-->|<[^>]*>|[^<]+|</g
  for (const m of html.matchAll(re)) {
    const jeton = m[0]
    if (jeton.startsWith('<!--')) { sortie += jeton; continue }
    if (jeton.length > 1 && jeton.startsWith('<') && jeton.endsWith('>')) {
      const ouvrante = /^<([a-zA-Z][\w-]*)/.exec(jeton)
      const fermante = /^<\/([a-zA-Z][\w-]*)/.exec(jeton)
      if (opaque === null && ouvrante && OPAQUES.has(ouvrante[1].toLowerCase()) && !/\/>$/.test(jeton)) {
        opaque = ouvrante[1].toLowerCase()
        ldjson = opaque === 'script' && /type="application\/ld\+json"/.test(jeton)
      } else if (opaque !== null && fermante && fermante[1].toLowerCase() === opaque) {
        opaque = null
        ldjson = false
      }
      sortie += ouvrante && ouvrante[1].toLowerCase() === 'meta' ? meta(jeton) : jeton
      continue
    }
    sortie += opaque === null || ldjson ? typographieTexte(jeton) : jeton
  }
  return sortie
}

/** Texte brut Markdown (llms*.txt) : corrige tout sauf les blocs clôturés et les extraits `en code`. */
export function typographieMarkdown (texte) {
  return texte.split(/(```[\s\S]*?```|`[^`\n]*`|\]\([^)\s]*\))/g)
    .map((morceau, i) => (i % 2 === 1 ? morceau : typographieTexte(morceau)))
    .join('')
}
