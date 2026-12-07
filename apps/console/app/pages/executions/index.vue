<script setup lang="ts">
// Exécutions de scripts (lot 2) : historique de l'organisation ; « Nouvelle exécution » ouvre le
// formulaire de lancement, chaque ligne le détail (sortie, code de retour, durée par machine).
import ExecutionHistory from '~/components/ExecutionHistory.vue'
import ExecutionsTabs from '~/components/ExecutionsTabs.vue'
import { useCapabilities } from '~/composables/useCapabilities'
import { SCHEDULER_AUTHOR } from '~/utils/scheduled-tasks'

const { t } = useI18n()
const { user } = useConsole()
const { has } = useCapabilities()

useBreadcrumbs(['nav.executions'])
useHead({ title: () => t('executions.title') })

// L'auteur d'une exécution est l'identifiant Better Auth : nom lu dans les membres de l'organisation.
const { data: members } = await useFetch<{ userId: string; name: string }[]>('/api/console/members', { key: 'console-members' })
function authorName(id: string): string {
  if (id === user.value?.id) return t('executions.history.you')
  if (id === SCHEDULER_AUTHOR) return t('scheduledTasks.author')
  return members.value?.find((m) => m.userId === id)?.name ?? id
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex items-end justify-between gap-6 flex-wrap">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('executions.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('executions.subtitle') }}</p>
      </div>
      <NuxtLink v-if="has('run_commands')" to="/executions/new" class="rmm-btn rmm-btn--primary no-underline hover:no-underline">
        <RmmIcon name="play-arrow" :size="18" />{{ $t('executions.new') }}
      </NuxtLink>
    </div>
    <ExecutionsTabs active="history" />
    <ExecutionHistory :author-name="authorName" />
  </div>
</template>
