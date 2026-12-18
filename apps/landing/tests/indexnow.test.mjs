// IndexNow (issue #226) : fichier de clé servi à la racine, adresses tirées du sitemap, hôte dérivé de
// l'adresse du site, essai à blanc sans requête. Rien n'est jamais envoyé à IndexNow par ces tests.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { SITE_URL } from '../serve.mjs'
import { generate } from '../site/generer.mjs'
import { INDEXNOW_KEY } from '../site/indexnow.mjs'
import { ENDPOINT, MAX_URLS, buildPayloads, submit, urlsFromSitemap } from '../indexnow.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const SITEMAP = `${ROOT}sitemap.xml`
const noNetwork = async () => { throw new Error('aucune requête réseau attendue') }

test('la clé est un jeton IndexNow valide et son fichier ne contient qu’elle, engagé et généré', () => {
  assert.match(INDEXNOW_KEY, /^[a-zA-Z0-9-]{8,128}$/)
  assert.equal(generate().get(`${INDEXNOW_KEY}.txt`), INDEXNOW_KEY)
  assert.equal(readFileSync(`${ROOT}${INDEXNOW_KEY}.txt`, 'utf8'), INDEXNOW_KEY)
})

test('les adresses viennent des <loc> du sitemap, pas des liens hreflang', () => {
  const xml = readFileSync(SITEMAP, 'utf8')
  const urls = urlsFromSitemap(xml)
  assert.equal(urls.length, [...xml.matchAll(/<loc>/g)].length)
  assert.ok(urls.length > 10)
  assert.ok(urls.every((u) => u.startsWith('{{SITE_URL}}/')))
  assert.deepEqual(urlsFromSitemap('<urlset><url><loc>https://a.test/?x=1&amp;y=2</loc></url></urlset>'), ['https://a.test/?x=1&y=2'])
})

test('l’hôte et l’emplacement de la clé sont dérivés de l’adresse du site, jamais écrits en dur', () => {
  const [p] = buildPayloads('https://preprod.example.org', ['https://preprod.example.org/a/', 'https://preprod.example.org/a/', 'https://autre.example.net/b/'])
  assert.equal(p.host, 'preprod.example.org')
  assert.equal(p.keyLocation, `https://preprod.example.org/${INDEXNOW_KEY}.txt`)
  assert.deepEqual(p.urlList, ['https://preprod.example.org/a/'])
  assert.throws(() => buildPayloads('https://preprod.example.org', ['https://autre.example.net/']), /aucune adresse/)
  const lots = buildPayloads('https://a.test', Array.from({ length: MAX_URLS + 1 }, (_, i) => `https://a.test/${i}`))
  assert.deepEqual(lots.map((l) => l.urlList.length), [MAX_URLS, 1])
})

test('--dry-run : le sitemap local est lu, le corps est construit, aucune requête n’est faite', async () => {
  const xml = readFileSync(SITEMAP, 'utf8').split('{{SITE_URL}}').join(SITE_URL)
  const res = await submit({ site: SITE_URL, sitemap: SITEMAP, dryRun: true, fetchImpl: noNetwork })
  assert.deepEqual(res.statuses, [])
  assert.equal(res.payloads.length, 1)
  assert.equal(res.payloads[0].host, new URL(SITE_URL).host)
  assert.equal(res.payloads[0].urlList.length, new Set(urlsFromSitemap(xml)).size)
})

test('sans --dry-run : un POST JSON par lot vers IndexNow, un refus fait échouer', async () => {
  const calls = []
  const fetchImpl = async (url, init) => { calls.push({ url, init }); return { ok: true, status: 200, text: async () => '<urlset><url><loc>https://a.test/x/</loc></url></urlset>' } }
  const res = await submit({ site: 'https://a.test', dryRun: false, fetchImpl })
  assert.equal(calls[0].url, 'https://a.test/sitemap.xml') // sitemap publié
  assert.equal(calls[1].url, ENDPOINT)
  assert.equal(calls[1].init.method, 'POST')
  assert.deepEqual(JSON.parse(calls[1].init.body).urlList, ['https://a.test/x/'])
  assert.deepEqual(res.statuses, [200])
  const refuse = async (url) => (url === ENDPOINT ? { ok: false, status: 403 } : { ok: true, status: 200, text: async () => '<loc>https://a.test/x/</loc>' })
  await assert.rejects(submit({ site: 'https://a.test', fetchImpl: refuse }), /403/)
})
