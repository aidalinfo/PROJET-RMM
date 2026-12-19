// Licence AGPL-3.0, notices et accès au source dans chaque artefact distribué (issue #257) : job `licences` de
// .seve/workflows/checks.yml. Contrôle STATIQUE du câblage de chaque chaîne de construction (Dockerfile, nfpm,
// finalize.sh, smoke.mjs…), plus l'exécution réelle des scripts d'assemblage sur des fichiers témoins (cargo et
// le cache de crates simulés). La preuve d'un artefact CONSTRUIT est faite par la construction elle-même : chaque
// chaîne refuse de produire l'artefact sans licence (image : étape check-licences / smoke ; .deb : dpkg-deb -c ;
// .rpm : test-install.sh ; archive macOS : listing de finalize.sh ; .exe : check-dist.sh ; APK : package.sh).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { buildNotices, manualLicense } from '../../build/licences/inventaire-npm.mjs'
import { figer } from '../../build/licences/figer-source.mjs'

const read = (path) => readFileSync(path, 'utf8')
const FILES = ['LICENSE', 'NOTICE', 'COPYRIGHT.txt', 'SOURCE.txt', 'THIRD-PARTY-NOTICES.txt']
const cargo = read('Cargo.toml')
const VERSION = /^\[workspace.package\][\s\S]*?^version = "([^"]+)"/m.exec(cargo)[1]
const REPOSITORY = /^\[workspace.package\][\s\S]*?^repository = "([^"]+)"/m.exec(cargo)[1]

function temporaire () {
  const dir = mkdtempSync(join(tmpdir(), 'licences-'))
  return { dir, nettoyer: () => rmSync(dir, { recursive: true, force: true }) }
}

function sh (args, options = {}) {
  const result = spawnSync('sh', args, { encoding: 'utf8', ...options })
  assert.equal(result.status, 0, `sh ${args.join(' ')} : ${result.stderr}`)
  return result
}

const SHA = '0123456789abcdef0123456789abcdef01234567'

/** Lance assembler.sh avec un environnement donné ; retourne { result, source, dir }. */
function assembler (env, { verifier = true } = {}) {
  const { dir, nettoyer } = temporaire()
  writeFileSync(join(dir, 'fragment.txt'), 'composant témoin MIT\n')
  const environment = { ...process.env, GIT_COMMIT: '', SOURCE_REF: '', SOURCE_REPOSITORY: '', ...env }
  const result = spawnSync('sh', ['build/licences/assembler.sh', join(dir, 'out'), 'temoin', 'build/temoin/Dockerfile', join(dir, 'fragment.txt')],
    { encoding: 'utf8', env: environment })
  const source = existsSync(join(dir, 'out', 'SOURCE.txt')) ? read(join(dir, 'out', 'SOURCE.txt')) : ''
  return { result, source, dir, nettoyer, verifier }
}

test('assembler.sh : release valide, cinq fichiers, LICENSE inchangée, source = tag + commit exacts', () => {
  const { result, source, dir, nettoyer } = assembler({ GIT_COMMIT: SHA, SOURCE_REF: `refs/tags/v${VERSION}` })
  try {
    assert.equal(result.status, 0, result.stderr)
    for (const file of FILES) assert.ok(read(join(dir, 'out', file)).length > 0, `${file} vide`)
    assert.equal(read(join(dir, 'out', 'LICENSE')), read('LICENSE'), 'LICENSE doit être identique, octet pour octet')
    assert.equal(read(join(dir, 'out', 'NOTICE')), read('NOTICE'))
    assert.ok(source.includes(`${REPOSITORY}/tree/v${VERSION}`), 'lien vers le tag de la version')
    assert.ok(source.includes(`${REPOSITORY}/archive/refs/tags/v${VERSION}.tar.gz`), 'archive du tag')
    assert.ok(source.includes('build/temoin/Dockerfile'), 'instructions de construction')
    assert.ok(source.includes(SHA), 'commit construit (SHA complet)')
    assert.ok(!source.includes('<version>'), 'jamais de version littérale')
    assert.match(read(join(dir, 'out', 'COPYRIGHT.txt')), /SANS AUCUNE GARANTIE/)
    assert.match(read(join(dir, 'out', 'COPYRIGHT.txt')), /WITHOUT ANY WARRANTY/)
    assert.match(read(join(dir, 'out', 'THIRD-PARTY-NOTICES.txt')), /composant témoin MIT/)
    assert.ok(!/exhaustif|complet/i.test(read(join(dir, 'out', 'THIRD-PARTY-NOTICES.txt')).split('\n')[0]), 'jamais déclaré complet')
  } finally {
    nettoyer()
  }
})

test('assembler.sh : release dont le tag ne correspond pas à la version de Cargo.toml : échec', () => {
  const { result, nettoyer } = assembler({ GIT_COMMIT: SHA, SOURCE_REF: 'refs/tags/v99.99.99' })
  try {
    assert.notEqual(result.status, 0)
    assert.match(result.stderr, /ne correspond pas à la version/)
  } finally {
    nettoyer()
  }
})

test('assembler.sh : release sans SHA complet (absent, court, majuscules) : échec', () => {
  for (const commit of ['', 'abc123', SHA.toUpperCase(), 'unknown']) {
    const { result, nettoyer } = assembler({ GIT_COMMIT: commit, SOURCE_REF: `refs/tags/v${VERSION}` })
    try {
      assert.notEqual(result.status, 0, `GIT_COMMIT='${commit}' doit échouer en release`)
      assert.match(result.stderr, /SHA de 40 caractères/)
    } finally {
      nettoyer()
    }
  }
})

test('assembler.sh : hors release avec dépôt effectif : commit exact de CE dépôt, aucun tag, aucun lien amont', () => {
  const fork = 'https://git.example.test/acme/palmi-fork'
  const { result, source, nettoyer } = assembler({ GIT_COMMIT: SHA, SOURCE_REF: 'refs/heads/main', SOURCE_REPOSITORY: fork })
  try {
    assert.equal(result.status, 0, result.stderr)
    assert.ok(source.includes(`${fork}/tree/${SHA}`))
    assert.ok(source.includes(`${fork}/archive/${SHA}.tar.gz`))
    assert.ok(!source.includes(REPOSITORY), 'jamais de repli silencieux vers le dépôt amont')
    assert.ok(!source.includes('refs/tags'))
  } finally {
    nettoyer()
  }
})

test('assembler.sh : hors release sans dépôt : « non configuré », commit seul, aucun lien amont', () => {
  const { result, source, nettoyer } = assembler({ GIT_COMMIT: SHA, SOURCE_REF: 'refs/heads/main' })
  try {
    assert.equal(result.status, 0)
    assert.match(result.stderr, /ATTENTION/)
    assert.match(source, /NON CONFIGUR/)
    assert.ok(source.includes(SHA))
    assert.ok(!source.includes(REPOSITORY), 'jamais de repli silencieux vers le dépôt amont')
    assert.ok(!source.includes('https://'))
  } finally {
    nettoyer()
  }
})

test('assembler.sh : commit inconnu hors release = « unknown » ; commit mal formé ou dépôt invalide : échec', () => {
  for (const commit of ['', 'unknown']) {
  const inconnu = assembler({ GIT_COMMIT: commit, SOURCE_REF: 'refs/heads/x', SOURCE_REPOSITORY: 'https://git.example.test/a/b' })
  try {
    assert.equal(inconnu.result.status, 0, inconnu.result.stderr)
    assert.match(inconnu.source, /unknown/)
  } finally {
    inconnu.nettoyer()
  }
  }
  const malForme = assembler({ GIT_COMMIT: 'pas un sha !', SOURCE_REF: 'refs/heads/x' })
  try {
    assert.notEqual(malForme.result.status, 0)
  } finally {
    malForme.nettoyer()
  }
  for (const repository of ['http://git.example.test/a/b', 'https://x y', 'https://a/b"; rm -rf /']) {
    const invalide = assembler({ GIT_COMMIT: SHA, SOURCE_REF: 'refs/heads/x', SOURCE_REPOSITORY: repository })
    try {
      assert.notEqual(invalide.result.status, 0, repository)
      assert.match(invalide.result.stderr, /SOURCE_REPOSITORY invalide/)
    } finally {
      invalide.nettoyer()
    }
  }
})

test('assembler.sh : refuse un fragment de notices vide', () => {
  const { dir, nettoyer } = temporaire()
  try {
    writeFileSync(join(dir, 'vide.txt'), '')
    const result = spawnSync('sh', ['build/licences/assembler.sh', join(dir, 'out'), 'temoin', 'x', join(dir, 'vide.txt')], { encoding: 'utf8' })
    assert.notEqual(result.status, 0)
  } finally {
    nettoyer()
  }
})

test('verifier-tag.sh : le tag doit pointer sur le commit construit et sur la version de Cargo.toml', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const git = (...args) => {
      const result = spawnSync('git', args, { cwd: dir, encoding: 'utf8', env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null' } })
      assert.equal(result.status, 0, `git ${args.join(' ')} : ${result.stderr}`)
      return result.stdout.trim()
    }
    const verifier = (...args) => spawnSync('sh', [join(process.cwd(), 'build/licences/verifier-tag.sh'), ...args], { cwd: dir, encoding: 'utf8' })
    git('init', '-q')
    git('config', 'user.email', 't@example.test')
    git('config', 'user.name', 'test')
    writeFileSync(join(dir, 'Cargo.toml'), '[workspace.package]\nversion = "1.2.3"\n')
    git('add', '.')
    git('commit', '-q', '-m', 'un')
    const premier = git('rev-parse', 'HEAD')
    git('tag', 'v1.2.3')
    assert.equal(verifier('v1.2.3', premier).status, 0, 'tag sur le commit construit')
    assert.notEqual(verifier('v1.2.4', premier).status, 0, 'tag inexistant')
    git('tag', 'v1.2.4')
    assert.notEqual(verifier('v1.2.4', premier).status, 0, 'tag != version de Cargo.toml')
    writeFileSync(join(dir, 'Cargo.toml'), '[workspace.package]\nversion = "1.2.3"\n# deux\n')
    git('commit', '-q', '-am', 'deux')
    const second = git('rev-parse', 'HEAD')
    assert.notEqual(verifier('v1.2.3', second).status, 0, 'tag sur un autre commit que celui construit')
    assert.notEqual(verifier('v1.2.3', premier).status, 0, 'HEAD différent du SHA construit')
  } finally {
    nettoyer()
  }
})

const CARGO_BIN = (dir, lines) => {
  mkdirSync(join(dir, 'bin'))
  writeFileSync(join(dir, 'bin', 'cargo'), ['#!/bin/sh', 'cat <<EOF', ...lines, 'EOF', ''].join('\n'))
  chmodSync(join(dir, 'bin', 'cargo'), 0o755)
}
const rust = (dir, extra = {}) => spawnSync('sh', ['build/licences/inventaire-rust.sh', 'rmm-agent', join(dir, 'notices.txt'), 'x86_64-unknown-linux-gnu'], {
  encoding: 'utf8', env: { ...process.env, PATH: `${join(dir, 'bin')}:${process.env.PATH}`, CARGO_HOME: join(dir, 'home'), ...extra }
})

test('inventaire-rust.sh : crates tiers avec texte de licence, workspace exclu, gros texte identique écrit une fois, MIT toujours avec son copyright', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const registry = join(dir, 'home', 'registry', 'src', 'index.crates.io-test')
    const long = `${'Licence Apache 2.0 texte long\n'.repeat(200)}`
    for (const name of ['alpha-1.0.0', 'beta-2.1.0']) {
      mkdirSync(join(registry, name), { recursive: true })
      writeFileSync(join(registry, name, 'LICENSE-APACHE'), long)
      writeFileSync(join(registry, name, 'LICENSE-MIT'), `MIT License\nCopyright (c) ${name}\n`)
    }
    mkdirSync(join(registry, 'gamma-0.3.0'), { recursive: true })
    writeFileSync(join(registry, 'gamma-0.3.0', 'NOTICE'), 'Gamma NOTICE\n')
    writeFileSync(join(registry, 'gamma-0.3.0', 'LICENSE'), 'Apache gamma\n')
    CARGO_BIN(dir, [
      'rmm-agent v0.1.0 (/src/crates/agent)||',
      'alpha v1.0.0|MIT OR Apache-2.0|https://example.test/alpha',
      'beta v2.1.0|MIT OR Apache-2.0|https://example.test/beta',
      'gamma v0.3.0 (proc-macro)|Apache-2.0|',
      'alpha v1.0.0 (*)|MIT OR Apache-2.0|https://example.test/alpha'])
    const result = rust(dir)
    assert.equal(result.status, 0, result.stderr)
    const notices = read(join(dir, 'notices.txt'))
    assert.match(notices, /^NOTICES-TIERCES \(composants Rust\) : rmm-agent /)
    assert.match(notices, /Composants tiers recensés : 3\n/)
    assert.match(notices, /PAS déclarée exhaustive/)
    assert.ok(!notices.includes('\nrmm-agent 0.1.0'), 'le crate du workspace est exclu')
    assert.equal(notices.split('Licence Apache 2.0 texte long').length - 1, 200, 'gros texte identique écrit une fois')
    assert.match(notices, /identique à celui du composant « alpha-1\.0\.0 »/)
    assert.ok(notices.includes('Copyright (c) alpha-1.0.0') && notices.includes('Copyright (c) beta-2.1.0'), 'un copyright par composant')
    assert.ok(notices.includes('Gamma NOTICE'), 'les NOTICE Apache sont reproduits')
  } finally {
    nettoyer()
  }
})

test('inventaire-rust.sh : refuse, avec la LISTE des crates en cause, tout composant sans fichier de licence ou MIT sans copyright', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const registry = join(dir, 'home', 'registry', 'src', 'i')
    mkdirSync(join(registry, 'nue-1.0.0'), { recursive: true })
    mkdirSync(join(registry, 'declaree-2.0.0'), { recursive: true })
    mkdirSync(join(registry, 'sanscopyright-3.0.0'), { recursive: true })
    writeFileSync(join(registry, 'sanscopyright-3.0.0', 'LICENSE'), 'MIT License\nPermission is hereby granted\n')
    mkdirSync(join(registry, 'bonne-1.0.0'), { recursive: true })
    writeFileSync(join(registry, 'bonne-1.0.0', 'LICENSE'), 'MIT\nCopyright (c) Bonne\n')
    CARGO_BIN(dir, ['nue v1.0.0||', 'declaree v2.0.0|MIT|https://example.test/d', 'sanscopyright v3.0.0|MIT|', 'bonne v1.0.0|MIT|'])
    const result = rust(dir)
    assert.notEqual(result.status, 0)
    assert.match(result.stderr, /REFUSÉ/)
    assert.match(result.stderr, /nue 1\.0\.0 : aucun fichier de licence/)
    assert.match(result.stderr, /declaree 2\.0\.0 : aucun fichier de licence/)
    assert.match(result.stderr, /sanscopyright 3\.0\.0 : licence MIT publiée sans aucune mention de copyright/)
    assert.ok(!result.stderr.includes('bonne 1.0.0'), 'seuls les composants en cause sont listés')
  } finally {
    nettoyer()
  }
})

test('inventaire-rust.sh : un texte relevé à la main (composants/rust/<crate>-<version>/ avec ORIGINE.txt) est accepté et tracé', () => {
  const { dir, nettoyer } = temporaire()
  try {
    mkdirSync(join(dir, 'home', 'registry', 'src', 'i', 'manuel-1.0.0'), { recursive: true })
    CARGO_BIN(dir, ['manuel v1.0.0|MIT|https://example.test/m'])
    const manual = join(process.cwd(), 'build/licences/composants/rust/manuel-1.0.0')
    mkdirSync(manual, { recursive: true })
    try {
      writeFileSync(join(manual, 'LICENSE'), 'MIT\nCopyright (c) Manuel\n')
      writeFileSync(join(manual, 'ORIGINE.txt'), 'https://example.test/m/LICENSE, relevé le 2026-12-18\n')
      const result = rust(dir)
      assert.equal(result.status, 0, result.stderr)
      const notices = read(join(dir, 'notices.txt'))
      assert.match(notices, /relevé à la main/)
      assert.ok(notices.includes('Copyright (c) Manuel') && notices.includes('relevé le 2026-12-18'))
    } finally {
      rmSync(manual, { recursive: true, force: true })
    }
  } finally {
    nettoyer()
  }
})

test('inventaire-npm.mjs : paquets tiers avec texte, workspace exclu, refus listé sans fichier de licence ou sans copyright', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const paquet = join(dir, 'node_modules', 'vue')
    mkdirSync(paquet, { recursive: true })
    writeFileSync(join(paquet, 'LICENSE'), 'The MIT License\nCopyright (c) Vue\n')
    const notices = buildNotices({
      MIT: [
        { name: 'vue', versions: ['3.5.0'], paths: [paquet], license: 'MIT', homepage: 'https://vuejs.org' },
        { name: '@rmm/api-client', versions: ['0.0.0'], paths: [dir], license: 'MIT' }
      ]
    }, 'rmm-console')
    assert.match(notices, /Composants tiers recensés : 1\n/)
    assert.match(notices, /PAS\n?déclarée exhaustive/)
    assert.ok(notices.includes('Copyright (c) Vue'))
    assert.ok(!notices.includes('@rmm/api-client 0.0.0'))
    const nue = join(dir, 'nue')
    const sansCopyright = join(dir, 'sc')
    mkdirSync(nue)
    mkdirSync(sansCopyright)
    writeFileSync(join(sansCopyright, 'LICENSE'), 'MIT\nPermission is hereby granted\n')
    assert.throws(() => buildNotices({
      MIT: [
        { name: 'nue', versions: ['1.0.0'], paths: [nue], license: 'MIT' },
        { name: 'sc', versions: ['2.0.0'], paths: [sansCopyright], license: 'MIT' },
        { name: 'vue', versions: ['3.5.0'], paths: [paquet], license: 'MIT' }
      ]
    }, 'x'), (error) => /REFUSÉ/.test(error.message) && /nue 1\.0\.0 : aucun fichier de licence/.test(error.message) &&
      /sc 2\.0\.0 : licence MIT publiée sans aucune mention de copyright/.test(error.message) && !/vue 3\.5\.0/.test(error.message))
  } finally {
    nettoyer()
  }
})

test('inventaire-npm.mjs : texte relevé à la main (composants/npm/<nom>@<version>/ avec ORIGINE.txt) accepté, tracé et lié à la version', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const racine = join(dir, 'composants')
    mkdirSync(join(racine, '@scope__pkg@1.0.0'), { recursive: true })
    writeFileSync(join(racine, '@scope__pkg@1.0.0', 'LICENSE'), 'MIT\nCopyright (c) Scope\n')
    writeFileSync(join(racine, '@scope__pkg@1.0.0', 'ORIGINE.txt'), 'https://example.test/LICENSE, relevé le 2026-12-18\n')
    assert.ok(manualLicense('@scope/pkg', '1.0.0', racine))
    assert.equal(manualLicense('@scope/pkg', '1.0.1', racine), null, 'une autre version doit être revérifiée')
    mkdirSync(join(racine, 'sansorigine@1.0.0'), { recursive: true })
    writeFileSync(join(racine, 'sansorigine@1.0.0', 'LICENSE'), 'MIT\nCopyright (c) X\n')
    assert.equal(manualLicense('sansorigine', '1.0.0', racine), null, 'sans ORIGINE.txt : refusé')
  } finally {
    nettoyer()
  }
})

// --- Câblage de chaque artefact -------------------------------------------------------------------------------

test('images serveur, console, landing : dossier /usr/share/licenses/palmi/ produit par assembler.sh et contrôlé', () => {
  const server = read('build/server/Dockerfile')
  assert.match(server, /inventaire-rust\.sh rmm-server/)
  assert.match(server, /assembler\.sh \/rootfs\/usr\/share\/licenses\/palmi rmm-server/)
  assert.match(server, /FROM builder AS check-licences/)
  assert.match(server, /cmp \/final\/LICENSE LICENSE/)
  assert.match(server, /COPY --from=check-licences \/licences-ok/, 'smoke dépend de check-licences')
  const console_ = read('build/console/Dockerfile')
  assert.match(console_, /list --prod --depth Infinity --json[\s\S]*liste-npm\.mjs/)
  assert.match(console_, /inventaire-npm\.mjs/)
  assert.match(console_, /COPY --from=builder \/licenses\/ \/usr\/share\/licenses\/palmi\//)
  const landing = read('build/landing/Dockerfile')
  assert.match(landing, /assembler\.sh \/licenses landing/)
  assert.match(landing, /COPY --from=licences \/licenses\/ \/usr\/share\/licenses\/palmi\//)
  for (const smoke of ['build/console/smoke.mjs', 'build/landing/smoke.mjs']) {
    const text = read(smoke)
    assert.match(text, /\/usr\/share\/licenses\/palmi/)
    for (const file of FILES) assert.ok(text.includes(file), `${smoke} : ${file}`)
  }
})

test('contextes de construction : LICENSE, NOTICE et build/licences admis par chaque .dockerignore', () => {
  for (const name of ['server', 'console', 'landing', 'agent-linux', 'agent-macos', 'agent-windows', 'agent-android']) {
    const ignore = read(`build/${name}/Dockerfile.dockerignore`)
    for (const entry of ['!LICENSE', '!NOTICE', '!build/licences/']) {
      assert.ok(ignore.split('\n').includes(entry), `build/${name} : ${entry} manquant`)
    }
  }
  for (const name of ['console', 'landing']) {
    assert.ok(read(`build/${name}/Dockerfile.dockerignore`).split('\n').includes('!Cargo.toml'), `${name} : Cargo.toml (dépôt, version)`)
  }
})

test('inventaire-rust.sh : un composant « en attente de décision » est consigné avec sa source mais NE fait PAS passer le contrôle', () => {
  const { dir, nettoyer } = temporaire()
  try {
    mkdirSync(join(dir, 'home', 'registry', 'src', 'i', 'attente-1.0.0'), { recursive: true })
    CARGO_BIN(dir, ['attente v1.0.0|BSD-2-Clause|https://example.test/a'])
    const pending = join(process.cwd(), 'build/licences/composants/rust/attente-1.0.0')
    mkdirSync(pending, { recursive: true })
    try {
      writeFileSync(join(pending, 'EN_ATTENTE.txt'), 'Phrase exacte du README : « Wrapper code is BSD-2 »\nhttps://example.test/README.md\n')
      const result = rust(dir)
      assert.notEqual(result.status, 0, 'le contrôle ne passe pas')
      assert.match(result.stderr, /attente 1\.0\.0 : en attente de décision humaine/)
      const notices = read(join(dir, 'notices.txt'))
      assert.ok(notices.includes('Wrapper code is BSD-2') && notices.includes('https://example.test/README.md'), 'consigné dans les notices')
    } finally {
      rmSync(pending, { recursive: true, force: true })
    }
  } finally {
    nettoyer()
  }
})

test('aucune notice livrée ne contient les champs modèles « <year> » ou « <owner> » (hors LICENSE, texte AGPL intact)', () => {
  const trouves = []
  const parcourir = (dossier) => {
    for (const nom of readdirSync(dossier, { withFileTypes: true })) {
      const chemin = join(dossier, nom.name)
      if (nom.isDirectory()) parcourir(chemin)
      else if (/<year>|<owner>/.test(readFileSync(chemin, 'utf8'))) trouves.push(chemin)
    }
  }
  parcourir('build/licences/composants')
  parcourir('build/licences/texts')
  assert.deepEqual(trouves, [])
  // l'assemblage échoue si THIRD-PARTY-NOTICES.txt en contient (garde de construction, assembler.sh)
  assert.match(read('build/licences/assembler.sh'), /<year>\|<owner>/)
})

test('openh264 : bloc d\'attribution exact de l\'avis juridique, texte SPDX BSD-2-Clause intact, partie Cisco séparée', () => {
  assert.match(read('build/licences/composants/rust/openh264-sys2-0.9.10/LICENSE'), /Cisco Systems/)
  const licence = read('build/licences/composants/rust/openh264-0.9.10/LICENSE')
  assert.ok(licence.startsWith([
    'Component: openh264 0.9.10, Rust wrapper',
    'Attribution: Ralf Biedert (as identified in the upstream README).',
    'License: BSD-2-Clause',
    'Upstream: https://docs.rs/crate/openh264/0.9.10/source/README.md',
    '',
    'Wrapper code is BSD-2, Ralf Biedert.',
    '',
    'Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:'
  ].join('\n')), 'bloc exact puis texte BSD-2 à partir de « Redistribution and use… », sans ligne modèle de copyright')
  assert.match(licence, /Redistribution and use in source and binary forms/)
  assert.match(licence, /THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"/)
  assert.match(licence, /EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE\.\n$/)
  assert.ok(!/Copyright \(c\) (19|20)\d\d/.test(licence), 'aucune année inventée')
  assert.ok(!existsSync('build/licences/composants/rust/openh264-0.9.10/EN_ATTENTE.txt'), 'plus en attente')
  assert.match(read('build/licences/composants/rust/openh264-0.9.10/ORIGINE.txt'), /Avis de Maître Moussa/)
})

test('hors-image : @iconify/collections exclu de l\'inventaire npm, absence de l\'image vérifiée à la construction', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const liste = read('build/licences/hors-image.txt')
    assert.match(liste, /^@iconify\/collections\|/m)
    assert.match(read('build/console/Dockerfile'), /verifier-hors-image\.sh apps\/console\/\.output build\/licences\/hors-image\.txt[\s\S]*liste-npm\.mjs [^\n]*hors-image\.txt/)
    assert.match(read('apps/console/nuxt.config.ts'), /serverBundle: \{ collections: \['material-symbols'\] \}/)
    // verifier-hors-image.sh : propre = succès ; paquet présent (dossier ou référence) = échec.
    const sortie = join(dir, '.output')
    mkdirSync(join(sortie, 'server'), { recursive: true })
    writeFileSync(join(sortie, 'server', 'index.mjs'), 'import x from "autre"\n')
    const verifier = () => spawnSync('sh', ['build/licences/verifier-hors-image.sh', sortie, 'build/licences/hors-image.txt'], { encoding: 'utf8' })
    assert.equal(verifier().status, 0)
    writeFileSync(join(sortie, 'server', 'index.mjs'), 'import c from "@iconify/collections/collections.json"\n')
    assert.notEqual(verifier().status, 0, 'référencé')
    writeFileSync(join(sortie, 'server', 'index.mjs'), 'ok\n')
    mkdirSync(join(sortie, 'server', 'node_modules', '@iconify', 'collections'), { recursive: true })
    assert.notEqual(verifier().status, 0, 'dossier node_modules')
    // liste-npm.mjs : le paquet exclu n'entre pas dans l'inventaire.
    mkdirSync(join(dir, 'p', 'a'), { recursive: true })
    mkdirSync(join(dir, 'p', 'b'), { recursive: true })
    writeFileSync(join(dir, 'p', 'a', 'package.json'), '{"name":"a","version":"1.0.0","license":"MIT"}')
    writeFileSync(join(dir, 'p', 'b', 'package.json'), '{"name":"@iconify/collections","version":"1.0.0","license":"MIT"}')
    writeFileSync(join(dir, 'liste.json'), JSON.stringify([{ dependencies: {
      a: { version: '1.0.0', path: join(dir, 'p', 'a') },
      '@iconify/collections': { version: '1.0.0', path: join(dir, 'p', 'b') }
    } }]))
    const result = spawnSync('node', ['build/licences/liste-npm.mjs', join(dir, 'liste.json'), join(dir, 'out.json'), 'build/licences/hors-image.txt'], { encoding: 'utf8' })
    assert.equal(result.status, 0, result.stderr)
    const noms = Object.values(JSON.parse(read(join(dir, 'out.json')))).flat().map((x) => x.name)
    assert.deepEqual(noms, ['a'])
  } finally {
    nettoyer()
  }
})

test('inventaire-npm.mjs : la licence et l\'auteur d\'un jeu d\'icônes viennent de son info.json', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const paquet = join(dir, 'ms')
    mkdirSync(paquet)
    writeFileSync(join(paquet, 'LICENSE'), 'Apache License\nCopyright 2020 Google\n')
    writeFileSync(join(paquet, 'info.json'), JSON.stringify({ name: 'Material Symbols', author: { name: 'Google', url: 'https://example.test/g' }, license: { title: 'Apache 2.0', spdx: 'Apache-2.0', url: 'https://example.test/l' } }))
    const notices = buildNotices({ 'Apache-2.0': [{ name: '@iconify-json/material-symbols', versions: ['1.0.0'], paths: [paquet], license: 'Apache-2.0' }] }, 'x')
    assert.match(notices, /Jeu d'icônes \(info\.json\) : jeu « Material Symbols » ; auteur : Google \(https:\/\/example\.test\/g\) ; licence : Apache 2\.0 \[Apache-2\.0\] \(https:\/\/example\.test\/l\)/)
  } finally {
    nettoyer()
  }
})

test('page « Code ouvert » : liens figés sur le commit déployé, repli explicite si le commit ou le dépôt est inconnu', () => {
  const base = REPOSITORY
  const page = `<main><a href="${base}">code</a> <a href="${base}/blob/main/LICENSE">l</a> <a href="${base}/blob/main/CONTRIBUTING.md">c</a> <a href="${base}/tree/main/docs">d</a></main>`
  const fork = 'https://git.example.test/acme/palmi'
  const fige = figer(page, { base, depot: fork, commit: SHA, langue: 'fr' })
  assert.ok(fige.includes(`${fork}/blob/${SHA}/LICENSE`) && fige.includes(`${fork}/tree/${SHA}/docs`) && fige.includes(`href="${fork}/tree/${SHA}"`))
  assert.ok(!/\/(blob|tree)\/main/.test(fige), 'plus aucun lien vers main')
  assert.match(fige, /data-etat="commit"/)
  assert.match(figer(page, { base, depot: fork, commit: SHA, langue: 'en' }), /Deployed version of this site/)
  for (const cas of [{ depot: fork, commit: 'unknown' }, { depot: '', commit: SHA }]) {
    const repli = figer(page, { base, ...cas, langue: 'fr' })
    assert.match(repli, /data-etat="non-identifie"/)
    assert.match(repli, /pas identifié/)
    assert.ok(repli.includes(`${base}/blob/main/LICENSE`), 'repli : liens inchangés vers main, annoncés comme tels')
  }
  assert.throws(() => figer('<p>sans main</p>', { base, depot: fork, commit: SHA, langue: 'fr' }), /<\/main>/)
  const dockerfile = read('build/landing/Dockerfile')
  assert.match(dockerfile, /figer-source\.mjs/)
  assert.match(dockerfile, /COPY --from=licences \/src\/pages\/ \/app\/public\//)
  for (const page of ['apps/landing/open-source/index.html', 'apps/landing/en/open-source/index.html']) {
    assert.ok(read(page).includes(`${REPOSITORY}/blob/main/LICENSE`), `${page} : liens d'origine (réécrits à la construction)`)
  }
})

test('assembler.sh : un champ modèle « <year> » ou « <owner> » dans les notices tierces fait échouer l\'assemblage', () => {
  for (const champ of ['Copyright (c) <year> <owner>', 'Copyright <year>', 'Held by <owner>']) {
    const { dir, nettoyer } = temporaire()
    try {
      writeFileSync(join(dir, 'fragment.txt'), `composant témoin\n${champ}\n`)
      const result = spawnSync('sh', ['build/licences/assembler.sh', join(dir, 'out'), 'temoin', 'x', join(dir, 'fragment.txt')], { encoding: 'utf8' })
      assert.notEqual(result.status, 0, champ)
      assert.match(result.stderr, /champ modèle <year> ou <owner> interdit/)
    } finally {
      nettoyer()
    }
  }
})

test('assembler.sh : SOURCE_JSON reprend le source annoncé (release : dépôt de Cargo.toml et tag ; hors release : dépôt effectif ; sinon vide)', () => {
  const json = (dir) => join(dir, 'source.json')
  const avec = (env) => {
    const { dir, nettoyer } = temporaire()
    try {
      writeFileSync(join(dir, 'fragment.txt'), 'composant témoin MIT\n')
      const result = spawnSync('sh', ['build/licences/assembler.sh', join(dir, 'out'), 'temoin', 'build/temoin/Dockerfile', join(dir, 'fragment.txt')],
        { encoding: 'utf8', env: { ...process.env, GIT_COMMIT: '', SOURCE_REF: '', SOURCE_REPOSITORY: '', SOURCE_JSON: json(dir), ...env } })
      assert.equal(result.status, 0, result.stderr)
      return JSON.parse(read(json(dir)))
    } finally {
      nettoyer()
    }
  }
  assert.deepEqual(avec({ GIT_COMMIT: SHA, SOURCE_REF: `refs/tags/v${VERSION}` }), { repository: REPOSITORY, commit: SHA, ref: `refs/tags/v${VERSION}` })
  assert.deepEqual(avec({ GIT_COMMIT: SHA, SOURCE_REF: 'refs/heads/fork', SOURCE_REPOSITORY: 'https://git.example.test/acme/palmi' }),
    { repository: 'https://git.example.test/acme/palmi', commit: SHA, ref: 'refs/heads/fork' })
  assert.deepEqual(avec({ GIT_COMMIT: 'unknown', SOURCE_REF: 'refs/heads/x"y' }), { repository: '', commit: '', ref: '' })
})

test('console : source.json écrit par la construction, lu par l\'entrée au démarrage, contrôle de démarrage en place', () => {
  const dockerfile = read('build/console/Dockerfile')
  assert.match(dockerfile, /SOURCE_JSON=\/out\/source\.json sh build\/licences\/assembler\.sh/)
  assert.ok(!/NUXT_PUBLIC_SOURCE_/.test(dockerfile.replace(/#.*$/gm, '')), 'plus de NUXT_PUBLIC_SOURCE_* figé à partir d\'ARG vides')
  const entree = read('build/console/rmm-console.mjs')
  assert.match(entree, /\/app\/source\.json/)
  assert.match(entree, /NUXT_PUBLIC_SOURCE_REPOSITORY/)
  assert.match(entree, /!process\.env\[name\]\?\.trim\(\)/, 'la configuration de l\'exploitant prime')
  assert.match(read('apps/console/server/plugins/source-code.ts'), /process\.exit\(1\)/)
})

const REQUIS = ['NOTICE', 'Cargo.lock', 'rust-toolchain.toml', 'pnpm-lock.yaml', 'pnpm-workspace.yaml', 'package.json',
  'build/licences/assembler.sh', 'build/licences/source-lib.sh', 'build/server/Dockerfile', 'build/console/Dockerfile', 'build/landing/Dockerfile',
  'deploy/compose/caddy/Dockerfile', 'build/agent-linux/Dockerfile', 'build/agent-windows/Dockerfile', 'build/agent-macos/Dockerfile',
  'build/agent-android/Dockerfile', '.seve/workflows/images.yml', '.seve/workflows/main.yml', 'docs/exploitation/installation.md',
  'docs/exploitation/binaires-agent.md']

/** Dépôt git d'essai + archive `git archive` du commit (comme le fait l'hébergeur) ; retourne { sha, archive, ... }. */
function depotEssai (dir, nom, { sans = [], version = '1.2.3', licence = read('LICENSE'), extra = '' } = {}) {
  const repo = join(dir, nom)
  mkdirSync(repo, { recursive: true })
  const git = (...args) => {
    const result = spawnSync('git', args, { cwd: repo, encoding: 'utf8', env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null' } })
    assert.equal(result.status, 0, `git ${args.join(' ')} : ${result.stderr}`)
    return result.stdout.trim()
  }
  git('init', '-q')
  for (const file of REQUIS.filter((f) => !sans.includes(f))) {
    mkdirSync(join(repo, file, '..'), { recursive: true })
    writeFileSync(join(repo, file), `contenu de ${file}\n`)
  }
  writeFileSync(join(repo, 'LICENSE'), licence)
  if (extra) writeFileSync(join(repo, 'extra.txt'), extra)
  writeFileSync(join(repo, 'Cargo.toml'), `[workspace.package]\nversion = "${version}"\nrepository = "https://git.example.test/acme/palmi"\n`)
  git('add', '-A')
  git('-c', 'user.name=t', '-c', 'user.email=t@example.test', 'commit', '-q', '-m', 'essai')
  const sha = git('rev-parse', 'HEAD')
  const archive = join(dir, `${nom}.tar.gz`)
  git('archive', '--format=tar.gz', `--prefix=palmi-${version}/`, '-o', archive, 'HEAD')
  return { sha, archive }
}

/** Faux `git ls-remote`, `curl` et `docker` : le comportement vient de fichiers posés dans `fix` (l'environnement est vidé par le script). */
function fauxOutils (dir) {
  const bin = join(dir, 'bin')
  const fix = join(dir, 'fix')
  mkdirSync(bin)
  mkdirSync(fix)
  const realGit = spawnSync('sh', ['-c', 'command -v git'], { encoding: 'utf8' }).stdout.trim()
  writeFileSync(join(bin, 'git'), `#!/bin/sh
for a in "$@"; do
  if [ "$a" = ls-remote ]; then
    [ -e "${fix}/git-fail" ] && exit 128
    cat "${fix}/ls-remote.txt" 2>/dev/null
    exit 0
  fi
done
exec ${realGit} "$@"
`)
  writeFileSync(join(bin, 'curl'), `#!/bin/sh
{ echo "HOME=$HOME"; env; } > "${fix}/curl-env.txt"
out=
prev=
for a in "$@"; do [ "$prev" = -o ] && out=$a; prev=$a; done
case "$*" in
  *-fsSIL*) [ -e "${fix}/head-fail" ] && exit 22; exit 0 ;;
esac
[ -e "${fix}/archive-fail" ] && exit 22
cp "${fix}/archive.tar.gz" "$out"
`)
  writeFileSync(join(bin, 'docker'), `#!/bin/sh
case "$1" in
  create) [ -d "${fix}/img/$2" ] || exit 1; echo "$2" ;;
  cp) src=\${2#*:}; id=\${2%%:*}; cp "${fix}/img/$id$src" "$3" ;;
  inspect) cat "${fix}/img/$4.label" 2>/dev/null || echo "<no value>" ;;
  rm) exit 0 ;;
esac
`)
  for (const f of ['git', 'curl', 'docker']) chmodSync(join(bin, f), 0o755)
  return { bin, fix }
}

test('verifier-source-distant.sh : archive téléchargée SANS authentification, extraite, commit et éléments de reconstruction contrôlés ; tous les échecs', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const { bin, fix } = fauxOutils(dir)
    const repo = 'https://git.example.test/acme/palmi'
    const bon = depotEssai(dir, 'bon')
    const lancer = ({ sha = bon.sha, tag = 'v1.2.3', depot = repo, ls, archive = bon.archive, fichiers = [], env = {} } = {}) => {
      for (const f of ['git-fail', 'head-fail', 'archive-fail']) rmSync(join(fix, f), { force: true })
      writeFileSync(join(fix, 'ls-remote.txt'), ls ?? `${sha}\trefs/tags/${tag}\n`)
      if (archive) writeFileSync(join(fix, 'archive.tar.gz'), readFileSync(archive))
      for (const f of fichiers) writeFileSync(join(fix, f), '')
      return spawnSync('sh', ['build/licences/verifier-source-distant.sh', depot, tag, sha],
        { encoding: 'utf8', env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, GH_TOKEN: 'ghp_secret', GITHUB_TOKEN: 'ghs_secret', ...env } })
    }
    // réussite, tag léger puis annoté
    for (const ls of [undefined, `${'1'.repeat(40)}\trefs/tags/v1.2.3\n${bon.sha}\trefs/tags/v1.2.3^{}\n`]) {
      const ok = lancer({ ls })
      assert.equal(ok.status, 0, ok.stderr)
      assert.match(ok.stdout, /sans authentification.*archive téléchargée, extraite, commit identique/)
    }
    // anonymat prouvé : le jeton de l'environnement n'atteint jamais curl, et le HOME est vide
    const vu = read(join(fix, 'curl-env.txt'))
    assert.ok(!/GH_TOKEN|GITHUB_TOKEN|ghp_secret|ghs_secret/.test(vu), 'aucun jeton transmis à curl')
    assert.ok(!vu.includes(`HOME=${process.env.HOME}\n`), 'HOME d\'origine non transmis')
    // échecs
    const mauvaisCommit = depotEssai(dir, 'autre', { extra: 'différent' }) // archive d'un AUTRE commit que celui annoncé
    const sansDockerfile = depotEssai(dir, 'incomplet', { sans: ['build/console/Dockerfile'] })
    const mauvaiseVersion = depotEssai(dir, 'version', { version: '9.9.9' })
    const autreLicence = depotEssai(dir, 'licence', { licence: 'AUTRE LICENCE\n' })
    writeFileSync(join(dir, 'corrompue.tar.gz'), 'pas une archive')
    spawnSync('sh', ['-c', `cd "${dir}/bon" && tar czf "${dir}/sans-id.tar.gz" Cargo.toml`])
    const cas = [
      ['dépôt absent', { depot: '' }, /absent ou invalide/],
      ['dépôt non https', { depot: 'http://git.example.test/a/b' }, /absent ou invalide/],
      ['dépôt injoignable sans authentification', { fichiers: ['git-fail'] }, /injoignable sans authentification/],
      ['tag inexistant', { ls: '' }, /n'existe pas/],
      ['tag sur un autre commit', { ls: `${'2'.repeat(40)}\trefs/tags/v1.2.3\n` }, /pas sur le commit construit/],
      ['page du commit muette', { fichiers: ['head-fail'] }, /page du commit ne répond pas/],
      ['archive privée ou 404', { fichiers: ['archive-fail'] }, /pas téléchargeable sans authentification/],
      ['archive corrompue', { archive: join(dir, 'corrompue.tar.gz') }, /gzip valide/],
      ['archive sans identifiant de commit', { archive: join(dir, 'sans-id.tar.gz') }, /ne porte pas l'identifiant de son commit/],
      ['archive d\'un autre commit', { archive: mauvaisCommit.archive }, /pas du commit construit/],
      ['archive sans Dockerfile de la console', { sha: sansDockerfile.sha, archive: sansDockerfile.archive }, /ne contient pas build\/console\/Dockerfile/],
      ['version de Cargo.toml différente du tag', { sha: mauvaiseVersion.sha, archive: mauvaiseVersion.archive }, /ne correspond pas au tag/],
      ['LICENSE différent', { sha: autreLicence.sha, archive: autreLicence.archive }, /LICENSE de l'archive diffère/],
      ['SHA invalide', { sha: 'abc' }, /SHA invalide/],
      ['tag invalide', { tag: 'main' }, /tag de release invalide/],
    ]
    for (const [nom, options, message] of cas) {
      // l'archive d'un autre dépôt n'a pas le SHA annoncé : on annonce ce SHA pour que les étapes 1 et 2 passent
      const result = lancer(options)
      assert.notEqual(result.status, 0, nom)
      assert.match(result.stderr, message, nom)
    }
  } finally {
    nettoyer()
  }
})

test('verifier-livraison.sh : images, source du tag et commit du tag sur le dépôt concordent ; « non configuré » et commit étranger refusés', () => {
  const { dir, nettoyer } = temporaire()
  try {
    const { bin, fix } = fauxOutils(dir)
    const repo = REPOSITORY
    const bon = depotEssai(dir, 'bon', { version: VERSION })
    const tag = `v${VERSION}`
    // dépôt de travail : la livraison se lance à la racine (Cargo.toml, LICENSE) ; ici le vrai dépôt, ls-remote simulé
    const source = (commit, lieu = `${repo}/tree/${tag}`) => `Source de la version : ${lieu}\nCommit construit     : ${commit}\n`
    const image = (nom, texte, { label, json } = {}) => {
      const racine = join(fix, 'img', nom, 'usr', 'share', 'licenses', 'palmi')
      mkdirSync(racine, { recursive: true })
      writeFileSync(join(racine, 'SOURCE.txt'), texte)
      if (label !== undefined) writeFileSync(join(fix, 'img', `${nom}.label`), label)
      if (json) {
        mkdirSync(join(fix, 'img', nom, 'app'), { recursive: true })
        writeFileSync(join(fix, 'img', nom, 'app', 'source.json'), json)
      }
    }
    const lancer = (ls, roles) => {
      writeFileSync(join(fix, 'ls-remote.txt'), ls)
      writeFileSync(join(fix, 'archive.tar.gz'), readFileSync(bon.archive))
      return spawnSync('sh', ['tools/release/verifier-livraison.sh', tag, ...(roles ?? ['server=img-s', 'console=img-c', 'caddy=img-k', 'landing=img-l'])],
        { encoding: 'utf8', env: { ...process.env, PATH: `${bin}:${process.env.PATH}` } })
    }
    const sha = bon.sha
    const toutesBonnes = () => {
      image('img-s', source(sha), { label: sha })
      image('img-c', source(sha), { label: sha, json: `{"repository":"${repo}","commit":"${sha}","ref":"refs/tags/${tag}"}\n` })
      image('img-k', source(sha))
      image('img-l', source(sha), { label: sha })
    }
    // Le contrôle final de l'archive utilise le LICENSE du dépôt courant : l'archive d'essai porte le même.
    toutesBonnes()
    const ok = lancer(`${sha}\trefs/tags/${tag}\n`)
    assert.equal(ok.status, 0, ok.stderr)
    assert.match(ok.stdout, /livraison vérifiée/)
    // image « non configuré »
    image('img-k', 'Dépôt du source : NON CONFIGURÉ pour cette construction\n')
    let r = lancer(`${sha}\trefs/tags/${tag}\n`)
    assert.notEqual(r.status, 0)
    assert.match(r.stderr, /« non configuré » : ce n'est pas une offre de source/)
    // image d'un autre commit que celui du tag
    toutesBonnes()
    image('img-s', source('3'.repeat(40)), { label: sha })
    r = lancer(`${sha}\trefs/tags/${tag}\n`)
    assert.match(r.stderr, /le commit construit annoncé n'est pas/)
    // étiquette de révision étrangère
    toutesBonnes()
    image('img-l', source(sha), { label: '4'.repeat(40) })
    r = lancer(`${sha}\trefs/tags/${tag}\n`)
    assert.match(r.stderr, /étiquette org\.opencontainers\.image\.revision/)
    // source.json de la console avec un autre commit
    toutesBonnes()
    image('img-c', source(sha), { label: sha, json: `{"repository":"${repo}","commit":"${'5'.repeat(40)}","ref":""}\n` })
    r = lancer(`${sha}\trefs/tags/${tag}\n`)
    assert.match(r.stderr, /source\.json ne correspond pas au tag/)
    // /app/source.json de la console : EXIGÉ (absent, vide, JSON invalide, mauvais commit, mauvaise référence, mauvais dépôt)
    const jsonBon = { repository: repo, commit: sha, ref: `refs/tags/${tag}` }
    const console_ = (contenu) => {
      toutesBonnes()
      const racine = join(fix, 'img', 'img-c', 'app')
      rmSync(racine, { recursive: true, force: true })
      if (contenu !== undefined) {
        mkdirSync(racine, { recursive: true })
        writeFileSync(join(racine, 'source.json'), contenu)
      }
      return lancer(`${sha}\trefs/tags/${tag}\n`)
    }
    for (const [nom, contenu, message] of [
      ['source.json absent', undefined, /source\.json absent, illisible ou vide \(exigé\)/],
      ['source.json vide', '', /absent, illisible ou vide/],
      ['JSON invalide', '{pas du json', /JSON invalide/],
      ['mauvais commit', JSON.stringify({ ...jsonBon, commit: '7'.repeat(40) }), /commit = .*attendu/],
      ['mauvaise référence (branche)', JSON.stringify({ ...jsonBon, ref: 'refs/heads/main' }), /ref = .*attendu/],
      ['mauvais dépôt', JSON.stringify({ ...jsonBon, repository: 'https://autre.example.test/x/y' }), /repository = .*attendu/],
      ['champs absents', '{}', /repository = undefined/],
    ]) {
      r = console_(contenu)
      assert.notEqual(r.status, 0, nom)
      assert.match(r.stderr, message, nom)
      assert.match(r.stderr, /contrôle de livraison REFUSÉ/, nom)
    }
    assert.equal(console_(JSON.stringify(jsonBon)).status, 0, 'source.json conforme')
    // le rôle est explicite : une image au nom « console » avec le rôle server n'a pas à porter source.json, et l'image
    // du rôle console l'est toujours, quel que soit son nom
    toutesBonnes()
    rmSync(join(fix, 'img', 'img-c', 'app'), { recursive: true, force: true })
    mkdirSync(join(fix, 'img', 'rmm-console-nom-trompeur', 'usr', 'share', 'licenses', 'palmi'), { recursive: true })
    writeFileSync(join(fix, 'img', 'rmm-console-nom-trompeur', 'usr', 'share', 'licenses', 'palmi', 'SOURCE.txt'), source(sha))
    r = lancer(`${sha}\trefs/tags/${tag}\n`, ['server=rmm-console-nom-trompeur', 'console=img-c', 'caddy=img-k', 'landing=img-l'])
    assert.notEqual(r.status, 0, 'img-c a le rôle console : source.json exigé même sans « console » dans son nom')
    toutesBonnes()
    r = lancer(`${sha}\trefs/tags/${tag}\n`, ['server=rmm-console-nom-trompeur', 'console=img-c', 'caddy=img-k', 'landing=img-l'])
    assert.equal(r.status, 0, r.stderr)
    // rôles : manquant, inconnu, en double, sans image
    for (const [roles, message] of [
      [['server=img-s', 'console=img-c', 'caddy=img-k', 'landing='], /argument attendu role=image/],
      [['server=img-s', 'console=img-c', 'caddy=img-k', 'web=img-l'], /rôle inconnu/],
      [['server=img-s', 'console=img-c', 'caddy=img-k', 'server=img-l'], /rôle en double/],
      [['server=img-s', 'console=img-c', 'caddy=img-k', 'img-l'], /argument attendu role=image|rôle inconnu/],
    ]) {
      r = lancer(`${sha}\trefs/tags/${tag}\n`, roles)
      assert.equal(r.status, 2, roles.join(' '))
      assert.match(r.stderr, message, roles.join(' '))
    }
    // tag annoncé sur un autre commit sur le dépôt
    toutesBonnes()
    r = lancer(`${'6'.repeat(40)}\trefs/tags/${tag}\n`)
    assert.notEqual(r.status, 0)
    assert.match(r.stderr, /contrôle de livraison REFUSÉ/)
  } finally {
    nettoyer()
  }
})

test('image Caddy : copies de LICENSE, NOTICE et du calcul de source identiques au dépôt, SOURCE.txt calculé (jamais `v<version>` littéral)', () => {
  assert.equal(read('deploy/compose/caddy/licences/LICENSE'), read('LICENSE'))
  assert.equal(read('deploy/compose/caddy/licences/NOTICE'), read('NOTICE'))
  assert.equal(read('deploy/compose/caddy/licences/source-lib.sh'), read('build/licences/source-lib.sh'), 'même calcul que assembler.sh')
  assert.equal(read('deploy/compose/caddy/licences/REPOSITORY').trim(), REPOSITORY, 'dépôt de la release = Cargo.toml')
  assert.ok(!existsSync('deploy/compose/caddy/licences/SOURCE.txt'), 'plus de SOURCE.txt statique')
  const dockerfile = read('deploy/compose/caddy/Dockerfile')
  assert.match(dockerfile, /inventaire-go\.sh/)
  assert.match(dockerfile, /composer-source\.sh/)
  assert.match(dockerfile, /ARG SOURCE_REF=/)
  assert.match(dockerfile, /ARG SOURCE_REPOSITORY=/)
  assert.match(dockerfile, /COPY --from=builder \/licenses\/ \/usr\/share\/licenses\/palmi\//)
  assert.match(dockerfile, /grep -q 'Commit construit'/)
  for (const workflow of ['images.yml', 'main.yml']) {
    const text = read(`.seve/workflows/${workflow}`)
    const block = text.slice(text.indexOf('deploy/compose/caddy/Dockerfile'))
    assert.match(block.slice(0, 600), /GIT_COMMIT=\$\{\{ seve\.sha \}\}/, `${workflow} : GIT_COMMIT du build Caddy`)
    assert.match(block.slice(0, 600), /SOURCE_REF=\$\{\{ seve\.ref \}\}/, `${workflow} : SOURCE_REF du build Caddy`)
  }
})

test('image Caddy : composer-source.sh produit l\'URL réelle (release : tag et commit ; hors release : commit ; sinon « non configuré »)', () => {
  const calculer = (env) => {
    const { dir, nettoyer } = temporaire()
    const result = spawnSync('sh', ['deploy/compose/caddy/licences/composer-source.sh', dir, join(dir, 'SOURCE.txt')],
      { encoding: 'utf8', env: { ...process.env, GIT_COMMIT: '', SOURCE_REF: '', SOURCE_REPOSITORY: '', ...env } })
    const text = existsSync(join(dir, 'SOURCE.txt')) ? read(join(dir, 'SOURCE.txt')) : ''
    nettoyer()
    return { result, text }
  }
  const release = calculer({ GIT_COMMIT: SHA, SOURCE_REF: `refs/tags/v${VERSION}` })
  assert.equal(release.result.status, 0, release.result.stderr)
  assert.ok(release.text.includes(`${REPOSITORY}/archive/refs/tags/v${VERSION}.tar.gz`))
  assert.ok(release.text.includes(SHA))
  assert.ok(!release.text.includes('<version>'))
  const fork = calculer({ GIT_COMMIT: SHA, SOURCE_REF: 'refs/heads/x', SOURCE_REPOSITORY: 'https://git.example.test/a/b' })
  assert.ok(fork.text.includes(`https://git.example.test/a/b/archive/${SHA}.tar.gz`))
  assert.ok(!fork.text.includes(REPOSITORY))
  const sans = calculer({ GIT_COMMIT: SHA, SOURCE_REF: 'refs/heads/x' })
  assert.match(sans.text, /NON CONFIGUR/)
  assert.ok(!sans.text.includes(REPOSITORY))
  assert.notEqual(calculer({ SOURCE_REF: `refs/tags/v${VERSION}` }).result.status, 0, 'release sans SHA : échec')
})

test('chaque workflow qui construit un artefact passe SOURCE_REF et vérifie que le tag pointe sur le commit construit', () => {
  for (const workflow of ['agent-linux', 'agent-macos', 'agent-windows', 'agent-android', 'images', 'main']) {
    const text = read(`.seve/workflows/${workflow}.yml`)
    const commits = text.split('GIT_COMMIT=').length - 1
    assert.ok(commits > 0, `${workflow} : GIT_COMMIT`)
    assert.equal(text.split('SOURCE_REF=${{ seve.ref }}').length - 1, commits, `${workflow} : SOURCE_REF à chaque GIT_COMMIT`)
    // Un contrôle du tag par JOB qui construit (un job peut construire plusieurs fois).
    const jobs = text.slice(text.indexOf('\njobs:')).split(/\n  [a-z0-9-]+:\n/).filter((job) => job.includes('GIT_COMMIT='))
    assert.ok(jobs.length > 0)
    for (const job of jobs) {
      assert.ok(job.includes('build/licences/verifier-tag.sh'), `${workflow} : un job construit sans verifier-tag.sh`)
      assert.ok(job.includes('build/licences/verifier-source-distant.sh'), `${workflow} : un job construit sans verifier-source-distant.sh`)
    }
  }
})

test('compose et install.sh : toutes les images de la pile ont un dossier de licences', () => {
  const compose = read('deploy/compose/docker-compose.yml')
  const images = [...new Set([...compose.matchAll(/RMM_(?:SERVER|CONSOLE|CADDY)_IMAGE:-(rmm-[a-z]+):local/g)].map((m) => m[1]))].sort()
  assert.deepEqual(images, ['rmm-caddy', 'rmm-console', 'rmm-server'])
  for (const dockerfile of ['build/server/Dockerfile', 'build/console/Dockerfile', 'deploy/compose/caddy/Dockerfile']) {
    assert.match(read(dockerfile), /usr\/share\/licenses\/palmi/, dockerfile)
  }
})

test('paquets .deb et .rpm : cinq fichiers sous /usr/share/doc/rmm-agent/, contrôlés', () => {
  const nfpm = read('build/agent-linux/nfpm.yaml')
  for (const file of FILES) {
    assert.match(nfpm, new RegExp(`dst: /usr/share/doc/rmm-agent/${file.replace('.', '\\.')}\\n`), file)
  }
  assert.match(read('build/agent-linux/package.sh'), /@LICENSES@/)
  assert.match(read('build/agent-linux/Dockerfile'), /assembler\.sh \/out\/licences rmm-agent-linux/)
  assert.match(read('build/agent-linux/finalize.sh'), /dpkg-deb -c/)
  assert.match(read('build/agent-linux/finalize.sh'), /NOTICES-TIERCES \(composants Rust\)/)
  const test = read('build/agent-linux/test-install.sh')
  assert.match(test, /\/usr\/share\/doc\/rmm-agent/)
  assert.match(test, /rmm-agent licences/)
})

test('archive macOS : licences à la racine, contrôlées au listing', () => {
  const finalize = read('build/agent-macos/finalize.sh')
  assert.match(finalize, /licenses_dir=\$\{4:-\}/)
  assert.match(finalize, /\$staging\/\$name\/\$file/)
  assert.match(finalize, /absent de la racine/)
  assert.match(read('build/agent-macos/Dockerfile'), /assembler\.sh \/work-licences rmm-agent-macos/)
  assert.match(read('build/agent-macos/Dockerfile'), /finalize\.sh \/out Cargo\.toml build\/agent-macos\/install\.sh \/work-licences/)
})

test('binaires nus (Linux, macOS, Windows) : notices générées avant la compilation et contrôlées dans le binaire', () => {
  for (const [name, pkg] of [['agent-linux', 'rmm-agent'], ['agent-macos', 'rmm-agent'], ['agent-windows', 'rmm-agent-windows-host'], ['agent-android', 'rmm-agent-android']]) {
    const dockerfile = read(`build/${name}/Dockerfile`)
    assert.match(dockerfile, new RegExp(`inventaire-rust\\.sh ${pkg} /work-notices\\.txt`), name)
    assert.match(dockerfile, /ENV RMM_THIRD_PARTY_NOTICES=\/work-notices\.txt/, name)
    assert.ok(dockerfile.indexOf('inventaire-rust.sh') < dockerfile.indexOf('--release'), `${name} : notices avant compilation`)
  }
  assert.match(read('build/agent-windows/check-dist.sh'), /NOTICES-TIERCES \(composants Rust\)/)
  assert.match(read('build/agent-windows/Dockerfile'), /grep -aq 'GNU AFFERO GENERAL PUBLIC LICENSE'/)
})

test('APK : LICENSES_DIR fourni par le Dockerfile, contrôle des assets dans package.sh', () => {
  const dockerfile = read('build/agent-android/Dockerfile')
  assert.match(dockerfile, /assembler\.sh \/work\/licences rmm-agent-android/)
  assert.match(dockerfile, /LICENSES_DIR=\/work\/licences/)
  const pkg = read('build/agent-android/package.sh')
  assert.match(pkg, /licence_files=/)
  assert.match(read('android/build.sh'), /LICENSES_DIR/)
})

test('documentation : tableau artefact -> chemins, et les fichiers existent', () => {
  const doc = read('docs/exploitation/licences.md')
  for (const mot of ['rmm-server', 'rmm-console', 'rmm-landing', 'rmm-caddy', '.deb', '.rpm', 'macOS', '.exe', 'APK',
    '/usr/share/licenses/palmi/', '/usr/share/doc/rmm-agent/', 'THIRD-PARTY-NOTICES.txt']) {
    assert.ok(doc.includes(mot), `licences.md : ${mot}`)
  }
  assert.ok(existsSync('build/licences/assembler.sh'))
  // checklist « avant la première release » : les cinq essais réels, et les contrôles de source
  const apres = doc.slice(doc.indexOf('## Checklist « avant la première release »'))
  assert.ok(apres.length > 100, 'checklist présente')
  for (const mot of ['comparaison du contenu de l\'archive', 'reconstruction depuis l\'archive téléchargée', 'tag de test isolé', 'tag\n   incohérent', 'quatre images finales', 'Program Files', '`rmm-agent licences`', 'Windows et macOS', 'émulateur', 'AAB',
    'mise à jour automatique', 'binaire', 'disque', 'paquets']) {
    assert.ok(apres.includes(mot) || apres.replace(/\s+/g, ' ').includes(mot.replace(/\s+/g, ' ')), `checklist : ${mot}`)
  }
  assert.equal((apres.match(/^\d\. \*\*/gm) ?? []).length, 5, 'cinq tests réels')
  for (const mot of ['verifier-source-distant.sh', 'verifier-livraison.sh', 'refuse de démarrer', 'NUXT_PUBLIC_SOURCE_REPOSITORY', 'RMM_SOURCE_REPOSITORY', 'Aucune exception pour la boucle locale', 'pas une obligation générale', 'n\'est pas une offre de source']) assert.ok(doc.includes(mot), `licences.md : ${mot}`)
})
