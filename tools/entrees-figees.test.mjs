// Entrées de la chaîne de construction figées par version ET empreinte (issue #40, CDC S12) : job
// `audit` de .seve/workflows/checks.yml. Contrôle statique du dépôt : un frontend Dockerfile sans
// digest, un pnpm sans SHA-512, un outil téléchargé sans SHA-256, un SDK Windows flottant ou un retour à
// `xcaddy build` font échouer, comme un montage de cache BuildKit dans un Dockerfile (issue #10).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'

const read = (p) => readFileSync(p, 'utf8')

function dockerfiles (dir) {
  const out = []
  for (const name of readdirSync(dir)) {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) out.push(...dockerfiles(path))
    else if (/(^|\.)Dockerfile$/.test(name)) out.push(path)
  }
  return out
}

test('Dockerfile : frontend `# syntax=` épinglé par digest, images de base aussi', () => {
  const files = [...dockerfiles('build'), ...dockerfiles('deploy')]
  assert.ok(files.length >= 8, `Dockerfile trouvés : ${files.length}`)
  for (const file of files) {
    const text = read(file)
    const syntax = /^# syntax=(\S+)/m.exec(text)?.[1]
    if (syntax) assert.match(syntax, /@sha256:[0-9a-f]{64}$/, `${file} : frontend sans digest (${syntax})`)
    for (const [, image] of text.matchAll(/^FROM\s+(?:--platform=\S+\s+)?(\S+)/gm)) {
      if (image === 'scratch' || !/[/:]/.test(image)) continue // étape locale (`FROM builder`)
      assert.match(image, /@sha256:[0-9a-f]{64}$/, `${file} : image de base sans digest (${image})`)
    }
  }
})

// Issue #10 : une image livrée ne lit aucun état mutable partagé. Un montage BuildKit de type cache
// (`RUN --mount=type=cache`) persiste hors du contenu de la construction et peut être réécrit par un autre
// run du même constructeur (branche non relue, autre dépôt du pool) ; ce qu'il contient entrerait dans
// l'image sans trace dans git ni dans le verrou. Le cache de couches de BuildKit, lui, est adressé par
// contenu : c'est le seul cache admis.
test('Dockerfile : aucun montage de cache BuildKit (état mutable partagé entre constructions)', () => {
  const files = [...dockerfiles('build'), ...dockerfiles('deploy')]
  for (const file of files) {
    const lines = read(file).split('\n')
    lines.forEach((line, i) => {
      if (/^\s*#/.test(line)) return
      for (const [, options] of line.matchAll(/--mount=(\S+)/g)) {
        assert.doesNotMatch(options, /(^|,)type=cache(,|$)/, `${file}:${i + 1} : montage de cache BuildKit (${options})`)
      }
    })
  }
})

test('package.json : pnpm figé par empreinte SHA-512 (vérifiée par corepack)', () => {
  const { packageManager } = JSON.parse(read('package.json'))
  assert.match(packageManager, /^pnpm@\d+\.\d+\.\d+\+sha512\.[0-9a-f]{128}$/)
})

test('outils téléchargés par les scripts : version et SHA-256 figés, téléchargement vérifié', () => {
  const cargo = read('tools/seve-cargo.sh')
  assert.match(cargo, /^RUSTUP_SHA256=[0-9a-f]{64}$/m)
  assert.match(cargo, /rustup\/archive\/\$RUSTUP_VERSION\//, 'rustup-init doit venir de l’archive versionnée')
  assert.match(cargo, /telecharger "[^"]*rustup-init"[^\n]*\n?[^\n]*"\$RUSTUP_SHA256"/)
  assert.match(read('tools/analyse-secrets.sh'), /^GITLEAKS_SHA256=[0-9a-f]{64}$/m)
  assert.match(read('tools/audit-dependances.sh'), /^CARGO_AUDIT_SHA256=[0-9a-f]{64}$/m)
  // Aucun script de tools/ ne télécharge par `fetch(` en dehors de telecharger.sh (vérifié) ou de Node
  // sans exécuter le résultat.
  for (const name of ['seve-cargo.sh', 'audit-dependances.sh', 'analyse-secrets.sh']) {
    assert.doesNotMatch(read(join('tools', name)), /fetch\(/, `${name} : téléchargement hors de telecharger.sh`)
  }
})

test('agent Windows : SDK et CRT Microsoft figés', () => {
  const text = read('build/agent-windows/Dockerfile')
  assert.match(text, /XWIN_VERSION=\d+/)
  assert.match(text, /XWIN_SDK_VERSION=10\.0\.\d+/)
  assert.match(text, /XWIN_CRT_VERSION=\d+\.\d+\.\d+\.\d+/)
})

test('Caddy : module Go versionné avec go.sum, plus de xcaddy', () => {
  const text = read('deploy/compose/caddy/Dockerfile')
  assert.doesNotMatch(text, /^\s*xcaddy /m)
  assert.match(text, /GOFLAGS=-mod=readonly/)
  const mod = read('deploy/compose/caddy/build/go.mod')
  assert.match(mod, /github\.com\/caddyserver\/caddy\/v2 v\d+\.\d+\.\d+/)
  assert.match(mod, /github\.com\/mholt\/caddy-l4 v\d+\.\d+\.\d+/)
  const sum = read('deploy/compose/caddy/build/go.sum')
  for (const module of ['github.com/caddyserver/caddy/v2', 'github.com/mholt/caddy-l4']) {
    assert.match(sum, new RegExp(`^${module.replace(/[./]/g, '\\$&')} v\\S+ h1:`, 'm'), `${module} absent de go.sum`)
  }
})
