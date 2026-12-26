// Preuves des comparatifs (#396) : les dossiers `concurrents/` ne gardent que des extraits courts, jamais la
// copie complète d'une page ou d'un document (règle : docs/preuves/comparatifs/README.md).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const PREUVES = fileURLToPath(new URL('../../../docs/preuves/comparatifs', import.meta.url))
const MAX_OCTETS = 8 * 1024
const ENTETE = /^Source : https:\/\/\S+\nRelevé : .+\nSHA-256 de l'original : [0-9a-f]{64}\nPassages cités \(original complet conservé hors du dépôt\) :\n\n\S/

const fichiers = readdirSync(PREUVES, { recursive: true, withFileTypes: true })
  .filter((d) => !d.isDirectory())
  .map((d) => relative(PREUVES, join(d.parentPath, d.name)))
  .filter((f) => f.split(sep).includes('concurrents'))

test('preuves : un fichier concurrents/ est un extrait texte court, avec adresse, date et empreinte', () => {
  assert.ok(fichiers.length > 0, 'aucun fichier concurrents/ trouvé')
  for (const f of fichiers) {
    assert.ok(f.endsWith('.txt'), `${f} : seuls des extraits .txt (ni PDF ni capture)`)
    const contenu = readFileSync(join(PREUVES, f))
    assert.ok(contenu.length <= MAX_OCTETS, `${f} : ${contenu.length} octets, ${MAX_OCTETS} au plus`)
    assert.match(contenu.toString('utf8'), ENTETE, `${f} : en-tête attendu (Source, Relevé, SHA-256, passages)`)
  }
})
