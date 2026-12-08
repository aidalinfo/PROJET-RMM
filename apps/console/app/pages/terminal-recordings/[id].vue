<script setup lang="ts">
// Relecture d'une session terminal enregistrée (ADR 0024) : métadonnées (`GET /terminal-recordings/{id}`),
// puis contenu complet (`GET /terminal-recordings/{id}/events`, lignes JSON ; chaque lecture est
// journalisée `terminal.recording.read` par le serveur). Capacité view_audit (owner, admin).
//
// - Relecture : xterm.js en lecture seule, à la taille initiale de la session puis à chaque
//   redimensionnement enregistré ; lecture, pause, vitesse 1× à 8×, retour au début, aller à la fin. Les
//   longues pauses sont raccourcies à 2 s (en temps de relecture).
// - Saisies : lignes tapées, par membre, horodatées ; découpées à chaque Entrée, contrôles rendus
//   visibles (^C, ⌫, flèches…). Les retours arrière et l'édition de ligne ne sont pas rejoués : la ligne
//   montre les touches frappées (utils/terminal-recording.ts).
// - Repères de troncature (plafond de taille, contenu perdu) listés avec leur instant.
import type { Schemas } from '@rmm/api-client'
import type { Terminal } from '@xterm/xterm'

import '@xterm/xterm/css/xterm.css'
import { apiErrorKey } from '~/utils/api-errors'
import { formatDateTime, intlLocale } from '~/utils/parc-format'
import { formatClock, parseRecording, recordingDuration, typedLines, type RecordingEvent, type RecordingHeader } from '~/utils/terminal-recording'

type Recording = Schemas['TerminalRecordingDto']

/** Une pause plus longue est raccourcie à cette durée (ms de relecture, avant la vitesse). */
const IDLE_CAP_MS = 2000
const SPEEDS = [1, 2, 4, 8] as const

const { t, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.events', 'audit.tabs.terminalSessions'])
useHead({ title: () => t('terminalRecordings.title') })

const id = computed(() => String(route.params.id))
const state = ref<'pending' | 'ready' | 'notFound' | 'error'>('pending')
const errorText = ref<string | null>(null)
const recording = ref<Recording | null>(null)
const header = ref<RecordingHeader | null>(null)
const events = shallowRef<RecordingEvent[]>([])
const tab = ref<'replay' | 'inputs'>('replay')
const allowed = computed(() => meStatus.value !== 'success' || can('view_audit'))

async function load() {
  state.value = 'pending'
  try {
    const meta = await api.GET('/terminal-recordings/{id}', { params: { path: { id: id.value } } })
    if (meta.response?.status === 404) {
      state.value = 'notFound'
      return
    }
    if (meta.error || !meta.data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(meta.error))
      return
    }
    recording.value = meta.data
    const content = await api.GET('/terminal-recordings/{id}/events', { params: { path: { id: id.value } }, parseAs: 'text' })
    if (content.error || typeof content.data !== 'string') {
      state.value = 'error'
      errorText.value = t(apiErrorKey(content.error))
      return
    }
    const parsed = parseRecording(content.data)
    header.value = parsed.header
    events.value = parsed.events
    state.value = 'ready'
    await nextTick()
    await ensureTerminal()
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
onMounted(() => {
  if (allowed.value) void load()
})

// ---- relecture

const host = ref<HTMLElement | null>(null)
const term = shallowRef<Terminal | null>(null)
let unmounted = false
const index = ref(0)
const position = ref(0)
const playing = ref(false)
const speed = ref<(typeof SPEEDS)[number]>(1)
let timer: ReturnType<typeof setTimeout> | undefined

const initialSize = computed(() => ({ cols: header.value?.width ?? recording.value?.cols ?? 80, rows: header.value?.height ?? recording.value?.rows ?? 24 }))
const duration = computed(() => recordingDuration(events.value))
const finished = computed(() => index.value >= events.value.length)

async function ensureTerminal(): Promise<Terminal | null> {
  if (term.value) return term.value
  await nextTick()
  if (!host.value || unmounted) return null
  const { Terminal: XTerm } = await import('@xterm/xterm')
  if (unmounted || !host.value) return null
  const instance = new XTerm({
    cols: initialSize.value.cols,
    rows: initialSize.value.rows,
    disableStdin: true,
    cursorBlink: false,
    convertEol: false,
    allowTransparency: true,
    fontFamily: "'Geist Mono', ui-monospace, monospace",
    fontSize: 13,
    lineHeight: 1.25,
    scrollback: 10000,
    theme: { background: '#00000000', foreground: '#dadee5', cursor: '#68d7a1', selectionBackground: '#ffffff40' },
  })
  instance.open(host.value)
  term.value = instance
  return instance
}

function apply(e: RecordingEvent) {
  const t2 = term.value
  if (!t2) return
  if (e.kind === 'o') t2.write(e.data)
  else if (e.kind === 'r') t2.resize(e.cols, e.rows)
}

/** Applique les événements échus, puis programme le suivant. */
function step() {
  const list = events.value
  while (index.value < list.length && (list[index.value] as RecordingEvent).t <= position.value) apply(list[index.value++] as RecordingEvent)
  if (index.value >= list.length) {
    playing.value = false
    position.value = duration.value
    return
  }
  const next = list[index.value] as RecordingEvent
  const wait = Math.min(next.t - position.value, IDLE_CAP_MS) / speed.value
  timer = setTimeout(() => {
    position.value = next.t
    if (playing.value) step()
  }, wait)
}

async function play() {
  if (!(await ensureTerminal())) return
  if (finished.value) restart()
  playing.value = true
  step()
}

function pause() {
  clearTimeout(timer)
  playing.value = false
}

function restart() {
  pause()
  term.value?.reset()
  term.value?.resize(initialSize.value.cols, initialSize.value.rows)
  index.value = 0
  position.value = 0
}

async function toEnd() {
  pause()
  if (!(await ensureTerminal())) return
  const list = events.value
  while (index.value < list.length) apply(list[index.value++] as RecordingEvent)
  position.value = duration.value
}

function setSpeed(value: (typeof SPEEDS)[number]) {
  speed.value = value
  // Le délai en cours est recalculé à la nouvelle vitesse.
  if (playing.value) {
    clearTimeout(timer)
    step()
  }
}

onBeforeUnmount(() => {
  unmounted = true
  clearTimeout(timer)
  term.value?.dispose()
  term.value = null
})

// ---- repères, fin du processus, saisies

const markers = computed(() => events.value.filter((e): e is Extract<RecordingEvent, { kind: 'm' }> => e.kind === 'm'))
const exit = computed(() => events.value.find((e): e is Extract<RecordingEvent, { kind: 'x' }> => e.kind === 'x') ?? null)
function markerText(m: Extract<RecordingEvent, { kind: 'm' }>): string {
  const time = formatClock(m.t)
  if (m.marker === 'output_limit') return t('terminalRecordings.replay.markers.output_limit', { time })
  if (m.marker === 'input_limit') return t('terminalRecordings.replay.markers.input_limit', { time })
  if (m.marker === 'dropped') return t('terminalRecordings.replay.markers.dropped', { time })
  return t('terminalRecordings.replay.markers.other', { time, marker: m.marker })
}

const lines = computed(() => typedLines(events.value))
const inputUser = ref('')
const inputUsers = computed(() => [...new Set(lines.value.map((l) => l.user))])
const shownLines = computed(() => (inputUser.value ? lines.value.filter((l) => l.user === inputUser.value) : lines.value))
const clock = computed(() => new Intl.DateTimeFormat(intlLocale(locale.value), { hour: '2-digit', minute: '2-digit', second: '2-digit' }))
function lineTime(ms: number): string {
  const start = recording.value ? new Date(recording.value.opened_at).getTime() : 0
  return clock.value.format(new Date(start + ms))
}

// Noms des membres : liste de l'organisation servie par la console ; à défaut, l'identifiant.
const members = ref<Record<string, string>>({})
onMounted(async () => {
  try {
    const list = await $fetch<{ userId: string; name: string; email: string }[]>('/api/console/members')
    members.value = Object.fromEntries(list.map((m) => [m.userId, m.name || m.email]))
  } catch {
    members.value = {}
  }
})
const memberName = (userId: string) => members.value[userId] ?? userId

const tabOptions = computed(() => [
  { value: 'replay', label: t('terminalRecordings.replay.tabs.replay'), icon: 'play-arrow' },
  { value: 'inputs', label: t('terminalRecordings.replay.tabs.inputs'), icon: 'keyboard' },
])
const tabModel = computed<string>({
  get: () => tab.value,
  set: (v: string) => {
    tab.value = v === 'inputs' ? 'inputs' : 'replay'
  },
})
const machineName = computed(() => recording.value?.machine_name ?? recording.value?.machine_id.slice(0, 8) ?? '')
</script>

<template>
  <div class="flex flex-col gap-5">
    <BackButton to="/terminal-recordings" />

    <div v-if="!allowed" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('parc.forbidden') }}</div>
    <div v-else-if="state === 'pending'" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <div v-else-if="state === 'notFound'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="not-found">{{ $t('terminalRecordings.replay.notFound') }}</div>
    <div v-else-if="state === 'error'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="load-error">
      {{ $t('terminalRecordings.replay.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <template v-else-if="recording">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1" data-test="replay-title">{{ $t('terminalRecordings.replay.title', { name: machineName }) }}</h1>
        <div class="flex gap-x-4 gap-y-1 flex-wrap text-ui text-(--text-2)">
          <span>{{ $t('terminalRecordings.replay.openedBy') }} : <strong data-test="replay-opened-by">{{ memberName(recording.opened_by) }}</strong></span>
          <span>{{ $t('terminalRecordings.replay.openedAt') }} : {{ formatDateTime(recording.opened_at, locale) }}</span>
          <span v-if="recording.closed_at">{{ $t('terminalRecordings.replay.closedAt') }} : {{ formatDateTime(recording.closed_at, locale) }}</span>
          <span v-else class="rmm-pill bg-(--accent-soft) text-(--accent-strong)">{{ $t('terminalRecordings.ongoing') }}</span>
          <span>{{ $t(`executions.shell.${recording.shell}`) }} · {{ $t('terminalRecordings.replay.context') }} : {{ $t(`executions.context.${recording.context}`) }}</span>
        </div>
        <p class="m-0 text-small text-(--text-3)" data-test="replay-audited">{{ $t('terminalRecordings.replay.audited') }}</p>
      </div>

      <div v-if="recording.truncated || header?.truncated || markers.length" role="status" class="flex flex-col gap-1 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="replay-truncated">
        <span class="flex items-center gap-2"><RmmIcon name="warning" :size="18" class="text-(--warn)" />{{ $t('terminalRecordings.replay.truncated') }}</span>
        <span v-for="(m, i) in markers" :key="i" class="pl-7" data-test="replay-marker">{{ markerText(m) }}</span>
      </div>

      <SegmentedControl v-model="tabModel" :options="tabOptions" class="self-start" data-test="replay-tabs" />

      <div v-show="tab === 'replay'" class="flex flex-col gap-2.5">
        <div class="rounded-(--radius) overflow-hidden bg-(--term-bg) border border-(--border)">
          <div class="flex items-center gap-2 flex-wrap pl-3 pr-2.5 py-2 border-b border-[oklch(1_0_0/.08)] text-[oklch(0.8_0.01_260)] text-ui">
            <button v-if="!playing" type="button" class="flex items-center gap-1 h-[30px] px-2.5 border-none rounded-(--radius-sm) bg-transparent text-inherit text-small cursor-pointer hover:bg-[oklch(1_0_0/.08)]" data-test="replay-play" @click="play">
              <RmmIcon name="play-arrow" :size="18" />{{ $t('terminalRecordings.replay.play') }}
            </button>
            <button v-else type="button" class="h-[30px] px-2.5 border-none rounded-(--radius-sm) bg-transparent text-inherit text-small cursor-pointer hover:bg-[oklch(1_0_0/.08)]" data-test="replay-pause" @click="pause">
              {{ $t('terminalRecordings.replay.pause') }}
            </button>
            <button type="button" class="flex items-center gap-1 h-[30px] px-2.5 border-none rounded-(--radius-sm) bg-transparent text-inherit text-small cursor-pointer hover:bg-[oklch(1_0_0/.08)]" data-test="replay-restart" @click="restart">
              <RmmIcon name="restart-alt" :size="18" />{{ $t('terminalRecordings.replay.restart') }}
            </button>
            <button type="button" class="flex items-center gap-1 h-[30px] px-2.5 border-none rounded-(--radius-sm) bg-transparent text-inherit text-small cursor-pointer hover:bg-[oklch(1_0_0/.08)]" data-test="replay-end" @click="toEnd">
              {{ $t('terminalRecordings.replay.toEnd') }}<RmmIcon name="chevron-right" :size="18" />
            </button>
            <span class="flex items-center gap-1 text-small" role="radiogroup" :aria-label="$t('terminalRecordings.replay.speed')">
              <button
                v-for="s in SPEEDS"
                :key="s"
                type="button"
                role="radio"
                :aria-checked="speed === s"
                class="h-[26px] px-2 border-none rounded-(--radius-sm) text-small cursor-pointer font-mono"
                :class="speed === s ? 'bg-[oklch(1_0_0/.16)] text-[oklch(0.95_0.01_260)]' : 'bg-transparent text-inherit hover:bg-[oklch(1_0_0/.08)]'"
                :data-test="`replay-speed-${s}`"
                @click="setSpeed(s)"
              >{{ s }}×</button>
            </span>
            <div class="flex-1" />
            <span class="font-mono text-small" data-test="replay-position">{{ $t('terminalRecordings.replay.position', { current: formatClock(position), total: formatClock(duration) }) }}</span>
          </div>
          <div class="overflow-auto px-3 py-2.5">
            <div ref="host" class="fb-block min-h-[420px]" data-test="replay-host" />
          </div>
        </div>
        <p v-if="exit && finished" class="m-0 text-(--text-3) text-ui" data-test="replay-exited">
          {{ exit.exitCode === null ? $t('terminalRecordings.replay.exitedNoCode') : $t('terminalRecordings.replay.exited', { code: exit.exitCode }) }}
        </p>
      </div>

      <div v-if="tab === 'inputs'" class="flex flex-col gap-3" data-test="replay-inputs">
        <p class="m-0 text-ui text-(--text-2)">{{ $t('terminalRecordings.replay.inputs.note') }}</p>
        <label v-if="inputUsers.length > 1" class="flex flex-col gap-1.5 self-start">
          <span class="rmm-label">{{ $t('terminalRecordings.replay.inputs.user') }}</span>
          <select v-model="inputUser" class="rmm-input w-auto! cursor-pointer" data-test="inputs-user">
            <option value="">{{ $t('terminalRecordings.replay.inputs.anyUser') }}</option>
            <option v-for="u in inputUsers" :key="u" :value="u">{{ memberName(u) }}</option>
          </select>
        </label>
        <div v-if="shownLines.length === 0" class="rmm-card px-5 py-10 text-center text-(--text-2)" data-test="inputs-empty">{{ $t('terminalRecordings.replay.inputs.empty') }}</div>
        <div v-else class="rmm-card overflow-x-auto">
          <table class="rmm-list w-full text-ui border-collapse">
            <thead class="rmm-list__head">
              <tr class="text-left text-(--text-2)">
                <th class="px-5 py-2.5 font-medium">{{ $t('terminalRecordings.replay.inputs.time') }}</th>
                <th class="px-3 py-2.5 font-medium">{{ $t('terminalRecordings.replay.inputs.user') }}</th>
                <th class="px-5 py-2.5 font-medium">{{ $t('terminalRecordings.replay.inputs.text') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(l, i) in shownLines" :key="i" class="rmm-list__row border-t border-(--border)" data-test="input-line">
                <td class="rmm-list__state px-5 py-2 font-mono whitespace-nowrap text-(--text-2)" data-test="input-time">{{ lineTime(l.t) }}</td>
                <td :data-label="$t('terminalRecordings.replay.inputs.user')" class="px-3 py-2 whitespace-nowrap" data-test="input-user">{{ memberName(l.user) }}</td>
                <td class="rmm-list__name rmm-list__title rmm-list__clamp px-5 py-2 font-mono whitespace-pre-wrap break-all" data-test="input-text">{{ l.text }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </template>
  </div>
</template>
