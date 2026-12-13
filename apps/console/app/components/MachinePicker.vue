<script setup lang="ts">
// Choix des machines d'une exécution : puces des machines retenues (point d'état, retrait) et liste
// cherchable des machines de l'organisation (`GET /machines?q=`), cases à cocher de la maquette.
// Facultatif (déploiements, lot 9) : `os` ne propose que les machines de ce système (`GET /machines?os=`),
// `accept` grise celles qui ne peuvent pas recevoir le contenu (distribution d'une autre famille).
import type { Schemas } from '@rmm/api-client'
import { onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import type { Machine } from '~/composables/useMachines'
import { useRmmClient } from '~/utils/rmm-client'

const selected = defineModel<Machine[]>({ required: true })
const props = withDefaults(defineProps<{ pageSize?: number; debounceMs?: number; os?: Schemas['OsFamilyDto']; accept?: (m: Machine) => boolean }>(), { pageSize: 50, debounceMs: 250, os: undefined, accept: undefined })

const { t } = useI18n()
const client = useRmmClient()
const query = ref('')
const results = ref<Machine[]>([])
const total = ref(0)
const loading = ref(false)
const failed = ref(false)

async function search() {
  loading.value = true
  try {
    const { data, error } = await client.GET('/machines', { params: { query: { q: query.value.trim() || undefined, os: props.os, limit: props.pageSize } } })
    failed.value = !!error
    results.value = data?.items ?? []
    total.value = data?.total ?? 0
  } catch {
    // API injoignable : message d'erreur de la liste.
    failed.value = true
    results.value = []
  } finally {
    loading.value = false
  }
}

let timer: ReturnType<typeof setTimeout> | undefined
watch(query, () => {
  clearTimeout(timer)
  timer = setTimeout(search, props.debounceMs)
})
onMounted(search)
watch(() => props.os, search)

const accepted = (m: Machine) => !props.accept || props.accept(m)

const isSelected = (m: Machine) => selected.value.some((s) => s.id === m.id)
function toggle(m: Machine) {
  selected.value = isSelected(m) ? selected.value.filter((s) => s.id !== m.id) : [...selected.value, m]
}
function remove(m: Machine) {
  selected.value = selected.value.filter((s) => s.id !== m.id)
}
function selectAllVisible() {
  const next = [...selected.value]
  for (const m of results.value) if (accepted(m) && !next.some((s) => s.id === m.id)) next.push(m)
  selected.value = next
}

const dot = (m: Machine) => (m.status === 'online' ? 'bg-(--ok)' : 'bg-(--text-3)')
</script>

<template>
  <div class="flex flex-col gap-2.5">
    <div v-if="selected.length" class="flex flex-wrap gap-1.5" data-test="selected-machines">
      <span v-for="m in selected" :key="m.id" class="inline-flex items-center gap-1.5 h-7 pl-2.5 pr-1 rounded-full bg-(--surface-2) text-ui" :data-machine="m.id">
        <span class="size-1.5 rounded-full" :class="dot(m)" />
        <span class="font-medium">{{ m.hostname }}</span>
        <span v-if="m.status !== 'online'" class="text-(--warn) text-small">{{ t('executions.machines.offline') }}</span>
        <button type="button" class="rmm-touch size-5 grid place-items-center rounded-full bg-transparent text-(--text-2) cursor-pointer hover:bg-(--border)" :title="t('executions.machines.remove')" @click="remove(m)">
          <RmmIcon name="close" :size="14" />
        </button>
      </span>
    </div>
    <!-- Au téléphone (#125, point 19), la recherche prend toute la ligne : son texte n'est plus coupé. -->
    <div class="flex items-center gap-2 max-sm:flex-wrap">
      <label class="flex-1 max-sm:basis-full flex items-center gap-2 h-10 px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3)">
        <RmmIcon name="search" :size="18" />
        <input v-model="query" type="search" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-ui" :placeholder="t('executions.machines.search')" :aria-label="t('executions.machines.search')">
      </label>
      <button type="button" class="rmm-btn h-10! max-sm:ml-auto" :disabled="!results.length" data-test="select-visible" @click="selectAllVisible">{{ t('executions.machines.selectVisible') }}</button>
    </div>
    <div class="flex flex-col border border-(--border) rounded-(--radius-sm) max-h-[260px] overflow-y-auto">
      <div v-if="failed" class="px-3 py-6 text-center text-ui text-(--text-2)">{{ t('executions.machines.loadError') }}</div>
      <div v-else-if="!loading && !results.length" class="px-3 py-6 text-center text-ui text-(--text-2)">{{ t('executions.machines.none') }}</div>
      <label
        v-for="(m, i) in results"
        :key="m.id"
        class="flex items-center gap-3 px-3 py-2.5"
        :class="[i ? 'border-t border-(--border)' : '', accepted(m) || isSelected(m) ? 'cursor-pointer hover:bg-(--surface-2)' : 'opacity-60 cursor-not-allowed']"
        :data-machine-row="m.id"
        :data-incompatible="accepted(m) ? undefined : 'true'"
      >
        <input type="checkbox" class="size-[18px] accent-(--accent)" :checked="isSelected(m)" :disabled="!accepted(m) && !isSelected(m)" @change="toggle(m)">
        <span class="size-2 rounded-full flex-none" :class="dot(m)" />
        <span class="flex-1 min-w-0 flex flex-col">
          <span class="text-ui font-medium truncate">{{ m.hostname }}</span>
          <span class="text-small text-(--text-2) truncate">{{ m.os_name ?? m.os_family ?? '' }}</span>
        </span>
        <span v-if="!accepted(m)" class="text-small text-(--warn)">{{ t('deployments.form.incompatibleRow') }}</span>
        <span class="text-small" :class="m.status === 'online' ? 'text-(--ok)' : 'text-(--text-3)'">{{ t(`executions.machineStatus.${m.status}`) }}</span>
      </label>
    </div>
    <span v-if="total > results.length" class="text-small text-(--text-3)">{{ t('executions.machines.more', { shown: results.length, total }) }}</span>
  </div>
</template>
