// Prépare une image construite par seve/docker-build (disposition OCI, archive ou répertoire) pour
// `docker load` : nom de l'image posé en annotation de l'index (io.containerd.image.name,
// org.opencontainers.image.ref.name), puis archive tar. Affiche la plateforme, le digest du manifeste,
// la taille et le SHA-256 de l'archive, et les ajoute à <sortie>.json.
//
// Usage : node deploy/images/package-oci.mjs <image OCI> <archive.tar> <nom:tag>
//   ex.   node deploy/images/package-oci.mjs "$IMAGE" dist/rmm-server-linux-amd64.tar rmm-server:1a2b3c4d5e6f
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { cpSync, mkdirSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

const [image, output, name] = process.argv.slice(2)
if (!image || !output || !name || !name.includes(':')) {
  console.error('usage : package-oci.mjs <image OCI> <archive.tar> <nom:tag>')
  process.exit(2)
}

const layout = mkdtempSync(join(tmpdir(), 'oci-'))
if (statSync(image).isDirectory()) cpSync(image, layout, { recursive: true })
else execFileSync('tar', ['-xf', image, '-C', layout], { stdio: 'inherit' })

const blob = (digest) => join(layout, 'blobs', ...digest.split(':'))
const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'))
const indexPath = join(layout, 'index.json')
const index = readJson(indexPath)
if (!Array.isArray(index.manifests) || index.manifests.length === 0) {
  console.error('index.json sans manifeste')
  process.exit(1)
}

// Plateformes réelles (hors attestations « unknown/unknown ») atteintes depuis l'index.
const platforms = []
const walk = (descriptor, depth) => {
  const node = readJson(blob(descriptor.digest))
  if (Array.isArray(node.manifests) && depth < 4) {
    for (const child of node.manifests) walk(child, depth + 1)
    return
  }
  if (!Array.isArray(node.layers)) return
  const config = readJson(blob(node.config.digest))
  if (!config.os || config.os === 'unknown') return
  const size = node.layers.reduce((total, layer) => total + layer.size, 0)
  platforms.push({ platform: `${config.os}/${config.architecture}`, manifest: descriptor.digest, layersBytes: size })
}
for (const descriptor of index.manifests) walk(descriptor, 0)
if (platforms.length === 0) {
  console.error('aucune image de plateforme réelle dans l\'archive')
  process.exit(1)
}

const [repository, tag] = name.split(/:(?=[^:]+$)/)
const fullName = repository.includes('/') ? `${repository}:${tag}` : `docker.io/library/${repository}:${tag}`
for (const descriptor of index.manifests) {
  descriptor.annotations = {
    ...descriptor.annotations,
    'io.containerd.image.name': fullName,
    'org.opencontainers.image.ref.name': tag,
  }
}
writeFileSync(indexPath, JSON.stringify(index))

mkdirSync(dirname(output), { recursive: true })
execFileSync('tar', ['-cf', output, '-C', layout, '.'], { stdio: 'inherit' })
const bytes = readFileSync(output)
const result = {
  name,
  archive: output.split('/').pop(),
  archiveBytes: bytes.length,
  archiveSha256: createHash('sha256').update(bytes).digest('hex'),
  index: index.manifests.map((m) => m.digest),
  platforms,
}
writeFileSync(`${output}.json`, `${JSON.stringify(result, null, 2)}\n`)
console.log(JSON.stringify(result, null, 2))
