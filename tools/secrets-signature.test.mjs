// Clés de signature des agents remises aux seuls runs qui livrent (issue #50) : job `audit` de
// .seve/workflows/checks.yml. Contrôle statique de chaque .seve/workflows/*.yml : Sève ne remet un secret
// qu'au job qui le cite ; un job qui cite un secret de signature (`secrets.RMM_*_SIGNING_*`) dans un workflow
// déclenché aussi la nuit, par un push de branche ou par tout autre événement que le tag et la demande doit
// donc porter exactement la garde GUARD (tag ou `workflow_dispatch`). Sans elle, le .p12 macOS ou les
// secrets Azure seraient remis chaque nuit et à chaque intégration, sans rien livrer.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

export const GUARD = "${{ seve.event_name == 'workflow_dispatch' || startsWith(seve.ref, 'refs/tags/') }}"
const SIGNING = /secrets\.RMM_[A-Z0-9_]*SIGNING_/

// Lignes d'un bloc de premier niveau (`on:`, `jobs:`), par l'indentation du fichier. Volontairement étroit :
// une mise en forme inattendue fait échouer plutôt que passer.
function block (text, key) {
  const lines = text.split('\n')
  const start = lines.findIndex((l) => l === `${key}:` || l.startsWith(`${key}: `))
  if (start < 0) return null
  const out = [lines[start]]
  for (const l of lines.slice(start + 1)) {
    if (/^\S/.test(l)) break
    out.push(l)
  }
  return out
}

// Événements du workflow autres que le push de tag et la demande (`workflow_dispatch`).
export function otherTriggers (text) {
  const on = block(text, 'on')
  if (!on) throw new Error('bloc `on:` introuvable')
  if (on[0] !== 'on:') throw new Error('`on:` sur une ligne : forme non lue par ce contrôle')
  const others = []
  let event = null
  for (const l of on.slice(1)) {
    const head = /^ {2}([A-Za-z_]+):/.exec(l)
    if (head) {
      event = head[1]
      if (event !== 'push' && event !== 'workflow_dispatch') others.push(event)
      continue
    }
    if (event === 'push' && /^ {4}branches:/.test(l)) others.push('push (branches)')
  }
  return others
}

// Jobs du workflow : nom, `if:` de niveau job, et s'il cite un secret de signature.
export function jobs (text) {
  const body = block(text, 'jobs')
  if (!body) return []
  const out = []
  let job = null
  for (const l of body.slice(1)) {
    const head = /^ {2}([A-Za-z0-9_-]+):\s*$/.exec(l)
    if (head) { job = { name: head[1], if: undefined, signing: false }; out.push(job); continue }
    if (!job) continue
    const cond = /^ {4}if:\s*(.*)$/.exec(l)
    if (cond) job.if = cond[1].trim()
    if (SIGNING.test(l)) job.signing = true
  }
  return out
}

// Messages d'erreur ; vide si chaque job à secret de signature est réservé au tag et à la demande.
export function check (text) {
  const others = otherTriggers(text)
  const errors = []
  if (!others.length) return errors
  for (const j of jobs(text)) {
    if (j.signing && j.if !== GUARD) {
      errors.push(`${j.name} : cite un secret de signature et peut tourner sur ${others.join(', ')} ; garde attendue : if: ${GUARD}`)
    }
  }
  return errors
}

const DIR = '.seve/workflows'

test('aucun workflow ne remet une clé de signature hors du tag et de la demande', () => {
  const files = readdirSync(DIR).filter((f) => f.endsWith('.yml'))
  assert.ok(files.length > 0)
  const errors = files.flatMap((f) => check(readFileSync(join(DIR, f), 'utf8')).map((e) => `${f} › ${e}`))
  assert.deepEqual(errors, [])
})

test('les workflows signés sont bien vus par le contrôle (ni vide ni contourné)', () => {
  const signed = (f) => jobs(readFileSync(join(DIR, f), 'utf8')).filter((j) => j.signing).map((j) => j.name)
  assert.deepEqual(signed('agent-macos.yml'), ['binaries'])
  assert.deepEqual(signed('agent-windows.yml'), ['binaries'])
  assert.deepEqual(signed('agent-linux.yml'), ['packages'])
  assert.deepEqual(signed('agent-android.yml'), ['apk'])
  assert.deepEqual(otherTriggers(readFileSync(join(DIR, 'agent-macos.yml'), 'utf8')), ['schedule'])
  assert.deepEqual(otherTriggers(readFileSync(join(DIR, 'agent-linux.yml'), 'utf8')), ['schedule'])
  assert.deepEqual(otherTriggers(readFileSync(join(DIR, 'agent-windows.yml'), 'utf8')), ['push (branches)', 'schedule'])
})

const NIGHTLY = `name: x
on:
  push:
    tags: ['v*']
  schedule:
    - cron: '0 3 * * *'
  workflow_dispatch:
jobs:
  binaries:
    runs-on: [linux]
    steps:
      - name: Signe
        env:
          P12: \${{ secrets.RMM_MACOS_SIGNING_P12 }}
        run: true
  nightly:
    if: \${{ seve.event_name == 'schedule' }}
    runs-on: [linux]
    steps:
      - run: true
`

test('refuse un job signé sans garde dans un workflow de nuit', () => {
  assert.equal(check(NIGHTLY).length, 1)
  assert.match(check(NIGHTLY)[0], /^binaries : .*schedule/)
})

test('refuse une garde qui laisse passer la nuit', () => {
  const loose = NIGHTLY.replace('    runs-on: [linux]\n    steps:\n      - name: Signe',
    "    if: ${{ seve.event_name != 'pull_request' }}\n    runs-on: [linux]\n    steps:\n      - name: Signe")
  assert.equal(check(loose).length, 1)
})

test('accepte le job signé gardé, et un job sans secret de signature la nuit', () => {
  const guarded = NIGHTLY.replace('    runs-on: [linux]\n    steps:\n      - name: Signe',
    `    if: ${GUARD}\n    runs-on: [linux]\n    steps:\n      - name: Signe`)
  assert.deepEqual(check(guarded), [])
})

test('push de branche : la garde est exigée', () => {
  const push = NIGHTLY.replace("  schedule:\n    - cron: '0 3 * * *'\n", '').replace("    tags: ['v*']\n", "    tags: ['v*']\n    branches: [main]\n")
  assert.deepEqual(otherTriggers(push), ['push (branches)'])
  assert.equal(check(push).length, 1)
})

test('tag et demande seuls : pas de garde exigée', () => {
  const tagOnly = NIGHTLY.replace("  schedule:\n    - cron: '0 3 * * *'\n", '')
  assert.deepEqual(check(tagOnly), [])
})
