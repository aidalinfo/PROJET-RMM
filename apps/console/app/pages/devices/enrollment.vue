<script setup lang="ts">
// Jetons d'enrôlement de l'organisation (CDC S5, lot 7 ; écart E20) : état, usages, expiration,
// révocation. Les secrets ne sont jamais relus (l'API n'en garde que l'empreinte).
import type { Schemas } from '@rmm/api-client'

import { useMachineGroups } from '~/composables/useMachineGroups'
import { apiErrorKey } from '~/utils/api-errors'
import { formatDateTime } from '~/utils/parc-format'

type Token = Schemas['EnrollmentTokenDto']

const PAGE = 50
const { t, locale } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()
const { groupName } = useMachineGroups()

useBreadcrumbs(['nav.devices', 'enrollment.title'])
useHead({ title: () => t('enrollment.title') })

const tokens = ref<Token[]>([])
const offset = ref(0)
const nextOffset = ref<number | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load() {
  state.value = 'pending'
  try {
    const { data, error } = await api.GET('/enrollment-tokens', { params: { query: { limit: PAGE, offset: offset.value } } })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    tokens.value = data.items
    nextOffset.value = data.next_offset ?? null
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
watch(offset, () => void load(), { immediate: true })

const stateTone: Record<Token['state'], string> = {
  active: 'bg-(--ok-soft) text-(--ok)',
  expired: 'bg-(--surface-2) text-(--text-2)',
  exhausted: 'bg-(--surface-2) text-(--text-2)',
  revoked: 'bg-(--err-soft) text-(--err)',
}

const addOpen = ref(false)
const addAndroidOpen = ref(false)
const revoking = ref<Token | null>(null)
const revokeOpen = computed({
  get: () => revoking.value !== null,
  set: (v) => {
    if (!v) revoking.value = null
  },
})
const revokePending = ref(false)

async function revoke() {
  const token = revoking.value
  if (!token) return
  revokePending.value = true
  try {
    const { error } = await api.POST('/enrollment-tokens/{id}/revoke', { params: { path: { id: token.id } } })
    if (error) {
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
      return
    }
    toast.add({ title: t('enrollment.revoked', { label: token.label }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    revoking.value = null
    await load()
  } catch (e) {
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    revokePending.value = false
  }
}

const columns = 'grid-cols-[minmax(200px,2fr)_minmax(140px,1.2fr)_110px_90px_170px_44px]'

// Menu « ⋯ » du téléphone : actions secondaires masquées sous 640 px.
const moreItems = computed(() => [
  { label: t('enrollment.android.add'), icon: 'i-material-symbols-mobile-2-outline-rounded', onSelect: () => { addAndroidOpen.value = true } },
])
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="rmm-page-head" data-test="page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('enrollment.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('enrollment.subtitle') }}</p>
      </div>
      <!-- Au bureau, « Ajouter un téléphone Android » à côté du bouton principal ; sous 640 px, il passe dans
           « ⋯ » (un principal et au plus un secondaire visibles, arbitrage du 9/12). -->
      <div v-if="can('manage_enrollment')" class="flex gap-2.5">
        <button type="button" class="rmm-btn max-[639.98px]:hidden" data-test="add-android" @click="addAndroidOpen = true"><RmmIcon name="mobile-2" :size="18" />{{ $t('enrollment.android.add') }}</button>
        <button type="button" class="rmm-btn rmm-btn--primary" data-test="add-device" @click="addOpen = true"><RmmIcon name="add" :size="18" />{{ $t('enrollment.addDevice') }}</button>
        <UDropdownMenu :items="moreItems" :content="{ align: 'end' }">
          <button type="button" class="rmm-icon-btn grid place-items-center rounded-(--radius-sm) border border-(--border) bg-(--surface) cursor-pointer hover:bg-(--surface-2) min-[640px]:hidden" :title="$t('common.moreActions')" :aria-label="$t('common.moreActions')" data-test="more-actions">
            <RmmIcon name="more-horiz" />
          </button>
        </UDropdownMenu>
      </div>
    </div>

    <div v-if="meStatus === 'success' && !can('manage_enrollment')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('enrollment.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
    <div v-else class="rmm-card overflow-x-auto">
      <div class="min-w-[860px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="columns">
          <span>{{ $t('enrollment.columns.label') }}</span><span>{{ $t('enrollment.columns.group') }}</span><span>{{ $t('enrollment.columns.state') }}</span><span>{{ $t('enrollment.columns.uses') }}</span><span>{{ $t('enrollment.columns.expires') }}</span><span />
        </div>
        <template v-if="state === 'pending' && tokens.length === 0">
          <div v-for="i in 3" :key="i" class="rmm-list__row grid items-center gap-4 px-5 py-3.5 border-b border-(--border)" :class="columns">
            <div class="h-3 w-40 rounded bg-(--surface-2)" /><div class="h-3 w-24 rounded bg-(--surface-2)" /><div class="h-3 w-16 rounded bg-(--surface-2)" /><div class="h-3 w-10 rounded bg-(--surface-2)" /><div class="h-3 w-28 rounded bg-(--surface-2)" /><span />
          </div>
        </template>
        <div v-for="tok in tokens" :key="tok.id" class="rmm-list__row grid items-center gap-4 px-5 py-3.5 border-b border-(--border)" :class="columns" data-test="token-row">
          <div class="min-w-0">
            <div class="rmm-list__title font-semibold truncate">{{ tok.label }}</div>
            <div class="text-ui text-(--text-2)">{{ $t('enrollment.createdAt', { date: formatDateTime(tok.created_at, locale) }) }}</div>
          </div>
          <span class="text-(--text-2) truncate" :data-label="$t('enrollment.columns.group')">{{ groupName(tok.group_id) }}</span>
          <span :data-label="$t('enrollment.columns.state')"><span class="rmm-pill" :class="stateTone[tok.state]">{{ $t(`enrollment.state.${tok.state}`) }}</span></span>
          <span class="font-mono text-ui" :data-label="$t('enrollment.columns.uses')">{{ tok.use_count }}/{{ tok.max_uses }}</span>
          <span class="text-ui text-(--text-2)" :data-label="$t('enrollment.columns.expires')">{{ formatDateTime(tok.revoked_at ?? tok.expires_at, locale) }}</span>
          <button
            v-if="tok.state === 'active' && can('manage_enrollment')"
            type="button"
            class="rmm-list__actions size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--err-soft) hover:text-(--err)"
            :title="$t('enrollment.revoke')"
            data-test="revoke"
            @click="revoking = tok"
          >
            <RmmIcon name="block" :size="18" />
          </button>
          <span v-else class="rmm-list__desktop" />
        </div>
        <div v-if="state === 'success' && tokens.length === 0" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('enrollment.empty') }}</div>
      </div>
    </div>

    <div v-if="offset > 0 || nextOffset !== null" class="flex justify-end gap-2">
      <button type="button" class="rmm-btn" :disabled="offset === 0" @click="offset = Math.max(0, offset - PAGE)"><RmmIcon name="chevron-left" :size="18" />{{ $t('parc.previous') }}</button>
      <button type="button" class="rmm-btn" :disabled="nextOffset === null" @click="offset = nextOffset ?? offset">{{ $t('parc.next') }}<RmmIcon name="chevron-right" :size="18" /></button>
    </div>

    <EnrollmentCreateModal v-model:open="addOpen" @created="load" />
    <EnrollmentCreateModal v-model:open="addAndroidOpen" android @created="load" />

    <RmmModal
      v-model:open="revokeOpen"
      icon="block"
      danger
      width="460px"
      :title="$t('enrollment.revokeTitle', { label: revoking?.label ?? '' })"
      :description="$t('enrollment.revokeDescription')"
      :primary-label="$t('enrollment.revoke')"
      :primary-disabled="revokePending"
      @primary="revoke"
    />
  </div>
</template>
