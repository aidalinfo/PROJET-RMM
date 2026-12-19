// Typographie française (issue #245) : aucune espace sécable avant ? ! ; : » ni après «, hors code.
import { strict as assert } from 'node:assert'
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { FINE, INSECABLE, typographieHtml, typographieMarkdown, typographieTexte } from '../site/typographie.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const AVANT = /[ \t\r\n]+[?!;»:]|«[ \t\r\n]/

function htmlFr (dir = ROOT) {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n)
    if (n === 'en' || n === 'vendor' || n === 'node_modules' || n === 'tests') return []
    if (n.endsWith('.en.html')) return [] // aperçu anglais du projet juridique (#221)
    return statSync(p).isDirectory() ? htmlFr(p) : n.endsWith('.html') ? [p] : []
  })
}

/** Texte des nœuds, sans <code>, <pre>, <script>, <style>, attributs ni commentaires. */
const noeuds = (html) => html
  .replace(/<!--[\s\S]*?-->/g, '').replace(/<(code|pre|script|style|svg)\b[\s\S]*?<\/\1>/g, '').replace(/<[^>]+>/g, '\u0000')

test('la fonction pose les espaces insécables et laisse adresses, heures et code', () => {
  assert.equal(typographieTexte('Pourquoi ? Oui ! Vu ; dit : « ok »'), `Pourquoi${FINE}? Oui${FINE}! Vu${FINE}; dit${INSECABLE}: «${FINE}ok${FINE}»`)
  assert.equal(typographieTexte('https://a.fr à 10:05'), 'https://a.fr à 10:05')
  const h = typographieHtml('<p>Qui ?</p><code>a ? b : c</code><pre>x ?</pre><script>if (a ? b : c) {}</script><style>a ;b</style><a href="/x ?y : z">Où ?</a>')
  assert.equal(h, `<p>Qui${FINE}?</p><code>a ? b : c</code><pre>x ?</pre><script>if (a ? b : c) {}</script><style>a ;b</style><a href="/x ?y : z">Où${FINE}?</a>`)
  assert.equal(typographieHtml('<meta name="description" content="Quoi ?"><meta name="robots" content="a ?">'), `<meta name="description" content="Quoi${FINE}?"><meta name="robots" content="a ?">`)
  assert.equal(typographieMarkdown('Quoi ? `a ?` [x](http://a)'), `Quoi${FINE}? \`a ?\` [x](http://a)`)
})

test('aucune page FR ne contient d’espace sécable avant ? ! ; : » ni après « (hors code)', () => {
  const pages = htmlFr()
  assert.ok(pages.length > 40, `pages FR trouvées : ${pages.length}`)
  for (const f of pages) {
    const m = AVANT.exec(noeuds(readFileSync(f, 'utf8')))
    assert.ok(!m, `${f} : espace sécable près de « ${m?.[0].trim()} »`)
  }
})

test('llms.txt et llms-full.txt : partie française sans espace sécable avant ? ! ; : »', () => {
  for (const f of ['llms.txt', 'llms-full.txt']) {
    const fr = readFileSync(join(ROOT, f), 'utf8').split(/\n## English\n|\n# [^\n]*\nURL: [^\n]*\/en\//)[0].replace(/```[\s\S]*?```/g, '')
    const m = /[ \t]+[?!;»]| :[ \n]|«[ \t]/.exec(fr.split('\n').filter((l) => !/^\s*[-#>]?\s*\[?[A-Za-z0-9 ,.'’-]+\]?/.test(l) || true).join('\n'))
    assert.ok(!m, `${f} : « ${m?.[0]} »`)
  }
})
