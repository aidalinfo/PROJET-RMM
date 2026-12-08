<script setup lang="ts">
// Boîte « Nouveau groupe d'appareils » / « Modifier le groupe » (maquette §3.5) : nom et mode de
// consentement à la prise en main (S9). Les trois modes du CDC sont proposés, dont « notification »
// qui manquait à la maquette (écart E24). Suppression d'un groupe vide seulement (le serveur répond 409).
import { CONSENT_MODES, useGroupEditor, useMachineGroups, type ConsentMode } from '~/composables/useMachineGroups'
import { apiErrorCode, apiErrorKey } from '~/utils/api-errors'

const { t } = useI18n()
const api = useRmmClient()
const toast = useToast()
const route = useRoute()
const { open, editing } = useGroupEditor()
const { reload } = useMachineGroups()

const name = ref('')
const consent = ref<ConsentMode>('prompt')
const pending = ref(false)
const error = ref<string | null>(null)
const confirmDelete = ref(false)

watch(open, (v) => {
  if (!v) return
  name.value = editing.value?.name ?? ''
  consent.value = editing.value?.consent_mode ?? 'prompt'
  error.value = null
})

const valid = computed(() => name.value.trim().length > 0 && name.value.trim().length <= 120)
const consentOptions = computed(() => CONSENT_MODES.map((m) => ({ value: m, label: t(`groups.consent.${m}`) })))

async function save() {
  if (!valid.value || pending.value) return
  pending.value = true
  error.value = null
  try {
    const body = { name: name.value.trim(), consent_mode: consent.value }
    const res = editing.value
      ? await api.PATCH('/groups/{id}', { params: { path: { id: editing.value.id } }, body })
      : await api.POST('/groups', { body })
    if (res.error || !res.data) {
      error.value = t(apiErrorCode(res.error) === 'conflict' ? 'groups.errors.duplicate' : apiErrorKey(res.error))
      return
    }
    toast.add({ title: t(editing.value ? 'groups.updated' : 'groups.created', { name: res.data.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    open.value = false
    await reload()
  } catch (e) {
    error.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}

async function remove() {
  const group = editing.value
  if (!group) return
  pending.value = true
  try {
    const { error: err } = await api.DELETE('/groups/{id}', { params: { path: { id: group.id } } })
    confirmDelete.value = false
    if (err) {
      error.value = t(apiErrorCode(err) === 'conflict' ? 'groups.errors.notEmpty' : apiErrorKey(err))
      return
    }
    toast.add({ title: t('groups.deleted', { name: group.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    open.value = false
    await reload()
    if (route.path === '/devices' && route.query.group === group.id) await navigateTo('/devices')
  } catch (e) {
    error.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <RmmModal
    v-model:open="open"
    icon="create-new-folder"
    width="520px"
    :title="editing ? $t('groups.editTitle') : $t('groups.newTitle')"
    :description="$t('groups.description')"
    :primary-label="editing ? $t('common.save') : $t('groups.create')"
    :primary-disabled="!valid || pending"
    @primary="save"
  >
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('groups.name') }}</span>
      <input v-model="name" class="rmm-input" maxlength="120" :placeholder="$t('groups.namePlaceholder')" data-test="group-name">
    </label>
    <div class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('groups.consent.label') }}</span>
      <SegmentedControl v-model="consent" :options="consentOptions" />
      <span class="text-small text-(--text-3)">{{ $t(`groups.consent.help.${consent}`) }}</span>
    </div>
    <div v-if="editing" class="flex items-center justify-between gap-3 pt-1">
      <span class="text-small text-(--text-3)">{{ $t('groups.deleteHint') }}</span>
      <button type="button" class="rmm-btn rmm-btn--ghost text-(--err)! hover:bg-(--err-soft)!" data-test="group-delete" @click="confirmDelete = true">
        <RmmIcon name="delete" :size="18" />{{ $t('groups.delete') }}
      </button>
    </div>
    <FormError :message="error" />
  </RmmModal>
  <RmmModal
    v-model:open="confirmDelete"
    icon="delete-forever"
    danger
    width="460px"
    :title="$t('groups.deleteTitle', { name: editing?.name ?? '' })"
    :description="$t('groups.deleteDescription')"
    :primary-label="$t('groups.delete')"
    :primary-disabled="pending"
    @primary="remove"
  />
</template>
