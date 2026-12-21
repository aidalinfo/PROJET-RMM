#!/usr/bin/env node
// Coût des campagnes d'audit de sécurité menées avec Mythos : durée et tokens, par campagne et par session.
//
//   node tools/securite/cout-audits.mjs            # affiche le tableau Markdown
//   node tools/securite/cout-audits.mjs --write    # le réécrit dans docs/securite/audits-mythos.md
//   node tools/securite/cout-audits.mjs --dir <dossier>   # autre dossier d'historiques (défaut ~/.claude/projects)
//
// SOURCE : les historiques de session de Claude Code (`~/.claude/projects/<projet>/<session>.jsonl`, et
// `<session>/subagents/*.jsonl` pour les sous-agents). Chaque réponse du modèle y porte `message.model`,
// `message.usage` et un horodatage. Seules les réponses d'un modèle Mythos sont comptées ; les sessions qui
// orchestrent les audits sur un autre modèle (pilote, Opus) ne le sont pas. Une même réponse peut figurer
// sur plusieurs lignes (blocs successifs) : elle est comptée une fois, par `message.id`.
//
// Ces historiques n'existent que sur le poste qui a lancé les sessions : le script se lance à la main sur ce
// poste, à la fin d'une campagne, puis le fichier réécrit s'engage comme une documentation.
//
// Rattachement à une campagne (label `JJMMAA`) : le label que la consigne de la session donne comme sa
// propre campagne (« campagne `081226` : », « Campagne d'audit de sécurité `111226` de PROJET-RMM »).
// À défaut, si la consigne parle d'audit et que la date de début de la session est le label d'une campagne
// du registre de couverture (docs/securite/registre-couverture.md), cette campagne. Sinon la session est
// « hors campagne » (pilote, CI, autre sujet) et n'entre pas dans les totaux.
import { readFileSync, writeFileSync, readdirSync, existsSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { homedir } from 'node:os'
import { fileURLToPath } from 'node:url'

// Écart au-delà duquel deux réponses successives ne comptent pas dans le temps actif (attente humaine,
// session laissée ouverte).
export const IDLE_GAP_MS = 10 * 60 * 1000

const DOC = fileURLToPath(new URL('../../docs/securite/audits-mythos.md', import.meta.url))
const REGISTRY = fileURLToPath(new URL('../../docs/securite/registre-couverture.md', import.meta.url))
const BEGIN = '<!-- debut:mesures (généré par tools/securite/cout-audits.mjs, ne pas éditer à la main) -->'
const END = '<!-- fin:mesures -->'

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

// Agrège les réponses Mythos d'une session (fichier principal et sous-agents).
export function measureSession(files) {
  const seen = new Set()
  const s = { requests: 0, subagentRequests: 0, input: 0, cacheWrite: 0, cacheRead: 0, output: 0, times: [] }
  for (const { file, subagent } of files) {
    for (const e of entries(file)) {
      const m = e.message
      if (!m || typeof m !== 'object' || !String(m.model ?? '').includes('mythos')) continue
      const key = m.id ?? `${file}:${e.uuid}`
      if (seen.has(key)) continue
      seen.add(key)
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
  s.times.sort((a, b) => a - b)
  s.start = s.times[0]
  s.end = s.times.at(-1)
  s.activeMs = activeMs(s.times)
  return s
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

export function collect(root, campaigns) {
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
      if (m.requests === 0) continue
      const prompt = firstPrompt(main)
      const own = campaignFromPrompt(prompt)
      const byDate = labelFromDate(new Date(m.start))
      const campaign = own ?? (/audit/i.test(prompt) && campaigns.has(byDate) ? byDate : null)
      sessions.push({ id: id.slice(0, 8), campaign, prompt, ...m })
    }
  }
  return sessions.sort((a, b) => a.start - b.start)
}

const fmtInt = (n) => n.toLocaleString('fr-FR').replace(/\u202f|\u00a0/g, ' ')
const fmtMtok = (n) => `${(n / 1e6).toLocaleString('fr-FR', { minimumFractionDigits: 2, maximumFractionDigits: 2 })} M`
const fmtHours = (ms) => {
  const min = Math.round(ms / 60000)
  return `${Math.floor(min / 60)} h ${String(min % 60).padStart(2, '0')}`
}
const fmtDay = (t) => new Date(t).toISOString().slice(0, 10)
// « Sur le compte » : ce qui n'est pas une lecture de cache (entrées neuves, écritures de cache, sorties).
const fresh = (s) => s.input + s.cacheWrite + s.output

function sumOf(list) {
  const t = { sessions: list.length, requests: 0, subagentRequests: 0, input: 0, cacheWrite: 0, cacheRead: 0, output: 0, activeMs: 0 }
  for (const s of list) {
    for (const k of ['requests', 'subagentRequests', 'input', 'cacheWrite', 'cacheRead', 'output', 'activeMs']) t[k] += s[k]
  }
  t.start = Math.min(...list.map((s) => s.start))
  t.end = Math.max(...list.map((s) => s.end))
  return t
}

// Tableau Markdown : par campagne, puis le détail par session. `now` date la mesure.
export function render(sessions, now = new Date()) {
  const audits = sessions.filter((s) => s.campaign)
  const others = sessions.filter((s) => !s.campaign)
  const byCampaign = new Map()
  for (const s of audits) byCampaign.set(s.campaign, [...(byCampaign.get(s.campaign) ?? []), s])
  const order = [...byCampaign.keys()].sort((a, b) => byCampaign.get(a)[0].start - byCampaign.get(b)[0].start)

  const out = []
  out.push(`Mesuré le ${fmtDay(now)} sur les historiques de session Claude Code du poste de pilotage.`, '')
  out.push('| Campagne | Jours | Sessions | Requêtes (dont sous-agents) | Temps actif | Sorties | Entrées neuves et cache écrit | Cache lu |')
  out.push('|---|---|---|---|---|---|---|---|')
  for (const c of order) {
    const t = sumOf(byCampaign.get(c))
    const days = fmtDay(t.start) === fmtDay(t.end) ? fmtDay(t.start) : `${fmtDay(t.start)} → ${fmtDay(t.end)}`
    out.push(`| \`${c}\` | ${days} | ${t.sessions} | ${fmtInt(t.requests)} (${fmtInt(t.subagentRequests)}) | ${fmtHours(t.activeMs)} | ${fmtMtok(t.output)} | ${fmtMtok(t.input + t.cacheWrite)} | ${fmtMtok(t.cacheRead)} |`)
  }
  if (audits.length) {
    const t = sumOf(audits)
    out.push(`| **Total** | | ${t.sessions} | ${fmtInt(t.requests)} (${fmtInt(t.subagentRequests)}) | ${fmtHours(t.activeMs)} | ${fmtMtok(t.output)} | ${fmtMtok(t.input + t.cacheWrite)} | ${fmtMtok(t.cacheRead)} |`)
    out.push('', `Hors cache lu, les audits ont consommé **${fmtMtok(fresh(t))} de tokens** ; avec le cache lu, ${fmtMtok(fresh(t) + t.cacheRead)}.`)
  }
  out.push('', '### Détail par session', '')
  out.push('| Session | Campagne | Début | Durée écoulée | Temps actif | Requêtes (dont sous-agents) | Sorties | Entrées neuves et cache écrit | Cache lu |')
  out.push('|---|---|---|---|---|---|---|---|---|')
  for (const s of audits) {
    out.push(`| \`${s.id}\` | \`${s.campaign}\` | ${new Date(s.start).toISOString().slice(0, 16).replace('T', ' ')} | ${fmtHours(s.end - s.start)} | ${fmtHours(s.activeMs)} | ${fmtInt(s.requests)} (${fmtInt(s.subagentRequests)}) | ${fmtMtok(s.output)} | ${fmtMtok(s.input + s.cacheWrite)} | ${fmtMtok(s.cacheRead)} |`)
  }
  if (others.length) {
    const t = sumOf(others)
    out.push('', `Hors campagne (pilote, CI, autres sujets passés sur Mythos), non comptées ci-dessus : ${t.sessions} sessions, ${fmtInt(t.requests)} requêtes, ${fmtMtok(fresh(t))} hors cache lu.`)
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
  const block = render(collect(root, knownCampaigns(readFileSync(REGISTRY, 'utf8'))))
  if (args.includes('--write')) {
    writeFileSync(DOC, replaceBlock(readFileSync(DOC, 'utf8'), block))
    console.log(`Mesures réécrites dans ${DOC}`)
  } else {
    console.log(block)
  }
}
