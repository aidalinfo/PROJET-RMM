<script setup lang="ts">
// Paramètres › Politiques : interrupteurs des fonctionnalités de l'organisation active (ADR 0026). Tous
// activés par défaut. Lisibles par tout membre (`GET /features`) ; modifiables par la capacité
// `manage_features` (owner, admin), sinon les interrupteurs sont désactivés avec l'explication. Une
// fonctionnalité coupée est retirée à tous les rôles, owner compris, et ses sessions ouvertes sont fermées
// par le serveur, qui audite chaque modification (`org_features.update`) et reste seul juge. Après un
// changement, `GET /me` est relu pour que menus et boutons suivent aussitôt.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'

type Features = Schemas['OrgFeaturesDto']
type Feature = keyof Features

const { t } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus, reload: reloadMe } = useRmmMe()

const FEATURES: { key: Feature; icon: string }[] = [
  { key: 'remote_control', icon: 'desktop-windows' },
  { key: 'terminal', icon: 'terminal' },
  { key: 'scripts', icon: 'code' },
  { key: 'files', icon: 'folder' },
  { key: 'packages', icon: 'deployed-code' },
  { key: 'event_logs', icon: 'receipt-long' },
]

const features = ref<Features | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const saving = ref(false)
const canManage = computed(() => meStatus.value === 'success' && can('manage_features'))

async function load() {
  try {
    const { data, error } = await api.GET('/features')
    if (error || !data) {
      state.value = 'error'
      return
    }
    features.value = data
    state.value = 'success'
  } catch {
    state.value = 'error'
  }
}
void load()

async function change(key: Feature, value: boolean) {
  const previous = features.value
  if (!previous || !canManage.value || saving.value || previous[key] === value) return
  saving.value = true
  const next = { ...previous, [key]: value }
  features.value = next
  try {
    const { data, error } = await api.PUT('/features', { body: next })
    if (error || !data) {
      features.value = previous
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
      return
    }
    features.value = data
    toast.add({
      title: t(data[key] ? 'features.enabledToast' : 'features.disabledToast', { feature: t(`features.items.${key}.label`) }),
      icon: 'i-material-symbols-check-circle-outline-rounded',
    })
    // Capacités relues : les actions de la fonctionnalité apparaissent ou disparaissent aussitôt.
    void reloadMe()
  } catch (e) {
    features.value = previous
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <SettingsCard :title="$t('features.title')" :description="$t('features.description')">
    <div v-if="state === 'error'" class="py-6 text-center text-(--text-2)" data-test="features-error">
      {{ $t('features.loadError') }}
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else-if="state === 'pending' || !features" class="py-6 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <SettingsRow
        v-for="(feature, index) in FEATURES"
        :key="feature.key"
        :first="index === 0"
        :icon="feature.icon"
        :label="$t(`features.items.${feature.key}.label`)"
        :description="features[feature.key] ? $t(`features.items.${feature.key}.on`) : $t('features.off')"
        :data-test="`feature-row-${feature.key}`"
      >
        <USwitch
          :model-value="features[feature.key]"
          :disabled="!canManage || saving"
          :aria-label="$t(`features.items.${feature.key}.label`)"
          :data-test="`feature-switch-${feature.key}`"
          @update:model-value="(value: boolean) => change(feature.key, value)"
        />
      </SettingsRow>
      <div class="flex flex-col gap-2 pb-4 text-[13px] text-(--text-2)">
        <p class="m-0" data-test="features-details">{{ $t('features.details') }}</p>
        <p v-if="!canManage" class="m-0" data-test="features-readonly">{{ $t('features.readOnly') }}</p>
      </div>
    </template>
  </SettingsCard>
</template>
