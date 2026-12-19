#!/usr/bin/env node
// Page « Code ouvert » de la landing : liens vers le commit DÉPLOYÉ et non vers `main` (issue #257, AGPL §6(d)).
//
//   node figer-source.mjs <dépôt des pages> <dépôt effectif | ''> <commit | unknown> <fichier.html>...
//
// Les pages sont engagées avec des liens `<dépôt>/(blob|tree)/main/…` (dépôt de Cargo.toml, `LIENS.code` du site).
// À la construction de l'image, ce script les réécrit vers le commit construit du dépôt effectif et ajoute une
// mention visible de la version déployée. Repli EXPLICITE quand le commit ou le dépôt n'est pas connu : les liens
// restent sur la branche `main` et la page le dit (jamais un faux lien « exact »). Retourne le texte réécrit
// (exporté pour les tests) ; écrit les fichiers donnés sur place.
import { readFileSync, writeFileSync } from 'node:fs'

const SHA = /^[0-9a-f]{40}$/
const HTTPS = /^https:\/\/[A-Za-z0-9._~/%:@-]+$/

const MENTIONS = {
  fr: {
    exact: (lien, sha) => `<p class="source-deploye" data-etat="commit">Version déployée de ce site : commit <a href="${lien}"><code>${sha}</code></a>. Les liens de cette page pointent vers ce commit.</p>`,
    repli: '<p class="source-deploye" data-etat="non-identifie">Le commit déployé de ce site n’est pas identifié par cette construction : les liens de cette page pointent vers la branche <code>main</code> du dépôt, qui peut différer de la version affichée.</p>'
  },
  en: {
    exact: (lien, sha) => `<p class="source-deploye" data-etat="commit">Deployed version of this site: commit <a href="${lien}"><code>${sha}</code></a>. Links on this page point to that commit.</p>`,
    repli: '<p class="source-deploye" data-etat="non-identifie">This build does not identify the deployed commit of this site: links on this page point to the <code>main</code> branch of the repository, which may differ from the version shown.</p>'
  }
}

export function figer (html, { base, depot, commit, langue }) {
  const echapper = (texte) => texte.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const connu = SHA.test(commit) && HTTPS.test(depot ?? '')
  let sortie = html
  let mention = MENTIONS[langue].repli
  if (connu) {
    const racine = depot.replace(/\/+$/, '')
    sortie = sortie
      .replace(new RegExp(`${echapper(base)}/(blob|tree)/main\\b`, 'g'), `${racine}/$1/${commit}`)
      .replace(new RegExp(`href="${echapper(base)}"`, 'g'), `href="${racine}/tree/${commit}"`)
    mention = MENTIONS[langue].exact(`${racine}/tree/${commit}`, commit)
  }
  if (!sortie.includes('</main>')) throw new Error('page sans </main> : mention de version impossible')
  return sortie.replace('</main>', `${mention}\n</main>`)
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const [base, depot, commit, ...fichiers] = process.argv.slice(2)
  if (!base || fichiers.length === 0) {
    console.error('usage : figer-source.mjs <dépôt des pages> <dépôt effectif|""> <commit|unknown> <fichier.html>...')
    process.exit(2)
  }
  for (const fichier of fichiers) {
    const langue = /\/en\//.test(fichier) ? 'en' : 'fr'
    writeFileSync(fichier, figer(readFileSync(fichier, 'utf8'), { base: base.replace(/\/+$/, ''), depot, commit, langue }))
    console.error(`${fichier} : ${SHA.test(commit) && HTTPS.test(depot ?? '') ? `figé sur ${commit}` : 'repli explicite (commit ou dépôt inconnu)'}`)
  }
}
