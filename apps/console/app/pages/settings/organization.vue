<script setup lang="ts">
// Paramètres › Organisation › Général (maquette) : identité de l'organisation (nom) et suppression.
// Les autres champs de la maquette (domaine, support, adresse, personnalisation de l'agent, export,
// transfert de propriété) attendent leurs lots : non livrés ici.
import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'

const { t } = useI18n()
const toast = useToast()
const { activeOrganization, activeOrganizationId, allowed, organizations } = useConsole()

useBreadcrumbs(['nav.settings', 'settings.nav.organization'])
useHead({ title: () => t('settings.nav.organization') })

const name = ref('')
watch(
  () => activeOrganization.value.data?.name,
  (v) => {
    name.value = v ?? ''
  },
  { immediate: true },
)
const canUpdate = computed(() => allowed('organization', 'update'))
const canDelete = computed(() => allowed('organization', 'delete'))
const pending = ref(false)
const error = ref<string | null>(null)

async function save() {
  if (!activeOrganizationId.value) return
  error.value = null
  pending.value = true
  try {
    const { error: err } = await authClient.organization.update({ organizationId: activeOrganizationId.value, data: { name: name.value.trim() } })
    if (err) {
      error.value = t(authErrorKey(err))
      return
    }
    toast.add({ title: t('settings.saved'), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } finally {
    pending.value = false
  }
}

const deleteOpen = ref(false)
const deleteConfirm = ref('')
const deleteError = ref<string | null>(null)

function openDelete() {
  deleteConfirm.value = ''
  deleteError.value = null
  deleteOpen.value = true
}

async function deleteOrganization() {
  const org = activeOrganization.value.data
  if (!org || deleteConfirm.value !== org.name) return
  pending.value = true
  try {
    const { error: err } = await authClient.organization.delete({ organizationId: org.id })
    if (err) {
      deleteError.value = t(authErrorKey(err))
      return
    }
    deleteOpen.value = false
    toast.add({ title: t('settings.organization.deleted', { name: org.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    resetRmmApiToken()
    const next = (organizations.value.data ?? []).find((o) => o.id !== org.id)
    if (next) await authClient.organization.setActive({ organizationId: next.id })
    await navigateTo('/users')
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <SettingsShell>
    <div v-if="!activeOrganizationId" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('users.noOrganization') }}</div>
    <template v-else>
      <SettingsCard :title="$t('settings.organization.identity')" :description="$t('settings.organization.identityDescription')">
        <div class="pt-3 pb-4 flex flex-col gap-5">
          <div class="flex items-center gap-4">
            <div class="size-16 flex-none rounded-(--radius) border border-dashed border-(--text-3) bg-(--surface-2) grid place-items-center text-(--text-2) font-semibold text-[26px]">{{ initials(name).slice(0, 1) }}</div>
          </div>
          <div class="grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-4">
            <label class="flex flex-col gap-1.5">
              <span class="rmm-label">{{ $t('org.fields.name') }}</span>
              <input v-model="name" class="rmm-input" :disabled="!canUpdate">
            </label>
            <label class="flex flex-col gap-1.5">
              <span class="rmm-label">{{ $t('org.fields.slug') }}</span>
              <input :value="activeOrganization.data?.slug" class="rmm-input font-mono opacity-70" disabled>
            </label>
          </div>
          <FormError :message="error" />
        </div>
      </SettingsCard>
      <SettingsCard v-if="canDelete" :title="$t('settings.organization.dataTitle')">
        <SettingsRow first :label="$t('settings.organization.delete')" :description="$t('settings.organization.deleteDescription')">
          <button type="button" class="rmm-btn h-9! text-(--err)!" @click="openDelete">{{ $t('common.delete') }}</button>
        </SettingsRow>
      </SettingsCard>
      <div v-if="canUpdate" class="flex justify-end gap-2.5">
        <button type="button" class="rmm-btn" @click="name = activeOrganization.data?.name ?? ''">{{ $t('common.cancel') }}</button>
        <button type="button" class="rmm-btn rmm-btn--primary" :disabled="pending || !name.trim() || name === activeOrganization.data?.name" @click="save">{{ $t('settings.saveChanges') }}</button>
      </div>
    </template>

    <RmmModal
      v-model:open="deleteOpen"
      icon="delete-forever"
      danger
      width="500px"
      :title="$t('settings.organization.delete')"
      :description="$t('settings.organization.deleteIrreversible')"
      :primary-label="$t('settings.organization.deleteSubmit')"
      :primary-disabled="deleteConfirm !== activeOrganization.data?.name || pending"
      @primary="deleteOrganization"
    >
      <div class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-[13px]">
        <RmmIcon name="warning" :size="18" class="text-(--err)" /><span>{{ $t('settings.organization.deleteWarning') }}</span>
      </div>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('settings.organization.deleteConfirm', { name: activeOrganization.data?.name ?? '' }) }}</span>
        <input v-model="deleteConfirm" class="rmm-input">
      </label>
      <FormError :message="deleteError" />
    </RmmModal>
  </SettingsShell>
</template>
