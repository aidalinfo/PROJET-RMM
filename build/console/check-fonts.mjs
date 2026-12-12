// Vérifie la sortie de `nuxt build` : les polices du brandbook PALMI (Geist 400/500/600, Geist Mono
// 400/500) sont déclarées par des `@font-face` dont la source est un fichier PRÉSENT dans la sortie
// (aucune URL externe). Une police que le fournisseur local de @nuxt/fonts n'aurait pas trouvée ne
// fait qu'un avertissement au build : cette vérification en fait une erreur.
//
// Usage : node build/console/check-fonts.mjs <répertoire .output>
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'

const output = process.argv[2]
if (!output) {
  console.error('usage : check-fonts.mjs <répertoire .output>')
  process.exit(2)
}
const publicDir = join(output, 'public')

// Doit rester égal à `fonts.families` de apps/console/nuxt.config.ts (garde :
// apps/console/tests/unit/offline-build.spec.ts).
const EXPECTED = { 'Geist': [400, 500, 600], 'Geist Mono': [400, 500] }

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) yield* walk(path)
    else yield path
  }
}

const faces = []
for (const path of walk(publicDir)) {
  if (!path.endsWith('.css')) continue
  const css = readFileSync(path, 'utf8')
  for (const match of css.matchAll(/@font-face\s*\{([^}]*)\}/g)) {
    const body = match[1]
    const family = body.match(/font-family:\s*["']?([^;"']+)["']?/)?.[1]?.trim()
    const weight = body.match(/font-weight:\s*([^;]+)/)?.[1]?.trim()
    const urls = [...body.matchAll(/url\(\s*["']?([^"')]+)["']?\s*\)/g)].map((m) => m[1])
    faces.push({ family, weight, urls, file: path })
  }
}

const errors = []
for (const face of faces) {
  for (const url of face.urls) {
    if (/^[a-z]+:/i.test(url) || url.startsWith('//')) errors.push(`${face.family} : source externe ${url}`)
  }
}
for (const [family, weights] of Object.entries(EXPECTED)) {
  for (const weight of weights) {
    const face = faces.find((f) => f.family === family && f.weight === String(weight))
    if (!face) {
      errors.push(`${family} ${weight} : aucun @font-face`)
      continue
    }
    // URL absolue (depuis la racine publique) ou relative à la feuille de style (`../fonts/…`).
    const present = face.urls
      .filter((url) => !/^[a-z]+:/i.test(url) && !url.startsWith('//'))
      .filter((url) => {
        const path = url.split(/[?#]/)[0]
        return existsSync(path.startsWith('/') ? join(publicDir, path) : resolve(dirname(face.file), path))
      })
    if (present.length === 0) errors.push(`${family} ${weight} : fichier absent de la sortie (${face.urls.join(', ')})`)
    else console.log(`${family} ${weight} : ${present[0]}`)
  }
}

if (errors.length > 0) {
  console.error('polices de la console non conformes :')
  for (const error of errors) console.error(`  - ${error}`)
  process.exit(1)
}
