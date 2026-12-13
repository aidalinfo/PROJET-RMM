<script setup lang="ts">
// Fenêtres de maintenance (lot 5 critère 3) : un déploiement rattaché à une fenêtre ne démarre qu'à
// l'intérieur. Chaque fenêtre affiche ses heures **dans son fuseau**, et sa prochaine ouverture.
import type { Schemas } from '@rmm/api-client'

import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import { apiErrorKey } from '~/utils/api-errors'
import type { MoreMenuItem } from '~/utils/more-menu'
import { formatInZone, inUseErrorKey, WEEKDAYS, windowEnd } from '~/utils/packages'

type Window = Schemas['MaintenanceWindowDto']

const { t, locale } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.packages', 'packages.tabs.windows'])
useHead({ title: () => t('maintenance.title') })

const items = ref<Window[]>([])
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load() {
  try {
    const { data, error } = await api.GET('/maintenance-windows', { params: { query: { limit: 200 } } })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    items.value = data.items
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
onMounted(load)

function daysText(w: Window): string {
  if (w.days.length === 7) return t('maintenance.everyDay')
  return WEEKDAYS.filter((d) => w.days.includes(d)).map((d) => t(`maintenance.daysShort.${d}`)).join(' · ')
}
function hoursText(w: Window): string {
  const end = windowEnd(w.start_time, w.duration_minutes)
  return t(end.nextDay ? 'maintenance.hoursNextDay' : 'maintenance.hours', { start: w.start_time, end: end.time })
}

const editorOpen = ref(false)
const editing = ref<Window | null>(null)
function openEditor(w: Window | null) {
  editing.value = w
  editorOpen.value = true
}
async function onSaved(w: Window) {
  toast.add({ title: t('maintenance.saved', { name: w.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  await load()
}

const deleting = ref<Window | null>(null)
const deleteOpen = computed({ get: () => deleting.value !== null, set: (v) => { if (!v) deleting.value = null } })
const deletePending = ref(false)
const deleteError = ref<string | null>(null)
// Modifier et Supprimer dans le « ⋯ » de la ligne (#125) : Supprimer jamais en icône seule, en dernier,
// en rouge, confirmé par une fenêtre qui nomme la fenêtre de maintenance.
function rowMenu(w: Window): MoreMenuItem[] {
  return [
    { label: t('maintenance.edit'), icon: 'i-material-symbols-edit-outline-rounded', test: 'edit-window', onSelect: () => openEditor(w) },
    { label: t('maintenance.deleteAction'), icon: 'i-material-symbols-delete-outline-rounded', danger: true, test: 'delete-window', onSelect: () => askDelete(w) },
  ]
}

function askDelete(w: Window) {
  deleteError.value = null
  deleting.value = w
}
async function remove() {
  const w = deleting.value
  if (!w || deletePending.value) return
  deletePending.value = true
  deleteError.value = null
  try {
    const { error } = await api.DELETE('/maintenance-windows/{id}', { params: { path: { id: w.id } } })
    if (error) {
      deleteError.value = t(inUseErrorKey(error, 'maintenance.inUse'))
      return
    }
    toast.add({ title: t('maintenance.deleted', { name: w.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    deleting.value = null
    await load()
  } catch (e) {
    deleteError.value = t(apiErrorKey(e))
  } finally {
    deletePending.value = false
  }
}

const cols = 'grid-cols-[minmax(180px,1.2fr)_minmax(160px,1fr)_minmax(150px,1fr)_minmax(150px,1fr)_minmax(200px,1.2fr)_80px]'
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="rmm-page-head" data-test="page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('maintenance.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('maintenance.subtitle') }}</p>
      </div>
      <button v-if="can('manage_packages')" type="button" class="rmm-btn rmm-btn--primary" data-test="new-window" @click="openEditor(null)">
        <RmmIcon name="add" :size="18" />{{ $t('maintenance.new') }}
      </button>
    </div>
    <PackagesTabs active="windows" />

    <div v-if="meStatus === 'success' && !can('view_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
    <div v-else class="rmm-card overflow-x-auto">
      <div class="min-w-[960px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ $t('maintenance.columns.name') }}</span><span>{{ $t('maintenance.columns.days') }}</span><span>{{ $t('maintenance.columns.hours') }}</span><span>{{ $t('maintenance.columns.timezone') }}</span><span>{{ $t('maintenance.columns.next') }}</span><span />
        </div>
        <ErrorState v-if="state === 'error'" :title="$t('maintenance.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
        <div v-else-if="state === 'pending'" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
        <div v-else-if="!items.length" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('maintenance.empty') }}</div>
        <div v-for="w in items" :key="w.id" class="rmm-list__row grid gap-4 items-center px-5 py-3.5 border-b border-(--border) text-ui" :class="cols" data-test="window-row">
          <span class="font-medium truncate">{{ w.name }}</span>
          <span class="text-(--text-2)" :data-label="$t('maintenance.columns.days')">{{ daysText(w) }}</span>
          <span class="font-mono" :data-label="$t('maintenance.columns.hours')" data-test="window-hours">{{ hoursText(w) }}</span>
          <span class="font-mono text-(--text-2)" :data-label="$t('maintenance.columns.timezone')" data-test="window-timezone">{{ w.timezone }}</span>
          <span class="text-(--text-2)" :data-label="$t('maintenance.columns.next')">{{ w.next_opening_at ? formatInZone(w.next_opening_at, w.timezone, locale) : $t('maintenance.noNext') }}</span>
          <span class="rmm-list__actions flex justify-end gap-1">
            <RmmMoreMenu v-if="can('manage_packages')" :items="rowMenu(w)" :label="t('common.moreNamed', { name: w.name })" trigger-class="size-11 min-[960px]:size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" />
          </span>
        </div>
      </div>
    </div>

    <MaintenanceWindowModal v-model:open="editorOpen" :current="editing" @saved="onSaved" />

    <RmmModal
      v-model:open="deleteOpen"
      icon="delete"
      danger
      width="480px"
      :title="$t('maintenance.deleteTitle', { name: deleting?.name ?? '' })"
      :description="$t('maintenance.deleteDescription')"
      :primary-label="$t('maintenance.deleteAction')"
      :primary-disabled="deletePending"
      @primary="remove"
    >
      <FormError :message="deleteError" />
    </RmmModal>
  </div>
</template>
