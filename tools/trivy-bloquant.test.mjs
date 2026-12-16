// Trivy bloquant avant publication (issue #41) : job `audit` de .seve/workflows/checks.yml. Contrôle
// statique de .seve/workflows/main.yml : chaque étape `seve/docker-push` (registre de production ou registre
// public pulsemyit-public, issue #173) doit être
// précédée, dans le même job, d'une étape `seve/trivy` sur la même image, en `exit-code: '1'`, dont la
// sévérité couvre CRITICAL, sans `if:` ni `continue-on-error`. Sans elle, une faille CRITICAL partirait en
// production et seul le run du tag (images.yml) rougirait, après coup.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

// Découpe un workflow en jobs et en étapes, par l'indentation du fichier (jobs à 2 espaces, étapes à 6).
// Volontairement étroit : une mise en forme inattendue donne « aucun push trouvé » et fait échouer.
export function steps (text) {
  const jobs = []
  let inJobs = false
  let job = null
  let step = null
  for (const line of text.split('\n')) {
    if (/^\S/.test(line)) { inJobs = /^jobs:\s*$/.test(line); job = null; step = null; continue }
    if (!inJobs) continue
    const head = /^ {2}([A-Za-z0-9_-]+):\s*$/.exec(line)
    if (head) { job = { name: head[1], steps: [] }; jobs.push(job); step = null; continue }
    if (!job) continue
    const item = /^ {6}- (.*)$/.exec(line)
    if (item) { step = { lines: [item[1]] }; job.steps.push(step); continue }
    if (/^ {0,5}\S/.test(line)) { step = null; continue }
    if (step) step.lines.push(line.trim())
  }
  return jobs.map((j) => ({
    name: j.name,
    steps: j.steps.map((s) => {
      const field = (k) => {
        const l = s.lines.find((x) => x.startsWith(`${k}:`))
        return l === undefined ? undefined : l.slice(k.length + 1).trim().replace(/^'(.*)'$|^"(.*)"$/, '$1$2')
      }
      return { uses: field('uses'), image: field('image'), exitCode: field('exit-code'), severity: field('severity'), if: field('if'), continueOnError: field('continue-on-error') }
    })
  }))
}

// Messages d'erreur ; vide si chaque push est gardé. `pushes` : nombre de pushes vus.
export function check (text) {
  const errors = []
  let pushes = 0
  for (const job of steps(text)) {
    job.steps.forEach((s, i) => {
      if (!s.uses?.startsWith('seve/docker-push@')) return
      pushes++
      const guard = job.steps.slice(0, i).find((t) =>
        t.uses?.startsWith('seve/trivy@') && t.image === s.image && t.exitCode === '1' &&
        t.if === undefined && t.continueOnError === undefined &&
        (t.severity === undefined || t.severity.split(',').map((x) => x.trim()).includes('CRITICAL')))
      if (!guard) errors.push(`${job.name} : docker-push sans étape Trivy bloquante (exit-code '1', CRITICAL) sur ${s.image} avant lui`)
    })
  }
  return { errors, pushes }
}

const PUSH = `      - name: Publication
        uses: seve/docker-push@v1
        with:
          image: \${{ steps.build.outputs.image }}
          to: registre/x:v1
`
const job = (trivy) => `name: t\njobs:\n  img:\n    runs-on: [linux]\n    steps:\n      - id: build\n        uses: seve/docker-build@v1\n${trivy}${PUSH}`
const TRIVY = (extra = '', exit = "'1'") => `      - name: Trivy\n${extra}        uses: seve/trivy@v1\n        with:\n          image: \${{ steps.build.outputs.image }}\n          severity: CRITICAL\n          exit-code: ${exit}\n`

test('main.yml : chaque publication au registre est précédée de Trivy bloquant sur CRITICAL', () => {
  const { errors, pushes } = check(readFileSync('.seve/workflows/main.yml', 'utf8'))
  // Registre privé : rmm-server, rmm-console, rmm-landing ; registre public (issue #173) : rmm-server,
  // rmm-console, rmm-caddy.
  assert.equal(pushes, 6, 'privé : rmm-server, rmm-console, rmm-landing ; public : rmm-server, rmm-console, rmm-caddy')
  assert.deepEqual(errors, [])
})

test('refusé : Trivy en exit-code 0 seulement (état avant le correctif)', () => {
  assert.equal(check(job(TRIVY('', "'0'"))).errors.length, 1)
})

test('refusé : Trivy bloquant placé après le push, conditionné, ou sur une autre image', () => {
  const after = `name: t\njobs:\n  img:\n    steps:\n${PUSH}${TRIVY()}`
  assert.equal(check(after).errors.length, 1)
  assert.equal(check(job(TRIVY("        if: ${{ startsWith(seve.ref, 'refs/tags/v') }}\n"))).errors.length, 1)
  assert.equal(check(job(TRIVY('        continue-on-error: true\n'))).errors.length, 1)
  assert.equal(check(job(TRIVY().replace('steps.build', 'steps.autre'))).errors.length, 1)
  assert.equal(check(job(TRIVY().replace('severity: CRITICAL', 'severity: LOW'))).errors.length, 1)
})

test('admis : Trivy CRITICAL bloquant juste avant le push', () => {
  assert.deepEqual(check(job(TRIVY())), { errors: [], pushes: 1 })
})

// Issue #173 : rmm-server, rmm-console et rmm-caddy partent au registre public (pas rmm-landing),
// server et console APRÈS leur publication privée (un échec public ne bloque pas le cluster), rmm-caddy
// sans publication privée (le cluster ne s'en sert pas) ; immuables, avec la clé dédiée au projet public.
test('main.yml : registre public pulsemyit-public pour rmm-server, rmm-console et rmm-caddy seulement', () => {
  const text = readFileSync('.seve/workflows/main.yml', 'utf8')
  const targets = [...text.matchAll(/^ {10}to: (\S+?)\/(rmm-[a-z-]+):\$\{\{ steps\.version\.outputs\.tag \}\}\s*$/gm)]
    .map((m) => `${m[1]}/${m[2]}`)
  const pub = targets.filter((t) => t.startsWith('rg.fr-par.scw.cloud/pulsemyit-public/'))
  assert.deepEqual(pub, ['rg.fr-par.scw.cloud/pulsemyit-public/rmm-server', 'rg.fr-par.scw.cloud/pulsemyit-public/rmm-console', 'rg.fr-par.scw.cloud/pulsemyit-public/rmm-caddy'])
  assert.ok(!targets.includes('rg.fr-par.scw.cloud/aidalinfo-prod/rmm-caddy'), 'rmm-caddy : registre public seulement')
  for (const img of ['rmm-server', 'rmm-console']) {
    const priv = targets.indexOf(`rg.fr-par.scw.cloud/aidalinfo-prod/${img}`)
    assert.ok(priv >= 0 && priv < targets.indexOf(`rg.fr-par.scw.cloud/pulsemyit-public/${img}`), `${img} : public après privé`)
  }
  const blocks = text.split(/^ {6}- /m).filter((b) => b.includes('to: rg.fr-par.scw.cloud/pulsemyit-public/'))
  assert.equal(blocks.length, 3)
  for (const b of blocks) {
    assert.match(b, /^ {10}immutable: true$/m)
    assert.match(b, /^ {10}registry-password: \$\{\{ secrets\.SCW_PUBLIC_REGISTRY_PUSH_TK \}\}$/m)
  }
})
