<script setup lang="ts">
// Paramètres › Politiques : réglage « Accès des agents IA » de l'organisation active (serveur MCP, spec
// 2026-11-30-mcp-design §4.1 et ADR 0018). Désactivé par défaut. Lisible par tout membre
// (`GET /ai-access`) ; modifiable par la capacité `manage_ai_access` (owner, admin), sinon l'interrupteur
// est désactivé avec l'explication. Le serveur audite chaque modification et reste seul juge.
// La liste d'IP de l'organisation ne s'applique pas aux agents IA : dit en clair ici.
import { apiErrorKey } from '~/utils/api-errors'

const { t } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

const enabled = ref(false)
const state = ref<'pending' | 'success' | 'error'>('pending')
const saving = ref(false)
const canManage = computed(() => meStatus.value === 'success' && can('manage_ai_access'))

async function load() {
  try {
    const { data, error } = await api.GET('/ai-access')
    if (error || !data) {
      state.value = 'error'
      return
    }
    enabled.value = data.enabled
    state.value = 'success'
  } catch {
    state.value = 'error'
  }
}
void load()

async function change(value: boolean) {
  if (!canManage.value || saving.value || value === enabled.value) return
  saving.value = true
  const previous = enabled.value
  enabled.value = value
  try {
    const { data, error } = await api.PUT('/ai-access', { body: { enabled: value } })
    if (error || !data) {
      enabled.value = previous
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
      return
    }
    enabled.value = data.enabled
    toast.add({ title: t(data.enabled ? 'mcp.policy.enabledToast' : 'mcp.policy.disabledToast'), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    enabled.value = previous
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <SettingsCard :title="$t('mcp.policy.title')" :description="$t('mcp.policy.description')">
    <div v-if="state === 'error'" class="py-6 text-center text-(--text-2)" data-test="ai-access-error">
      {{ $t('mcp.policy.loadError') }}
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else-if="state === 'pending'" class="py-6 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <SettingsRow first icon="hub" :label="$t('mcp.policy.label')" :description="enabled ? $t('mcp.policy.on') : $t('mcp.policy.off')">
        <USwitch
          :model-value="enabled"
          :disabled="!canManage || saving"
          :aria-label="$t('mcp.policy.label')"
          data-test="ai-access-switch"
          @update:model-value="change"
        />
      </SettingsRow>
      <div class="flex flex-col gap-2 pb-4 text-[13px] text-(--text-2)">
        <p v-if="!canManage" class="m-0" data-test="ai-access-readonly">{{ $t('mcp.policy.readOnly') }}</p>
        <p class="m-0" data-test="ai-access-ip">{{ $t('mcp.agents.access.ipAllowlist') }}</p>
        <NuxtLink to="/settings/ai-agents" class="self-start" data-test="ai-access-link">{{ $t('mcp.policy.link') }}</NuxtLink>
      </div>
    </template>
  </SettingsCard>
</template>
