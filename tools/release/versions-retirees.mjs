// Registre des versions retirées du produit (tools/release/versions-retirees.json, issue #75), lu par
// publish-agents.mjs et paquet-livraison.mjs. Il empêche ces outils de remettre en circulation une version
// retirée ; il ne la retire PAS des instances, du registre d'images ni des releases Sève : ces gestes sont
// décrits dans docs/exploitation/release.md, « Retirer une version ».
import { readFileSync } from 'node:fs'

import { PublishError } from './errors.mjs'

export const RETIRED_FILE = new URL('./versions-retirees.json', import.meta.url)

/** Version du produit, sans « v ». */
export const VERSION = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/

/** Lit et valide le registre. Absent ou mal formé : erreur, jamais « rien de retiré ». */
export function loadRetired (file = RETIRED_FILE) {
  const name = file instanceof URL ? file.pathname : file
  const fail = (message) => { throw new PublishError(`registre des versions retirées (${name}) : ${message}`) }
  let registry
  try {
    registry = JSON.parse(readFileSync(file, 'utf8'))
  } catch (error) {
    fail(error.message)
  }
  if (!Array.isArray(registry.versions)) fail('champ « versions » absent')
  const seen = new Set()
  for (const r of registry.versions) {
    if (!VERSION.test(r.version ?? '')) fail(`version invalide (${r.version}), sans « v »`)
    if (seen.has(r.version)) fail(`${r.version} listée deux fois`)
    seen.add(r.version)
    if (!/^\d{4}-\d{2}-\d{2}$/.test(r.date ?? '')) fail(`${r.version} : date AAAA-MM-JJ attendue`)
    if (typeof r.motif !== 'string' || !r.motif.trim()) fail(`${r.version} : motif attendu`)
    if (r.remplacee_par !== null && !VERSION.test(r.remplacee_par ?? '')) fail(`${r.version} : remplacee_par attendu (version, ou null)`)
  }
  for (const r of registry.versions) {
    if (seen.has(r.remplacee_par)) fail(`${r.version} : remplacée par ${r.remplacee_par}, elle-même retirée`)
  }
  return registry.versions
}

/** Refuse une version retirée (`1.2.3` ou `v1.2.3`). */
export function assertNotRetired (version, retired) {
  const found = retired.find((r) => r.version === String(version).replace(/^v/, ''))
  if (!found) return
  const next = found.remplacee_par ? `prendre la version ${found.remplacee_par}` : 'aucune version de remplacement'
  throw new PublishError(`version ${found.version} retirée le ${found.date} : ${found.motif} (${next})`)
}
