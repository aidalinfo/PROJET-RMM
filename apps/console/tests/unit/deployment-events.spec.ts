// Journal d'un déploiement traduit par code : chaque gabarit du serveur (crates/server-core/src/repo/
// deployments.rs, maintenance.rs ; crates/server-tasks/src/scheduler.rs ; crates/server-core/src/hub.rs)
// est rendu en français et en anglais avec ses valeurs ; un texte ou un code inconnu reste lisible,
// jamais une clé de traduction brute.
import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'

import { describeDeploymentEvent, type Translate, translateReason } from '../../app/utils/deployment-events'
import { DEPLOYMENT_EVENT_KINDS } from '../../app/utils/packages'
import en from '../../i18n/locales/en.json'
import fr from '../../i18n/locales/fr.json'

function translator(locale: 'fr' | 'en') {
  const missing: string[] = []
  const i18n = createI18n({
    legacy: false,
    locale,
    fallbackLocale: false,
    messages: { fr, en },
    missingWarn: false,
    fallbackWarn: false,
    missing: (_l, key) => {
      missing.push(key)
      return key
    },
  })
  const t: Translate = (key, params) => i18n.global.t(key, params ?? {})
  return { t, missing }
}

const ev = (kind: string, message: string) => ({ kind, message })

describe('journal d’un déploiement', () => {
  // Messages exacts produits par le serveur, et leur rendu attendu.
  const cases: [string, string, string, string][] = [
    ['created', '4 machine(s) visée(s)', '4 appareils visés', '4 devices targeted'],
    ['created', '5 machine(s) visée(s), dont 2 non applicable(s) (système incompatible)', '5 appareils visés · Non applicables (système incompatible) : 2', '5 devices targeted · Not applicable (incompatible system): 2'],
    ['dispatched', 'ordre envoyé (tentative 2)', 'Ordre envoyé à l’agent (tentative 2)', 'Order sent to the agent (attempt 2)'],
    ['succeeded', 'installation réussie (code 0)', 'Installation réussie (code 0)', 'Installation succeeded (code 0)'],
    ['succeeded', 'installation réussie', 'Installation réussie', 'Installation succeeded'],
    ['succeeded', 'installation réussie, redémarrage requis (code 3010)', 'Installation réussie, redémarrage requis (code 3010)', 'Installation succeeded, restart required (code 3010)'],
    ['failed', 'échec (code 1603) : code de retour non reconnu comme un succès', 'Installation en échec (code 1603) : code de retour non reconnu comme un succès', 'Installation failed (code 1603): code de retour non reconnu comme un succès'],
    ['failed', "échec : aucun résultat de l'agent dans le délai", 'Installation en échec : aucun résultat de l’agent dans le délai', 'Installation failed: no result from the agent in time'],
    ['failed', "échec : correctifs jamais relevés sur cette machine : rien n'a été installé, rafraîchissez ses correctifs puis relancez", 'Installation en échec : appareil jamais interrogé sur ses correctifs : rien n’a été installé. Ouvrez son onglet Correctifs, cliquez sur Rafraîchir, puis relancez le déploiement', 'Installation failed: the device was never queried for updates: nothing was installed. Open its Updates tab, click Refresh, then retry the deployment'],
    ['failed', 'échec : sans motif', 'Installation en échec : sans motif', 'Installation failed: no reason given'],
    ['failed', "échec : refus de l'agent (Unsupported) : installation de paquets : non pris en charge par cet agent", 'Installation en échec : refus de l’agent (non pris en charge par cet agent) : installation de paquets : non pris en charge par cet agent', 'Installation failed: refused by the agent (not supported by this agent): installation de paquets : non pris en charge par cet agent'],
    ['failed', 'échec : dépôt des binaires non joignable par les agents (RMM_PACKAGES_PUBLIC_URL absente)', 'Installation en échec : dépôt des binaires non joignable par les agents (RMM_PACKAGES_PUBLIC_URL non configurée sur le serveur)', 'Installation failed: binary repository unreachable by agents (RMM_PACKAGES_PUBLIC_URL not set on the server)'],
    ['failed_retry', 'échec (code 1618) : une autre installation est en cours — nouvelle tentative (1/3)', 'Installation en échec (code 1618) : une autre installation est en cours. Nouvelle tentative (1/3)', 'Installation failed (code 1618): une autre installation est en cours. Retrying (1/3)'],
    ['send_failed', 'machine hors ligne', 'Ordre non remis à l’agent : appareil hors ligne', 'Order not delivered to the agent: device offline'],
    ['send_failed', 'machine hors ligne ; déploiement annulé : machine close', 'Ordre non remis à l’agent : appareil hors ligne. Le déploiement ayant été annulé, l’installation sur cet appareil est close.', 'Order not delivered to the agent: device offline. The deployment was cancelled, so the installation on this device is closed.'],
    ['expired', "machine hors ligne jusqu'à l'échéance", 'Appareil hors ligne jusqu’à l’échéance', 'Device offline until the deadline'],
    ['expired', 'échéance dépassée avant le démarrage', 'Échéance dépassée avant le démarrage', 'Deadline passed before the start'],
    ['retried', '2 machine(s) relancée(s)', '2 appareils relancés', '2 devices retried'],
    ['cancelled', '3 machine(s) en attente annulée(s)', '3 appareils en attente annulés', '3 pending devices cancelled'],
    ['cancelled', "installation arrêtée à la demande : l'installeur et les processus qu'il a lancés ont été terminés, mais une partie confiée à un service de Windows (Windows Installer) peut encore se terminer", 'installation arrêtée à la demande : l’installeur et les processus qu’il a lancés ont été terminés, mais une partie confiée à un service de Windows (Windows Installer) peut encore se terminer', 'installation stopped on request: the installer and the processes it started were terminated, but work handed to a Windows service (Windows Installer) may still complete'],
    ['cancelled', "nouvelle tentative annulée avant son lancement, mais l'installeur d'une tentative précédente tourne encore et peut terminer l'installation", 'nouvelle tentative annulée avant son lancement, mais l’installeur d’une tentative précédente tourne encore et peut terminer l’installation', 'new attempt cancelled before it started, but the installer from an earlier attempt is still running and may complete the installation'],
    ['stop_too_late', "trop tard pour arrêter : l'installation se termine, son résultat sera enregistré", 'Trop tard pour arrêter : l’installation se termine, son résultat sera enregistré', 'Too late to stop: the installation is finishing, its result will be recorded'],
    ['failed', "échec : installation interrompue par l'arrêt ou le redémarrage de l'agent : issue inconnue", 'Installation en échec : installation interrompue par l’arrêt ou le redémarrage de l’agent : issue inconnue', 'Installation failed: installation interrupted by the agent stopping or restarting: outcome unknown'],
    ['stop_requested', "arrêt de l'installation demandé à l'agent", 'Arrêt de l’installation demandé à l’agent', 'Agent asked to stop the installation'],
    ['stop_unsupported', 'agent trop ancien pour arrêter une installation en cours : elle se poursuit', 'Agent trop ancien pour arrêter une installation en cours : elle se poursuit', 'Agent too old to stop a running installation: it continues'],
    ['stop_unsupported', "une installation de correctifs Windows en cours ne s'interrompt pas : elle se poursuit", 'Une installation de correctifs Windows en cours ne s’interrompt pas : elle se poursuit', 'A running Windows updates installation cannot be interrupted: it continues'],
    ['completed', 'déploiement terminé', 'Déploiement terminé', 'Deployment completed'],
    ['window_deleted', 'fenêtre de maintenance supprimée : le déploiement ne peut plus être relancé', 'Fenêtre de maintenance supprimée : le déploiement ne peut plus être relancé', 'Maintenance window deleted: the deployment can no longer be retried'],
  ]

  it.each(cases)('%s « %s »', (kind, message, inFrench, inEnglish) => {
    const frT = translator('fr')
    const enT = translator('en')
    expect(describeDeploymentEvent(ev(kind, message), frT.t).text).toBe(inFrench)
    expect(describeDeploymentEvent(ev(kind, message), enT.t).text).toBe(inEnglish)
    expect([...frT.missing, ...enT.missing]).toEqual([])
  })

  it('chaque code connu a un libellé traduit, différent du code', () => {
    for (const locale of ['fr', 'en'] as const) {
      const { t, missing } = translator(locale)
      for (const kind of DEPLOYMENT_EVENT_KINDS) {
        const { label } = describeDeploymentEvent(ev(kind, ''), t)
        expect(label).not.toBe(kind)
        expect(label).not.toContain('deployments.')
      }
      expect(missing).toEqual([])
    }
  })

  it('les gabarits du serveur ont chacun leur cas de test (aucun code oublié)', () => {
    expect(new Set(cases.map(([kind]) => kind))).toEqual(new Set(DEPLOYMENT_EVENT_KINDS))
  })

  it('code inconnu : libellé lisible et texte du serveur, jamais de clé brute', () => {
    for (const locale of ['fr', 'en'] as const) {
      const { t, missing } = translator(locale)
      const d = describeDeploymentEvent(ev('paused', 'déploiement suspendu par un administrateur'), t)
      expect(d.label).toBe(locale === 'fr' ? 'Événement « paused »' : 'Event “paused”')
      expect(d.text).toBe('déploiement suspendu par un administrateur')
      expect(missing).toEqual([])
    }
  })

  it('gabarit inconnu pour un code connu : le texte du serveur est gardé tel quel', () => {
    const { t, missing } = translator('en')
    const d = describeDeploymentEvent(ev('created', 'déploiement créé par l’API'), t)
    expect(d).toEqual({ label: 'Created', text: 'déploiement créé par l’API' })
    expect(missing).toEqual([])
  })
})

describe('motifs d’échec des machines', () => {
  it('motif fixe traduit (apostrophe typographique comprise), code d’erreur de l’agent traduit', () => {
    const { t, missing } = translator('en')
    expect(translateReason('paquet Windows : la machine n’est pas sous Windows', t)).toBe('Windows package: the device does not run Windows')
    expect(translateReason("machine hors ligne jusqu'à l'échéance du déploiement", t)).toBe('device offline until the deployment deadline')
    expect(translateReason("refus de l'agent (Busy) : installation déjà en cours", t)).toBe('refused by the agent (agent busy): installation déjà en cours')
    expect(translateReason("refus de l'agent (Future) : inconnu", t)).toBe('refused by the agent (agent error): inconnu')
    expect(missing).toEqual([])
  })

  it('paquet .deb sur la famille RPM : motif actuel (Fedora comprise) et motif des versions antérieures', () => {
    const { t, missing } = translator('en')
    const expected = '.deb package: RPM-family distribution (Rocky Linux, AlmaLinux, Fedora)'
    expect(translateReason('paquet .deb : distribution de la famille RPM (Rocky Linux, AlmaLinux, Fedora)', t)).toBe(expected)
    expect(translateReason('paquet .deb : distribution de la famille RPM (Rocky Linux, AlmaLinux)', t)).toBe(expected)
    expect(missing).toEqual([])
  })

  it('motif rédigé par l’agent : affiché tel quel', () => {
    const { t } = translator('en')
    expect(translateReason('code de retour non reconnu comme un succès', t)).toBe('code de retour non reconnu comme un succès')
  })
})
