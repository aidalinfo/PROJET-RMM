<script setup lang="ts">
// Bureau distant d'une machine Windows (lot 4 ; CDC §4.3 mécanisme 5, §7.1 S8 S9 S14, annexe C.3) ou
// Linux sous X11 (lot 9, docs/adr/0010-bureau-distant-x11.md).
// Logique et trames : utils/desktop-session.ts, utils/desktop-frames.ts ; relais :
// crates/server-relay/README.md.
// - Ouvrir rejoint la session déjà ouverte sur la machine par un autre technicien (un seul encodage
//   côté agent) ; le consentement de l'utilisateur du poste suit le mode du groupe (S9).
// - Image H.264 décodée par WebCodecs (`VideoDecoder`), ou tuiles JPEG si l'agent n'a pas d'encodeur
//   vidéo ; l'encodeur qui tourne est affiché, avec la cadence, le débit, la charge CPU de la capture
//   et la latence mesurée (entrée envoyée → image qui la contient affichée).
// - Clavier (`KeyboardEvent.code`, position physique), souris, molette, Ctrl+Alt+Suppr, choix de
//   l'écran ou de tous les écrans, presse-papiers texte dans les deux sens, qualité.
// - Menu « Clavier » (utils/desktop-shortcuts.ts) : raccourcis que le navigateur ou le système du
//   technicien intercepte (touche Windows/Cmd/Super, Alt+Tab, Alt+F4, Ctrl+Maj+Échap…), propres au
//   système du poste ; combinaison libre (modificateurs + touche) ; modificateurs maintenus sur le
//   poste jusqu'à un nouveau clic (Ctrl + clic, Alt maintenu puis Tab). Les lettres sont résolues
//   selon la disposition du clavier du poste (AZERTY, QWERTY, QWERTZ). Quand le visualiseur perd le
//   focus, `release_all` relâche tout sur le poste puis les modificateurs maintenus sont renfoncés ;
//   une suspension des entrées (consultation, pause, fin) les relâche.
// - Quitter la page ferme seulement cette jambe ; « Terminer la session » l'arrête pour tous.
// - Consentement redemandé en cours de session (un utilisateur ouvre sa session sur le poste) :
//   bandeau « consulté » pendant lequel clavier, souris, presse-papiers et Ctrl+Alt+Suppr ne partent
//   pas, puis bandeau bref « accepté », ou bandeau « prévenu » en mode « prévenir ».
// - Poste Linux (ADR 0010) : Ctrl+Alt+Suppr est ignoré sous X11 et le presse-papiers n'est pas relayé ;
//   les deux boutons restent à leur place mais inactifs (`aria-disabled`, pour que l'infobulle reste
//   lisible au survol et au focus), avec une infobulle qui dit pourquoi.
// - Téléphone Android (lot 13, ADR 0020) : le toucher et le glisser passent par les événements pointeur
//   (bouton principal seulement) ; ni clavier physique, ni Ctrl+Alt+Suppr, ni presse-papiers. À la
//   place : Retour, Accueil, Récents, Notifications (`mobile_action`), un champ dont le texte est
//   inséré dans le champ actif (`type_text`) et un message affiché à l'utilisateur
//   (`operator_message`). L'utilisateur accepte toujours la session, et peut mettre le contrôle en
//   pause depuis la bulle de l'agent (`control_paused`) : un bandeau le dit.
// - Image entièrement noire (utils/desktop-black.ts, #409) : après 2 s, un bandeau le dit, sans masquer
//   les commandes, jusqu'à la première image visible. Détection dans la visionneuse seule.
// - « Voir seulement » (`?view_only=true`) : aucune entrée ne part ; le relais les écarte aussi. Une
//   session rejointe garde le mode choisi par celui qui l'a ouverte.
// - La console Windows passe à une autre session (`consoleChanged`, ADR 0006 point 7, #357) : l'agent a
//   fermé la session ; la vue le dit et la rouvre seule, une fois, par l'ouverture normale. L'agent
//   applique donc de nouveau le consentement, pour l'utilisateur de la nouvelle session. Seul le
//   technicien qui avait ouvert la session la rouvre, onglet visible ; il peut annuler.
// - `autoJoin` : la session est ouverte (ou rejointe) dès le montage, sans passer par la carte
//   « Prendre la main » ; elle ne réapparaît qu'en cas d'échec ou après « Quitter ».
import type { Schemas } from '@rmm/api-client'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import FormError from '~/components/FormError.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import {
  type AgentControl,
  type ConsentState,
  LatencyTracker,
  mapPointer,
  MAX_CLIPBOARD_BYTES,
  MAX_OPERATOR_MESSAGE_BYTES,
  MAX_TYPED_TEXT_BYTES,
  MOBILE_ACTIONS,
  type MobileAction,
  mouseButton,
  nextSeq,
  QUALITY_PRESETS,
  type QualityPreset,
  randomSeq,
  type ScreenInfo,
  validKeyCode,
  utf8Length,
  validOperatorMessage,
  validTypedText,
  type VideoFrameHeader,
  wheelDelta,
} from '~/utils/desktop-frames'
import { BlackScreenWatch, browserProbe, isBlackImage, type ProbeFactory } from '~/utils/desktop-black'
import {
  type Combo,
  comboLabel,
  comboSteps,
  CUSTOM_KEYS,
  detectLayout,
  KEYBOARD_LAYOUTS,
  type KeyboardLayout,
  keyboardOs,
  keyLabel,
  type Modifier,
  MODIFIER_CODES,
  modifierLabel,
  MODIFIERS,
  parseCustomKey,
  shortcutsFor,
} from '~/utils/desktop-shortcuts'
import {
  type BitmapFactory,
  browserDecoder,
  type ChunkFactory,
  connectDesktop,
  type DecoderFactory,
  type DesktopEnd,
  DesktopRenderer,
  type DesktopViewer,
} from '~/utils/desktop-session'
import type { MoreMenuItem } from '~/utils/more-menu'
import { errorCode, useRmmClient } from '~/utils/rmm-client'
import { openErrorKey, type ViewerAccess, type WebSocketFactory } from '~/utils/terminal-session'

type Machine = Schemas['MachineDto']
type ConsentMode = Schemas['ConsentModeDto']

const props = withDefaults(
  defineProps<{
    machine: Machine
    /** Base de l'API (`…/api/v1`) : la jambe spectateur est servie sous la même origine. */
    apiBase: string
    /** Jeton Better Auth (`/api/auth/token`), passé en sous-protocole du WebSocket. */
    getToken: () => Promise<string>
    createSocket?: WebSocketFactory
    /** Décodeur vidéo (WebCodecs par défaut ; `null` : navigateur sans WebCodecs). */
    createDecoder?: DecoderFactory | null
    createChunk?: ChunkFactory
    createBitmap?: BitmapFactory
    /** Canevas de lecture des pixels (image noire). */
    createProbe?: ProbeFactory
    /** Rejoint la session dès le montage (session déjà ouverte par un agent IA, par exemple). */
    autoJoin?: boolean
  }>(),
  { createSocket: undefined, createDecoder: undefined, createChunk: undefined, createBitmap: undefined, createProbe: undefined, autoJoin: false },
)

const { t } = useI18n()
const client = useRmmClient()

type Phase = 'setup' | 'opening' | 'live' | 'ended'
const phase = ref<Phase>('setup')
const session = ref<{ id: string; consent: ConsentMode; joined: boolean; viewOnly: boolean } | null>(null)
/** Choix « voir seulement » avant l'ouverture. */
const viewOnlyChoice = ref(false)
/** Ouverture automatique pas encore lancée : la carte d'ouverture reste masquée d'ici là. */
const autoPending = ref(props.autoJoin)
const viewOnly = computed(() => session.value?.viewOnly === true)
const setupError = ref<string | null>(null)
const end = ref<DesktopEnd | null>(null)
const notice = ref<string | null>(null)
const firstImage = ref(false)
const unsupported = ref(false)

const screens = ref<ScreenInfo[]>([])
const selectedScreen = ref<number | null>(null)
const encoderInfo = ref<{ codec: 'h264' | 'jpeg_tiles'; hardware: boolean; name: string } | null>(null)
const stats = ref<{ fps: number; kbps: number; cpu: number } | null>(null)
const secureDesktop = ref(false)
/** Consentement redemandé en cours de session ; `granted` ne s'affiche que `CONSENT_GRANTED_MS`. */
const consent = ref<ConsentState | null>(null)
/** Contrôle mis en pause par l'utilisateur du téléphone (`control_paused`). */
const paused = ref(false)
/** Téléphone sans service d'accessibilité (`control_available` à `false`) : vue sans contrôle. */
const controlUnavailable = ref(false)
const inputSuspended = computed(() => consent.value === 'asking' || paused.value || controlUnavailable.value || viewOnly.value)
/** Téléphone Android (ADR 0020) : écran tactile, actions système, saisie de texte, message. */
const android = computed(() => props.machine.os_family === 'android')
const typedText = ref('')
const operatorText = ref('')
const typedValid = computed(() => validTypedText(typedText.value))
const operatorValid = computed(() => validOperatorMessage(operatorText.value))
const typedBytes = computed(() => utf8Length(typedText.value))
const operatorBytes = computed(() => utf8Length(operatorText.value))
const MOBILE_ICONS: Record<MobileAction, string> = { back: 'arrow-back', home: 'circle', recents: 'crop-square', notifications: 'notifications' }
/** Poste Linux (X11) : ni Ctrl+Alt+Suppr ni presse-papiers (ADR 0010). Système inconnu : rien n'est retiré. */
const linux = computed(() => props.machine.os_family === 'linux')
/** Poste macOS : pas de Ctrl+Alt+Suppr (sans objet sur un Mac) ; presse-papiers relayé (ADR 0019). */
const macos = computed(() => props.machine.os_family === 'macos')
/** Poste Windows sans `sas.dll` (Server Core) : appris à la première demande (`secure_attention_unavailable`). */
const secureAttentionMissing = ref(false)
const noSecureAttention = computed(() => linux.value || macos.value || secureAttentionMissing.value)
const clipboardTitle = computed(() => (linux.value ? t('desktop.linux.clipboard') : t('desktop.actions.sendClipboard')))
const ctrlAltDelTitle = computed(() => (linux.value ? t('desktop.linux.ctrlAltDel') : macos.value ? t('desktop.macos.ctrlAltDel') : secureAttentionMissing.value ? t('desktop.windows.ctrlAltDelUnavailable') : t('desktop.actions.ctrlAltDel')))
const remoteClipboard = ref<string | null>(null)
/** Menu « Clavier » : raccourcis du système du poste, combinaison libre, modificateurs maintenus. */
const kbOs = computed(() => keyboardOs(props.machine.os_family))
const keyboardOpen = ref(false)
const keyboardPanel = ref<HTMLElement | null>(null)
const keyboardToggle = ref<HTMLElement | null>(null)
const layout = ref<KeyboardLayout>(detectLayout(null, typeof navigator !== 'undefined' ? navigator.language : undefined))
/** Modificateurs enfoncés sur le poste depuis le menu, jusqu'à un nouveau clic. */
const held = ref<Modifier[]>([])
const customModifiers = ref<Modifier[]>([])
const customKey = ref('')
const translate = (key: string) => t(key)
const shortcutGroups = computed(() => shortcutsFor(kbOs.value).map((g) => ({ group: g.group, items: g.items.map((s) => ({ id: s.id, combo: s.combo, label: comboLabel(s.combo, kbOs.value, translate) })) })))
const customKeyOptions = computed(() => CUSTOM_KEYS.map((value) => ({ value, label: keyLabel(parseCustomKey(value) as NonNullable<ReturnType<typeof parseCustomKey>>, translate) })))
const customCombo = computed<Combo | null>(() => {
  const key = parseCustomKey(customKey.value)
  if (!key && customModifiers.value.length === 0) return null
  return { modifiers: customModifiers.value, ...(key ? { key } : {}) }
})
const customLabel = computed(() => (customCombo.value ? comboLabel(customCombo.value, kbOs.value, translate) : ''))
const latency = ref<number | null>(null)
const rtt = ref<number | null>(null)
const quality = ref<QualityPreset>('balanced')

const canvas = ref<HTMLCanvasElement | null>(null)
/** L'appareil n'envoie qu'une image noire depuis `BLACK_DELAY_MS`. */
const blackScreen = ref(false)
const blackWatch = new BlackScreenWatch((shown) => {
  blackScreen.value = shown
})
/** Pendant qu'un utilisateur est consulté, l'image est suspendue : son bandeau l'explique déjà. */
const showBlackScreen = computed(() => blackScreen.value && phase.value === 'live' && consent.value !== 'asking')
/** Le cas connu est propre à Windows ; les entrées ne sont annoncées que si elles partent vraiment. */
const blackScreenText = computed(() =>
  [
    t('desktop.blackScreen.message'),
    ...(props.machine.os_family === 'windows' ? [t('desktop.blackScreen.serverCore')] : []),
    ...(!android.value && !inputSuspended.value ? [t('desktop.blackScreen.inputSent')] : []),
  ].join(' '),
)
let viewer: DesktopViewer | null = null
let renderer: DesktopRenderer | null = null
let frameSize = { width: 0, height: 0 }
const tracker = new LatencyTracker()
const pings = new Map<number, number>()
// Départ aléatoire, en défense en profondeur : le relais ne rend à chaque spectateur que ses
// propres `pong` (voir `randomSeq`).
let pingSeq = randomSeq()
let pingTimer: ReturnType<typeof setInterval> | null = null
let pendingMove: { x: number; y: number } | null = null
let moveScheduled = false
let unmounted = false

/** Attente avant la reconnexion automatique : la nouvelle session Windows finit de s'afficher. */
const RECONNECT_DELAY_MS = 2000
/** Retard toléré de cette minuterie (veille du poste du technicien) : au-delà, il garde le bouton. */
const RECONNECT_MAX_LATE_MS = 3000
let reconnectTimer: ReturnType<typeof setTimeout> | null = null
/** Reconnexion automatique en attente (affichée). */
const reconnecting = ref(false)
/** Une seule reconnexion automatique par ouverture demandée par le technicien. */
let reconnectUsed = false
/** L'ouverture en cours vient de la reconnexion automatique : elle ne prend pas le focus d'un champ. */
let automaticStart = false

function cancelReconnect() {
  if (reconnectTimer) clearTimeout(reconnectTimer)
  reconnectTimer = null
  reconnecting.value = false
}

/**
 * Seule fin qui rouvre la session : la bascule de console d'un poste Windows. Jamais un refus, un
 * silence ou « Terminer » (autres raisons). Une session rejointe (celle d'un collègue ou d'un agent
 * IA) n'est pas rouverte par ses spectateurs : l'un d'eux insisterait après un refus opposé à un autre.
 */
function scheduleReconnect(reason: DesktopEnd['reason']) {
  if (reason !== 'consoleChanged' || reconnectUsed || unmounted || session.value?.joined !== false || props.autoJoin || props.machine.os_family !== 'windows') return
  reconnectUsed = true
  reconnecting.value = true
  const due = Date.now() + RECONNECT_DELAY_MS
  const viewOnlySession = viewOnly.value
  reconnectTimer = setTimeout(() => {
    cancelReconnect()
    // Onglet masqué : personne ne regarde, on ne prend pas la main (sa minuterie n'a qu'environ 1 s de retard).
    if (document.visibilityState !== 'visible' || Date.now() - due > RECONNECT_MAX_LATE_MS) return
    automaticStart = true
    void start(viewOnlySession)
  }, RECONNECT_DELAY_MS)
}

/**
 * La session en cours d'ouverture vient d'une réouverture automatique, créée par elle (non rejointe), et
 * rien n'en a encore été vu : quitter la page la termine. Sinon elle resterait 60 s sans spectateur,
 * avec au besoin une demande de consentement sur le poste.
 */
function orphanedIfLeft(): boolean {
  return automaticStart && !firstImage.value && session.value?.joined === false
}

/** Focus au bureau dès l'ouverture ; après une reconnexion automatique, sans le retirer à un autre élément. */
function focusOnOpen() {
  const active = document.activeElement
  if (automaticStart && active && active !== document.body && active !== canvas.value) return
  canvas.value?.focus()
}

const PING_PERIOD_MS = 2000
/** Durée d'affichage du bandeau « l'utilisateur a accepté ». */
const CONSENT_GRANTED_MS = 5000
let consentTimer: ReturnType<typeof setTimeout> | null = null

function clearConsentTimer() {
  if (consentTimer) clearTimeout(consentTimer)
  consentTimer = null
}

function onConsent(state: ConsentState) {
  clearConsentTimer()
  consent.value = state
  // Images coupées pendant la consultation : le noir d'avant ne vaut plus, la détection repart sur
  // l'image clé de la reprise.
  if (state === 'asking') blackWatch.reset()
  if (state === 'granted') {
    consentTimer = setTimeout(() => {
      consentTimer = null
      if (consent.value === 'granted') consent.value = null
    }, CONSENT_GRANTED_MS)
  }
}

const statusText = computed(() => {
  if (phase.value === 'opening' && session.value?.consent === 'prompt') return t('desktop.status.consent')
  if (phase.value === 'live' && consent.value === 'asking') return t('desktop.status.consent')
  if (phase.value === 'live' && !firstImage.value) return t('desktop.status.waitingImage')
  return t(`desktop.status.${phase.value === 'setup' ? 'opening' : phase.value}`)
})
const encoderText = computed(() => {
  const e = encoderInfo.value
  if (!e) return null
  const kind = e.codec === 'jpeg_tiles' ? 'jpeg' : e.hardware ? 'h264Hardware' : 'h264Software'
  return t(`desktop.encoder.${kind}`, { name: e.name })
})
const endText = computed(() => {
  if (!end.value) return ''
  // Agent Linux antérieur au bureau distant X11 : il refuse le canal (`unsupported`). En attendant que
  // l'API expose les capacités de l'agent, la console le dit clairement et indique quoi faire.
  if (end.value.reason === 'unsupported' && linux.value) return t('desktop.end.unsupportedLinux', { version: props.machine.agent_version })
  if (end.value.reason === 'unsupported' && macos.value) return t('desktop.end.unsupportedMacos', { version: props.machine.agent_version })
  // Affichage X11 inaccessible : la cause, si le relais l'a transmise, précise quoi vérifier.
  if (end.value.reason === 'displayUnavailable' && end.value.cause) return `${t('desktop.end.displayUnavailable')} ${t(`desktop.displayCauses.${end.value.cause}`)}`
  // Téléphone : l'utilisateur répond au dialogue de partage d'écran d'Android.
  if (android.value && (end.value.reason === 'consentDenied' || end.value.reason === 'consentTimeout')) return t(`desktop.android.end.${end.value.reason}`)
  return t(`desktop.end.${end.value.reason}`)
})
const endIsError = computed(() => !!end.value && !reconnecting.value && !['terminated', 'closedByViewer', 'exited'].includes(end.value.reason))
const screenOptions = computed(() => screens.value.map((s) => ({ value: s.index, label: t('desktop.screens.one', { n: s.index + 1, width: s.width, height: s.height }) + (s.primary ? ` · ${t('desktop.screens.primary')}` : '') })))

function now(): number {
  return typeof performance !== 'undefined' ? performance.now() : Date.now()
}

function resetLive() {
  blackWatch.reset()
  end.value = null
  notice.value = null
  firstImage.value = false
  unsupported.value = false
  screens.value = []
  encoderInfo.value = null
  stats.value = null
  secureDesktop.value = false
  clearConsentTimer()
  consent.value = null
  paused.value = false
  controlUnavailable.value = false
  remoteClipboard.value = null
  held.value = []
  keyboardOpen.value = false
  latency.value = null
  rtt.value = null
}

function onControl(control: AgentControl) {
  switch (control.type) {
    case 'screens':
      screens.value = control.screens
      selectedScreen.value = control.selected
      break
    case 'encoder':
      encoderInfo.value = { codec: control.codec, hardware: control.hardware, name: control.name }
      break
    case 'desktop_changed':
      secureDesktop.value = control.desktop === 'secure'
      break
    case 'stats':
      stats.value = { fps: control.fps, kbps: control.kbps, cpu: control.cpu_permille / 10 }
      break
    case 'pong': {
      const sent = pings.get(control.seq)
      pings.delete(control.seq)
      if (sent !== undefined) rtt.value = Math.round(now() - sent)
      break
    }
    case 'clipboard':
      remoteClipboard.value = control.text
      break
    case 'consent':
      onConsent(control.state)
      break
    case 'control_paused':
      paused.value = control.paused
      break
    case 'control_available':
      controlUnavailable.value = !control.available
      if (control.available && notice.value === t('desktop.android.accessibility.requested')) notice.value = null
      break
    case 'secure_attention_unavailable':
      secureAttentionMissing.value = true
      notice.value = t('desktop.windows.ctrlAltDelUnavailable')
      break
  }
}

function onVideo(header: VideoFrameHeader, body: Uint8Array) {
  frameSize = { width: header.width, height: header.height }
  renderer?.push(header, body)
}

function onShown(header: VideoFrameHeader) {
  firstImage.value = true
  blackWatch.image(header, () => (canvas.value ? isBlackImage(canvas.value, props.createProbe ?? browserProbe) : null))
  const measured = tracker.shown(header.inputSeq, now())
  if (measured !== null) latency.value = Math.round(tracker.median ?? measured)
}

function stopTimers() {
  if (pingTimer) clearInterval(pingTimer)
  pingTimer = null
  pings.clear()
}

function closeLive() {
  stopTimers()
  blackWatch.reset()
  clearConsentTimer()
  // Session finie : les bandeaux du consentement n'ont plus d'objet (la fin s'explique seule).
  consent.value = null
  paused.value = false
  controlUnavailable.value = false
  held.value = []
  keyboardOpen.value = false
  renderer?.close()
  renderer = null
  viewer = null
}

async function connect(access: ViewerAccess, viewOnlySession: boolean) {
  let jwt: string
  try {
    jwt = await props.getToken()
  } catch {
    phase.value = 'ended'
    end.value = { reason: 'connectFailed', exitCode: null, canRejoin: true }
    return
  }
  if (unmounted) {
    // Page quittée pendant l'ouverture : la session existe déjà sur le serveur, une jambe la termine.
    if (orphanedIfLeft()) connectDesktop({ apiBase: props.apiBase, viewer: access, jwt, createSocket: props.createSocket, handlers: { onVideo: () => {}, onEnd: () => {} } }).abandon()
    return
  }
  if (!canvas.value) return
  renderer = new DesktopRenderer({
    canvas: canvas.value,
    createDecoder: props.createDecoder === undefined ? browserDecoder() : props.createDecoder,
    createChunk: props.createChunk,
    createBitmap: props.createBitmap,
    requestKeyframe: () => viewer?.send({ type: 'request_keyframe' }),
    onShown,
    onUnsupported: () => {
      unsupported.value = true
    },
  })
  viewer = connectDesktop({
    apiBase: props.apiBase,
    viewer: access,
    jwt,
    getToken: props.getToken,
    createSocket: props.createSocket,
    viewOnly: viewOnlySession,
    handlers: {
      onOpen: () => {
        phase.value = 'live'
        const preset = QUALITY_PRESETS[quality.value]
        viewer?.send({ type: 'quality', ...preset })
        pingTimer = setInterval(sendPing, PING_PERIOD_MS)
        focusOnOpen()
      },
      onVideo,
      onControl,
      onEnd: (e) => {
        end.value = e
        phase.value = 'ended'
        closeLive()
        scheduleReconnect(e.reason)
      },
    },
  })
  viewer.onInputSent = (seq) => tracker.sent(seq, now())
}

/** Ouvre la session de bureau de la machine, ou rejoint celle qui est déjà ouverte. */
async function open() {
  if (phase.value === 'opening' || phase.value === 'live') return
  reconnectUsed = false
  automaticStart = false
  await start(viewOnlyChoice.value)
}

async function start(viewOnlySession: boolean) {
  autoPending.value = false
  if (phase.value === 'opening' || phase.value === 'live') return
  cancelReconnect()
  setupError.value = null
  resetLive()
  phase.value = 'opening'
  try {
    const query = viewOnlySession ? { view_only: true } : {}
    const { data, error, response } = await client.POST('/machines/{id}/desktop-sessions', { params: { path: { id: props.machine.id }, query } })
    if (!data) {
      setupError.value = t(`desktop.errors.${openErrorKey(response?.status, errorCode(error))}`)
      phase.value = 'setup'
      return
    }
    session.value = { id: data.session_id, consent: data.consent_mode, joined: data.joined, viewOnly: data.view_only }
    await connect(data.viewer, data.view_only)
  } catch {
    setupError.value = t('desktop.errors.generic')
    phase.value = 'setup'
  }
}

function sendPing() {
  pingSeq = nextSeq(pingSeq)
  pings.set(pingSeq, now())
  if (pings.size > 16) pings.delete(pings.keys().next().value as number)
  viewer?.send({ type: 'ping', seq: pingSeq })
}

function terminate() {
  viewer?.terminate()
}

function leave() {
  viewer?.leave()
  closeLive()
  session.value = null
  phase.value = 'setup'
}

// ---------------------------------------------------------------- entrées

function position(event: { clientX: number; clientY: number }): { x: number; y: number } | null {
  const el = canvas.value
  if (!el || frameSize.width === 0) return null
  return mapPointer(event.clientX, event.clientY, el.getBoundingClientRect(), frameSize.width, frameSize.height)
}

function flushMove() {
  moveScheduled = false
  const move = pendingMove
  pendingMove = null
  if (move) viewer?.pointerMove(move.x, move.y)
}

function onPointerMove(event: PointerEvent) {
  const at = position(event)
  if (!at || inputSuspended.value) return
  // Une position par image affichée au plus : les mouvements intermédiaires sont fusionnés.
  pendingMove = at
  if (moveScheduled) return
  moveScheduled = true
  if (typeof requestAnimationFrame === 'function') requestAnimationFrame(flushMove)
  else setTimeout(flushMove, 16)
}

function onPointerButton(event: PointerEvent, down: boolean) {
  // Écran tactile : seul le bouton principal fait un toucher (appui, glisser, appui long).
  if (android.value && event.button !== 0) return
  const button = mouseButton(event.button)
  const at = position(event)
  if (!button || !at || inputSuspended.value) return
  event.preventDefault()
  if (down) canvas.value?.focus()
  flushMove()
  viewer?.pointerButton(button, down, at.x, at.y)
}

function onWheel(event: WheelEvent) {
  event.preventDefault()
  if (inputSuspended.value) return
  const { dx, dy } = wheelDelta(event.deltaX, event.deltaY, event.deltaMode)
  viewer?.wheel(dx, dy)
}

function onKey(event: KeyboardEvent, down: boolean) {
  // Téléphone : pas de codes de touches physiques (le texte passe par le champ de saisie).
  if (android.value) return
  // Utilisateur du poste consulté : la touche reste au navigateur, rien ne part.
  if (!viewer?.isOpen || viewer.inputSuspended || !validKeyCode(event.code)) return
  // Modificateur maintenu depuis le menu : la touche physique ne le relâche pas sur le poste.
  if (held.value.some((m) => MODIFIER_CODES[m] === event.code)) {
    event.preventDefault()
    return
  }
  // Toutes les touches vont au poste, y compris Tab et les raccourcis du navigateur qui le permettent.
  event.preventDefault()
  viewer.key(event.code, down)
}

function onBlur() {
  // Touches restées enfoncées sur le poste quand le navigateur perd le focus : relâchées, sauf les
  // modificateurs maintenus depuis le menu, renfoncés aussitôt.
  viewer?.send({ type: 'release_all' })
  for (const m of held.value) viewer?.key(MODIFIER_CODES[m], true)
}

// ---------------------------------------------------------------- menu « Clavier »

function sendCombo(combo: Combo) {
  if (inputSuspended.value || !viewer) return
  for (const step of comboSteps(combo, layout.value, new Set(held.value))) viewer.key(step.code, step.down)
}

function sendShortcut(combo: Combo) {
  sendCombo(combo)
  keyboardOpen.value = false
  canvas.value?.focus()
}

function sendCustom() {
  if (!customCombo.value) return
  sendShortcut(customCombo.value)
}

function toggleCustomModifier(m: Modifier) {
  customModifiers.value = customModifiers.value.includes(m) ? customModifiers.value.filter((x) => x !== m) : [...customModifiers.value, m]
}

function toggleHeld(m: Modifier) {
  if (inputSuspended.value || !viewer) return
  const down = !held.value.includes(m)
  viewer.key(MODIFIER_CODES[m], down)
  held.value = down ? [...held.value, m] : held.value.filter((x) => x !== m)
}

function releaseHeld() {
  if (held.value.length === 0) return
  held.value = []
  viewer?.send({ type: 'release_all' })
}

// Entrées suspendues (consultation, pause, vue seule) : plus rien ne doit rester enfoncé sur le poste.
watch(inputSuspended, (suspended) => {
  if (suspended) {
    releaseHeld()
    keyboardOpen.value = false
  }
})

function onDocumentPointerDown(event: PointerEvent) {
  if (!keyboardOpen.value) return
  const target = event.target as Node | null
  if (target && (keyboardPanel.value?.contains(target) || keyboardToggle.value?.contains(target))) return
  keyboardOpen.value = false
}

function onPanelKey(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  keyboardOpen.value = false
  keyboardToggle.value?.focus()
}

onMounted(async () => {
  document.addEventListener('pointerdown', onDocumentPointerDown)
  if (props.autoJoin) void open()
  // Disposition du technicien, quand le navigateur l'expose (Chromium) : point de départ du choix.
  const kb = (navigator as Navigator & { keyboard?: { getLayoutMap?: () => Promise<{ get(code: string): string | undefined }> } }).keyboard
  if (!kb?.getLayoutMap) return
  try {
    layout.value = detectLayout(await kb.getLayoutMap(), navigator.language)
  } catch {
    // Lecture refusée (cadre, permissions) : la langue du navigateur suffit.
  }
})

function mobileAction(action: MobileAction) {
  if (inputSuspended.value) return
  viewer?.mobileAction(action)
}

function sendTypedText() {
  if (!typedValid.value || inputSuspended.value) return
  if (viewer?.typeText(typedText.value)) {
    typedText.value = ''
    notice.value = t('desktop.android.text.sent')
  }
}

/** Fait afficher sur le téléphone l'écran qui mène au réglage de l'accessibilité. */
function requestAccessibility() {
  if (viewer?.requestAccessibility()) notice.value = t('desktop.android.accessibility.requested')
}

function sendOperatorMessage() {
  if (!operatorValid.value) return
  if (viewer?.operatorMessage(operatorText.value)) {
    operatorText.value = ''
    notice.value = t('desktop.android.message.sent')
  }
}

function secureAttention() {
  if (inputSuspended.value || noSecureAttention.value) return
  viewer?.send({ type: 'secure_attention' })
  canvas.value?.focus()
}

function selectScreen(value: string) {
  const screen = value === 'all' ? null : Number(value)
  selectedScreen.value = screen
  // Le message portait sur l'écran quitté : le délai repart avec la première image du nouveau.
  blackWatch.reset()
  viewer?.send({ type: 'select_screen', screen })
}

function selectQuality(value: string) {
  if (!(value in QUALITY_PRESETS)) return
  quality.value = value as QualityPreset
  viewer?.send({ type: 'quality', ...QUALITY_PRESETS[quality.value] })
}

async function sendClipboard() {
  if (inputSuspended.value || linux.value || android.value) return
  let text: string
  try {
    text = await navigator.clipboard.readText()
  } catch {
    notice.value = t('desktop.clipboard.readFailed')
    return
  }
  if (new TextEncoder().encode(text).length > MAX_CLIPBOARD_BYTES) {
    notice.value = t('desktop.clipboard.tooLarge')
    return
  }
  viewer?.send({ type: 'clipboard', text })
  notice.value = t('desktop.clipboard.sent')
}

async function copyRemoteClipboard() {
  if (remoteClipboard.value === null) return
  try {
    await navigator.clipboard.writeText(remoteClipboard.value)
    notice.value = t('desktop.clipboard.copied')
    remoteClipboard.value = null
  } catch {
    notice.value = t('desktop.clipboard.copyFailed')
  }
}

/**
 * Actions secondaires de la barre, regroupées dans « ⋯ » au téléphone (#166 § 6) : la barre tient sur deux
 * lignes en cibles de 44 px ; le clavier (ou les actions d'Android) et « Terminer » restent visibles. Une
 * action indisponible garde son explication en libellé, comme l'infobulle du bureau.
 */
const secondaryActions = computed<MoreMenuItem[]>(() => [
  ...(android.value
    ? []
    : [
        { label: clipboardTitle.value, icon: 'i-material-symbols-content-paste-outline-rounded', disabled: inputSuspended.value || linux.value, test: 'desktop-more-clipboard', onSelect: () => void sendClipboard() },
        { label: ctrlAltDelTitle.value, icon: 'i-material-symbols-keyboard-outline-rounded', disabled: inputSuspended.value || noSecureAttention.value, test: 'desktop-more-ctrl-alt-del', onSelect: secureAttention },
      ]),
  { label: t('desktop.actions.fullscreen'), icon: 'i-material-symbols-fullscreen-rounded', test: 'desktop-more-fullscreen', onSelect: () => void fullscreen() },
  { label: t('desktop.actions.leave'), icon: 'i-material-symbols-logout-rounded', test: 'desktop-more-leave', onSelect: leave },
])

async function fullscreen() {
  try {
    await canvas.value?.requestFullscreen()
  } catch {
    notice.value = t('desktop.actions.fullscreenFailed')
  }
}

onBeforeUnmount(() => {
  unmounted = true
  cancelReconnect()
  document.removeEventListener('pointerdown', onDocumentPointerDown)
  clearConsentTimer()
  // Quitter la page ne coupe pas les autres techniciens : la jambe seule est fermée. Exception : la
  // session d'une réouverture automatique dont rien n'a encore été vu (`orphanedIfLeft`).
  if (orphanedIfLeft()) viewer?.abandon()
  else viewer?.leave()
  closeLive()
})

defineExpose({ open, terminate, leave })
</script>

<template>
  <div class="flex flex-col gap-4">
    <div v-if="phase === 'setup' && !autoPending" class="rmm-card p-6 flex flex-col gap-5" data-test="desktop-setup">
      <div class="flex flex-col gap-1">
        <h2 class="rmm-h2">{{ t('desktop.setup.title') }}</h2>
        <p class="m-0 text-(--text-2) text-ui">{{ t('desktop.setup.description', { name: machine.hostname }) }}</p>
      </div>
      <div v-if="machine.status !== 'online'" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="offline-hint">
        <RmmIcon name="cloud-off" :size="18" class="text-(--warn)" />
        <span>{{ t('desktop.setup.offline', { name: machine.hostname }) }}</span>
      </div>
      <p class="m-0 text-(--text-2) text-ui" data-test="setup-consent">{{ android ? t('desktop.android.setup.consent') : t('desktop.setup.consent') }}</p>
      <label class="flex items-start gap-2.5 text-ui cursor-pointer">
        <input v-model="viewOnlyChoice" type="checkbox" class="mt-0.5" data-test="view-only">
        <span class="flex flex-col gap-0.5">
          <span class="font-medium">{{ t('desktop.viewOnly.label') }}</span>
          <span class="text-(--text-3)">{{ t('desktop.viewOnly.hint') }}</span>
        </span>
      </label>
      <FormError :message="setupError" />
      <div class="flex items-center gap-3 flex-wrap">
        <button type="button" class="rmm-btn rmm-btn--primary" data-test="open-desktop" @click="open">
          <RmmIcon :name="android ? 'mobile-2' : 'desktop-windows'" :size="18" />{{ viewOnlyChoice ? t('desktop.viewOnly.open') : t('desktop.setup.open') }}
        </button>
        <span class="text-small text-(--text-3)">{{ t('desktop.setup.audited') }}</span>
      </div>
    </div>

    <div v-show="phase !== 'setup'" class="flex flex-col gap-2.5">
      <div class="relative rounded-(--radius) overflow-hidden bg-(--term-bg) border border-(--border)">
        <!-- Barre d'outils sur une ligne à partir de 1280 px : le titre se tronque plutôt que de faire
             passer les actions à la ligne ; la télémétrie (encodeur, débit, latence) a sa propre bande. -->
        <div class="flex items-center gap-2.5 flex-wrap xl:flex-nowrap pl-4 pr-2.5 py-2 border-b border-(--term-border) text-(--term-text-2) text-ui" data-test="desktop-toolbar">
          <RmmIcon :name="android ? 'mobile-2' : 'desktop-windows'" :size="18" />
          <span class="min-w-0 truncate" data-test="desktop-title">{{ t('desktop.title', { name: machine.hostname }) }}</span>
          <span v-if="session?.joined" class="flex-none inline-flex items-center gap-1 h-6 px-2 rounded-full bg-(--term-surface) text-small whitespace-nowrap" data-test="desktop-joined">
            <RmmIcon name="group" :size="14" />{{ t('desktop.joined') }}
          </span>
          <span v-if="viewOnly" class="flex-none inline-flex items-center gap-1 h-6 px-2 rounded-full bg-(--term-surface) text-small whitespace-nowrap" data-test="desktop-view-only">
            <RmmIcon name="visibility" :size="14" />{{ t('desktop.viewOnly.badge') }}
          </span>
          <span class="flex-none text-small text-(--term-text-3) whitespace-nowrap" data-test="desktop-status">{{ statusText }}</span>
          <div class="flex-1" />
          <div class="flex-none max-sm:flex-auto max-sm:flex-wrap max-sm:justify-end flex items-center gap-1.5" data-test="desktop-actions">
            <select
              v-if="phase === 'live' && screens.length > 1"
              class="h-11 min-[960px]:h-9 rounded-(--radius-sm) bg-transparent text-small text-(--term-text-2) border border-(--term-border)"
              :aria-label="t('desktop.screens.label')"
              :value="selectedScreen === null ? 'all' : String(selectedScreen)"
              data-test="screen-select"
              @change="selectScreen(($event.target as HTMLSelectElement).value)"
            >
              <option v-for="o in screenOptions" :key="o.value" :value="String(o.value)">{{ o.label }}</option>
              <option value="all">{{ t('desktop.screens.all') }}</option>
            </select>
            <select
              v-if="phase === 'live'"
              class="h-11 min-[960px]:h-9 rounded-(--radius-sm) bg-transparent text-small text-(--term-text-2) border border-(--term-border)"
              :aria-label="t('desktop.quality.label')"
              :value="quality"
              data-test="quality-select"
              @change="selectQuality(($event.target as HTMLSelectElement).value)"
            >
              <option v-for="q in (['low', 'balanced', 'high'] as const)" :key="q" :value="q">{{ t(`desktop.quality.${q}`) }}</option>
            </select>
            <template v-if="phase === 'live'">
              <!-- Téléphone : actions système d'Android à la place du clavier physique (ADR 0020). -->
              <template v-if="android">
                <button
                  v-for="action in MOBILE_ACTIONS"
                  :key="action"
                  type="button"
                  class="size-11 min-[960px]:size-9 grid place-items-center border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) cursor-pointer hover:bg-(--term-surface) disabled:opacity-40 disabled:cursor-default"
                  :title="t(`desktop.android.actions.${action}`)"
                  :aria-label="t(`desktop.android.actions.${action}`)"
                  :disabled="inputSuspended"
                  :data-test="`mobile-${action}`"
                  @click="mobileAction(action)"
                ><RmmIcon :name="MOBILE_ICONS[action]" :size="18" /></button>
              </template>
              <!-- Actions secondaires en icônes (maquette) : le libellé reste le nom accessible et l'infobulle. -->
              <template v-else>
                <button type="button" class="max-sm:hidden size-11 min-[960px]:size-9 grid place-items-center border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) cursor-pointer hover:bg-(--term-surface) disabled:opacity-40 disabled:cursor-default aria-disabled:opacity-40 aria-disabled:cursor-default aria-disabled:hover:bg-transparent" :title="clipboardTitle" :aria-label="t('desktop.actions.sendClipboard')" :aria-disabled="linux || undefined" :disabled="inputSuspended" data-test="send-clipboard" @click="sendClipboard"><RmmIcon name="content-paste" :size="18" /></button>
                <button type="button" class="max-sm:hidden h-11 min-[960px]:h-9 px-2 inline-flex items-center gap-1.5 whitespace-nowrap border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) text-small cursor-pointer hover:bg-(--term-surface) disabled:opacity-40 disabled:cursor-default aria-disabled:opacity-40 aria-disabled:cursor-default aria-disabled:hover:bg-transparent" :title="ctrlAltDelTitle" :aria-disabled="noSecureAttention || undefined" :disabled="inputSuspended" data-test="ctrl-alt-del" @click="secureAttention"><RmmIcon name="keyboard" :size="18" />{{ t('desktop.actions.ctrlAltDel') }}</button>
                <button
                  ref="keyboardToggle"
                  type="button"
                  class="h-11 min-[960px]:h-9 px-2 max-sm:min-w-11 max-sm:justify-center inline-flex items-center gap-1.5 whitespace-nowrap border-none rounded-(--radius-sm) text-(--term-text-2) text-small cursor-pointer hover:bg-(--term-surface) disabled:opacity-40 disabled:cursor-default"
                  :class="keyboardOpen || held.length > 0 ? 'bg-(--term-surface-2)' : 'bg-transparent'"
                  :title="t('desktop.keyboard.open')"
                  aria-haspopup="dialog"
                  :aria-expanded="keyboardOpen"
                  :disabled="inputSuspended"
                  data-test="keyboard-toggle"
                  @click="keyboardOpen = !keyboardOpen"
                ><RmmIcon name="keyboard-keys" :size="18" /><span class="max-sm:sr-only">{{ t('desktop.keyboard.button') }}</span><span v-if="held.length > 0" class="size-1.5 rounded-full bg-(--term-warn)" data-test="keyboard-held-dot" /></button>
              </template>
              <button type="button" class="max-sm:hidden size-11 min-[960px]:size-9 grid place-items-center border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) cursor-pointer hover:bg-(--term-surface)" :title="t('desktop.actions.fullscreen')" :aria-label="t('desktop.actions.fullscreen')" data-test="fullscreen" @click="fullscreen"><RmmIcon name="fullscreen" :size="18" /></button>
              <button type="button" class="max-sm:hidden size-11 min-[960px]:size-9 grid place-items-center border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) cursor-pointer hover:bg-(--term-surface)" :title="t('desktop.actions.leave')" :aria-label="t('desktop.actions.leave')" data-test="leave" @click="leave"><RmmIcon name="logout" :size="18" /></button>
              <RmmMoreMenu
                :items="secondaryActions"
                test="desktop-more"
                trigger-class="sm:hidden! size-11 grid place-items-center border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) cursor-pointer hover:bg-(--term-surface)"
              />
              <button type="button" class="h-11 min-[960px]:h-9 px-2.5 sm:ml-1 inline-flex items-center gap-1.5 whitespace-nowrap border-none rounded-(--radius-sm) bg-(--term-err)/15 text-(--term-err) text-small font-medium cursor-pointer hover:bg-(--term-err)/25" data-test="terminate" @click="terminate"><RmmIcon name="close" :size="16" class="max-sm:hidden" />{{ t('desktop.actions.terminate') }}</button>
            </template>
          </div>
        </div>
        <div
          v-if="keyboardOpen && phase === 'live' && !android"
          ref="keyboardPanel"
          role="dialog"
          :aria-label="t('desktop.keyboard.title')"
          class="absolute z-10 right-2.5 top-12 w-[min(560px,calc(100%-20px))] max-h-[calc(70vh-12px)] overflow-y-auto flex flex-col gap-4 p-4 rounded-(--radius-sm) bg-(--surface) text-(--text) border border-(--border) shadow-lg text-ui"
          data-test="keyboard-panel"
          @keydown="onPanelKey"
        >
          <div class="flex items-center gap-3 flex-wrap">
            <span class="font-semibold flex-1">{{ t('desktop.keyboard.title') }}</span>
            <label class="flex items-center gap-2 text-small text-(--text-2)">
              {{ t('desktop.keyboard.layout.label') }}
              <select v-model="layout" class="rmm-input h-8! py-0! text-small" data-test="keyboard-layout">
                <option v-for="l in KEYBOARD_LAYOUTS" :key="l" :value="l">{{ t(`desktop.keyboard.layout.${l}`) }}</option>
              </select>
            </label>
          </div>

          <section class="flex flex-col gap-1.5">
            <h3 class="m-0 text-small font-semibold uppercase tracking-wide text-(--text-3)">{{ t('desktop.keyboard.held.title') }}</h3>
            <div class="flex gap-1.5 flex-wrap">
              <button
                v-for="m in MODIFIERS"
                :key="m"
                type="button"
                class="rmm-btn h-8!"
                :class="held.includes(m) ? 'rmm-btn--primary' : ''"
                :aria-pressed="held.includes(m)"
                :data-test="`keyboard-held-${m}`"
                @click="toggleHeld(m)"
              >{{ modifierLabel(m, kbOs, translate) }}</button>
            </div>
            <span class="text-small text-(--text-3)">{{ t('desktop.keyboard.held.hint') }}</span>
          </section>

          <section v-for="g in shortcutGroups" :key="g.group" class="flex flex-col gap-1.5">
            <h3 class="m-0 text-small font-semibold uppercase tracking-wide text-(--text-3)">{{ t(`desktop.keyboard.groups.${g.group}`) }}</h3>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-1">
              <button
                v-for="s in g.items"
                :key="s.id"
                type="button"
                class="flex items-center justify-between gap-3 px-2.5 py-1.5 rounded-(--radius-sm) border-none bg-transparent text-left text-(--text) cursor-pointer hover:bg-(--surface-2)"
                :data-test="`shortcut-${s.id}`"
                @click="sendShortcut(s.combo)"
              >
                <span class="min-w-0 truncate">{{ t(`desktop.keyboard.shortcuts.${s.id}`) }}</span>
                <kbd class="flex-none font-mono text-caption text-(--text-2) whitespace-nowrap">{{ s.label }}</kbd>
              </button>
            </div>
          </section>

          <form class="flex flex-col gap-1.5" data-test="keyboard-custom" @submit.prevent="sendCustom">
            <h3 class="m-0 text-small font-semibold uppercase tracking-wide text-(--text-3)">{{ t('desktop.keyboard.custom.title') }}</h3>
            <div class="flex items-center gap-1.5 flex-wrap">
              <button
                v-for="m in MODIFIERS"
                :key="m"
                type="button"
                class="rmm-btn h-8!"
                :class="customModifiers.includes(m) ? 'rmm-btn--primary' : ''"
                :aria-pressed="customModifiers.includes(m)"
                :data-test="`custom-mod-${m}`"
                @click="toggleCustomModifier(m)"
              >{{ modifierLabel(m, kbOs, translate) }}</button>
              <span class="text-(--text-3)">+</span>
              <select v-model="customKey" class="rmm-input h-8! py-0! w-auto!" :aria-label="t('desktop.keyboard.custom.key')" data-test="custom-key">
                <option value="">{{ t('desktop.keyboard.custom.noKey') }}</option>
                <option v-for="o in customKeyOptions" :key="o.value" :value="o.value">{{ o.label }}</option>
              </select>
              <button type="submit" class="rmm-btn rmm-btn--primary h-8!" :disabled="!customCombo" data-test="custom-send">{{ t('desktop.keyboard.custom.send') }}</button>
            </div>
            <span class="text-small text-(--text-3)" data-test="custom-preview">{{ customCombo ? t('desktop.keyboard.custom.preview', { combo: customLabel }) : t('desktop.keyboard.custom.hint') }}</span>
          </form>
        </div>
        <div
          v-if="encoderText || stats || latency !== null || rtt !== null"
          class="flex items-center gap-x-4 gap-y-1 flex-wrap px-4 py-1.5 border-b border-(--term-border) text-small text-(--term-text-3)"
          data-test="desktop-telemetry"
        >
          <span v-if="encoderText" data-test="desktop-encoder" :data-codec="encoderInfo?.codec" :data-hardware="encoderInfo?.hardware">{{ encoderText }}</span>
          <span v-if="stats" data-test="desktop-stats">{{ t('desktop.stats', { fps: stats.fps, kbps: stats.kbps, cpu: stats.cpu.toFixed(1) }) }}</span>
          <span v-if="latency !== null" data-test="desktop-latency">{{ t('desktop.latency', { ms: latency }) }}</span>
          <span v-if="rtt !== null" data-test="desktop-rtt">{{ t('desktop.rtt', { ms: rtt }) }}</span>
        </div>
        <div v-if="secureDesktop" role="status" class="px-4 py-2 text-small bg-(--term-warn)/15 text-(--term-warn)" data-test="secure-desktop">{{ t('desktop.secureDesktop') }}</div>
        <div v-if="consent === 'asking'" role="status" class="px-4 py-2 text-small bg-(--term-warn)/15 text-(--term-warn)" data-test="consent-asking">{{ t('desktop.consent.asking') }}</div>
        <div v-else-if="consent === 'granted'" role="status" class="px-4 py-2 text-small bg-(--term-warn)/15 text-(--term-warn)" data-test="consent-granted">{{ t('desktop.consent.granted') }}</div>
        <div v-else-if="consent === 'notified'" role="status" class="px-4 py-2 text-small bg-(--term-warn)/15 text-(--term-warn)" data-test="consent-notified">{{ t('desktop.consent.notified') }}</div>
        <div v-if="paused" role="status" class="px-4 py-2 text-small bg-(--term-warn)/15 text-(--term-warn)" data-test="control-paused">{{ t('desktop.android.paused') }}</div>
        <!-- Téléphone sans service d'accessibilité : le dire, et proposer de faire afficher l'écran d'activation. -->
        <div v-if="controlUnavailable && !viewOnly && phase === 'live'" role="status" class="flex items-center gap-2.5 flex-wrap px-4 py-2 text-small bg-(--term-warn)/15 text-(--term-warn)" data-test="control-unavailable">
          <RmmIcon name="touch-app" :size="16" />
          <span class="flex-1 min-w-0">{{ t('desktop.android.accessibility.unavailable') }}</span>
          <button type="button" class="h-11 min-[960px]:h-7 px-2.5 inline-flex items-center gap-1.5 whitespace-nowrap border-none rounded-(--radius-sm) bg-(--term-warn)/25 text-(--term-warn) text-small font-medium cursor-pointer hover:bg-(--term-warn)/35" data-test="request-accessibility" @click="requestAccessibility">{{ t('desktop.android.accessibility.request') }}</button>
        </div>
        <div v-if="unsupported" role="alert" class="px-4 py-2 text-small bg-(--err-soft)" data-test="desktop-unsupported">{{ t('desktop.unsupported') }}</div>
        <!-- Région toujours présente : un lecteur d'écran annonce ce qui y est ajouté. Au-dessus de l'image,
             sans la recouvrir ni masquer les commandes. -->
        <div role="status">
          <div v-if="showBlackScreen" class="flex items-start gap-2.5 px-4 py-2 text-small bg-(--term-warn)/15 text-(--term-warn)" data-test="black-screen">
            <RmmIcon name="info" :size="16" class="flex-none mt-0.5" />
            <span class="min-w-0">{{ blackScreenText }}</span>
          </div>
        </div>
        <canvas
          ref="canvas"
          tabindex="0"
          class="fb-block block w-full h-[70vh] object-contain outline-none cursor-default bg-black"
          :aria-label="android ? t('desktop.android.canvas', { name: machine.hostname }) : t('desktop.canvas', { name: machine.hostname })"
          data-test="desktop-canvas"
          @pointermove="onPointerMove"
          @pointerdown="onPointerButton($event, true)"
          @pointerup="onPointerButton($event, false)"
          @wheel="onWheel"
          @keydown="onKey($event, true)"
          @keyup="onKey($event, false)"
          @blur="onBlur"
          @contextmenu.prevent
        />
      </div>

      <!-- Téléphone : texte inséré dans le champ actif, et message affiché à l'utilisateur. -->
      <div v-if="android && phase === 'live'" class="grid gap-3 md:grid-cols-2" data-test="mobile-panel">
        <form class="flex flex-col gap-1.5" data-test="type-text-form" @submit.prevent="sendTypedText">
          <label class="rmm-label" for="desktop-type-text">{{ t('desktop.android.text.label') }}</label>
          <div class="flex gap-2">
            <input id="desktop-type-text" v-model="typedText" class="rmm-input flex-1 min-w-0" autocomplete="off" :disabled="inputSuspended" :placeholder="t('desktop.android.text.placeholder')" data-test="type-text">
            <button type="submit" class="rmm-btn" :disabled="!typedValid || inputSuspended" data-test="send-text"><RmmIcon name="keyboard" :size="18" />{{ t('desktop.android.text.send') }}</button>
          </div>
          <span class="text-small" :class="typedBytes > MAX_TYPED_TEXT_BYTES ? 'text-(--err)' : 'text-(--text-3)'">{{ t('desktop.android.text.hint', { bytes: typedBytes, max: MAX_TYPED_TEXT_BYTES }) }}</span>
        </form>
        <form class="flex flex-col gap-1.5" data-test="message-form" @submit.prevent="sendOperatorMessage">
          <label class="rmm-label" for="desktop-operator-message">{{ t('desktop.android.message.label') }}</label>
          <div class="flex gap-2">
            <input id="desktop-operator-message" v-model="operatorText" class="rmm-input flex-1 min-w-0" autocomplete="off" :placeholder="t('desktop.android.message.placeholder')" data-test="operator-message">
            <button type="submit" class="rmm-btn" :disabled="!operatorValid" data-test="send-message"><RmmIcon name="chat" :size="18" />{{ t('desktop.android.message.send') }}</button>
          </div>
          <span class="text-small" :class="operatorBytes > MAX_OPERATOR_MESSAGE_BYTES ? 'text-(--err)' : 'text-(--text-3)'">{{ t('desktop.android.message.hint', { bytes: operatorBytes, max: MAX_OPERATOR_MESSAGE_BYTES }) }}</span>
        </form>
      </div>

      <div v-if="remoteClipboard !== null" role="status" class="flex items-center gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) text-ui" data-test="remote-clipboard">
        <RmmIcon name="content-paste" :size="18" class="text-(--text-2)" />
        <span class="flex-1">{{ t('desktop.clipboard.received', { chars: remoteClipboard.length }) }}</span>
        <button type="button" class="rmm-btn h-8!" data-test="copy-remote-clipboard" @click="copyRemoteClipboard">{{ t('desktop.clipboard.copy') }}</button>
      </div>

      <div v-if="phase === 'ended' && end" role="status" class="flex items-center gap-2.5 flex-wrap px-3.5 py-3 rounded-(--radius-sm) text-ui" :class="endIsError ? 'bg-(--err-soft)' : 'bg-(--surface-2)'" data-test="desktop-end">
        <RmmIcon :name="reconnecting ? 'info' : endIsError ? 'error' : 'check-circle'" :size="18" :class="endIsError ? 'text-(--err)' : 'text-(--text-2)'" />
        <span class="flex-1" :data-reason="end.reason">{{ endText }}<span v-if="reconnecting" data-test="desktop-reconnecting">{{ ` ${t('desktop.reconnecting')}` }}</span></span>
        <button v-if="reconnecting" type="button" class="rmm-btn h-8!" data-test="desktop-reconnect-cancel" @click="cancelReconnect">{{ t('common.cancel') }}</button>
        <button type="button" class="rmm-btn h-8!" data-test="desktop-reopen" @click="open">{{ t('desktop.actions.reopen') }}</button>
      </div>
      <p v-if="notice" class="m-0 text-(--text-3) text-ui" role="status" data-test="desktop-notice">{{ notice }}</p>
    </div>
  </div>
</template>
