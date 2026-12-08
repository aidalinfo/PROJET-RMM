<script setup lang="ts">
// Historique des exécutions de l'organisation (`GET /executions`), de la plus récente à la plus
// ancienne, 25 par page ; chaque ligne mène au détail (sortie, code de retour, durée par machine).
// `scheduledTaskId` : seulement les passages de cette tâche planifiée.
import type { Schemas } from '@rmm/api-client'
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import { useRmmClient } from '~/utils/rmm-client'

const props = withDefaults(defineProps<{ pageSize?: number; authorName?: (id: string) => string; scheduledTaskId?: string }>(), { pageSize: 25, authorName: undefined, scheduledTaskId: undefined })
const { t, locale } = useI18n()
const client = useRmmClient()

const items = ref<Schemas['ExecutionDto'][]>([])
const offset = ref(0)
const nextOffset = ref<number | null>(null)
const loading = ref(true)
const failed = ref(false)

async function load(at: number) {
  loading.value = true
  try {
    const { data, error } = await client.GET('/executions', { params: { query: { limit: props.pageSize, offset: at || undefined, scheduled_task_id: props.scheduledTaskId } } })
    failed.value = !!error
    items.value = data?.items ?? []
    nextOffset.value = data?.next_offset ?? null
    offset.value = at
  } catch {
    // API injoignable : état d'erreur avec « Réessayer ».
    failed.value = true
    items.value = []
  } finally {
    loading.value = false
  }
}
onMounted(() => load(0))

const dateFmt = computed(() => new Intl.DateTimeFormat(locale.value === 'en' ? 'en-GB' : 'fr-FR', { dateStyle: 'medium', timeStyle: 'short' }))
const firstLine = (script: string) => script.split(/\r?\n/).find((l) => l.trim())?.trim() ?? ''
const page = computed(() => Math.floor(offset.value / props.pageSize) + 1)
const cols = 'grid-cols-[150px_minmax(240px,2fr)_120px_170px_minmax(120px,1fr)_24px]'
</script>

<template>
  <div class="flex flex-col gap-3">
    <div class="rmm-card overflow-x-auto">
      <div class="min-w-[900px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ t('executions.history.date') }}</span><span>{{ t('executions.history.script') }}</span><span>{{ t('executions.history.shell') }}</span><span>{{ t('executions.history.context') }}</span><span>{{ t('executions.history.author') }}</span><span />
        </div>
        <div v-if="failed" class="px-5 py-16 text-center text-(--text-2)">
          {{ t('executions.history.loadError') }}
          <button type="button" class="rmm-btn ml-3" @click="load(offset)">{{ t('common.retry') }}</button>
        </div>
        <template v-else-if="loading && !items.length">
          <div v-for="i in 4" :key="i" class="rmm-list__row rmm-list__row--dense grid gap-4 items-center px-5 border-b border-(--border)" :class="cols">
            <div class="h-3 w-24 rounded bg-(--surface-2)" /><div class="h-3 w-48 rounded bg-(--surface-2)" /><div class="h-3 w-16 rounded bg-(--surface-2)" /><div class="h-3 w-24 rounded bg-(--surface-2)" /><div class="h-3 w-20 rounded bg-(--surface-2)" /><span />
          </div>
        </template>
        <div v-else-if="!items.length" class="px-5 py-16 text-center text-(--text-2)">{{ t('executions.history.empty') }}</div>
        <NuxtLink
          v-for="e in items"
          :key="e.id"
          :to="`/executions/${e.id}`"
          class="rmm-list__row rmm-list__row--dense grid gap-4 items-center px-5 border-b border-(--border) text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
          :class="cols"
          :data-execution="e.id"
        >
          <span class="text-ui text-(--text-2)">{{ dateFmt.format(new Date(e.created_at)) }}</span>
          <span class="font-mono text-ui truncate" :data-label="t('executions.history.script')">{{ firstLine(e.script) }}</span>
          <span :data-label="t('executions.history.shell')"><span class="rmm-pill bg-(--surface-2) text-(--text)">{{ t(`executions.shell.${e.shell}`) }}</span></span>
          <span class="flex items-center gap-1.5 text-ui" :data-label="t('executions.history.context')"><RmmIcon :name="e.context === 'system' ? 'shield' : 'person'" :size="16" class="text-(--text-2)" />{{ t(`executions.context.${e.context}`) }}</span>
          <span class="text-ui text-(--text-2) truncate" :data-label="t('executions.history.author')">{{ authorName ? authorName(e.author) : e.author }}</span>
          <RmmIcon name="chevron-right" :size="18" class="rmm-list__desktop text-(--text-3)" />
        </NuxtLink>
      </div>
    </div>
    <div class="flex items-center justify-end gap-2 text-ui text-(--text-2)">
      <span class="font-mono">{{ t('executions.history.page', { page }) }}</span>
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="offset === 0 || loading" :title="t('executions.history.previous')" @click="load(Math.max(0, offset - pageSize))">
        <RmmIcon name="chevron-left" :size="18" />
      </button>
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="nextOffset === null || loading" :title="t('executions.history.next')" @click="nextOffset !== null && load(nextOffset)">
        <RmmIcon name="chevron-right" :size="18" />
      </button>
    </div>
  </div>
</template>
