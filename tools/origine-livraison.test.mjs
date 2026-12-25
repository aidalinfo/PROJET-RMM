// Origine des artefacts livrés (issue #75) : job `audit` de .seve/workflows/checks.yml. Contrôle STATIQUE, le
// chemin de release ne tournant qu'au tag :
//   - chaque image livrée (main.yml, images.yml) reçoit le commit en argument de construction, et son
//     Dockerfile l'écrit dans le label org.opencontainers.image.revision de l'image finale ;
//   - chaque workflow d'agent contrôle les fichiers extraits contre manifest.json (verifier-dist.mjs) juste
//     après l'extraction, l'une et l'autre refaites à chaque run et sans condition, donc avant tout artefact et toute release ;
//   - images.yml : au tag, Trivy bloque sur CRITICAL avant la release de chaque archive d'image ;
//   - la note de release macOS n'affirme pas une signature que rien n'exige au tag (ADR 0017).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const read = (path) => readFileSync(path, 'utf8')
const COMMIT_ARG = 'GIT_COMMIT=${{ seve.sha }}'
const TAG = "if: ${{ startsWith(seve.ref, 'refs/tags/v') }}"
const CHECK = 'node tools/release/verifier-dist.mjs dist --commit "${{ seve.sha }}"'

/** Jobs d'un workflow : `{ name, steps }`, chaque étape en texte (jobs à 2 espaces, étapes à 6). */
export function jobs (text) {
  const body = text.slice(text.search(/^jobs:$/m))
  return body.split(/^ {2}(?=[A-Za-z0-9_-]+:\s*$)/m).slice(1).map((chunk) => ({
    name: chunk.slice(0, chunk.indexOf(':')),
    steps: chunk.split(/^ {6}- /m).slice(1).map((s) => s.split('\n').filter((l) => !/^\s*#/.test(l)).join('\n')),
  }))
}

/** Constructions d'image livrées : étapes seve/docker-build dont la sortie sert (id: build). */
function deliveredBuilds (file) {
  return jobs(read(file)).flatMap((job) => job.steps
    .filter((s) => s.startsWith('id: build\n') && s.includes('uses: seve/docker-build@'))
    .map((s) => ({ where: `${file} › ${job.name}`, step: s, dockerfile: /dockerfile: (\S+)/.exec(s)?.[1] })))
}

/** Le Dockerfile écrit-il le commit dans le label de révision de son image finale ? (étape finale, ou une étape dont elle hérite) */
export function labelsRevision (dockerfile) {
  const stages = dockerfile.split(/^FROM /m).slice(1)
  for (let i = stages.length - 1; i >= 0;) {
    const arg = stages[i].search(/^ARG GIT_COMMIT=unknown$/m)
    const label = stages[i].search(/^(LABEL| +)\s*org\.opencontainers\.image\.revision="\$\{GIT_COMMIT\}"/m)
    if (label >= 0) return arg >= 0 && label > arg
    const base = /^(?:--\S+ )*(\S+)/.exec(stages[i])[1]
    i = stages.slice(0, i).findLastIndex((s) => s.split('\n')[0].endsWith(` AS ${base}`))
  }
  return false
}

test('images livrées : commit passé à la construction et écrit dans le label de révision', () => {
  const builds = ['.seve/workflows/main.yml', '.seve/workflows/images.yml'].flatMap(deliveredBuilds)
  assert.equal(builds.length, 7, 'main.yml : server, console, caddy, landing ; images.yml : server, console, caddy')
  for (const { where, step, dockerfile } of builds) {
    assert.ok(step.includes(COMMIT_ARG), `${where} : build-arg ${COMMIT_ARG} absent`)
    assert.ok(labelsRevision(read(dockerfile)), `${where} : ${dockerfile} sans label de révision dans son image finale`)
  }
})

test('label de révision : refusé hors de l\'image finale, ou avant ARG', () => {
  const label = 'ARG GIT_COMMIT=unknown\nLABEL org.opencontainers.image.revision="${GIT_COMMIT}"\n'
  assert.equal(labelsRevision(`FROM a\nRUN x\nFROM b\n${label}`), true)
  assert.equal(labelsRevision(`FROM a\n${label}FROM b\nCOPY x y\n`), false)
  // `FROM runtime` : l'image finale hérite du label (build/server, console, landing) ; `COPY --from` non.
  assert.equal(labelsRevision(`FROM a AS runtime\n${label}FROM runtime AS smoke\nRUN x\nFROM runtime\n`), true)
  assert.equal(labelsRevision(`FROM a AS runtime\n${label}FROM b\nCOPY --from=runtime x y\n`), false)
  assert.equal(labelsRevision('FROM a\nLABEL org.opencontainers.image.revision="${GIT_COMMIT}"\nARG GIT_COMMIT=unknown\n'), false)
})

/** Écarts d'un workflow d'agent : chaque extraction dans dist est suivie du contrôle des empreintes. */
export function checkExtractions (text) {
  const errors = []
  let seen = 0
  for (const job of jobs(text)) {
    job.steps.forEach((s, i) => {
      if (!s.includes('extract-oci.mjs')) return
      seen++
      if (!/^ {8}cache: false$/m.test(s)) errors.push(`${job.name} : extraction sans « cache: false »`)
      const next = job.steps[i + 1] ?? ''
      if (!next.includes(`run: ${CHECK}`)) errors.push(`${job.name} : extraction sans verifier-dist.mjs juste après`)
      else if (!/^ {8}cache: false$/m.test(next)) errors.push(`${job.name} : contrôle des empreintes sans « cache: false »`)
      if (/^( {8})?(if|continue-on-error):/m.test(next)) errors.push(`${job.name} : contrôle des empreintes conditionnel`)
    })
  }
  return { errors, seen }
}

test('agents : fichiers extraits contrôlés contre le manifeste avant tout artefact et toute release', () => {
  for (const [name, count] of [['windows', 2], ['macos', 2], ['linux', 1], ['android', 1]]) {
    const { errors, seen } = checkExtractions(read(`.seve/workflows/agent-${name}.yml`))
    assert.deepEqual(errors, [], name)
    assert.equal(seen, count, `agent-${name}.yml : extractions`)
  }
})

test('contrôle des empreintes absent, conditionnel ou repris en cache : refusé', () => {
  const extract = '      - name: E\n        cache: false\n        run: node build/agent-windows/extract-oci.mjs "x" dist\n'
  const wf = (step) => `name: x\njobs:\n  j:\n    steps:\n${extract}${step}      - name: Publication\n        uses: seve/release@v1\n`
  const good = `      - name: C\n        cache: false\n        run: ${CHECK}\n`
  assert.deepEqual(checkExtractions(wf(good)), { errors: [], seen: 1 })
  assert.equal(checkExtractions(wf('')).errors.length, 1)
  assert.equal(checkExtractions(wf(good).replace('        cache: false\n', '')).errors.length, 1)
  assert.equal(checkExtractions(wf(good.replace('        cache: false\n', ''))).errors.length, 1)
  assert.equal(checkExtractions(wf(good.replace('        cache', `        ${TAG}\n        cache`))).errors.length, 1)
})

test('images.yml : au tag, Trivy bloque sur CRITICAL avant la release de chaque archive', () => {
  let releases = 0
  for (const job of jobs(read('.seve/workflows/images.yml'))) {
    job.steps.forEach((s, i) => {
      if (!s.includes('uses: seve/release@')) return
      releases++
      const guard = job.steps.slice(0, i).find((g) => g.includes('uses: seve/trivy@') && g.includes("exit-code: '1'"))
      assert.ok(guard, `${job.name} : release sans Trivy bloquant avant elle`)
      assert.match(guard, /severity: CRITICAL$/m, job.name)
      assert.ok(guard.includes(TAG) && s.includes(TAG), `${job.name} : même garde de tag attendue`)
      assert.ok(!guard.includes('continue-on-error'), job.name)
    })
  }
  assert.equal(releases, 3)
})

test('agent-macos.yml : la note de release renvoie à manifest.json pour la signature', () => {
  const release = jobs(read('.seve/workflows/agent-macos.yml')).flatMap((j) => j.steps).find((s) => s.includes('uses: seve/release@'))
  assert.match(release, /manifest\.json/)
  assert.doesNotMatch(release, /signés par le certificat interne/)
})
