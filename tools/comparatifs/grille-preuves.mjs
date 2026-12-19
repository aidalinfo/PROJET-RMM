// Écrit la section « Grille de fonctionnalités » de PREUVES-LIGNE-A-LIGNE.md (issue #267) depuis
// apps/landing/site/vs-grille.json : une ligne de preuve par case de la grille (sauf « non vérifié »), en
// français et en anglais, au format des autres lignes (lu par revue-humaine.mjs). La section est délimitée par
// des balises ; le reste du fichier n'est pas touché. tests/comparatifs.test.mjs refuse un fichier de preuves
// qui ne correspond plus aux données (relancer ce script, puis revue-humaine.mjs).
//
//   node tools/comparatifs/grille-preuves.mjs [dossier-des-preuves]   (défaut : celui du 2026-12-18)
//
// URL, date de capture et offre de chaque fichier source sont reprises des lignes déjà relues du même fichier
// de preuves (aucune adresse écrite ici) ; un fichier jamais cité arrête le script.
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const RACINE = fileURLToPath(new URL('../..', import.meta.url))
const DOSSIER = process.argv[2] ?? join(RACINE, 'docs/preuves/comparatifs/2026-12-18')

const { sectionPreuves } = await import(join(RACINE, 'apps/landing/site/vs-grille-preuves.mjs'))

const FICHIER = join(DOSSIER, 'PREUVES-LIGNE-A-LIGNE.md')
const md = readFileSync(FICHIER, 'utf8')
writeFileSync(FICHIER, sectionPreuves(md))
console.error('section « Grille de fonctionnalités » écrite dans PREUVES-LIGNE-A-LIGNE.md')
