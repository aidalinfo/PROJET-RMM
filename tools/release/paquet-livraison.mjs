#!/usr/bin/env node
// Paquet de livraison du produit (issue #75, docs/exploitation/release.md, « Paquet de livraison ») : un
// dossier autonome, vérifiable hors ligne, sans adresse à appeler ni artefact qui expire. Aucune publication,
// aucune signature, aucun secret.
//
//   node tools/release/paquet-livraison.mjs assembler <dossier> --version 1.2.3 --commit <sha> \
//     [--documents <sha>] [--candidat]
//   node tools/release/paquet-livraison.mjs verifier <dossier> [--empreinte <SHA-256 de SHA256SUMS>]
//   node tools/release/paquet-livraison.mjs signatures <dossier>
//
// Pièces déposées par l'opérateur avant `assembler` :
//   releases/<canal>/release.json     `seve release show <canal> <version> --json`
//   releases/<canal>/fichiers/        `seve release download <canal> <version> -D …`
//   images/<nom>/image.tar            image du registre : `skopeo copy --preserve-digests docker://… oci-archive:…`
//   images/<nom>/origine.json         { "repository", "tag", "digest", "run" }
//   preuves/seve-proof.json           `seve proof <sha> --json`
//   sbom/, crypto/                    SBOM et fournitures cryptographiques de CETTE version (documents 19 et 04 du dossier)
// Pièces ajoutées par `assembler` : sources/source.tar (git archive du commit), documents/ (dossier CSPN,
// guides, recettes et ADR, au commit --documents), manifeste.json, BORDEREAU.md, SHA256SUMS.
//
// Erreur (refus) : une pièce contredit une autre (empreinte, taille, version, commit, run d'un autre commit,
// non réussi ou non `delivery`, agent Windows ou Android sans sa signature, binaire de mise à jour sans signature
// détachée valable pour les clés publiques des sources du paquet (ADR 0044), version retirée, fichier inattendu).
// Manque : une preuve absente est ÉCRITE comme absente (manifeste, bordereau), jamais déduite du SHA Git.
// `--candidat` refuse tout manque ; sans lui, le paquet se dit « essai ».
//
// Ce que `verifier` établit : le paquet est entier et cohérent. Il n'établit PAS son origine : le certificat
// Sève et les manifestes ne sont pas signés. D'où --empreinte, reçue par un autre canal.
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { PublishError } from './errors.mjs'
import { loadPublicConfig, selectEntries } from './public-releases.mjs'
import { checkUpdateSignatures, KEYS_FILE, parseUpdateKeys, updateTargets } from './sign-update.mjs'
import { COMMIT, safePath, sha256Of, walk } from './verifier-dist.mjs'
import { assertNotRetired, loadRetired, VERSION } from './versions-retirees.mjs'

export const SCHEMA = 'rmm-paquet-livraison/1'
const REPO = fileURLToPath(new URL('../..', import.meta.url))
const GENERATED = ['manifeste.json', 'BORDEREAU.md', 'SHA256SUMS']
const FOLDERS = ['releases', 'images', 'preuves', 'sources', 'documents', 'sbom', 'crypto']
const DOSSIER = 'docs/certification/cspn'
// Le dossier, et ce que ses guides font suivre au lecteur : un tiers n'a que le paquet (issue #79).
const DOCUMENTS = [DOSSIER, 'docs/exploitation', 'docs/recette', 'docs/adr', 'SECURITY.md', 'LICENSE', 'NOTICE']
const REVISION = 'org.opencontainers.image.revision'
const SHA256 = /^[0-9a-f]{64}$/
const MACOS_ARCHIVE = /^rmm-agent-macos-\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?\.tar\.gz$/
// Périmètre PROPOSÉ de l'évaluation (13-manifeste-evaluation.json, candidate.components_proposed), pas arrêté.
const PROPOSED = { releases: ['agent-windows-x86_64'], images: ['rmm-server', 'rmm-console', 'rmm-caddy'] }
// Entrées de construction dont l'empreinte est relevée dans l'archive des sources.
const BUILD_INPUT = /^(Cargo\.(lock|toml)|rust-toolchain\.toml|package\.json|pnpm-lock\.yaml|pnpm-workspace\.yaml|\.npmrc)$|^\.seve\/(config\.yml|workflows\/[^/]+\.yml)$|(^|\/)([^/]*\.)?Dockerfile$|^deploy\/compose\/caddy\/build\/go\.(mod|sum)$|^build\/.+\.(sh|mjs|conf)$/

const json = (path) => {
  try {
    return JSON.parse(readFileSync(path, 'utf8'))
  } catch (error) {
    throw new PublishError(`${path} illisible : ${error.message}`)
  }
}
const folders = (path) => (existsSync(path) ? readdirSync(path, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort() : [])

function inTemp (fn) {
  const dir = mkdtempSync(join(tmpdir(), 'rmm-paquet-'))
  try { return fn(dir) } finally { rmSync(dir, { recursive: true, force: true }) }
}

/** Lignes d'un SHA256SUMS : `Map` nom → empreinte. */
export function parseSums (text) {
  const sums = new Map()
  for (const line of text.split('\n').filter(Boolean)) {
    const m = /^([0-9a-f]{64}) {2}(.+)$/.exec(line)
    if (!m || sums.has(m[2])) throw new PublishError(`SHA256SUMS : ligne invalide ou en double « ${line} »`)
    sums.set(m[2], m[1])
  }
  return sums
}

/** Image d'une archive OCI : empreinte et plateformes. Chaque blob atteint est vérifié contre son empreinte. */
export function inspectOci (archive) {
  return inTemp((dir) => {
    execFileSync('tar', ['-xf', archive, '-C', dir], { stdio: ['ignore', 'ignore', 'pipe'] })
    const blob = (digest) => {
      const hex = /^sha256:([0-9a-f]{64})$/.exec(digest ?? '')?.[1]
      const path = hex && join(dir, 'blobs', 'sha256', hex)
      if (!path || !existsSync(path) || sha256Of(path) !== hex) throw new PublishError(`${basename(archive)} : blob ${digest} absent ou altéré`)
      return path
    }
    const { manifests } = json(join(dir, 'index.json'))
    if (manifests?.length !== 1) throw new PublishError(`${basename(archive)} : une seule image attendue`)
    const platforms = []
    const visit = (digest, depth) => {
      const node = json(blob(digest))
      if (Array.isArray(node.manifests) && depth < 4) return node.manifests.forEach((m) => visit(m.digest, depth + 1))
      const config = json(blob(node.config?.digest))
      for (const layer of node.layers ?? []) blob(layer.digest)
      // Les attestations de BuildKit se présentent comme une plateforme « unknown ».
      if (config.os && config.os !== 'unknown') platforms.push({ platform: `${config.os}/${config.architecture}`, digest, revision: config.config?.Labels?.[REVISION] ?? null })
    }
    visit(manifests[0].digest, 0)
    if (!platforms.length) throw new PublishError(`${basename(archive)} : aucune plateforme`)
    return { digest: manifests[0].digest, platforms }
  })
}

/** Commit inscrit par `git archive` dans l'en-tête de l'archive (commentaire pax). */
export function archiveCommit (path) {
  const head = Buffer.alloc(1024)
  const fd = openSync(path, 'r')
  try { readSync(fd, head, 0, 1024, 0) } finally { closeSync(fd) }
  return /^\d+ comment=([0-9a-f]{40})\n/.exec(head.subarray(512).toString('latin1'))?.[1] ?? null
}

function checkImage (ctx, where, image, platforms) {
  for (const { platform, revision } of image.platforms) {
    if (!platforms.includes(platform)) ctx.errors.push(`${where} : plateforme ${platform} inattendue`)
    if (revision === null) ctx.gaps.push(`${where} : commit absent de l'image (label ${REVISION})`)
    else if (revision !== ctx.commit) ctx.errors.push(`${where} : image construite sur ${revision}, ${ctx.commit} attendu`)
  }
}

/** Clés publiques de mise à jour de l'archive des sources ; `null` si ces sources n'ont pas ce fichier. */
export function sourceUpdateKeys (archive) {
  const r = spawnSync('tar', ['-xOf', archive, `source/${KEYS_FILE}`], { encoding: 'utf8' })
  return r.status === 0 ? parseUpdateKeys(r.stdout) : null
}

/** Signature détachée d'un binaire de mise à jour (ADR 0044), avec les clés compilées dans les agents de cette version. */
function checkUpdate (ctx, where, os, file, entry) {
  if (os === 'android' || !updateTargets(os, entry).length) return
  if (!ctx.updateKeys) {
    if (entry.update_signatures) ctx.errors.push(`${where} : ${file.name} porte une signature de mise à jour, sources sans ${KEYS_FILE}`)
    else ctx.notes.push(`${where} : ${file.name} sans signature de mise à jour (sources antérieures à l'ADR 0044)`)
    return
  }
  try {
    checkUpdateSignatures(ctx.updateKeys, os, ctx.version, { ...entry, size: file.bytes, sha256: file.sha256 })
    ctx.notes.push(`${where} : ${file.name}, signature de mise à jour valable (ADR 0044)`)
  } catch (error) {
    if (!(error instanceof PublishError)) throw error
    ctx.errors.push(`${where} : ${error.message}`)
  }
}

/** Fichiers d'un agent contre son manifeste de construction ; pose `signature` sur chaque fichier. */
function checkAgent (ctx, channel, dir, files) {
  const where = `releases/${channel.name}`
  const manifest = json(join(dir, 'manifest.json'))
  if (manifest.version !== ctx.version || manifest.commit !== ctx.commit || !Array.isArray(manifest.files)) {
    ctx.errors.push(`${where} : manifest.json de la version ${manifest.version}, commit ${manifest.commit}`)
    return
  }
  const expected = selectEntries(manifest, channel.select)
  for (const e of expected) if (!files.some((f) => f.name === e.name && f.sha256 === e.sha256)) ctx.errors.push(`${where} : ${e.path} du manifeste absent de la release`)
  if (!expected.length) ctx.errors.push(`${where} : aucun fichier attendu dans manifest.json`)
  for (const file of files) {
    if (['manifest.json', 'SHA256SUMS'].includes(file.name)) continue
    const entry = manifest.files.find((e) => e.name === file.name && e.sha256 === file.sha256)
    if (!entry) { ctx.errors.push(`${where} : ${file.name} n'est pas un fichier de manifest.json`); continue }
    file.signature = channel.os === 'android' ? entry.signing : entry.signed === true ? manifest.signing : 'none'
    if (channel.os === 'windows' && file.signature !== 'azure') ctx.errors.push(`${where} : ${file.name} non signé par Azure Artifact Signing (ADR 0032)`)
    if (channel.os === 'android' && file.signature !== 'release') ctx.errors.push(`${where} : ${file.name} non signé par la clé de production`)
    if (channel.os === 'macos' && file.signature !== 'internal') ctx.gaps.push(`${where} : ${file.name} non signé par le certificat interne (ADR 0017)`)
    if (channel.os === 'linux') ctx.notes.push(`${where} : ${file.name} non signé (signature Linux reportée)`)
    checkUpdate(ctx, where, channel.os, file, entry)
  }
}

function describeRelease (ctx, name) {
  const where = `releases/${name}`
  const dir = join(ctx.root, where)
  const record = json(join(dir, 'release.json'))
  if (record.channel !== name || record.version !== ctx.version || record.sha !== ctx.commit) {
    ctx.errors.push(`${where} : release ${record.channel} ${record.version} du commit ${record.sha}, ${name} ${ctx.version} du commit ${ctx.commit} attendue`)
  }
  if (!record.run?.id) ctx.errors.push(`${where} : release sans run`)
  else ctx.runs.set(record.run.id, record.run.workflowName)
  const prefix = `${where}/fichiers/`
  const files = [...ctx.files].filter(([path]) => path.startsWith(prefix)).map(([path, f]) => ({ name: path.slice(prefix.length), path, ...f }))
  const announced = new Map((record.files ?? []).map((f) => [f.name, f]))
  for (const f of files) {
    const a = announced.get(f.name)
    if (!a) ctx.errors.push(`${f.path} : absent de la release`)
    else if (a.sha256 !== f.sha256 || a.bytes !== f.bytes) ctx.errors.push(`${f.path} : empreinte ou taille différente de la release`)
    announced.delete(f.name)
  }
  for (const missing of announced.keys()) ctx.errors.push(`${prefix}${missing} : fichier de la release absent du paquet`)
  if (files.some((f) => f.name === 'SHA256SUMS')) {
    const sums = parseSums(readFileSync(join(dir, 'fichiers', 'SHA256SUMS'), 'utf8'))
    const others = files.filter((f) => f.name !== 'SHA256SUMS')
    if (sums.size !== others.length || others.some((f) => sums.get(f.name) !== f.sha256)) ctx.errors.push(`${where} : SHA256SUMS ne correspond pas aux fichiers`)
  }
  const artifact = { kind: 'release', name, version: record.version, run: record.run?.id ?? null, files }
  const channel = ctx.channels.get(name)
  const archive = /^rmm-(?:server|console|caddy)-linux-(amd64|arm64)$/.exec(name)
  if (channel) {
    if (files.some((f) => f.name === 'manifest.json')) checkAgent(ctx, channel, join(dir, 'fichiers'), files)
    else ctx.errors.push(`${where} : manifest.json absent`)
  } else if (archive) {
    if (files.some((f) => f.name === `${name}.tar`)) {
      artifact.image = inspectOci(join(dir, 'fichiers', `${name}.tar`))
      checkImage(ctx, where, artifact.image, [`linux/${archive[1]}`])
    } else ctx.errors.push(`${where} : ${name}.tar absent`)
  } else ctx.errors.push(`${where} : canal inconnu`)
  return artifact
}

function describeImage (ctx, name) {
  const where = `images/${name}`
  const { repository, tag, digest, run } = json(join(ctx.root, where, 'origine.json'))
  const path = `${where}/image.tar`
  if (!ctx.files.has(path)) { ctx.errors.push(`${path} absent`); return { kind: 'registry_image', name } }
  const image = inspectOci(join(ctx.root, path))
  if (basename(String(repository)) !== name || /[@\s]|:[^/]*$/.test(repository)) ctx.errors.push(`${where} : dépôt « ${repository} » invalide (ni étiquette ni empreinte)`)
  if (tag !== `v${ctx.version}`) ctx.errors.push(`${where} : étiquette ${tag}, v${ctx.version} attendue`)
  if (digest !== image.digest) ctx.errors.push(`${where} : empreinte ${digest} annoncée, ${image.digest} dans l'archive`)
  checkImage(ctx, where, image, ['linux/amd64'])
  if (run) ctx.runs.set(run, 'main')
  else ctx.gaps.push(`${where} : run de publication non indiqué`)
  // Le registre ne dit pas quel run a poussé l'image : ce lien est déclaré par l'opérateur (journal du run).
  return { kind: 'registry_image', name, repository, tag, ...image, run: run ?? null, run_link: 'declared_by_operator', path, ...ctx.files.get(path) }
}

/** Runs cités par les pièces, contre le certificat Sève du commit (non signé). */
function describeRuns (ctx) {
  const path = 'preuves/seve-proof.json'
  if (!ctx.files.has(path)) { ctx.gaps.push('certificat Sève du commit absent (preuves/seve-proof.json) : aucun run prouvé'); return [] }
  const proof = json(join(ctx.root, path))
  if (proof.sha !== ctx.commit) { ctx.errors.push(`${path} : certificat du commit ${proof.sha}`); return [] }
  const known = (proof.runs ?? []).map((r) => r.run).filter((r) => r?.id)
  const summary = (r) => ({ id: r.id, workflow: r.workflowName, event: r.event, category: r.category, status: r.status })
  const gates = known.filter((r) => r.event === 'land' && r.sha === ctx.commit && r.status === 'passed')
  if (!gates.length) ctx.gaps.push('aucune vérification avant intégration (gate) réussie dans le certificat Sève')
  const builds = []
  for (const [id, workflow] of [...ctx.runs].sort()) {
    const run = known.find((r) => r.id === id)
    if (!run) { ctx.gaps.push(`run ${id} absent du certificat Sève`); continue }
    // La gate tourne en `untrusted`, c'est normal ; un run qui livre doit être `delivery`.
    if (run.sha !== ctx.commit || run.status !== 'passed' || run.category !== 'delivery' || run.workflowName !== workflow) {
      ctx.errors.push(`run ${id} : ${run.workflowName}, ${run.status}, ${run.category}, commit ${run.sha} ; ${workflow}, passed, delivery, ${ctx.commit} attendus`)
    }
    builds.push(summary(run))
  }
  return [...gates.map(summary), ...builds]
}

function describeSources (ctx) {
  const path = 'sources/source.tar'
  if (!ctx.files.has(path)) { ctx.errors.push(`${path} absent`); return [] }
  const commit = archiveCommit(join(ctx.root, path))
  if (commit !== ctx.commit) ctx.errors.push(`${path} : archive du commit ${commit}`)
  return inTemp((dir) => {
    execFileSync('tar', ['-xf', join(ctx.root, path), '-C', dir, '--strip-components=1'], { stdio: ['ignore', 'ignore', 'pipe'] })
    return walk(dir).filter((f) => f.regular && BUILD_INPUT.test(f.path)).map((f) => ({ path: f.path, sha256: sha256Of(join(dir, f.path)), bytes: statSync(join(dir, f.path)).size }))
  })
}

/** Documents du paquet contre les empreintes du manifeste d'évaluation (13). */
function describeDocuments (ctx) {
  const path = `documents/${DOSSIER}/13-manifeste-evaluation.json`
  if (!ctx.files.has(path)) { ctx.errors.push(`${path} absent`); return }
  const evaluation = json(join(ctx.root, path))
  const listed = new Map((evaluation.documents ?? []).map((d) => [`documents/${d.path}`, d]))
  for (const [doc, d] of listed) if (ctx.files.get(doc)?.sha256 !== d.sha256) ctx.errors.push(`${doc} : absent ou différent de 13-manifeste-evaluation.json`)
  for (const doc of ctx.files.keys()) {
    // Comme tools/cspn/dossier.mjs : seuls les fichiers à la racine du dossier y sont listés.
    if (dirname(doc) === `documents/${DOSSIER}` && doc !== path && !listed.has(doc)) ctx.errors.push(`${doc} : absent de 13-manifeste-evaluation.json`)
  }
  const c = evaluation.candidate ?? {}
  if (c.source_commit !== ctx.commit || c.version !== ctx.version) ctx.gaps.push('13-manifeste-evaluation.json ne désigne pas ce commit et cette version comme candidat')
}

/** Recalcule tout ce que le manifeste affirme, à partir des seuls fichiers du paquet. */
export function describe (root, { version, commit }) {
  const ctx = { root, version, commit, errors: [], gaps: [], notes: [], files: new Map(), runs: new Map(), channels: new Map(loadPublicConfig().channels.map((c) => [c.name, c])) }
  for (const { path, regular } of walk(root)) {
    if (GENERATED.includes(path)) continue
    if (!regular || !safePath(path) || !FOLDERS.includes(path.split('/')[0])) ctx.errors.push(`${path} : fichier inattendu (lien, ou hors de ${FOLDERS.join(', ')})`)
    else ctx.files.set(path, { sha256: sha256Of(join(root, path)), bytes: statSync(join(root, path)).size })
  }
  if (ctx.files.has('sources/source.tar')) {
    try {
      ctx.updateKeys = sourceUpdateKeys(join(root, 'sources/source.tar'))
    } catch (error) {
      ctx.updateKeys = []
      ctx.errors.push(`sources/source.tar : ${error.message}`)
    }
  }
  const releases = folders(join(root, 'releases'))
  const images = folders(join(root, 'images'))
  for (const n of PROPOSED.releases) if (!releases.includes(n)) ctx.gaps.push(`releases/${n} absent (périmètre proposé)`)
  for (const n of PROPOSED.images) if (!images.includes(n)) ctx.gaps.push(`images/${n} absent (périmètre proposé)`)
  const artifacts = [...releases.map((n) => describeRelease(ctx, n)), ...images.map((n) => describeImage(ctx, n))]
  const build_runs = describeRuns(ctx)
  const build_inputs = describeSources(ctx)
  describeDocuments(ctx)
  const under = (folder) => [...ctx.files.keys()].filter((p) => p.startsWith(`${folder}/`))
  const sbom = under('sbom')
  const crypto = under('crypto')
  if (!sbom.length) ctx.gaps.push('SBOM de cette version absentes (méthode : 19-inventaire-et-sbom.md)')
  if (!crypto.length) ctx.gaps.push('fournitures cryptographiques de cette version absentes (préparation : 04-mecanismes-cryptographiques.md)')
  return { errors: ctx.errors, content: { artifacts, build_runs, build_inputs, sbom, crypto, gaps: ctx.gaps, notes: ctx.notes, files: [...ctx.files].map(([path, f]) => ({ path, ...f })) } }
}

/** Bordereau de remise, entièrement déduit du manifeste : `verifier` le recalcule. */
export function renderSlip (m, manifestSha256) {
  const rows = m.artifacts.flatMap((a) => a.kind === 'release'
    ? a.files.map((f) => `| ${a.name} | \`${f.name}\` | \`${f.sha256}\` | ${f.signature ?? '—'} | ${a.run} |`)
    : [`| ${a.name} (registre, ${a.tag}) | \`image.tar\` | \`${a.sha256}\` | — | ${a.run ?? 'non indiqué'} |`])
  const list = (items) => (items.length ? items.map((i) => `- ${i}`).join('\n') : '- aucun')
  return `# Bordereau de remise — version ${m.version}

- Statut : ${m.status === 'candidate' ? '**candidat**' : '**essai, pas un candidat**'}
- Commit du produit : \`${m.source_commit}\`
- Commit des documents : \`${m.documents_commit}\`
- SHA-256 de \`manifeste.json\` : \`${manifestSha256}\`

Contrôle du paquet, hors ligne : \`sha256sum -c SHA256SUMS\` dans ce dossier, puis
\`node tools/release/paquet-livraison.mjs verifier <dossier> --empreinte <SHA-256 de SHA256SUMS>\`. L'empreinte de
\`SHA256SUMS\` est à recevoir **par un autre canal** que le paquet : sans elle, le contrôle prouve que le paquet est
entier, pas d'où il vient.

## Artefacts

« Signature » : ce que déclare le manifeste de construction, après la vérification faite pendant la construction.
Pour la refaire : \`paquet-livraison.mjs signatures <dossier>\`.

| Artefact | Fichier | SHA-256 | Signature | Run |
| --- | --- | --- | --- | --- |
${rows.join('\n')}

Images du registre, à désigner par leur empreinte dans la configuration :

${list(m.artifacts.filter((a) => a.kind === 'registry_image').map((a) => `${a.name} : \`${a.digest}\``))}

## Preuves et pièces absentes

${list(m.gaps)}

## À savoir

${list(m.notes)}

## Remise

À remplir sur une copie : ce fichier fait partie du paquet.

| | Nom | Date | Visa |
| --- | --- | --- | --- |
| Remis par | | | |
| Reçu et vérifié par | | | |
| Canal du paquet | | | |
| Canal de l'empreinte de \`SHA256SUMS\` | | | |
`
}

const digestOf = (text) => createHash('sha256').update(text).digest('hex')

/** Assemble le paquet dans `root` ; rend `{ manifest, sums }`, `sums` étant l'empreinte de SHA256SUMS. */
export function assemble (root, { version, commit, documents = commit, candidate = false, repo = REPO, retired = loadRetired() }) {
  if (!VERSION.test(version ?? '')) throw new PublishError('--version 1.2.3 attendue, sans « v »')
  for (const c of [commit, documents]) if (!COMMIT.test(c ?? '')) throw new PublishError(`commit complet de 40 caractères attendu, reçu ${c}`)
  assertNotRetired(version, retired)
  for (const name of [...GENERATED, 'sources', 'documents']) {
    if (existsSync(join(root, name))) throw new PublishError(`${name} existe déjà : un paquet assemblé ne se modifie pas, repartir d'un dossier neuf`)
  }
  const git = (...args) => execFileSync('git', ['-C', repo, ...args], { maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'pipe'] })
  const actual = JSON.parse(git('show', `${commit}:apps/console/package.json`)).version
  if (actual !== version) throw new PublishError(`le commit ${commit} porte la version ${actual}, pas ${version}`)
  try {
    mkdirSync(join(root, 'sources'))
    git('archive', '--format=tar', '--prefix=source/', '-o', resolve(root, 'sources/source.tar'), commit)
    inTemp((dir) => {
      git('archive', '--format=tar', '--prefix=documents/', '-o', join(dir, 'documents.tar'), documents, '--', ...DOCUMENTS)
      execFileSync('tar', ['-xf', join(dir, 'documents.tar'), '-C', root])
    })
    const { errors, content } = describe(root, { version, commit })
    if (errors.length) throw new PublishError(`paquet refusé :\n- ${errors.join('\n- ')}`)
    if (candidate && content.gaps.length) throw new PublishError(`paquet incomplet, refusé comme candidat :\n- ${content.gaps.join('\n- ')}`)
    // Mêmes noms de champs que `candidate` de 13-manifeste-evaluation.json (version, tag, source_commit, artifacts).
    const manifest = { schema: SCHEMA, status: candidate ? 'candidate' : 'trial_not_a_candidate', version, tag: `v${version}`, source_commit: commit, documents_commit: documents, ...content }
    const text = `${JSON.stringify(manifest, null, 2)}\n`
    writeFileSync(join(root, 'manifeste.json'), text)
    writeFileSync(join(root, 'BORDEREAU.md'), renderSlip(manifest, digestOf(text)))
    const sums = walk(root).map(({ path }) => `${sha256Of(join(root, path))}  ${path}\n`).join('')
    writeFileSync(join(root, 'SHA256SUMS'), sums)
    return { manifest, sums: digestOf(sums) }
  } catch (error) {
    // Rien d'à moitié assemblé : les pièces de l'opérateur restent, ce que la commande a créé part.
    for (const name of [...GENERATED, 'sources', 'documents']) rmSync(join(root, name), { recursive: true, force: true })
    throw error
  }
}

/** Écarts d'un paquet assemblé (vide s'il est entier et cohérent). `sums` : empreinte attendue de SHA256SUMS. */
export function verify (root, { sums: expected, retired = loadRetired() } = {}) {
  const errors = []
  const text = readFileSync(join(root, 'SHA256SUMS'), 'utf8')
  if (expected && digestOf(text) !== expected) errors.push(`SHA256SUMS : empreinte ${digestOf(text)}, ${expected} attendue`)
  const sums = parseSums(text)
  for (const { path, regular } of walk(root)) {
    if (path === 'SHA256SUMS') continue
    if (!sums.has(path)) errors.push(`${path} : en trop, absent de SHA256SUMS`)
    else if (!regular || sha256Of(join(root, path)) !== sums.get(path)) errors.push(`${path} : altéré`)
    sums.delete(path)
  }
  for (const path of sums.keys()) errors.push(`${path} : manquant`)
  if (errors.length) return errors
  const manifest = json(join(root, 'manifeste.json'))
  if (manifest.schema !== SCHEMA) return [`manifeste.json : schéma ${manifest.schema}, ${SCHEMA} attendu`]
  try { assertNotRetired(manifest.version, retired) } catch (error) { errors.push(error.message) }
  const { schema, status, version, tag, source_commit, documents_commit, ...content } = manifest
  const again = describe(root, { version, commit: source_commit })
  errors.push(...again.errors)
  if (JSON.stringify(again.content) !== JSON.stringify(content)) errors.push('manifeste.json : contenu différent de celui recalculé depuis les fichiers du paquet')
  if (tag !== `v${version}` || !COMMIT.test(documents_commit ?? '')) errors.push('manifeste.json : étiquette ou commit des documents invalide')
  if (!['candidate', 'trial_not_a_candidate'].includes(status) || (status === 'candidate' && again.content.gaps.length)) errors.push(`manifeste.json : statut « ${status} » injustifié`)
  if (readFileSync(join(root, 'BORDEREAU.md'), 'utf8') !== renderSlip(manifest, sha256Of(join(root, 'manifeste.json')))) errors.push('BORDEREAU.md : différent de celui déduit du manifeste')
  return errors
}

/**
 * Refait la vérification cryptographique des agents du paquet, avec les outils du poste. Le manifeste n'est lu
 * qu'une fois le paquet vérifié : un paquet incohérent est refusé avant tout appel d'outil. Rend
 * `[{ path, status, detail }]`, `status` valant `verified`, `refused`, `not_checked` (outil absent) ou `unsigned`.
 */
export function checkSignatures (root, { repo = REPO, env = process.env, retired = loadRetired() } = {}) {
  const errors = verify(root, { retired })
  if (errors.length) throw new PublishError(`paquet refusé, signatures non contrôlées :\n- ${errors.join('\n- ')}`)
  const has = (tool) => spawnSync('sh', ['-c', 'command -v "$1"', 'sh', tool], { env }).status === 0
  // Empreinte publique versionnée ; signing-cert.sha256 porte des lignes de commentaire.
  const pinned = (path) => readFileSync(join(repo, path), 'utf8').replace(/^#.*$/gm, '').replace(/[\s:]/g, '').toLowerCase()
  const run = (tool, command, args, extra = {}) => {
    if (!has(tool)) return { status: 'not_checked', detail: `${tool} absent de ce poste` }
    const r = spawnSync(command, args, { env: { ...env, ...extra }, encoding: 'utf8' })
    return { status: r.status === 0 ? 'verified' : 'refused', detail: `${r.stdout}\n${r.stderr}`.trim().split('\n').pop(), stdout: r.stdout }
  }
  const check = (file, siblings) => {
    const path = resolve(root, file.path) // absolu : jamais lu comme une option par l'outil appelé
    if (file.signature === 'none') return { status: 'unsigned', detail: 'non signé' }
    if (file.signature === 'azure') return run('osslsigncode', 'sh', [join(repo, 'build/agent-windows/verify.sh'), path])
    if (file.signature === 'release') {
      const r = run('apksigner', 'apksigner', ['verify', '--print-certs', path])
      if (r.status !== 'verified') return r
      const signers = [...r.stdout.matchAll(/^Signer #\d+ certificate SHA-256 digest: (\S+)$/gm)].map((m) => m[1].toLowerCase())
      const good = signers.length === 1 && signers[0] === pinned('build/agent-android/signing-cert.sha256')
      return { status: good ? 'verified' : 'refused', detail: `signataire ${signers.join(', ') || 'absent'}` }
    }
    if (file.signature !== 'internal') return { status: 'refused', detail: `signature « ${file.signature} » inconnue` }
    if (!file.name.endsWith('.tar.gz')) return run('rcodesign', 'sh', [join(repo, 'build/agent-macos/verify.sh'), path], { SIGNING_CERT_SHA1: pinned('build/agent-macos/signing-cert.sha1') })
    // L'archive macOS contient le binaire universel publié à côté : même empreinte, même résultat.
    // Nom strict et `--` : un paquet entier mais forgé ne doit pas glisser une option à tar.
    if (!MACOS_ARCHIVE.test(file.name)) return { status: 'refused', detail: "nom d'archive macOS invalide" }
    const inner = spawnSync('tar', ['-xzOf', path, '--', `${file.name.slice(0, -'.tar.gz'.length)}/rmm-agent`], { maxBuffer: 1 << 30 })
    const binary = siblings.find((f) => f.name === 'rmm-agent')
    if (inner.status !== 0 || !binary || digestOf(inner.stdout) !== binary.sha256) return { status: 'refused', detail: "l'archive ne contient pas le binaire publié à côté" }
    const { status, detail } = check(binary, siblings)
    return { status, detail: `contient le binaire publié à côté ; ${detail}` }
  }
  return json(join(root, 'manifeste.json')).artifacts.filter((a) => a.kind === 'release')
    .flatMap((a) => a.files.filter((f) => f.signature).map((f) => {
      const { status, detail } = check(f, a.files)
      return { path: f.path, status, detail }
    }))
}

const USAGE = `usage : paquet-livraison.mjs assembler <dossier> --version <x.y.z> --commit <sha> [--documents <sha>] [--candidat]
        paquet-livraison.mjs verifier <dossier> [--empreinte <SHA-256 de SHA256SUMS>]
        paquet-livraison.mjs signatures <dossier>`

export function parseArgs (argv) {
  const [command, root, ...rest] = argv
  const allowed = { assembler: ['--version', '--commit', '--documents'], verifier: ['--empreinte'], signatures: [] }[command]
  if (!allowed || !root || root.startsWith('--')) throw new PublishError(USAGE)
  const options = {}
  for (let i = 0; i < rest.length; i++) {
    if (command === 'assembler' && rest[i] === '--candidat') options.candidate = true
    else if (allowed.includes(rest[i]) && rest[i + 1]) options[rest[i].slice(2)] = rest[++i]
    else throw new PublishError(`option inconnue ou sans valeur : ${rest[i]}\n${USAGE}`)
  }
  if (options.empreinte && !SHA256.test(options.empreinte)) throw new PublishError('--empreinte : 64 caractères hexadécimaux attendus')
  return { command, root, options }
}

function main (argv) {
  const { command, root, options } = parseArgs(argv)
  if (command === 'assembler') {
    const { manifest, sums } = assemble(root, options)
    for (const gap of manifest.gaps) console.log(`absent : ${gap}`)
    console.log(`paquet ${manifest.version} assemblé (${manifest.status === 'candidate' ? 'candidat' : 'essai, pas un candidat'})`)
    console.log(`SHA-256 de SHA256SUMS, à transmettre par un autre canal : ${sums}`)
    return 0
  }
  if (command === 'verifier') {
    const errors = verify(root, { sums: options.empreinte })
    for (const e of errors) console.error(`✗ ${e}`)
    if (errors.length) return 1
    console.log('paquet entier et cohérent')
    if (!options.empreinte) console.log("origine NON contrôlée : comparer l'empreinte de SHA256SUMS à celle reçue par un autre canal (--empreinte)")
    return 0
  }
  const results = checkSignatures(root)
  const label = { verified: 'vérifiée', refused: 'REFUSÉE', not_checked: 'NON VÉRIFIÉE', unsigned: 'absente' }
  for (const r of results) console.log(`${label[r.status]} : ${r.path} (${r.detail})`)
  if (results.some((r) => r.status === 'refused')) return 1
  return results.some((r) => r.status === 'not_checked') ? 3 : 0
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.exitCode = main(process.argv.slice(2))
  } catch (error) {
    console.error(error instanceof PublishError ? error.message : error)
    process.exitCode = 2
  }
}
