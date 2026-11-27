// Extrait le système de fichiers d'une image OCI (archive rendue par seve/docker-build) dans un
// répertoire : l'étape finale du Dockerfile ne contient que les binaires et manifest.json.
//
// Usage : node build/agent-windows/extract-oci.mjs <archive OCI | répertoire OCI> <destination>
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [image, destination] = process.argv.slice(2)
if (!image || !destination) {
  console.error('usage : extract-oci.mjs <archive OCI> <destination>')
  process.exit(2)
}

let layout = image
if (!statSync(image).isDirectory()) {
  layout = mkdtempSync(join(tmpdir(), 'oci-'))
  execFileSync('tar', ['-xf', image, '-C', layout], { stdio: 'inherit' })
}
console.log(`disposition OCI : ${readdirSync(layout).join(', ')}`)

const blob = (digest) => join(layout, 'blobs', ...digest.split(':'))
const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'))

// index.json -> (index imbriqué éventuel, ex. multi-plateforme) -> manifeste d'image.
let node = readJson(join(layout, 'index.json'))
for (let depth = 0; node.manifests && depth < 4; depth += 1) {
  const candidates = node.manifests.filter(
    (m) => !m.platform || (m.platform.os === 'linux' && m.platform.architecture === 'amd64'),
  )
  const chosen = candidates[0] ?? node.manifests[0]
  console.log(`descripteur ${chosen.mediaType} ${chosen.digest}`)
  node = readJson(blob(chosen.digest))
}
if (!Array.isArray(node.layers)) {
  console.error('manifeste d\'image sans couches')
  process.exit(1)
}

mkdirSync(destination, { recursive: true })
for (const layer of node.layers) {
  const path = blob(layer.digest)
  if (!existsSync(path)) {
    console.error(`couche absente : ${layer.digest}`)
    process.exit(1)
  }
  console.log(`couche ${layer.mediaType} ${layer.digest} (${layer.size} octets)`)
  // GNU tar détecte seul la compression (gzip, zstd).
  execFileSync('tar', ['-xf', path, '-C', destination], { stdio: 'inherit' })
}
execFileSync('find', [destination, '-type', 'f', '-exec', 'ls', '-l', '{}', ';'], { stdio: 'inherit' })
