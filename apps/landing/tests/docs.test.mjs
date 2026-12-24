// Documentation d'auto-hébergement (issue #211) : chaque page est au sitemap avec titre, description et
// JSON-LD valides ; les adresses de téléchargement viennent d'UNE constante ; les commandes documentées
// existent dans le code (docker-compose.yml, .env.example, CLI console-admin, scripts, rmm-agent install).
// node:test, sans dépendance. Les pages se génèrent avec `pnpm --filter @rmm/landing pages`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { ordinaire } from './ordinaire.mjs'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { compareSemver } from '../../../tools/release/version.mjs'
import { SITE_URL } from '../serve.mjs'
import { APRES_VERSION, STRUCTURE_DOCS } from '../site/docs-commun.mjs'
import { fileOf, page, pages } from '../site/pages.mjs'
import { adresseRelease, IMAGES, RELEASES, VERSION_NOUVEAUTES, VERSION_SANS_NOUVEAUTES } from '../site/telechargements.mjs'
import { LIENS } from '../site/textes.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const REPO = join(ROOT, '..', '..')
const LANGS = ['fr', 'en']
const read = (file) => ordinaire(readFileSync(join(ROOT, file), 'utf8'))
const docs = () => pages().filter((p) => p.doc)

/** Nœuds JSON-LD d'une page HTML (erreur si le JSON est invalide). */
function graph (html, name) {
  const blocks = [...html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)]
  assert.equal(blocks.length, 1, `${name} : un bloc JSON-LD`)
  const data = JSON.parse(blocks[0][1])
  assert.equal(data['@context'], 'https://schema.org')
  return data['@graph']
}

const hasType = (n, t) => [].concat(n['@type']).includes(t)

test('la documentation compte une page par étape de l’issue #211, en français et en anglais', () => {
  const keys = docs().map((p) => p.key)
  assert.deepEqual(keys, STRUCTURE_DOCS.map((s) => s.key))
  for (const k of ['doc', 'doc-prerequis', 'doc-installation', 'doc-admin', 'doc-appareil', 'doc-windows', 'doc-linux', 'doc-macos', 'doc-android', 'doc-masse', 'doc-maj', 'doc-sauvegarde', 'doc-depannage']) {
    assert.ok(keys.includes(k), `page ${k} absente`)
  }
  for (const p of docs()) {
    for (const l of LANGS) assert.ok(existsSync(join(ROOT, fileOf(p.key, l))), `${p.key}/${l} : fichier non généré`)
  }
})

test('chaque page doc est au sitemap avec titre, description, canonique et JSON-LD valide (TechArticle, HowTo, fil d’Ariane)', () => {
  const sitemap = read('sitemap.xml')
  const titles = new Set()
  const descriptions = new Set()
  for (const p of docs()) {
    for (const l of LANGS) {
      const name = `${p.key}/${l}`
      const c = p[l]
      assert.ok(sitemap.includes(`<loc>${'{{SITE_URL}}'}${c.path}</loc>`), `${name} absente du sitemap.xml`)
      const html = read(fileOf(p.key, l))
      assert.ok(c.title.length >= 20 && c.title.length <= 75, `${name} : titre de ${c.title.length} caractères`)
      assert.ok(c.description.length >= 80 && c.description.length <= 200, `${name} : description de ${c.description.length} caractères`)
      assert.ok(!titles.has(c.title) && !descriptions.has(c.description), `${name} : titre ou description en double`)
      titles.add(c.title)
      descriptions.add(c.description)
      assert.ok(html.includes(`<title>${c.title.replace(/&/g, '&amp;')}</title>`), `${name} : balise title`)
      assert.ok(html.includes(`<link rel="canonical" href="{{SITE_URL}}${c.path}">`), `${name} : canonique`)
      const nodes = graph(html, name)
      const article = nodes.find((n) => hasType(n, 'TechArticle'))
      assert.ok(article, `${name} : TechArticle`)
      assert.equal(article.url, `{{SITE_URL}}${c.path}`)
      assert.equal(article.inLanguage, l)
      assert.equal(article.headline, c.title)
      assert.match(article.datePublished, /^\d{4}-\d{2}-\d{2}$/)
      const crumbs = nodes.find((n) => hasType(n, 'WebPage')).breadcrumb.itemListElement
      assert.equal(crumbs.at(-1).item, `{{SITE_URL}}${c.path}`, `${name} : fil d’Ariane`)
      assert.ok(crumbs.length >= 2 && crumbs.some((it) => it.item === `{{SITE_URL}}${page('doc')[l].path}`), `${name} : fil d’Ariane jusqu’à la documentation`)
      const howto = nodes.find((n) => hasType(n, 'HowTo'))
      const visibles = [...html.matchAll(/<li id="etape-(\d+)"><h3>/g)].map((m) => Number(m[1]))
      if (p.howto) {
        assert.ok(howto, `${name} : HowTo`)
        assert.ok(howto.step.length >= 3, `${name} : au moins trois étapes`)
        assert.deepEqual(visibles, howto.step.map((s) => s.position), `${name} : étapes visibles et HowTo identiques`)
        for (const s of howto.step) {
          assert.equal(s['@type'], 'HowToStep')
          assert.ok(s.name.length > 3 && s.text.length > 20, `${name} : étape ${s.position} vide`)
          assert.ok(html.includes(`id="etape-${s.position}"`), `${name} : ancre de l’étape ${s.position}`)
        }
      } else {
        assert.ok(!howto, `${name} : HowTo sur une page non procédurale`)
        assert.deepEqual(visibles, [], `${name} : étapes numérotées sans HowTo`)
      }
    }
  }
})

test('chaque page doc mène à la suivante, et la page Dépannage est une FAQPage', () => {
  for (const s of STRUCTURE_DOCS) {
    for (const l of LANGS) {
      const html = read(fileOf(s.key, l))
      if (s.suite) assert.ok(html.includes(`href="${page(s.suite)[l].path}"`), `${s.key}/${l} : lien vers ${s.suite}`)
    }
  }
  for (const l of LANGS) {
    const nodes = graph(read(fileOf('doc-depannage', l)), `doc-depannage/${l}`)
    assert.ok(nodes.some((n) => hasType(n, 'FAQPage')), `doc-depannage/${l} : FAQPage`)
  }
})

test('adresses de téléchargement : une seule constante, jamais répétée dans les pages ni les contenus', () => {
  const base = RELEASES.base
  const ids = Object.values(RELEASES.canaux)
  assert.equal(ids.length, 7)
  for (const id of ids) assert.match(id, /^[0-9a-f]{32}$/)
  // les sources du site ne contiennent ni l'adresse du serveur de releases, ni un identifiant de canal
  // ni le registre public (hors telechargements.mjs)
  const hote = new URL(base).host
  for (const f of readdirSync(join(ROOT, 'site')).filter((n) => n.endsWith('.mjs') && n !== 'telechargements.mjs')) {
    const src = read(`site/${f}`)
    assert.ok(!src.includes(hote), `site/${f} : adresse du serveur de releases écrite en dur`)
    assert.ok(!src.includes(RELEASES.registre), `site/${f} : registre public écrit en dur`)
    for (const id of ids) assert.ok(!src.includes(id), `site/${f} : identifiant de canal écrit en dur`)
  }
  // les pages générées : chaque lien de release est exactement `<base>/public/r/<id>/releases/<version>`
  const attendues = new Set(Object.keys(RELEASES.canaux).map((c) => adresseRelease(c)))
  const vues = new Set()
  for (const p of docs()) {
    for (const l of LANGS) {
      const html = read(fileOf(p.key, l))
      for (const [, href] of html.matchAll(new RegExp(`href="(${base.replace(/[.]/g, '\\.')}[^"]*)"`, 'g'))) {
        assert.ok(attendues.has(href), `${p.key}/${l} : lien de téléchargement inattendu ${href}`)
        vues.add(href)
      }
    }
  }
  assert.equal(vues.size, attendues.size, 'les sept canaux sont liés depuis la documentation')
  // les pages ne désignent que les versions de la configuration
  for (const l of LANGS) {
    const hub = read(fileOf('doc', l))
    assert.ok(hub.includes(RELEASES.serveur) && hub.includes(`v${RELEASES.serveur}`) && hub.includes(RELEASES.agents), `doc/${l} : versions publiées`)
  }
  assert.equal(IMAGES.RMM_SERVER_IMAGE, `${RELEASES.registre}/rmm-server:v${RELEASES.serveur}`)
})

test('deux versions (#383) : le serveur suit le produit, les agents ne le dépassent jamais', () => {
  assert.equal(RELEASES.serveur, JSON.parse(lire('apps/console/package.json')).version)
  assert.match(RELEASES.agents, /^\d+\.\d+\.\d+$/)
  assert.ok(compareSemver(RELEASES.agents, RELEASES.serveur) <= 0, 'la passerelle refuse un agent plus récent qu’elle')
  for (const l of LANGS) {
    const installation = read(fileOf('doc-installation', l))
    assert.ok(installation.includes(`git checkout v${RELEASES.serveur}`), `${l} : tag du serveur`)
    assert.doesNotMatch(installation, /(dernière version publiée|latest published version)\s*\(/, `${l} : numéro à côté de « dernière version publiée »`)
    assert.ok(read(fileOf('doc-maj', l)).includes(`--from-public --version ${RELEASES.agents} `), `${l} : import figé sur la version des agents`)
  }
})

test('l’installation du site : LIENS.installation mène à la page, depuis l’accueil, Hébergement et Open source', () => {
  assert.equal(LIENS.installation, page('doc-installation').fr.path)
  assert.equal(LIENS.installationEn, page('doc-installation').en.path)
  for (const l of LANGS) {
    const hub = page('doc')[l].path
    const accueil = read(l === 'fr' ? 'index.html' : 'en/index.html')
    assert.ok(accueil.includes(`href="${hub}"`), `accueil/${l} : lien vers la documentation`)
    for (const k of ['hebergement', 'open-source']) assert.ok(read(fileOf(k, l)).includes(`href="${hub}"`), `${k}/${l} : lien vers la documentation`)
    assert.ok(read(fileOf('hebergement', l)).includes(`href="${page('doc-installation')[l].path}"`), `hebergement/${l} : lien vers l’installation`)
    assert.ok(read(fileOf('plan', l)).includes(`href="${hub}"`), `plan/${l} : documentation au plan du site`)
    // le pied de chaque page mène à la documentation
    assert.ok(/<footer id="contact">[\s\S]*?<\/footer>/.exec(read(fileOf('msp', l)))[0].includes(`href="${hub}"`), `pied/${l}`)
  }
})

test('llms.txt et llms-full.txt reprennent la documentation, blocs de code compris', () => {
  const txt = read('llms.txt')
  const full = read('llms-full.txt')
  assert.match(txt, /## Documentation d'auto-hébergement/)
  for (const p of docs()) {
    for (const l of LANGS) {
      assert.ok(txt.includes(`](${'{{SITE_URL}}'}${p[l].path})`), `${p.key}/${l} absente de llms.txt`)
      assert.ok(full.includes(`URL: {{SITE_URL}}${p[l].path}\n`), `${p.key}/${l} absente de llms-full.txt`)
    }
  }
  assert.ok(full.includes('```\ncd /opt/rmm/deploy/compose'), 'bloc de code clôturé dans llms-full.txt')
  assert.ok(!full.includes('<pre'), 'balise pre restée dans llms-full.txt')
  assert.ok(txt.includes(`](${'{{SITE_URL}}'}${LIENS.installation})`), 'llms.txt : installation pas à pas')
})

test('les pages doc sont servies en 200 avec leur canonique absolue', async () => {
  const { landingServer } = await import('../serve.mjs')
  const server = landingServer(ROOT, { site: 'https://preprod.example.org' })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  try {
    const base = `http://127.0.0.1:${server.address().port}`
    for (const p of docs()) {
      for (const l of LANGS) {
        const response = await fetch(base + p[l].path)
        const html = await response.text()
        assert.equal(response.status, 200, `${p[l].path} : ${response.status}`)
        assert.ok(html.includes(`<link rel="canonical" href="https://preprod.example.org${p[l].path}">`), `${p[l].path} : canonique`)
        assert.ok(!html.includes('{{SITE_URL}}'), `${p[l].path} : jeton non remplacé`)
      }
    }
  } finally {
    await new Promise((resolve) => server.close(resolve))
  }
  assert.ok(SITE_URL.startsWith('https://'))
})

// ---------- Contenu vérifié contre le code ----------

const lire = (chemin) => readFileSync(join(REPO, chemin), 'utf8')
/** Texte des blocs de code et du code en ligne de toutes les pages doc (français par défaut). */
function codes (lang = 'fr') {
  return docs().flatMap((p) => {
    const html = read(fileOf(p.key, lang))
    return [...html.matchAll(/<code>([\s\S]*?)<\/code>/g)].map((m) => m[1].replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&'))
  })
}

test('chaque sous-commande et option de console-admin documentée existe dans la CLI', () => {
  const cli = lire('apps/console/server/lib/cli/main.ts')
  const texte = codes().join('\n')
  const sousCommandes = new Set([...texte.matchAll(/(?:\$CLI|console-admin) (bootstrap|(?:admin|org|group|enrollment|ip-allowlist) [a-z-]+)/g)].map((m) => m[1]))
  assert.ok(sousCommandes.size >= 6, `${sousCommandes.size} sous-commandes repérées`)
  for (const cmd of sousCommandes) assert.ok(cli.includes(`  ${cmd}`), `console-admin ${cmd} absente de la CLI`)
  for (const option of ['--org', '--group', '--label', '--valid-days', '--max-uses', '--output', '--reason', '--consent', '--cidr', '--expires-days', '--email', '--name', '--owner', '--role', '--generate-password', '--config', '--id']) {
    assert.ok(cli.includes(option), `option ${option} absente de la CLI console-admin`)
  }
  for (const l of LANGS) {
    const ouvertes = codes(l).join('\n').match(/--(?:password|token)\b(?!-)/g)
    assert.equal(ouvertes, null, `${l} : aucun secret en argument dans les commandes documentées`)
  }
})

test('services, variables, scripts et fichiers cités existent dans deploy/compose et deploy/backup', () => {
  const compose = lire('deploy/compose/docker-compose.yml')
  for (const service of ['db:', 'rmm-server:', 'console-migrate:', 'console:', 'console-admin:', 'caddy:']) {
    assert.ok(new RegExp(`^  ${service}`, 'm').test(compose), `service ${service} absent de docker-compose.yml`)
  }
  const env = lire('deploy/compose/.env.example')
  for (const variable of ['RMM_DOMAIN', 'RMM_CONSOLE_ALLOWED_CIDRS', 'RMM_SERVER_IMAGE', 'RMM_CONSOLE_IMAGE', 'RMM_CADDY_IMAGE', 'RMM_HTTP_PORT', 'RMM_HTTPS_PORT', 'SMTP_HOST']) {
    assert.ok(env.includes(variable), `${variable} absente de .env.example`)
  }
  for (const [variable, valeur] of Object.entries(IMAGES)) assert.ok(env.includes(`#${variable}=${RELEASES.registre}/`), `${variable} : registre public absent de .env.example (${valeur})`)
  for (const fichier of ['generate-secrets.sh', 'amorcage.example.yml', 'docker-compose.ipv4.yml']) assert.ok(existsSync(join(REPO, 'deploy/compose', fichier)), `${fichier} absent`)
  for (const script of ['sauvegarder.sh', 'verifier.sh', 'restaurer.sh']) assert.ok(existsSync(join(REPO, 'deploy/backup', script)), `${script} absent`)
  const sauvegarder = lire('deploy/backup/sauvegarder.sh')
  for (const option of ['--destination', '--destinataires', '--destinataires-materiel', '--cle-signature', '--conserver']) assert.ok(sauvegarder.includes(option), `sauvegarder.sh : ${option}`)
  const restaurer = lire('deploy/backup/restaurer.sh')
  for (const option of ['--identite', '--identite-materiel', '--cle-publique-signature']) assert.ok(restaurer.includes(option), `restaurer.sh : ${option}`)
  const verifier = lire('deploy/backup/verifier.sh')
  for (const option of ['--identite', '--cle-publique-signature']) assert.ok(verifier.includes(option), `verifier.sh : ${option}`)
  assert.ok(lire('deploy/compose/amorcage.example.yml').includes('from: stdin'))
})

test('déploiement en masse : fichier de jeton et variante scriptée conformes à la console', () => {
  const SDDL = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)'
  const commandes = lire('apps/console/app/utils/install-command.ts')
  for (const chemin of ['C:\\\\Program Files\\\\rmm-enrollment\\\\token', '/etc/rmm-enrollment.token', SDDL]) assert.ok(commandes.includes(chemin), `install-command.ts : ${chemin}`)
  for (const l of LANGS) {
    const texte = codes(l).join('\n')
    for (const cmd of ["'C:\\Program Files\\rmm-enrollment'", '/etc/rmm-enrollment.token', SDDL, 'umask 077; set -C', 'mktemp -d /private/tmp/rmm-install.XXXXXXXXXX', 'Get-FileHash -LiteralPath', 'fr.aidalinfo.rmm-agent.plist']) {
      assert.ok(texte.includes(cmd), `${l} : ${cmd} documenté`)
    }
  }
  // Issue #299 : aucun chemin prévisible dans un dossier où un compte standard peut créer.
  const guide = lire('docs/exploitation/deploiement-en-masse.md').match(/```[a-z]+\n[\s\S]*?```/g).join('\n')
  for (const [nom, texte] of [...LANGS.map((l) => [l, codes(l).join('\n')]), ['guide', guide]]) {
    for (const interdit of [/ProgramData\\rmm-enrollment/, /\$env:TEMP/, /\/tmp\/rmm-agent/]) assert.ok(!interdit.test(texte), `${nom} : ${interdit}`)
  }
  assert.ok(guide.includes(SDDL), 'guide : dossier créé fermé')
  // Issue #372 : un script lancé en SYSTEM (Intune, PDQ, SCCM) a un dépôt du jeton sans saisie.
  for (const [nom, blocs] of [...LANGS.map((l) => [l, codes(l)]), ['guide', lire('docs/exploitation/deploiement-en-masse.md').match(/```[a-z]+\n[\s\S]*?```/g)]]) {
    const sansSaisie = blocs.filter((b) => b.includes('CreateDirectory') && b.includes("\\rmm$\\rmm-token.txt')).Trim()"))
    assert.ok(sansSaisie.length > 0, `${nom} : dépôt du jeton depuis un partage`)
    for (const b of sansSaisie) assert.ok(!b.includes('Read-Host') && b.includes(SDDL), `${nom} : sans saisie, dossier fermé`)
  }
  for (const saisie of ['Read-Host', 'read -rs']) assert.ok(guide.includes(saisie), `guide : jeton saisi par ${saisie}`)
  assert.ok(lire('docs/exploitation/agent-macos.md').includes('fr.aidalinfo.rmm-agent.plist'), 'démon launchd de l’agent macOS')
})

test('rmm-agent install : options documentées présentes dans les agents Windows, Linux et macOS, jeton jamais en argument', () => {
  for (const f of ['crates/agent-linux/src/install.rs', 'crates/agent-macos/src/install.rs', 'crates/agent-windows/src/install/mod.rs']) {
    const src = lire(f)
    for (const option of ['--server-url', '--pin', '--enrollment-token-file']) assert.ok(src.includes(option), `${f} : ${option}`)
  }
  assert.ok(lire('crates/agent-linux/src/install.rs').includes('"--purge"') || lire('crates/agent-linux/src/install.rs').includes('--purge'))
  assert.ok(existsSync(join(REPO, 'build/agent-macos/install.sh')), 'install.sh de l’archive macOS')
  assert.ok(lire('build/agent-linux/rmm-agent.service').includes('rmm-agent') && existsSync(join(REPO, 'build/agent-linux/nfpm.yaml')))
})

test('install.sh : sous-commandes et options documentées existent dans le script, mot de passe jamais en argument', () => {
  const script = lire('deploy/install.sh')
  for (const option of ['--domain', '--console-host', '--agents-host', '--admin-email', '--admin-name', '--organisation', '--admin-password-file', '--version', '--dir', '--yes', '--construire', '--sans-sauvegarde']) {
    assert.ok(script.includes(option), `install.sh : ${option} absente`)
  }
  for (const mot of ['check', 'update', 'jeton-interne-postes', 'mot-de-passe-admin', 'MIN_DOCKER_MAJOR=27', 'RMM_BACKUP_DIR']) assert.ok(script.includes(mot), `install.sh : ${mot} absent`)
  for (const l of LANGS) {
    const texte = codes(l).join('\n')
    for (const cmd of ['sh install.sh --domain', 'sh install.sh check', 'install.sh update --version', '--sans-sauvegarde', 'RMM_BACKUP_SIGNING_KEY=']) {
      assert.ok(texte.includes(cmd), `${l} : ${cmd} documenté`)
    }
    assert.ok(!/install\.sh[^\n]*--(password|admin-password)\b(?!-)/.test(texte), `${l} : aucun mot de passe en argument`)
  }
  // la sauvegarde faite par update lit ces variables (deploy/backup/sauvegarder.sh)
  const sauvegarder = lire('deploy/backup/sauvegarder.sh')
  for (const v of ['RMM_BACKUP_RECIPIENTS', 'RMM_BACKUP_KEYS_RECIPIENTS', 'RMM_BACKUP_SIGNING_KEY']) assert.ok(sauvegarder.includes(v), `sauvegarder.sh : ${v}`)
})

test('noms d’hôte libres : documentés dans les deux langues avec la version qui les apporte, et lus par le déploiement', () => {
  // le déploiement de main les lit ; install.sh refuse les options sur une version qui ne les lit pas
  assert.ok(lire('deploy/compose/docker-compose.yml').includes('RMM_CONSOLE_HOST:-'), 'docker-compose.yml : RMM_CONSOLE_HOST')
  assert.ok(lire('deploy/compose/docker-compose.yml').includes('RMM_AGENTS_HOST:-'), 'docker-compose.yml : RMM_AGENTS_HOST')
  const env = lire('deploy/compose/.env.example')
  for (const v of ['RMM_CONSOLE_HOST', 'RMM_AGENTS_HOST']) assert.ok(env.includes(v), `.env.example : ${v}`)
  const script = lire('deploy/install.sh')
  assert.ok(script.includes('supports_free_hostnames') && script.includes('ne lit pas RMM_CONSOLE_HOST'), 'install.sh refuse les noms libres sur une version ancienne')
  const num = (v) => v.split('.').map(Number)
  const avant = (a, b) => { const [x, y] = [num(a), num(b)]; return x[0] < y[0] || (x[0] === y[0] && (x[1] < y[1] || (x[1] === y[1] && x[2] < y[2]))) }
  for (const v of [VERSION_NOUVEAUTES, VERSION_SANS_NOUVEAUTES]) assert.match(v, /^\d+\.\d+\.\d+$/)
  assert.ok(avant(VERSION_SANS_NOUVEAUTES, VERSION_NOUVEAUTES), 'la version sans les nouveautés précède celle qui les apporte')
  for (const v of [RELEASES.serveur, RELEASES.agents]) assert.ok(!avant(v, VERSION_NOUVEAUTES), 'les versions documentées portent les nouveautés qu’elles décrivent')
  for (const l of LANGS) {
    assert.ok(APRES_VERSION[l].includes(`v${VERSION_NOUVEAUTES}`), `${l} : mention de version`)
    for (const k of ['doc-prerequis', 'doc-installation', 'doc-appareil', 'doc-masse', 'doc-maj', 'doc-depannage']) {
      const html = read(fileOf(k, l))
      assert.ok(html.includes(APRES_VERSION[l]), `${k}/${l} : « ${APRES_VERSION[l]} » absent`)
    }
    for (const k of ['doc-prerequis', 'doc-installation']) {
      const html = read(fileOf(k, l))
      for (const v of ['RMM_CONSOLE_HOST', 'RMM_AGENTS_HOST', '--console-host', '--agents-host']) assert.ok(html.includes(v), `${k}/${l} : ${v}`)
    }
  }
})

test('l’import des agents documenté existe (publish-agents --from-public) et ses canaux sont ceux de public-releases.json', () => {
  const publier = lire('tools/release/publish-agents.mjs')
  for (const option of ['--from-public', '--api', '--version', '--dry-run']) assert.ok(publier.includes(option), `publish-agents.mjs : ${option}`)
  for (const l of LANGS) {
    const texte = codes(l).join('\n')
    for (const cmd of ['publish-agents.mjs --from-public', 'tools/recette/api.sh login', 'tools/recette/api.sh token', 'RMM_PASSWORD_FILE=', 'git clone']) {
      assert.ok(texte.includes(cmd), `${l} : ${cmd} documenté`)
    }
  }
  // le jeton d'API : api.sh login (mot de passe dans un fichier 0600) puis token
  const api = lire('tools/recette/api.sh')
  for (const mot of ['login', 'token', 'RMM_PASSWORD_FILE', 'RMM_BASE_URL']) assert.ok(api.includes(mot), `api.sh : ${mot}`)
  assert.ok(publier.includes('--public-url'), 'publish-agents.mjs : --public-url')
  const config = JSON.parse(lire('tools/release/public-releases.json'))
  assert.equal(`${RELEASES.base}/public/r`, config.baseUrl, 'serveur de releases : même adresse que public-releases.json')
  const du_depot = Object.values(config.channels).map((canal) => canal.id).sort()
  assert.deepEqual(Object.values(RELEASES.canaux).sort(), du_depot, 'mêmes identifiants de canaux que tools/release/public-releases.json')
})
