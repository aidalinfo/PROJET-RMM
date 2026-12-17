<script setup lang="ts">
// Détail d'un appareil (maquette §3.6) : en-tête (identité, état, groupe, système, agent), actions
// (changer de groupe, désactiver ou réactiver, supprimer), demande d'aide de l'utilisateur (lot 13) et
// onglets. Chaque onglet est une page
// enfant (`pages/devices/[id]/<onglet>.vue`) : un onglet des autres lots (bureau, fichiers) s'active de
// lui-même dès que sa page existe ; sinon il est affiché désactivé. Terminal, Scripts et Événements
// (journaux Windows) sont masqués sans leur capacité ; Événements et Correctifs, hors Windows.
import { DEVICE_CONTEXT, type DeviceMachine as Machine } from '~/composables/useDeviceContext'
import { useMachineGroups } from '~/composables/useMachineGroups'
import { apiErrorCode, apiErrorKey } from '~/utils/api-errors'
import { agentLacksDesktop, DESKTOP_OS_FAMILIES } from '~/utils/desktop-session'
import type { MoreMenuItem } from '~/utils/more-menu'

const { t } = useI18n()
const api = useRmmClient()
const route = useRoute()
const router = useRouter()
const toast = useToast()
const { can } = useRmmMe()
const { groups, groupName, reload: reloadGroups } = useMachineGroups()

const id = computed(() => String(route.params.id ?? ''))
const machine = ref<Machine | null>(null)
const state = ref<'pending' | 'success' | 'notFound' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load() {
  if (!machine.value) state.value = 'pending'
  try {
    const { data, error, response } = await api.GET('/machines/{id}', { params: { path: { id: id.value } } })
    if (error || !data) {
      state.value = response?.status === 404 || response?.status === 400 ? 'notFound' : 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    machine.value = data
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
watch(id, () => {
  machine.value = null
  void load()
}, { immediate: true })

provide(DEVICE_CONTEXT, { machine, reload: load })

const crumbs = useBreadcrumbs()
// « <organisation> › Appareils › <appareil> » (#202) : l'organisation est ajoutée par la coque ; « Appareils »
// ramène à la liste (au téléphone, c'est le retour affiché devant le nom), y compris pendant le chargement et
// sur une fiche introuvable, qui n'ont plus de lien « Retour ».
watchEffect(() => {
  crumbs.value = [{ key: 'nav.devices', to: '/devices' }, machine.value ? { text: machine.value.hostname } : { key: 'devices.detail.title' }]
})
useHead({ title: () => machine.value?.hostname ?? t('devices.detail.title') })

const osText = computed(() => {
  const m = machine.value
  if (!m) return ''
  return [m.os_name, m.os_version].filter(Boolean).join(' ') || (m.os_family ? t(`devices.os.${m.os_family}`) : t('devices.unknownOs'))
})

// Onglets : une page enfant par onglet ; un onglet sans page est affiché désactivé. Un onglet que le rôle
// ne permet pas (capacité absente) ou qui ne vaut pas pour le système de la machine est masqué.
type Capability = Parameters<typeof can>[0]
// Ordre par usage (#202) : Général, Bureau, Terminal, Fichiers, Scripts, Logiciels, Correctifs, Journaux.
// `notOn` : systèmes où l'onglet n'a pas d'objet (téléphone Android : ni terminal, ni fichiers, ni
// scripts, ADR 0020).
const TABS: readonly { key: string; icon: string; sub: string; capability?: Capability; osFamilies?: readonly string[]; notOn?: readonly string[] }[] = [
  { key: 'general', icon: 'info', sub: '' },
  // Bureau distant (lots 4 et 9) : Windows, et Linux en session X11 (une session Wayland est refusée par
  // l'agent avec un motif dédié) ; capacité « prise en main ».
  { key: 'desktop', icon: 'desktop-windows', sub: 'desktop', capability: 'remote_control', osFamilies: DESKTOP_OS_FAMILIES },
  { key: 'terminal', icon: 'terminal', sub: 'terminal', capability: 'open_terminal', notOn: ['android'] },
  { key: 'files', icon: 'folder', sub: 'files', capability: 'transfer_files', notOn: ['android'] },
  { key: 'scripts', icon: 'code', sub: 'scripts', capability: 'run_commands', notOn: ['android'] },
  { key: 'software', icon: 'apps', sub: 'software' },
  // Correctifs Windows (lot 5) : la liste ne demande que la consultation du parc ; rafraîchir et
  // installer exigent `install_patches` (masqués dans l'onglet).
  { key: 'updates', icon: 'update', sub: 'updates', osFamilies: ['windows'] },
  { key: 'events', icon: 'receipt-long', sub: 'events', capability: 'read_event_logs', osFamilies: ['windows'] },
]

const tabs = computed(() =>
  TABS.filter((tab) => (!tab.capability || can(tab.capability)) && (!tab.osFamilies || tab.osFamilies.includes(machine.value?.os_family ?? '')) && !tab.notOn?.includes(machine.value?.os_family ?? '')).map((tab) => {
    const to = tab.sub ? `/devices/${id.value}/${tab.sub}` : `/devices/${id.value}`
    const resolved = router.resolve(to)
    const leaf = resolved.matched[resolved.matched.length - 1]
    const enabled = tab.sub === '' ? true : !!leaf && leaf.path.endsWith(`/${tab.sub}`)
    const active = tab.sub === '' ? route.path.replace(/\/$/, '') === to : route.path.startsWith(to)
    return { ...tab, to, enabled, active }
  }),
)

// « Prendre la main » (en-tête) : mène à l'onglet Bureau, avec la règle de cet onglet (capacité
// `remote_control`, Windows et Linux, lue dans `TABS`) et la machine en ligne. Sinon, bouton désactivé
// dont l'infobulle donne la raison (clé i18n).
const DESKTOP_TAB = TABS.find((tab) => tab.key === 'desktop')
const remoteBlocker = computed<string | null>(() => {
  const m = machine.value
  if (!DESKTOP_TAB || (DESKTOP_TAB.capability && !can(DESKTOP_TAB.capability))) return 'desktop.forbidden'
  if (DESKTOP_TAB.osFamilies && !DESKTOP_TAB.osFamilies.includes(m?.os_family ?? '')) return 'desktop.unsupportedOs'
  // Fonctions annoncées par l'agent : sans `desktop`, il refuserait (agent trop ancien).
  if (agentLacksDesktop(m)) return 'desktop.agentLacksDesktop'
  if (m?.status !== 'online') return 'desktop.errors.offline'
  return null
})

// Motif court affiché sous le bouton désactivé (#125) : la raison se lit sans survoler l'infobulle.
const REMOTE_REASON_SHORT: Record<string, string> = {
  'desktop.forbidden': 'forbidden',
  'desktop.unsupportedOs': 'unsupportedOs',
  'desktop.agentLacksDesktop': 'agentLacksDesktop',
  'desktop.errors.offline': 'offline',
}
// « Indisponible : <raison> » (arbitrage du 9/12) ; le système nomme l'agent (« agent Linux à mettre à jour »).
const remoteReasonShort = computed(() => {
  const key = remoteBlocker.value ? REMOTE_REASON_SHORT[remoteBlocker.value] : undefined
  if (!key) return null
  const family = machine.value?.os_family ?? ''
  const os = ['windows', 'linux', 'macos', 'android'].includes(family) ? t(`devices.os.${family}`) : family
  return t(`devices.detail.remoteUnavailable.${key}`, { os })
})

// Demande d'aide de l'utilisateur (lot 13) : bandeau masqué sur l'onglet Bureau, où la prise en main la
// clôt ; la fiche est relue en le quittant.
const onDesktopTab = computed(() => route.path.startsWith(`/devices/${id.value}/desktop`))
watch(onDesktopTab, (now, before) => {
  if (before && !now) void load()
})

// Actions.
const menuItems = computed(() => {
  const m = machine.value
  if (!m) return []
  const items: MoreMenuItem[] = []
  if (can('manage_machines')) {
    items.push({ label: t('devices.detail.move'), icon: 'i-material-symbols-drive-file-move-outline-rounded', onSelect: openMove })
    items.push(
      m.disabled_at
        ? { label: t('devices.detail.enable'), icon: 'i-material-symbols-check-circle-outline-rounded', onSelect: () => void enable() }
        : { label: t('devices.detail.disable'), icon: 'i-material-symbols-block', onSelect: () => (confirmDisable.value = true) },
    )
  }
  items.push({ label: t('devices.detail.copyId'), icon: 'i-material-symbols-content-copy-outline-rounded', onSelect: () => void copyId() })
  if (can('manage_machines')) items.push({ label: t('devices.detail.delete'), icon: 'i-material-symbols-delete-outline-rounded', danger: true, onSelect: () => openDelete() })
  return items
})

async function copyId() {
  if (!machine.value) return
  try {
    await navigator.clipboard.writeText(machine.value.id)
    toast.add({ title: t('devices.detail.idCopied'), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch {
    toast.add({ title: t('parc.errors.generic'), color: 'error' })
  }
}

const actionPending = ref(false)
const actionError = ref<string | null>(null)

async function run(action: () => Promise<{ error?: unknown }>, success: string): Promise<boolean> {
  actionPending.value = true
  actionError.value = null
  try {
    const { error } = await action()
    if (error) {
      actionError.value = t(apiErrorKey(error))
      toast.add({ title: actionError.value, color: 'error' })
      return false
    }
    toast.add({ title: success, icon: 'i-material-symbols-check-circle-outline-rounded' })
    return true
  } catch (e) {
    actionError.value = t(apiErrorKey(e))
    toast.add({ title: actionError.value, color: 'error' })
    return false
  } finally {
    actionPending.value = false
  }
}

const confirmDisable = ref(false)
async function disable() {
  const m = machine.value
  if (!m) return
  const ok = await run(() => api.POST('/machines/{id}/disable', { params: { path: { id: m.id } } }), t('devices.detail.disabled', { name: m.hostname }))
  if (ok) {
    confirmDisable.value = false
    await load()
  }
}
async function enable() {
  const m = machine.value
  if (!m) return
  if (await run(() => api.POST('/machines/{id}/enable', { params: { path: { id: m.id } } }), t('devices.detail.enabled', { name: m.hostname }))) await load()
}

const moveOpen = ref(false)
const moveTarget = ref('')
function openMove() {
  moveTarget.value = machine.value?.group_id ?? ''
  moveOpen.value = true
}
async function move() {
  const m = machine.value
  if (!m || !moveTarget.value || moveTarget.value === m.group_id) return
  const ok = await run(() => api.PUT('/machines/{id}/group', { params: { path: { id: m.id } }, body: { group_id: moveTarget.value } }), t('devices.detail.moved', { name: m.hostname, group: groupName(moveTarget.value) }))
  if (ok) {
    moveOpen.value = false
    await Promise.all([load(), reloadGroups()])
  }
}

const deleteOpen = ref(false)
const deleteConfirm = ref('')
function openDelete() {
  deleteConfirm.value = ''
  actionError.value = null
  deleteOpen.value = true
}
async function remove() {
  const m = machine.value
  if (!m || deleteConfirm.value.trim() !== m.hostname) return
  const ok = await run(async () => {
    const res = await api.DELETE('/machines/{id}', { params: { path: { id: m.id } } })
    return { error: res.error && apiErrorCode(res.error) !== 'not_found' ? res.error : undefined }
  }, t('devices.detail.deleted', { name: m.hostname }))
  if (ok) {
    deleteOpen.value = false
    await reloadGroups()
    await navigateTo('/devices')
  }
}
</script>

<template>
  <div class="flex flex-col gap-7">
    <div v-if="state === 'notFound'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="not-found">{{ $t('devices.detail.notFound') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('devices.detail.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
    <div v-else-if="!machine" class="flex items-center gap-5" data-test="skeleton">
      <div class="size-16 rounded-(--radius) bg-(--surface-2)" />
      <div class="flex flex-col gap-2"><div class="h-6 w-56 rounded bg-(--surface-2)" /><div class="h-3 w-80 rounded bg-(--surface-2)" /></div>
    </div>
    <template v-else>
      <div class="flex items-center gap-5 flex-wrap">
        <DeviceIcon :os="machine.os_family" :online="machine.status === 'online'" :disabled="!!machine.disabled_at" size="lg" />
        <div class="flex-1 min-w-[260px] flex flex-col gap-2">
          <h1 class="rmm-h1" data-test="hostname">{{ machine.hostname }}</h1>
          <div class="flex items-center gap-4 flex-wrap text-(--text-2) text-ui">
            <DeviceStatusPill :status="machine.status" :disabled="!!machine.disabled_at" />
            <span class="flex items-center gap-1.5"><RmmIcon name="folder" :size="16" />{{ groupName(machine.group_id) }}</span>
            <span>{{ osText }}</span>
            <span class="font-mono">{{ $t('devices.detail.agentVersion', { version: machine.agent_version }) }}</span>
          </div>
        </div>
        <div class="flex items-start gap-2.5 flex-wrap">
          <NuxtLink
            v-if="remoteBlocker === null"
            :to="`/devices/${id}/desktop`"
            class="rmm-btn rmm-btn--primary no-underline hover:no-underline"
            data-test="remote-control"
          >
            <RmmIcon name="screen-share" :size="18" />{{ $t('devices.detail.remote') }}
          </NuxtLink>
          <span v-else class="flex flex-col items-center gap-1">
            <!-- Visible mais désactivé : la raison complète au survol (title) et pour les lecteurs d'écran
                 (nom accessible), le bouton reste atteignable au clavier ; la raison courte se lit dessous. -->
            <span
              class="rmm-btn rmm-btn--primary opacity-45 cursor-not-allowed hover:filter-none"
              role="button"
              tabindex="0"
              :title="$t(remoteBlocker)"
              :aria-label="`${$t('devices.detail.remote')} · ${$t(remoteBlocker)}`"
              aria-disabled="true"
              :data-reason="remoteBlocker"
              data-test="remote-control"
            >
              <RmmIcon name="screen-share" :size="18" />{{ $t('devices.detail.remote') }}
            </span>
            <span v-if="remoteReasonShort" class="text-small text-(--text-3)" :title="$t(remoteBlocker)" aria-hidden="true" data-test="remote-reason">{{ remoteReasonShort }}</span>
          </span>
          <RmmMoreMenu :items="menuItems" :label="$t('devices.detail.more')" />
        </div>
      </div>

      <div v-if="machine.disabled_at" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="disabled-banner">
        <RmmIcon name="block" :size="18" class="text-(--warn)" />
        <span class="flex-1">{{ $t('devices.detail.disabledBanner') }}</span>
        <button v-if="can('manage_machines')" type="button" class="rmm-btn h-8!" :disabled="actionPending" data-test="enable" @click="enable">{{ $t('devices.detail.enable') }}</button>
      </div>

      <HelpRequestBanner v-if="!onDesktopTab" :machine="machine" :remote-blocker="remoteBlocker" @closed="load" />

      <ScrollTabs :label="$t('devices.detail.tabs')">
        <template v-for="tab in tabs" :key="tab.key">
          <NuxtLink
            v-if="tab.enabled"
            :to="tab.to"
            class="flex items-center gap-2 h-11 px-3.5 -mb-px border-b-2 whitespace-nowrap no-underline hover:no-underline hover:text-(--text)"
            :class="tab.active ? 'border-(--accent) text-(--text) font-semibold' : 'border-transparent text-(--text-2) font-medium'"
            :aria-current="tab.active ? 'page' : undefined"
            :data-test="`tab-${tab.key}`"
          >
            <RmmIcon :name="tab.icon" :size="18" />{{ $t(`devices.tabs.${tab.key}`) }}
          </NuxtLink>
          <span
            v-else
            class="flex items-center gap-2 h-11 px-3.5 -mb-px border-b-2 border-transparent whitespace-nowrap text-(--text-2) font-medium opacity-45 cursor-not-allowed"
            :title="$t('nav.comingSoon')"
            aria-disabled="true"
            :data-test="`tab-${tab.key}`"
          >
            <RmmIcon :name="tab.icon" :size="18" />{{ $t(`devices.tabs.${tab.key}`) }}
          </span>
        </template>
      </ScrollTabs>

      <NuxtPage />
    </template>

    <RmmModal
      v-model:open="confirmDisable"
      icon="block"
      danger
      width="480px"
      :title="$t('devices.detail.disableTitle', { name: machine?.hostname ?? '' })"
      :description="$t('devices.detail.disableDescription')"
      :primary-label="$t('devices.detail.disable')"
      :primary-disabled="actionPending"
      @primary="disable"
    />

    <RmmModal
      v-model:open="moveOpen"
      icon="drive-file-move"
      width="480px"
      :title="$t('devices.detail.move')"
      :description="$t('devices.detail.moveDescription', { name: machine?.hostname ?? '' })"
      :primary-label="$t('devices.move.submit')"
      :primary-disabled="!moveTarget || moveTarget === machine?.group_id || actionPending"
      @primary="move"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('devices.move.target') }}</span>
        <select v-model="moveTarget" class="rmm-input cursor-pointer" data-test="move-target">
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
      </label>
    </RmmModal>

    <RmmModal
      v-model:open="deleteOpen"
      icon="delete-forever"
      danger
      width="500px"
      :title="$t('devices.detail.deleteTitle', { name: machine?.hostname ?? '' })"
      :description="$t('devices.detail.deleteDescription')"
      :primary-label="$t('devices.detail.delete')"
      :primary-disabled="deleteConfirm.trim() !== machine?.hostname || actionPending"
      @primary="remove"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('devices.detail.deleteConfirm', { name: machine?.hostname ?? '' }) }}</span>
        <input v-model="deleteConfirm" class="rmm-input font-mono" autocomplete="off" data-test="delete-confirm">
      </label>
      <FormError :message="actionError" />
    </RmmModal>
  </div>
</template>
