<script setup lang="ts">
// Section « Groupes d'appareils » de la barre latérale (maquette §2.1) : un lien par groupe vers la liste
// filtrée, avec « en ligne / total », et le bouton « Nouveau groupe » (capacité manage_machines).
const route = useRoute()
const { can } = useRmmMe()
const { groups, status, revision } = useMachineGroups()
const editor = useGroupEditor()
const api = useRmmClient()

const counts = ref<Record<string, { online: number; total: number }>>({})

async function loadCounts() {
  const list = groups.value.slice(0, 50)
  const entries = await Promise.all(
    list.map(async (g) => {
      try {
        const [all, online] = await Promise.all([
          api.GET('/machines', { params: { query: { group_id: g.id, limit: 1 } } }),
          api.GET('/machines', { params: { query: { group_id: g.id, status: 'online', limit: 1 } } }),
        ])
        if (!all.data || !online.data) return null
        return [g.id, { online: online.data.total, total: all.data.total }] as [string, { online: number; total: number }]
      } catch {
        return null
      }
    }),
  )
  counts.value = Object.fromEntries(entries.filter((e): e is [string, { online: number; total: number }] => e !== null))
}

watch([groups, revision], () => void loadCounts(), { immediate: true })

function isActive(id: string): boolean {
  return route.path === '/devices' && route.query.group === id
}
</script>

<template>
  <div class="flex flex-col gap-0.5">
    <div class="flex items-center justify-between pl-3 pr-1.5 pb-1.5">
      <span class="text-caption font-semibold tracking-[0.06em] uppercase text-(--side-text-2)">{{ $t('groups.sidebarTitle') }}</span>
      <button
        v-if="can('manage_machines')"
        type="button"
        class="rmm-touch size-6 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--side-text-2) cursor-pointer hover:bg-(--side-active) hover:text-(--side-text)"
        :title="$t('groups.new')"
        data-test="sidebar-new-group"
        @click="editor.create()"
      >
        <RmmIcon name="add" :size="18" />
      </button>
    </div>
    <NuxtLink
      v-for="g in groups"
      :key="g.id"
      :to="{ path: '/devices', query: { group: g.id } }"
      class="flex items-center gap-2.5 min-h-[34px] px-3 py-1.5 rounded-(--radius-sm) text-ui no-underline hover:no-underline hover:text-(--side-text)"
      :class="isActive(g.id) ? 'bg-(--side-active) text-(--side-active-text) font-semibold' : 'text-(--side-text-2)'"
    >
      <span class="flex-1 min-w-0 truncate">{{ g.name }}</span>
      <span v-if="counts[g.id]" class="font-mono text-caption opacity-75">{{ counts[g.id]?.online }}/{{ counts[g.id]?.total }}</span>
    </NuxtLink>
    <span v-if="status === 'success' && groups.length === 0" class="px-3 py-1.5 text-small text-(--side-text-2)">{{ $t('groups.sidebarEmpty') }}</span>
    <GroupEditorModal />
  </div>
</template>
