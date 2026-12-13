<script setup lang="ts">
// Terminal interactif d'une machine (lot 2 critère 2 ; CDC §7.1 S8, §7.6, annexes C.3 et C.6 mode B).
// Rendu de la maquette (§3.6, onglet Terminal) : bloc sombre `--term-bg`, barre « shell — machine »,
// « Effacer », « Copier ». Le terminal lui-même est xterm.js ; le relais est décrit dans
// crates/server-relay/README.md (logique et trames : utils/terminal-session.ts, utils/relay-frames.ts).
// - Le contexte (SYSTEM ou utilisateur connecté) n'a pas de valeur par défaut : il est choisi
//   explicitement, puis affiché pendant toute la session.
// - Inviter un second technicien : un lien vers cette page avec l'identifiant de la session (pas de
//   jeton) ; la console de l'invité demande son propre jeton de spectateur.
// - Quitter la page ferme seulement cette jambe ; « Terminer la session » arrête le processus pour tous.
// - Session enregistrée (ADR 0024, réglage de l'organisation) : bandeau « Session enregistrée », d'après
//   `recorded` de la session ouverte ou du jeton de spectateur obtenu pour la rejoindre.
import type { Schemas } from '@rmm/api-client'
import type { FitAddon } from '@xterm/addon-fit'
import type { Terminal } from '@xterm/xterm'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'

import '@xterm/xterm/css/xterm.css'
import FormError from '~/components/FormError.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import RmmModal from '~/components/RmmModal.vue'
import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import { CONTEXTS, type ExecContext, type Shell } from '~/utils/execution-state'
import type { MoreMenuItem } from '~/utils/more-menu'
import { errorCode, useRmmClient } from '~/utils/rmm-client'
import { documentTerminalTheme } from '~/utils/terminal-theme'
import {
  connectViewer,
  inviteLink,
  openErrorKey,
  type TerminalEnd,
  type TerminalViewer,
  type ViewerAccess,
  type WebSocketFactory,
} from '~/utils/terminal-session'

type Machine = Schemas['MachineDto']

const props = withDefaults(
  defineProps<{
    machine: Machine
    /** Base de l'API (`…/api/v1`) : la jambe spectateur est servie sous la même origine. */
    apiBase: string
    /** Jeton Better Auth (`/api/auth/token`), passé en sous-protocole du WebSocket. */
    getToken: () => Promise<string>
    /** Session à rejoindre (lien d'invitation), au lieu d'en ouvrir une. */
    joinSessionId?: string | null
    createSocket?: WebSocketFactory
  }>(),
  { joinSessionId: null, createSocket: undefined },
)

const { t } = useI18n()
const client = useRmmClient()

const isWindows = computed(() => props.machine.os_family === 'windows')
const shells = computed<Shell[]>(() => (isWindows.value ? ['powershell', 'cmd'] : ['bash', 'sh']))
const shell = ref<Shell>(isWindows.value ? 'powershell' : 'bash')
const context = ref<ExecContext | null>(null)
const contextIcon: Record<ExecContext, string> = { system: 'shield', logged_on_user: 'person' }

type Phase = 'setup' | 'opening' | 'live' | 'ended'
const phase = ref<Phase>(props.joinSessionId ? 'opening' : 'setup')
/** Session affichée : shell et contexte connus seulement pour celle qu'on a ouverte. */
const session = ref<{ id: string; shell: Shell | null; context: ExecContext | null } | null>(null)
const setupError = ref<string | null>(null)
const end = ref<TerminalEnd | null>(null)
const exitCode = ref<number | null | undefined>(undefined)
const notice = ref<string | null>(null)
const inviteOpen = ref(false)
const confirmTerminate = ref(false)
/** Le contenu de la session est enregistré (annoncé par le serveur à l'ouverture ou à la jonction). */
const recorded = ref(false)

const host = ref<HTMLElement | null>(null)
const term = shallowRef<Terminal | null>(null)
let fit: FitAddon | null = null
let viewer: TerminalViewer | null = null
let observer: ResizeObserver | null = null
let unmounted = false

const DEFAULT_SIZE = { cols: 120, rows: 30 }

const title = computed(() => {
  const s = session.value?.shell ?? (session.value ? null : shell.value)
  return s ? t('terminal.title', { shell: t(`executions.shell.${s}`), name: props.machine.hostname }) : t('terminal.sharedTitle', { name: props.machine.hostname })
})
const shownContext = computed(() => (session.value ? session.value.context : context.value))
const link = computed(() => (session.value ? inviteLink(window.location.origin, props.machine.id, session.value.id) : ''))
const endText = computed(() => {
  const e = end.value
  if (!e) return ''
  if (e.reason === 'exited') return e.exitCode === null ? t('terminal.end.exited') : t('terminal.end.exitedCode', { code: e.exitCode })
  return t(`terminal.end.${e.reason}`)
})
const endIsError = computed(() => !!end.value && !['exited', 'terminated', 'closedByViewer'].includes(end.value.reason))

/** Charge xterm et son greffon d'ajustement (côté navigateur seulement). */
async function ensureTerminal(): Promise<Terminal | null> {
  if (term.value) return term.value
  await nextTick()
  if (!host.value || unmounted) return null
  const [{ Terminal: XTerm }, { FitAddon: Fit }] = await Promise.all([import('@xterm/xterm'), import('@xterm/addon-fit')])
  if (unmounted || !host.value) return null
  const instance = new XTerm({
    cursorBlink: true,
    convertEol: false,
    allowTransparency: true,
    fontFamily: "'Geist Mono', ui-monospace, monospace",
    fontSize: 13,
    lineHeight: 1.25,
    scrollback: 5000,
    // Couleurs : jetons `--term-*` et `--ansi-*` (utils/terminal-theme.ts) ; le fond est celui du bloc,
    // `--term-bg`, qui suit le thème clair ou sombre.
    theme: documentTerminalTheme(),
  })
  fit = new Fit()
  instance.loadAddon(fit)
  instance.open(host.value)
  instance.onData((data) => viewer?.sendInput(data))
  instance.onResize(({ cols, rows }) => viewer?.resize(cols, rows))
  term.value = instance
  if (typeof ResizeObserver !== 'undefined') {
    observer = new ResizeObserver(() => refit())
    observer.observe(host.value)
  }
  refit()
  return instance
}

function refit() {
  try {
    fit?.fit()
  } catch {
    // Conteneur pas encore mis en page : la taille par défaut reste en place.
  }
}

function currentSize(): { cols: number; rows: number } {
  const dims = fit?.proposeDimensions()
  if (dims && dims.cols > 0 && dims.rows > 0 && Number.isFinite(dims.cols) && Number.isFinite(dims.rows)) return { cols: dims.cols, rows: dims.rows }
  const t2 = term.value
  return t2 && t2.cols > 0 && t2.rows > 0 ? { cols: t2.cols, rows: t2.rows } : DEFAULT_SIZE
}

function resetTerminal() {
  exitCode.value = undefined
  end.value = null
  notice.value = null
  if (term.value) {
    term.value.reset()
    term.value.options.disableStdin = false
  }
}

async function connect(access: ViewerAccess) {
  let jwt: string
  try {
    jwt = await props.getToken()
  } catch {
    phase.value = 'ended'
    end.value = { reason: 'connectFailed', exitCode: null, canRejoin: true }
    return
  }
  if (unmounted) return
  viewer = connectViewer({
    apiBase: props.apiBase,
    viewer: access,
    jwt,
    getToken: props.getToken,
    size: currentSize(),
    createSocket: props.createSocket,
    handlers: {
      onOpen: () => {
        phase.value = 'live'
        term.value?.focus()
      },
      onData: (bytes) => term.value?.write(bytes),
      onExited: (code) => {
        exitCode.value = code
      },
      onEnd: (e) => {
        end.value = e
        phase.value = 'ended'
        if (term.value) term.value.options.disableStdin = true
        viewer = null
      },
    },
  })
}

/** Ouvre une nouvelle session sur la machine. */
async function open() {
  if (!context.value || phase.value === 'opening') return
  setupError.value = null
  phase.value = 'opening'
  resetTerminal()
  try {
    const instance = await ensureTerminal()
    if (!instance) return
    refit()
    const size = currentSize()
    const { data, error, response } = await client.POST('/machines/{id}/terminal-sessions', {
      params: { path: { id: props.machine.id } },
      body: { shell: shell.value, context: context.value, cols: size.cols, rows: size.rows },
    })
    if (!data) {
      setupError.value = t(`terminal.errors.${openErrorKey(response?.status, errorCode(error))}`)
      phase.value = 'setup'
      return
    }
    session.value = { id: data.session_id, shell: data.shell, context: data.context }
    recorded.value = data.recorded === true
    await connect(data.viewer)
  } catch {
    setupError.value = t('terminal.errors.generic')
    phase.value = 'setup'
  }
}

/** Rejoint une session existante (lien d'invitation, ou reconnexion après une coupure). */
async function join(sessionId: string) {
  setupError.value = null
  phase.value = 'opening'
  resetTerminal()
  const known = session.value?.id === sessionId ? session.value : null
  session.value = known ?? { id: sessionId, shell: null, context: null }
  try {
    const instance = await ensureTerminal()
    if (!instance) return
    const { data, error, response } = await client.POST('/terminal-sessions/{id}/viewers', { params: { path: { id: sessionId } } })
    if (!data) {
      end.value = null
      setupError.value = t(`terminal.errors.${openErrorKey(response?.status, errorCode(error), true)}`)
      session.value = null
      phase.value = 'setup'
      return
    }
    recorded.value = data.recorded === true
    await connect(data)
  } catch {
    setupError.value = t('terminal.errors.generic')
    session.value = null
    phase.value = 'setup'
  }
}

function newSession() {
  viewer?.leave()
  viewer = null
  session.value = null
  recorded.value = false
  resetTerminal()
  phase.value = 'setup'
}

function terminate() {
  confirmTerminate.value = false
  viewer?.terminate()
}

function clear() {
  term.value?.clear()
  term.value?.focus()
}

async function copyOutput() {
  const instance = term.value
  if (!instance) return
  instance.selectAll()
  const text = instance.getSelection()
  instance.clearSelection()
  try {
    await navigator.clipboard.writeText(text)
    notice.value = t('terminal.actions.copied')
  } catch {
    notice.value = t('terminal.actions.copyFailed')
  }
}

/** Actions secondaires de la barre, regroupées dans « ⋯ » au téléphone (#166 § 6) : « Terminer » reste visible. */
const secondaryActions = computed<MoreMenuItem[]>(() => [
  { label: t('terminal.actions.clear'), icon: 'i-material-symbols-mop-outline-rounded', test: 'terminal-more-clear', onSelect: clear },
  { label: t('terminal.actions.copy'), icon: 'i-material-symbols-content-copy-outline-rounded', test: 'terminal-more-copy', onSelect: () => void copyOutput() },
  ...(phase.value === 'live' && session.value
    ? [{ label: t('terminal.actions.invite'), icon: 'i-material-symbols-group-add-outline-rounded', test: 'terminal-more-invite', onSelect: () => { inviteOpen.value = true } }]
    : []),
])

async function copyInvite() {
  try {
    await navigator.clipboard.writeText(link.value)
    notice.value = t('terminal.invite.copied')
  } catch {
    notice.value = t('terminal.actions.copyFailed')
  }
}

onMounted(() => {
  if (props.joinSessionId) void join(props.joinSessionId)
})

onBeforeUnmount(() => {
  unmounted = true
  // Quitter la page ne coupe pas les autres spectateurs : la jambe seule est fermée.
  viewer?.leave()
  viewer = null
  observer?.disconnect()
  term.value?.dispose()
  term.value = null
})

defineExpose({ open, join, terminate })
</script>

<template>
  <div class="flex flex-col gap-4">
    <div v-if="phase === 'setup'" class="rmm-card p-6 flex flex-col gap-5" data-test="terminal-setup">
      <div class="flex flex-col gap-1">
        <h2 class="rmm-h2">{{ t('terminal.setup.title') }}</h2>
        <p class="m-0 text-(--text-2) text-ui">{{ t('terminal.setup.description', { name: machine.hostname }) }}</p>
      </div>

      <div v-if="machine.status !== 'online'" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="offline-hint">
        <RmmIcon name="cloud-off" :size="18" class="text-(--warn)" />
        <span>{{ t('terminal.setup.offline', { name: machine.hostname }) }}</span>
      </div>

      <div class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('terminal.setup.shell') }}</span>
        <div class="flex gap-0.5 p-[3px] rounded-[calc(var(--radius-sm)+3px)] bg-(--surface-2) self-start" role="radiogroup" :aria-label="t('terminal.setup.shell')">
          <button
            v-for="s in shells"
            :key="s"
            type="button"
            role="radio"
            :aria-checked="shell === s"
            class="flex items-center gap-1.5 h-11 min-[960px]:h-8 px-3.5 rounded-(--radius-sm) font-medium cursor-pointer"
            :class="shell === s ? 'bg-(--surface) text-(--text) shadow-(--shadow-sm)' : 'bg-transparent text-(--text-2)'"
            :data-shell="s"
            @click="shell = s"
          >
            <RmmIcon name="terminal" :size="17" />{{ t(`executions.shell.${s}`) }}
          </button>
        </div>
      </div>

      <div class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('terminal.setup.context') }}</span>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5" role="radiogroup" :aria-label="t('terminal.setup.context')">
          <button
            v-for="c in CONTEXTS"
            :key="c"
            type="button"
            role="radio"
            :aria-checked="context === c"
            class="flex items-start gap-3 p-3 rounded-(--radius-sm) border text-left cursor-pointer"
            :class="context === c ? 'border-(--accent) bg-(--accent-soft)' : 'border-(--border) bg-(--surface) hover:bg-(--surface-2)'"
            :data-context="c"
            @click="context = c"
          >
            <RmmIcon :name="contextIcon[c]" :size="20" :class="context === c ? 'text-(--accent-strong)' : 'text-(--text-2)'" />
            <span class="flex flex-col gap-0.5">
              <span class="font-semibold text-ui">{{ t(`executions.context.${c}`) }}</span>
              <span class="text-small text-(--text-2)">{{ t(`executions.context.${c}Help`) }}</span>
            </span>
          </button>
        </div>
        <span v-if="!context" class="text-small text-(--text-3)" data-test="context-required">{{ t('terminal.setup.contextRequired') }}</span>
      </div>

      <FormError :message="setupError" />

      <div class="flex items-center gap-3 flex-wrap">
        <button type="button" class="rmm-btn rmm-btn--primary" :disabled="!context" data-test="open-terminal" @click="open">
          <RmmIcon name="terminal" :size="18" />{{ t('terminal.setup.open') }}
        </button>
        <span class="text-small text-(--text-3)">{{ t('terminal.setup.audited') }}</span>
      </div>
    </div>

    <div v-show="phase !== 'setup'" class="flex flex-col gap-2.5">
      <div v-if="recorded" role="status" class="flex items-center gap-2.5 px-3.5 py-2.5 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="terminal-recorded">
        <RmmIcon name="info" :size="18" class="text-(--warn)" />
        <span>{{ t('terminal.recorded') }}</span>
      </div>
      <div class="rounded-(--radius) overflow-hidden bg-(--term-bg) border border-(--border)">
        <!-- Au téléphone, deux lignes : titre et contexte, puis état, « ⋯ » (effacer, copier, inviter) et
             « Terminer », en cibles de 44 px (#166 § 6). -->
        <div class="flex items-center gap-2.5 flex-wrap pl-4 pr-2.5 py-2 border-b border-(--term-border) text-(--term-text-2) text-ui" data-test="terminal-toolbar">
          <RmmIcon name="terminal" :size="18" />
          <span data-test="terminal-title">{{ title }}</span>
          <span
            class="inline-flex items-center gap-1 h-6 px-2 rounded-full bg-(--term-surface) text-small font-medium"
            :class="shownContext === 'system' ? 'text-(--term-warn)' : 'text-(--term-text-2)'"
            data-test="terminal-context"
          >
            <RmmIcon :name="shownContext ? contextIcon[shownContext] : 'group'" :size="14" />
            {{ shownContext ? t('terminal.contextBadge', { context: t(`executions.context.${shownContext}`) }) : t('terminal.sharedBadge') }}
          </span>
          <span class="text-small text-(--term-text-3)" data-test="terminal-status">{{ t(`terminal.status.${phase === 'setup' ? 'opening' : phase}`) }}</span>
          <div class="flex-1" />
          <button type="button" class="max-sm:hidden h-11 min-[960px]:h-9 px-2.5 border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) text-small cursor-pointer hover:bg-(--term-surface)" data-test="terminal-clear" @click="clear">{{ t('terminal.actions.clear') }}</button>
          <button type="button" class="max-sm:hidden h-11 min-[960px]:h-9 px-2.5 border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) text-small cursor-pointer hover:bg-(--term-surface)" data-test="terminal-copy" @click="copyOutput">{{ t('terminal.actions.copy') }}</button>
          <button v-if="phase === 'live' && session" type="button" class="max-sm:hidden h-11 min-[960px]:h-9 px-2.5 border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) text-small cursor-pointer hover:bg-(--term-surface)" data-test="terminal-invite" @click="inviteOpen = true">{{ t('terminal.actions.invite') }}</button>
          <RmmMoreMenu
            :items="secondaryActions"
            test="terminal-more"
            trigger-class="sm:hidden! size-11 grid place-items-center border-none rounded-(--radius-sm) bg-transparent text-(--term-text-2) cursor-pointer hover:bg-(--term-surface)"
          />
          <button v-if="phase === 'live'" type="button" class="h-11 min-[960px]:h-9 px-2.5 border-none rounded-(--radius-sm) bg-transparent text-(--term-err) text-small cursor-pointer hover:bg-(--term-surface)" data-test="terminal-terminate" @click="confirmTerminate = true">{{ t('terminal.actions.terminate') }}</button>
        </div>
        <div ref="host" class="fb-block h-[460px] px-3 py-2.5" data-test="terminal-host" />
      </div>

      <div v-if="phase === 'ended' && end" role="status" class="flex items-center gap-2.5 flex-wrap px-3.5 py-3 rounded-(--radius-sm) text-ui" :class="endIsError ? 'bg-(--err-soft)' : 'bg-(--surface-2)'" data-test="terminal-end">
        <RmmIcon :name="endIsError ? 'error' : 'check-circle'" :size="18" :class="endIsError ? 'text-(--err)' : 'text-(--text-2)'" />
        <span class="flex-1" :data-reason="end.reason">{{ endText }}</span>
        <button v-if="end.canRejoin && session" type="button" class="rmm-btn h-8!" data-test="terminal-rejoin" @click="join(session.id)">{{ t('terminal.actions.rejoin') }}</button>
        <button type="button" class="rmm-btn h-8!" data-test="terminal-new" @click="newSession">{{ t('terminal.actions.newSession') }}</button>
      </div>
      <p v-else-if="exitCode !== undefined" class="m-0 text-(--text-3) text-ui" data-test="terminal-exited">
        {{ exitCode === null ? t('terminal.end.exited') : t('terminal.end.exitedCode', { code: exitCode }) }}
      </p>
      <p v-if="notice" class="m-0 text-(--text-3) text-ui" role="status" data-test="terminal-notice">{{ notice }}</p>
    </div>

    <RmmModal
      v-model:open="inviteOpen"
      icon="group-add"
      width="520px"
      :title="t('terminal.invite.title')"
      :description="t('terminal.invite.description')"
      :primary-label="t('terminal.invite.copy')"
      @primary="copyInvite"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ t('terminal.invite.link') }}</span>
        <input :value="link" readonly class="rmm-input font-mono text-small" data-test="invite-link" @focus="($event.target as HTMLInputElement).select()">
      </label>
    </RmmModal>

    <RmmModal
      v-model:open="confirmTerminate"
      icon="stop-circle"
      danger
      width="480px"
      :title="t('terminal.terminate.title')"
      :description="t('terminal.terminate.description')"
      :primary-label="t('terminal.actions.terminate')"
      @primary="terminate"
    />
  </div>
</template>
