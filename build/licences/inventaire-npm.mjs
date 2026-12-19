// Inventaire des composants tiers npm embarqués dans l'image de la console (issue #257).
//
//   pnpm --filter @rmm/console list --prod --depth Infinity --json > pnpm-list.json
//   node build/licences/liste-npm.mjs pnpm-list.json licences.json
//   node build/licences/inventaire-npm.mjs licences.json notices.txt <étiquette>
//
// Lit le JSON au format de `pnpm licenses list --json` (produit par liste-npm.mjs) (licence -> paquets, avec leurs dossiers), écrit pour chaque
// paquet tiers sa version, sa licence, son dépôt et le texte de ses fichiers LICENSE / NOTICE. Les paquets du
// workspace (@rmm/*, code du produit) sont exclus. STRICT (avis de relecture juridique) : échoue, avec la LISTE de
// tous les paquets en cause, si un paquet n'a pas son fichier de licence ou si une licence à avis (MIT, BSD, ISC…)
// est publiée sans aucune mention de copyright ; l'inventaire n'est jamais déclaré exhaustif. Seuls les textes
// LONGS identiques (Apache-2.0…) sont renvoyés vers le premier ; les textes courts gardent leur copyright.
// Ne lance rien : s'exécute dans l'image de construction, après l'installation des dépendances.
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const COMPOSANTS = join(dirname(fileURLToPath(import.meta.url)), 'composants', 'npm')

const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense|copyright)/i

/** Fichiers de licence d'un dossier de paquet (racine seulement), triés. */
export function licenseFiles (dir) {
  if (!existsSync(dir)) return []
  return readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
    .map((entry) => join(dir, entry.name))
    .sort()
}

/**
 * Texte de licence fourni À LA MAIN pour un paquet qui n'en publie pas (build/licences/composants/npm/<nom>@<version>/ :
 * LICENSE et ORIGINE.txt, qui dit où et quand le texte a été relevé). Lié à la version : une montée de version
 * oblige à revérifier. Retourne { files, origin } ou null.
 */
export function manualLicense (name, version, root = COMPOSANTS) {
  const dir = join(root, `${name.replace('/', '__')}@${version}`)
  const files = licenseFiles(dir).filter((f) => !f.endsWith('ORIGINE.txt'))
  const originFile = join(dir, 'ORIGINE.txt')
  if (files.length === 0 || !existsSync(originFile)) return null
  return { files, origin: readFileSync(originFile, 'utf8').trim() }
}

/** Texte des notices à partir de la sortie JSON de pnpm. */
export function buildNotices (byLicense, label) {
  const packages = []
  for (const [license, list] of Object.entries(byLicense)) {
    for (const entry of list) {
      if (entry.name.startsWith('@rmm/')) continue
      entry.versions.forEach((version, index) => {
        packages.push({
          name: entry.name,
          version,
          license: entry.license ?? license,
          homepage: entry.homepage ?? '',
          dir: entry.paths?.[index] ?? entry.paths?.[0] ?? ''
        })
      })
    }
  }
  packages.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))
  if (packages.length === 0) throw new Error('aucun composant tiers : sortie pnpm vide ?')

  const lines = [
    `NOTICES-TIERCES (composants npm) : ${label}`,
    `Composants tiers recensés : ${packages.length}`,
    'Liste produite automatiquement par build/licences/inventaire-npm.mjs d\'après node_modules (dépendances de',
    'production) ; texte des licences et avis de copyright tels que publiés par chaque paquet. Elle n\'est PAS',
    'déclarée exhaustive. Le code du produit lui-même est sous AGPL-3.0-only (fichier LICENSE).',
    '',
    '== Attributions particulières =='
  ]
  const particular = packages.filter((p) => /BSD|MPL|OFL|Unicode|CC-BY|LGPL|GPL|ISC|Apache|0BSD|BlueOak|Python/i.test(p.license))
  for (const p of particular) lines.push(`  - ${p.name} ${p.version} : ${p.license}`)
  lines.push('')

  const NEEDS_COPYRIGHT = /MIT|BSD|ISC|Zlib|X11|Unicode|0BSD/i
  const problems = []
  const seen = new Map()
  for (const p of packages) {
    let files = licenseFiles(p.dir)
    let origin = ''
    if (files.length === 0) {
      const manual = manualLicense(p.name, p.version)
      if (manual) {
        files = manual.files
        origin = manual.origin
      }
    }
    if (files.length === 0) {
      problems.push(`${p.name} ${p.version} : aucun fichier de licence dans le paquet publié (licence déclarée : ${p.license || 'aucune'})`)
      continue
    }
    const texts = files.map((file) => ({ file, text: readFileSync(file, 'utf8').replace(/\r\n/g, '\n') }))
    if (NEEDS_COPYRIGHT.test(p.license) && !texts.some(({ text }) => /copyright|\(c\)|©/i.test(text))) {
      problems.push(`${p.name} ${p.version} : licence ${p.license} publiée sans aucune mention de copyright`)
      continue
    }
    lines.push('------------------------------------------------------------------------------')
    lines.push(`${p.name} ${p.version}`)
    lines.push(`Licence : ${p.license || 'non déclarée (voir les fichiers ci-dessous)'}`)
    if (p.homepage) lines.push(`Page : ${p.homepage}`)
    // Jeu d'icônes Iconify : licence et auteur déclarés par le jeu lui-même (info.json).
    const infoPath = join(p.dir, 'info.json')
    if (p.name.startsWith('@iconify-json/') && existsSync(infoPath)) {
      const info = JSON.parse(readFileSync(infoPath, 'utf8'))
      const parts = [info.name && `jeu « ${info.name} »`, info.author?.name && `auteur : ${info.author.name}${info.author.url ? ` (${info.author.url})` : ''}`,
        info.license?.title && `licence : ${info.license.title}${info.license.spdx ? ` [${info.license.spdx}]` : ''}${info.license.url ? ` (${info.license.url})` : ''}`].filter(Boolean)
      if (parts.length) lines.push(`Jeu d'icônes (info.json) : ${parts.join(' ; ')}`)
    }
    if (origin) {
      lines.push('Le paquet publié ne contient pas de fichier de licence : texte relevé à la main auprès du dépôt amont ;')
      for (const line of origin.split('\n')) lines.push(`  ${line}`)
    }
    for (const { file, text } of texts) {
      const hash = createHash('sha256').update(text).digest('hex')
      const base = file.slice(file.lastIndexOf('/') + 1)
      if (seen.has(hash) && text.length > 4000) {
        lines.push(`Texte (${base}) : identique à celui du composant « ${seen.get(hash)} »`)
      } else {
        if (!seen.has(hash)) seen.set(hash, `${p.name} ${p.version}`)
        lines.push(`Texte (${base}) :`)
        for (const line of text.split('\n')) lines.push(`    ${line}`)
      }
    }
  }
  if (problems.length > 0) {
    throw new Error(`inventaire npm REFUSÉ pour ${label} : ${problems.length} composant(s) sans texte de licence exploitable (issue #257) :\n${problems.map((x) => `  - ${x}`).join('\n')}`)
  }
  return `${lines.join('\n')}\n`
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const [input, output, label] = process.argv.slice(2)
  if (!input || !output || !label) {
    console.error('usage : inventaire-npm.mjs <licences.json> <sortie> <étiquette>')
    process.exit(2)
  }
  try {
    writeFileSync(output, buildNotices(JSON.parse(readFileSync(input, 'utf8')), label))
  } catch (error) {
    console.error(error.message)
    process.exit(1)
  }
  console.error(`inventaire npm -> ${output}`)
}
