<script setup lang="ts">
// Paramètres › Politiques : réglage « Accès des agents IA » de l'organisation active (serveur MCP, spec
// 2026-11-30-mcp-design §4.1 et ADR 0018). Désactivé par défaut. Lisible par tout membre
// (`GET /ai-access`) ; modifiable par la capacité `manage_ai_access` (owner, admin), sinon les
// interrupteurs sont désactivés avec l'explication. Le serveur audite chaque modification et reste seul juge.
// La liste d'IP de l'organisation ne s'applique pas aux agents IA : dit en clair ici.
//
// MCP v2 (spec 2026-11-30-mcp-v2-actions §4.2) : second interrupteur « proposer des actions », qui
// dépend du premier : grisé tant que la lecture est coupée, et couper la lecture coupe aussi les actions
// (le serveur le fait ; l'écran affiche ce qu'il renvoie).
//
// Dépannage visuel (spec §10, ADR 0022) : troisième interrupteur, grisé tant que les actions sont
// coupées ; couper les actions (ou la lecture) le coupe aussi, et ferme les sessions ouvertes.
import { apiErrorKey } from '~/utils/api-errors'

const { t } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

const enabled = ref(false)
const actionsEnabled = ref(false)
const desktopEnabled = ref(false)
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
    apply(data)
    state.value = 'success'
  } catch {
    state.value = 'error'
  }
}
void load()

type Settings = { enabled: boolean; actions_enabled?: boolean | null; desktop_enabled?: boolean | null }
type Body = { enabled: boolean; actions_enabled?: boolean; desktop_enabled?: boolean }
type Shown = { enabled: boolean; actions: boolean; desktop: boolean }

/** Réglages tels que le serveur les rend, emboîtés : bureau ⇒ actions ⇒ lecture. */
function apply(data: Settings) {
  enabled.value = data.enabled
  actionsEnabled.value = data.enabled && (data.actions_enabled ?? false)
  desktopEnabled.value = actionsEnabled.value && (data.desktop_enabled ?? false)
}

/** Envoie le réglage ; l'écran reprend ce que le serveur renvoie (il coupe les réglages dépendants). */
async function save(body: Body, toastKey: (state: Shown) => string) {
  saving.value = true
  const previous: Settings = { enabled: enabled.value, actions_enabled: actionsEnabled.value, desktop_enabled: desktopEnabled.value }
  apply({
    enabled: body.enabled,
    actions_enabled: body.actions_enabled ?? previous.actions_enabled,
    desktop_enabled: body.desktop_enabled ?? previous.desktop_enabled,
  })
  try {
    const { data, error } = await api.PUT('/ai-access', { body })
    if (error || !data) {
      apply(previous)
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
      return
    }
    apply(data)
    toast.add({
      title: t(toastKey({ enabled: enabled.value, actions: actionsEnabled.value, desktop: desktopEnabled.value })),
      icon: 'i-material-symbols-check-circle-outline-rounded',
    })
  } catch (e) {
    apply(previous)
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    saving.value = false
  }
}

async function changeRead(value: boolean) {
  if (!canManage.value || saving.value || value === enabled.value) return
  await save({ enabled: value }, (s) => (s.enabled ? 'mcp.policy.enabledToast' : 'mcp.policy.disabledToast'))
}

async function changeActions(value: boolean) {
  if (!canManage.value || saving.value || !enabled.value || value === actionsEnabled.value) return
  await save({ enabled: true, actions_enabled: value }, (s) => (s.actions ? 'mcp.policy.actionsEnabledToast' : 'mcp.policy.actionsDisabledToast'))
}

async function changeDesktop(value: boolean) {
  if (!canManage.value || saving.value || !actionsEnabled.value || value === desktopEnabled.value) return
  await save({ enabled: true, actions_enabled: true, desktop_enabled: value }, (s) =>
    s.desktop ? 'mcp.policy.desktopEnabledToast' : 'mcp.policy.desktopDisabledToast',
  )
}

const desktopDescription = computed(() => {
  if (!actionsEnabled.value) return t('mcp.policy.desktopNeedsActions')
  return desktopEnabled.value ? t('mcp.policy.desktopOn') : t('mcp.policy.desktopOff')
})

const actionsDescription = computed(() => {
  if (!enabled.value) return t('mcp.policy.actionsNeedsRead')
  return actionsEnabled.value ? t('mcp.policy.actionsOn') : t('mcp.policy.actionsOff')
})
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
          @update:model-value="changeRead"
        />
      </SettingsRow>
      <SettingsRow icon="terminal" :label="$t('mcp.policy.actionsLabel')" :description="actionsDescription" data-test="ai-actions-row">
        <USwitch
          :model-value="actionsEnabled"
          :disabled="!canManage || saving || !enabled"
          :aria-label="$t('mcp.policy.actionsLabel')"
          data-test="ai-actions-switch"
          @update:model-value="changeActions"
        />
      </SettingsRow>
      <SettingsRow icon="desktop-windows" :label="$t('mcp.policy.desktopLabel')" :description="desktopDescription" data-test="ai-desktop-row">
        <USwitch
          :model-value="desktopEnabled"
          :disabled="!canManage || saving || !actionsEnabled"
          :aria-label="$t('mcp.policy.desktopLabel')"
          data-test="ai-desktop-switch"
          @update:model-value="changeDesktop"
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
