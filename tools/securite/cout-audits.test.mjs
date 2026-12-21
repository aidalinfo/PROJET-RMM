// Tests de tools/securite/cout-audits.mjs : job `audit` de .seve/workflows/checks.yml.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import {
  campaignFromPrompt, knownCampaigns, labelFromDate, activeMs, collect, render, replaceBlock, IDLE_GAP_MS,
  securityIssues, tasksFixingIssues, parentTask, readFindings,
} from './cout-audits.mjs'

const line = (o) => JSON.stringify(o)
const user = (text, ts, branch) => line({ type: 'user', timestamp: ts, gitBranch: branch, message: { role: 'user', content: text } })
const reply = (id, model, ts, usage, branch) => line({ type: 'assistant', timestamp: ts, gitBranch: branch, message: { id, model, usage } })
const U = { input_tokens: 10, cache_creation_input_tokens: 100, cache_read_input_tokens: 1000, output_tokens: 50 }
const MY = 'claude-mythos-5-2'
const OP = 'claude-opus-5-5'

test("campagne : le label propre de la consigne, pas celui d'une campagne citée", () => {
  assert.equal(campaignFromPrompt('Audit de sécurité de PROJET-RMM, campagne `071226` : agents'), '071226')
  assert.equal(campaignFromPrompt("# Campagne d'audit de sécurité `101226` de PROJET-RMM"), '101226')
  assert.equal(campaignFromPrompt("Campagne d'audit de sécurité `101226`, deuxième vague"), '101226')
  assert.equal(campaignFromPrompt('deuxième passe : suite de la campagne `291126`.'), null)
  assert.equal(campaignFromPrompt("revalidation d'issues de la première campagne `291126` (session C"), null)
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

test('issues : campagne la plus ancienne, gravité, état ; les autres issues écartées', () => {
  const issues = securityIssues([
    { number: 1, state: 'CLOSED', title: 'sécurité(x): a', labels: [{ name: '071226' }, { name: '291126' }, { name: 'securite:moyenne' }] },
    { number: 2, state: 'OPEN', title: 'sécurité(y): b', labels: [] },
    { number: 3, state: 'OPEN', title: 'feat(landing): c', labels: [{ name: 'moussi:palmi' }] },
  ])
  assert.deepEqual(issues, [
    { number: 1, open: false, campaign: '291126', severity: 'moyenne' },
    { number: 2, open: true, campaign: null, severity: null },
  ])
})

test('commits : tâche Sève → issues de sécurité traitées', () => {
  const log = [
    '\x1efix(server-core): clôt les cibles (#2, #58)\x1fcorps\n\nSeve-Task: t_aaa\n',
    "\x1echore(release): fusionne\x1fCette session prend l'issue GitHub #10 « sécurité »\n\nSeve-Task: t_bbb\n",
    '\x1efeat(landing): page (#300)\x1fSeve-Task: t_ccc\n',
    '\x1efix(x): sans tâche (#2)\x1fcorps\n',
  ].join('')
  const map = tasksFixingIssues(log, new Set([2, 10, 58]))
  assert.deepEqual([...map.keys()], ['t_aaa', 't_bbb'])
  assert.deepEqual([...map.get('t_aaa').issues], [2, 58])
  assert.deepEqual([...map.get('t_bbb').issues], [10])
})

test('tâche mère : lue dans la consigne d\'une session ouverte par un agent', () => {
  assert.equal(parentTask("(Session ouverte par l'agent de la tâche `t_mx8rhk2iq585` du projet `projet-rmm`, « x ».)"), 't_mx8rhk2iq585')
  assert.equal(parentTask('Continue l\'audit'), null)
})

test('collecte : audit, correction, pilotage, sessions sans rapport', () => {
  const root = mkdtempSync(join(tmpdir(), 'cout-audits-'))
  const proj = join(root, '-home-x-projet-rmm-audit')
  mkdirSync(join(proj, 'aaaa1111-s', 'subagents'), { recursive: true })
  const opened = "(Session ouverte par l'agent de la tâche `t_pilot` du projet `projet-rmm`, « x ».) "
  // Audit : réponses Mythos comptées une fois, sous-agents compris ; la réponse Opus n'y entre pas.
  writeFileSync(join(proj, 'aaaa1111-s.jsonl'), [
    user(`${opened}Audit de sécurité, campagne \`081226\` : protocole`, '2026-12-08T10:00:00Z', 'seve/t_audit'),
    reply('m1', MY, '2026-12-08T10:01:00Z', U),
    reply('m1', MY, '2026-12-08T10:01:00Z', U), // même réponse, bloc suivant
    reply('m2', OP, '2026-12-08T10:02:00Z', U),
    line({ type: 'assistant', timestamp: '2026-12-08T10:02:30Z', message: { id: 'x', model: '<synthetic>', usage: U } }),
    '{ligne tronquée',
  ].join('\n'))
  writeFileSync(join(proj, 'aaaa1111-s', 'subagents', 'agent-1.jsonl'), reply('m3', MY, '2026-12-08T10:03:00Z', U))
  // Rattachée par la date : la consigne parle d'audit et le 04/12 est une campagne du registre.
  writeFileSync(join(proj, 'bbbb2222-s.jsonl'), [
    user('regarde la consigne-audit-mythos-2.md', '2026-12-04T09:00:00Z'),
    reply('m4', MY, '2026-12-04T09:01:00Z', U),
  ].join('\n'))
  // Correction : sa tâche a intégré un commit sur une issue de sécurité.
  writeFileSync(join(proj, 'cccc3333-s.jsonl'), [
    user(`${opened}Cette session prend l'issue #2`, '2026-12-07T10:00:00Z', 'seve/t_fix'),
    reply('m5', OP, '2026-12-07T10:01:00Z', U, 'seve/t_fix'),
    reply('m6', OP, '2026-12-07T10:03:00Z', U, 'seve/t_fix'),
  ].join('\n'))
  // Pilotage : sa tâche a ouvert les deux sessions ci-dessus.
  writeFileSync(join(proj, 'dddd4444-s.jsonl'), [
    user('il faut continuer avec Mythos', '2026-12-07T09:00:00Z', 'seve/t_pilot'),
    reply('m7', OP, '2026-12-07T09:01:00Z', U, 'seve/t_pilot'),
  ].join('\n'))
  // Sans rapport, mais sur Mythos : compte dans le total Mythos du projet seulement.
  writeFileSync(join(proj, 'eeee5555-s.jsonl'), [
    user('Point du matin, audit en cours', '2026-12-09T09:00:00Z', 'seve/t_autre'),
    reply('m8', MY, '2026-12-09T09:01:00Z', U),
  ].join('\n'))
  // Autre projet : ignoré.
  mkdirSync(join(root, '-home-x-autre'))
  writeFileSync(join(root, '-home-x-autre', 'ffff.jsonl'), reply('m9', MY, '2026-12-08T10:00:00Z', U))

  const fixing = new Map([['t_fix', { issues: new Set([2]), subject: 'fix(core): clôt les cibles (#2)' }]])
  const sessions = collect(root, new Set(['041226', '081226']), fixing)
  assert.deepEqual(sessions.map((s) => [s.id, s.kind, s.campaign]), [
    ['bbbb2222', 'audit', '041226'],
    ['dddd4444', 'pilotage', null],
    ['cccc3333', 'correction', null],
    ['aaaa1111', 'audit', '081226'],
    ['eeee5555', null, null],
  ])
  const a = sessions[3]
  assert.deepEqual([a.mythos.requests, a.mythos.subagentRequests, a.other.requests], [2, 1, 1])
  assert.deepEqual([a.mythos.input, a.mythos.cacheWrite, a.mythos.cacheRead, a.mythos.output], [20, 200, 2000, 100])
  assert.equal(a.mythos.activeMs, 2 * 60_000)
  assert.deepEqual(sessions[2].fixes, [2])

  const issues = [
    { number: 2, open: false, campaign: '081226', severity: 'moyenne' },
    { number: 7, open: true, campaign: '291126', severity: 'basse' },
  ]
  const md = render(sessions, issues, new Date('2026-12-21T00:00:00Z'))
  assert.match(md, /\| \*\*Mythos, tout le projet\*\* \(2026-12-04 → 2026-12-09\) \| 3 \|/)
  assert.match(md, /\| dont audits de sécurité \| 2 \|/)
  assert.match(md, /\| Corrections des issues \(Opus\) \| 1 \| 0 h 02 \|/)
  assert.match(md, /\| Pilotage des audits et corrections \(Opus\) \| 1 \|/)
  assert.match(md, /ouvertes par les campagnes : \*\*2\*\*, dont 1 encore ouvertes ; 1 traitées/)
  assert.match(md, /\| `291126` \| non mesurée \| \| \| \| non relevé \| 1 \(1\) \|/)
  assert.match(md, /\| `081226` \| 2026-12-08 \| 1 \| 2 \(1\) \| 0 h 02 \| non relevé \| 1 \(0\) \|/)
  assert.match(md, /\| `cccc3333` \| 2026-12-07 10:01 \| fix\(core\): clôt les cibles \| #2 \|/)
})

test('constats : rapports au format à tableaux seulement, rejetés écartés', () => {
  const dir = mkdtempSync(join(tmpdir(), 'rapports-'))
  const report = (name, title, json, tables = true) => {
    mkdirSync(join(dir, name))
    writeFileSync(join(dir, name, 'RAPPORT.md'), `# ${title}\n\n${tables ? '## Confirmés\n\n| 1 | moyenne |\n\n## À valider\n' : '## Reprise\n'}`)
    writeFileSync(join(dir, name, 'constats.json'), JSON.stringify(json))
  }
  report('2026-12-08-2', 'Audit de sécurité : PROJET-RMM, campagne 081226, zones jamais lues', [
    { id: '1', statut: 'confirmé' }, { id: '2', statut: 'à valider' }, { id: '3', statut: 'rejeté' },
  ])
  report('2026-12-11-1', 'Audit de sécurité de PROJET-RMM (PALMI), campagne `111226`', {
    a: { id: '1', statut: 'confirme' }, b: { id: 'V1', statut: 'a-valider' },
  })
  // Ancien format, sans tableaux : constats.json partiel, non compté.
  report('2026-12-04-1', 'Audit de sécurité PROJET-RMM, campagne 041226', [{ id: 'T1', statut: 'confirmé' }], false)
  const f = readFindings(dir)
  assert.deepEqual(Object.fromEntries(f), { '081226': { total: 2, toValidate: 1 }, '111226': { total: 2, toValidate: 1 } })
  assert.equal(readFindings(join(dir, 'absent')).size, 0)

  const md = render([], [{ number: 1, open: true, campaign: '081226', severity: 'moyenne' }], new Date('2026-12-21T00:00:00Z'), f)
  assert.match(md, /\| `081226` \| non mesurée \| \| \| \| 2 \(1\) \| 1 \(1\) \|/)
  assert.match(md, /Constats relevés par `081226`, `111226` .*: \*\*4\*\*, pour 1 issues/)
})

test('réécriture : seul le bloc entre les marqueurs change', () => {
  const doc = readFileSync(new URL('../../docs/securite/audits-mythos.md', import.meta.url), 'utf8')
  const out = replaceBlock(doc, 'TABLEAU')
  assert.ok(out.includes('TABLEAU'))
  assert.equal(replaceBlock(out, 'AUTRE').includes('TABLEAU'), false)
  assert.ok(out.startsWith(doc.slice(0, 40)))
  assert.throws(() => replaceBlock('sans marqueurs', 'x'), /marqueurs absents/)
})
