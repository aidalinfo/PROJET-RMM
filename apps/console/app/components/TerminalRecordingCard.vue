<script setup lang="ts">
// Paramètres › Politiques : réglage « Enregistrer le contenu des sessions terminal » de l'organisation
// active (ADR 0024). Activé par défaut. Lisible par tout membre (`GET /terminal-recording`) ; modifiable par
// la capacité `manage_terminal_recording` (owner, admin), sinon l'interrupteur est désactivé avec
// l'explication. Le serveur audite chaque modification (`terminal_recording.update`) et reste seul juge.
// Le texte dit ce qui est capturé (saisies, mots de passe compris), qui peut relire, et la rétention.
import { apiErrorKey } from '~/utils/api-errors'

const { t } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

const enabled = ref(true)
const state = ref<'pending' | 'success' | 'error'>('pending')
const saving = ref(false)
const canManage = computed(() => meStatus.value === 'success' && can('manage_terminal_recording'))

async function load() {
  try {
    const { data, error } = await api.GET('/terminal-recording')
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
    const { data, error } = await api.PUT('/terminal-recording', { body: { enabled: value } })
    if (error || !data) {
      enabled.value = previous
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
      return
    }
    enabled.value = data.enabled
    toast.add({
      title: t(data.enabled ? 'terminalRecording.policy.enabledToast' : 'terminalRecording.policy.disabledToast'),
      icon: 'i-material-symbols-check-circle-outline-rounded',
    })
  } catch (e) {
    enabled.value = previous
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <SettingsCard :title="$t('terminalRecording.policy.title')" :description="$t('terminalRecording.policy.description')">
    <div v-if="state === 'error'" class="py-6 text-center text-(--text-2)" data-test="terminal-recording-error">
      {{ $t('terminalRecording.policy.loadError') }}
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else-if="state === 'pending'" class="py-6 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <SettingsRow
        first
        icon="terminal"
        :label="$t('terminalRecording.policy.label')"
        :description="enabled ? $t('terminalRecording.policy.on') : $t('terminalRecording.policy.off')"
        data-test="terminal-recording-row"
      >
        <USwitch
          :model-value="enabled"
          :disabled="!canManage || saving"
          :aria-label="$t('terminalRecording.policy.label')"
          data-test="terminal-recording-switch"
          @update:model-value="change"
        />
      </SettingsRow>
      <div class="flex flex-col gap-2 pb-4 text-[13px] text-(--text-2)">
        <p class="m-0" data-test="terminal-recording-details">{{ $t('terminalRecording.policy.details') }}</p>
        <p v-if="!canManage" class="m-0" data-test="terminal-recording-readonly">{{ $t('terminalRecording.policy.readOnly') }}</p>
        <NuxtLink :to="userDocPath('terminal-sessions')" class="self-start" data-test="terminal-recording-help">{{ $t('terminalRecording.policy.help') }}</NuxtLink>
      </div>
    </template>
  </SettingsCard>
</template>
