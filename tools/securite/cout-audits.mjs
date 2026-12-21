#!/usr/bin/env node
// Coût des audits de sécurité Mythos et de leurs corrections : temps, tokens et issues, par campagne et par
// session.
//
//   node tools/securite/cout-audits.mjs            # affiche les tableaux Markdown
//   node tools/securite/cout-audits.mjs --write    # les réécrit dans docs/securite/audits-mythos.md
//   node tools/securite/cout-audits.mjs --dir <dossier>   # autre dossier d'historiques (défaut ~/.claude/projects)
//   node tools/securite/cout-audits.mjs --rapports <dossier>   # autre dossier de rapports (défaut ~/audits-securite/projet-rmm)
//
// SOURCES, toutes lues sur le poste qui a lancé les sessions :
//   - les historiques de session de Claude Code (`~/.claude/projects/<projet>/<session>.jsonl`, et
//     `<session>/subagents/*.jsonl` pour les sous-agents). Chaque réponse du modèle y porte `message.model`,
//     `message.usage`, un horodatage et la branche (`gitBranch`, `seve/<tâche>`). Une même réponse peut
//     figurer sur plusieurs lignes (blocs successifs) : elle est comptée une fois, par `message.id` ;
//   - l'historique git de HEAD : chaque commit intégré par Sève porte `Seve-Task: <tâche>`, son titre les
//     issues traitées (`(#2, #58)`) et son corps « prend l'issue GitHub #n » ;
//   - les issues GitHub du dépôt (`gh issue list`), avec leurs labels de campagne (`JJMMAA`) et de gravité ;
//   - les rapports d'audit, hors dépôt (`~/audits-securite/projet-rmm/<date>-<n>/`) : `RAPPORT.md` et
//     `constats.json`, pour le nombre de constats relevés. Seuls comptent les rapports au format à tableaux
//     (sections « ## Confirmés » et « ## À valider »), dont `constats.json` liste tous les constats de la
//     campagne ; les rapports plus anciens, rédigés au fil des reprises, n'en donnent pas de compte fiable.
//
// Le script se lance donc à la main sur ce poste, à la fin d'une campagne ; le fichier réécrit s'engage comme
// une documentation.
//
// Classement d'une session :
//   - **audit** : elle a des réponses Mythos et se rattache à une campagne. Le label que sa consigne donne
//     comme sa propre campagne (« campagne `081226` : », « Campagne d'audit de sécurité `111226` de
//     PROJET-RMM ») ; à défaut, si la consigne parle d'audit et que sa date de début est le label d'une
//     campagne du registre de couverture, cette campagne. Seules ses réponses Mythos sont comptées ;
//   - **correction** : sinon, si sa tâche Sève a intégré un commit qui traite une issue de sécurité. Toutes
//     ses réponses sont comptées (Opus en pratique) ;
//   - **pilotage** : sinon, si sa tâche Sève a ouvert une session d'audit ou de correction (consigne
//     « (Session ouverte par l'agent de la tâche `t_…` ») ;
//   - le reste n'est pas un travail de sécurité. Ses réponses Mythos entrent seulement dans le temps total
//     d'utilisation de Mythos sur le projet.
import { readFileSync, writeFileSync, readdirSync, existsSync, statSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { join } from 'node:path'
import { homedir } from 'node:os'
import { fileURLToPath } from 'node:url'

// Écart au-delà duquel deux réponses successives ne comptent pas dans le temps actif (attente humaine,
// session laissée ouverte).
export const IDLE_GAP_MS = 10 * 60 * 1000
// Au-delà, l'attente d'une réponse humaine est une absence (nuit, week-end), pas un temps de décision.
export const ABSENCE_MS = 4 * 60 * 60 * 1000

// Messages « user » qui ne sont pas tapés par l'humain : balises du harnais, messages de Sève Desktop et du
// pilote, consigne d'une session ouverte par un agent, résultat d'une sous-tâche.
const AUTOMATIC = /^\s*(<|\[Pilote Sève|\[Recette locale|\(Session ouverte|Mise à jour : Sève|Évènements du projet|Résultat de la sous)/

// Temps humain d'une session (fichier principal seulement) : messages tapés par l'humain et, pour chaque
// question de l'agent (outil AskUserQuestion, ou dernier paragraphe d'une réponse qui contient « ? »), le
// délai jusqu'à la réponse. Une question restée sans réponse ne compte pas.
export function humanTime(file) {
  const h = { messages: 0, waits: [] }
  let pending = null // { t, ask }
  for (const e of entries(file)) {
    const m = e.message
    if (!e.timestamp || !m || typeof m !== 'object') continue
    const t = Date.parse(e.timestamp)
    const content = m.content
    if (e.type === 'assistant' && Array.isArray(content)) {
      if (content.some((b) => b?.type === 'tool_use' && b.name === 'AskUserQuestion')) {
        pending = { t, ask: true }
        continue
      }
      const text = content.filter((b) => b?.type === 'text').map((b) => b.text).join('\n').trim()
      if (text) {
        const lastParagraph = text.split(/\n\s*\n/).at(-1)
        pending = lastParagraph.includes('?') ? { t, ask: false } : null
      }
      continue
    }
    if (e.type !== 'user' || e.isMeta) continue
    if (Array.isArray(content) && content.some((b) => b?.type === 'tool_result')) {
      // Réponse à AskUserQuestion : elle arrive comme résultat d'outil.
      if (pending?.ask) {
        h.waits.push(t - pending.t)
        pending = null
      }
      continue
    }
    const text = textOf(content)
    if (!text.trim() || AUTOMATIC.test(text)) continue
    h.messages += 1
    if (pending && !pending.ask) h.waits.push(t - pending.t)
    pending = null
  }
  return h
}

const DOC = fileURLToPath(new URL('../../docs/securite/audits-mythos.md', import.meta.url))
const REGISTRY = fileURLToPath(new URL('../../docs/securite/registre-couverture.md', import.meta.url))
const BEGIN = '<!-- debut:mesures (généré par tools/securite/cout-audits.mjs, ne pas éditer à la main) -->'
const END = '<!-- fin:mesures -->'
const SEVERITIES = ['critique', 'haute', 'moyenne', 'basse']

const isMythos = (model) => String(model ?? '').includes('mythos')
// Réponses fabriquées par Claude Code lui-même (erreurs, interruptions) : pas un appel au modèle.
const isRealModel = (model) => Boolean(model) && model !== '<synthetic>'

// Label de campagne que la consigne donne comme le sien. « suite de la campagne `291126`. » ou « première
// campagne `291126` (session C… » parlent d'une autre campagne et ne comptent pas.
export function campaignFromPrompt(prompt) {
  const own = /[Cc]ampagne (?:d'audit de sécurité )?`(\d{6})`(?= :| de PROJET|,)/.exec(prompt)
  return own ? own[1] : null
}

// Labels des campagnes déclarées dans le tableau « Campagnes » du registre (première colonne).
export function knownCampaigns(registry) {
  return new Set([...registry.matchAll(/^\| `(\d{6})` \|/gm)].map((m) => m[1]))
}

export function labelFromDate(date) {
  const d = String(date.getUTCDate()).padStart(2, '0')
  const m = String(date.getUTCMonth() + 1).padStart(2, '0')
  return `${d}${m}${String(date.getUTCFullYear()).slice(2)}`
}

// `JJMMAA` → clé triable `AAMMJJ`.
const labelKey = (label) => label.slice(4) + label.slice(2, 4) + label.slice(0, 2)

function textOf(content) {
  if (typeof content === 'string') return content
  if (Array.isArray(content)) {
    return content.filter((b) => b && b.type === 'text').map((b) => b.text).join(' ')
  }
  return ''
}

// Lit les lignes JSON d'un historique ; une ligne illisible (fichier en cours d'écriture) est ignorée.
function* entries(file) {
  for (const line of readFileSync(file, 'utf8').split('\n')) {
    if (!line.trim()) continue
    let entry
    try {
      entry = JSON.parse(line)
    } catch {
      continue
    }
    yield entry
  }
}

function firstPrompt(file) {
  for (const e of entries(file)) {
    if (e.type !== 'user') continue
    const text = textOf(e.message?.content).trim()
    if (text && !text.startsWith('<')) return text
  }
  return ''
}

const emptyStats = () => ({ requests: 0, subagentRequests: 0, input: 0, cacheWrite: 0, cacheRead: 0, output: 0, times: [] })

function finish(s) {
  s.times.sort((a, b) => a - b)
  s.start = s.times[0]
  s.end = s.times.at(-1)
  s.activeMs = activeMs(s.times)
  return s
}

// Agrège les réponses d'une session (fichier principal et sous-agents), à part pour Mythos et pour les
// autres modèles. Rend aussi les tâches Sève de la session (branches `seve/<tâche>`).
export function measureSession(files) {
  const seen = new Set()
  const mythos = emptyStats()
  const other = emptyStats()
  const tasks = new Set()
  for (const { file, subagent } of files) {
    for (const e of entries(file)) {
      const branch = /^seve\/(t_\w+)$/.exec(e.gitBranch ?? '')
      if (branch) tasks.add(branch[1])
      const m = e.message
      if (!m || typeof m !== 'object' || !isRealModel(m.model)) continue
      const key = m.id ?? `${file}:${e.uuid}`
      if (seen.has(key)) continue
      seen.add(key)
      const s = isMythos(m.model) ? mythos : other
      const u = m.usage ?? {}
      s.requests += 1
      if (subagent) s.subagentRequests += 1
      s.input += u.input_tokens ?? 0
      s.cacheWrite += u.cache_creation_input_tokens ?? 0
      s.cacheRead += u.cache_read_input_tokens ?? 0
      s.output += u.output_tokens ?? 0
      if (e.timestamp) s.times.push(Date.parse(e.timestamp))
    }
  }
  return { mythos: finish(mythos), other: finish(other), tasks: [...tasks] }
}

// Temps actif : somme des écarts entre réponses successives (sous-agents parallèles confondus) qui restent
// sous IDLE_GAP_MS. C'est un temps « au mur » pendant lequel le modèle travaillait, pas un temps de calcul.
export function activeMs(times) {
  let total = 0
  for (let i = 1; i < times.length; i += 1) {
    const gap = times[i] - times[i - 1]
    if (gap < IDLE_GAP_MS) total += gap
  }
  return total
}

// Issues de sécurité : label de campagne ou de gravité, ou titre « sécurité(… ».
export function securityIssues(issues) {
  return issues
    .filter((i) => i.labels.some((l) => /^\d{6}$/.test(l.name) || l.name.startsWith('securite:')) || /^sécurité/i.test(i.title))
    .map((i) => {
      const names = i.labels.map((l) => l.name)
      const campaigns = names.filter((n) => /^\d{6}$/.test(n)).sort((a, b) => labelKey(a).localeCompare(labelKey(b)))
      const sev = names.find((n) => n.startsWith('securite:'))
      const open = i.state === 'OPEN'
      // Fermée comme « non retenue » : décidée, mais pas corrigée.
      const notPlanned = !open && i.stateReason === 'NOT_PLANNED'
      return { number: i.number, open, notPlanned, campaign: campaigns[0] ?? null, severity: sev ? sev.slice('securite:'.length) : null }
    })
}

// Tâche Sève → issues de sécurité traitées par ses commits intégrés. `log` : sortie de
// `git log --format=%x1e%s%x1f%b`.
export function tasksFixingIssues(log, securityNumbers) {
  const byTask = new Map()
  for (const chunk of log.split('\x1e').slice(1)) {
    const sep = chunk.indexOf('\x1f')
    const subject = chunk.slice(0, sep)
    const body = chunk.slice(sep + 1)
    const task = /Seve-Task: (t_\w+)/.exec(body)
    if (!task) continue
    const refs = new Set()
    const tail = /\(([^()]*#\d+[^()]*)\)\s*$/.exec(subject)
    if (tail) for (const n of tail[1].matchAll(/#(\d+)/g)) refs.add(Number(n[1]))
    for (const n of body.matchAll(/prend l(?:'|’)issue GitHub #(\d+)/g)) refs.add(Number(n[1]))
    const fixed = [...refs].filter((n) => securityNumbers.has(n))
    if (!fixed.length) continue
    const entry = byTask.get(task[1]) ?? { issues: new Set(), subject }
    for (const n of fixed) entry.issues.add(n)
    byTask.set(task[1], entry)
  }
  return byTask
}

// Constats relevés par campagne, lus dans les rapports au format à tableaux. Un constat rejeté ne compte
// pas ; un constat « à valider » compte, à part. Rend Map(campagne → { total, toValidate }).
export function readFindings(dir) {
  const out = new Map()
  if (!dir || !existsSync(dir)) return out
  for (const name of readdirSync(dir).sort()) {
    const report = join(dir, name, 'RAPPORT.md')
    const file = join(dir, name, 'constats.json')
    if (!existsSync(report) || !existsSync(file)) continue
    const text = readFileSync(report, 'utf8')
    const campaign = /^# .*?`?(\d{6})`?/m.exec(text)
    if (!campaign || !/^## Confirmés/m.test(text)) continue
    let data
    try {
      data = JSON.parse(readFileSync(file, 'utf8'))
    } catch {
      continue
    }
    const list = Array.isArray(data) ? data : Object.values(data).find(Array.isArray) ?? Object.values(data)
    const kept = list.filter((c) => c && !/rejet/i.test(String(c.statut ?? '')))
    const prev = out.get(campaign[1]) ?? { total: 0, toValidate: 0 }
    prev.total += kept.length
    prev.toValidate += kept.filter((c) => /valider/i.test(String(c.statut ?? ''))).length
    out.set(campaign[1], prev)
  }
  return out
}

export function collect(root, campaigns, fixingTasks = new Map()) {
  const sessions = []
  for (const project of readdirSync(root)) {
    if (!project.includes('projet-rmm')) continue
    const dir = join(root, project)
    for (const name of readdirSync(dir)) {
      if (!name.endsWith('.jsonl')) continue
      const id = name.slice(0, -'.jsonl'.length)
      const main = join(dir, name)
      const files = [{ file: main, subagent: false }]
      const subDir = join(dir, id, 'subagents')
      if (existsSync(subDir) && statSync(subDir).isDirectory()) {
        for (const sub of readdirSync(subDir)) {
          if (sub.endsWith('.jsonl')) files.push({ file: join(subDir, sub), subagent: true })
        }
      }
      const m = measureSession(files)
      if (m.mythos.requests + m.other.requests === 0) continue
      const prompt = firstPrompt(main)
      const session = { id: id.slice(0, 8), prompt, mythos: m.mythos, other: m.other, tasks: m.tasks, human: humanTime(main), kind: null, campaign: null, fixes: [], subject: null }
      if (m.mythos.requests) {
        const start = labelFromDate(new Date(m.mythos.start))
        session.campaign = campaignFromPrompt(prompt) ?? (/audit/i.test(prompt) && campaigns.has(start) ? start : null)
      }
      const fixing = m.tasks.map((t) => fixingTasks.get(t)).filter(Boolean)
      if (session.campaign) {
        session.kind = 'audit'
      } else if (fixing.length) {
        session.kind = 'correction'
        session.fixes = [...new Set(fixing.flatMap((f) => [...f.issues]))].sort((a, b) => a - b)
        session.subject = fixing[0].subject
      }
      session.start = Math.min(...[m.mythos.start, m.other.start].filter((t) => t !== undefined))
      sessions.push(session)
    }
  }
  // Pilotage : les sessions dont la tâche a ouvert une session d'audit ou de correction.
  const parents = new Set(sessions.filter((s) => s.kind).map((s) => parentTask(s.prompt)).filter(Boolean))
  for (const s of sessions) {
    if (!s.kind && s.tasks.some((t) => parents.has(t))) s.kind = 'pilotage'
  }
  return sessions.sort((a, b) => a.start - b.start)
}

// Tâche qui a ouvert la session : « (Session ouverte par l'agent de la tâche `t_…` du projet … ».
export function parentTask(prompt) {
  const m = /^\(Session ouverte par l(?:'|’)agent de la tâche `(t_\w+)`/.exec(prompt)
  return m ? m[1] : null
}

const fmtInt = (n) => n.toLocaleString('fr-FR').replace(/\u202f|\u00a0/g, ' ')
const fmtMtok = (n) => `${(n / 1e6).toLocaleString('fr-FR', { minimumFractionDigits: 2, maximumFractionDigits: 2 })} M`
const fmtHours = (ms) => {
  const min = Math.round(ms / 60000)
  return `${Math.floor(min / 60)} h ${String(min % 60).padStart(2, '0')}`
}
const fmtDay = (t) => new Date(t).toISOString().slice(0, 10)
const fmtTime = (t) => new Date(t).toISOString().slice(0, 16).replace('T', ' ')
// Hors cache lu : entrées neuves, écritures de cache et sorties.
const fresh = (s) => s.input + s.cacheWrite + s.output

// Somme de statistiques de sessions. `wallMs` : temps actif au mur, les sessions parallèles comptées une fois.
function sumOf(list) {
  const t = { sessions: list.length, requests: 0, subagentRequests: 0, input: 0, cacheWrite: 0, cacheRead: 0, output: 0, activeMs: 0 }
  for (const s of list) {
    for (const k of ['requests', 'subagentRequests', 'input', 'cacheWrite', 'cacheRead', 'output', 'activeMs']) t[k] += s[k]
  }
  const all = list.flatMap((s) => s.times).sort((a, b) => a - b)
  t.wallMs = activeMs(all)
  t.start = all[0]
  t.end = all.at(-1)
  return t
}

const days = (t) => (fmtDay(t.start) === fmtDay(t.end) ? fmtDay(t.start) : `${fmtDay(t.start)} → ${fmtDay(t.end)}`)
const tokCols = (s) => `${fmtMtok(s.output)} | ${fmtMtok(s.input + s.cacheWrite)} | ${fmtMtok(s.cacheRead)}`
const TOK_HEAD = 'Sorties | Entrées neuves et cache écrit | Cache lu'

// Tableaux Markdown. `issues` : sortie de securityIssues ; `now` date la mesure ; `findings` : sortie de
// readFindings.
export function render(sessions, issues = [], now = new Date(), findings = new Map()) {
  const audits = sessions.filter((s) => s.kind === 'audit')
  const fixes = sessions.filter((s) => s.kind === 'correction')
  const pilots = sessions.filter((s) => s.kind === 'pilotage')
  const byCampaign = new Map()
  for (const s of audits) byCampaign.set(s.campaign, [...(byCampaign.get(s.campaign) ?? []), s])
  const issuesBy = new Map()
  for (const i of issues) if (i.campaign) issuesBy.set(i.campaign, [...(issuesBy.get(i.campaign) ?? []), i])
  const campaigns = [...new Set([...byCampaign.keys(), ...issuesBy.keys()])].sort((a, b) => labelKey(a).localeCompare(labelKey(b)))
  const countIssues = (list = []) => `${list.length} (${list.filter((i) => i.open).length})`
  // Trois colonnes : ouvertes par l'audit, traitées (fermées ; non retenues entre parenthèses), encore ouvertes.
  const issueCols = (list = []) => {
    const closed = list.filter((i) => !i.open)
    const np = closed.filter((i) => i.notPlanned).length
    return `${list.length} | ${closed.length}${np ? ` (dont ${np} non retenues)` : ''} | ${list.length - closed.length}`
  }
  const countFindings = (c) => (findings.has(c) ? `${findings.get(c).total} (${findings.get(c).toValidate})` : 'non relevé')

  const mythosAll = sumOf(sessions.filter((s) => s.mythos.requests).map((s) => s.mythos))
  const auditT = audits.length ? sumOf(audits.map((s) => s.mythos)) : null
  const fixT = fixes.length ? sumOf(fixes.map((s) => s.other)) : null
  const pilotT = pilots.length ? sumOf(pilots.map((s) => s.other)) : null
  const fixedIssues = new Set(fixes.flatMap((s) => s.fixes))
  const campaignIssues = issues.filter((i) => i.campaign)

  const out = []
  out.push(`Mesuré le ${fmtDay(now)} sur les historiques de session Claude Code du poste de pilotage.`, '')
  out.push('### Synthèse', '')
  out.push('| | Sessions | Temps actif cumulé | Temps actif au mur | Tokens hors cache lu | Cache lu |')
  out.push('|---|---|---|---|---|---|')
  if (mythosAll.requests) out.push(`| **Mythos, tout le projet** (${days(mythosAll)}) | ${sessions.filter((s) => s.mythos.requests).length} | ${fmtHours(mythosAll.activeMs)} | ${fmtHours(mythosAll.wallMs)} | ${fmtMtok(fresh(mythosAll))} | ${fmtMtok(mythosAll.cacheRead)} |`)
  if (auditT) out.push(`| dont audits de sécurité | ${auditT.sessions} | ${fmtHours(auditT.activeMs)} | ${fmtHours(auditT.wallMs)} | ${fmtMtok(fresh(auditT))} | ${fmtMtok(auditT.cacheRead)} |`)
  if (fixT) out.push(`| Corrections des issues (Opus) | ${fixT.sessions} | ${fmtHours(fixT.activeMs)} | ${fmtHours(fixT.wallMs)} | ${fmtMtok(fresh(fixT))} | ${fmtMtok(fixT.cacheRead)} |`)
  if (pilotT) out.push(`| Pilotage des audits et corrections (Opus) | ${pilotT.sessions} | ${fmtHours(pilotT.activeMs)} | ${fmtHours(pilotT.wallMs)} | ${fmtMtok(fresh(pilotT))} | ${fmtMtok(pilotT.cacheRead)} |`)
  out.push('')
  if (campaignIssues.length) {
    const closed = campaignIssues.filter((i) => !i.open)
    const np = closed.filter((i) => i.notPlanned).length
    out.push(`Issues de sécurité ouvertes par les audits : **${campaignIssues.length}**. Traitées (fermées) : **${closed.length}**${np ? `, dont ${np} non retenues` : ''}. Encore ouvertes : **${campaignIssues.length - closed.length}**. Parmi les traitées, ${[...fixedIssues].filter((n) => closed.some((i) => i.number === n)).length} l'ont été par une session de correction de ce poste.`)
    const others = issues.filter((i) => !i.campaign)
    if (others.length) out.push(`Hors campagne (titre « sécurité(… » sans label de campagne) : ${others.length} issues, non comptées.`)
    if (findings.size) {
      const labels = [...findings.keys()].sort((a, b) => labelKey(a).localeCompare(labelKey(b)))
      const total = labels.reduce((n, c) => n + findings.get(c).total, 0)
      const opened = labels.reduce((n, c) => n + (issuesBy.get(c) ?? []).length, 0)
      out.push(`Constats relevés par ${labels.map((c) => `\`${c}\``).join(', ')} (seules campagnes dont le rapport les compte) : **${total}**, pour ${opened} issues ouvertes par ces campagnes. Les autres sont devenus des commentaires sur des issues existantes, ou n'ont pas encore été publiés.`)
    }
    out.push('')
  }

  const kinds = [['Audits (Mythos)', audits], ['Corrections (Opus)', fixes], ['Pilotage (Opus)', pilots]].filter(([, l]) => l.length)
  const humanRow = (label, list) => {
    const waits = list.flatMap((s) => s.human?.waits ?? []).sort((a, b) => a - b)
    const decided = waits.filter((w) => w <= ABSENCE_MS)
    const absences = waits.length - decided.length
    const total = decided.reduce((n, w) => n + w, 0)
    const median = decided.length ? decided[Math.floor((decided.length - 1) / 2)] : 0
    const messages = list.reduce((n, s) => n + (s.human?.messages ?? 0), 0)
    return `| ${label} | ${list.length} | ${messages} | ${waits.length} | ${fmtHours(total)} | ${decided.length ? `${Math.round(median / 60000)} min` : ''} | ${decided.length ? `${Math.round(decided.at(-1) / 60000)} min` : ''} | ${absences} |`
  }
  if (kinds.length) {
    out.push('### Temps humain', '')
    out.push('Questions posées par les agents sur la marche à suivre (choix d\'un correctif, publication, intégration) et délai de réponse. Les attentes de plus de 4 h sont des absences, comptées à part.', '')
    out.push('| | Sessions | Messages tapés | Questions de l\'agent | Temps de décision cumulé | Médiane | Plus longue | Absences (> 4 h) |')
    out.push('|---|---|---|---|---|---|---|---|')
    for (const [label, list] of kinds) out.push(humanRow(label, list))
    if (kinds.length > 1) out.push(humanRow('**Total**', kinds.flatMap(([, l]) => l)))
    out.push('')
  }

  out.push('### Audits par campagne', '')
  out.push(`| Campagne | Jours | Sessions | Requêtes (dont sous-agents) | Temps actif | Constats relevés (à valider) | Issues ouvertes | Traitées | Encore ouvertes | ${TOK_HEAD} |`)
  out.push('|---|---|---|---|---|---|---|---|---|---|---|---|')
  for (const c of campaigns) {
    const list = byCampaign.get(c)
    if (!list) {
      out.push(`| \`${c}\` | non mesurée | | | | ${countFindings(c)} | ${issueCols(issuesBy.get(c))} | | | |`)
      continue
    }
    const t = sumOf(list.map((s) => s.mythos))
    out.push(`| \`${c}\` | ${days(t)} | ${t.sessions} | ${fmtInt(t.requests)} (${fmtInt(t.subagentRequests)}) | ${fmtHours(t.activeMs)} | ${countFindings(c)} | ${issueCols(issuesBy.get(c))} | ${tokCols(t)} |`)
  }
  if (auditT) out.push(`| **Total** | | ${auditT.sessions} | ${fmtInt(auditT.requests)} (${fmtInt(auditT.subagentRequests)}) | ${fmtHours(auditT.activeMs)} | | ${issueCols(campaignIssues)} | ${tokCols(auditT)} |`)

  if (campaignIssues.length) {
    out.push('', '### Issues par campagne et gravité', '', 'Une issue relevée par plusieurs campagnes compte dans la première. Entre parenthèses : encore ouvertes.', '')
    out.push(`| Campagne | ${SEVERITIES.join(' | ')} | sans gravité | Total |`)
    out.push(`|---|${SEVERITIES.map(() => '---').join('|')}|---|---|`)
    for (const c of campaigns) {
      const list = issuesBy.get(c) ?? []
      out.push(`| \`${c}\` | ${SEVERITIES.map((s) => countIssues(list.filter((i) => i.severity === s))).join(' | ')} | ${countIssues(list.filter((i) => !i.severity))} | ${countIssues(list)} |`)
    }
  }

  if (fixes.length) {
    out.push('', '### Corrections (Opus)', '', 'Sessions dont la tâche Sève a intégré un commit qui traite une issue de sécurité.', '')
    out.push(`| Session | Début | Commit | Issues | Temps actif | Requêtes | ${TOK_HEAD} |`)
    out.push('|---|---|---|---|---|---|---|---|---|')
    for (const s of fixes) {
      const subject = s.subject.replace(/\|/g, '\\|').replace(/\s*\([^()]*#\d+[^()]*\)\s*$/, '')
      out.push(`| \`${s.id}\` | ${fmtTime(s.start)} | ${subject} | ${s.fixes.map((n) => `#${n}`).join(', ')} | ${fmtHours(s.other.activeMs)} | ${fmtInt(s.other.requests)} | ${tokCols(s.other)} |`)
    }
  }

  out.push('', '### Détail des sessions d\'audit', '')
  out.push(`| Session | Campagne | Début | Durée écoulée | Temps actif | Requêtes (dont sous-agents) | ${TOK_HEAD} |`)
  out.push('|---|---|---|---|---|---|---|---|---|')
  for (const s of audits) {
    const m = s.mythos
    out.push(`| \`${s.id}\` | \`${s.campaign}\` | ${fmtTime(m.start)} | ${fmtHours(m.end - m.start)} | ${fmtHours(m.activeMs)} | ${fmtInt(m.requests)} (${fmtInt(m.subagentRequests)}) | ${tokCols(m)} |`)
  }
  if (pilots.length) {
    out.push('', `Pilotage : ${pilots.map((s) => `\`${s.id}\``).join(', ')}.`)
  }
  return out.join('\n')
}

export function replaceBlock(doc, block) {
  const a = doc.indexOf(BEGIN)
  const b = doc.indexOf(END)
  if (a < 0 || b < a) throw new Error(`marqueurs absents de ${DOC}`)
  return `${doc.slice(0, a + BEGIN.length)}\n\n${block}\n\n${doc.slice(b)}`
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const args = process.argv.slice(2)
  const dirArg = args.indexOf('--dir')
  const root = dirArg >= 0 ? args[dirArg + 1] : join(homedir(), '.claude', 'projects')
  if (!root || !existsSync(root)) {
    console.error(`Dossier d'historiques introuvable : ${root}`)
    process.exit(1)
  }
  const raw = JSON.parse(execFileSync('gh', ['issue', 'list', '--state', 'all', '--limit', '2000', '--json', 'number,state,stateReason,labels,title'], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }))
  const issues = securityIssues(raw)
  const log = execFileSync('git', ['log', 'HEAD', '--format=%x1e%s%x1f%b'], { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
  const fixing = tasksFixingIssues(log, new Set(issues.map((i) => i.number)))
  const sessions = collect(root, knownCampaigns(readFileSync(REGISTRY, 'utf8')), fixing)
  const reportsArg = args.indexOf('--rapports')
  const reports = reportsArg >= 0 ? args[reportsArg + 1] : join(homedir(), 'audits-securite', 'projet-rmm')
  const block = render(sessions, issues, new Date(), readFindings(reports))
  if (args.includes('--write')) {
    writeFileSync(DOC, replaceBlock(readFileSync(DOC, 'utf8'), block))
    console.log(`Mesures réécrites dans ${DOC}`)
  } else {
    console.log(block)
  }
}
