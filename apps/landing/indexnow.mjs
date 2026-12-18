// Soumission des adresses du site à IndexNow (Bing, Yandex…), issue #226.
//
//   node apps/landing/indexnow.mjs --dry-run      affiche ce qui serait envoyé, n'envoie rien
//   node apps/landing/indexnow.mjs                lit le sitemap publié et soumet ses adresses
//   node apps/landing/indexnow.mjs --sitemap <fichier|URL>
//
// L'hôte est dérivé de l'adresse du site (`SITE_URL` de serve.mjs, ou `LANDING_SITE_URL`), jamais écrit ici.
// La clé (site/indexnow.mjs) est publique ; son fichier `<clé>.txt` est servi à la racine du site.
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { SITE_URL, renderPage, siteUrl } from './serve.mjs'
import { INDEXNOW_KEY } from './site/indexnow.mjs'

export const ENDPOINT = 'https://api.indexnow.org/indexnow'
/** Plafond du protocole : 10 000 adresses par requête. */
export const MAX_URLS = 10000

/** Adresses `<loc>` d'un sitemap (les `xhtml:link` hreflang n'en sont pas : ce sont des attributs). */
export function urlsFromSitemap (xml) {
  const decode = (s) => s.replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&apos;/g, "'")
  return [...xml.replace(/<!--[\s\S]*?-->/g, '').matchAll(/<loc>\s*([^<]+?)\s*<\/loc>/g)].map((m) => decode(m[1]))
}

/** Corps(s) de requête IndexNow : seules les adresses de l'hôte du site sont admises, dédoublonnées. */
export function buildPayloads (site, urls, key = INDEXNOW_KEY) {
  const origin = siteUrl(site)
  const host = new URL(origin).host
  const own = [...new Set(urls)].filter((u) => new URL(u).host === host)
  if (own.length === 0) throw new Error(`aucune adresse de ${host} dans le sitemap`)
  const payloads = []
  for (let i = 0; i < own.length; i += MAX_URLS) {
    payloads.push({ host, key, keyLocation: `${origin}/${key}.txt`, urlList: own.slice(i, i + MAX_URLS) })
  }
  return payloads
}

async function readSitemap (source, fetchImpl, origin) {
  if (/^https?:\/\//.test(source)) {
    const res = await fetchImpl(source)
    if (!res.ok) throw new Error(`sitemap illisible : ${source} (${res.status})`)
    return res.text()
  }
  // fichier engagé : le jeton d'adresse est remplacé comme le fait serve.mjs à chaque réponse
  return renderPage(await readFile(source, 'utf8'), origin)
}

/**
 * Lit le sitemap et soumet les adresses. `dryRun` : ne fait aucune requête vers IndexNow.
 * Retourne les corps construits et, hors essai à blanc, le statut de chaque réponse.
 */
export async function submit ({ site = SITE_URL, sitemap, dryRun = false, fetchImpl = fetch, endpoint = ENDPOINT } = {}) {
  const origin = siteUrl(site)
  const xml = await readSitemap(sitemap ?? `${origin}/sitemap.xml`, fetchImpl, origin)
  const payloads = buildPayloads(origin, urlsFromSitemap(xml))
  const statuses = []
  if (!dryRun) {
    for (const body of payloads) {
      const res = await fetchImpl(endpoint, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json; charset=utf-8' },
        body: JSON.stringify(body)
      })
      // 200 : reçu ; 202 : reçu, clé en cours de validation. Le reste est un échec (400, 403, 422, 429).
      if (res.status !== 200 && res.status !== 202) throw new Error(`IndexNow a refusé la soumission (${res.status})`)
      statuses.push(res.status)
    }
  }
  return { payloads, statuses }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const args = process.argv.slice(2)
  const i = args.indexOf('--sitemap')
  const sitemap = i >= 0 ? args[i + 1] : undefined
  const dryRun = args.includes('--dry-run')
  const site = process.env.LANDING_SITE_URL || SITE_URL
  try {
    const { payloads, statuses } = await submit({ site, sitemap, dryRun })
    const total = payloads.reduce((n, p) => n + p.urlList.length, 0)
    if (dryRun) {
      console.log(`essai à blanc : ${total} adresses de ${payloads[0].host} seraient soumises à ${ENDPOINT}, rien n'est envoyé`)
      for (const u of payloads.flatMap((p) => p.urlList)) console.log(`  ${u}`)
    } else {
      console.log(`${total} adresses soumises à IndexNow (réponses : ${statuses.join(', ')})`)
    }
  } catch (err) {
    console.error(err.message)
    process.exitCode = 1
  }
}
