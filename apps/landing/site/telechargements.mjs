// Téléchargements des agents et images publiques de la documentation d'auto-hébergement (issue #211).
//
// SEULE constante de configuration : l'adresse du serveur de releases, la version publiée, les identifiants
// opaques des canaux et le registre public des images. Les pages (docs-fr.mjs, docs-en.mjs) n'écrivent
// aucune de ces valeurs : elles passent par `adresseRelease()`, `V` et `IMAGES`. Un test refuse ces valeurs
// ailleurs dans site/.
//
// Source : docs/exploitation/release.md § 4.1 (canaux d'agents publics depuis 0.16.0) et § 2 (registre
// public `pulsemyit-public`). Adresse d'une release : <base>/public/r/<id du canal>/releases/<version>.
// Code source correspondant (AGPL-3.0 § 6(d), issue #257) : `DEPOT` n'est pas une seconde constante, c'est le
// dépôt déjà référencé par textes.mjs (`LIENS.code`) ; `adresseSource()`, `adresseArchive()` et
// `adresseConstruction()` en dérivent les liens du tag publié.
// Monter de version = changer `version` ici, puis régénérer (`pnpm --filter @rmm/landing pages`).

import { LIENS } from './textes.mjs'

export const RELEASES = {
  /** Serveur Sève qui publie les releases publiques des agents. */
  base: 'https://seve.pulsemyit.fr',
  /** Version publiée, sans « v » (le tag Git est `v<version>`). */
  version: '0.17.0',
  /** Identifiants opaques des canaux publics (un canal = un lot de fichiers de la release). */
  canaux: {
    'windows-x64': 'e7147b16a3c9e9ff9d6fbaf500433c43',
    'windows-arm64': '5294878da5693d7d048864d4e31c031d',
    'linux-paquets': '2750f8a24f11a5d4c14e327dfc5809e8',
    'linux-x86_64': '7d5f62f4e4d63c9ce02f6876be298088',
    'linux-aarch64': '63f16642ae2f2dd9748527b418f5fc38',
    macos: '104722416135d7777054672aeb89b17e',
    android: '808c058d99ae9b1fced7d000fd3cccb4'
  },
  /** Registre public des images du serveur (téléchargement anonyme, linux/amd64 seulement). */
  registre: 'rg.fr-par.scw.cloud/pulsemyit-public'
}

/**
 * Nouveautés de #209 et #210 : noms d'hôte libres (`RMM_CONSOLE_HOST`, `RMM_AGENTS_HOST`), `install.sh` dans le
 * dépôt de l'instance, commande d'import et variante scriptée affichées par la console, `publish-agents.mjs
 * --from-public` dans le tag. Première version qui les porte (tag v0.17.0 vérifié) et dernière qui ne les a
 * pas (instances encore à mettre à jour). Ne changent pas quand `version` monte : les phrases restent vraies.
 */
export const VERSION_NOUVEAUTES = '0.17.0'
export const VERSION_SANS_NOUVEAUTES = '0.16.0'

/** Version publiée, telle qu'affichée dans les pages (`0.17.0`) et son tag Git (`v0.17.0`). */
export const V = RELEASES.version
export const TAG = `v${RELEASES.version}`

/** Adresse publique de la page de release d'un canal (erreur si le canal n'existe pas). */
export function adresseRelease (canal, version = RELEASES.version) {
  const id = RELEASES.canaux[canal]
  if (!id) throw new Error(`canal de release inconnu : ${canal}`)
  return `${RELEASES.base}/public/r/${id}/releases/${version}`
}

/** Images de la pile (rmm-server, console, proxy) au tag publié, pour le fichier `.env`. */
export const IMAGES = {
  RMM_SERVER_IMAGE: `${RELEASES.registre}/rmm-server:${TAG}`,
  RMM_CONSOLE_IMAGE: `${RELEASES.registre}/rmm-console:${TAG}`,
  RMM_CADDY_IMAGE: `${RELEASES.registre}/rmm-caddy:${TAG}`
}

/** Dépôt public du code source (valeur unique : `LIENS.code` de textes.mjs, jamais récrite ailleurs). */
export const DEPOT = LIENS.code

/** Page du dépôt au tag de la version publiée (le source exact de ce qui est téléchargé). */
export const adresseSource = (tag = TAG) => `${DEPOT}/tree/${tag}`

/** Archive du source au tag, téléchargeable sans compte. */
export const adresseArchive = (tag = TAG) => `${DEPOT}/archive/refs/tags/${tag}.tar.gz`

/** Documents de construction des binaires, par système, dans le tag (le Dockerfile est dans `build/<dossier>`). */
const CONSTRUCTION = {
  windows: { doc: 'docs/exploitation/binaires-agent.md', build: 'build/agent-windows' },
  linux: { doc: 'docs/exploitation/agent-linux.md', build: 'build/agent-linux' },
  macos: { doc: 'docs/exploitation/agent-macos.md', build: 'build/agent-macos' },
  android: { doc: 'docs/exploitation/agent-android.md', build: 'build/agent-android' },
  serveur: { doc: 'docs/exploitation/installation.md', build: 'build/server' }
}

/** Instructions de construction (document) et dossier des Dockerfile, au tag, pour un système. */
export function adresseConstruction (systeme = 'windows', tag = TAG) {
  const c = CONSTRUCTION[systeme]
  if (!c) throw new Error(`système de construction inconnu : ${systeme}`)
  return { doc: `${DEPOT}/blob/${tag}/${c.doc}`, build: `${DEPOT}/tree/${tag}/${c.build}`, dossier: c.build, fichier: c.doc }
}
