// Contexte de construction de l'image de la landing : chaque source d'un COPY de build/landing/Dockerfile
// existe et n'est pas exclue par build/landing/Dockerfile.dockerignore. Sans ce test, une exclusion oubliée
// (apps/landing/package.json, release 0.17.0) ne casse que la construction de l'image, au moment de publier.
// node:test, sans dépendance : l'appariement reproduit les règles de Docker (dernier motif qui s'applique
// l'emporte, `!` réintègre, un motif qui couvre un dossier parent couvre ses fichiers, `*` ne franchit pas
// `/`, `**` franchit tout).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const REPO = fileURLToPath(new URL('../../../', import.meta.url))
const DOCKERFILE = 'build/landing/Dockerfile'
const DOCKERIGNORE = 'build/landing/Dockerfile.dockerignore'

/** Motifs du .dockerignore, dans l'ordre : { negate, regex }. */
export function parseDockerignore (text) {
  return text.split('\n').map((l) => l.trim()).filter((l) => l && !l.startsWith('#')).map((line) => {
    const negate = line.startsWith('!')
    const pattern = (negate ? line.slice(1) : line).replace(/^\/+/, '').replace(/\/+$/, '')
    let re = ''
    for (let i = 0; i < pattern.length; i++) {
      const c = pattern[i]
      if (c === '*' && pattern[i + 1] === '*') {
        // `**/` : zéro ou plusieurs dossiers ; `**` final : n'importe quoi.
        if (pattern[i + 2] === '/') { re += '(?:.*/)?'; i += 2 } else { re += '.*'; i += 1 }
      } else if (c === '*') re += '[^/]*'
      else if (c === '?') re += '[^/]'
      else re += c.replace(/[.+^${}()|[\]\\]/g, '\\$&')
    }
    return { negate, regex: new RegExp(`^${re}$`) }
  })
}

/** Vrai si `path` (relatif à la racine du dépôt) est exclu du contexte par ces motifs. */
export function isExcluded (path, rules) {
  const parts = path.split('/')
  const candidates = parts.map((_, i) => parts.slice(0, i + 1).join('/'))
  let excluded = false
  for (const { negate, regex } of rules) {
    if (candidates.some((c) => regex.test(c))) excluded = !negate
  }
  return excluded
}

/** Sources des COPY du Dockerfile (hors `--from`), globs développés, relatives à la racine du dépôt. */
function copySources (dockerfile) {
  const sources = []
  for (const m of dockerfile.matchAll(/^COPY\s+(.+)$/gm)) {
    const args = m[1].trim().split(/\s+/).filter((a) => !a.startsWith('--'))
    if (/^COPY\s+--from/.test(m[0])) continue
    for (const src of args.slice(0, -1)) {
      if (src.includes('*')) {
        const dir = src.slice(0, src.lastIndexOf('/'))
        const re = new RegExp(`^${src.slice(dir.length + 1).replace(/[.]/g, '\\.').replace(/\*/g, '[^/]*')}$`)
        const found = readdirSync(join(REPO, dir)).filter((n) => re.test(n)).map((n) => `${dir}/${n}`)
        assert.ok(found.length > 0, `${src} ne désigne aucun fichier`)
        sources.push(...found)
      } else sources.push(src)
    }
  }
  return sources
}

/** Le fichier et, pour un dossier, chacun de ses fichiers. */
function filesOf (path) {
  if (!statSync(join(REPO, path)).isDirectory()) return [path]
  return readdirSync(join(REPO, path)).flatMap((n) => filesOf(`${path}/${n}`))
}

test('appariement .dockerignore : dernier motif gagnant, dossier parent, négation, `**`', () => {
  const rules = parseDockerignore('*\n!apps/landing/\napps/landing/tests\napps/landing/README.md\n**/node_modules\n')
  assert.equal(isExcluded('apps/console/package.json', rules), true)
  assert.equal(isExcluded('apps/landing/package.json', rules), false)
  assert.equal(isExcluded('apps/landing/tests/image.test.mjs', rules), true)
  assert.equal(isExcluded('apps/landing/README.md', rules), true)
  assert.equal(isExcluded('apps/landing/vendor/node_modules/x.js', rules), true)
  assert.equal(isExcluded('apps/landing/package.json', parseDockerignore('*\n!apps/landing/\napps/landing/package.json\n')), true)
})

test("chaque source d'un COPY du Dockerfile de la landing est dans le contexte de construction", () => {
  const rules = parseDockerignore(readFileSync(join(REPO, DOCKERIGNORE), 'utf8'))
  const sources = copySources(readFileSync(join(REPO, DOCKERFILE), 'utf8'))
  assert.ok(sources.includes('apps/landing/package.json'), 'le Dockerfile ne copie plus package.json (lu par serve.mjs)')
  assert.ok(sources.includes('apps/landing/documentation'), 'le Dockerfile ne copie plus documentation/')
  for (const src of sources) {
    assert.ok(existsSync(join(REPO, src)), `${src} (COPY de ${DOCKERFILE}) n'existe pas`)
    const files = filesOf(src)
    assert.ok(files.length > 0, `${src} est vide`)
    for (const file of files) {
      assert.equal(isExcluded(file, rules), false, `${file} (COPY ${src}) est exclu par ${DOCKERIGNORE}`)
    }
  }
})
