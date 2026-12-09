<script setup lang="ts">
// Détail d'une exécution : auteur, shell, contexte (affiché en clair, lot 2 critère 4), délai, script,
// puis le suivi par machine (en direct tant qu'elle n'est pas terminée), avec l'annulation. Une
// exécution née d'une demande d'un agent IA (MCP v2) dit qui l'a proposée et qui l'a validée ; un passage
// d'une tâche planifiée dit « par une tâche planifiée », avec un lien vers la tâche (recette du 9/12, écart Q).
// Largeur de lecture `max-w-read` (1 080 px, écart N).
import type { Schemas } from '@rmm/api-client'

import ExecutionLive from '~/components/ExecutionLive.vue'
import { errorCode, useRmmClient } from '~/utils/rmm-client'
import { SCHEDULER_AUTHOR } from '~/utils/scheduled-tasks'

const { t, locale } = useI18n()
const route = useRoute()
const client = useRmmClient()
const { user } = useConsole()

useBreadcrumbs(['nav.executions', 'executions.detail.crumb'])
useHead({ title: () => t('executions.detail.crumb') })

const id = computed(() => String(route.params.id))
const execution = ref<Schemas['ExecutionDto'] | null>(null)
const loadError = ref<string | null>(null)

async function load() {
  loadError.value = null
  try {
    const { data, error } = await client.GET('/executions/{id}', { params: { path: { id: id.value } } })
    execution.value = data ?? null
    if (!data) loadError.value = errorCode(error) === 'not_found' ? t('executions.live.notFound') : t('executions.history.loadErrorOne')
  } catch {
    loadError.value = t('executions.history.loadErrorOne')
  }
}
await load()
watch(id, load)

const { data: members } = await useFetch<{ userId: string; name: string }[]>('/api/console/members', { key: 'console-members' })
const author = computed(() => {
  const a = execution.value?.author
  if (!a) return ''
  if (a === user.value?.id) return t('executions.history.you')
  return members.value?.find((m) => m.userId === a)?.name ?? a
})
const byScheduler = computed(() => execution.value?.author === SCHEDULER_AUTHOR)
const dateFmt = computed(() => new Intl.DateTimeFormat(locale.value === 'en' ? 'en-GB' : 'fr-FR', { dateStyle: 'long', timeStyle: 'medium' }))
</script>

<template>
  <div class="flex flex-col gap-6 max-w-read">
    <BackButton to="/executions" />
    <ErrorState v-if="loadError" card :title="loadError" @retry="load" />
    <template v-else-if="execution">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('executions.detail.title') }}</h1>
        <p v-if="byScheduler" class="m-0 text-(--text-2)" data-test="subtitle">
          {{ $t('executions.detail.subtitleScheduled', { date: dateFmt.format(new Date(execution.created_at)) }) }}
          <NuxtLink v-if="execution.scheduled_task_id" :to="`/scheduled-tasks/${execution.scheduled_task_id}`" data-test="scheduled-task-link">{{ $t('executions.detail.scheduledTask') }}</NuxtLink>
          <template v-else>{{ $t('executions.detail.scheduledTask') }}</template>
        </p>
        <p v-else class="m-0 text-(--text-2)" data-test="subtitle">{{ $t('executions.detail.subtitle', { date: dateFmt.format(new Date(execution.created_at)), author }) }}</p>
      </div>
      <ExecutionAiOrigin v-if="execution.ai_action_request_id" :request-id="execution.ai_action_request_id" :author="execution.author" />
      <div class="rmm-card p-5 grid grid-cols-[repeat(auto-fit,minmax(180px,1fr))] gap-4">
        <div class="flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('executions.history.context') }}</span>
          <span class="flex items-center gap-1.5 font-semibold" data-test="context"><RmmIcon :name="execution.context === 'system' ? 'shield' : 'person'" :size="18" class="text-(--accent-strong)" />{{ $t(`executions.context.${execution.context}`) }}</span>
        </div>
        <div class="flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('executions.history.shell') }}</span>
          <span class="font-semibold">{{ $t(`executions.shell.${execution.shell}`) }}</span>
        </div>
        <div class="flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('executions.launch.timeout') }}</span>
          <span class="font-mono">{{ $t('executions.detail.timeout', { n: execution.timeout_secs }) }}</span>
        </div>
        <div class="flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('executions.detail.source') }}</span>
          <span>{{ execution.script_id ? $t('executions.launch.sources.library') : $t('executions.launch.sources.inline') }}</span>
        </div>
      </div>
      <details class="rmm-card overflow-hidden">
        <summary class="px-5 py-3 cursor-pointer font-medium">{{ $t('executions.detail.script') }}</summary>
        <div class="px-5 py-3 border-t border-(--border)"><ScriptViewer :script="execution.script" /></div>
      </details>
      <ExecutionLive :execution-id="execution.id" />
    </template>
  </div>
</template>
