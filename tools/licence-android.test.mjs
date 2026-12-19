// Licence AGPL et notices dans l'agent Android (issue #257) : job `audit` de .seve/workflows/checks.yml.
// Contrôle statique : l'APK (voie serveur) et l'AAB (voie Google Play) embarquent les cinq fichiers
// assets/licences/ fournis par LICENSES_DIR, l'application les affiche (LicenceActivity, déclarée au
// manifeste des deux voies, chaînes FR et EN), et build/agent-android/package.sh échoue si l'un manque
// ou si LICENSE diffère de celui du dépôt. La construction réelle ne tourne qu'à la demande et au tag.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const lire = (chemin) => readFileSync(chemin, 'utf8')
const FICHIERS = ['LICENSE', 'NOTICE', 'COPYRIGHT.txt', 'SOURCE.txt', 'THIRD-PARTY-NOTICES.txt']
const CLES = ['licence_link', 'licence_title', 'licence_warranty', 'licence_source_title', 'licence_open_source',
  'licence_text_title', 'licence_notice_title', 'licence_third_party_title', 'licence_no_browser', 'licence_unreadable']

const build = lire('android/build.sh')
const paquet = lire('build/agent-android/package.sh')
const manifeste = lire('android/AndroidManifest.xml')
const activite = lire('android/src/fr/pulsemyit/rmm/LicenceActivity.java')

test('le manifeste déclare LicenceActivity, hors des blocs réservés à la voie serveur', () => {
  assert.match(manifeste, /<activity\s+android:name="\.LicenceActivity"\s+android:exported="false"\s*\/>/)
  const bloc = /<!-- distribution-serveur -->[\s\S]*?<!-- \/distribution-serveur -->/g
  for (const b of manifeste.match(bloc) ?? []) assert.ok(!b.includes('LicenceActivity'), 'absente de la voie Google Play')
})

test('build.sh exige LICENSES_DIR et copie les cinq fichiers dans l APK et dans l AAB', () => {
  assert.match(build, /: "\$\{LICENSES_DIR:\?\}"/)
  assert.match(build, /^#\s+LICENSES_DIR\s/m, 'variable documentée en tête')
  for (const f of FICHIERS) assert.ok(build.includes(f), `${f} cité dans build.sh`)
  assert.match(build, /zip -q -r -X "\$out\/app\.apk" lib assets/, 'APK : assets/licences')
  assert.match(build, /cp -R "\$out\/stage\/assets" "\$out\/base\/assets"/, 'AAB : base/assets/licences')
})

test('package.sh transmet LICENSES_DIR aux deux voies et contrôle APK, AAB et APK universel', () => {
  assert.equal((paquet.match(/LICENSES_DIR="\$LICENSES_DIR"/g) ?? []).length, 2, 'serveur et play')
  for (const f of FICHIERS) assert.ok(paquet.includes(f), `${f} cité dans package.sh`)
  assert.match(paquet, /check_licences APK "\$apk" assets/)
  assert.match(paquet, /check_licences AAB "\$aab" base\/assets/)
  assert.match(paquet, /check_licences "APK universel de l'AAB" "\$work\/universal\/universal\.apk" assets/)
  assert.match(paquet, /unzip -p "\$2" "\$3\/licences\/LICENSE"/)
  assert.match(paquet, /cmp -s "\$work\/licence-extraite" "\$repo_license"/)
})

test('chaînes FR et EN de l écran de licence, et accès depuis l accueil', () => {
  for (const dir of ['values', 'values-en']) {
    const xml = lire(`android/res/${dir}/strings.xml`)
    for (const k of CLES) assert.match(xml, new RegExp(`<string name="${k}">`), `${dir} : ${k}`)
  }
  assert.match(lire('android/src/fr/pulsemyit/rmm/MainActivity.java'), /new Intent\(this, LicenceActivity\.class\)/)
})

test('LicenceActivity lit les assets, sans texte de licence ni lien en dur', () => {
  assert.match(activite, /getAssets\(\)\.open\(DIR \+ name\)/)
  for (const f of FICHIERS) assert.ok(activite.includes(f), `${f} lu par l'écran`)
  assert.ok(!/https?:\/\/(?!\")/.test(activite.replace(/"https?:\/\/"/g, '').replace(/"http:\/\/"/g, '')),
    'aucun lien en dur')
  assert.ok(!activite.includes('GNU AFFERO'), 'texte de la licence lu depuis les assets')
})
