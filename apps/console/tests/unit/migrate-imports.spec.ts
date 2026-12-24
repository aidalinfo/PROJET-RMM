// `db:migrate` prépare la base de chaque job de la CI (`migrate` de .seve/config.yml). Sève compte les
// fichiers qu'il lit dans l'empreinte de TOUTES les étapes : s'il charge les traductions, un libellé modifié
// rejoue tous les contrôles, Rust compris (issue #358). Les courriels se chargent donc au moment de l'envoi.
//
// Le test suit les imports STATIQUES depuis le script, comme le fait Node au chargement ; un `import()`
// différé n'est pas suivi, et les imports de types non plus.
import { existsSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const root = fileURLToPath(new URL('../..', import.meta.url))

/** `import … from 'x'`, `export … from 'x'` et `import 'x'`, hors `import type` et `export type`. */
const STATIC_IMPORT = /^(?:import|export)\s+(?!type\b)(?:[^'"=(;]*?\sfrom\s+)?['"]([^'"]+)['"]/gm
const COMMENTS = /\/\*[\s\S]*?\*\/|(?<=^|\s)\/\/.*$/gm

/** Fichier du dépôt désigné par un import ; `null` pour un paquet npm ou un module de Node. */
function target(from: string, specifier: string): string | null {
  let base: string
  if (specifier.startsWith('.')) base = resolve(dirname(from), specifier)
  else if (specifier.startsWith('~/')) base = join(root, 'app', specifier.slice(2))
  else if (specifier.startsWith('#shared/')) base = join(root, 'shared', specifier.slice('#shared/'.length))
  else return null
  const found = [base, `${base}.ts`, join(base, 'index.ts')].find((file) => existsSync(file) && statSync(file).isFile())
  // Jamais de saut silencieux : un import non suivi rendrait ce test aveugle.
  if (!found) throw new Error(`import non résolu : ${specifier} (${relative(root, from)})`)
  return found
}

/** Chaque fichier chargé avec `entry`, et le fichier qui l'a importé en premier. */
function loadedWith(entry: string): Map<string, string> {
  const start = join(root, entry)
  const seen = new Map<string, string>([[entry, '']])
  const queue = [start]
  for (let file = queue.pop(); file; file = queue.pop()) {
    if (!file.endsWith('.ts')) continue
    for (const match of readFileSync(file, 'utf8').replace(COMMENTS, '').matchAll(STATIC_IMPORT)) {
      const next = target(file, match[1]!)
      if (!next || seen.has(relative(root, next))) continue
      seen.set(relative(root, next), relative(root, file))
      queue.push(next)
    }
  }
  return seen
}

/** Traductions, gabarits de courriel compilés et module qui les assemble. */
const MAIL_CONTENT = /^(?:i18n\/locales\/|server\/lib\/email\/(?:compiled\.generated|templates)\.ts$|server\/lib\/mail-templates\.ts$)/

/** « a.ts <- b.ts <- … » : par où un fichier est arrivé. */
function chain(seen: Map<string, string>, file: string): string {
  const importer = seen.get(file)
  return importer ? `${file} <- ${chain(seen, importer)}` : file
}

describe('ce que charge db:migrate (#358)', () => {
  it('suit bien les imports : les courriels chargent les traductions et les gabarits', () => {
    const files = [...loadedWith('server/lib/mail-templates.ts').keys()]
    expect(files).toContain('i18n/locales/fr.json')
    expect(files).toContain('i18n/locales/en.json')
    expect(files).toContain('server/lib/email/compiled.generated.ts')
  })

  it('ne charge ni les traductions ni les gabarits de courriel', () => {
    const seen = loadedWith('server/scripts/migrate.ts')
    expect([...seen.keys()]).toContain('server/lib/auth.ts')
    expect([...seen.keys()].filter((file) => MAIL_CONTENT.test(file)).map((file) => chain(seen, file))).toEqual([])
  })
})
