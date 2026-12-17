// Releases Sève des agents PUBLIQUES à chaque version (issue #203) : job `audit` de .seve/workflows/checks.yml.
// Contrôle statique de .seve/workflows/agent-*.yml : chaque étape `seve/release` (au tag `v*` seulement) a un
// `id`, `public: true`, et publie le SHA256SUMS de son canal (`release-sums/<canal>/SHA256SUMS`, hors de
// `dist/`), produit plus haut dans le même job par tools/release/sha256sums.sh sur exactement ses autres
// fichiers ; une étape « Adresses publiques » la suit, qui lit `steps.<id>.outputs.public_url` (rien en dur).
// Aucun AAB n'est publié. Exécute aussi les deux scripts sur des fichiers témoins : le chemin de release ne
// tourne qu'au tag, c'est leur seule exécution avant lui.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

export const TAG = "${{ startsWith(seve.ref, 'refs/tags/v') }}"
const DIR = '.seve/workflows'
const CHANNELS = ['agent-android', 'agent-linux', 'agent-linux-bin-aarch64', 'agent-linux-bin-x86_64', 'agent-macos',
  'agent-windows-aarch64', 'agent-windows-x86_64']

// Découpe un workflow en jobs et en étapes, par l'indentation du fichier (jobs à 2 espaces, étapes à 6, clés
// d'une étape à 8, valeurs de `with:`/`env:` à 10, blocs `|` au-delà). Volontairement étroit : une mise en
// forme inattendue fait échouer plutôt que passer.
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
    if (item) { step = { lines: [`        ${item[1]}`] }; job.steps.push(step); continue }
    if (/^ {0,5}\S/.test(line)) { step = null; continue }
    if (step) step.lines.push(line)
  }
  return jobs.map((j) => ({ name: j.name, steps: j.steps.map(parse) }))
}

// Clés d'une étape : scalaires à 8 espaces, sous-clés de `with:` et `env:` à 10, blocs `|` (texte en lignes).
function parse (s) {
  const top = {}
  const sub = { with: {}, env: {} }
  let section = null
  let block = null
  let blockIndent = 0
  const unquote = (v) => v.trim().replace(/^'(.*)'$|^"(.*)"$/, '$1$2')
  const indent = (l) => l.length - l.trimStart().length
  for (const line of s.lines) {
    if (block && line.trim() !== '' && indent(line) > blockIndent) { block.push(line.trim()); continue }
    if (block && line.trim() === '') continue
    block = null
    const k8 = /^ {8}([A-Za-z0-9_-]+):\s?(.*)$/.exec(line)
    if (k8) {
      section = k8[1] === 'with' || k8[1] === 'env' ? k8[1] : null
      if (k8[2] === '|') { block = []; blockIndent = 8; top[k8[1]] = block } else top[k8[1]] = unquote(k8[2])
      continue
    }
    const k10 = /^ {10}([A-Za-z0-9_-]+):\s?(.*)$/.exec(line)
    if (k10 && section) {
      if (k10[2] === '|') { block = []; blockIndent = 10; sub[section][k10[1]] = block } else sub[section][k10[1]] = unquote(k10[2])
    }
  }
  const run = Array.isArray(top.run) ? top.run : top.run === undefined ? [] : [top.run]
  return { id: top.id, name: top.name, if: top.if, uses: top.uses, run, with: sub.with, env: sub.env }
}

// Arguments d'un appel `sh tools/release/sha256sums.sh <sortie> <fichier>...` dans les lignes d'un `run`.
function sumsCalls (run) {
  return run.map((l) => /^sh tools\/release\/sha256sums\.sh (\S+) (.+)$/.exec(l)).filter(Boolean)
    .map((m) => ({ out: m[1], files: m[2].split(/\s+/) }))
}

// Messages d'erreur d'un workflow, et canaux publiés vus.
export function check (text) {
  const errors = []
  const channels = []
  if (/https?:\/\/\S*\/public\/r\//.test(text)) errors.push('adresse publique Sève écrite en dur')
  for (const job of steps(text)) {
    let lastRelease = -1
    let firstAddress = Infinity
    job.steps.forEach((s, i) => {
      if (s.run.some((l) => l.startsWith('sh tools/release/adresses-publiques.sh'))) firstAddress = Math.min(firstAddress, i)
      if (!s.uses?.startsWith('seve/release@')) return
      lastRelease = i
      const channel = s.with.channel
      const where = `${job.name} › ${channel ?? s.name}`
      channels.push(channel)
      const files = Array.isArray(s.with.files) ? s.with.files : []
      const sums = `release-sums/${channel}/SHA256SUMS`
      if (s.if !== TAG) errors.push(`${where} : garde attendue « if: ${TAG} »`)
      if (s.with.public !== 'true') errors.push(`${where} : « public: true » attendu`)
      if (!s.id || !/^[A-Za-z0-9_]+$/.test(s.id)) errors.push(`${where} : « id » (lettres, chiffres, _) attendu`)
      if (!files.includes(sums)) errors.push(`${where} : « ${sums} » absent de « files »`)
      if (files.some((f) => /\.aab$/i.test(f))) errors.push(`${where} : un AAB ne se publie jamais`)
      if (!Array.isArray(s.with.notes) || !s.with.notes.length) errors.push(`${where} : « notes » attendues`)
      // Empreintes : produites plus haut, au tag, sur exactement les autres fichiers de la release.
      const call = job.steps.slice(0, i).filter((t) => t.if === TAG).flatMap((t) => sumsCalls(t.run)).find((c) => c.out === sums)
      const others = files.filter((f) => f !== sums)
      if (!call) errors.push(`${where} : aucune étape « sh tools/release/sha256sums.sh ${sums} … » au tag avant elle`)
      else if (JSON.stringify([...call.files].sort()) !== JSON.stringify([...others].sort())) {
        errors.push(`${where} : SHA256SUMS calculé sur ${call.files.join(' ')}, release de ${others.join(' ')}`)
      }
      // Adresses publiques : après elle, au tag, sur sa sortie `public_url`.
      const address = job.steps.slice(i + 1).find((t) =>
        t.if === TAG && t.env.PUBLIC_URL === `\${{ steps.${s.id}.outputs.public_url }}` &&
        t.run.some((l) => l === `sh tools/release/adresses-publiques.sh ${channel} "$VERSION"`) &&
        t.env.VERSION === '${{ seve.ref_name }}')
      if (!address) errors.push(`${where} : étape « Adresses publiques » (steps.${s.id}.outputs.public_url) absente après elle`)
    })
    if (firstAddress < lastRelease) errors.push(`${job.name} : une étape « Adresses publiques » avant la dernière release du job`)
  }
  return { errors, channels }
}

const agentWorkflows = () => readdirSync(DIR).filter((f) => /^agent-.*\.yml$/.test(f))

test('chaque release Sève d\'agent est publique, avec SHA256SUMS et adresses publiques', () => {
  const errors = agentWorkflows().flatMap((f) => check(readFileSync(join(DIR, f), 'utf8')).errors.map((e) => `${f} › ${e}`))
  assert.deepEqual(errors, [])
})

test('les sept canaux d\'agents sont vus par le contrôle (ni vide ni contourné)', () => {
  const seen = agentWorkflows().flatMap((f) => check(readFileSync(join(DIR, f), 'utf8')).channels)
  assert.deepEqual([...seen].sort(), CHANNELS)
})

const RELEASE = `name: x
on:
  push:
    tags: ['v*']
jobs:
  apk:
    runs-on: [linux]
    steps:
      - name: Empreintes
        if: ${TAG}
        cache: false
        run: sh tools/release/sha256sums.sh release-sums/agent-x/SHA256SUMS dist/apk/*.apk dist/manifest.json
      - id: release_x
        name: Release
        if: ${TAG}
        uses: seve/release@v1
        with:
          channel: agent-x
          version: \${{ seve.ref_name }}
          public: true
          notes: |
            Agent.
          files: |
            dist/apk/*.apk
            dist/manifest.json
            release-sums/agent-x/SHA256SUMS
      - name: Adresses publiques (agent-x)
        if: ${TAG}
        cache: false
        env:
          PUBLIC_URL: \${{ steps.release_x.outputs.public_url }}
          VERSION: \${{ seve.ref_name }}
        run: sh tools/release/adresses-publiques.sh agent-x "$VERSION"
`

test('accepte une release publique complète', () => {
  assert.deepEqual(check(RELEASE), { errors: [], channels: ['agent-x'] })
})

test('refuse une release privée, sans SHA256SUMS, avec un AAB ou sans adresses publiques', () => {
  assert.match(check(RELEASE.replace('          public: true\n', '')).errors.join('\n'), /public: true/)
  assert.match(check(RELEASE.replace('            release-sums/agent-x/SHA256SUMS\n', '')).errors.join('\n'), /absent de « files »/)
  assert.match(check(RELEASE.replace('            dist/manifest.json\n            release-sums', '            dist/manifest.json\n            dist/aab/x.aab\n            release-sums')).errors.join('\n'), /AAB/)
  assert.match(check(RELEASE.replace('steps.release_x.outputs', 'steps.autre.outputs')).errors.join('\n'), /Adresses publiques/)
  assert.match(check(RELEASE.replace(' dist/apk/*.apk dist/manifest.json', ' dist/manifest.json')).errors.join('\n'), /SHA256SUMS calculé sur/)
  assert.match(check(RELEASE.replace(`      - id: release_x\n        name: Release\n        if: ${TAG}`, '      - id: release_x\n        name: Release')).errors.join('\n'), /garde attendue/)
  assert.match(check(RELEASE + '# https://seve.example/public/r/abc/releases/1.0.0\n').errors.join('\n'), /en dur/)
})

// Scripts exécutés sur des fichiers témoins.
function withDir (fn) {
  const dir = mkdtempSync(join(tmpdir(), 'releases-publiques-'))
  try { return fn(dir) } finally { rmSync(dir, { recursive: true, force: true }) }
}

test('sha256sums.sh : format sha256sum, noms de base, vérifiable par sha256sum -c', () => withDir((dir) => {
  writeFileSync(join(dir, 'a.exe'), 'binaire a\n')
  writeFileSync(join(dir, 'manifest.json'), '{"version":"1.0.0"}\n')
  const out = join(dir, 'sums', 'agent-x', 'SHA256SUMS')
  execFileSync('sh', ['tools/release/sha256sums.sh', out, join(dir, 'a.exe'), join(dir, 'manifest.json')], { stdio: 'pipe' })
  const lines = readFileSync(out, 'utf8').trimEnd().split('\n')
  assert.equal(lines.length, 2)
  assert.match(lines[0], /^[0-9a-f]{64} {2}a\.exe$/)
  assert.match(lines[1], /^[0-9a-f]{64} {2}manifest\.json$/)
  const verify = spawnSync('sha256sum', ['-c', out], { cwd: dir, encoding: 'utf8' })
  assert.equal(verify.status, 0, verify.stdout + verify.stderr)
}))

test('sha256sums.sh : refuse un motif sans fichier et deux fichiers de même nom, sans rien écrire', () => withDir((dir) => {
  writeFileSync(join(dir, 'rmm-agent'), 'x\n')
  const out = join(dir, 'SHA256SUMS')
  const missing = spawnSync('sh', ['tools/release/sha256sums.sh', out, join(dir, '*.apk')], { encoding: 'utf8' })
  assert.notEqual(missing.status, 0)
  assert.match(missing.stderr, /n'est pas un fichier/)
  const twice = spawnSync('sh', ['tools/release/sha256sums.sh', out, join(dir, 'rmm-agent'), join(dir, 'rmm-agent')], { encoding: 'utf8' })
  assert.notEqual(twice.status, 0)
  assert.match(twice.stderr, /deux fichiers nommés/)
  assert.deepEqual(readdirSync(dir), ['rmm-agent'])
}))

function address (url) {
  return spawnSync('sh', ['tools/release/adresses-publiques.sh', 'agent-x', 'v1.2.3'], {
    encoding: 'utf8', env: { ...process.env, PUBLIC_URL: url }
  })
}

test('adresses-publiques.sh : base du canal dérivée de public_url', () => {
  const r = address('https://seve.example/public/r/abc123/releases/1.2.3')
  assert.equal(r.status, 0, r.stderr)
  assert.match(r.stdout, /^Release publique \(agent-x 1\.2\.3\) : https:\/\/seve\.example\/public\/r\/abc123\/releases\/1\.2\.3$/m)
  assert.match(r.stdout, /^Base publique du canal agent-x : https:\/\/seve\.example\/public\/r\/abc123$/m)
})

test('adresses-publiques.sh : échoue si la release est privée ou hors https', () => {
  const empty = address('')
  assert.notEqual(empty.status, 0)
  assert.match(empty.stderr, /seve release visibility agent-x 1\.2\.3 --public/)
  const http = address('http://seve.example/public/r/abc123/releases/1.2.3')
  assert.notEqual(http.status, 0)
  assert.match(http.stderr, /hors https/)
})
