// Clé publique de Google épinglée pour build/agent-android/pepk.sh (play-encryption-public-key.sha256, issue #50) : job `audit` de
// .seve/workflows/checks.yml. PEPK chiffre la clé de production Android vers cette clé publique ; une clé
// étrangère enverrait la clé de production à un autre que Google. Le script doit la refuser AVANT de lire
// le magasin de signature, et l'empreinte épinglée doit être celle du fichier versionné.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const SCRIPT = 'build/agent-android/pepk.sh'
const PEM = 'build/agent-android/play-encryption-public-key.pem'
const PIN = 'build/agent-android/play-encryption-public-key.sha256'
const REFUS = /clé publique de Google d'empreinte inattendue/

// Lance pepk.sh sans secrets (dossier vide) ni PEPK réel : seul le contrôle de la clé de Google est visé.
function run (key) {
  const dir = mkdtempSync(join(tmpdir(), 'pepk-'))
  try {
    const env = { PATH: process.env.PATH, PEPK_JAR: '/inexistant/pepk.jar', SIGNING_SECRETS_DIR: join(dir, 'secrets'), PLAY_ENCRYPTION_KEY: key(dir) }
    return spawnSync('sh', [SCRIPT, join(dir, 'out')], { env, encoding: 'utf8' })
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

test("l'empreinte épinglée est celle de la clé publique versionnée", () => {
  const pinned = readFileSync(PIN, 'utf8').split('\n').filter((l) => !l.startsWith('#')).join('').trim()
  assert.match(pinned, /^[0-9a-f]{64}$/)
  assert.equal(pinned, createHash('sha256').update(readFileSync(PEM)).digest('hex'))
  assert.match(readFileSync(SCRIPT, 'utf8'), /^google_pin=build\/agent-android\/play-encryption-public-key\.sha256$/m)
})

test("pepk.sh refuse une clé publique d'une autre empreinte, avant tout le reste", () => {
  const r = run((dir) => {
    const f = join(dir, 'etrangere.pem')
    writeFileSync(f, '-----BEGIN PUBLIC KEY-----\nAAAAB3NzaC1yc2EAAAADAQABAAABAQCétrangère\n-----END PUBLIC KEY-----\n')
    return f
  })
  assert.notEqual(r.status, 0)
  assert.match(r.stderr, REFUS)
  // Refus avant la clé d'essai ou le magasin : aucune trace de keytool ni de secrets.
  assert.doesNotMatch(r.stdout, /secrets de signature absents/)
})

test('pepk.sh laisse passer la clé publique versionnée', () => {
  const r = run(() => PEM)
  assert.doesNotMatch(r.stderr, REFUS)
})
