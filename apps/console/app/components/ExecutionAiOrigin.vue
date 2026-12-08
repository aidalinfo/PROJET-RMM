<script setup lang="ts">
// Origine d'une exécution née d'une demande d'un agent IA (MCP v2, spec 2026-11-30-mcp-v2-actions §4.8) :
// « Proposée par <application> (agent IA), validée par <personne> », avec le lien vers la demande. La
// demande est relue pour les noms ; illisible (droits, organisation), les identifiants restent affichés.
import type { Schemas } from '@rmm/api-client'

const props = defineProps<{ requestId: string; author?: string | null }>()

const api = useRmmClient()
const labels = useAiActionLabels()
const request = ref<Schemas['AiActionDto'] | null>(null)

async function load() {
  try {
    const [{ data }] = await Promise.all([api.GET('/ai-actions/{id}', { params: { path: { id: props.requestId } } }), labels.load()])
    request.value = data ?? null
  } catch {
    // Demande illisible : la ligne garde les identifiants, le lien reste.
    request.value = null
  }
}
void load()
watch(() => props.requestId, () => void load())

const client = computed(() => (request.value ? labels.client(request.value.client_id) : '—'))
const person = computed(() => labels.person(request.value?.decided_by ?? props.author ?? null))
</script>

<template>
  <div role="note" class="flex items-center gap-2.5 flex-wrap px-3.5 py-3 rounded-(--radius-sm) bg-(--accent-soft) text-ui" data-test="ai-origin">
    <RmmIcon name="hub" :size="18" class="text-(--accent-strong)" />
    <span class="flex-1 min-w-[200px]" data-test="ai-origin-text">{{ $t('executions.detail.aiOrigin', { client, person }) }}</span>
    <NuxtLink :to="`/ai-actions/${requestId}`" data-test="ai-origin-link">{{ $t('executions.detail.aiOriginLink') }}</NuxtLink>
  </div>
</template>
