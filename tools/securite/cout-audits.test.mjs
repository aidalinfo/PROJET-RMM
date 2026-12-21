// Tests de tools/securite/cout-audits.mjs : job `audit` de .seve/workflows/checks.yml.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import {
  campaignFromPrompt, knownCampaigns, labelFromDate, activeMs, collect, render, replaceBlock, IDLE_GAP_MS,
} from './cout-audits.mjs'

const line = (o) => JSON.stringify(o)
const user = (text, ts) => line({ type: 'user', timestamp: ts, message: { role: 'user', content: text } })
const reply = (id, model, ts, usage) => line({ type: 'assistant', timestamp: ts, message: { id, model, usage } })
const U = { input_tokens: 10, cache_creation_input_tokens: 100, cache_read_input_tokens: 1000, output_tokens: 50 }

test('campagne : le label propre de la consigne, pas celui d\'une campagne citée', () => {
  assert.equal(campaignFromPrompt('Audit de sécurité de PROJET-RMM, campagne `071226` : agents'), '071226')
  assert.equal(campaignFromPrompt("# Campagne d'audit de sécurité `101226` de PROJET-RMM"), '101226')
  assert.equal(campaignFromPrompt("Campagne d'audit de sécurité `101226`, deuxième vague"), '101226')
  assert.equal(campaignFromPrompt('deuxième passe : suite de la campagne `291126`.'), null)
  assert.equal(campaignFromPrompt('revalidation d\'issues de la première campagne `291126` (session C'), null)
})

test('campagnes connues : lues dans le tableau du registre', () => {
  const reg = '| Campagne | Sha |\n|---|---|\n| `041226` | non relevé |\n| `111226` | `31a52a7` |\n'
  assert.deepEqual([...knownCampaigns(reg)], ['041226', '111226'])
  assert.ok(knownCampaigns(readFileSync(new URL('../../docs/securite/registre-couverture.md', import.meta.url), 'utf8')).has('111226'))
  assert.equal(labelFromDate(new Date('2026-12-04T09:00:00Z')), '041226')
})

test('temps actif : les attentes de plus de 10 minutes ne comptent pas', () => {
  assert.equal(activeMs([0, 60_000, 120_000]), 120_000)
  assert.equal(activeMs([0, 60_000, 60_000 + IDLE_GAP_MS]), 60_000)
  assert.equal(activeMs([]), 0)
})

test('collecte : Mythos seul, réponse comptée une fois, sous-agents inclus, sessions hors campagne à part', () => {
  const root = mkdtempSync(join(tmpdir(), 'cout-audits-'))
  const proj = join(root, '-home-x-projet-rmm-audit')
  mkdirSync(join(proj, 'aaaa1111-s', 'subagents'), { recursive: true })
  writeFileSync(join(proj, 'aaaa1111-s.jsonl'), [
    user('Audit de sécurité, campagne `081226` : protocole', '2026-12-08T10:00:00Z'),
    reply('m1', 'claude-mythos-5-2', '2026-12-08T10:01:00Z', U),
    reply('m1', 'claude-mythos-5-2', '2026-12-08T10:01:00Z', U), // même réponse, bloc suivant
    reply('m2', 'claude-opus-5-5', '2026-12-08T10:02:00Z', U), // autre modèle
    '{ligne tronquée',
  ].join('\n'))
  writeFileSync(join(proj, 'aaaa1111-s', 'subagents', 'agent-1.jsonl'),
    reply('m3', 'claude-mythos-5-2', '2026-12-08T10:03:00Z', U))
  // Rattachée par la date : la consigne parle d'audit et le 04/12 est une campagne du registre.
  writeFileSync(join(proj, 'bbbb2222-s.jsonl'), [
    user('regarde la consigne-audit-mythos-2.md', '2026-12-04T09:00:00Z'),
    reply('m4', 'claude-mythos-5-2', '2026-12-04T09:01:00Z', U),
  ].join('\n'))
  // Pilote : parle d'audit, mais le 09/12 n'est pas une campagne.
  writeFileSync(join(proj, 'cccc3333-s.jsonl'), [
    user('Point du matin, audit en cours', '2026-12-09T09:00:00Z'),
    reply('m5', 'claude-mythos-5-2', '2026-12-09T09:01:00Z', U),
  ].join('\n'))
  // Autre projet : ignoré.
  mkdirSync(join(root, '-home-x-autre'))
  writeFileSync(join(root, '-home-x-autre', 'dddd.jsonl'), reply('m6', 'claude-mythos-5-2', '2026-12-08T10:00:00Z', U))

  const sessions = collect(root, new Set(['041226', '081226']))
  assert.deepEqual(sessions.map((s) => [s.id, s.campaign, s.requests, s.subagentRequests]), [
    ['bbbb2222', '041226', 1, 0],
    ['aaaa1111', '081226', 2, 1],
    ['cccc3333', null, 1, 0],
  ])
  const a = sessions[1]
  assert.deepEqual([a.input, a.cacheWrite, a.cacheRead, a.output], [20, 200, 2000, 100])
  assert.equal(a.activeMs, 2 * 60_000)

  const md = render(sessions, new Date('2026-12-21T00:00:00Z'))
  assert.match(md, /\| `081226` \| 2026-12-08 \| 1 \| 2 \(1\) \| 0 h 02 \|/)
  assert.match(md, /\| \*\*Total\*\* \| \| 2 \| 3 \(1\) \|/)
  assert.match(md, /Hors campagne .* 1 sessions, 1 requêtes/)
})

test('réécriture : seul le bloc entre les marqueurs change', () => {
  const doc = readFileSync(new URL('../../docs/securite/audits-mythos.md', import.meta.url), 'utf8')
  const out = replaceBlock(doc, 'TABLEAU')
  assert.ok(out.includes('TABLEAU'))
  assert.equal(replaceBlock(out, 'AUTRE').includes('TABLEAU'), false)
  assert.ok(out.startsWith(doc.slice(0, 40)))
  assert.throws(() => replaceBlock('sans marqueurs', 'x'), /marqueurs absents/)
})
